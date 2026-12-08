//! Crash recovery uses only the topology core and independently acquired Orbit runs.
use super::*;
use crate::checkpoint::recovery::Damage;
use crate::checkpoint::{self as disk, Core, Run, RunKind};
use crate::sessions::RunningSession;
use eon_workspace_protocol::v52::{Recovery, StoppedReason};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Default, Debug, PartialEq)]
pub(super) struct SavedWorkspace {
    pub(super) expected_registration: Option<String>,
    pub(super) registration_saved: bool,
    pub(super) registration_due: bool,
    pub(super) saved_empty_tabs: HashSet<String>,
    pub(super) stopped: BTreeMap<String, Run>,
    pub(super) labels: BTreeMap<String, String>,
}

impl SavedWorkspace {
    pub(super) fn reason(&self, id: &str) -> Option<StoppedReason> {
        self.stopped.get(id).map(|run| match run.kind {
            RunKind::Confirmed => StoppedReason::Ended,
            RunKind::StartIntent => StoppedReason::StartUnconfirmed,
        })
    }
}

impl Tab {
    pub(super) fn saved_columns(
        &self,
        run: impl Fn(&Pane) -> disk::Result<Run>,
    ) -> disk::Result<Vec<disk::Column>> {
        let mut columns = Vec::with_capacity(self.columns.len());
        for column in &self.columns {
            let mut panes = Vec::with_capacity(column.panes.len());
            for pane in &column.panes {
                panes.push(disk::Pane {
                    id: pane.id.clone(),
                    pinned_name: pane.pinned_name.clone(),
                    tag: pane.tag.clone(),
                    run: run(pane)?,
                });
            }
            columns.push(disk::Column {
                expanded: column.panes[column.expanded].id.clone(),
                panes,
            });
        }
        Ok(columns)
    }
}

impl Workspace {
    pub(super) fn recovery_session(
        &self,
        run: &dyn Fn(&str) -> Option<Run>,
    ) -> disk::Result<disk::Session> {
        let slot = |id: &str, terminal: &Session| {
            self.recovered
                .stopped
                .get(id)
                .cloned()
                .or_else(|| run(&terminal.id))
                .ok_or(disk::Error::Unsettled(
                    "terminal has no intent or confirmed run",
                ))
        };
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for tab in &self.tabs {
            let columns = tab.saved_columns(|pane| slot(&pane.id, &pane.session))?;
            let mut popups = Vec::new();
            for popup in tab.popups.iter().filter(|_| !tab.pending) {
                let label = if let Some(label) = self.recovered.labels.get(&popup.id) {
                    label
                } else {
                    let definition = self
                        .definition(&popup.entry)
                        .map_err(|_| disk::Error::Unsettled("unknown popup entry"))?;
                    if !definition.keep_alive {
                        continue;
                    }
                    &definition.label
                };
                popups.push(disk::Popup {
                    id: popup.id.clone(),
                    entry: popup.entry.clone(),
                    label: label.clone(),
                    launch_directory: popup.launch_directory.as_os_str().as_bytes().to_vec(),
                    run: slot(&popup.id, &popup.session)?,
                });
            }
            tabs.push(disk::Tab {
                id: tab.id.clone(),
                directory: tab.directory.as_os_str().as_bytes().to_vec(),
                selected_pane: tab
                    .selected_column
                    .map(|index| columns[index].expanded.clone()),
                selected_popup: tab
                    .selected_popup
                    .clone()
                    .filter(|id| popups.iter().any(|p| p.id == *id)),
                columns,
                popups,
            });
        }
        Ok(disk::Session {
            id: self.id.clone(),
            // A failed fresh registration can disclose a reserved allocator ID.
            // Only a confirmed C38 record (including one saved earlier) belongs in EONR.
            persistent_id: self.persistent_id.clone().or_else(|| {
                self.recovered
                    .expected_registration
                    .clone()
                    .filter(|_| self.recovered.registration_saved)
            }),
            active_tab: self.tabs.get(self.active).map(|tab| tab.id.clone()),
            tabs,
        })
    }
}

impl WorkspaceSet {
    pub(crate) fn recovery_core(
        &self,
        revision: u64,
        run: &dyn Fn(&str) -> Option<Run>,
    ) -> disk::Result<Core> {
        Ok(Core {
            revision,
            sessions: self
                .workspaces
                .iter()
                .map(|workspace| workspace.recovery_session(run))
                .collect::<disk::Result<_>>()?,
            shown_session: self
                .workspaces
                .get(self.shown)
                .map(|workspace| workspace.id.clone()),
            terminal_id_high_water: if self.ids.next_session == usize::MAX {
                u64::MAX
            } else {
                (self.ids.next_session - 1) as u64
            },
        })
    }

    pub(crate) fn is_placeholder(&self, terminal: &str) -> bool {
        self.workspaces
            .iter()
            .flat_map(|w| w.sessions())
            .any(|s| s.id == terminal && s.endpoint.as_os_str().is_empty())
    }

    pub(crate) fn close_placeholders(
        &mut self,
        terminals: &mut Vec<String>,
    ) -> Result<(), Failure> {
        let mut live = Vec::new();
        for terminal in terminals.drain(..) {
            if self.is_placeholder(&terminal) {
                self.session_ended(&terminal, SessionEnd::Closed, |_| {
                    Err("stopped slot has no process operation".into())
                })?;
            } else {
                live.push(terminal);
            }
        }
        *terminals = live;
        Ok(())
    }

    pub(crate) fn set_recovery(&mut self, recovery: Recovery) {
        self.recovery = Some(recovery);
    }

    pub(crate) fn record_recovery_archive(&mut self, path: &Path) {
        if let Some(recovery) = &mut self.recovery {
            recovery.preserved_path = Some(path.as_os_str().as_bytes().to_owned());
        }
    }

    pub(crate) fn advance_recovered_allocator(&mut self, high_water: u64) -> Result<(), String> {
        let high_water =
            usize::try_from(high_water).map_err(|_| "capacity: terminal number does not fit")?;
        self.ids.next_session = self.ids.next_session.max(high_water.saturating_add(1));
        self.ids.first_reserved = false;
        Ok(())
    }

    pub(crate) fn set_recovery_registry(&mut self, registry: Registry) {
        self.registry = Some(registry);
    }

    pub(crate) fn recovery_registration(&self, target: &str) -> Option<Operation> {
        let member = self
            .workspaces
            .iter()
            .find(|workspace| workspace.id == target && workspace.persistent_id.is_none())?;
        Some(match &member.recovered.expected_registration {
            Some(id) => Operation::Lookup(id.clone()),
            None => Operation::Register,
        })
    }

    pub(crate) fn registration_unavailable(&mut self, error: Failure) {
        for member in &mut self.workspaces {
            if member.persistent_id.is_none() {
                member.recovered.registration_due = false;
                member.registration_error = Some(error.clone());
            }
        }
    }

    pub(crate) fn has_saved_registrations(&self) -> bool {
        self.workspaces
            .iter()
            .any(|w| w.recovered.registration_saved)
    }

    pub(crate) fn queue_registration(&mut self, target: &str) {
        if let Some(member) = self.workspaces.iter_mut().find(|w| w.id == target) {
            member.recovered.registration_due = true;
        }
    }

    pub(crate) fn next_registration(&self) -> Option<(String, Operation)> {
        let member = self
            .workspaces
            .iter()
            .find(|w| w.persistent_id.is_none() && w.recovered.registration_due)?;
        let target = member.id.clone();
        let operation = self.recovery_registration(&target)?;
        Some((target, operation))
    }

    pub(crate) fn registration_started(&mut self, target: &str) -> Failure {
        let member = self
            .workspaces
            .iter_mut()
            .find(|w| w.id == target)
            .expect("registration attempt targets a current workspace");
        member.recovered.registration_due = false;
        let progress = action_error(
            "registry-busy",
            "session registration is still in progress; retry in a few seconds",
        );
        member.registration_error = Some(progress.clone());
        progress
    }

    pub(crate) fn restore_registrations(&mut self, result: Result<Vec<Registration>, Failure>) {
        let records = match result {
            Ok(records) => records,
            Err(error) => {
                self.registration_unavailable(error);
                return;
            }
        };
        for member in &mut self.workspaces {
            if !member.recovered.registration_saved || member.persistent_id.is_some() {
                continue;
            }
            let id = member.recovered.expected_registration.as_ref().unwrap();
            if let Some(record) = records.iter().find(|r| &r.id == id) {
                member.persistent_id = Some(record.id.clone());
                member.name.clone_from(&record.name);
                member.registration_error = None;
            } else {
                member.registration_error = Some(action_error(
                    "session-registry",
                    "recovered registration is missing",
                ));
            }
        }
    }

    /// All live records have passed C15 acquisition. Only matching pairs can occupy saved slots.
    pub(crate) fn restore_crashed(
        core: &Core,
        sessions: &[RunningSession],
        mut ids: IdAllocator,
        registry: Option<Registry>,
        home: Option<PathBuf>,
        directory: &Path,
        catalog: PopupCatalog,
    ) -> Result<(Self, Option<String>), Damage> {
        let acquired: HashMap<_, _> = sessions.iter().map(|s| (s.id.as_str(), s)).collect();
        let mut claimed = HashSet::new();
        let mut slots = 0usize;
        let mut members = Vec::with_capacity(core.sessions.len());
        for saved in &core.sessions {
            if saved.tabs.is_empty() {
                return Err(Damage::Invalid("saved session has no tabs".into()));
            }
            let mut state = SavedWorkspace {
                registration_saved: saved.persistent_id.is_some(),
                registration_due: saved.persistent_id.is_none(),
                expected_registration: saved.persistent_id.clone(),
                ..Default::default()
            };
            let mut restore_run = |id: &str, run: &Run| -> Result<Session, Damage> {
                slots += 1;
                let endpoint = if let Some(live) = acquired.get(run.terminal_id.as_str()) {
                    if live.run_id() != run.run_id {
                        // Both identities cannot share a terminal-N in a fresh valid core.
                        return Err(Damage::Invalid(
                            "saved slot and acquired run disagree on terminal identity".into(),
                        ));
                    }
                    claimed.insert(live.id.as_str());
                    live.endpoint.clone()
                } else {
                    state.stopped.insert(id.to_owned(), run.clone());
                    PathBuf::new()
                };
                Ok(Session {
                    id: run.terminal_id.clone(),
                    endpoint,
                })
            };
            let mut tabs = Vec::with_capacity(saved.tabs.len());
            for tab in &saved.tabs {
                if tab.popups.is_empty() && tab.columns.is_empty() {
                    state.saved_empty_tabs.insert(tab.id.clone());
                }
                let mut columns = Vec::with_capacity(tab.columns.len());
                for column in &tab.columns {
                    let mut panes = Vec::with_capacity(column.panes.len());
                    for p in &column.panes {
                        panes.push(Pane {
                            id: p.id.clone(),
                            session: restore_run(&p.id, &p.run)?,
                            pinned_name: p.pinned_name.clone(),
                            tag: p.tag.clone(),
                        });
                    }
                    let expanded = panes
                        .iter()
                        .position(|p| p.id == column.expanded)
                        .ok_or_else(|| Damage::Invalid("missing expanded pane".into()))?;
                    columns.push(Column { panes, expanded });
                }
                let mut popups = Vec::new();
                for p in &tab.popups {
                    state.labels.insert(p.id.clone(), p.label.clone());
                    popups.push(Popup {
                        id: p.id.clone(),
                        entry: p.entry.clone(),
                        session: restore_run(&p.id, &p.run)?,
                        launch_directory: PathBuf::from(OsString::from_vec(
                            p.launch_directory.clone(),
                        )),
                    });
                }
                let selected_column = columns
                    .iter()
                    .position(|c| tab.selected_pane.as_ref() == Some(&c.panes[c.expanded].id))
                    .or_else(|| (!columns.is_empty()).then_some(0));
                tabs.push(Tab {
                    id: tab.id.clone(),
                    directory: PathBuf::from(OsString::from_vec(tab.directory.clone())),
                    pending: false,
                    columns,
                    selected_column,
                    popups,
                    selected_popup: tab.selected_popup.clone(),
                    recent_popups: tab.selected_popup.iter().cloned().collect(),
                    covered_popup: None,
                });
            }
            members.push(Workspace {
                recovered: state,
                id: saved.id.clone(),
                persistent_id: None,
                registration_error: Some(action_error(
                    "registry-busy",
                    "restored session registration is pending",
                )),
                name: None,
                catalog: catalog.clone(),
                home: home.clone(),
                active: tabs
                    .iter()
                    .position(|t| Some(&t.id) == saved.active_tab.as_ref())
                    .unwrap_or(0),
                tabs,
            });
        }
        let extras: Vec<_> = sessions
            .iter()
            .filter(|s| !claimed.contains(s.id.as_str()))
            .map(|s| {
                (
                    s.number,
                    Session {
                        id: s.id.clone(),
                        endpoint: s.endpoint.clone(),
                    },
                )
            })
            .collect();
        if slots + extras.len() > MAX_SESSIONS
            || (!extras.is_empty() && members.len() == eon_workspace_protocol::v52::MAX_WORKSPACES)
        {
            return Err(Damage::Capacity);
        }
        let extra_member = if extras.is_empty() {
            None
        } else {
            let member = Workspace::with_recovered_sessions(
                None,
                &mut ids,
                directory.to_path_buf(),
                home,
                extras,
                catalog,
            );
            ids.next_workspace += 1;
            ids.next_tab += 1;
            let id = member.id.clone();
            members.push(member);
            Some(id)
        };
        if members.is_empty() {
            return Err(Damage::Invalid("recovered window has no sessions".into()));
        }
        let shown = members
            .iter()
            .position(|w| Some(&w.id) == core.shown_session.as_ref())
            .unwrap_or(0);
        let mut recency = VecDeque::from([members[shown].id.clone()]);
        recency.extend(
            members
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != shown)
                .map(|(_, w)| w.id.clone()),
        );
        let mut set = Self {
            recovery: None,
            registry,
            workspaces: members,
            shown,
            ids,
            input_locked: false,
            in_flight: None,
            recent_inspections: VecDeque::new(),
            recent_mutations: VecDeque::new(),
            recent_workspaces: recency,
        };
        set.advance_recovered_allocator(
            core.terminal_id_high_water
                .max(sessions.iter().map(|s| s.number as u64).max().unwrap_or(0)),
        )
        .map_err(Damage::Invalid)?;
        Ok((set, extra_member))
    }
}
