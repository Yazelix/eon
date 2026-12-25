use super::admission::{Effect, Effects, Required};
use super::cli::WORKSPACE_PICKER;
use super::managed_environment::{PopupCatalog, PopupCommand, PopupDefinition, PreparedCommand};
use super::pair::RevealPath;
use super::session_registry::{Completion, Operation, Registration, Registry};
use eon_workspace_protocol::shortcuts::{
    EffectiveBinding, EffectiveKeymap, EffectivePopup, ReservedChord,
};
use eon_workspace_protocol::v53::{
    Action, Attention, AttentionKind, AttentionState, BusyTerminal, BusyTerminals, ClaudeQuota,
    ClaudeQuotaState, CloseEnd, CodexQuota, CodexQuotaState, Column as SnapshotColumn, Direction,
    Editing, FILES_ENTRY, Failure, GoogleQuotaState, InputLock, InvokeIntent, MAX_COLUMNS,
    MAX_DIRECTORY_BYTES, MAX_SESSIONS, MAX_TABS, PROJECT_ENTRY, Pane as SnapshotPane,
    Popup as SnapshotPopup, PopupEntry as SnapshotEntry, PopupKey, PopupTarget, QuotaFailure,
    QuotaWindow, Screen, Sent, Side, Sidebar, Snapshot, Tab as SnapshotTab, TargetId,
    TerminalHistory, TerminalTarget, TerminalText, WorkspaceAction, WorkspaceTarget,
    check_popup_action,
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    ffi::OsString,
    fs, io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
};

pub(super) const MAX_RECENT_REQUESTS: usize = 256;
// Fixed partitions keep every supervisor's local identities disjoint (EON-C15).
pub(super) const IDS_PER_SUPERVISOR: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) id: String,
    pub(crate) endpoint: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LaunchCommand {
    Pane,
    /// A pane in the allocator's initial tab, eligible to run `eon run -- COMMAND`.
    InitialPane,
    /// The tab's Files pair (EON-C18): `quick` starts it on quick search, and
    /// `pending` marks the pair of a pending tab until that tab commits.
    Files {
        argv: Vec<OsString>,
        quick: bool,
        pending: bool,
    },
    Tool(Vec<OsString>),
    Editor(PreparedCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionEnd {
    Exited,
    /// Stopped by a tab or pane close request.
    Closed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SessionOperation {
    Start {
        /// Exact candidate topology before the management record can be created.
        proposal: Option<Box<StartProposal>>,
        session: Session,
        directory: PathBuf,
        command: LaunchCommand,
        /// The owning tab of a popup terminal, exported to it as `EON_TAB`.
        tab: Option<String>,
    },
    Stop(String),
    RevealFiles {
        session: Session,
        target: RevealPath,
        fresh: bool,
    },
    /// Moves the hidden Files pair `session` to its tab's `directory` as it
    /// is shown (EON-C10). The show goes on whether or not it moves.
    MoveFiles {
        session: Session,
        directory: PathBuf,
    },
    /// Clears (`pending: false`) or restores (`pending: true`) the pending
    /// mark of the pair `session`, which recovery reads to stop a pending
    /// tab's pair (EON-C18). A commit clears it before anything changes and is
    /// refused when it cannot; a pick whose first pane fails restores it.
    MarkPair {
        session: String,
        pending: bool,
    },
}

/// Prepared live-Editor reuse whose RPC runs off the supervisor loop thread.
#[derive(Debug)]
pub(crate) struct EditReuse {
    pub(crate) request_id: String,
    pub(crate) workspace: String,
    pub(crate) tab: String,
    pub(crate) popup: String,
    pub(crate) endpoint: PathBuf,
    pub(crate) file: PathBuf,
    pub(crate) kind: super::editor::ListenerKind,
    pub(crate) key: PopupKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pane {
    id: String,
    session: Session,
    pinned_name: Option<String>,
    tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Popup {
    id: String,
    entry: String,
    session: Session,
    launch_directory: PathBuf,
}

/// A tab's selected column and one column's expanded pane before a caller's
/// pane action took them.
struct Selection {
    tab: String,
    column: Option<usize>,
    expanded: (usize, usize),
}

/// One accordion of panes; `expanded` indexes the pane it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Column {
    panes: Vec<Pane>,
    expanded: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Tab {
    id: String,
    directory: PathBuf,
    pending: bool,
    /// Side-by-side columns; `selected_column` is set exactly when this is nonempty.
    columns: Vec<Column>,
    selected_column: Option<usize>,
    popups: Vec<Popup>,
    selected_popup: Option<String>,
    recent_popups: Vec<String>,
    /// The popup a shown transient popup covers, shown again when it ends.
    covered_popup: Option<String>,
}

impl Tab {
    fn show_popup(&mut self, id: String, transient: bool) {
        if self.selected_popup.as_deref() != Some(&id) {
            self.recent_popups.retain(|recent| recent != &id);
            self.recent_popups.insert(0, id.clone());
            let covered = self.selected_popup.replace(id);
            self.covered_popup = covered.filter(|_| transient);
        }
    }

    fn preferred_popup(&self, mut eligible: impl FnMut(&Popup) -> bool) -> Option<&Popup> {
        self.popups
            .iter()
            .filter(|popup| eligible(popup))
            .min_by_key(|popup| {
                self.recent_popups
                    .iter()
                    .position(|id| id == &popup.id)
                    .unwrap_or(self.recent_popups.len())
            })
    }

    fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.columns.iter().flat_map(|column| &column.panes)
    }

    fn find_pane(&self, matches: impl Fn(&Pane) -> bool) -> Option<(usize, usize)> {
        self.columns.iter().enumerate().find_map(|(column, item)| {
            item.panes
                .iter()
                .position(&matches)
                .map(|pane| (column, pane))
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IdAllocator {
    runtime: PathBuf,
    limit: usize,
    next_workspace: usize,
    next_tab: usize,
    next_pane: usize,
    next_session: usize,
    next_popup: usize,
    /// The initial tab's first pane still owns terminal-1 (orbit.sock)
    /// after its Files pair advanced the ordinary terminal counter.
    first_reserved: bool,
}

impl IdAllocator {
    pub(crate) fn new(runtime: PathBuf, range: usize) -> Result<Self, String> {
        let first = range
            .checked_mul(IDS_PER_SUPERVISOR)
            .and_then(|base| base.checked_add(1))
            .ok_or("capacity: workspace identity range overflow")?;
        let limit = first
            .checked_add(IDS_PER_SUPERVISOR)
            .ok_or("capacity: workspace identity range overflow")?;
        Ok(Self {
            runtime,
            limit,
            next_workspace: first,
            next_tab: first,
            next_pane: first,
            next_session: 1,
            next_popup: first,
            first_reserved: false,
        })
    }

    fn check_pane_start(&self) -> Result<(), Failure> {
        self.check_pane_identity()?;
        if self.next_session == usize::MAX {
            return Err(action_error(
                "capacity",
                "session exhausted terminal identities",
            ));
        }
        Ok(())
    }

    fn check_pane_identity(&self) -> Result<(), Failure> {
        if self.next_pane >= self.limit {
            return Err(action_error(
                "capacity",
                "session exhausted pane identities",
            ));
        }
        Ok(())
    }

    fn is_initial_tab(&self, tab: &str) -> bool {
        tab_number(tab) == Some(self.limit - IDS_PER_SUPERVISOR)
    }

    /// The next pane's terminal, past any number a launch still holds.
    fn pane_session(&mut self, tab: &str) -> Result<(usize, Session), Failure> {
        self.skip_held(self.is_initial_tab(tab))
    }

    fn commit_pane_session(&mut self, number: usize, initial: bool) {
        if number == self.next_session {
            self.next_session += 1;
        }
        if initial {
            self.first_reserved = false;
        }
    }

    /// Skip terminal-1 so it stays available to the initial tab's first pane.
    fn popup_session(&mut self) -> Result<Session, Failure> {
        if self.next_session == 1 {
            self.next_session = 2;
            self.first_reserved = true;
        }
        self.skip_held(false).map(|(_, session)| session)
    }

    /// Advances past every terminal number whose launch still holds it (EON-C15).
    fn skip_held(&mut self, initial: bool) -> Result<(usize, Session), Failure> {
        let mut first = initial && self.first_reserved;
        loop {
            let held = if first { 1 } else { self.next_session };
            let endpoint = terminal_endpoint(&self.runtime, held);
            // A launch that cannot be inspected fails this start, never the scan.
            let inspect = |e| {
                action_error(
                    "terminal-start",
                    format!("cannot inspect terminal-{held}'s launch: {e}"),
                )
            };
            if !super::sessions::launch_holds_number(&endpoint).map_err(inspect)? {
                let id = format!("terminal-{held}");
                return Ok((held, Session { id, endpoint }));
            }
            if first {
                first = false;
            } else {
                let full = || action_error("capacity", "session exhausted terminal identities");
                self.next_session = self
                    .next_session
                    .checked_add(1)
                    .filter(|&next| next != usize::MAX)
                    .ok_or_else(full)?;
            }
        }
    }
}

/// The presentation endpoint of `terminal-N` under `runtime`: terminal-1, the
/// window's first terminal, serves `orbit.sock`.
pub(crate) fn terminal_endpoint(runtime: &Path, number: usize) -> PathBuf {
    runtime.join(if number == 1 {
        "orbit.sock".into()
    } else {
        format!("terminal-{number}.sock")
    })
}

/// Supervisor-wide admission, identities and replay protection; topology stays local.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceSet {
    recovery: Option<eon_workspace_protocol::v53::Recovery>,
    registry: Option<Registry>,
    workspaces: Vec<Workspace>,
    shown: usize,
    input_locked: bool,
    ids: IdAllocator,
    recent_inspections: VecDeque<String>,
    recent_mutations: VecDeque<String>,
    in_flight: Option<String>,
    /// Every live workspace once, most recently shown first, so the shown one leads.
    recent_workspaces: VecDeque<String>,
}

impl WorkspaceSet {
    /// A Start may have reserved a new member or slot that no client may use yet.
    pub(crate) fn with_proposal(&self, proposal: &StartProposal) -> Self {
        let mut next = self.clone();
        if let Some(member) = next
            .workspaces
            .iter_mut()
            .find(|m| m.id == proposal.workspace.id)
        {
            *member = proposal.workspace.clone();
        } else {
            next.recent_workspaces
                .push_back(proposal.workspace.id.clone());
            next.workspaces.push(proposal.workspace.clone());
        }
        next
    }

    /// Carry the independently served requests and their acknowledged selections
    /// into the action's final layout, including when its Start fails.
    pub(crate) fn merge_start_clients(&mut self, served: &Self, focus: &[(String, String)]) {
        for id in served
            .recent_mutations
            .iter()
            .chain(&served.recent_inspections)
        {
            self.copy_publication_request(served, id);
        }
        if focus.is_empty() {
            return;
        }
        for (member, tab_id) in focus {
            let Some(source) = served.workspaces.iter().find(|w| w.id == *member) else {
                continue;
            };
            let Some(target) = self.workspaces.iter_mut().find(|w| w.id == *member) else {
                continue;
            };
            let Some(old) = source.tabs.iter().find(|t| t.id == *tab_id) else {
                continue;
            };
            let Some(tab) = target.tabs.iter_mut().find(|t| t.id == *tab_id) else {
                continue;
            };
            let selected = old
                .selected_column
                .map(|n| &old.columns[n].panes[old.columns[n].expanded].id);
            if let Some(id) = selected
                && let Some((column, pane)) = tab.find_pane(|p| &p.id == id)
            {
                tab.selected_column = Some(column);
                tab.columns[column].expanded = pane;
            }
            tab.selected_popup = old
                .selected_popup
                .clone()
                .filter(|id| tab.popups.iter().any(|p| p.id == *id));
            tab.covered_popup = old
                .covered_popup
                .clone()
                .filter(|id| tab.popups.iter().any(|p| p.id == *id));
            let mut recent = old
                .recent_popups
                .iter()
                .filter(|id| tab.popups.iter().any(|p| p.id == ***id))
                .cloned()
                .collect::<Vec<_>>();
            for id in &tab.recent_popups {
                if !recent.contains(id) {
                    recent.push(id.clone());
                }
            }
            tab.recent_popups = recent;
            if let Some(active) = source.tabs.get(source.active)
                && let Some(index) = target.tabs.iter().position(|t| t.id == active.id)
            {
                target.active = index;
            }
        }
        let shown = &served.workspaces[served.shown].id;
        if let Some(index) = self.workspaces.iter().position(|w| w.id == *shown) {
            self.show(index);
        }
    }

    /// Whether the allocator's initial tab is still pending its first pane.
    pub(crate) fn initial_tab_pending(&self) -> bool {
        self.ids.first_reserved
            && self
                .workspaces
                .iter()
                .flat_map(|workspace| &workspace.tabs)
                .any(|tab| tab.pending && self.ids.is_initial_tab(&tab.id))
    }

    pub(super) fn settle_initial_reservation(&mut self) -> bool {
        let pending = self
            .workspaces
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .any(|tab| tab.pending && self.ids.is_initial_tab(&tab.id));
        self.ids.first_reserved &= pending;
        pending
    }

    #[cfg(test)]
    pub(crate) fn pending(
        runtime: PathBuf,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<Self, String> {
        let registry =
            Registry::in_test_directory(super::supervisor::temporary_directory().join("sessions"));
        let registration = registry.create(None).unwrap();
        Self::registered_pending(
            Some(registry),
            registration,
            IdAllocator::new(runtime, 0)?,
            directory,
            home,
            catalog,
            true,
            prepare,
            operate,
        )
        .map(|(set, _)| set)
    }

    #[cfg(test)]
    fn insert_pending(
        &mut self,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), String> {
        let registration = self.registry.as_ref().unwrap().create(None).unwrap();
        self.insert_registered_pending(
            registration,
            directory,
            home,
            catalog,
            true,
            prepare,
            operate,
        )
        .map(|_| ())
    }

    #[cfg(test)]
    pub(crate) fn with_recovered_sessions(
        runtime: PathBuf,
        directory: PathBuf,
        home: Option<PathBuf>,
        sessions: Vec<(usize, Session)>,
        catalog: PopupCatalog,
    ) -> Result<Self, String> {
        let registry =
            Registry::in_test_directory(super::supervisor::temporary_directory().join("sessions"));
        let registration = registry.create(None).unwrap();
        Self::registered_recovered(
            Some(registry),
            Some(registration),
            IdAllocator::new(runtime, 0)?,
            directory,
            home,
            sessions,
            catalog,
        )
    }

    #[expect(clippy::too_many_arguments, reason = "stage registry and popup")]
    pub(crate) fn registered_pending(
        registry: Option<Registry>,
        registration: Registration,
        ids: IdAllocator,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
        pair: bool,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(Self, Option<String>), String> {
        let mut set = Self {
            recovery: None,
            registry,
            workspaces: Vec::new(),
            shown: 0,
            input_locked: false,
            ids,
            recent_inspections: VecDeque::new(),
            recent_workspaces: VecDeque::new(),
            recent_mutations: VecDeque::new(),
            in_flight: None,
        };
        let unpaired = set.insert_registered_pending(
            registration,
            directory,
            home,
            catalog,
            pair,
            prepare,
            operate,
        )?;
        Ok((set, unpaired))
    }

    fn pending_allowance(&self) -> Result<usize, Failure> {
        if self.workspaces.len() >= eon_workspace_protocol::v53::MAX_WORKSPACES {
            return Err(action_error(
                "session-limit",
                "a window holds at most 32 sessions",
            ));
        }
        if self.ids.next_workspace >= self.ids.limit
            || self.ids.next_tab >= self.ids.limit
            || self.ids.next_pane >= self.ids.limit
            || self.ids.next_session == usize::MAX
            || self.ids.next_popup >= self.ids.limit
        {
            return Err(action_error(
                "capacity",
                "session exhausted local identities",
            ));
        }
        let allowance = MAX_SESSIONS
            - self
                .workspaces
                .iter()
                .map(Workspace::session_count)
                .sum::<usize>();
        if allowance == 0 {
            return Err(action_error(
                "capacity",
                format!("window is limited to {MAX_SESSIONS} terminals"),
            ));
        }
        Ok(allowance)
    }

    #[expect(clippy::too_many_arguments, reason = "identity and command owners")]
    fn insert_registered_pending(
        &mut self,
        registration: Registration,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
        pair: bool,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<Option<String>, String> {
        let allowance = self.pending_allowance().map_err(|error| error.detail)?;
        let (workspace, unpaired) = Workspace::pending(
            registration,
            &mut self.ids,
            allowance,
            directory,
            home,
            catalog,
            pair,
            prepare,
            operate,
        )?;
        self.ids.next_workspace += 1;
        self.ids.next_tab += 1;
        self.recent_workspaces.push_back(workspace.id.clone());
        self.workspaces.push(workspace);
        Ok(unpaired)
    }

    /// C38 already created this ID. Leave its tab addressable so the caller
    /// can start a pane in this exact session after storage becomes writable.
    pub(crate) fn retain_failed_registration(&mut self, registration: Registration) {
        if self
            .workspaces
            .iter()
            .any(|workspace| workspace.persistent_id.as_ref() == Some(&registration.id))
        {
            return;
        }
        let shown = &self.workspaces[self.shown];
        let Some(home) = shown.home.clone() else {
            return;
        };
        let mut member = Workspace::pending_member(
            registration,
            &self.ids,
            home.clone(),
            Some(home),
            shown.catalog.clone(),
        );
        member.tabs[0].pending = false;
        member
            .recovered
            .saved_empty_tabs
            .insert(member.tabs[0].id.clone());
        self.ids.next_workspace += 1;
        self.ids.next_tab += 1;
        self.recent_workspaces.push_back(member.id.clone());
        self.workspaces.insert(self.shown + 1, member);
    }

    pub(crate) fn registered_recovered(
        registry: Option<Registry>,
        registration: Option<Registration>,
        mut ids: IdAllocator,
        directory: PathBuf,
        home: Option<PathBuf>,
        sessions: Vec<(usize, Session)>,
        catalog: PopupCatalog,
    ) -> Result<Self, String> {
        let next_session = sessions
            .last()
            .ok_or("cannot recover an empty session")?
            .0
            .saturating_add(1);
        if sessions.len() > ids.limit.saturating_sub(ids.next_pane) {
            return Err("capacity: recovered panes exceed identity range".into());
        }
        let workspace = Workspace::with_recovered_sessions(
            registration,
            &mut ids,
            directory,
            home,
            sessions,
            catalog,
        );
        ids.next_workspace += 1;
        ids.next_tab += 1;
        ids.next_session = next_session;
        let recent_workspaces = VecDeque::from([workspace.id.clone()]);
        Ok(Self {
            recovery: None,
            registry,
            workspaces: vec![workspace],
            shown: 0,
            input_locked: false,
            ids,
            recent_inspections: VecDeque::new(),
            recent_workspaces,
            recent_mutations: VecDeque::new(),
            in_flight: None,
        })
    }

    pub(crate) fn prepare_registration(
        &self,
        request_id: &str,
        caller: Option<&str>,
        action: &Action,
    ) -> Result<Operation, Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        match action {
            Action::Workspace(WorkspaceAction::NewWorkspace { name, .. }) => {
                if let Some(name) = name {
                    eon_workspace_protocol::v53::validate_workspace_name(name)
                        .map_err(|error| action_error("malformed-action", error.to_string()))?;
                }
                self.pending_allowance()?;
                let home = self.workspaces[self.shown].home.as_ref().ok_or_else(|| {
                    action_error(
                        "invalid-directory",
                        "cannot resolve the current user home directory",
                    )
                })?;
                validated_directory(home.as_os_str().as_bytes().to_vec())?;
                Ok(Operation::Create { name: name.clone() })
            }
            Action::Workspace(WorkspaceAction::RenameWorkspace { workspace, name }) => {
                if !name.is_empty() {
                    eon_workspace_protocol::v53::validate_workspace_name(name)
                        .map_err(|error| action_error("malformed-action", error.to_string()))?;
                }
                let target = workspace
                    .as_ref()
                    .map(|target| self.resolve_workspace(target))
                    .transpose()?
                    .unwrap_or(index);
                let id = self.workspaces[target]
                    .persistent_id
                    .clone()
                    .ok_or_else(|| {
                        action_error(
                            "session-registry",
                            "recovered session has no confirmed registration",
                        )
                    })?;
                Ok(Operation::Rename {
                    id,
                    name: (!name.is_empty()).then(|| name.clone()),
                })
            }
            _ => Err(action_error(
                "malformed-action",
                "action does not mutate the registry",
            )),
        }
    }

    #[cfg(test)]
    pub(crate) fn registry(&self) -> &Registry {
        self.registry.as_ref().unwrap()
    }

    pub(crate) fn reserve_registration(&mut self, request_id: &str) -> Result<(), Failure> {
        self.reject_duplicate(request_id)?;
        if self.in_flight.is_some() {
            return Err(super::session_registry::Failure::busy().into_control());
        }
        self.in_flight = Some(request_id.to_owned());
        Ok(())
    }

    pub(crate) fn release_registration(&mut self, request_id: &str) {
        if self.in_flight.as_deref() == Some(request_id) {
            self.in_flight = None;
        }
    }

    pub(crate) fn remember_registration(&mut self, request_id: &str) {
        if !self.recent_mutations.iter().any(|id| id == request_id) {
            self.remember(request_id, true);
        }
    }

    pub(crate) fn registered_recovery(&mut self, target: &str, result: Completion) {
        let Some(workspace) = self
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.id == target && workspace.persistent_id.is_none())
        else {
            return;
        };
        match result {
            Ok(Some(record))
                if workspace
                    .recovered
                    .expected_registration
                    .as_ref()
                    .is_none_or(|id| id == &record.id) =>
            {
                workspace.persistent_id = Some(record.id);
                workspace.name = record.name;
                workspace.registration_error = None;
            }
            Ok(_) => {
                workspace.registration_error = Some(action_error(
                    "session-registry",
                    "recovered registration is missing",
                ))
            }
            Err(error) => {
                if let Some(reserved) = &error.reserved_id {
                    workspace.recovered.registration_due = true;
                    workspace
                        .recovered
                        .expected_registration
                        .get_or_insert_with(|| reserved.clone());
                }
                workspace.registration_error = Some(error.into_control());
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn exhaust_pane_ids(&mut self) {
        self.ids.next_pane = self.ids.limit;
    }

    #[cfg(test)]
    pub(crate) fn dispatch(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        action: Action,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        // State tests execute prepared I/O directly; supervisor tests exercise the worker.
        let registration = if matches!(
            action,
            Action::Workspace(
                WorkspaceAction::NewWorkspace { .. } | WorkspaceAction::RenameWorkspace { .. }
            )
        ) {
            let operation = self.prepare_registration(request_id, caller, &action)?;
            match self.registry.as_ref().unwrap().perform(operation) {
                Ok(mut records) => records.pop(),
                Err(error) => {
                    if error.reserved_id.is_some()
                        || error.publication == super::session_registry::Publication::Uncertain
                    {
                        self.remember_registration(request_id);
                    }
                    return Err(error.into_control());
                }
            }
        } else {
            None
        };
        self.apply_action(request_id, caller, action, registration, prepare, operate)
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.snapshot_in(None).expect("the shown workspace exists")
    }

    pub(crate) fn caller_workspace_id(
        &self,
        caller: Option<&str>,
    ) -> Result<Option<String>, Failure> {
        let index = self.caller_workspace(caller)?;
        Ok(caller.map(|_| self.workspaces[index].id.clone()))
    }

    pub(crate) fn snapshot_in(&self, id: Option<&str>) -> Result<Snapshot, Failure> {
        let index = match id {
            Some(id) => self
                .workspaces
                .iter()
                .position(|workspace| workspace.id == id)
                .ok_or_else(|| {
                    action_error("unknown-session", format!("session {id} is not live"))
                })?,
            None => self.shown,
        };
        let mut snapshot = self.workspaces[index].snapshot();
        snapshot.recovery.clone_from(&self.recovery);
        snapshot.input_locked = self.input_locked;
        snapshot.active_workspace = self.workspaces[self.shown].id.clone();
        snapshot.workspaces = self
            .workspaces
            .iter()
            .map(|workspace| eon_workspace_protocol::v53::WorkspaceInfo {
                id: workspace.id.clone(),
                persistent_id: workspace
                    .persistent_id
                    .as_ref()
                    .map(|id| format!("ps-{id}")),
                registration_error: workspace.registration_error.clone(),
                name: workspace.name.clone(),
                tab_count: workspace.tabs.len(),
                // The attention owner sets each rollup.
                attention: None,
                recency: self
                    .recent_workspaces
                    .iter()
                    .position(|recent| *recent == workspace.id)
                    .expect("every live workspace has a recency") as u8,
            })
            .collect();
        Ok(snapshot)
    }

    /// Every workspace's own snapshot in window order, each naming the shown
    /// one, for the attention owner (EON-C31, EON-C33). Each lists only its own
    /// workspace, so none is a valid EONW reply.
    pub(crate) fn snapshots(&self) -> Vec<Snapshot> {
        let shown = &self.workspaces[self.shown].id;
        self.workspaces
            .iter()
            .map(|workspace| {
                let mut snapshot = workspace.snapshot();
                snapshot.recovery.clone_from(&self.recovery);
                snapshot.input_locked = self.input_locked;
                snapshot.active_workspace = shown.clone();
                snapshot
            })
            .collect()
    }

    pub(crate) fn has_sessions(&self) -> bool {
        self.workspaces.iter().any(|workspace| {
            workspace
                .sessions()
                .any(|terminal| !terminal.endpoint.as_os_str().is_empty())
        })
    }

    pub(crate) fn pane_sessions(&self) -> Vec<Session> {
        self.workspaces
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .flat_map(|tab| &tab.columns)
            .flat_map(|column| &column.panes)
            .filter(|pane| !pane.session.endpoint.as_os_str().is_empty())
            .map(|pane| pane.session.clone())
            .collect()
    }

    pub(crate) fn runtime_directory(&self) -> &Path {
        &self.ids.runtime
    }

    /// Each tab's Files pair terminal, and whether its tab shows it (EON-C18).
    pub(crate) fn pairs(&self) -> impl Iterator<Item = (&str, bool)> {
        self.workspaces
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .flat_map(|tab| {
                tab.popups
                    .iter()
                    .filter(|popup| popup.entry == FILES_ENTRY)
                    .map(move |popup| {
                        (
                            popup.session.id.as_str(),
                            tab.selected_popup.as_deref() == Some(&popup.id),
                        )
                    })
            })
    }

    /// The terminals of pending tabs' pairs. Lifecycle inspection and Stop
    /// do not count them: each is a popup, not a durable terminal (EON-C18).
    pub(crate) fn pending_pair_sessions(&self) -> Vec<String> {
        self.workspaces
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .filter(|tab| tab.pending)
            .flat_map(|tab| &tab.popups)
            .map(|popup| popup.session.id.clone())
            .collect()
    }

    /// Every pane and popup terminal of the window, in every workspace.
    fn terminal_targets(&self) -> impl Iterator<Item = TerminalTarget> + '_ {
        self.workspaces.iter().flat_map(|workspace| {
            workspace.tabs.iter().flat_map(move |tab| {
                let target = move |id, session: &Session| TerminalTarget {
                    workspace: workspace.id.clone(),
                    tab: tab.id.clone(),
                    id,
                    terminal: session.id.clone(),
                };
                tab.panes()
                    .map(move |pane| target(TargetId::Pane(pane.id.clone()), &pane.session))
                    .chain(tab.popups.iter().map(move |popup| {
                        target(TargetId::Popup(popup.id.clone()), &popup.session)
                    }))
            })
        })
    }

    /// The pane or popup `id` in any workspace of the window, shown or hidden
    /// (EON-C35, EON-C36). Accepts `request_id` as an inspection or, when
    /// `mutating`, a mutation, under the same replay protection as other
    /// requests; it changes no workspace state.
    pub(crate) fn terminal_target(
        &mut self,
        request_id: &str,
        mutating: bool,
        id: &str,
    ) -> Result<TerminalTarget, Failure> {
        self.reject_duplicate(request_id)?;
        let target = self.find_terminal_target(id)?;
        self.remember(request_id, mutating);
        Ok(target)
    }

    /// The pane or popup `id` in any workspace of the window.
    fn find_terminal_target(&self, id: &str) -> Result<TerminalTarget, Failure> {
        self.terminal_targets()
            .find(|target| matches!(&target.id, TargetId::Pane(item) | TargetId::Popup(item) if item == id))
            .ok_or_else(|| {
                action_error(
                    "unknown-target",
                    format!("no pane or popup {id} is live in this window"),
                )
            })
    }

    pub(crate) fn shown_terminal(&self) -> Option<(String, String)> {
        let workspace = &self.workspaces[self.shown];
        workspace.shown_terminal(workspace.active)
    }

    /// The reported terminal must still be this window's shown keyboard target.
    pub(crate) fn focused_target(&self, terminal: &str) -> Option<TerminalTarget> {
        let workspace = &self.workspaces[self.shown];
        let tab = &workspace.tabs[workspace.active];
        let selected = if let Some(id) = &tab.selected_popup {
            &tab.popups.iter().find(|popup| &popup.id == id)?.session.id
        } else {
            let column = tab.columns.get(tab.selected_column?)?;
            &column.panes.get(column.expanded)?.session.id
        };
        (selected == terminal)
            .then(|| self.session_target(terminal))
            .flatten()
    }

    /// The pane or popup that runs terminal `session`.
    pub(crate) fn session_target(&self, session: &str) -> Option<TerminalTarget> {
        self.terminal_targets()
            .find(|target| target.terminal == session)
    }

    pub(crate) fn window_name(&self) -> String {
        let workspace = &self.workspaces[self.shown];
        let directory = &workspace.tabs[workspace.active].directory;
        let name = workspace.name.clone().unwrap_or_else(|| {
            if workspace.home.as_ref() == Some(directory) {
                "~".into()
            } else {
                directory
                    .file_name()
                    .unwrap_or(directory.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            }
        });
        name.chars()
            .map(|character| {
                if eon_workspace_protocol::v53::pane_label_character(character) {
                    character
                } else {
                    '\u{fffd}'
                }
            })
            .take(eon_workspace_protocol::v53::MAX_WINDOW_NAME_CHARS)
            .collect()
    }

    pub(crate) fn home(&self) -> Option<&Path> {
        self.workspaces
            .first()
            .and_then(|workspace| workspace.home.as_deref())
    }

    fn resolve_workspace(&self, target: &WorkspaceTarget) -> Result<usize, Failure> {
        resolve_target(
            self.workspaces.iter().map(|workspace| {
                (
                    workspace.id.as_str(),
                    workspace.name.as_deref(),
                    workspace.persistent_id.as_deref(),
                )
            }),
            target,
        )
    }

    pub(crate) fn inspected_workspace_id(
        &self,
        target: &WorkspaceTarget,
    ) -> Result<String, Failure> {
        Ok(self.workspaces[self.resolve_workspace(target)?].id.clone())
    }

    fn show(&mut self, index: usize) {
        self.shown = index;
        let id = &self.workspaces[index].id;
        self.recent_workspaces.retain(|recent| recent != id);
        self.recent_workspaces.push_front(id.clone());
    }

    fn prune_empty(&mut self) {
        if self.workspaces.len() == 1 {
            return;
        }
        let shown = self.workspaces[self.shown].id.clone();
        // Keep one owner until the supervisor returns Ended.
        let keep_last = !self.has_sessions();
        self.workspaces.retain(|workspace| {
            workspace.session_count() != 0
                || workspace
                    .tabs
                    .iter()
                    .any(|tab| workspace.recovered.saved_empty_tabs.contains(&tab.id))
                || keep_last && workspace.id == shown
        });
        self.recent_workspaces
            .retain(|id| self.workspaces.iter().any(|workspace| workspace.id == *id));
        self.shown = self
            .workspaces
            .iter()
            .position(|workspace| workspace.id == shown)
            .or_else(|| {
                self.recent_workspaces.front().and_then(|id| {
                    self.workspaces
                        .iter()
                        .position(|workspace| workspace.id == *id)
                })
            })
            .unwrap_or(0);
    }

    pub(crate) fn prepare_close_workspace(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        target: &WorkspaceTarget,
    ) -> Result<Vec<String>, Failure> {
        self.reject_duplicate(request_id)?;
        self.caller_workspace(caller)?;
        let index = self.resolve_workspace(target)?;
        let sessions: Vec<String> = self.workspaces[index]
            .sessions()
            .map(|session| session.id.clone())
            .collect();
        self.workspaces[index].recovered.saved_empty_tabs.clear();
        self.remember(request_id, true);
        if sessions.is_empty() {
            self.prune_empty();
        }
        Ok(sessions)
    }

    fn caller_workspace(&self, caller: Option<&str>) -> Result<usize, Failure> {
        match caller {
            None => Ok(self.shown),
            Some(id) => self
                .workspaces
                .iter()
                .position(|workspace| workspace.sessions().any(|session| session.id == id))
                .ok_or_else(|| {
                    action_error(
                        "unknown-caller",
                        "the calling terminal is not part of this session",
                    )
                }),
        }
    }

    pub(crate) fn owns_session(&self, session: &Session) -> bool {
        self.workspaces
            .iter()
            .any(|workspace| workspace.sessions().any(|item| item == session))
    }

    fn allowance(&self, index: usize) -> usize {
        MAX_SESSIONS
            - self
                .workspaces
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, workspace)| workspace.session_count())
                .sum::<usize>()
    }

    /// A direct attention focus crosses the caller's boundary only for another live tab.
    pub(crate) fn attention_destination(&self, caller: Option<&str>, tab: &str) -> Option<&str> {
        let caller = self.caller_workspace(caller).ok()?;
        self.workspaces
            .iter()
            .enumerate()
            .find(|(index, workspace)| {
                *index != caller && workspace.tabs.iter().any(|item| item.id == tab)
            })
            .map(|(_, workspace)| workspace.id.as_str())
    }

    pub(crate) fn edit(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        file: Vec<u8>,
        mut prepare: impl FnMut(
            &Path,
            &Path,
            Option<&Path>,
            bool,
        ) -> Result<super::editor::EditCommand, Failure>,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<Option<EditReuse>, Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        let allowance = self.allowance(index);
        // An exchange can execute despite a lost reply: never replay its request ID.
        self.remember(request_id, true);
        let workspace = &mut self.workspaces[index];
        let (target, pane) = workspace.caller_tab(caller)?;
        workspace.require_established(target)?;
        let file = PathBuf::from(OsString::from_vec(file));
        let live = workspace.tabs[target]
            .popups
            .iter()
            .find(|popup| popup.entry == "editor")
            .cloned();
        if let Some(popup) = &live
            && let Some(reason) = workspace.recovered.reason(&popup.id)
        {
            return Err(action_error(
                "unavailable",
                format!("Editor {} is stopped: {}", popup.id, reason.as_str()),
            ));
        }
        let available = workspace.definition("editor").is_ok();
        let command = prepare(
            &workspace.tabs[target].directory,
            &file,
            live.as_ref().map(|popup| popup.session.endpoint.as_path()),
            available,
        )?;
        let mut command = match command {
            super::editor::EditCommand::Reuse(kind) => {
                let popup = live.ok_or_else(|| {
                    action_error("editor-unavailable", "Editor is no longer live")
                })?;
                let key = workspace.definition("editor")?.shortcut.clone();
                return Ok(Some(EditReuse {
                    request_id: request_id.to_owned(),
                    workspace: workspace.id.clone(),
                    tab: workspace.tabs[target].id.clone(),
                    popup: popup.id,
                    endpoint: popup.session.endpoint,
                    file,
                    kind,
                    key,
                }));
            }
            super::editor::EditCommand::Popup(command) => {
                let result = workspace.open_popup(
                    &mut self.ids,
                    allowance,
                    target,
                    "editor",
                    &mut |_, _| Ok(command.clone()),
                    &mut operate,
                    false,
                );
                self.prune_empty();
                return result.map(|()| None);
            }
            super::editor::EditCommand::Pane(command) => command,
        };
        command.argv.push(file.into_os_string());
        let previous = pane.map(|pane| workspace.select(target, pane));
        let result = workspace.create_pane(
            &mut self.ids,
            allowance,
            target,
            caller.is_some(),
            true,
            LaunchCommand::Tool(command.argv),
            &mut operate,
        );
        if result.is_err()
            && let Some(previous) = previous
        {
            workspace.restore(previous);
        }
        self.prune_empty();
        result.map(|()| None)
    }

    pub(crate) fn finish_edit_reuse(
        &mut self,
        r: &EditReuse,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let miss = || action_error("editor-unavailable", "Editor is no longer live");
        let ws = self
            .workspaces
            .iter_mut()
            .find(|w| w.id == r.workspace)
            .ok_or_else(miss)?;
        let target = ws
            .tabs
            .iter()
            .position(|t| t.id == r.tab)
            .ok_or_else(miss)?;
        if !ws.tabs[target].popups.iter().any(|p| {
            p.id == r.popup
                && p.session.endpoint == r.endpoint
                && !p.session.endpoint.as_os_str().is_empty()
        }) {
            return Err(miss());
        }
        if let Some(displaced) = ws.displaced_transient(target, Some(&r.popup))? {
            ws.stop_popup(target, displaced, &mut operate)?;
        }
        ws.tabs[target].show_popup(r.popup.clone(), false);
        Ok(())
    }

    pub(crate) fn apply_action(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        action: Action,
        registration: Option<Registration>,
        prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        if let Action::FocusAttention { tab, target } = &action
            && let Some(workspace) = self.attention_destination(caller, tab).map(str::to_owned)
        {
            return self.jump(request_id, caller, &workspace, tab, target);
        }
        let mutating = !matches!(
            action,
            Action::Workspace(WorkspaceAction::Inspect | WorkspaceAction::InspectWorkspace { .. })
        );
        match action {
            Action::InputLock(operation) => {
                self.input_locked = match operation {
                    InputLock::Unlock => false,
                    InputLock::Lock => true,
                    InputLock::Toggle => !self.input_locked,
                };
            }
            Action::RenamePane { pane, name, tag } => {
                let name = name.as_deref().map(str::trim);
                let tag = tag.as_deref().map(str::trim);
                eon_workspace_protocol::v53::validate_pane_rename(name, tag)
                    .map_err(|error| action_error("malformed-action", error.to_string()))?;
                let target = self.workspaces[index]
                    .tabs
                    .iter_mut()
                    .flat_map(|tab| &mut tab.columns)
                    .flat_map(|column| &mut column.panes)
                    .find(|target| target.id == pane)
                    .ok_or_else(|| {
                        action_error("unknown-pane", format!("pane {pane} is not live"))
                    })?;
                target.pinned_name = name.filter(|name| !name.is_empty()).map(str::to_owned);
                if let Some(tag) = tag {
                    target.tag = (!tag.is_empty()).then(|| tag.to_owned());
                }
            }
            Action::Workspace(WorkspaceAction::NewWorkspace { name, focus }) => {
                if let Some(name) = &name {
                    eon_workspace_protocol::v53::validate_workspace_name(name)
                        .map_err(|error| action_error("malformed-action", error.to_string()))?;
                }
                self.pending_allowance()?;
                let shown = &self.workspaces[self.shown];
                let home = shown.home.clone().ok_or_else(|| {
                    action_error(
                        "invalid-directory",
                        "cannot resolve the current user home directory",
                    )
                })?;
                let directory = validated_directory(home.as_os_str().as_bytes().to_vec())?;
                let catalog = shown.catalog.clone();
                let registration = registration.ok_or_else(|| {
                    action_error(
                        "session-registry",
                        "creation requires confirmed registration",
                    )
                })?;
                self.remember(request_id, true);
                let persistent_id = registration.id.clone();
                self.insert_registered_pending(
                    registration,
                    directory,
                    Some(home),
                    catalog,
                    true,
                    prepare,
                    operate,
                )
                .map_err(|detail| {
                    action_error(
                        "terminal-start",
                        format!("{detail}; registered persistent_id=ps-{persistent_id}"),
                    )
                })?;
                let workspace = self.workspaces.pop().expect("new workspace was inserted");
                let added = self.shown + 1;
                self.workspaces.insert(added, workspace);
                if focus {
                    self.show(added);
                }
                return Ok(());
            }
            Action::Workspace(WorkspaceAction::InspectWorkspace { workspace }) => {
                self.resolve_workspace(&workspace)?;
            }
            Action::Workspace(WorkspaceAction::SwitchWorkspace { workspace }) => {
                let target = self.resolve_workspace(&workspace)?;
                if target != self.shown {
                    self.show(target);
                }
            }
            Action::Workspace(WorkspaceAction::RenameWorkspace { workspace, name }) => {
                if !name.is_empty() {
                    eon_workspace_protocol::v53::validate_workspace_name(&name)
                        .map_err(|error| action_error("malformed-action", error.to_string()))?;
                }
                let target = workspace
                    .as_ref()
                    .map(|id| self.resolve_workspace(id))
                    .transpose()?
                    .unwrap_or(index);
                let registration = registration.ok_or_else(|| {
                    action_error("session-registry", "rename requires confirmed persistence")
                })?;
                if self.workspaces[target].persistent_id.as_deref()
                    != Some(registration.id.as_str())
                {
                    return Err(action_error(
                        "unknown-session",
                        "registered target left this window",
                    ));
                }
                self.workspaces[target].name = registration.name;
            }
            action => {
                let allowance = self.allowance(index);
                let result = self.workspaces[index].dispatch(
                    &mut self.ids,
                    allowance,
                    caller,
                    action,
                    prepare,
                    operate,
                );
                if mutating {
                    self.prune_empty();
                }
                result?;
            }
        }
        self.remember(request_id, mutating);
        Ok(())
    }

    /// A queue jump: the `FocusAttention` of `tab` and `target` in
    /// `workspace`, which then becomes the shown workspace (EON-C33). Also used by
    /// `FocusAttention` when its tab belongs to another workspace (EON-C31).
    pub(crate) fn jump(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        workspace: &str,
        tab: &str,
        target: &str,
    ) -> Result<(), Failure> {
        self.reject_duplicate(request_id)?;
        self.caller_workspace(caller)?;
        let index = self
            .workspaces
            .iter()
            .position(|item| item.id == workspace)
            .ok_or_else(|| {
                action_error(
                    "unknown-session",
                    format!("session {workspace} is not live"),
                )
            })?;
        self.workspaces[index].focus_attention(tab, target)?;
        self.show(index);
        self.remember(request_id, true);
        Ok(())
    }

    pub(crate) fn prepare_close_tab(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        tab: &str,
    ) -> Result<Vec<String>, Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        let sessions = self.workspaces[index].prepare_close_tab(tab)?;
        if sessions.is_empty() {
            self.prune_empty();
        }
        self.remember(request_id, true);
        Ok(sessions)
    }

    pub(crate) fn prepare_close_pane(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        pane: &str,
    ) -> Result<(Vec<String>, bool), Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        let sessions = self.workspaces[index].prepare_close_pane(caller, pane)?;
        self.remember(request_id, true);
        Ok(sessions)
    }

    pub(crate) fn prepare_close_column(
        &mut self,
        request_id: &str,
        caller: Option<&str>,
        pane: &str,
    ) -> Result<(Vec<String>, CloseEnd), Failure> {
        self.reject_duplicate(request_id)?;
        let index = self.caller_workspace(caller)?;
        let (sessions, whole_tab) = self.workspaces[index].prepare_close_column(caller, pane)?;
        let another_live = self
            .workspaces
            .iter()
            .flat_map(Workspace::sessions)
            .any(|terminal| {
                !terminal.endpoint.as_os_str().is_empty() && !sessions.contains(&terminal.id)
            });
        let end = if !another_live {
            CloseEnd::Window
        } else if whole_tab {
            CloseEnd::Session
        } else {
            CloseEnd::Column
        };
        self.remember(request_id, true);
        Ok((sessions, end))
    }

    pub(crate) fn session_ended(
        &mut self,
        id: &str,
        end: SessionEnd,
        operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let index = self
            .workspaces
            .iter()
            .position(|workspace| workspace.sessions().any(|session| session.id == id))
            .ok_or_else(|| {
                action_error(
                    "unknown-terminal",
                    format!("terminal {id} is not in the session"),
                )
            })?;
        let allowance = self.allowance(index);
        let result =
            self.workspaces[index].session_ended(&mut self.ids, allowance, id, end, operate);
        self.prune_empty();
        result
    }

    /// The tab whose last pane or sole visible body this end can remove.
    pub(super) fn paneless_after_end(&self, terminal: &str) -> Option<String> {
        self.workspaces
            .iter()
            .flat_map(|workspace| &workspace.tabs)
            .find_map(|tab| {
                if tab.pending {
                    return None;
                }
                let settle = match tab.columns.as_slice() {
                    [] => tab.popups.iter().any(|popup| {
                        popup.session.id == terminal
                            && tab.selected_popup.as_ref() == Some(&popup.id)
                    }),
                    [column] => {
                        matches!(column.panes.as_slice(), [pane] if pane.session.id == terminal)
                    }
                    _ => false,
                };
                (settle && !tab.popups.is_empty()).then(|| tab.id.clone())
            })
    }

    pub(super) fn paneless_dismissal(
        &self,
        caller: Option<&str>,
        action: &Action,
    ) -> Option<String> {
        let (tab, instance, toggled) = match action {
            Action::DismissPopup(target) => (&target.tab, Some(&target.instance), None),
            Action::InvokePopup {
                tab,
                entry,
                intent: InvokeIntent::Toggle,
                ..
            } => (tab, None, Some(entry)),
            _ => return None,
        };
        let workspace = &self.workspaces[self.caller_workspace(caller).ok()?];
        let index = workspace.tab_index(tab).ok()?;
        let tab = &workspace.tabs[index];
        let selected = tab.selected_popup.as_ref()?;
        let popup = tab.popups.iter().find(|popup| &popup.id == selected)?;
        let definition = workspace.definition(&popup.entry).ok()?;
        (!tab.pending
            && tab.columns.is_empty()
            && !definition.keep_alive
            && (instance == Some(selected)
                || toggled == Some(&popup.entry) && !workspace.retargets(index, popup, definition)))
        .then(|| tab.id.clone())
    }

    /// Selects a live survivor, or names the exact idle runs to stop before settling again.
    pub(super) fn settle_paneless(
        &mut self,
        affected: &[String],
        close_idle: bool,
        mut busy: impl FnMut(&str, &str) -> bool,
    ) -> Vec<String> {
        let mut stops = Vec::new();
        for workspace in &mut self.workspaces {
            for tab in workspace
                .tabs
                .iter_mut()
                .filter(|tab| !tab.pending && tab.columns.is_empty() && affected.contains(&tab.id))
            {
                let Some(winner) =
                    tab.preferred_popup(|popup| busy(&popup.session.id, &popup.entry))
                else {
                    if close_idle {
                        stops.extend(tab.popups.iter().map(|popup| popup.session.id.clone()));
                    }
                    continue;
                };
                let displaced = tab.popups.iter().find(|popup| {
                    popup.id != winner.id
                        && tab.selected_popup.as_ref() == Some(&popup.id)
                        && workspace
                            .catalog
                            .entries
                            .iter()
                            .any(|entry| entry.id == popup.entry && !entry.keep_alive)
                });
                if let Some(displaced) = displaced {
                    if close_idle {
                        stops.push(displaced.session.id.clone());
                    }
                } else {
                    tab.show_popup(winner.id.clone(), false);
                }
            }
        }
        stops
    }

    /// Dismisses every pending tab's pair, as presentation detachment does
    /// (EON-C18): each stays on as its tab's Files and the tab's first pane
    /// starts. Every pair is attempted; the first failure is returned, carrying
    /// every later failure's detail.
    pub(crate) fn dismiss_pending_pairs(
        &mut self,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let mut result: Result<(), Failure> = Ok(());
        for index in 0..self.workspaces.len() {
            for target in self.workspaces[index].pending_pairs() {
                let allowance = self.allowance(index);
                let dismissed = self.workspaces[index].dismiss_popup(
                    &mut self.ids,
                    allowance,
                    &target,
                    &mut operate,
                );
                // Every refusal is kept, so each pair left pending is named.
                result = match (result, dismissed) {
                    (Err(mut first), Err(next)) => {
                        first.detail = format!("{}; {}", first.detail, next.detail);
                        Err(first)
                    }
                    (Ok(()), dismissed) => dismissed,
                    (first, Ok(())) => first,
                };
            }
        }
        self.prune_empty();
        result
    }

    /// The terminal of the Files pair that invoking `entry` in `tab` of the
    /// caller's workspace acts on, and whether it is shown; none for other
    /// entries or a tab without a pair.
    pub(crate) fn pair(
        &self,
        caller: Option<&str>,
        tab: &str,
        entry: &str,
    ) -> Option<(String, bool)> {
        if !matches!(entry, PROJECT_ENTRY | FILES_ENTRY) {
            return None;
        }
        self.workspaces[self.caller_workspace(caller).ok()?].pair(tab)
    }

    /// The terminal of the Workspaces picker that toggling `entry` in `tab` of the caller's
    /// workspace would hide: the tab's selected popup, when `entry` runs the runtime's own
    /// picker. Its key confirms the highlighted row there instead (EON-C33). A picker launched in
    /// another directory than its tab's has none: the invocation relaunches it.
    pub(crate) fn shown_picker(
        &self,
        caller: Option<&str>,
        tab: &str,
        entry: &str,
    ) -> Option<String> {
        self.workspaces[self.caller_workspace(caller).ok()?].shown_picker(tab, entry)
    }

    /// Whether `entry` of the caller's workspace is a Scrollback popup.
    pub(crate) fn is_scrollback(&self, caller: Option<&str>, entry: &str) -> bool {
        self.caller_workspace(caller).is_ok_and(|index| {
            self.workspaces[index]
                .definition(entry)
                .is_ok_and(|definition| definition.command == PopupCommand::Scrollback)
        })
    }

    /// A Show check neither accepts the request nor prepares any command or I/O.
    pub(crate) fn preflight_popup_show(
        &self,
        request_id: &str,
        caller: Option<&str>,
        action: &Action,
    ) -> Result<(), Failure> {
        if matches!(
            action,
            Action::InvokePopup {
                intent: InvokeIntent::Show,
                ..
            }
        ) {
            self.reject_duplicate(request_id)?;
            self.workspaces[self.caller_workspace(caller)?].check_popup_show(action)?;
        }
        Ok(())
    }

    pub(crate) fn is_scrollback_popup(&self, caller: Option<&str>, id: &str) -> bool {
        self.caller_workspace(caller).is_ok_and(|index| {
            self.workspaces[index]
                .tabs
                .iter()
                .flat_map(|tab| &tab.popups)
                .any(|popup| popup.id == id && self.is_scrollback(caller, &popup.entry))
        })
    }

    /// The terminal invoking `entry` in `tab` of the caller's workspace
    /// would snapshot, as its pane or popup ID and its terminal: set only when
    /// `entry` is Scrollback and the invocation would open a new one in the
    /// active tab, or any addressed tab for Show (EON-C10).
    pub(crate) fn scrollback_source(
        &self,
        caller: Option<&str>,
        tab: &str,
        entry: &str,
        intent: InvokeIntent,
    ) -> Option<(String, String)> {
        if !self.is_scrollback(caller, entry) {
            return None;
        }
        let workspace = &self.workspaces[self.caller_workspace(caller).ok()?];
        let index = workspace.tabs.iter().position(|item| item.id == tab)?;
        let tab = &workspace.tabs[index];
        if (index != workspace.active && intent != InvokeIntent::Show)
            || tab.pending
            || tab.popups.iter().any(|popup| popup.entry == entry)
        {
            return None;
        }
        workspace.shown_terminal(index)
    }

    /// The pane or popup `id` that `eon pane history --edit` snapshots, and
    /// the Scrollback entry whose popup opens it over `id`'s tab: only the
    /// shown workspace's active tab, and only while that tab shows no
    /// Scrollback and no other transient popup, which opening it would stop
    /// (EON-C35, EON-C10). It changes nothing; the dispatch that opens the
    /// popup accepts `request_id`.
    pub(crate) fn scrollback_target(
        &self,
        request_id: &str,
        id: &str,
    ) -> Result<(TerminalTarget, String), Failure> {
        self.reject_duplicate(request_id)?;
        let target = self.find_terminal_target(id)?;
        let workspace = &self.workspaces[self.shown];
        let tab = &workspace.tabs[workspace.active];
        if target.workspace != workspace.id || target.tab != tab.id {
            return Err(action_error(
                "not-active",
                format!("{id} is not in the shown session's active tab"),
            ));
        }
        if tab.pending {
            return Err(action_error(
                "choose-directory-first",
                "choose the pending tab directory before opening a tool",
            ));
        }
        let entry = workspace
            .catalog
            .entries
            .iter()
            .find(|entry| entry.command == PopupCommand::Scrollback)
            .ok_or_else(|| action_error("unknown-popup", "the Scrollback popup is disabled"))?;
        if tab.popups.iter().any(|popup| popup.entry == entry.id) {
            return Err(action_error(
                "unavailable",
                format!("tab {} already shows a Scrollback popup", tab.id),
            ));
        }
        workspace.check_popup_displacement(workspace.active)?;
        Ok((target, entry.id.clone()))
    }

    /// A request served from a retained pre-publication view must stay deduplicated
    /// whether publication succeeds or rolls back.
    pub(crate) fn copy_publication_request(&mut self, served: &Self, id: &str) {
        if self.reject_duplicate(id).is_err() {
            return;
        }
        if served.recent_mutations.iter().any(|seen| seen == id) {
            self.remember(id, true);
        } else if served.recent_inspections.iter().any(|seen| seen == id) {
            self.remember(id, false);
        }
    }

    pub(crate) fn reject_duplicate(&self, request_id: &str) -> Result<(), Failure> {
        if self.in_flight.as_deref() == Some(request_id)
            || self
                .recent_mutations
                .iter()
                .chain(&self.recent_inspections)
                .any(|seen| seen == request_id)
        {
            Err(action_error(
                "duplicate-request",
                format!("request {request_id} was already accepted"),
            ))
        } else {
            Ok(())
        }
    }

    fn remember(&mut self, request_id: &str, mutating: bool) {
        // Inspections must not evict a mutation's replay protection.
        let recent = if mutating {
            &mut self.recent_mutations
        } else {
            &mut self.recent_inspections
        };
        if recent.len() == MAX_RECENT_REQUESTS {
            recent.pop_front();
        }
        recent.push_back(request_id.into());
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Workspace {
    recovered: recovery::SavedWorkspace,
    id: String,
    persistent_id: Option<String>,
    registration_error: Option<Failure>,
    name: Option<String>,
    catalog: PopupCatalog,
    home: Option<PathBuf>,
    tabs: Vec<Tab>,
    active: usize,
}

/// A launch carries its owning workspace, including the reserved slot. The
/// supervisor resolves run identities from its own leases at admission.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StartProposal {
    workspace: Workspace,
    pub(crate) first_pane_on_initial_tab: bool,
    // A committed intent consumes the allocated IDs even if Orbit fails to start.
    committed: std::sync::Arc<std::sync::OnceLock<()>>,
}

impl StartProposal {
    pub(crate) fn workspace_id(&self) -> &str {
        &self.workspace.id
    }
    fn new(workspace: Workspace, first_pane_on_initial_tab: bool) -> Self {
        Self {
            workspace,
            first_pane_on_initial_tab,
            committed: Default::default(),
        }
    }

    pub(crate) fn mark_committed(&self) {
        let _ = self.committed.set(());
    }

    pub(crate) fn session(
        &self,
        run: &dyn Fn(&str) -> Option<crate::checkpoint::Run>,
    ) -> crate::checkpoint::Result<crate::checkpoint::Session> {
        self.workspace.recovery_session(run)
    }

    pub(crate) fn registration_failure(&self) -> Option<Failure> {
        self.workspace.registration_error.clone().or_else(|| {
            self.workspace.persistent_id.is_none().then(|| {
                action_error(
                    "registry-busy",
                    "session registration has not been confirmed",
                )
            })
        })
    }
}

impl Workspace {
    #[expect(clippy::too_many_arguments, reason = "stage pane and paired popup")]
    fn pending(
        registration: Registration,
        ids: &mut IdAllocator,
        allowance: usize,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
        pair: bool,
        mut prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(Self, Option<String>), String> {
        let mut workspace = Self::pending_member(registration, ids, directory, home, catalog);
        // Without its pair, as for a launch `--dir` (EON-C18), t1 starts its
        // first pane at once; a pair that fails to start does the same, as
        // its dismissal would, and the caller gets why.
        let unpaired = pair
            .then(|| {
                workspace.open_popup(
                    ids,
                    allowance,
                    0,
                    FILES_ENTRY,
                    &mut prepare,
                    &mut operate,
                    true,
                )
            })
            .and_then(Result::err)
            .map(|failure| failure.detail);
        if !pair || unpaired.is_some() {
            workspace.tabs[0].pending = false;
            workspace.start_pane(ids, allowance, 0, &mut operate)?;
        }
        Ok((workspace, unpaired))
    }

    fn pending_member(
        registration: Registration,
        ids: &IdAllocator,
        directory: PathBuf,
        home: Option<PathBuf>,
        catalog: PopupCatalog,
    ) -> Self {
        Self {
            recovered: Default::default(),
            id: format!("s{}", ids.next_workspace),
            persistent_id: Some(registration.id),
            registration_error: None,
            name: registration.name,
            catalog,
            home,
            tabs: vec![Tab {
                id: format!("t{}", ids.next_tab),
                directory,
                pending: true,
                columns: Vec::new(),
                selected_column: None,
                popups: Vec::new(),
                selected_popup: None,
                recent_popups: Vec::new(),
                covered_popup: None,
            }],
            active: 0,
        }
    }

    fn with_recovered_sessions(
        registration: Option<Registration>,
        ids: &mut IdAllocator,
        directory: PathBuf,
        home: Option<PathBuf>,
        sessions: Vec<(usize, Session)>,
        catalog: PopupCatalog,
    ) -> Self {
        let panes = sessions
            .into_iter()
            .map(|(_, session)| {
                let id = format!("p{}", ids.next_pane);
                ids.next_pane += 1;
                Pane {
                    pinned_name: None,
                    tag: None,
                    id,
                    session,
                }
            })
            .collect::<Vec<_>>();
        Self {
            recovered: Default::default(),
            id: format!("s{}", ids.next_workspace),
            persistent_id: registration.as_ref().map(|record| record.id.clone()),
            registration_error: None,
            name: registration.and_then(|record| record.name),
            catalog,
            home,
            tabs: vec![Tab {
                id: format!("t{}", ids.next_tab),
                directory,
                pending: false,
                columns: vec![Column { panes, expanded: 0 }],
                selected_column: Some(0),
                popups: Vec::new(),
                selected_popup: None,
                recent_popups: Vec::new(),
                covered_popup: None,
            }],
            active: 0,
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: self.catalog.released_shortcuts,
            input_lock: self.catalog.input_lock.clone(),
            input_locked: false,
            // Runtime stamps identity at the public projection boundary.
            generation: String::new(),
            created_build: String::new(),
            active_build: String::new(),
            workspace: self.id.clone(),
            active_workspace: self.id.clone(),
            workspaces: vec![eon_workspace_protocol::v53::WorkspaceInfo {
                id: self.id.clone(),
                persistent_id: self.persistent_id.as_ref().map(|id| format!("ps-{id}")),
                registration_error: self.registration_error.clone(),
                name: self.name.clone(),
                tab_count: self.tabs.len(),
                attention: None,
                recency: 0,
            }],
            active_tab: self.tabs[self.active].id.clone(),
            geometry: self.catalog.geometry,
            entries: self
                .catalog
                .entries
                .iter()
                .map(|entry| SnapshotEntry {
                    id: entry.id.clone(),
                    label: entry.label.clone(),
                    shortcut: entry.shortcut.clone(),
                })
                .collect(),
            tabs: self
                .tabs
                .iter()
                .map(|tab| SnapshotTab {
                    id: tab.id.clone(),
                    directory: tab.directory.as_os_str().as_bytes().to_vec(),
                    pending: tab.pending,
                    inert: !tab.pending
                        && tab.columns.is_empty()
                        && tab
                            .popups
                            .iter()
                            .all(|popup| popup.session.endpoint.as_os_str().is_empty()),
                    selected_pane: tab.selected_column.map(|selected| {
                        let column = &tab.columns[selected];
                        column.panes[column.expanded].id.clone()
                    }),
                    selected_popup: tab.selected_popup.clone(),
                    columns: tab
                        .columns
                        .iter()
                        .map(|column| SnapshotColumn {
                            panes: column
                                .panes
                                .iter()
                                .map(|pane| SnapshotPane {
                                    label: super::pane_labels::compose(
                                        &pane.id,
                                        true,
                                        pane.pinned_name.as_deref(),
                                        &super::pane_labels::Metadata::Unavailable,
                                        &tab.directory,
                                        self.home.as_deref(),
                                    ),
                                    pinned_name: pane.pinned_name.clone(),
                                    tag: pane.tag.clone(),
                                    id: pane.id.clone(),
                                    session: pane.session.id.clone(),
                                    endpoint: pane.session.endpoint.as_os_str().as_bytes().to_vec(),
                                    live: !pane.session.endpoint.as_os_str().is_empty(),
                                    stopped_reason: self.recovered.reason(&pane.id),
                                    attention: None,
                                })
                                .collect(),
                            expanded: column.panes[column.expanded].id.clone(),
                        })
                        .collect(),
                    popups: tab
                        .popups
                        .iter()
                        .map(|popup| SnapshotPopup {
                            id: popup.id.clone(),
                            entry: popup.entry.clone(),
                            saved_label: self.recovered.labels.get(&popup.id).cloned(),
                            launch_directory: self
                                .recovered
                                .labels
                                .contains_key(&popup.id)
                                .then(|| popup.launch_directory.as_os_str().as_bytes().to_vec()),
                            catalog_missing: self.definition(&popup.entry).is_err(),
                            stopped_reason: self.recovered.reason(&popup.id),
                            session: popup.session.id.clone(),
                            endpoint: popup.session.endpoint.as_os_str().as_bytes().to_vec(),
                            attention: None,
                        })
                        .collect(),
                    attention_rollup: None,
                })
                .collect(),
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: Sidebar::Off,
            attention_queue: Vec::new(),
        }
    }

    /// Applies one action. `caller` names the issuing terminal's session, whose
    /// tab and pane replace the active tab and its selection as the implicit
    /// target of pane create, edit and move actions and tab moves.
    fn dispatch(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        caller: Option<&str>,
        action: Action,
        mut prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        match &action {
            Action::InvokePopup {
                intent: InvokeIntent::Show,
                ..
            } => self.check_popup_show(&action)?,
            _ => check_popup_action(&self.snapshot(), &action)
                .map_err(|error| action_error("stale-popup", error.to_string()))?,
        }
        if matches!(
            action,
            Action::CreateColumn | Action::CreatePane { .. } | Action::LaunchTab { .. }
        ) {
            ids.check_pane_start()?;
        }
        let (target, previous) = match &action {
            Action::RevealFiles { tab, .. } => {
                if tab.as_deref().is_some_and(|tab| tab_number(tab).is_none()) {
                    return Err(action_error("invalid-tab", "expected a tN tab ID"));
                }
                (self.target_tab(caller, tab.as_deref())?.0, None)
            }
            Action::Workspace(WorkspaceAction::Move(Direction::Left | Direction::Right)) => {
                (self.caller_tab(caller)?.0, None)
            }
            Action::Workspace(WorkspaceAction::Move(_))
            | Action::MovePaneSideways(_)
            | Action::CreatePane { .. } => {
                let tab = match &action {
                    Action::CreatePane { tab, .. } => tab.as_deref(),
                    _ => None,
                };
                let (target, pane) = self.target_tab(caller, tab)?;
                (target, pane.map(|pane| self.select(target, pane)))
            }
            _ => (self.active, None),
        };
        let focus = !matches!(
            action,
            Action::CreatePane { focus: false, .. } | Action::LaunchTab { focus: false, .. }
        );
        let result = self.apply(
            ids,
            allowance,
            action,
            target,
            caller.is_some(),
            &mut prepare,
            &mut operate,
        );
        // An unfocused pane leaves the tab's selection as it was.
        if (result.is_err() || !focus)
            && let Some(previous) = previous
        {
            self.restore(previous);
        }
        result
    }

    #[expect(clippy::too_many_arguments, reason = "caller and limits stay explicit")]
    fn apply(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        action: Action,
        target: usize,
        called: bool,
        mut prepare: impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        match action {
            Action::Workspace(action) => {
                self.dispatch_workspace(ids, allowance, action, target, &mut prepare, &mut operate)?
            }
            Action::RenamePane { .. } | Action::ClosePane { .. } | Action::CloseColumn { .. } => {
                return Err(action_error(
                    "unavailable",
                    "the supervisor stops a closed pane's terminal before pruning it",
                ));
            }
            // The supervisor's attention owner flips visibility once this
            // request is accepted.
            Action::ToggleSidebar | Action::SetSidebar { .. } => {}
            Action::InputLock(_) => unreachable!("the window owns input lock"),
            Action::FocusAttention { tab, target } => self.focus_attention(&tab, &target)?,
            Action::NextAttention | Action::PreviousAttention => {
                return Err(action_error(
                    "unavailable",
                    "the supervisor resolves queue jumps to their target first",
                ));
            }
            Action::ReadTerminal { .. }
            | Action::ReadTerminalHistory { .. }
            | Action::EditTerminalHistory { .. }
            | Action::SendTerminal { .. } => {
                return Err(action_error(
                    "unavailable",
                    "the supervisor reads and sends to terminals over their leases",
                ));
            }
            // The supervisor serves subscriptions on their own connection
            // (EON-C39), so none reaches the workspace owner.
            Action::Subscribe { .. } => {
                return Err(action_error(
                    "unavailable",
                    "this supervisor does not serve event subscriptions",
                ));
            }
            Action::InvokePopup {
                tab, entry, intent, ..
            } => self.invoke_popup(
                ids,
                allowance,
                &tab,
                &entry,
                intent,
                &mut prepare,
                &mut operate,
            )?,
            Action::DismissPopup(target) => {
                self.dismiss_popup(ids, allowance, &target, &mut operate)?
            }
            Action::RevealFiles { path, .. } => {
                self.reveal_files(ids, allowance, target, &path, &mut prepare, &mut operate)?;
            }
            // A tab without columns gains its first one exactly as a new pane would.
            Action::CreateColumn if self.tabs[self.active].columns.is_empty() => self.create_pane(
                ids,
                allowance,
                self.active,
                false,
                true,
                LaunchCommand::Pane,
                &mut operate,
            )?,
            Action::CreateColumn => {
                self.require_established(self.active)?;
                if self.tabs[self.active].columns.len() >= MAX_COLUMNS {
                    return Err(action_error(
                        "unavailable",
                        format!("a tab holds at most {MAX_COLUMNS} columns"),
                    ));
                }
                let active =
                    self.dismiss_for_pane_action(ids, allowance, self.active, &mut operate)?;
                self.start_column(ids, allowance, active, &mut operate)
                    .map_err(|detail| action_error("terminal-start", detail))?;
            }
            Action::MovePaneSideways(side) => self.move_pane_sideways(target, side)?,
            Action::Edit { .. } => {
                return Err(action_error(
                    "unavailable",
                    "the supervisor resolves editor routing for each edit",
                ));
            }
            Action::CreatePane { tab, argv, focus } => {
                let command = if argv.is_empty() {
                    LaunchCommand::Pane
                } else {
                    if !called {
                        return Err(action_error(
                            "caller-required",
                            "a command pane must be requested from an Eon terminal",
                        ));
                    }
                    self.require_established(target)?;
                    let argv = prepare(
                        &PopupCommand::Argv(argv.into_iter().map(OsString::from_vec).collect()),
                        &self.tabs[target].directory,
                    )
                    .map_err(|detail| action_error("pane-command", detail))?;
                    LaunchCommand::Tool(argv.argv)
                };
                // A tab named by its caller or by `tab` keeps the pane.
                let named = called || tab.is_some();
                self.create_pane(ids, allowance, target, named, focus, command, &mut operate)?;
            }
            Action::LaunchTab {
                directory,
                argv,
                focus,
            } => self.launch_tab(
                ids,
                allowance,
                directory,
                argv,
                focus,
                called,
                &mut prepare,
                &mut operate,
            )?,
        }
        Ok(())
    }

    fn dispatch_workspace(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        action: WorkspaceAction,
        target: usize,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        match action {
            WorkspaceAction::Inspect => {}
            WorkspaceAction::InspectWorkspace { .. }
            | WorkspaceAction::NewWorkspace { .. }
            | WorkspaceAction::SwitchWorkspace { .. }
            | WorkspaceAction::RenameWorkspace { .. }
            | WorkspaceAction::CloseWorkspace { .. }
            | WorkspaceAction::InspectRuntime
            | WorkspaceAction::InspectPresentation
            | WorkspaceAction::Present { .. }
            | WorkspaceAction::ReloadPresentation { .. }
            | WorkspaceAction::CloseTab { .. } => {
                return Err(action_error(
                    "unavailable",
                    "supervisor lifecycle actions do not change sessions, tabs or panes",
                ));
            }
            WorkspaceAction::CreateTab => self.create_tab(ids, allowance, prepare, operate)?,
            WorkspaceAction::FocusId(id) => self.focus_id(ids, allowance, &id, operate)?,
            WorkspaceAction::Focus(direction) => {
                self.focus_direction(ids, allowance, direction, operate)?
            }
            WorkspaceAction::Move(direction) => self.move_direction(target, direction)?,
            WorkspaceAction::SetTabDirectory { tab, directory } => {
                self.set_tab_directory(ids, allowance, &tab, directory, operate)?;
            }
        }
        Ok(())
    }

    /// Adds a pane to the target tab's selected column. A focused pane is
    /// selected and dismisses the tab's popup; an unfocused one joins its
    /// column collapsed, unless it is the first pane of a tab without panes.
    /// A `named` target (by a caller or an explicit tab) refuses a dismissal
    /// that would close it rather than let the pane fall to another tab.
    #[expect(clippy::too_many_arguments, reason = "placement and start differ")]
    fn create_pane(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        target: usize,
        named: bool,
        focus: bool,
        command: LaunchCommand,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        self.require_established(target)?;
        let keep_until_started = self.tabs[target].columns.is_empty()
            && self.tabs[target].selected_popup.is_some()
            && !self.shows_transient(target);
        let target = if focus && !keep_until_started {
            if named {
                self.require_surviving_dismissal(target)?;
            }
            self.dismiss_for_pane_action(ids, allowance, target, operate)?
        } else {
            target
        };
        let tab = &self.tabs[target];
        let directory = tab.directory.clone();
        let kept = tab
            .selected_column
            .filter(|_| !focus)
            .map(|column| (column, tab.columns[column].expanded));
        self.start_pane_in(ids, allowance, target, &directory, false, command, operate)
            .map_err(|detail| action_error("terminal-start", detail))?;
        if focus {
            self.tabs[target].selected_popup = None;
            self.tabs[target].covered_popup = None;
        }
        if let Some((column, expanded)) = kept {
            self.tabs[target].columns[column].expanded = expanded;
        }
        Ok(())
    }

    fn create_tab(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        if ids.next_tab >= ids.limit {
            return Err(action_error("capacity", "session exhausted tab identities"));
        }
        if self.tabs.len() >= MAX_TABS {
            return Err(action_error(
                "capacity",
                format!("session is limited to {MAX_TABS} tabs"),
            ));
        }
        let id = format!("t{}", ids.next_tab);
        let home = self.home.as_ref().ok_or_else(|| {
            action_error(
                "invalid-directory",
                "cannot resolve the current user home directory",
            )
        })?;
        let directory = validated_directory(home.as_os_str().as_bytes().to_vec())?;
        self.tabs.push(Tab {
            id,
            directory,
            pending: true,
            columns: Vec::new(),
            selected_column: None,
            popups: Vec::new(),
            selected_popup: None,
            recent_popups: Vec::new(),
            covered_popup: None,
        });
        let index = self.tabs.len() - 1;
        if let Err(error) =
            self.open_popup(ids, allowance, index, FILES_ENTRY, prepare, operate, true)
        {
            self.tabs.pop();
            return Err(error);
        }
        ids.next_tab += 1;
        self.active = index;
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "stage tab and popup together")]
    fn launch_tab(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        directory: Vec<u8>,
        argv: Vec<Vec<u8>>,
        focus: bool,
        called: bool,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        if !argv.is_empty() && !called {
            return Err(action_error(
                "caller-required",
                "a command tab must be requested from an Eon terminal",
            ));
        }
        let directory = validated_directory(directory)?;
        if ids.next_tab >= ids.limit {
            return Err(action_error("capacity", "session exhausted tab identities"));
        }
        if self.tabs.len() >= MAX_TABS {
            return Err(action_error(
                "capacity",
                format!("session is limited to {MAX_TABS} tabs"),
            ));
        }
        let command = if argv.is_empty() {
            LaunchCommand::Pane
        } else {
            LaunchCommand::Tool(
                prepare(
                    &PopupCommand::Argv(argv.into_iter().map(OsString::from_vec).collect()),
                    &directory,
                )
                .map_err(|detail| action_error("pane-command", detail))?
                .argv,
            )
        };
        self.tabs.push(Tab {
            id: format!("t{}", ids.next_tab),
            directory: directory.clone(),
            pending: false,
            columns: Vec::new(),
            selected_column: None,
            popups: Vec::new(),
            selected_popup: None,
            recent_popups: Vec::new(),
            covered_popup: None,
        });
        let index = self.tabs.len() - 1;
        if let Err(detail) =
            self.start_pane_in(ids, allowance, index, &directory, false, command, operate)
        {
            self.tabs.pop();
            return Err(action_error("terminal-start", detail));
        }
        ids.next_tab += 1;
        if focus {
            self.active = index;
        }
        Ok(())
    }

    fn check_popup_show(&self, action: &Action) -> Result<(), Failure> {
        let Action::InvokePopup {
            tab,
            entry,
            intent: InvokeIntent::Show,
            ..
        } = action
        else {
            return Ok(());
        };
        let tab_index = self.tab_index(tab)?;
        self.definition(entry)?;
        if self.tabs[tab_index].pending && !matches!(entry.as_str(), PROJECT_ENTRY | FILES_ENTRY) {
            return Err(action_error(
                "choose-directory-first",
                "choose the pending tab directory before opening a tool",
            ));
        }
        check_popup_action(&self.snapshot(), action)
            .map_err(|error| action_error("stale-popup", error.to_string()))?;
        self.check_popup_displacement(tab_index)
    }

    fn check_popup_displacement(&self, tab_index: usize) -> Result<(), Failure> {
        if let Some(index) = self.displaced_transient(tab_index, None)? {
            let tab = &self.tabs[tab_index];
            return Err(action_error(
                "unavailable",
                format!(
                    "tab {} shows the transient popup {}",
                    tab.id, tab.popups[index].id
                ),
            ));
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "carry resolved caller intent")]
    fn invoke_popup(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab: &str,
        entry: &str,
        intent: InvokeIntent,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let tab_index = self.tab_index(tab)?;
        if tab_index != self.active && intent != InvokeIntent::Show {
            return Err(action_error(
                "not-active",
                "popup target is not the active tab",
            ));
        }
        // Project and Files both show the tab's one pair (EON-C18).
        let pair = matches!(entry, PROJECT_ENTRY | FILES_ENTRY);
        if self.tabs[tab_index].pending && !pair {
            return Err(action_error(
                "choose-directory-first",
                "choose the pending tab directory before opening a tool",
            ));
        }
        self.definition(entry)?;
        let shown_entry = if pair { FILES_ENTRY } else { entry };
        let definition = self.definition(shown_entry)?.clone();
        if let Some(index) = self.tabs[tab_index]
            .popups
            .iter()
            .position(|popup| popup.entry == shown_entry)
        {
            let popup = self.tabs[tab_index].popups[index].clone();
            if pair {
                self.require_running_files(&popup)?;
            }
            if self.retargets(tab_index, &popup, &definition) {
                let candidate =
                    self.popup_candidate(ids, allowance, tab_index, &definition, true)?;
                let launch =
                    self.prepare_launch(tab_index, &candidate, &definition, false, prepare)?;
                if let Some(index) = self.displaced_transient(tab_index, Some(&popup.id))? {
                    self.stop_popup(tab_index, index, operate)?;
                }
                let index = self.tabs[tab_index]
                    .popups
                    .iter()
                    .position(|item| item.id == popup.id)
                    .expect("the popup being replaced remains live");
                if let Err(error) = self
                    .stop_popup(tab_index, index, operate)
                    .and_then(|()| self.start_popup(ids, tab_index, &candidate, launch, operate))
                {
                    self.remove_empty_tab(tab_index);
                    return Err(error);
                }
                self.commit_popup(ids, tab_index, candidate);
                return Ok(());
            }
            let selected = self.tabs[tab_index].selected_popup.as_deref() == Some(&popup.id);
            if intent == InvokeIntent::Toggle && selected {
                return self.dismiss_popup(
                    ids,
                    allowance,
                    &PopupTarget {
                        tab: tab.into(),
                        instance: popup.id.clone(),
                    },
                    operate,
                );
            }
            if let Some(index) = self.displaced_transient(tab_index, Some(&popup.id))? {
                self.stop_popup(tab_index, index, operate)?;
            }
            // Showing a hidden Files moves it to the tab directory first
            // (EON-C10); a move that fails leaves it where it is.
            if entry == FILES_ENTRY && !selected {
                let _ = operate(SessionOperation::MoveFiles {
                    session: popup.session.clone(),
                    directory: self.tabs[tab_index].directory.clone(),
                });
            }
            self.tabs[tab_index].show_popup(popup.id, false);
            return Ok(());
        }
        // A tab showing no terminal has nothing to snapshot (EON-C10).
        if definition.command == PopupCommand::Scrollback
            && self.shown_terminal(tab_index).is_none()
        {
            return Ok(());
        }
        self.open_popup(ids, allowance, tab_index, entry, prepare, operate, false)
    }

    fn require_running_files(&self, popup: &Popup) -> Result<(), Failure> {
        if let Some(reason) = self.recovered.reason(&popup.id) {
            return Err(action_error(
                "unavailable",
                format!("Files {} is stopped: {}", popup.id, reason.as_str()),
            ));
        }
        Ok(())
    }

    fn reveal_files(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        path: &str,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let target =
            RevealPath::validate(path).map_err(|detail| action_error("invalid-path", detail))?;
        self.check_popup_displacement(tab_index)?;
        let definition = self.definition(FILES_ENTRY)?;
        let live = self.tabs[tab_index]
            .popups
            .iter()
            .find(|popup| popup.entry == FILES_ENTRY);
        let fresh = live.is_none();
        let (id, session) = if let Some(popup) = live {
            self.require_running_files(popup)?;
            (popup.id.clone(), popup.session.clone())
        } else {
            let mut candidate =
                self.popup_candidate(ids, allowance, tab_index, definition, false)?;
            candidate.launch_directory = target.directory().to_path_buf();
            let launch = self.prepare_launch(tab_index, &candidate, definition, false, prepare)?;
            self.start_popup(ids, tab_index, &candidate, launch, operate)?;
            let pair = (candidate.id.clone(), candidate.session.clone());
            self.register_popup(ids, tab_index, candidate);
            pair
        };
        operate(SessionOperation::RevealFiles {
            session,
            target,
            fresh,
        })
        .map_err(|detail| action_error("unavailable", detail))?;
        self.tabs[tab_index].show_popup(id, false);
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "caller prepares popup command")]
    fn open_popup(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        entry: &str,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
        pending: bool,
    ) -> Result<(), Failure> {
        // Project opens the pair on quick search, as a pending tab does.
        let quick = pending || entry == PROJECT_ENTRY;
        let entry = if entry == PROJECT_ENTRY {
            FILES_ENTRY
        } else {
            entry
        };
        let definition = self.definition(entry)?.clone();
        let displaced = self.displaced_transient(tab_index, None)?;
        let stops_selected = displaced.is_some();
        let candidate =
            self.popup_candidate(ids, allowance, tab_index, &definition, stops_selected)?;
        let launch = self.prepare_launch(tab_index, &candidate, &definition, quick, prepare)?;
        if let Some(index) = displaced {
            self.stop_popup(tab_index, index, operate)?;
        }
        if let Err(error) = self.start_popup(ids, tab_index, &candidate, launch, operate) {
            if stops_selected {
                self.remove_empty_tab(tab_index);
            }
            return Err(error);
        }
        self.commit_popup(ids, tab_index, candidate);
        self.tabs[tab_index].pending = pending;
        Ok(())
    }

    fn displaced_transient(
        &self,
        tab_index: usize,
        retained: Option<&str>,
    ) -> Result<Option<usize>, Failure> {
        let tab = &self.tabs[tab_index];
        let Some(selected) = tab
            .selected_popup
            .as_deref()
            .filter(|id| retained != Some(*id))
        else {
            return Ok(None);
        };
        let index = tab
            .popups
            .iter()
            .position(|popup| popup.id == selected)
            .expect("selected popup is live");
        let popup = &tab.popups[index];
        if self.recovered.labels.contains_key(&popup.id) {
            return Ok(None);
        }
        Ok((!self.definition(&popup.entry)?.keep_alive).then_some(index))
    }

    /// Whether invoking `popup`'s entry stops it and starts a fresh one at
    /// the tab's directory. Files moves in place instead (`invoke_popup`),
    /// Editor keeps its buffers, and a Scrollback snapshot belongs to no
    /// directory.
    fn retargets(&self, tab_index: usize, popup: &Popup, definition: &PopupDefinition) -> bool {
        popup.entry != FILES_ENTRY
            && !matches!(
                definition.command,
                PopupCommand::Editor | PopupCommand::Scrollback
            )
            && popup.launch_directory != self.tabs[tab_index].directory
    }

    /// Whether the tab's shown popup is one that showing another stops. An
    /// unknown definition counts as transient, so admission never under-counts.
    fn shows_transient(&self, tab_index: usize) -> bool {
        self.displaced_transient(tab_index, None)
            .map_or(true, |index| index.is_some())
    }

    /// What a pane action's dismissal of the tab's shown popup may do
    /// (`dismiss_for_pane_action`): hide it, stop it when transient, and on a
    /// pending tab start the first pane, whose failed start stops the pair.
    fn dismissal_effects(&self, tab_index: usize) -> Effects {
        let tab = &self.tabs[tab_index];
        if tab.selected_popup.is_none() {
            return Effects::NONE;
        }
        Effects::of(Effect::Arrange)
            .with_if(
                self.shows_transient(tab_index) || tab.pending,
                Effect::Close,
            )
            .with_if(tab.pending, Effect::Run)
    }

    /// Whether invoking `entry` in the tab may stop a terminal: dismissing or
    /// displacing a shown transient popup, retargeting the entry's popup, or
    /// dismissing a pending tab's pair, whose first pane's failed start stops
    /// the pair.
    fn invocation_stops(&self, tab_index: usize, entry: &str) -> bool {
        let shown_entry = if matches!(entry, PROJECT_ENTRY | FILES_ENTRY) {
            FILES_ENTRY
        } else {
            entry
        };
        let tab = &self.tabs[tab_index];
        let retargets = tab
            .popups
            .iter()
            .find(|popup| popup.entry == shown_entry)
            .is_some_and(|popup| {
                self.definition(shown_entry).map_or(true, |definition| {
                    self.retargets(tab_index, popup, definition)
                })
            });
        tab.pending || self.shows_transient(tab_index) || retargets
    }

    /// What dismissing popup `instance` of the tab may do (`dismiss_popup`).
    fn popup_dismissal_effects(&self, tab_index: usize, instance: &str) -> Effects {
        let tab = &self.tabs[tab_index];
        let transient = tab
            .popups
            .iter()
            .find(|popup| popup.id == instance)
            .is_some_and(|popup| {
                self.definition(&popup.entry)
                    .map_or(true, |definition| !definition.keep_alive)
            });
        Effects::NONE
            .with_if(transient || tab.pending, Effect::Close)
            .with_if(tab.pending, Effect::Run)
    }

    fn popup_candidate(
        &self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        definition: &PopupDefinition,
        replacing: bool,
    ) -> Result<Popup, Failure> {
        if !replacing && self.session_count() >= allowance {
            return Err(action_error(
                "capacity",
                format!("session is limited to {MAX_SESSIONS} terminals"),
            ));
        }
        if ids.next_popup >= ids.limit || ids.next_session == usize::MAX {
            return Err(action_error(
                "capacity",
                "session exhausted terminal identities",
            ));
        }
        Ok(Popup {
            id: format!("u{}", ids.next_popup),
            entry: definition.id.clone(),
            session: ids.popup_session()?,
            launch_directory: self.tabs[tab_index].directory.clone(),
        })
    }

    fn prepare_launch(
        &self,
        tab_index: usize,
        popup: &Popup,
        definition: &PopupDefinition,
        quick: bool,
        prepare: &mut impl FnMut(&PopupCommand, &Path) -> Result<PreparedCommand, String>,
    ) -> Result<SessionOperation, Failure> {
        let prepared = prepare(&definition.command, &popup.launch_directory)
            .map_err(|detail| action_error("popup-command", detail))?;
        let command = if definition.id == FILES_ENTRY {
            LaunchCommand::Files {
                argv: prepared.argv,
                quick,
                pending: self.tabs[tab_index].pending,
            }
        } else if definition.command == PopupCommand::Editor {
            if let Some((kind, _)) = prepared.listener {
                super::editor::validate_listener_path(&popup.session.endpoint, kind)
                    .map_err(|detail| action_error("popup-command", detail))?;
            }
            LaunchCommand::Editor(prepared)
        } else {
            LaunchCommand::Tool(prepared.argv)
        };
        Ok(SessionOperation::Start {
            proposal: None,
            session: popup.session.clone(),
            directory: popup.launch_directory.clone(),
            command,
            tab: Some(self.tabs[tab_index].id.clone()),
        })
    }

    fn commit_popup(&mut self, ids: &mut IdAllocator, tab_index: usize, popup: Popup) {
        let transient = self
            .definition(&popup.entry)
            .is_ok_and(|definition| !definition.keep_alive);
        self.tabs[tab_index].show_popup(popup.id.clone(), transient);
        self.register_popup(ids, tab_index, popup);
    }

    fn start_popup(
        &self,
        ids: &mut IdAllocator,
        tab_index: usize,
        popup: &Popup,
        mut launch: SessionOperation,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let mut candidate = self.clone();
        candidate.tabs[tab_index].popups.push(popup.clone());
        let staged = StartProposal::new(candidate, false);
        let claimed = staged.committed.clone();
        if let SessionOperation::Start { proposal, .. } = &mut launch {
            *proposal = Some(Box::new(staged));
        }
        operate(launch).map_err(|detail| {
            if claimed.get().is_some() {
                ids.next_popup += 1;
            }
            // A start that timed out can still leave its terminal live.
            ids.next_session += 1;
            action_error("popup-start", detail)
        })
    }

    fn register_popup(&mut self, ids: &mut IdAllocator, tab_index: usize, popup: Popup) {
        self.tabs[tab_index].popups.push(popup);
        ids.next_popup += 1;
        ids.next_session += 1;
    }

    fn dismiss_popup(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        target: &PopupTarget,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let tab_index = self
            .tabs
            .iter()
            .position(|tab| tab.id == target.tab)
            .ok_or_else(|| action_error("stale-popup", "popup tab is no longer live"))?;
        let popup_index = self.tabs[tab_index]
            .popups
            .iter()
            .position(|popup| popup.id == target.instance)
            .ok_or_else(|| action_error("stale-popup", "popup instance is no longer live"))?;
        let popup = &self.tabs[tab_index].popups[popup_index];
        // Closing a pending tab's pair is dismissal: its first pane starts at
        // the tab directory (EON-C18).
        let pending = self.tabs[tab_index].pending;
        if pending {
            ids.check_pane_start()?;
        }
        if popup.session.endpoint.as_os_str().is_empty() || self.definition(&popup.entry).is_err() {
            self.stop_popup(tab_index, popup_index, operate)?;
            self.remove_empty_tab(tab_index);
            return Ok(());
        }
        if self.definition(&popup.entry)?.keep_alive {
            if !pending && self.tabs[tab_index].columns.is_empty() {
                return Ok(());
            }
            if pending {
                self.settle_pair(tab_index, operate)?;
            }
            if self.tabs[tab_index].selected_popup.as_deref() == Some(&popup.id) {
                self.tabs[tab_index].selected_popup = None;
            }
            if self.tabs[tab_index].covered_popup.as_deref() == Some(&target.instance) {
                self.tabs[tab_index].covered_popup = None;
            }
            if pending {
                self.finish_pending_tab(ids, allowance, tab_index, operate)?;
            }
            return Ok(());
        }
        self.stop_popup(tab_index, popup_index, operate)?;
        if pending {
            self.finish_pending_tab(ids, allowance, tab_index, operate)?;
        } else {
            self.remove_empty_tab(tab_index);
        }
        Ok(())
    }

    fn session_ended(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        session_id: &str,
        end: SessionEnd,
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        if let Some((tab_index, popup_index)) =
            self.tabs.iter().enumerate().find_map(|(tab, item)| {
                item.popups
                    .iter()
                    .position(|popup| popup.session.id == session_id)
                    .map(|popup| (tab, popup))
            })
        {
            // A pending tab's pair that exits is dismissed (EON-C18).
            self.remove_popup(tab_index, popup_index);
            if self.tabs[tab_index].pending && end == SessionEnd::Exited {
                self.finish_pending_tab(ids, allowance, tab_index, &mut operate)?;
            } else {
                self.remove_empty_tab(tab_index);
            }
            return Ok(());
        }
        let (tab_index, (column_index, pane_index)) = self
            .tabs
            .iter()
            .enumerate()
            .find_map(|(tab, item)| {
                item.find_pane(|pane| pane.session.id == session_id)
                    .map(|found| (tab, found))
            })
            .ok_or_else(|| {
                action_error(
                    "unknown-terminal",
                    format!("terminal {session_id} is not in the session"),
                )
            })?;
        let tab = &mut self.tabs[tab_index];
        let column = &mut tab.columns[column_index];
        self.recovered.stopped.remove(&column.panes[pane_index].id);
        column.panes.remove(pane_index);
        if column.panes.is_empty() {
            tab.columns.remove(column_index);
            tab.selected_column = if tab.columns.is_empty() {
                None
            } else {
                Some(index_after_removal(
                    tab.selected_column
                        .expect("a tab with columns has a selected column"),
                    column_index,
                    tab.columns.len(),
                ))
            };
        } else {
            column.expanded = index_after_removal(column.expanded, pane_index, column.panes.len());
        }
        self.remove_empty_tab(tab_index);
        Ok(())
    }

    /// The pair of each pending tab, which presentation detachment dismisses.
    fn pending_pairs(&self) -> Vec<PopupTarget> {
        self.tabs
            .iter()
            .filter(|tab| tab.pending)
            .flat_map(|tab| {
                tab.popups.iter().map(|popup| PopupTarget {
                    tab: tab.id.clone(),
                    instance: popup.id.clone(),
                })
            })
            .collect()
    }

    /// The terminal of `tab`'s Files pair and whether it is shown.
    fn pair(&self, tab: &str) -> Option<(String, bool)> {
        let tab = self.tabs.iter().find(|item| item.id == tab)?;
        let popup = tab.popups.iter().find(|popup| popup.entry == FILES_ENTRY)?;
        Some((
            popup.session.id.clone(),
            tab.selected_popup.as_deref() == Some(&popup.id),
        ))
    }

    /// The terminal a tab shows, as its pane or popup ID and its terminal:
    /// its shown popup, else its selected pane.
    fn shown_terminal(&self, tab_index: usize) -> Option<(String, String)> {
        let tab = &self.tabs[tab_index];
        if let Some(selected) = tab.selected_popup.as_deref() {
            return tab
                .popups
                .iter()
                .find(|popup| popup.id == selected)
                .map(|popup| (popup.id.clone(), popup.session.id.clone()));
        }
        let column = &tab.columns[tab.selected_column?];
        let pane = &column.panes[column.expanded];
        Some((pane.id.clone(), pane.session.id.clone()))
    }

    fn shown_picker(&self, tab: &str, entry: &str) -> Option<String> {
        if self.definition(entry).ok()?.command != PopupCommand::Argv(vec![WORKSPACE_PICKER.into()])
        {
            return None;
        }
        let tab = self.tabs.iter().find(|item| item.id == tab)?;
        let selected = tab.selected_popup.as_deref()?;
        tab.popups
            .iter()
            .find(|popup| {
                popup.id == selected
                    && popup.entry == entry
                    && popup.launch_directory == tab.directory
            })
            .map(|popup| popup.session.id.clone())
    }

    fn prepare_close_tab(&mut self, id: &str) -> Result<Vec<String>, Failure> {
        let index = self.tab_index(id)?;
        let sessions = self.tab_sessions(index);
        if sessions.is_empty() {
            self.recovered.saved_empty_tabs.remove(id);
            self.remove_empty_tab(index);
        }
        Ok(sessions)
    }

    fn tab_sessions(&self, index: usize) -> Vec<String> {
        self.tabs[index]
            .panes()
            .map(|pane| pane.session.id.clone())
            .chain(
                self.tabs[index]
                    .popups
                    .iter()
                    .map(|popup| popup.session.id.clone()),
            )
            .collect()
    }

    /// Validates closing one pane of this workspace, and names the terminals to
    /// stop. Reports whether the target is the final tab's last pane.
    fn prepare_close_pane(
        &mut self,
        caller: Option<&str>,
        id: &str,
    ) -> Result<(Vec<String>, bool), Failure> {
        let (tab_index, (column, pane)) = self
            .tabs
            .iter()
            .enumerate()
            .find_map(|(index, tab)| tab.find_pane(|pane| pane.id == id).map(|pos| (index, pos)))
            .ok_or_else(|| action_error("unknown-pane", format!("pane {id} is not live")))?;
        let tab = &self.tabs[tab_index];
        if tab.selected_popup.is_some() {
            if caller.is_none() {
                return Err(action_error(
                    "unavailable",
                    "close the popup before closing a pane",
                ));
            }
            if tab.panes().count() == 1 && self.shows_transient(tab_index) {
                return Err(action_error(
                    "unavailable",
                    "close the popup before closing the tab's last pane",
                ));
            }
        }
        let final_tab = self.tabs.len() == 1 && tab.panes().count() == 1;
        Ok((
            vec![tab.columns[column].panes[pane].session.id.clone()],
            final_tab,
        ))
    }

    /// Names only the runs this column close may stop; pruning follows their exits.
    fn prepare_close_column(
        &self,
        caller: Option<&str>,
        id: &str,
    ) -> Result<(Vec<String>, bool), Failure> {
        let (tab_index, column) = self
            .tabs
            .iter()
            .enumerate()
            .find_map(|(index, tab)| {
                tab.find_pane(|pane| pane.id == id)
                    .map(|(column, _)| (index, column))
            })
            .ok_or_else(|| action_error("unknown-pane", format!("pane {id} is not live")))?;
        let tab = &self.tabs[tab_index];
        if tab.selected_popup.is_some() {
            if caller.is_none() {
                return Err(action_error(
                    "unavailable",
                    "close the popup before closing a column",
                ));
            }
            if tab.columns.len() == 1 {
                return Err(action_error(
                    "unavailable",
                    "close the popup before closing the tab's last column",
                ));
            }
        }
        let whole_tab = self.tabs.len() == 1 && tab.columns.len() == 1;
        let sessions = if whole_tab {
            self.tab_sessions(tab_index)
        } else {
            tab.columns[column]
                .panes
                .iter()
                .map(|pane| pane.session.id.clone())
                .collect()
        };
        Ok((sessions, whole_tab))
    }

    fn start_pane(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), String> {
        let directory = self.tabs[tab_index].directory.clone();
        self.start_pane_at(ids, allowance, tab_index, &directory, operate)
    }

    fn start_column(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), String> {
        let directory = self.tabs[tab_index].directory.clone();
        self.start_pane_in(
            ids,
            allowance,
            tab_index,
            &directory,
            true,
            LaunchCommand::Pane,
            operate,
        )
    }

    fn start_pane_at(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        directory: &Path,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), String> {
        self.start_pane_in(
            ids,
            allowance,
            tab_index,
            directory,
            false,
            LaunchCommand::Pane,
            operate,
        )
    }

    /// Starts a pane in the selected column, or in a new column right of it.
    #[expect(clippy::too_many_arguments, reason = "commit placement with start")]
    fn start_pane_in(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        directory: &Path,
        new_column: bool,
        command: LaunchCommand,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), String> {
        self.check_session_capacity(allowance)?;
        ids.check_pane_identity().map_err(|error| error.detail)?;
        if ids.next_session == usize::MAX {
            return Err("session exhausted pane or terminal identities".into());
        }
        let tab = &self.tabs[tab_index].id;
        let initial = ids.is_initial_tab(tab);
        let command = if matches!(command, LaunchCommand::Pane) && initial {
            LaunchCommand::InitialPane
        } else {
            command
        };
        let (terminal_number, session) = ids.pane_session(tab).map_err(|error| error.detail)?;
        let pane = Pane {
            pinned_name: None,
            tag: None,
            id: format!("p{}", ids.next_pane),
            session,
        };
        let session = pane.session.clone();
        let mut candidate = self.clone();
        let tab = &mut candidate.tabs[tab_index];
        match tab.selected_column {
            Some(selected) if !new_column => {
                let column = &mut tab.columns[selected];
                column.panes.push(pane);
                column.expanded = column.panes.len() - 1;
            }
            selected => {
                let index = selected.map_or(0, |selected| selected + 1);
                tab.columns.insert(
                    index,
                    Column {
                        panes: vec![pane],
                        expanded: 0,
                    },
                );
                tab.selected_column = Some(index);
            }
        }
        if candidate.tabs[tab_index].pending {
            let tab = &mut candidate.tabs[tab_index];
            tab.pending = false;
            tab.directory = directory.to_owned();
            tab.selected_popup = None;
        }
        let next_tab = candidate.tabs[tab_index].clone();
        let initial =
            ids.is_initial_tab(&self.tabs[tab_index].id) && self.tabs[tab_index].columns.is_empty();
        let staged = StartProposal::new(candidate, initial);
        let claimed = staged.committed.clone();
        let launch = operate(SessionOperation::Start {
            session,
            proposal: Some(Box::new(staged)),
            directory: directory.to_path_buf(),
            command,
            tab: None,
        });
        if launch.is_ok() || claimed.get().is_some() {
            ids.next_pane += 1;
            ids.commit_pane_session(terminal_number, initial);
        }
        launch?;
        self.tabs[tab_index] = next_tab;
        Ok(())
    }

    fn finish_pending_tab(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        self.tabs[tab_index].pending = false;
        if let Err(detail) = self.start_pane(ids, allowance, tab_index, operate) {
            // A tab whose first pane cannot start goes, its pair with it. A
            // pair that does not stop keeps its pending mark, so a recovery
            // still stops it.
            while !self.tabs[tab_index].popups.is_empty()
                && self.stop_popup(tab_index, 0, operate).is_ok()
            {}
            let failure = action_error("terminal-start", detail);
            let failure = self.restore_pair_marks(tab_index, operate, failure);
            self.remove_empty_tab(tab_index);
            return Err(failure);
        }
        Ok(())
    }

    /// Clears the pending mark of a pending tab's pair before its commit
    /// changes anything, so a recovery after the commit adopts the pair as the
    /// tab's Files. A mark that stays refuses the commit (EON-C18).
    fn settle_pair(
        &self,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        for popup in &self.tabs[tab_index].popups {
            operate(SessionOperation::MarkPair {
                session: popup.session.id.clone(),
                pending: false,
            })
            .map_err(|detail| {
                action_error(
                    "terminal-start",
                    format!("the tab's Files pair cannot be committed: {detail}"),
                )
            })?;
        }
        Ok(())
    }

    /// Restores the pending mark that `settle_pair` cleared on each pair the
    /// tab still has, after its commit failed; a mark that cannot be restored
    /// is added to `failure`, and a recovery then adopts the pair as a pane.
    fn restore_pair_marks(
        &self,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
        mut failure: Failure,
    ) -> Failure {
        for popup in &self.tabs[tab_index].popups {
            if let Err(detail) = operate(SessionOperation::MarkPair {
                session: popup.session.id.clone(),
                pending: true,
            }) {
                failure.detail = format!("{}; {detail}", failure.detail);
            }
        }
        failure
    }

    /// Refuses a caller's pane action, before anything changes, when dismissing
    /// its tab's popup would stop the tab's last terminal and remove the tab.
    fn require_surviving_dismissal(&self, tab_index: usize) -> Result<(), Failure> {
        let tab = &self.tabs[tab_index];
        let transient = self.displaced_transient(tab_index, None)?.is_some();
        if transient && tab.columns.is_empty() && tab.popups.len() == 1 {
            return Err(action_error(
                "unavailable",
                "the popup is this tab's last terminal; close it before changing panes",
            ));
        }
        Ok(())
    }

    /// Dismisses the tab's popup before a pane action and returns the tab's
    /// index afterwards. Dismissing the last popup of a tab without panes
    /// removes it, and the action falls to the tab that became active.
    fn dismiss_for_pane_action(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        tab_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<usize, Failure> {
        let Some(instance) = self.tabs[tab_index].selected_popup.clone() else {
            return Ok(tab_index);
        };
        // A catalog deletion cannot make an existing durable instance transient.
        // Moving focus away hides it; only an explicit dismissal closes it.
        if self.recovered.labels.contains_key(&instance)
            && self.tabs[tab_index]
                .popups
                .iter()
                .find(|popup| popup.id == instance)
                .is_some_and(|popup| self.definition(&popup.entry).is_err())
        {
            self.tabs[tab_index].selected_popup = None;
            self.tabs[tab_index].covered_popup = None;
            return Ok(tab_index);
        }
        // The action shows a pane, not the popup a transient one covered; a
        // failed dismissal changes nothing, so the tab keeps it.
        let covered = self.tabs[tab_index].covered_popup.take();
        let tab = self.tabs[tab_index].id.clone();
        if let Err(error) = self.dismiss_popup(
            ids,
            allowance,
            &PopupTarget {
                tab: tab.clone(),
                instance,
            },
            operate,
        ) {
            self.tabs[tab_index].covered_popup = covered;
            return Err(error);
        }
        Ok(self
            .tabs
            .iter()
            .position(|item| item.id == tab)
            .unwrap_or(self.active))
    }

    fn focus_id(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        id: &str,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        if let Some(tab_index) = self.tabs.iter().position(|tab| tab.id == id) {
            self.active = tab_index;
            return Ok(());
        }
        for tab_index in 0..self.tabs.len() {
            if let Some((column_index, pane_index)) =
                self.tabs[tab_index].find_pane(|pane| pane.id == id)
            {
                self.dismiss_for_pane_action(ids, allowance, tab_index, operate)?;
                self.active = tab_index;
                let tab = &mut self.tabs[tab_index];
                tab.selected_column = Some(column_index);
                tab.columns[column_index].expanded = pane_index;
                return Ok(());
            }
            if self.tabs[tab_index]
                .popups
                .iter()
                .any(|popup| popup.id == id)
            {
                if self.tabs[tab_index].selected_popup.as_deref() != Some(id) {
                    self.check_popup_displacement(tab_index)?;
                }
                self.select_popup(tab_index, id);
                return Ok(());
            }
        }
        if tab_number(id).is_some() {
            return Err(action_error("unknown-tab", format!("tab {id} is not live")));
        }
        Err(action_error(
            "unknown-id",
            format!("{id} is not a live tab, pane or popup identity"),
        ))
    }

    /// Focuses the exact pane or popup `target` of `tab` (EON-C31). A shown
    /// keep-alive popup that is not the target is hidden first; a shown
    /// transient one is left alone, and only the tab is selected.
    fn focus_attention(&mut self, tab: &str, target: &str) -> Result<(), Failure> {
        let stale = || action_error("stale-target", format!("{tab} holds no terminal {target}"));
        let tab_index = self
            .tabs
            .iter()
            .position(|item| item.id == tab)
            .ok_or_else(stale)?;
        let pane = self.tabs[tab_index].find_pane(|pane| pane.id == target);
        let popup = self.tabs[tab_index]
            .popups
            .iter()
            .any(|popup| popup.id == target);
        if pane.is_none() && !popup {
            return Err(stale());
        }
        let covered = self.displaced_transient(tab_index, Some(target))?.is_some();
        self.active = tab_index;
        if covered {
            return Ok(());
        }
        if let Some((column, pane)) = pane {
            let tab = &mut self.tabs[tab_index];
            tab.covered_popup = None;
            tab.selected_popup = None;
            tab.selected_column = Some(column);
            tab.columns[column].expanded = pane;
        } else {
            self.select_popup(tab_index, target);
        }
        Ok(())
    }

    fn select_popup(&mut self, tab_index: usize, target: &str) {
        self.active = tab_index;
        self.tabs[tab_index].show_popup(target.into(), false);
    }

    fn focus_direction(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        direction: Direction,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        match direction {
            Direction::Left | Direction::Right => {
                // Visible columns and tabs form one strip: the outer columns continue to
                // the adjacent tab, entering at its nearest edge column.
                let shows_columns = |tab: &Tab| !tab.pending && tab.selected_popup.is_none();
                let tab = &mut self.tabs[self.active];
                let neighbor =
                    tab.selected_column
                        .filter(|_| shows_columns(tab))
                        .and_then(|selected| {
                            if direction == Direction::Left {
                                selected.checked_sub(1)
                            } else {
                                Some(selected + 1).filter(|next| *next < tab.columns.len())
                            }
                        });
                if let Some(neighbor) = neighbor {
                    tab.selected_column = Some(neighbor);
                    return Ok(());
                }
                self.active = if direction == Direction::Left {
                    self.active.checked_sub(1).unwrap_or(self.tabs.len() - 1)
                } else {
                    (self.active + 1) % self.tabs.len()
                };
                let tab = &mut self.tabs[self.active];
                if !tab.columns.is_empty() && shows_columns(tab) {
                    tab.selected_column = Some(if direction == Direction::Left {
                        tab.columns.len() - 1
                    } else {
                        0
                    });
                }
            }
            Direction::Up | Direction::Down => {
                self.require_established(self.active)?;
                if self.tabs[self.active].selected_column.is_none() {
                    return Err(action_error("unavailable", "active tab has no pane"));
                }
                let active = self.dismiss_for_pane_action(ids, allowance, self.active, operate)?;
                let tab = &mut self.tabs[active];
                let selected = tab
                    .selected_column
                    .ok_or_else(|| action_error("unavailable", "active tab has no pane"))?;
                let column = &mut tab.columns[selected];
                column.expanded = if direction == Direction::Up {
                    column
                        .expanded
                        .checked_sub(1)
                        .unwrap_or(column.panes.len() - 1)
                } else {
                    (column.expanded + 1) % column.panes.len()
                };
            }
        }
        Ok(())
    }

    fn move_direction(&mut self, tab_index: usize, direction: Direction) -> Result<(), Failure> {
        match direction {
            Direction::Left | Direction::Right => {
                let neighbor = if direction == Direction::Left {
                    tab_index.checked_sub(1)
                } else {
                    Some(tab_index + 1).filter(|next| *next < self.tabs.len())
                };
                if let Some(neighbor) = neighbor {
                    self.tabs.swap(tab_index, neighbor);
                    // The active tab stays active wherever it moves.
                    if self.active == tab_index {
                        self.active = neighbor;
                    } else if self.active == neighbor {
                        self.active = tab_index;
                    }
                }
            }
            Direction::Up | Direction::Down => {
                self.require_established(tab_index)?;
                let tab = &mut self.tabs[tab_index];
                if tab.selected_popup.is_some() {
                    return Err(action_error(
                        "unavailable",
                        "close the popup before moving a pane up or down",
                    ));
                }
                let column = tab
                    .selected_column
                    .ok_or_else(|| action_error("unavailable", "tab has no pane"))?;
                let column = &mut tab.columns[column];
                let selected = column.expanded;
                let target = if direction == Direction::Up {
                    let Some(target) = selected.checked_sub(1) else {
                        return Ok(());
                    };
                    target
                } else {
                    if selected + 1 == column.panes.len() {
                        return Ok(());
                    }
                    selected + 1
                };
                column.panes.swap(selected, target);
                column.expanded = target;
            }
        }
        Ok(())
    }

    /// Moves the selected pane into the neighbouring column's stack, below its
    /// expanded pane; past the outer column a stacked pane opens a new column.
    fn move_pane_sideways(&mut self, tab_index: usize, side: Side) -> Result<(), Failure> {
        self.require_established(tab_index)?;
        let tab = &mut self.tabs[tab_index];
        if tab.selected_popup.is_some() {
            return Err(action_error(
                "unavailable",
                "close the popup before moving a pane sideways",
            ));
        }
        let source = tab
            .selected_column
            .ok_or_else(|| action_error("unavailable", "tab has no pane"))?;
        let neighbor = match side {
            Side::Left => source.checked_sub(1),
            Side::Right => Some(source + 1).filter(|next| *next < tab.columns.len()),
        };
        let stacked = tab.columns[source].panes.len() > 1;
        if neighbor.is_none() && (!stacked || tab.columns.len() >= MAX_COLUMNS) {
            return Ok(());
        }
        let column = &mut tab.columns[source];
        let pane = column.panes.remove(column.expanded);
        if stacked {
            column.expanded =
                index_after_removal(column.expanded, column.expanded, column.panes.len());
        } else {
            tab.columns.remove(source);
        }
        let selected = match neighbor {
            Some(target) => {
                let target = if !stacked && target > source {
                    target - 1
                } else {
                    target
                };
                let column = &mut tab.columns[target];
                column.expanded += 1;
                column.panes.insert(column.expanded, pane);
                target
            }
            None => {
                let index = match side {
                    Side::Left => 0,
                    Side::Right => tab.columns.len(),
                };
                tab.columns.insert(
                    index,
                    Column {
                        panes: vec![pane],
                        expanded: 0,
                    },
                );
                index
            }
        };
        tab.selected_column = Some(selected);
        Ok(())
    }

    fn set_tab_directory(
        &mut self,
        ids: &mut IdAllocator,
        allowance: usize,
        id: &str,
        directory: Vec<u8>,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        if tab_number(id).is_none() {
            return Err(action_error(
                "invalid-tab",
                "tab directory targets require a canonical tN identity",
            ));
        }
        let tab_index = self.tab_index(id)?;
        let directory = validated_directory(directory)?;
        if !self.tabs[tab_index].pending {
            return self.retarget(ids, tab_index, directory);
        }
        ids.check_pane_start()?;
        // A pick on a pending tab commits it: one first pane at the directory,
        // and the pair hides (EON-C18).
        self.settle_pair(tab_index, operate)?;
        if let Err(detail) = self.start_pane_at(ids, allowance, tab_index, &directory, operate) {
            let failure = action_error("terminal-start", detail);
            return Err(self.restore_pair_marks(tab_index, operate, failure));
        }
        let tab = &mut self.tabs[tab_index];
        tab.directory = directory;
        tab.pending = false;
        tab.selected_popup = None;
        tab.covered_popup = None;
        Ok(())
    }

    /// Changes an established tab's directory and parks a live Agent launched
    /// elsewhere as an ordinary pane, keeping its terminal: at the end of the
    /// selected column, expanded and selected when its popup was shown, or as
    /// the first column of a tab without panes.
    fn retarget(
        &mut self,
        ids: &mut IdAllocator,
        tab_index: usize,
        directory: PathBuf,
    ) -> Result<(), Failure> {
        let tab = &self.tabs[tab_index];
        let parked = tab
            .popups
            .iter()
            .position(|popup| popup.entry == "agent" && popup.launch_directory != directory);
        if parked.is_some() {
            ids.check_pane_identity()?;
        }
        let tab = &mut self.tabs[tab_index];
        tab.directory = directory;
        let Some(index) = parked else {
            return Ok(());
        };
        let popup = tab.popups.remove(index);
        tab.recent_popups.retain(|id| id != &popup.id);
        let shown = tab.selected_popup.as_deref() == Some(&popup.id);
        if shown {
            tab.selected_popup = None;
            tab.covered_popup = None;
        }
        let pane = Pane {
            pinned_name: None,
            tag: None,
            id: format!("p{}", ids.next_pane),
            session: popup.session,
        };
        self.recovered.labels.remove(&popup.id);
        if let Some(run) = self.recovered.stopped.remove(&popup.id) {
            self.recovered.stopped.insert(pane.id.clone(), run);
        }
        ids.next_pane += 1;
        match tab.selected_column {
            Some(selected) => {
                let column = &mut tab.columns[selected];
                column.panes.push(pane);
                if shown {
                    column.expanded = column.panes.len() - 1;
                }
            }
            None => {
                tab.columns.push(Column {
                    panes: vec![pane],
                    expanded: 0,
                });
                tab.selected_column = Some(0);
            }
        }
        Ok(())
    }

    fn definition(&self, id: &str) -> Result<&PopupDefinition, Failure> {
        self.catalog
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| action_error("unknown-popup", format!("popup entry {id} is disabled")))
    }

    fn remove_popup(&mut self, tab_index: usize, popup_index: usize) {
        let tab = &mut self.tabs[tab_index];
        let removed = tab.popups.remove(popup_index);
        self.recovered.labels.remove(&removed.id);
        self.recovered.stopped.remove(&removed.id);
        tab.recent_popups.retain(|id| id != &removed.id);
        if tab.selected_popup.as_deref() == Some(&removed.id) {
            tab.selected_popup = None;
            if let Some(covered) = tab
                .covered_popup
                .take()
                .filter(|covered| tab.popups.iter().any(|popup| &popup.id == covered))
            {
                tab.show_popup(covered, false);
            }
        }
    }

    fn stop_popup(
        &mut self,
        tab_index: usize,
        popup_index: usize,
        operate: &mut impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> Result<(), Failure> {
        let session = self.tabs[tab_index].popups[popup_index].session.id.clone();
        if !self.tabs[tab_index].popups[popup_index]
            .session
            .endpoint
            .as_os_str()
            .is_empty()
        {
            operate(SessionOperation::Stop(session))
                .map_err(|detail| action_error("popup-stop", detail))?;
        }
        self.remove_popup(tab_index, popup_index);
        Ok(())
    }

    fn remove_empty_tab(&mut self, tab_index: usize) {
        let tab = &mut self.tabs[tab_index];
        if !tab.columns.is_empty() {
            return;
        }
        if tab.selected_popup.is_none()
            && let Some(popup) = tab.preferred_popup(|_| true)
        {
            tab.show_popup(popup.id.clone(), false);
        }
        if tab.popups.is_empty() && self.tabs.len() > 1 {
            self.tabs.remove(tab_index);
            self.active = index_after_removal(self.active, tab_index, self.tabs.len());
        }
    }

    /// The target tab: `tab` when named, otherwise the active one or the tab
    /// holding the caller's terminal, with the caller's column and pane when
    /// it is a pane of that tab. A named tab never waives caller validation.
    fn target_tab(
        &self,
        caller: Option<&str>,
        tab: Option<&str>,
    ) -> Result<(usize, Option<(usize, usize)>), Failure> {
        let (implicit, pane) = self.caller_tab(caller)?;
        let Some(tab) = tab else {
            return Ok((implicit, pane));
        };
        let index = self.tab_index(tab)?;
        Ok((index, pane.filter(|_| implicit == index)))
    }

    /// A live tab of this session by its `tN` identity.
    fn tab_index(&self, id: &str) -> Result<usize, Failure> {
        self.tabs
            .iter()
            .position(|tab| tab.id == id)
            .ok_or_else(|| action_error("unknown-tab", format!("tab {id} is not live")))
    }

    /// The active tab, or the tab holding the caller's terminal with the
    /// caller's column and pane when it is a pane.
    fn caller_tab(&self, caller: Option<&str>) -> Result<(usize, Option<(usize, usize)>), Failure> {
        let Some(session) = caller else {
            return Ok((self.active, None));
        };
        for (index, tab) in self.tabs.iter().enumerate() {
            if let Some(pane) = tab.find_pane(|pane| pane.session.id == session) {
                return Ok((index, Some(pane)));
            }
            if tab.popups.iter().any(|popup| popup.session.id == session) {
                return Ok((index, None));
            }
        }
        Err(action_error(
            "unknown-caller",
            "the calling terminal is not part of this session",
        ))
    }

    /// Makes a calling pane its tab's selected pane, so pane actions apply to
    /// it, and returns the selection it replaced.
    fn select(&mut self, tab_index: usize, (column, pane): (usize, usize)) -> Selection {
        let tab = &mut self.tabs[tab_index];
        let previous = Selection {
            tab: tab.id.clone(),
            column: tab.selected_column,
            expanded: (column, tab.columns[column].expanded),
        };
        tab.selected_column = Some(column);
        tab.columns[column].expanded = pane;
        previous
    }

    /// Restores a selection after the caller's action failed or added an
    /// unfocused pane.
    fn restore(&mut self, previous: Selection) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == previous.tab) else {
            return;
        };
        let (column, expanded) = previous.expanded;
        if let Some(item) = tab.columns.get_mut(column)
            && expanded < item.panes.len()
        {
            item.expanded = expanded;
        }
        if previous
            .column
            .is_none_or(|selected| selected < tab.columns.len())
        {
            tab.selected_column = previous.column;
        }
    }

    fn require_established(&self, tab_index: usize) -> Result<(), Failure> {
        if self.tabs[tab_index].pending {
            Err(action_error(
                "choose-directory-first",
                "choose the pending tab directory before changing panes",
            ))
        } else {
            Ok(())
        }
    }

    fn check_session_capacity(&self, allowance: usize) -> Result<(), String> {
        if self.session_count() >= allowance {
            Err(format!("session is limited to {MAX_SESSIONS} terminals"))
        } else {
            Ok(())
        }
    }

    fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.tabs.iter().flat_map(|tab| {
            tab.panes()
                .map(|pane| &pane.session)
                .chain(tab.popups.iter().map(|popup| &popup.session))
        })
    }

    fn session_count(&self) -> usize {
        self.tabs
            .iter()
            .map(|tab| tab.panes().count() + tab.popups.len())
            .sum()
    }
}

/// Each pane with its zero-based column and whether that column expands it.
fn column_panes(tab: &SnapshotTab) -> impl Iterator<Item = (usize, bool, &SnapshotPane)> {
    tab.columns.iter().enumerate().flat_map(|(index, column)| {
        column
            .panes
            .iter()
            .map(move |pane| (index, pane.id == column.expanded, pane))
    })
}

/// The CLI's name for an attention state.
pub(crate) fn attention_name(state: AttentionState) -> &'static str {
    match state {
        AttentionState::NeedsInput => "needs-input",
        AttentionState::Error => "error",
        AttentionState::Finished => "finished",
        AttentionState::Working => "working",
        AttentionState::Background => "background",
        AttentionState::Idle => "idle",
        AttentionState::Unavailable => "unavailable",
    }
}

/// The CLI's name for a needs-input kind.
fn attention_kind_name(kind: AttentionKind) -> &'static str {
    match kind {
        AttentionKind::Permission => "permission",
        AttentionKind::Question => "question",
        AttentionKind::Auth => "auth",
    }
}

/// A terminal's attention state, app and name, the human projection's subset;
/// JSON carries the full record (EON-C31). An empty app or name is none.
fn attention_fields(
    attention: Option<&Attention>,
) -> (Option<&'static str>, Option<&str>, Option<&str>) {
    let record = attention.and_then(|attention| attention.record.as_ref());
    let nonempty = |text: &&str| !text.is_empty();
    (
        attention.map(|attention| attention_name(attention.state)),
        record.map(|record| record.app.as_str()).filter(nonempty),
        record.map(|record| record.name.as_str()).filter(nonempty),
    )
}

fn sidebar_name(sidebar: Sidebar) -> &'static str {
    match sidebar {
        Sidebar::Open => "open",
        Sidebar::Closed => "closed",
        Sidebar::Off => "off",
    }
}

pub(crate) fn human_attention(attention: Option<&Attention>) -> String {
    let (state, app, name) = attention_fields(attention);
    format!(
        "attention={} app={} name={}",
        state.unwrap_or("none"),
        app.unwrap_or("none").escape_debug(),
        name.unwrap_or("none").escape_debug()
    )
}

/// The calling terminal's terminal, tab, and pane or popup, when `session`
/// names one in the snapshot.
pub(crate) fn find_caller<'a>(
    snapshot: &'a Snapshot,
    session: Option<&'a str>,
) -> Option<(&'a str, &'a str, Option<&'a str>, Option<&'a str>)> {
    session.and_then(|session| {
        snapshot.tabs.iter().find_map(|tab| {
            if let Some((_, _, pane)) =
                column_panes(tab).find(|(_, _, pane)| pane.session == session)
            {
                Some((session, tab.id.as_str(), Some(pane.id.as_str()), None))
            } else {
                tab.popups
                    .iter()
                    .find(|popup| popup.session == session)
                    .map(|popup| (session, tab.id.as_str(), None, Some(popup.id.as_str())))
            }
        })
    })
}

fn screen_name(screen: Screen) -> &'static str {
    match screen {
        Screen::Primary => "primary",
        Screen::Alternate => "alternate",
    }
}

/// `eon pane read --json` without the generation and window the CLI puts in
/// front (EON-C35).
pub(crate) fn terminal_text_json(read: &TerminalText) -> impl Serialize {
    object! {
        #[serde(flatten)] target: terminal_json(&read.target, read.caller.as_ref()),
        revision: read.revision, screen: screen_name(read.screen), rows: read.rows,
        columns: read.columns, title: &read.title, directory: path_json(&read.directory),
        text: &read.text, omitted_rows: read.omitted_rows, lossy: true,
    }
}

/// `eon pane history --json` without the generation and window the CLI puts
/// in front (EON-C35): `eon pane read`'s fields, with `omitted_lines` and
/// `cut_bytes` in place of `omitted_rows`.
pub(crate) fn terminal_history_json(history: &TerminalHistory) -> impl Serialize {
    object! {
        #[serde(flatten)] target: terminal_json(&history.target, history.caller.as_ref()),
        revision: history.revision, screen: screen_name(history.screen), rows: history.rows,
        columns: history.columns, title: &history.title, directory: path_json(&history.directory),
        text: &history.text, omitted_lines: history.omitted_lines, cut_bytes: history.cut_bytes,
        lossy: true,
    }
}

/// `eon pane history --edit --json` without the generation and window the
/// CLI puts in front (EON-C35): the target, then the Scrollback popup that
/// opened its snapshot in the target's tab.
pub(crate) fn terminal_editing_json(editing: &Editing) -> impl Serialize {
    let (TargetId::Popup(popup) | TargetId::Pane(popup)) = &editing.popup.id;
    object! {
        #[serde(flatten)] target: terminal_json(&editing.target, editing.caller.as_ref()),
        scrollback: object! { popup, terminal: &editing.popup.terminal },
    }
}

/// `eon pane send --json` without the generation and window the CLI puts in
/// front (EON-C36): what reached the target, `keys` acknowledged `--key`
/// requests, and the failure of the Enter after the paste or of the key after
/// `keys` with whether that one may have arrived. No bytes means no paste, so
/// `bracketed` is null.
pub(crate) fn terminal_sent_json<'a>(
    sent: &'a Sent,
    bytes: usize,
    enter: bool,
    keys: usize,
    failed: Option<&'a (Failure, bool)>,
) -> impl Serialize {
    object! {
        #[serde(flatten)] target: terminal_json(&sent.target, sent.caller.as_ref()),
        bytes, bracketed: (bytes != 0).then_some(sent.bracketed), enter, keys,
        delivery_uncertain: failed.is_some_and(|(_, uncertain)| *uncertain),
        #[serde(flatten)] error: failed.map(|(error, _)| object! { error: failure_object(error) }),
    }
}

/// `eon pane send --json` when nothing was acknowledged (EON-C36): the error,
/// and whether the failed operation may have been delivered all the same.
pub(crate) fn send_failure_json(failure: &Failure, delivery_uncertain: bool) -> String {
    json_line(&object! { schema_version: 1, delivery_uncertain, error: failure_object(failure) })
}

/// A target's `session`, `tab`, `pane`, `popup` and `terminal`, then the
/// calling terminal as `eon session` reports `caller`.
fn terminal_json<'a>(
    target: &'a TerminalTarget,
    caller: Option<&'a TerminalTarget>,
) -> impl Serialize {
    object! { #[serde(flatten)] target: target_json(target), caller: caller.map(caller_json) }
}

/// A target's `session`, `tab`, `pane`, `popup` and `terminal`.
fn target_json(target: &TerminalTarget) -> impl Serialize {
    let (pane, popup) = target_ids(&target.id);
    object! {
        session: &target.workspace, tab: &target.tab, pane, popup, terminal: &target.terminal,
    }
}

/// The calling terminal as `eon session` reports `caller`.
pub(crate) fn caller_json(caller: &TerminalTarget) -> impl Serialize {
    let (pane, popup) = target_ids(&caller.id);
    object! { terminal: &caller.terminal, tab: &caller.tab, pane, popup }
}

/// `pane` and `popup`, one of them null.
pub(crate) fn target_ids(id: &TargetId) -> (Option<&str>, Option<&str>) {
    match id {
        TargetId::Pane(id) => (Some(id), None),
        TargetId::Popup(id) => (None, Some(id)),
    }
}

fn describe_recovery(output: &mut String, snapshot: &Snapshot) {
    if let Some(report) = &snapshot.recovery {
        let state = match report.state {
            eon_workspace_protocol::v53::RecoveryState::Restored => "restored",
            eon_workspace_protocol::v53::RecoveryState::Degraded => "degraded",
        };
        output.push_str(&format!(
            "recovery {state} {} {}\n",
            report.code,
            terminal_text(&report.detail)
        ));
        if let Some(path) = &report.preserved_path {
            output.push_str(&format!(
                "preserved checkpoint {}\n",
                String::from_utf8_lossy(path).escape_debug()
            ));
        }
    }
    if let Some(failure) = &snapshot.checkpoint_failure {
        output.push_str(&failure_human(failure));
    }
}

pub(crate) fn human(snapshot: &Snapshot) -> String {
    let mut output = format!(
        "active {}\nsidebar {}\ninput_locked {}\n",
        snapshot.active_tab,
        sidebar_name(snapshot.sidebar),
        snapshot.input_locked,
    );
    describe_recovery(&mut output, snapshot);
    for tab in &snapshot.tabs {
        output.push_str(&format!(
            "tab {} directory={} selected={} popup={} pending={} active={} attention={}\n",
            tab.id,
            String::from_utf8_lossy(&tab.directory).escape_debug(),
            tab.selected_pane.as_deref().unwrap_or("none"),
            tab.selected_popup.as_deref().unwrap_or("none"),
            tab.pending,
            tab.id == snapshot.active_tab,
            tab.attention_rollup.map_or("none", attention_name),
        ));
        if tab.inert {
            output.push_str("  inert: saved without a live target\n");
        }
        for (column, expanded, pane) in column_panes(tab) {
            output.push_str(&format!(
                "  pane {} column={} expanded={} terminal={} live={} label={} {}\n",
                pane.id,
                column + 1,
                expanded,
                pane.session,
                pane.live,
                pane.label.escape_debug(),
                human_attention(pane.attention.as_ref()),
            ));
            if let Some(reason) = pane.stopped_reason {
                output.push_str(&format!("    stopped: {}\n", reason.as_str()));
            }
        }
        for popup in &tab.popups {
            let entry = snapshot
                .entries
                .iter()
                .find(|entry| entry.id == popup.entry);
            output.push_str(&format!(
                "  popup {} entry={} label={} key={} terminal={} chosen={} {}\n",
                popup.id,
                popup.entry,
                popup.display_label(&snapshot.entries),
                entry.map_or_else(
                    || "?".into(),
                    |entry| entry
                        .shortcut
                        .bound()
                        .map_or_else(|| "none".into(), shortcut_text)
                ),
                popup.session,
                tab.selected_popup.as_deref() == Some(&popup.id),
                human_attention(popup.attention.as_ref()),
            ));
            if let Some(reason) = popup.stopped_reason {
                output.push_str(&format!("    stopped: {}\n", reason.as_str()));
            }
            if popup.catalog_missing {
                output.push_str("    catalog entry missing\n");
            }
        }
    }
    if let Some(running) = &snapshot.running {
        for (kind, entry) in std::iter::once(("this", &running.this)).chain(
            running
                .others
                .iter()
                .flatten()
                .map(|entry| ("other", entry)),
        ) {
            output.push_str(&format!("running {kind} window={} generation={} name={} started_at={} live_terminals={} state={}\n",
                super::windows::canonical_window_id(entry.window.as_deref(), &entry.generation),
                entry.generation.escape_debug(),
                entry.name.as_deref().unwrap_or("unknown").escape_debug(),
                entry.started_at.map_or_else(|| "unknown".into(), |v| v.to_string()),
                entry.live_terminals.map_or_else(|| "unknown".into(), |v| v.to_string()),
                window_state(entry.state)));
        }
    }
    output.push_str(&human_busy(snapshot.busy.as_ref()));
    output
}

/// One `busy` line per busy terminal (EON-C10, EON-C11).
pub(crate) fn human_busy(busy: Option<&BusyTerminals>) -> String {
    let Some(busy) = busy else {
        return String::new();
    };
    let mut output = String::new();
    for terminal in &busy.terminals {
        let (kind, id) = match &terminal.target.id {
            TargetId::Pane(id) => ("pane", id),
            TargetId::Popup(id) => ("popup", id),
        };
        output.push_str(&format!(
            "busy session={} tab={} {kind}={} terminal={} name={}\n",
            terminal.target.workspace,
            terminal.target.tab,
            id,
            terminal.target.terminal,
            terminal.name.escape_debug()
        ));
    }
    if busy.omitted > 0 {
        output.push_str(&format!("busy omitted={}\n", busy.omitted));
    }
    output
}

/// The window's busy terminals as `busy` (EON-C10); each terminal's name only
/// with `names`.
pub(crate) fn busy_json(terminals: &[BusyTerminal], omitted: u16, names: bool) -> impl Serialize {
    object! {
        terminals: terminals.iter().map(|terminal| object! {
            #[serde(flatten)] target: target_json(&terminal.target),
            #[serde(flatten)] name: names.then(|| object! { name: &terminal.name }),
        }).collect::<Vec<_>>(),
        omitted,
    }
}

pub(crate) fn pane_json(pane: &SnapshotPane, column: usize, expanded: bool) -> impl Serialize {
    object! {
        id: &pane.id, column, expanded, terminal: &pane.session,
        live: pane.live, label: &pane.label,
        pinned_name: &pane.pinned_name, tag: &pane.tag,
        state: if pane.stopped_reason.is_some() || !pane.live { "stopped" } else { "live" },
        stopped_reason: pane.stopped_reason.map(|reason| reason.as_str()),
        attention: attention_json(pane.attention.as_ref()),
    }
}

pub(crate) fn snapshot_popup_json(popup: &SnapshotPopup, chosen: bool) -> impl Serialize {
    object! {
        id: &popup.id, entry: &popup.entry, terminal: &popup.session,
        chosen,
        state: if popup.stopped_reason.is_some() { "stopped" } else { "live" },
        stopped_reason: popup.stopped_reason.map(|reason| reason.as_str()),
        catalog_state: if popup.catalog_missing { "missing" } else { "present" },
        label: &popup.saved_label, launch_directory: popup.launch_directory.as_deref().map(path_json),
        attention: attention_json(popup.attention.as_ref()),
    }
}

pub(crate) fn tab_json(tab: &SnapshotTab) -> impl Serialize {
    object! {
        id: &tab.id, directory: path_json(&tab.directory), pending: tab.pending,
        content_state: if tab.inert { "inert" } else { "normal" },
        inert_reason: tab.inert.then_some("saved-without-live-target"),
        selected_pane: &tab.selected_pane, selected_popup: &tab.selected_popup,
        attention_rollup: tab.attention_rollup.map(attention_name),
        panes: column_panes(tab)
            .map(|(column, expanded, pane)| pane_json(pane, column + 1, expanded))
            .collect::<Vec<_>>(),
        popups: tab.popups.iter()
            .map(|popup| {
                snapshot_popup_json(popup, tab.selected_popup.as_deref() == Some(&popup.id))
            })
            .collect::<Vec<_>>(),
    }
}

pub(crate) fn recovery_json(recovery: &eon_workspace_protocol::v53::Recovery) -> impl Serialize {
    use eon_workspace_protocol::v53::RecoveryState;
    object! {
        state: match recovery.state { RecoveryState::Restored => "restored", RecoveryState::Degraded => "degraded" },
        reason: object! { code: &recovery.code, detail: &recovery.detail },
        preserved_path: recovery.preserved_path.as_deref().map(path_json),
    }
}

pub(crate) fn json_inventory(
    hosts: &[eon_workspace_protocol::v53::TerminalInventory],
) -> serde_json::Value {
    serde_json::Value::Array(hosts.iter().map(|host| serde_json::json!({
        "terminal": host.terminal, "run": host.run, "origin_build": host.origin_build,
        "management_version": host.management_version, "record_generation": host.record_generation,
        "orbs": host.orbs, "orbf": host.orbf,
    })).collect())
}

pub(crate) fn json(snapshot: &Snapshot) -> impl Serialize {
    let focus = snapshot.focus.as_ref().map(|focus| serde_json::json!({
        "window_focused": focus.window_focused,
        "target": focus.target.as_ref().map(|target| {
            let (pane, popup) = target_ids(&target.id);
            serde_json::json!({"session": target.workspace, "tab": target.tab, "pane": pane, "popup": popup, "terminal": target.terminal})
        }),
    }));
    let google_quota = snapshot.google_quota.as_ref().map(|quota| {
        let state = match quota.state {
            GoogleQuotaState::Fresh => "fresh",
            GoogleQuotaState::Stale => "stale",
        };
        quota_json(state, quota.observed_at, &quota.windows)
    });
    object! {
        focus, created_build: &snapshot.created_build, active_build: &snapshot.active_build,
        recovery: snapshot.recovery.as_ref().map(recovery_json),
        checkpoint_failure: snapshot.checkpoint_failure.as_ref().map(failure_object),
        active_tab: &snapshot.active_tab, input_locked: snapshot.input_locked,
        geometry: object! {
            side_margin: snapshot.geometry.side_margin,
            vertical_margin: snapshot.geometry.vertical_margin,
        },
        entries: snapshot.entries.iter().map(|entry| {
            let (keybinding, overridden_by, default_keybinding) = match &entry.shortcut {
                PopupKey::Bound(shortcut) => (Some(shortcut_text(shortcut)), None, None),
                PopupKey::Unbound => (None, None, None),
                PopupKey::Overridden { default, by } => {
                    (None, Some(by.as_str()), Some(shortcut_text(default)))
                }
            };
            object! {
                id: &entry.id, label: &entry.label, keybinding, overridden_by, default_keybinding,
            }
        }).collect::<Vec<_>>(),
        tabs: snapshot.tabs.iter().map(tab_json).collect::<Vec<_>>(),
        sidebar: sidebar_name(snapshot.sidebar),
        codex_quota: codex_quota_json(snapshot.codex_quota.as_ref()),
        claude_quota: claude_quota_json(snapshot.claude_quota.as_ref()),
        google_quota,
        codex_quota_failure: snapshot.codex_quota_failure.map(quota_failure_json),
        claude_quota_failure: snapshot.claude_quota_failure.map(quota_failure_json),
        google_quota_failure: snapshot.google_quota_failure.map(quota_failure_json),
        attention_queue: snapshot.attention_queue.iter().map(|entry| object! {
            session: &entry.workspace, tab: &entry.tab, target: &entry.target,
            attention: attention_json(Some(&entry.attention)),
        }).collect::<Vec<_>>(),
        running: snapshot.running.as_ref().map(|running| object! {
            this: window_json(&running.this, false),
            others: running.others.as_ref()
                .map(|others| {
                    others.iter().map(|entry| window_json(entry, true)).collect::<Vec<_>>()
                }),
            omitted: running.omitted,
        }),
        busy: snapshot.busy.as_ref().map(|busy| busy_json(&busy.terminals, busy.omitted, true)),
    }
}

fn window_state(state: eon_workspace_protocol::v53::WindowState) -> &'static str {
    use eon_workspace_protocol::v53::WindowState;
    match state {
        WindowState::Live => "live",
        WindowState::Incompatible => "incompatible",
        WindowState::Unreachable => "unreachable",
    }
}

fn window_json(
    entry: &eon_workspace_protocol::v53::WindowEntry,
    include_state: bool,
) -> impl Serialize {
    let window = super::windows::canonical_window_id(entry.window.as_deref(), &entry.generation);
    object! {
        window, generation: &entry.generation,
        created_build: &entry.created_build, active_build: &entry.active_build, name: &entry.name,
        started_at: entry.started_at, live_terminals: entry.live_terminals,
        // Read here from the window's own root, not from the EONW entry (eon-yp6vg.7.4).
        client: "shipping",
        #[serde(flatten)]
        state: include_state.then(|| object! { state: window_state(entry.state) }),
    }
}

/// The full attention record, or `null` without attention.
pub(crate) fn attention_json(attention: Option<&Attention>) -> Option<impl Serialize> {
    let (Some(state), app, name) = attention_fields(attention) else {
        return None;
    };
    let record = attention.and_then(|attention| attention.record.as_ref());
    fn text(text: &str) -> Option<&str> {
        Some(text).filter(|text| !text.is_empty())
    }
    Some(object! {
        state, app, name,
        kind: record.and_then(|record| record.kind.map(attention_kind_name)),
        progress: record.and_then(|record| record.progress),
        title: record.and_then(|record| text(&record.title)),
        message: record.and_then(|record| text(&record.message)),
        changed_at: record.map(|record| record.changed_at),
        stale: record.map(|record| record.stale),
        others: record.map(|record| record.others),
    })
}

/// `eon agent`'s quota facts (EON-C40): the session JSON's Codex and Claude keys, then where
/// each provider's facts came from and why no source has a provider.
pub(crate) fn quota_facts_json(
    codex: (Option<&CodexQuota>, Option<QuotaFailure>),
    claude: (Option<&ClaudeQuota>, Option<QuotaFailure>),
    sources: serde_json::Map<String, serde_json::Value>,
    unreadable: serde_json::Map<String, serde_json::Value>,
) -> String {
    let facts = object! {
        codex_quota: codex_quota_json(codex.0), claude_quota: claude_quota_json(claude.0),
        codex_quota_failure: codex.1.map(quota_failure_json),
        claude_quota_failure: claude.1.map(quota_failure_json),
        quota_source: sources, quota_unreadable: unreadable,
    };
    // serde_json's own escaping, which the sources and reasons always had: the quota
    // facts carry no control characters (EON-C27).
    serde_json::to_string(&facts).expect("quota facts JSON is representable")
}

fn codex_quota_json(quota: Option<&CodexQuota>) -> Option<impl Serialize> {
    quota.map(|quota| {
        let state = match quota.state {
            CodexQuotaState::Fresh => "fresh",
            CodexQuotaState::Stale => "stale",
            CodexQuotaState::Blocked => "blocked",
            CodexQuotaState::Unknown => "unknown",
        };
        quota_json(state, quota.observed_at, &quota.windows)
    })
}

fn claude_quota_json(quota: Option<&ClaudeQuota>) -> Option<impl Serialize> {
    quota.map(|quota| {
        let state = match quota.state {
            ClaudeQuotaState::Fresh => "fresh",
            ClaudeQuotaState::Stale => "stale",
        };
        quota_json(state, quota.observed_at, &quota.windows)
    })
}

fn quota_milliseconds(seconds: u64) -> u128 {
    u128::from(seconds) * 1000
}

fn quota_json(state: &'static str, observed_at: u64, windows: &[QuotaWindow]) -> impl Serialize {
    object! {
        state, observed_at: quota_milliseconds(observed_at),
        windows: windows.iter().map(|window| object! {
            duration_minutes: window.duration_minutes, remaining_percent: window.remaining_percent,
            resets_at: window.resets_at.map(quota_milliseconds), scope: &window.scope,
        }).collect::<Vec<_>>(),
    }
}

/// The provider's last failed read (EON-C27).
fn quota_failure_json(failure: QuotaFailure) -> impl Serialize {
    object! {
        at: quota_milliseconds(failure.at),
        reason: super::quota::failure_reason(failure.reason),
    }
}

/// The window's sessions in order, one line each (`eon session ls`).
pub(crate) fn list_human(snapshot: &Snapshot) -> String {
    let mut output: String = snapshot
        .workspaces
        .iter()
        .map(|workspace| {
            format!(
                "{} shown={} tabs={} attention={} recency={} name={}\n",
                workspace.id,
                workspace.id == snapshot.active_workspace,
                workspace.tab_count,
                workspace.attention.map_or("none", attention_name),
                workspace.recency,
                workspace
                    .name
                    .as_ref()
                    .map_or_else(|| "none".into(), |name| format!("{name:?}")),
            )
        })
        .collect();
    describe_recovery(&mut output, snapshot);
    output
}

/// One session object, shared by inspection and event output.
pub(crate) fn workspace_json(
    workspace: &eon_workspace_protocol::v53::WorkspaceInfo,
    shown: bool,
) -> impl Serialize {
    object! {
        id: &workspace.id, #[serde(flatten)] registration: registration_json(workspace),
        name: &workspace.name, shown, tabs: workspace.tab_count,
        attention: workspace.attention.map(attention_name), recency: workspace.recency,
    }
}

pub(crate) fn registration_json(
    workspace: &eon_workspace_protocol::v53::WorkspaceInfo,
) -> impl Serialize {
    object! {
        persistent_id: &workspace.persistent_id,
        registration_error: workspace.registration_error.as_ref().map(failure_object),
    }
}

/// The local handles, persistent IDs, names and summaries of this window's members.
/// (`eon session ls --json`).
pub(crate) fn list_json(snapshot: &Snapshot) -> impl Serialize {
    object! {
        created_build: &snapshot.created_build, active_build: &snapshot.active_build,
        recovery: snapshot.recovery.as_ref().map(recovery_json),
        checkpoint_failure: snapshot.checkpoint_failure.as_ref().map(failure_object),
        sessions: snapshot.workspaces.iter()
            .map(|workspace| workspace_json(workspace, workspace.id == snapshot.active_workspace))
            .collect::<Vec<_>>(),
    }
}

/// Every effect `action` may have in the current state (EON-C10 Control
/// authority), so admission sees it before any effect. `routed` is the
/// window's workspaces with the request's caller, or `None` when there is no
/// workspace owner or the caller cannot be routed: every arm that depends on
/// state routes its caller first and refuses before any effect, so an
/// unroutable request has only its unconditional effects.
///
/// There is no wildcard arm: a new action does not compile until it is
/// classified here.
pub(crate) fn required_effects(
    action: &Action,
    routed: Option<(&WorkspaceSet, Option<&str>)>,
) -> Required {
    use Effect::{Arrange, Close, Inspect, Lifecycle, Read, Run, Send};
    let of = Effects::of;
    // The caller's workspace, where every state-dependent effect happens.
    let routed = routed.and_then(|(set, caller)| {
        let index = set.caller_workspace(caller).ok()?;
        Some((set, &set.workspaces[index], caller))
    });
    let in_state = |effects: &dyn Fn(&WorkspaceSet, &Workspace, Option<&str>) -> Effects| {
        routed.map_or(Effects::NONE, |(set, workspace, caller)| {
            effects(set, workspace, caller)
        })
    };
    let tab_state = |tab: &str, effects: &dyn Fn(&Workspace, usize) -> Effects| {
        in_state(&|_, workspace, _| {
            workspace
                .tab_index(tab)
                .map_or(Effects::NONE, |index| effects(workspace, index))
        })
    };
    // Every start or stop also changes the layout or the selection: a tab,
    // workspace, column or pane appears or goes, and focus may move to it.
    let starts = of(Run).with(Arrange);
    let stops = of(Close).with(Arrange);
    match action {
        Action::Workspace(action) => match action {
            WorkspaceAction::Inspect
            | WorkspaceAction::InspectWorkspace { .. }
            | WorkspaceAction::InspectRuntime
            | WorkspaceAction::InspectPresentation => Required::new(of(Inspect)),
            WorkspaceAction::Present { .. } | WorkspaceAction::ReloadPresentation { .. } => {
                Required::new(of(Lifecycle))
            }
            WorkspaceAction::CreateTab | WorkspaceAction::NewWorkspace { .. } => {
                Required::new(starts)
            }
            WorkspaceAction::SwitchWorkspace { .. }
            | WorkspaceAction::RenameWorkspace { .. }
            | WorkspaceAction::Move(_)
            | WorkspaceAction::Focus(Direction::Left | Direction::Right) => {
                Required::new(of(Arrange))
            }
            WorkspaceAction::CloseWorkspace { .. } | WorkspaceAction::CloseTab { .. } => {
                Required::new(stops)
            }
            // Focusing a pane dismisses its tab's popup (`focus_id`).
            WorkspaceAction::FocusId(id) => {
                let effects = of(Arrange).union(in_state(&|_, workspace, _| {
                    workspace
                        .tabs
                        .iter()
                        .position(|tab| tab.find_pane(|pane| &pane.id == id).is_some())
                        .map_or(Effects::NONE, |index| workspace.dismissal_effects(index))
                }));
                let scrollback =
                    routed.is_some_and(|(set, _, caller)| set.is_scrollback_popup(caller, id));
                if scrollback {
                    Required::governed(effects.with(Read))
                } else {
                    Required::new(effects)
                }
            }
            WorkspaceAction::Focus(Direction::Up | Direction::Down) => {
                Required::new(of(Arrange).union(in_state(&|_, workspace, _| {
                    workspace.dismissal_effects(workspace.active)
                })))
            }
            // A pending tab starts its first pane, and every accepted pick
            // records a Zoxide visit.
            WorkspaceAction::SetTabDirectory { .. } => Required::new(starts),
        },
        // Every intent may start an entry or run the pair's switch.
        Action::InvokePopup {
            tab, entry, intent, ..
        } => {
            let effects = starts.union(tab_state(tab, &|workspace, index| {
                Effects::NONE.with_if(workspace.invocation_stops(index, entry), Close)
            }));
            // A fixed key or Files move into Eon's own pair (leaving quick
            // search, `cd` to the tab directory) or Workspaces picker (Enter);
            // not a content command.
            let sends = routed.is_some_and(|(set, _, caller)| {
                set.pair(caller, tab, entry).is_some()
                    || (*intent == InvokeIntent::Toggle
                        && set.shown_picker(caller, tab, entry).is_some())
            });
            let effects = effects.with_if(sends, Send);
            if routed.is_some_and(|(set, _, caller)| set.is_scrollback(caller, entry)) {
                Required::governed(effects.with(Read))
            } else {
                Required::new(effects)
            }
        }
        Action::DismissPopup(target) => Required::new(
            of(Arrange).union(tab_state(&target.tab, &|workspace, index| {
                workspace.popup_dismissal_effects(index, &target.instance)
            })),
        ),
        Action::RevealFiles { tab, .. } => {
            Required::new(starts.union(in_state(&|_, workspace, caller| {
                Effects::NONE.with_if(
                    workspace
                        .target_tab(caller, tab.as_deref())
                        .is_ok_and(|(index, _)| {
                            workspace.tabs[index]
                                .popups
                                .iter()
                                .any(|popup| popup.entry == FILES_ENTRY)
                        }),
                    Send,
                )
            })))
        }
        Action::CreateColumn => Required::new(starts.union(in_state(&|_, workspace, _| {
            workspace.dismissal_effects(workspace.active)
        }))),
        Action::CreatePane { tab, focus, .. } => {
            Required::new(starts.union(in_state(&|_, workspace, caller| {
                if !*focus {
                    return Effects::NONE;
                }
                workspace
                    .target_tab(caller, tab.as_deref())
                    .map_or(Effects::NONE, |(index, _)| {
                        workspace.dismissal_effects(index)
                    })
            })))
        }
        Action::LaunchTab { .. } => Required::new(starts),
        // The Editor popup's reuse, popup and pane routes.
        Action::Edit { .. } => Required::new(starts.union(in_state(&|_, workspace, caller| {
            workspace
                .caller_tab(caller)
                .map_or(Effects::NONE, |(index, _)| {
                    workspace.dismissal_effects(index)
                })
        }))),
        Action::ClosePane { .. } | Action::CloseColumn { .. } => Required::new(stops),
        Action::RenamePane { .. }
        | Action::MovePaneSideways(_)
        | Action::ToggleSidebar
        | Action::SetSidebar { .. }
        | Action::InputLock(_)
        | Action::FocusAttention { .. }
        | Action::NextAttention
        | Action::PreviousAttention => Required::new(of(Arrange)),
        Action::ReadTerminal { .. } | Action::ReadTerminalHistory { .. } => {
            Required::governed(of(Read))
        }
        // Opening it over the tab stops nothing: displacing a transient popup
        // is refused first, and covering a keep-alive one is Arrange.
        Action::EditTerminalHistory { .. } => Required::governed(starts.with(Read)),
        Action::SendTerminal { .. } => Required::governed(of(Send)),
        Action::Subscribe { .. } => Required::new(of(Inspect)),
    }
}

pub(crate) fn failure_human(failure: &Failure) -> String {
    let mut output = format!(
        "error {}: {}\n",
        failure.code,
        terminal_text(&failure.detail)
    );
    if let Some(effect) = &failure.checkpoint {
        output.push_str(&format!("durability: {}\n", effect.durability.as_str()));
        for (label, ids) in [
            ("started", &effect.started),
            ("stopped", &effect.stopped),
            ("registrations", &effect.registrations),
        ] {
            if !ids.is_empty() {
                output.push_str(&format!("{label}: {}\n", ids.join(", ")));
            }
        }
    }
    output
}

/// Text for a terminal: control and other unprintable characters are escaped,
/// so a detail cannot drive the terminal, while quotes, backslashes and line
/// breaks stay as written, so a command in it can be pasted.
pub(crate) fn terminal_text(text: &str) -> String {
    let mut printable = String::new();
    for character in text.chars() {
        match character {
            '\\' | '\'' | '"' | '\n' => printable.push(character),
            character => printable.extend(character.escape_debug()),
        }
    }
    printable
}

/// Text for one terminal line: like `terminal_text`, with line breaks escaped
/// so an embedded operand cannot split its diagnostic.
pub(crate) fn inline_text(text: &str) -> String {
    terminal_text(text).replace('\n', "\\n")
}

pub(crate) fn failure_json(failure: &Failure) -> String {
    error_json(&failure.code, &failure.detail)
}

/// EON-C10's versioned JSON error line.
pub fn error_json(code: &str, detail: &str) -> String {
    json_line(&object! { schema_version: 1, error: object! { code, detail } })
}

pub(crate) fn failure_object(failure: &Failure) -> impl Serialize {
    object! {
        code: &failure.code, detail: &failure.detail,
        #[serde(flatten)] effect: failure.checkpoint.as_ref().map(|effect| object! {
            durability: effect.durability.as_str(),
            started: &effect.started, stopped: &effect.stopped, registrations: &effect.registrations,
        }),
    }
}

/// Whether `a` and `b` name the same directory, whatever their spelling
/// (`/tmp` and `/private/tmp` on macOS).
pub(crate) fn same_directory(a: &Path, b: &Path) -> bool {
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.is_dir() && b.is_dir() && (a.dev(), a.ino()) == (b.dev(), b.ino()),
        _ => false,
    }
}

/// The caller's logical working directory: an absolute, bounded, dot-free `$PWD`
/// naming the physical current directory, otherwise the physical path.
pub(crate) fn working_directory() -> io::Result<PathBuf> {
    let (physical, logical) = (std::env::current_dir()?, std::env::var_os("PWD"));
    Ok(prefer_logical(&physical, logical.as_deref().map(Path::new)))
}

/// Whether any `/`-separated segment is `.` or `..`, which POSIX rejects in `PWD`.
pub(crate) fn has_dot_components(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    bytes.split(|b| *b == b'/').any(|s| s == b"." || s == b"..")
}

fn prefer_logical(physical: &Path, logical: Option<&Path>) -> PathBuf {
    logical
        .filter(|&logical| {
            logical.is_absolute()
                && !has_dot_components(logical)
                && logical.as_os_str().as_bytes().len() <= MAX_DIRECTORY_BYTES
                && same_directory(physical, logical)
        })
        .unwrap_or(physical)
        .to_path_buf()
}

/// An absolute `--dir` keeps its spelling; a relative one joins the logical cwd.
/// `std::path::absolute` removes `.` and collapses redundant interior separators
/// while preserving symlinks, `..`, and exactly two leading slashes.
pub(crate) fn absolute_directory(directory: impl AsRef<Path>) -> io::Result<PathBuf> {
    let directory = directory.as_ref();
    let path = if directory.is_absolute() {
        directory.to_path_buf()
    } else {
        working_directory()?.join(directory)
    };
    std::path::absolute(path)
}

pub(crate) fn validate_initial_directory(directory: &Path) -> Result<(), String> {
    let bytes = directory.as_os_str().as_bytes();
    if !directory.is_absolute() || bytes.len() > MAX_DIRECTORY_BYTES || bytes.contains(&0) {
        return Err("Eon launch directory must be one bounded absolute Unix path".into());
    }
    if !fs::metadata(directory)
        .map_err(|error| format!("cannot inspect Eon launch directory: {error}"))?
        .is_dir()
    {
        return Err("Eon launch directory is not a directory".into());
    }
    Ok(())
}

fn validated_directory(directory: Vec<u8>) -> Result<PathBuf, Failure> {
    if directory.is_empty()
        || directory.len() > MAX_DIRECTORY_BYTES
        || directory.contains(&0)
        || directory[0] != b'/'
    {
        return Err(action_error(
            "invalid-directory",
            "tab launch directory must be one bounded absolute Unix path",
        ));
    }
    let directory = PathBuf::from(OsString::from_vec(directory));
    if !fs::metadata(&directory).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(action_error(
            "invalid-directory",
            "tab launch directory is unavailable or not a directory",
        ));
    }
    Ok(directory)
}

pub(crate) fn tab_number(value: &str) -> Option<usize> {
    eon_workspace_protocol::ids::ordinal(value, 't')?
        .try_into()
        .ok()
}

fn index_after_removal(selected: usize, removed: usize, remaining: usize) -> usize {
    if selected > removed {
        selected - 1
    } else {
        selected.min(remaining.saturating_sub(1))
    }
}

/// Persistent IDs in the inventory are raw registry bodies.
pub(crate) fn resolve_target<'a>(
    workspaces: impl Iterator<Item = (&'a str, Option<&'a str>, Option<&'a str>)>,
    target: &WorkspaceTarget,
) -> Result<usize, Failure> {
    use eon_workspace_protocol::ids::{local_id, persistent_session};

    let valid = match target {
        WorkspaceTarget::LocalId(id) => local_id(id, "s"),
        WorkspaceTarget::PersistentId(id) => persistent_session(id).is_some(),
        WorkspaceTarget::Name(name) => {
            eon_workspace_protocol::v53::validate_workspace_name(name).is_ok()
        }
    };
    if !valid {
        return Err(action_error(
            "malformed-action",
            format!("invalid session target {target:?}"),
        ));
    }
    let value = match target {
        WorkspaceTarget::LocalId(id)
        | WorkspaceTarget::PersistentId(id)
        | WorkspaceTarget::Name(id) => id,
    };
    let persistent = persistent_session(value);
    let mut matches = workspaces
        .enumerate()
        .filter(|(_, (id, name, durable))| match target {
            WorkspaceTarget::LocalId(_) => *id == value,
            WorkspaceTarget::PersistentId(_) => *durable == persistent,
            WorkspaceTarget::Name(_) => *name == Some(value.as_str()),
        });
    let Some(first) = matches.next() else {
        return Err(action_error(
            "unknown-session",
            format!("session {value} is not live in this window"),
        ));
    };
    let Some(second) = matches.next() else {
        return Ok(first.0);
    };
    Err(action_error(
        "ambiguous-session",
        format!(
            "session {value} matches {}",
            [first, second]
                .into_iter()
                .chain(matches)
                .map(|(_, (id, _, _))| id)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ))
}

fn action_error(code: &'static str, detail: impl Into<String>) -> Failure {
    Failure {
        checkpoint: None,
        code: code.into(),
        detail: detail.into(),
    }
}

fn shortcut_text(shortcut: &eon_workspace_protocol::v53::Shortcut) -> String {
    eon_workspace_protocol::shortcuts::config_chord(shortcut.modifiers, &shortcut.key)
}

/// A CLI JSON object with its keys in the order written: `key: value`, `key`
/// for the variable of that name, and `#[serde(flatten)] key: value` for
/// another object's keys, none from a `None`. Each field's type is a type
/// parameter, so serde writes the fields in declaration order where a
/// `serde_json::Map` (no `preserve_order`) would sort them.
macro_rules! object {
    ($($(#[$attribute:meta])* $key:ident $(: $value:expr)?),* $(,)?) => {{
        #[derive(::serde::Serialize)]
        struct Object<$(#[allow(non_camel_case_types, reason = "generic names match the JSON keys")] $key),*> {
            $($(#[$attribute])* $key: $key),*
        }
        Object { $($key $(: $value)?),* }
    }};
}
pub(crate) use object;

/// serde_json's compact output, except that every control character but line
/// feed, carriage return and tab is `\u00xx`, so DEL and C1 cannot drive a
/// terminal, and popup margins print as Rust writes them (`8`, not `8.0`).
struct CliFormatter;

impl serde_json::ser::Formatter for CliFormatter {
    fn write_string_fragment<W: ?Sized + std::io::Write>(
        &mut self,
        writer: &mut W,
        mut fragment: &str,
    ) -> std::io::Result<()> {
        while let Some((index, control)) = fragment.char_indices().find(|(_, c)| c.is_control()) {
            write!(
                writer,
                "{}\\u{:04x}",
                &fragment[..index],
                u32::from(control)
            )?;
            fragment = &fragment[index + control.len_utf8()..];
        }
        writer.write_all(fragment.as_bytes())
    }

    fn write_char_escape<W: ?Sized + std::io::Write>(
        &mut self,
        writer: &mut W,
        escape: serde_json::ser::CharEscape,
    ) -> std::io::Result<()> {
        use serde_json::ser::{CharEscape, CompactFormatter};
        match escape {
            CharEscape::Backspace => writer.write_all(b"\\u0008"),
            CharEscape::FormFeed => writer.write_all(b"\\u000c"),
            escape => CompactFormatter.write_char_escape(writer, escape),
        }
    }

    fn write_f32<W: ?Sized + std::io::Write>(
        &mut self,
        writer: &mut W,
        value: f32,
    ) -> std::io::Result<()> {
        write!(writer, "{value}")
    }
}

/// `value` as CLI JSON text.
pub(crate) fn json_text(value: &(impl Serialize + ?Sized)) -> String {
    let mut text = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut text,
            CliFormatter,
        ))
        .expect("CLI JSON is representable");
    String::from_utf8(text).expect("serde_json writes UTF-8")
}

/// `value` as one line of CLI JSON.
pub(crate) fn json_line(value: &(impl Serialize + ?Sized)) -> String {
    json_text(value) + "\n"
}

/// A path as JSON: a string when its bytes are UTF-8, else its exact bytes.
#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum PathJson<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
}

pub(crate) fn path_json(bytes: &[u8]) -> PathJson<'_> {
    std::str::from_utf8(bytes).map_or(PathJson::Bytes(bytes), PathJson::Text)
}

fn binding_json(binding: &EffectiveBinding) -> serde_json::Value {
    serde_json::json!({
        "action": binding.action,
        "group": binding.group,
        "label": binding.label,
        "display": binding.display,
        "chords": binding
            .chords
            .iter()
            .map(|chord| {
                serde_json::json!({
                    "config": chord.config,
                    "display": chord.display,
                })
            })
            .collect::<Vec<_>>(),
        "source": binding.source,
        "overridden_by": binding
            .overridden_by
            .iter()
            .map(|source| {
                serde_json::json!({
                    "config": source.config,
                    "display": source.display,
                    "kind": source.kind,
                    "id": source.id,
                    "label": source.label,
                })
            })
            .collect::<Vec<_>>(),
    })
}

fn popup_json(popup: &EffectivePopup) -> serde_json::Value {
    serde_json::json!({
        "id": popup.id,
        "label": popup.label,
        "keybinding": popup.keybinding,
        "display": popup.display,
        "default_keybinding": popup.default_keybinding,
        "default_display": popup.default_display,
        "overridden_by": popup.overridden_by,
        "overridden_by_label": popup.overridden_by_label,
        "source": popup.source,
    })
}

fn reserved_json(chord: &ReservedChord) -> serde_json::Value {
    serde_json::json!({
        "action": chord.action,
        "config": chord.config,
        "display": chord.display,
    })
}

/// Effective keymap as one JSON line (`EON-C10`).
pub(crate) fn keys_json(
    generation: &str,
    window: Option<&str>,
    keymap: &EffectiveKeymap,
    input_locked: bool,
) -> String {
    let output = serde_json::json!({
        "schema_version": 1,
        "generation": generation,
        "window": super::windows::canonical_window_id(window, generation),
        "platform": keymap.platform.name(),
        "sidebar": sidebar_name(keymap.sidebar),
        "number_keys": keymap.number_keys,
        "number_keys_source": "config",
        "running": keymap.running,
        "input_locked": input_locked,
        "groups": keymap
            .groups
            .iter()
            .map(|group| {
                serde_json::json!({
                    "title": group.title,
                    "rows": group
                        .rows
                        .iter()
                        .map(|row| {
                            serde_json::json!({
                                "shortcut": row.shortcut,
                                "label": row.label,
                            })
                        })
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>(),
        "bindings": keymap.bindings.iter().map(binding_json).collect::<Vec<_>>(),
        "popups": keymap.popups.iter().map(popup_json).collect::<Vec<_>>(),
        "reserved": {
            "strict": keymap.reserved.strict.iter().map(reserved_json).collect::<Vec<_>>(),
            "focus": keymap.reserved.focus.iter().map(reserved_json).collect::<Vec<_>>(),
        },
    });
    format!("{output}\n")
}

/// Human-readable effective keymap report matching the `Alt+/` groups (`EON-C10`).
pub(crate) fn keys_human(
    generation: &str,
    window: Option<&str>,
    keymap: &EffectiveKeymap,
    input_locked: bool,
) -> String {
    let mut output = format!(
        "window={} generation={} platform={} sidebar={} number_keys={} number_keys_source=config running={} input_locked={}\n",
        super::windows::canonical_window_id(window, generation),
        generation,
        keymap.platform.name(),
        sidebar_name(keymap.sidebar),
        keymap.number_keys,
        keymap.running,
        input_locked,
    );
    let width = keymap
        .groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.shortcut.chars().count()))
        .chain(
            keymap
                .reserved
                .strict
                .iter()
                .chain(&keymap.reserved.focus)
                .map(|chord| chord.display.chars().count()),
        )
        .max()
        .unwrap_or(20)
        .max(20);
    for group in &keymap.groups {
        output.push('\n');
        output.push_str(&group.title);
        output.push('\n');
        for row in &group.rows {
            output.push_str(&format!("  {:<width$}  {}\n", row.shortcut, row.label));
        }
    }
    let unbound: Vec<&EffectivePopup> = keymap
        .popups
        .iter()
        .filter(|popup| popup.source == "unbound")
        .collect();
    if !unbound.is_empty() {
        output.push_str("\nUnbound popups\n");
        for popup in unbound {
            output.push_str(&format!("  {:<width$}  {}\n", popup.id, popup.label));
        }
    }
    for (title, chords) in [
        ("Reserved (strict)", &keymap.reserved.strict),
        ("Reserved (focus)", &keymap.reserved.focus),
    ] {
        output.push('\n');
        output.push_str(title);
        output.push('\n');
        for chord in chords {
            output.push_str(&format!(
                "  {:<width$}  {} ({})\n",
                chord.display, chord.action, chord.config
            ));
        }
    }
    output
}

pub(crate) mod checkpoint;
mod recovery;

#[cfg(test)]
pub(crate) mod tests {
    fn wire_snapshot(mut snapshot: Snapshot) -> Snapshot {
        snapshot.generation = "g1-00000000000000000000000000000001".into();
        snapshot.created_build = snapshot.generation.clone();
        snapshot.active_build = snapshot.generation.clone();
        snapshot
    }
    use super::*;
    use crate::test_support::TempDir;

    /// The snapshot's `eon session --json` keys as the CLI prints them.
    fn json(snapshot: &Snapshot) -> String {
        json_line(&super::json(snapshot))
    }

    fn one_terminal_set() -> WorkspaceSet {
        let session = Session {
            id: "terminal-1".into(),
            endpoint: "/runtime/orbit.sock".into(),
        };
        WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            None,
            vec![(1, session)],
            catalog(),
        )
        .unwrap()
    }

    #[test]
    fn logical_working_directory_uses_only_matching_absolute_pwd() {
        let root = TempDir::new();
        let actual = root.join("actual");
        let other = root.join("other");
        let alias = root.join("alias");
        let sub = actual.join("sub");
        let file = root.join("file");
        let stale = root.join("stale");
        let missing = root.join("missing");
        for directory in [&actual, &sub, &other, &stale] {
            fs::create_dir(directory).unwrap();
        }
        std::os::unix::fs::symlink(&actual, &alias).unwrap();
        fs::write(&file, b"").unwrap();
        fs::remove_dir(&stale).unwrap();

        assert!(same_directory(&actual, &actual));
        assert!(same_directory(&actual, &alias));
        assert!(same_directory(&alias.join("."), &actual));
        assert!(!same_directory(&actual, &other));
        assert!(!same_directory(&actual, &missing));

        let result = prefer_logical(&actual, Some(&alias));
        assert_eq!(result.as_os_str(), alias.as_os_str());
        assert!(has_dot_components(Path::new("/a/.")));
        assert!(has_dot_components(Path::new("/a/./b")));
        assert!(has_dot_components(Path::new("/a/../b")));
        assert!(!has_dot_components(&alias));
        assert!(!has_dot_components(Path::new("/")));
        for (label, candidate) in [
            ("dot", alias.join(".")),
            ("dot-slash", alias.join("./")),
            ("dot-segment", alias.join("./sub")),
            ("dot-dot", alias.join("../actual")),
        ] {
            let result = prefer_logical(&actual, Some(&candidate));
            assert_eq!(result.as_os_str(), actual.as_os_str(), "{label}");
        }

        let overlong = PathBuf::from(format!("/{}", "a".repeat(MAX_DIRECTORY_BYTES)));
        for (label, candidate) in [
            ("absent", None),
            ("relative", Some(Path::new("relative"))),
            ("empty", Some(Path::new(""))),
            ("missing", Some(missing.as_path())),
            ("file", Some(file.as_path())),
            ("other", Some(other.as_path())),
            ("overlong", Some(overlong.as_path())),
            ("stale", Some(stale.as_path())),
        ] {
            let result = prefer_logical(&actual, candidate);
            assert_eq!(result.as_os_str(), actual.as_os_str(), "{label}");
        }

        let working = working_directory().unwrap();
        for (input, expected) in [
            (alias.join("nested/./path"), alias.join("nested/path")),
            (alias.join("."), alias.clone()),
            (PathBuf::from("."), working.clone()),
            (PathBuf::from("../project"), working.join("../project")),
            (PathBuf::from("./project"), working.join("project")),
            (PathBuf::from("relative"), working.join("relative")),
        ] {
            let actual = absolute_directory(&input).unwrap();
            assert_eq!(actual.as_os_str(), expected.as_os_str(), "{input:?}");
        }
    }

    /// A default pane in the caller's or the active tab.
    pub(crate) fn new_pane(focus: bool) -> Action {
        Action::CreatePane {
            tab: None,
            argv: Vec::new(),
            focus,
        }
    }

    /// A default pane in the named tab.
    fn pane_in(tab: &str, focus: bool) -> Action {
        Action::CreatePane {
            tab: Some(tab.into()),
            argv: Vec::new(),
            focus,
        }
    }

    fn inspect() -> Action {
        Action::Workspace(WorkspaceAction::Inspect)
    }

    /// A terminal number whose launch still holds it, by its record or its
    /// sockets, is never handed out again (EON-C15, eon-4bban).
    #[test]
    fn a_terminal_number_its_launch_holds_is_skipped() {
        let root = crate::test_support::TempDir::new();
        const LAST: usize = usize::MAX - 1;
        let rows = [
            (true, 1, false, &[(1, ".record")][..], Some(2)),
            (true, 3, true, &[(1, ".record")][..], Some(3)),
            (true, 4, false, &[(4, "")][..], Some(5)),
            (
                true,
                4,
                false,
                &[(4, ".management"), (5, ".record")][..],
                Some(6),
            ),
            (true, 4, false, &[][..], Some(4)),
            (false, 1, false, &[(2, ".record")][..], Some(3)),
            (true, LAST, false, &[(LAST, ".record")][..], None),
        ];
        for (row, (pane, next, first_reserved, held, expected)) in rows.into_iter().enumerate() {
            let runtime = root.join(row.to_string());
            fs::create_dir(&runtime).unwrap();
            for (n, s) in held {
                let mut p = terminal_endpoint(&runtime, *n).into_os_string();
                p.push(s);
                fs::write(p, b"").unwrap();
            }
            let mut ids = IdAllocator::new(runtime, 0).unwrap();
            (ids.next_session, ids.first_reserved) = (next, first_reserved);
            let res = if pane {
                ids.pane_session("t1").map(|(_, s)| s)
            } else {
                ids.popup_session()
            };
            match (res, expected) {
                (Ok(s), Some(n)) => {
                    assert_eq!(s.id, format!("terminal-{n}"), "row {row}");
                    assert!(!(pane && first_reserved) || ids.first_reserved, "row {row}");
                }
                (Err(f), None) => assert_eq!(f.code, "capacity", "row {row}"),
                (s, _) => panic!("row {row}: {s:?}"),
            }
        }
        let file = root.join("file");
        fs::write(&file, b"").unwrap();
        let f = IdAllocator::new(file, 0)
            .unwrap()
            .pane_session("t1")
            .unwrap_err();
        assert!(f.code == "terminal-start" && f.detail.contains("cannot inspect"));
    }
    use eon_workspace_protocol::v53::{ALT, PopupGeometry, QuotaFailureReason, Shortcut};

    fn c38_set(root: &Path) -> (Registry, WorkspaceSet) {
        let registry = Registry::in_test_directory(root.join("sessions"));
        let registration = registry.create(Some("same")).unwrap();
        let set = WorkspaceSet::registered_pending(
            Some(registry.clone()),
            registration,
            IdAllocator::new(root.join("runtime"), 0).unwrap(),
            root.into(),
            Some(root.into()),
            catalog(),
            true,
            prepared,
            |_| Ok(()),
        )
        .unwrap()
        .0;
        (registry, set)
    }

    // A committed identity must be observable before launch, even when launch fails.
    #[test]
    fn column_close_scope_is_its_column_or_the_whole_final_tab() {
        let mut set = two_workspace_set(|_| Ok(()));
        let pane = set.snapshot().tabs[0].panes().next().unwrap().id.clone();
        let popup = invoke(&set.snapshot().tabs[0].id, "agent");
        set.dispatch("popup", None, popup, prepared, |_| Ok(()))
            .unwrap();
        assert_eq!(
            set.prepare_close_column("covered", None, &pane)
                .unwrap_err()
                .detail,
            "close the popup before closing a column"
        );
        let caller = set.snapshot().tabs[0]
            .popups
            .last()
            .unwrap()
            .session
            .clone();
        assert_eq!(
            set.prepare_close_column("last-covered", Some(&caller), &pane)
                .unwrap_err()
                .detail,
            "close the popup before closing the tab's last column"
        );
        let dismiss = Action::DismissPopup(PopupTarget {
            tab: set.snapshot().tabs[0].id.clone(),
            instance: set.snapshot().tabs[0].selected_popup.clone().unwrap(),
        });
        set.dispatch("dismiss", None, dismiss, prepared, |_| Ok(()))
            .unwrap();
        let (sessions, end) = set
            .prepare_close_column("session-end", None, &pane)
            .unwrap();
        assert_eq!(end, CloseEnd::Session);
        assert!(sessions.contains(&caller), "final tab includes its popups");
        let other: Vec<_> = set.workspaces[1]
            .sessions()
            .map(|session| session.id.clone())
            .collect();
        for id in other {
            set.session_ended(&id, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
        }
        assert_eq!(
            set.prepare_close_column("window-end", None, &pane)
                .unwrap()
                .1,
            CloseEnd::Window
        );
        set.dispatch("column", None, Action::CreateColumn, prepared, |_| Ok(()))
            .unwrap();
        let before = set.snapshot();
        let (sessions, end) = set.prepare_close_column("column-end", None, &pane).unwrap();
        assert_eq!(end, CloseEnd::Column);
        assert_eq!(
            sessions,
            [before.tabs[0].columns[0].panes[0].session.clone()]
        );
        assert_eq!(set.snapshot(), before);
        set.dispatch(
            "new-tab",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let last_column_pane = before.tabs[0].columns[1].panes[0].id.clone();
        for session in sessions {
            set.session_ended(&session, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
        }
        let (sessions, end) = set
            .prepare_close_column("nonfinal-only", None, &last_column_pane)
            .unwrap();
        assert_eq!(end, CloseEnd::Column);
        assert_eq!(sessions.len(), 1, "a non-final tab's popups are excluded");
        assert_eq!(
            set.prepare_close_column("unknown", None, "p99")
                .unwrap_err()
                .code,
            "unknown-pane"
        );
    }

    #[test]
    fn c38_failed_creation_retains_identity_and_replay_protection() {
        let root = TempDir::new();
        let (registry, mut set) = c38_set(&root);
        let before = set.snapshot();
        let create = Action::Workspace(WorkspaceAction::NewWorkspace {
            name: Some("same".into()),
            focus: true,
        });
        let mut starts = 0;
        let error = set
            .dispatch("failed", None, create.clone(), prepared, |operation| {
                assert!(matches!(operation, SessionOperation::Start { .. }));
                let records = registry.list().unwrap();
                assert_eq!(records.len(), 2);
                assert_eq!(records[1].name.as_deref(), Some("same"));
                starts += 1;
                Err("launch failed".into())
            })
            .unwrap_err();
        let records = registry.list().unwrap();
        assert_eq!(error.code, "terminal-start");
        assert!(error.detail.contains(&records[1].id), "{}", error.detail);
        assert!(starts > 0);
        assert_eq!(set.snapshot(), before);
        assert_eq!(
            set.dispatch("failed", None, create, prepared, |_| panic!(
                "a replay cannot launch"
            ))
            .unwrap_err()
            .code,
            "duplicate-request"
        );
        assert_eq!(registry.list().unwrap(), records);
    }

    // Both allocator and record sync uncertainty consume the existing replay window.
    #[test]
    fn c38_uncertain_creation_never_launches_or_replays() {
        use super::super::session_registry::Fault;
        let root = TempDir::new();
        let (registry, mut set) = c38_set(&root);
        for (index, fault) in [Fault::AllocatorDirectorySync, Fault::RecordDirectorySync]
            .into_iter()
            .enumerate()
        {
            let request = format!("uncertain-{index}");
            let before = set.snapshot();
            let create = Action::Workspace(WorkspaceAction::NewWorkspace {
                name: None,
                focus: true,
            });
            set.registry.as_mut().unwrap().inject(Some(fault));
            let error = set
                .dispatch(&request, None, create.clone(), prepared, |_| {
                    panic!("unconfirmed registration starts nothing")
                })
                .unwrap_err();
            assert_eq!(error.code, "registry-uncertain");
            assert!(error.detail.contains("uncertain"));
            if fault == Fault::RecordDirectorySync {
                assert!(
                    error
                        .detail
                        .contains(&registry.list().unwrap().last().unwrap().id)
                );
            }
            assert_eq!(set.snapshot(), before);
            set.registry.as_mut().unwrap().inject(None);
            assert_eq!(
                set.dispatch(&request, None, create, prepared, |_| panic!(
                    "a replay cannot launch"
                ))
                .unwrap_err()
                .code,
                "duplicate-request"
            );
        }
    }

    // Publication failures cannot publish a new in-memory name or a success event.
    #[test]
    fn c38_rename_persists_before_memory_and_rereads_disk() {
        use super::super::session_registry::Fault;
        let root = TempDir::new();
        let (registry, mut set) = c38_set(&root);
        let id = set.snapshot().workspaces[0].persistent_id.clone().unwrap();
        for (index, fault) in [Fault::RecordBeforePublish, Fault::RecordDirectorySync]
            .into_iter()
            .enumerate()
        {
            let before = set.snapshot();
            set.registry.as_mut().unwrap().inject(Some(fault));
            let error = set
                .dispatch(
                    &format!("rename-{index}"),
                    None,
                    Action::Workspace(WorkspaceAction::RenameWorkspace {
                        workspace: Some(WorkspaceTarget::PersistentId(id.clone())),
                        name: "unconfirmed".into(),
                    }),
                    prepared,
                    |_| panic!("rename never operates terminals"),
                )
                .unwrap_err();
            assert_eq!(
                error.code,
                if index == 0 {
                    "session-registry"
                } else {
                    "registry-uncertain"
                }
            );
            assert_eq!(set.snapshot(), before);
            assert_eq!(
                registry.lookup(&id[3..]).unwrap().unwrap().name.as_deref(),
                Some(if index == 0 { "same" } else { "unconfirmed" })
            );
        }
        set.registry.as_mut().unwrap().inject(None);
        registry.rename(&id[3..], Some("external")).unwrap();
        set.dispatch(
            "clear",
            None,
            Action::Workspace(WorkspaceAction::RenameWorkspace {
                workspace: Some(WorkspaceTarget::PersistentId(id.clone())),
                name: String::new(),
            }),
            prepared,
            |_| panic!("clear never operates terminals"),
        )
        .unwrap();
        let current = registry.lookup(&id[3..]).unwrap().unwrap();
        assert_eq!(current.name, None);
        assert_eq!(
            set.snapshot().workspaces[0].persistent_id.as_deref(),
            Some(id.as_str())
        );
        assert_eq!(set.snapshot().workspaces[0].name, None);
    }

    // Host metadata cannot admit a member, including when its ID is a local name.
    #[test]
    fn c38_exact_targets_are_window_scoped_and_pruning_retains_registrations() {
        let root = TempDir::new();
        let (registry, mut set) = c38_set(&root);
        let sibling = set.snapshot();
        set.dispatch(
            "new",
            None,
            Action::Workspace(WorkspaceAction::NewWorkspace {
                name: Some("same".into()),
                focus: false,
            }),
            prepared,
            |_| {
                assert_eq!(registry.list().unwrap().len(), 2);
                Ok(())
            },
        )
        .unwrap();
        let created = set.snapshot().workspaces[1].clone();
        assert_ne!(created.persistent_id, sibling.workspaces[0].persistent_id);
        assert_eq!(
            set.snapshot_in(Some(&created.id)).unwrap().tabs[0].directory,
            sibling.tabs[0].directory
        );
        assert_eq!(
            set.resolve_workspace(&WorkspaceTarget::Name("same".into()))
                .unwrap_err()
                .code,
            "ambiguous-session"
        );
        let foreign = registry.create(None).unwrap();
        set.dispatch(
            "id-name",
            None,
            Action::Workspace(WorkspaceAction::RenameWorkspace {
                workspace: None,
                name: foreign.id.clone(),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let target = WorkspaceTarget::PersistentId(format!("ps-{}", foreign.id));
        let before = set.snapshot();
        for (index, action) in [
            WorkspaceAction::InspectWorkspace {
                workspace: target.clone(),
            },
            WorkspaceAction::SwitchWorkspace {
                workspace: target.clone(),
            },
            WorkspaceAction::RenameWorkspace {
                workspace: Some(target.clone()),
                name: "wrong".into(),
            },
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                set.dispatch(
                    &format!("foreign-{index}"),
                    None,
                    Action::Workspace(action),
                    prepared,
                    |_| panic!("foreign identity cannot operate terminals")
                )
                .unwrap_err()
                .code,
                "unknown-session"
            );
        }
        assert_eq!(
            set.prepare_close_workspace("foreign-close", None, &target)
                .unwrap_err()
                .code,
            "unknown-session"
        );
        assert_eq!(set.snapshot(), before);
        let exact = WorkspaceTarget::PersistentId(created.persistent_id.clone().unwrap());
        assert_eq!(set.inspected_workspace_id(&exact).unwrap(), created.id);
        set.dispatch(
            "switch",
            None,
            Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: exact.clone(),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(set.snapshot().workspace, created.id);
        let closing = set.prepare_close_workspace("close", None, &exact).unwrap();
        for terminal in closing {
            set.session_ended(&terminal, SessionEnd::Closed, |_| {
                panic!("close starts nothing")
            })
            .unwrap();
        }
        let after = set.snapshot();
        assert_eq!(after.workspaces.len(), 1);
        assert_eq!(after.tabs, sibling.tabs);
        assert_eq!(
            after.workspaces[0].persistent_id,
            sibling.workspaces[0].persistent_id
        );
        assert!(
            registry
                .lookup(&created.persistent_id.as_deref().unwrap()[3..])
                .unwrap()
                .is_some()
        );
        assert_eq!(
            set.resolve_workspace(&exact).unwrap_err().code,
            "unknown-session"
        );
    }

    // Validation must not burn an identity or disturb existing members.
    #[test]
    fn c38_creation_validates_before_reserving_identity() {
        let root = TempDir::new();
        let (registry, mut set) = c38_set(&root);
        let records = registry.list().unwrap();
        let new = |name| Action::Workspace(WorkspaceAction::NewWorkspace { name, focus: true });
        assert!(
            set.dispatch(
                "name",
                None,
                new(Some("bad\nname".into())),
                prepared,
                |_| panic!("invalid name")
            )
            .is_err()
        );
        set.workspaces[0].home = Some(root.join("absent"));
        assert!(
            set.dispatch("directory", None, new(None), prepared, |_| panic!(
                "invalid directory"
            ))
            .is_err()
        );
        set.workspaces[0].home = Some(root.clone());
        set.ids.next_tab = usize::MAX;
        assert!(
            set.dispatch("capacity", None, new(None), prepared, |_| panic!(
                "exhausted capacity"
            ))
            .is_err()
        );
        assert_eq!(registry.list().unwrap(), records);
    }

    /// A launch `--dir` starts t1's first pane at once, with no pair
    /// (EON-C18). A pair that fails to start leaves t1 the same, and says
    /// why (eon-w6gsx).
    #[test]
    fn a_launch_directory_starts_t1_with_its_first_pane_and_no_pair() {
        for (pair, unpaired) in [(false, None), (true, Some("no Files here"))] {
            let registry = Registry::in_test_directory(
                super::super::supervisor::temporary_directory().join("sessions"),
            );
            let registration = registry.create(None).unwrap();
            let mut started = Vec::new();
            let (set, reason) = WorkspaceSet::registered_pending(
                Some(registry),
                registration,
                IdAllocator::new("/runtime".into(), 0).unwrap(),
                "/launch".into(),
                Some("/".into()),
                catalog(),
                pair,
                prepared,
                |operation| {
                    if let SessionOperation::Start {
                        session,
                        directory,
                        command,
                        tab,
                        ..
                    } = operation
                    {
                        if matches!(command, LaunchCommand::Files { .. }) {
                            return Err("no Files here".into());
                        }
                        started.push((session.id, directory, command, tab));
                    }
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(reason.as_deref(), unpaired);
            assert_eq!(
                started,
                [(
                    "terminal-1".to_owned(),
                    PathBuf::from("/launch"),
                    LaunchCommand::InitialPane,
                    None
                )]
            );
            let snapshot = set.snapshot();
            let [tab] = snapshot.tabs.as_slice() else {
                panic!("one tab");
            };
            assert!(!tab.pending && tab.popups.is_empty() && tab.selected_popup.is_none());
            assert_eq!(tab.directory, b"/launch");
            assert_eq!(tab.selected_pane.as_deref(), Some("p1"));
            assert_eq!(tab.panes().count(), 1);
        }
    }

    #[test]
    fn a_failed_edit_leaves_no_empty_session() {
        use super::super::editor::EditCommand;
        let mut set = two_workspace_set(|_| Ok(()));
        let mut editor = set.workspaces[0].catalog.entries[1].clone();
        editor.id = "editor".into();
        editor.command = PopupCommand::Editor;
        editor.shortcut = PopupKey::Unbound;
        set.workspaces[0].catalog.entries.push(editor);
        let commands = leave_commands_paneless(&mut set);
        let mut hidden = set.clone();
        let workspace = WorkspaceTarget::LocalId("s2".into());
        let away = Action::Workspace(WorkspaceAction::SwitchWorkspace { workspace });
        hidden
            .dispatch("away", None, away, prepared, |_| Ok(()))
            .unwrap();
        let caller = Some(commands.session.as_str());
        let mut outcomes = Vec::new();
        let popup: fn(PreparedCommand) -> EditCommand = EditCommand::Popup;
        for (mut set, caller, route, code) in [
            (set.clone(), None, popup, "popup-start"),
            (set, None, EditCommand::Pane, "terminal-start"),
            (hidden, caller, popup, "popup-start"),
        ] {
            let command = prepared(&PopupCommand::Editor, Path::new("/")).unwrap();
            let failure = set
                .edit(
                    "edit",
                    caller,
                    b"/src/main.rs".to_vec(),
                    |_, _, _, _| Ok(route(command.clone())),
                    |operation| match operation {
                        SessionOperation::Stop(_) => Ok(()),
                        _ => Err("start failed".into()),
                    },
                )
                .unwrap_err();
            assert_eq!(failure.code, code);
            let snapshot = wire_snapshot(set.snapshot());
            let (shown, sessions) = (snapshot.workspace.clone(), snapshot.workspaces.len());
            let response = eon_workspace_protocol::v53::Response::Snapshot(snapshot);
            let encoded = eon_workspace_protocol::v53::encode_response(&response);
            outcomes.push((shown, sessions, encoded.err()));
        }
        assert_eq!(outcomes, vec![("s2".to_owned(), 1, None); 3]);
    }

    #[test]
    fn a_failed_popup_stop_shows_a_survivor() {
        let root = TempDir::new();
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch("git", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        let git = set.snapshot().tabs[0].popups[0].clone();
        let toggle = Action::InvokePopup {
            tab: "t1".into(),
            entry: "git".into(),
            expected_instance: Some(git.id.clone()),
            intent: InvokeIntent::Toggle,
        };
        let directory = Action::Workspace(WorkspaceAction::SetTabDirectory {
            tab: "t1".into(),
            directory: root.as_os_str().as_bytes().to_vec(),
        });
        for (id, action) in [("hide", toggle.clone()), ("directory", directory)] {
            set.dispatch(id, None, action, prepared, |_| Ok(()))
                .unwrap();
        }
        let commands = leave_commands_paneless(&mut set);
        let both = vec![git.clone(), commands.clone()];
        for (failing, left) in [(commands, both), (git.clone(), vec![git])] {
            let mut set = set.clone();
            let failure = set
                .dispatch(
                    "toggle",
                    None,
                    toggle.clone(),
                    prepared,
                    |operation| match operation {
                        SessionOperation::Stop(id) if id != failing.session => Ok(()),
                        SessionOperation::Stop(_) => Err("stop failed".into()),
                        _ => panic!("nothing starts after a failed stop"),
                    },
                )
                .unwrap_err();
            assert_eq!(failure.code, "popup-stop");
            let tab = &set.snapshot().tabs[0];
            let shown = tab.selected_popup.as_ref();
            assert_eq!(shown, Some(&failing.id), "{}", failing.entry);
            assert_eq!(tab.popups, left);
        }
    }

    /// Shows Commands in t1 and ends its last pane as the supervisor settles
    /// it: a running Commands is busy and a hidden Git is not, so both stay.
    fn leave_commands_paneless(set: &mut WorkspaceSet) -> SnapshotPopup {
        set.dispatch("commands", None, invoke("t1", "commands"), prepared, |_| {
            Ok(())
        })
        .unwrap();
        let affected = [set.paneless_after_end("terminal-1").unwrap()];
        set.session_ended("terminal-1", SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let stops = set.settle_paneless(&affected, true, |_, entry| entry == "commands");
        assert!(stops.is_empty());
        let tab = set.snapshot().tabs[0].clone();
        assert!(tab.columns.is_empty());
        let commands = tab.popups.last().unwrap().clone();
        assert_eq!(tab.selected_popup.as_ref(), Some(&commands.id));
        commands
    }

    fn two_workspace_set(
        mut operate: impl FnMut(SessionOperation) -> Result<(), String>,
    ) -> WorkspaceSet {
        let mut set = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            &mut operate,
        )
        .unwrap();
        set.insert_pending(
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            &mut operate,
        )
        .unwrap();
        for index in 0..2 {
            // Its pair exits, which dismisses it and starts the first pane.
            let pair = set.workspaces[index].tabs[0].popups[0].session.id.clone();
            set.shown = index;
            set.session_ended(&pair, SessionEnd::Exited, &mut operate)
                .unwrap();
        }
        set.shown = 0;
        set
    }

    #[test]
    fn input_lock_is_window_wide_and_replays_do_not_toggle_it() {
        let mut set = two_workspace_set(|_| Ok(()));
        let tab = set.snapshot().active_tab;
        set.dispatch("open", None, invoke(&tab, "git"), prepared, |_| Ok(()))
            .unwrap();
        let before = set.snapshot();
        let caller = set.workspaces[1].sessions().next().unwrap().id.clone();
        let hidden = set.workspaces[1].id.clone();
        let apply = |set: &mut WorkspaceSet, id, operation| {
            set.dispatch(
                id,
                Some(&caller),
                Action::InputLock(operation),
                |_, _| panic!("input lock never prepares a popup"),
                |_| panic!("input lock never operates a terminal"),
            )
        };

        assert!(!before.input_locked);
        for (id, operation, locked) in [
            ("lock", InputLock::Lock, true),
            ("lock-again", InputLock::Lock, true),
            ("unlock", InputLock::Unlock, false),
            ("toggle", InputLock::Toggle, true),
        ] {
            apply(&mut set, id, operation).unwrap();
            assert_eq!(set.snapshot().input_locked, locked);
            assert_eq!(set.snapshot_in(Some(&hidden)).unwrap().input_locked, locked);
            let mut after = set.snapshot();
            after.input_locked = false;
            assert_eq!(after, before, "only the lock may change");
        }
        assert!(apply(&mut set, "toggle", InputLock::Toggle).is_err());
        assert!(set.snapshot().input_locked);
    }

    pub(crate) fn invoke(tab: &str, entry: &str) -> Action {
        Action::InvokePopup {
            tab: tab.into(),
            entry: entry.into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        }
    }

    #[test]
    fn pane_tags_validate_atomically_and_preserve_name_only_updates() {
        let mut set = two_workspace_set(|_| Ok(()));
        for (pane, name, tag) in [
            ("p1", None, "tag".to_string()),
            ("p1", Some("new"), "bad\u{200b}tag".into()),
            ("p1", Some("new"), "🦀".repeat(81)),
            ("p1", Some("bad\nname"), "tag".into()),
            ("p99", Some("new"), "tag".into()),
        ] {
            let before = set.clone();
            let error = set
                .dispatch(
                    "bad",
                    None,
                    Action::RenamePane {
                        pane: pane.into(),
                        name: name.map(str::to_owned),
                        tag: Some(tag),
                    },
                    prepared,
                    |_| panic!("rename runs no terminal operation"),
                )
                .unwrap_err();
            assert_eq!(
                error.code,
                if pane == "p99" {
                    "unknown-pane"
                } else {
                    "malformed-action"
                }
            );
            assert_eq!(set, before);
        }
        for (index, (name, tag, expected_pin, expected_tag)) in [
            (
                Some(" review "),
                Some(" work "),
                Some("review"),
                Some("work"),
            ),
            (Some("new"), None, Some("new"), Some("work")),
            (None, None, None, Some("work")),
            (Some(""), Some("   "), None, None),
        ]
        .into_iter()
        .enumerate()
        {
            set.dispatch(
                &format!("rename-{index}"),
                None,
                Action::RenamePane {
                    pane: "p1".into(),
                    name: name.map(str::to_owned),
                    tag: tag.map(str::to_owned),
                },
                prepared,
                |_| panic!("rename runs no terminal operation"),
            )
            .unwrap();
            let snapshot = set.snapshot();
            let pane = snapshot
                .tabs
                .iter()
                .flat_map(|tab| tab.panes())
                .find(|pane| pane.id == "p1")
                .unwrap();
            assert_eq!(pane.pinned_name.as_deref(), expected_pin);
            assert_eq!(pane.tag.as_deref(), expected_tag);
        }
    }

    #[test]
    fn pane_pin_targets_hidden_tabs_without_selection_changes_and_follows_moves() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch(
            "tab",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let before = set.snapshot();
        set.dispatch(
            "name",
            None,
            Action::RenamePane {
                pane: "p1".into(),
                name: Some("  Review  ".into()),
                tag: Some(" work ".into()),
            },
            prepared,
            |_| panic!("rename runs no terminal operation"),
        )
        .unwrap();
        let named = set.snapshot();
        assert_eq!(named.active_tab, before.active_tab);
        assert_eq!(named.active_workspace, before.active_workspace);
        for (before, after) in before.tabs.iter().zip(&named.tabs) {
            assert_eq!(before.selected_pane, after.selected_pane);
            assert_eq!(before.selected_popup, after.selected_popup);
        }
        let pin = |set: &WorkspaceSet| {
            set.snapshot()
                .tabs
                .iter()
                .flat_map(|tab| tab.panes())
                .find(|pane| pane.id == "p1")
                .unwrap()
                .pinned_name
                .clone()
        };
        assert_eq!(pin(&set).as_deref(), Some("Review"));
        let tag = |set: &WorkspaceSet| {
            set.snapshot()
                .tabs
                .iter()
                .flat_map(|tab| tab.panes())
                .find(|pane| pane.id == "p1")
                .unwrap()
                .tag
                .clone()
        };
        assert_eq!(tag(&set).as_deref(), Some("work"));
        assert!(json(&named).contains("\"pinned_name\":\"Review\""));
        assert!(human(&named).contains("Review"));
        for (id, name, expected) in [
            ("p99", "ok", "unknown-pane"),
            ("p1", "bad\u{202e}name", "malformed-action"),
        ] {
            let before = set.clone();
            assert_eq!(
                set.dispatch(
                    "bad",
                    None,
                    Action::RenamePane {
                        pane: id.into(),
                        name: Some(name.into()),
                        tag: None,
                    },
                    prepared,
                    |_| Ok(())
                )
                .unwrap_err()
                .code,
                expected
            );
            assert_eq!(set, before);
        }
        set.dispatch(
            "focus",
            None,
            Action::Workspace(WorkspaceAction::FocusId("p1".into())),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch("stack", None, new_pane(true), prepared, |_| Ok(()))
            .unwrap();
        set.dispatch(
            "focus-again",
            None,
            Action::Workspace(WorkspaceAction::FocusId("p1".into())),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch(
            "column",
            None,
            Action::MovePaneSideways(Side::Right),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch(
            "tab-move",
            None,
            Action::Workspace(WorkspaceAction::Move(Direction::Right)),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(pin(&set).as_deref(), Some("Review"));
        assert_eq!(tag(&set).as_deref(), Some("work"));
        set.dismiss_pending_pairs(|_| Ok(())).unwrap();
        assert_eq!(tag(&set).as_deref(), Some("work"));
        set.dispatch(
            "clear",
            None,
            Action::RenamePane {
                pane: "p1".into(),
                name: Some("  ".into()),
                tag: None,
            },
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(pin(&set), None);
        assert_eq!(tag(&set).as_deref(), Some("work"));
        set.dispatch(
            "name-again",
            None,
            Action::RenamePane {
                pane: "p1".into(),
                name: Some("Again".into()),
                tag: None,
            },
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let session = set
            .snapshot()
            .tabs
            .iter()
            .flat_map(|tab| tab.panes())
            .find(|pane| pane.id == "p1")
            .unwrap()
            .session
            .clone();
        set.session_ended(&session, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        assert!(
            !set.snapshot()
                .tabs
                .iter()
                .flat_map(|tab| tab.panes())
                .any(|pane| pane.id == "p1")
        );
    }

    #[test]
    fn workspace_requests_keep_order_projection_names_and_bounds() {
        let mut set = two_workspace_set(|_| Ok(()));
        let caller = set.workspaces[0].sessions().next().unwrap().id.clone();
        let original = set.snapshot_in(Some("s1")).unwrap().tabs;
        let mut apply = |id: &str, action| {
            set.dispatch(
                id,
                Some(&caller),
                Action::Workspace(action),
                prepared,
                |_| Ok(()),
            )
        };
        apply(
            "new",
            WorkspaceAction::NewWorkspace {
                name: Some("work".into()),
                focus: true,
            },
        )
        .unwrap();
        // Replaying a creation neither allocates another workspace nor starts a pair.
        assert_eq!(
            apply(
                "new",
                WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: true
                }
            )
            .unwrap_err()
            .code,
            "duplicate-request"
        );
        apply(
            "background",
            WorkspaceAction::NewWorkspace {
                name: Some("work".into()),
                focus: false,
            },
        )
        .unwrap();
        let shown = set.snapshot();
        assert_eq!(shown.workspace, "s3");
        assert_eq!(
            shown
                .workspaces
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["s1", "s3", "s4", "s2"]
        );
        assert!(shown.tabs[0].pending);
        assert_eq!(shown.tabs[0].popups[0].entry, FILES_ENTRY);
        let caller_view = set
            .snapshot_in(set.caller_workspace_id(Some(&caller)).unwrap().as_deref())
            .unwrap();
        assert_eq!(
            (
                caller_view.workspace.as_str(),
                caller_view.active_workspace.as_str()
            ),
            ("s1", "s3")
        );
        assert_eq!(caller_view.tabs, original);
        eon_workspace_protocol::v53::encode_response(
            &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(caller_view)),
        )
        .unwrap();

        let before = set.clone();
        let error = set
            .dispatch(
                "ambiguous",
                None,
                Action::Workspace(WorkspaceAction::SwitchWorkspace {
                    workspace: eon_workspace_protocol::v53::WorkspaceTarget::Name("work".into()),
                }),
                prepared,
                |_| panic!("a switch starts nothing"),
            )
            .unwrap_err();
        assert_eq!(error.code, "ambiguous-session");
        assert!(error.detail.contains("s3") && error.detail.contains("s4"));
        assert_eq!(set, before);
        set.dispatch(
            "same",
            None,
            Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId("s3".into()),
            }),
            prepared,
            |_| panic!("a switch starts nothing"),
        )
        .unwrap();
        assert_eq!(set.snapshot(), shown);
        set.dispatch(
            "rename",
            Some(&caller),
            Action::Workspace(WorkspaceAction::RenameWorkspace {
                workspace: None,
                name: "s3".into(),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(
            set.resolve_workspace(&WorkspaceTarget::LocalId("s3".into()))
                .unwrap(),
            1,
            "an ID matches its own workspace"
        );
        set.workspaces[0].name = Some("s99".into());
        assert_eq!(
            set.resolve_workspace(&WorkspaceTarget::Name("s99".into()))
                .unwrap(),
            0,
            "a name can look like an absent ID"
        );
        set.workspaces[0].name = Some("s01".into());
        assert_eq!(
            set.resolve_workspace(&WorkspaceTarget::Name("s01".into()))
                .unwrap(),
            0,
            "a noncanonical ID spelling can be a name"
        );
        set.dispatch(
            "clear",
            Some(&caller),
            Action::Workspace(WorkspaceAction::RenameWorkspace {
                workspace: None,
                name: String::new(),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(set.workspaces[0].name, None);
        for target in ["missing", "s999"] {
            assert_eq!(
                set.resolve_workspace(&WorkspaceTarget::Name(target.into()))
                    .unwrap_err()
                    .code,
                "unknown-session"
            );
        }
        assert_eq!(
            set.dispatch(
                "bad-name",
                None,
                Action::Workspace(WorkspaceAction::RenameWorkspace {
                    workspace: None,
                    name: "bad\nname".into()
                }),
                prepared,
                |_| Ok(())
            )
            .unwrap_err()
            .code,
            "malformed-action"
        );
        while set.workspaces.len() < eon_workspace_protocol::v53::MAX_WORKSPACES {
            set.dispatch(
                &format!("new-{}", set.workspaces.len()),
                None,
                Action::Workspace(WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: false,
                }),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        }
        let before = set.clone();
        assert_eq!(
            set.dispatch(
                "limit",
                None,
                Action::Workspace(WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: false
                }),
                prepared,
                |_| panic!("a refused creation starts nothing")
            )
            .unwrap_err()
            .code,
            "session-limit"
        );
        assert_eq!(set, before);
    }

    #[test]
    fn last_pane_exit_shows_the_most_recent_busy_popup_or_closes_the_tab() {
        let mut set = two_workspace_set(|_| Ok(()));
        let survivor = set.workspaces[1].snapshot();
        for entry in ["files", "git", "agent"] {
            set.dispatch(entry, None, invoke("t1", entry), prepared, |_| Ok(()))
                .unwrap();
        }
        let snapshot = set.snapshot();
        let popups = &snapshot.tabs[0].popups;
        let sessions: Vec<_> = popups.iter().map(|popup| popup.session.clone()).collect();

        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            for mask in 0..8 {
                for end in [SessionEnd::Exited, SessionEnd::Closed] {
                    let mut state = set.clone();
                    for index in order {
                        state.workspaces[0].tabs[0].show_popup(popups[index].id.clone(), false);
                    }
                    state.workspaces[0].tabs[0].selected_popup = None;
                    let affected = [state.paneless_after_end("terminal-1").unwrap()];
                    assert_eq!(affected, ["t1"]);
                    state.session_ended("terminal-1", end, |_| Ok(())).unwrap();
                    let selected = order.iter().rev().find(|&&index| mask & (1 << index) != 0);
                    let stops = state.settle_paneless(&affected, true, |id, _| {
                        popups
                            .iter()
                            .enumerate()
                            .any(|(index, popup)| popup.session == id && mask & (1 << index) != 0)
                    });
                    if let Some(&selected) = selected {
                        assert!(stops.is_empty());
                        let tab = &state.snapshot().tabs[0];
                        assert!(tab.columns.is_empty());
                        assert_eq!(tab.selected_popup.as_ref(), Some(&popups[selected].id));
                        assert_eq!(tab.popups, *popups);
                    } else {
                        assert_eq!(stops, sessions);
                        for stop in stops {
                            let tab = &state.snapshot().tabs[0];
                            assert!(
                                tab.popups
                                    .iter()
                                    .any(|popup| tab.selected_popup.as_ref() == Some(&popup.id))
                            );
                            state
                                .session_ended(&stop, SessionEnd::Closed, |_| Ok(()))
                                .unwrap();
                        }
                        assert_eq!(state.snapshot().workspace, survivor.workspace);
                    }
                    assert_eq!(state.workspaces.last().unwrap().snapshot(), survivor);
                }
            }
        }

        set.dispatch(
            "transient",
            None,
            invoke("t1", "commands"),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let transient = set.snapshot().tabs[0].popups.last().unwrap().clone();
        let affected = [set.paneless_after_end("terminal-1").unwrap()];
        set.session_ended("terminal-1", SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        for (close_idle, expected) in [(false, vec![]), (true, vec![transient.session.clone()])] {
            assert_eq!(
                set.settle_paneless(&affected, close_idle, |_, entry| entry == "agent"),
                expected
            );
            assert_eq!(
                set.snapshot().tabs[0].selected_popup.as_ref(),
                Some(&transient.id)
            );
        }
        set.session_ended(&transient.session, SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(
            set.snapshot().tabs[0].selected_popup.as_ref(),
            Some(&popups[2].id)
        );
    }

    #[test]
    fn popup_dismissal_prunes_an_empty_workspace_and_final_emptying_keeps_an_owner() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch("commands", None, invoke("t1", "commands"), prepared, |_| {
            Ok(())
        })
        .unwrap();
        let tab = &set.snapshot().tabs[0];
        let pane = tab.panes().next().unwrap().session.clone();
        let popup = tab.popups[0].id.clone();
        set.session_ended(&pane, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        set.dispatch(
            "dismiss",
            None,
            Action::DismissPopup(PopupTarget {
                tab: "t1".into(),
                instance: popup,
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let snapshot = set.snapshot();
        eon_workspace_protocol::v53::encode_response(
            &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(snapshot.clone())),
        )
        .unwrap();
        assert_eq!(snapshot.workspaces.len(), 1);
        assert_eq!(snapshot.workspace, "s2");

        let mut last_exit = set.clone();
        let last_terminal = last_exit.workspaces[0]
            .sessions()
            .next()
            .unwrap()
            .id
            .clone();
        last_exit
            .session_ended(&last_terminal, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        assert!(!last_exit.has_sessions());
        assert_eq!(
            last_exit.snapshot().workspaces.len(),
            1,
            "the supervisor needs its last owner until Ended"
        );
    }

    #[test]
    fn failed_pending_pair_exit_prunes_the_workspace() {
        assert_failed_pending_pair_prunes_workspace(true);
    }

    #[test]
    fn failed_pending_pair_dismissal_prunes_the_workspace() {
        assert_failed_pending_pair_prunes_workspace(false);
    }

    fn assert_failed_pending_pair_prunes_workspace(exited: bool) {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch(
            "new",
            None,
            Action::Workspace(WorkspaceAction::NewWorkspace {
                name: None,
                focus: true,
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let pending = set.snapshot();
        assert_eq!(pending.workspace, "s3");
        let popup = &pending.tabs[0].popups[0];
        let fail_start = |operation| match operation {
            SessionOperation::Start { .. } => Err("start failed".into()),
            SessionOperation::Stop(_) | SessionOperation::MarkPair { .. } => Ok(()),
            SessionOperation::RevealFiles { .. } | SessionOperation::MoveFiles { .. } => {
                unreachable!("no reveal was requested")
            }
        };
        let error = if exited {
            set.session_ended(&popup.session, SessionEnd::Exited, fail_start)
        } else {
            set.dispatch(
                "dismiss",
                None,
                Action::DismissPopup(PopupTarget {
                    tab: pending.active_tab,
                    instance: popup.id.clone(),
                }),
                prepared,
                fail_start,
            )
        }
        .unwrap_err();
        assert_eq!(error.code, "terminal-start");
        assert_eq!(error.detail, "start failed");
        let snapshot = set.snapshot();
        eon_workspace_protocol::v53::encode_response(
            &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(snapshot.clone())),
        )
        .unwrap();
        assert_eq!(snapshot.workspace, "s1");
        assert_eq!(snapshot.workspaces.len(), 2);
    }

    #[test]
    fn typed_session_targets_never_fall_back_to_names() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.workspaces[0].name = Some("s2".into());
        let select = |set: &mut WorkspaceSet, request, target: &str| {
            set.dispatch(
                request,
                None,
                Action::Workspace(WorkspaceAction::SwitchWorkspace {
                    workspace: super::super::cli::parse_session_target(target).unwrap(),
                }),
                prepared,
                |_| panic!("switching starts nothing"),
            )
        };
        select(&mut set, "local", "s2").unwrap();
        assert_eq!(set.snapshot().workspace, "s2");
        select(&mut set, "name", "name:s2").unwrap();
        assert_eq!(set.snapshot().workspace, "s1");
        set.workspaces.remove(1);
        let before = set.clone();
        assert_eq!(
            select(&mut set, "stale", "s2").unwrap_err().code,
            "unknown-session"
        );
        assert_eq!(
            set.prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s2".into()))
                .unwrap_err()
                .code,
            "unknown-session"
        );
        assert_eq!(set, before);
        select(&mut set, "remaining-name", "name:s2").unwrap();
        assert_eq!(set.snapshot().workspace, "s1");
    }

    #[test]
    fn workspace_recency_ranks_the_shown_first_then_the_most_recently_shown() {
        let mut set = two_workspace_set(|_| Ok(()));
        let ranks = |set: &WorkspaceSet| {
            set.snapshot()
                .workspaces
                .iter()
                .map(|workspace| (workspace.id.clone(), workspace.recency))
                .collect::<Vec<_>>()
        };
        let new = Action::Workspace(WorkspaceAction::NewWorkspace {
            name: None,
            focus: false,
        });
        set.dispatch("new", None, new, prepared, |_| Ok(()))
            .unwrap();
        // A workspace never shown ranks last.
        assert_eq!(
            ranks(&set),
            [("s1".into(), 0), ("s3".into(), 2), ("s2".into(), 1)]
        );
        for (request, workspace) in [("third", "s3"), ("second", "s2")] {
            let switch = Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId(workspace.into()),
            });
            set.dispatch(request, None, switch, prepared, |_| Ok(()))
                .unwrap();
        }
        assert_eq!(
            ranks(&set),
            [("s1".into(), 2), ("s3".into(), 1), ("s2".into(), 0)]
        );
    }

    #[test]
    fn attention_focus_crosses_workspaces_atomically_and_keeps_local_callers_local() {
        let mut set = two_workspace_set(|_| Ok(()));
        let hidden = set.snapshot_in(Some("s2")).unwrap();
        let tab = hidden.tabs[0].id.clone();
        let pane = hidden.tabs[0].panes().next().unwrap().id.clone();
        let focus = Action::FocusAttention {
            tab: tab.clone(),
            target: pane.clone(),
        };
        let before = set.snapshots();
        assert_eq!(
            set.dispatch(
                "stale",
                None,
                Action::FocusAttention {
                    tab: tab.clone(),
                    target: "missing-pane".into(),
                },
                prepared,
                |_| Ok(())
            )
            .unwrap_err()
            .code,
            "stale-target"
        );
        assert_eq!(set.snapshots(), before);
        let caller = hidden.tabs[0].panes().next().unwrap().session.clone();
        set.dispatch("local", Some(&caller), focus.clone(), prepared, |_| Ok(()))
            .unwrap();
        assert_eq!(
            set.snapshot().workspace,
            "s1",
            "a hidden caller stays hidden"
        );
        let shown = set.snapshot();
        set.dispatch(
            "shown",
            Some(&caller),
            Action::FocusAttention {
                tab: shown.tabs[0].id.clone(),
                target: shown.tabs[0].panes().next().unwrap().id.clone(),
            },
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(set.snapshot().workspace, "s1");
        set.dispatch("row", None, focus.clone(), prepared, |_| Ok(()))
            .unwrap();
        assert_eq!(set.snapshot().workspace, "s2");
        assert_eq!(
            set.dispatch("row", None, focus, prepared, |_| Ok(()))
                .unwrap_err()
                .code,
            "duplicate-request"
        );

        set.jump("jump", None, "s2", &tab, &pane).unwrap();
        assert_eq!(set.snapshot().workspace, "s2");
        assert_eq!(set.recent_workspaces, ["s2", "s1"]);
        assert_eq!(
            set.jump("jump", None, "s2", &tab, &pane).unwrap_err().code,
            "duplicate-request"
        );
        let stale = set.jump("stale", None, "s1", &tab, &pane).unwrap_err();
        assert_eq!(stale.code, "stale-target");
        assert_eq!(
            set.snapshot().workspace,
            "s2",
            "a failed jump shows nothing"
        );
    }

    #[test]
    fn terminal_targets_name_panes_and_popups_in_any_workspace_and_change_nothing() {
        let mut set = two_workspace_set(|_| Ok(()));
        let hidden = set.snapshot_in(Some("s2")).unwrap();
        let tab = hidden.tabs[0].id.clone();
        let pane = hidden.tabs[0].panes().next().unwrap().clone();
        set.dispatch(
            "agent",
            Some(&pane.session),
            invoke(&tab, "agent"),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(set.snapshot().workspace, "s1");
        let popup = set.snapshot_in(Some("s2")).unwrap().tabs[0].popups[0].clone();
        let target = |id, terminal: &str| TerminalTarget {
            workspace: "s2".into(),
            tab: tab.clone(),
            id,
            terminal: terminal.into(),
        };
        let before = set.snapshots();
        assert_eq!(
            set.terminal_target("read", false, &pane.id),
            Ok(target(TargetId::Pane(pane.id.clone()), &pane.session))
        );
        assert_eq!(
            set.terminal_target("send", true, &popup.id),
            Ok(target(TargetId::Popup(popup.id.clone()), &popup.session))
        );
        assert_eq!(
            set.session_target(&popup.session),
            Some(target(TargetId::Popup(popup.id.clone()), &popup.session))
        );
        assert_eq!(set.session_target("terminal-99"), None);
        assert_eq!(
            set.terminal_target("missing", false, "p99")
                .unwrap_err()
                .code,
            "unknown-target"
        );
        for id in ["read", "send"] {
            assert_eq!(
                set.terminal_target(id, true, &pane.id).unwrap_err().code,
                "duplicate-request"
            );
        }
        assert_eq!(set.snapshots(), before);
        assert_eq!(set.snapshot().workspace, "s1");
    }

    #[test]
    fn reported_focus_must_match_the_shown_pane_popup_and_tab() {
        let mut set = two_workspace_set(|_| Ok(()));
        let pane = set.snapshot().tabs[0].panes().next().unwrap().clone();
        let hidden = set.snapshot_in(Some("s2")).unwrap().tabs[0]
            .panes()
            .next()
            .unwrap()
            .clone();
        assert_eq!(
            set.focused_target(&pane.session),
            set.session_target(&pane.session)
        );
        assert!(set.focused_target(&hidden.session).is_none());
        set.dispatch("popup", None, invoke("t1", "agent"), prepared, |_| Ok(()))
            .unwrap();
        let popup = set.snapshot().tabs[0].popups[0].clone();
        assert!(
            set.focused_target(&pane.session).is_none(),
            "never redirect a stale report"
        );
        assert_eq!(
            set.focused_target(&popup.session),
            set.session_target(&popup.session)
        );
        set.dispatch(
            "hide",
            None,
            Action::DismissPopup(PopupTarget {
                tab: "t1".into(),
                instance: popup.id,
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(
            set.focused_target(&pane.session),
            set.session_target(&pane.session)
        );
        set.dispatch(
            "switch",
            None,
            Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId("s2".into()),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        assert!(set.focused_target(&pane.session).is_none());
        assert_eq!(
            set.focused_target(&hidden.session),
            set.session_target(&hidden.session)
        );
    }

    #[test]
    fn workspace_closes_prune_only_confirmed_ends_and_show_the_recent_survivor() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch(
            "show-second",
            None,
            Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId("s2".into()),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch(
            "new",
            None,
            Action::Workspace(WorkspaceAction::NewWorkspace {
                name: None,
                focus: true,
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let survivor = set.snapshot_in(Some("s1")).unwrap().tabs;
        let closing = set
            .prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s3".into()))
            .unwrap();
        assert_eq!(closing.len(), 1, "a fresh workspace has only its pair");
        assert_eq!(
            set.prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s3".into()))
                .unwrap_err()
                .code,
            "duplicate-request"
        );
        // Before a confirmed stop, the workspace remains intact.
        assert_eq!(set.snapshot().workspace, "s3");
        set.session_ended(&closing[0], SessionEnd::Closed, |_| {
            panic!("closing never starts a terminal")
        })
        .unwrap();
        assert_eq!(set.snapshot().workspace, "s2");
        assert_eq!(set.snapshot().workspaces.len(), 2);
        assert_eq!(set.snapshot_in(Some("s1")).unwrap().tabs, survivor);
        let background = set
            .prepare_close_workspace("background", None, &WorkspaceTarget::LocalId("s1".into()))
            .unwrap();
        for id in background {
            set.session_ended(&id, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
        }
        assert_eq!(set.snapshot().workspace, "s2");
        assert_eq!(set.snapshot().workspaces.len(), 1);
        let last = set
            .prepare_close_workspace("last", None, &WorkspaceTarget::LocalId("s2".into()))
            .unwrap();
        for id in last {
            set.session_ended(&id, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
        }
        assert!(
            !set.has_sessions(),
            "the last workspace is left for the supervisor's Ended reply"
        );
    }

    #[test]
    fn workspace_set_ids_and_socket_paths_are_unique() {
        let mut operations = Vec::new();
        let mut record = |op| {
            operations.push(op);
            Ok(())
        };
        let mut set = two_workspace_set(&mut record);
        assert_eq!(set.workspaces[0].id, "s1");
        assert_eq!(set.workspaces[1].id, "s2");
        let initial = set.snapshot();
        assert_eq!(initial.active_tab, "t1");
        assert_eq!(initial.tabs[0].columns[0].panes[0].id, "p1");
        assert_eq!(initial.tabs[0].columns[0].panes[0].session, "terminal-1");
        for index in 0..2 {
            set.shown = index;
            let tab = set.snapshot().active_tab;
            set.dispatch(
                &format!("pane-{index}"),
                None,
                new_pane(true),
                prepared,
                &mut record,
            )
            .unwrap();
            set.dispatch(
                &format!("agent-{index}"),
                None,
                invoke(&tab, "agent"),
                prepared,
                &mut record,
            )
            .unwrap();
            // Retarget parks Agent as a pane without starting another terminal.
            set.dispatch(
                &format!("park-{index}"),
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: tab.clone(),
                    directory: b"/tmp".to_vec(),
                }),
                prepared,
                &mut record,
            )
            .unwrap();
            set.dispatch(
                &format!("git-{index}"),
                None,
                invoke(&tab, "git"),
                prepared,
                &mut record,
            )
            .unwrap();
            set.dispatch(
                &format!("tab-{index}"),
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                &mut record,
            )
            .unwrap();
        }
        let mut ids = std::collections::HashSet::new();
        for workspace in &set.workspaces {
            for tab in workspace.snapshot().tabs {
                assert!(ids.insert(tab.id.clone()));
                for pane in tab.panes() {
                    assert!(ids.insert(pane.id.clone()));
                }
                for popup in tab.popups {
                    assert!(ids.insert(popup.id));
                }
            }
        }
        let mut sessions = std::collections::HashSet::new();
        let mut sockets = std::collections::HashSet::new();
        for op in operations {
            if let SessionOperation::Start { session, .. } = op {
                assert!(sessions.insert(session.id.clone()), "reused {}", session.id);
                assert!(
                    sockets.insert(session.endpoint.clone()),
                    "reused {:?}",
                    session.endpoint
                );
            }
        }
        for _ in 2..32 {
            set.insert_pending(
                "/".into(),
                Some("/".into()),
                catalog(),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        }
        let before = set.clone();
        assert!(
            set.insert_pending(
                "/".into(),
                Some("/".into()),
                catalog(),
                prepared,
                |_| panic!("capacity starts nothing")
            )
            .is_err()
        );
        assert_eq!(set, before);
    }

    #[test]
    fn workspace_set_refuses_foreign_targets() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.shown = 1;
        let foreign = set.snapshot().tabs[0].clone();
        set.dispatch(
            "foreign-popup",
            None,
            invoke(&foreign.id, "agent"),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let popup = set.snapshot().tabs[0].popups[0].id.clone();
        let caller = set.workspaces[0].tabs[0].columns[0].panes[0]
            .session
            .clone();
        assert!(set.owns_session(&caller));
        assert!(!set.owns_session(&Session {
            id: caller.id.clone(),
            endpoint: "/wrong.sock".into()
        }));
        for shown in [0, 1] {
            set.shown = shown;
            let before = set.clone();
            for action in [
                Action::Workspace(WorkspaceAction::FocusId(foreign.id.clone())),
                Action::DismissPopup(PopupTarget {
                    tab: foreign.id.clone(),
                    instance: popup.clone(),
                }),
            ] {
                assert!(
                    set.dispatch("refused", Some(&caller.id), action, prepared, |_| panic!(
                        "foreign target performs no operations"
                    ))
                    .is_err()
                );
                assert_eq!(set, before);
            }
            assert_eq!(
                set.prepare_close_tab("refused", Some(&caller.id), &foreign.id)
                    .unwrap_err()
                    .code,
                "unknown-tab"
            );
            assert_eq!(
                set.prepare_close_pane(
                    "refused",
                    Some(&caller.id),
                    &foreign.columns[0].panes[0].id
                )
                .unwrap_err()
                .code,
                "unknown-pane"
            );
            if shown == 0 {
                assert_eq!(
                    set.prepare_close_tab("refused-none", None, &foreign.id)
                        .unwrap_err()
                        .code,
                    "unknown-tab"
                );
                assert_eq!(
                    set.prepare_close_pane("refused-none", None, &foreign.columns[0].panes[0].id)
                        .unwrap_err()
                        .code,
                    "unknown-pane"
                );
            }
            // Stale local IDs and a stale caller refuse in the same way.
            for caller in [Some(caller.id.as_str()), None] {
                assert_eq!(
                    set.prepare_close_tab("refused-stale", caller, "t99"),
                    Err(action_error("unknown-tab", "tab t99 is not live"))
                );
                assert_eq!(
                    set.prepare_close_pane("refused-stale", caller, "p99"),
                    Err(action_error("unknown-pane", "pane p99 is not live"))
                );
            }
            let stale = action_error(
                "unknown-caller",
                "the calling terminal is not part of this session",
            );
            assert_eq!(
                set.prepare_close_tab("refused-caller", Some("terminal-99"), &foreign.id),
                Err(stale.clone())
            );
            assert_eq!(
                set.prepare_close_pane(
                    "refused-caller",
                    Some("terminal-99"),
                    &foreign.columns[0].panes[0].id
                ),
                Err(stale)
            );
            assert_eq!(set, before);
        }
        // A refused close does not use up its request ID.
        let local = set.workspaces[0].tabs[0].id.clone();
        let sessions = set
            .prepare_close_tab("refused", Some(&caller.id), &local)
            .unwrap();
        assert!(sessions.contains(&caller.id));
        assert_eq!(
            set.prepare_close_tab("refused", Some(&caller.id), &local)
                .unwrap_err()
                .code,
            "duplicate-request"
        );
        set.dispatch("local", Some(&caller.id), new_pane(false), prepared, |_| {
            Ok(())
        })
        .unwrap();
        assert_eq!(set.workspaces[0].session_count(), 2);
        assert_eq!(set.snapshot().active_tab, foreign.id);
    }

    #[test]
    fn workspace_set_terminal_capacity_spans_workspaces() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.shown = 0;
        let tab = set.snapshot().active_tab;
        set.dispatch("agent", None, invoke(&tab, "agent"), prepared, |_| Ok(()))
            .unwrap();
        for index in 0..2 {
            set.shown = index;
            let count = if index == 0 { 126 } else { 127 };
            for number in 0..count {
                set.dispatch(
                    &format!("fill-{index}-{number}"),
                    None,
                    new_pane(false),
                    prepared,
                    |_| Ok(()),
                )
                .unwrap();
            }
        }
        assert_eq!(
            set.workspaces
                .iter()
                .map(Workspace::session_count)
                .sum::<usize>(),
            MAX_SESSIONS
        );
        for index in 0..2 {
            set.shown = index;
            let tab = set.snapshot().active_tab;
            for action in [new_pane(false), invoke(&tab, "git")] {
                assert!(
                    set.dispatch("full", None, action, prepared, |_| panic!(
                        "full window starts nothing"
                    ))
                    .is_err()
                );
            }
        }
        set.shown = 0;
        let old = set.workspaces[1].tabs[0].columns[0].panes[0]
            .session
            .id
            .clone();
        set.session_ended(&old, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        set.dispatch("git", None, invoke(&tab, "git"), prepared, |_| Ok(()))
            .unwrap();
        set.dispatch(
            "directory",
            None,
            Action::Workspace(WorkspaceAction::SetTabDirectory {
                tab: tab.clone(),
                directory: b"/tmp".to_vec(),
            }),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let popup = set.snapshot().tabs[0]
            .popups
            .iter()
            .find(|popup| popup.entry == "git")
            .unwrap()
            .id
            .clone();
        let mut operations = Vec::new();
        set.dispatch(
            "replace",
            None,
            Action::InvokePopup {
                tab: tab.clone(),
                entry: "git".into(),
                expected_instance: Some(popup),
                intent: InvokeIntent::Toggle,
            },
            prepared,
            |op| {
                operations.push(op);
                Ok(())
            },
        )
        .unwrap();
        assert!(matches!(
            operations.as_slice(),
            [SessionOperation::Stop(_), SessionOperation::Start { .. }]
        ));
        assert_eq!(
            set.workspaces
                .iter()
                .map(Workspace::session_count)
                .sum::<usize>(),
            MAX_SESSIONS
        );
    }

    #[test]
    fn workspace_replay_windows_are_bounded_and_inspections_do_not_evict_mutations() {
        let mut set = two_workspace_set(|_| Ok(()));
        let create = Action::Workspace(WorkspaceAction::NewWorkspace {
            name: None,
            focus: false,
        });
        let switch = Action::Workspace(WorkspaceAction::SwitchWorkspace {
            workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId("s2".into()),
        });
        set.dispatch("create", None, create.clone(), prepared, |_| Ok(()))
            .unwrap();
        set.dispatch("switch", None, switch.clone(), prepared, |_| Ok(()))
            .unwrap();
        set.prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s3".into()))
            .unwrap();
        for number in 0..MAX_RECENT_REQUESTS * 2 {
            set.dispatch(
                &format!("inspect-{number}"),
                None,
                Action::Workspace(WorkspaceAction::Inspect),
                prepared,
                |_| panic!("inspection operates on no terminals"),
            )
            .unwrap();
            assert!(set.recent_inspections.len() <= MAX_RECENT_REQUESTS);
            assert!(set.recent_mutations.len() <= MAX_RECENT_REQUESTS);
        }
        let before = set.clone();
        for (id, action) in [("create", create.clone()), ("switch", switch.clone())] {
            assert_eq!(
                set.dispatch(id, None, action, prepared, |_| {
                    panic!("replay performs no terminal operations")
                })
                .unwrap_err()
                .code,
                "duplicate-request"
            );
        }
        assert_eq!(
            set.prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s3".into()))
                .unwrap_err()
                .code,
            "duplicate-request"
        );
        assert_eq!(set, before);

        for number in 0..MAX_RECENT_REQUESTS {
            if number == MAX_RECENT_REQUESTS - 1 {
                assert_eq!(
                    set.prepare_close_workspace(
                        "close",
                        None,
                        &WorkspaceTarget::LocalId("s3".into())
                    )
                    .unwrap_err()
                    .code,
                    "duplicate-request",
                    "255 later mutations still retain the close ID"
                );
            }
            set.dispatch(
                &format!("rename-{number}"),
                None,
                Action::Workspace(WorkspaceAction::RenameWorkspace {
                    workspace: None,
                    name: number.to_string(),
                }),
                prepared,
                |_| panic!("renaming operates on no terminals"),
            )
            .unwrap();
            assert!(set.recent_inspections.len() <= MAX_RECENT_REQUESTS);
            assert!(set.recent_mutations.len() <= MAX_RECENT_REQUESTS);
        }
        set.prepare_close_workspace("close", None, &WorkspaceTarget::LocalId("s3".into()))
            .expect("256 later accepted mutations forget the close ID");
        set.dispatch("switch", None, switch, prepared, |_| Ok(()))
            .unwrap();
        set.dispatch("create", None, create, prepared, |_| Ok(()))
            .unwrap();
        assert_eq!(set.snapshot().workspaces.len(), 4);
        assert!(set.recent_inspections.len() <= MAX_RECENT_REQUESTS);
        assert!(set.recent_mutations.len() <= MAX_RECENT_REQUESTS);
    }

    #[test]
    fn workspace_set_replays_span_workspaces() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch(
            "accepted",
            None,
            Action::Workspace(WorkspaceAction::Inspect),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.shown = 1;
        let before = set.clone();
        assert_eq!(
            set.dispatch("accepted", None, new_pane(false), prepared, |_| panic!(
                "replay performs no operations"
            ))
            .unwrap_err()
            .code,
            "duplicate-request"
        );
        assert_eq!(set, before);
        assert!(set.prepare_close_tab("retry", None, "unknown").is_err());
        set.shown = 0;
        let tab = set.snapshot().active_tab;
        let pane = set.snapshot().tabs[0].columns[0].panes[0].id.clone();
        let sessions = set.prepare_close_tab("retry", None, &tab).unwrap();
        assert!(!sessions.is_empty()); // Accepted before any potentially partial stop.
        set.shown = 1;
        let tab = set.snapshot().active_tab;
        assert_eq!(
            set.prepare_close_tab("retry", None, &tab).unwrap_err().code,
            "duplicate-request"
        );
        set.shown = 0;
        set.prepare_close_pane("pane-close", None, &pane).unwrap();
        set.shown = 1;
        assert_eq!(
            set.dispatch(
                "pane-close",
                None,
                Action::Workspace(WorkspaceAction::Inspect),
                prepared,
                |_| panic!("replay performs no operations")
            )
            .unwrap_err()
            .code,
            "duplicate-request"
        );
    }

    #[test]
    fn caller_output_finds_a_popup_and_omits_an_absent_terminal() {
        let mut snapshot = two_workspace_set(|_| Ok(())).snapshot();
        snapshot.tabs[0].popups.push(super::SnapshotPopup {
            stopped_reason: None,
            catalog_missing: false,
            launch_directory: None,
            saved_label: None,
            id: "u9".into(),
            entry: "project".into(),
            session: "terminal-9".into(),
            endpoint: b"/runtime/terminal-9.sock".to_vec(),
            attention: None,
        });
        assert_eq!(
            super::find_caller(&snapshot, Some("terminal-9")),
            Some(("terminal-9", "t1", None, Some("u9")))
        );
        for session in [None, Some("terminal-999")] {
            assert_eq!(super::find_caller(&snapshot, session), None);
        }
    }

    #[test]
    fn terminal_sent_json_reports_what_was_sent_and_an_enter_failure() {
        let sent = Sent {
            target: TerminalTarget {
                workspace: "s2".into(),
                tab: "t3".into(),
                id: TargetId::Pane("p4".into()),
                terminal: "terminal-5".into(),
            },
            caller: None,
            bracketed: false,
            enter_delay_ms: 300,
        };
        let target = "\"session\":\"s2\",\"tab\":\"t3\",\"pane\":\"p4\",\"popup\":null,\
                      \"terminal\":\"terminal-5\",\"caller\":null";
        let json = |bytes, enter, keys, fail: Option<&(Failure, bool)>| {
            json_line(&super::terminal_sent_json(&sent, bytes, enter, keys, fail))
        };
        let outcome = |uncertain: bool| format!("\"delivery_uncertain\":{uncertain}");
        assert_eq!(
            json(0, true, 0, None),
            format!(
                "{{{target},\"bytes\":0,\"bracketed\":null,\"enter\":true,\"keys\":0,{}}}\n",
                outcome(false)
            )
        );
        let failure = crate::control::failure("terminal-ended", "terminal \"x\" has ended");
        let error = r#""error":{"code":"terminal-ended","detail":"terminal \"x\" has ended"}"#;
        // The Enter after a paste failed, and may have arrived or did not.
        for uncertain in [true, false] {
            let failed = (failure.clone(), uncertain);
            let outcome = format!("{},{error}", outcome(uncertain));
            assert_eq!(
                json(5, false, 0, Some(&failed)),
                format!(
                    "{{{target},\"bytes\":5,\"bracketed\":false,\"enter\":false,\"keys\":0,{outcome}}}\n"
                )
            );
            // Keys after the first failed: one was acknowledged.
            assert_eq!(
                json(0, false, 1, Some(&failed)),
                format!(
                    "{{{target},\"bytes\":0,\"bracketed\":null,\"enter\":false,\"keys\":1,{outcome}}}\n"
                )
            );
            // Nothing was acknowledged: the error and the outcome alone.
            assert_eq!(
                super::send_failure_json(&failure, uncertain),
                format!("{{\"schema_version\":1,{outcome}}}\n")
            );
        }
    }

    #[test]
    fn terminal_text_json_names_the_target_and_caller_and_keeps_raw_directories() {
        let target = |workspace: &str, id| TerminalTarget {
            workspace: workspace.into(),
            tab: "t2".into(),
            id,
            terminal: "terminal-4".into(),
        };
        let read = TerminalText {
            target: target("s2", TargetId::Popup("u3".into())),
            caller: Some(target("s1", TargetId::Pane("p1".into()))),
            revision: 7,
            screen: Screen::Alternate,
            rows: 2,
            columns: 10,
            title: "vim \"a\"".into(),
            directory: b"/tmp/\xff".to_vec(),
            omitted_rows: 1,
            text: "one\ntwo".into(),
        };
        let json_head =
            r#"{"session":"s2","tab":"t2","pane":null,"popup":"u3","terminal":"terminal-4","#;
        let caller = r#""caller":{"terminal":"terminal-4","tab":"t2","pane":"p1","popup":null},"#;
        let screen =
            r#""rows":2,"columns":10,"title":"vim \"a\"","directory":[47,116,109,112,47,255],"#;
        assert_eq!(
            json_line(&super::terminal_text_json(&read)),
            format!(
                "{json_head}{caller}\"revision\":7,\"screen\":\"alternate\",{screen}\
                 \"text\":\"one\\ntwo\",\"omitted_rows\":1,\"lossy\":true}}\n"
            )
        );
        let history = TerminalHistory {
            target: read.target,
            caller: read.caller,
            revision: read.revision,
            screen: Screen::Primary,
            rows: read.rows,
            columns: read.columns,
            title: read.title,
            directory: read.directory,
            omitted_lines: 2,
            cut_bytes: 3,
            text: read.text,
        };
        assert_eq!(
            json_line(&super::terminal_history_json(&history)),
            format!(
                "{json_head}{caller}\"revision\":7,\"screen\":\"primary\",{screen}\
                 \"text\":\"one\\ntwo\",\"omitted_lines\":2,\"cut_bytes\":3,\"lossy\":true}}\n"
            )
        );
        let editing = Editing {
            target: history.target,
            caller: None,
            popup: target("s2", TargetId::Popup("u5".into())),
        };
        assert_eq!(
            json_line(&super::terminal_editing_json(&editing)),
            format!(
                "{json_head}\"caller\":null,\"scrollback\":{{\"popup\":\"u5\",\"terminal\":\"terminal-4\"}}}}\n"
            )
        );
    }

    #[test]
    fn cli_json_escapes_controls_and_prints_margins_as_rust() {
        assert_eq!(
            json_text("\"\\\n\r\t\0\x08\x0c\x1b\x7f\u{85}\u{9f}\u{a0}\u{2028}/é"),
            "\"\\\"\\\\\\n\\r\\t\\u0000\\u0008\\u000c\\u001b\\u007f\\u0085\\u009f\u{a0}\u{2028}/é\""
        );
        assert_eq!(json_text(&[8.5f32, 4.0, 0.000_001]), "[8.5,4,0.000001]");
    }

    #[test]
    fn failure_human_keeps_quotes_and_escapes_controls() {
        let failure = crate::control::failure(
            "terminal-access-off",
            "set [agents] terminal_access = \"window\" in Eon's config.toml\\path\nnext\x1b\x7f[31m",
        );
        assert_eq!(
            super::failure_human(&failure),
            "error terminal-access-off: set [agents] terminal_access = \"window\" in Eon's config.toml\\path\nnext\\u{1b}\\u{7f}[31m\n"
        );
    }

    #[test]
    fn window_name_uses_shown_workspace_then_directory_and_home() {
        use std::os::unix::ffi::OsStrExt;
        let mut set = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/home/me".into(),
            Some("/home/me".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        assert_eq!(set.window_name(), "~");
        set.workspaces[0].tabs[0].directory =
            Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xffname")).into();
        assert_eq!(set.window_name(), "�name");
        set.workspaces[0].tabs[0].directory =
            Path::new(std::ffi::OsStr::from_bytes(b"/tmp/a\x1bb\nc")).into();
        assert_eq!(set.window_name(), "a�b�c");
        set.workspaces[0].name = Some("🦀".repeat(64));
        assert_eq!(set.window_name(), "🦀".repeat(64));
        set.workspaces[0].name = None;
        set.workspaces[0].tabs[0].directory = format!("/tmp/{}", "🦀".repeat(65)).into();
        assert_eq!(set.window_name(), "🦀".repeat(64));
    }

    #[test]
    fn cli_json_carries_running_windows() {
        use eon_workspace_protocol::v53::{RunningWindows, WindowEntry, WindowState};
        let mut snapshot = one_terminal_set().snapshot();
        let this = WindowEntry {
            created_build: Some("g1-00000000000000000000000000000001".into()),
            active_build: Some("g1-00000000000000000000000000000001".into()),
            window: None,
            generation: "g1-00000000000000000000000000000001".into(),
            name: Some("a\"\n🦀".into()),
            started_at: Some(123),
            live_terminals: Some(1),
            state: WindowState::Live,
        };
        snapshot.running = Some(RunningWindows {
            this: this.clone(),
            others: None,
            omitted: 0,
        });
        assert!(json(&snapshot).contains(r#""client":"shipping"},"others":null,"omitted":0}"#));
        snapshot.running.as_mut().unwrap().others = Some(vec![WindowEntry {
            created_build: None,
            active_build: None,
            window: Some("w-1234abcd".into()),
            generation: "g1-00000000000000000000000000000002".into(),
            name: None,
            started_at: None,
            live_terminals: None,
            state: WindowState::Incompatible,
        }]);
        snapshot.running.as_mut().unwrap().omitted = 7;
        assert!(json(&snapshot).contains(concat!(
            r#""running":{"this":{"window":"w-g1-00000000000000000000000000000001","generation":"g1-00000000000000000000000000000001","#,
            r#""created_build":"g1-00000000000000000000000000000001","#,
            r#""active_build":"g1-00000000000000000000000000000001","#,
            r#""name":"a\"\n🦀","started_at":123,"live_terminals":1,"client":"shipping"},"#,
            r#""others":[{"window":"w-1234abcd","generation":"g1-00000000000000000000000000000002","#,
            r#""created_build":null,"active_build":null,"name":null,"started_at":null,"#,
            r#""live_terminals":null,"client":"shipping","state":"incompatible"}],"omitted":7}"#
        )));
        let human = human(&snapshot);
        assert_eq!(human.matches("\nrunning ").count(), 2, "{human}");
        assert!(human.contains("a\\\"\\n🦀"), "{human}");
        let running: serde_json::Value = serde_json::from_str(&json(&snapshot)).unwrap();
        let expected = [
            running["running"]["this"]["window"].as_str().unwrap(),
            running["running"]["others"][0]["window"].as_str().unwrap(),
        ];
        for (line, expected) in human
            .lines()
            .filter(|line| line.starts_with("running "))
            .zip(expected)
        {
            let window = line
                .split_whitespace()
                .find_map(|t| t.strip_prefix("window="))
                .unwrap();
            assert_eq!(window, expected, "{line}");
            assert!(crate::windows::window_id_argument(std::ffi::OsStr::new(window)).is_ok());
        }
    }

    #[test]
    fn cli_json_pins_session_list_failure_and_busy_bytes() {
        use eon_workspace_protocol::v53::{BusyTerminal, BusyTerminals, Focus};
        let target = |id| TerminalTarget {
            workspace: "s1".into(),
            tab: "t1".into(),
            id,
            terminal: "terminal-2".into(),
        };
        let mut snapshot = one_terminal_set().snapshot();
        snapshot.focus = Some(Focus {
            window_focused: Some(true),
            target: Some(target(TargetId::Pane("p2".into()))),
        });
        snapshot.geometry.side_margin = 8.5;
        snapshot.geometry.vertical_margin = 4.0;
        snapshot.entries.truncate(1);
        snapshot.entries[0].label = "Agent\u{1b}\u{7f}".into();
        snapshot.tabs[0].directory = b"/run/\xff".to_vec();
        assert_eq!(
            json(&snapshot),
            concat!(
                r#"{"focus":{"target":{"pane":"p2","popup":null,"session":"s1","tab":"t1","terminal":"terminal-2"},"#,
                r#""window_focused":true},"created_build":"","active_build":"","recovery":null,"checkpoint_failure":null,"active_tab":"t1","#,
                r#""input_locked":false,"geometry":{"side_margin":8.5,"vertical_margin":4},"#,
                r#""entries":[{"id":"project","label":"Agent\u001b\u007f","keybinding":"Alt+Z","#,
                r#""overridden_by":null,"default_keybinding":null}],"tabs":[{"id":"t1","#,
                r#""directory":[47,114,117,110,47,255],"pending":false,"content_state":"normal","inert_reason":null,"selected_pane":"p1","#,
                r#""selected_popup":null,"attention_rollup":null,"panes":[{"id":"p1","column":1,"#,
                r#""expanded":true,"terminal":"terminal-1","live":true,"label":"p1  unavailable","#,
                r#""pinned_name":null,"tag":null,"state":"live","stopped_reason":null,"attention":null}],"popups":[]}],"sidebar":"off","codex_quota":null,"#,
                r#""claude_quota":null,"google_quota":null,"codex_quota_failure":null,"claude_quota_failure":null,"#,
                r#""google_quota_failure":null,"attention_queue":[],"running":null,"busy":null}"#,
                "\n"
            )
        );
        assert_eq!(
            json_line(&list_json(&snapshot)).replace(
                snapshot.workspaces[0].persistent_id.as_deref().unwrap(),
                "ID"
            ),
            concat!(
                r#"{"created_build":"","active_build":"","recovery":null,"checkpoint_failure":null,"sessions":[{"id":"s1","persistent_id":"ID","#,
                r#""registration_error":null,"name":null,"shown":true,"tabs":1,"attention":null,"recency":0}]}"#,
                "\n"
            )
        );
        assert_eq!(
            failure_json(&crate::control::failure(
                "no-such-pane",
                "pane \"p9\"\u{85}\n"
            )),
            concat!(
                r#"{"schema_version":1,"error":{"code":"no-such-pane","detail":"pane \"p9\"\u0085\n"}}"#,
                "\n"
            )
        );
        snapshot.busy = Some(BusyTerminals {
            terminals: vec![
                BusyTerminal {
                    target: target(TargetId::Pane("p2".into())),
                    name: "p2  \"vim\"".into(),
                },
                BusyTerminal {
                    target: target(TargetId::Popup("u1".into())),
                    name: "Agent".into(),
                },
            ],
            omitted: 3,
        });
        assert!(json(&snapshot).ends_with(concat!(
            r#","busy":{"terminals":[{"session":"s1","tab":"t1","pane":"p2","popup":null,"#,
            r#""terminal":"terminal-2","name":"p2  \"vim\""},{"session":"s1","tab":"t1","#,
            r#""pane":null,"popup":"u1","terminal":"terminal-2","name":"Agent"}],"omitted":3}}"#,
            "\n"
        )));
        assert_eq!(
            human_busy(snapshot.busy.as_ref()),
            "busy session=s1 tab=t1 pane=p2 terminal=terminal-2 name=p2  \\\"vim\\\"\n\
             busy session=s1 tab=t1 popup=u1 terminal=terminal-2 name=Agent\n\
             busy omitted=3\n"
        );
    }

    #[test]
    fn cli_json_carries_the_full_attention_record_and_quotas_but_human_output_does_not() {
        use eon_workspace_protocol::v53::{
            AttentionKind, AttentionRecord, ClaudeQuota, ClaudeQuotaState, CodexQuota,
            CodexQuotaState, GoogleQuota, QuotaWindow,
        };

        let workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            None,
            (1..=3)
                .map(|number| {
                    (
                        number,
                        Session {
                            id: format!("terminal-{number}"),
                            endpoint: terminal_endpoint(Path::new("/runtime"), number),
                        },
                    )
                })
                .collect(),
            catalog(),
        )
        .unwrap();
        let mut snapshot = workspace.snapshot();
        snapshot.tabs[0].columns[0].panes[0].attention = Some(Attention {
            state: AttentionState::NeedsInput,
            record: Some(AttentionRecord {
                kind: Some(AttentionKind::Permission),
                progress: Some(40),
                app: "codex".into(),
                name: "eon \"9a\"".into(),
                title: "secret \"title\"".into(),
                message: r#"secret "message"\path"#.into(),
                changed_at: 1_720_000_000_123,
                stale: true,
                others: 3,
            }),
        });
        snapshot.tabs[0].columns[0].panes[2].attention = Some(Attention {
            state: AttentionState::Working,
            record: Some(AttentionRecord {
                kind: None,
                progress: None,
                app: String::new(),
                name: String::new(),
                title: String::new(),
                message: String::new(),
                changed_at: 1_720_000_000_456,
                stale: false,
                others: 0,
            }),
        });
        snapshot.tabs[0].popups.push(SnapshotPopup {
            stopped_reason: None,
            catalog_missing: false,
            launch_directory: None,
            saved_label: None,
            id: "popup-1".into(),
            entry: "agent".into(),
            session: "terminal-4".into(),
            endpoint: b"/runtime/terminal-4.sock".to_vec(),
            attention: Some(Attention {
                state: AttentionState::Unavailable,
                record: None,
            }),
        });
        snapshot.tabs[0].attention_rollup = Some(AttentionState::NeedsInput);
        snapshot.sidebar = Sidebar::Closed;
        snapshot.codex_quota = Some(CodexQuota {
            state: CodexQuotaState::Stale,
            observed_at: 1_720_000_000,
            windows: vec![
                QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 80,
                    resets_at: Some(1_720_000_300),
                    scope: None,
                },
                QuotaWindow {
                    duration_minutes: 10080,
                    remaining_percent: 60,
                    resets_at: None,
                    scope: None,
                },
            ],
        });
        snapshot.claude_quota = Some(ClaudeQuota {
            state: ClaudeQuotaState::Fresh,
            observed_at: 1_720_000_001,
            windows: vec![
                QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 25,
                    resets_at: Some(1_720_000_600),
                    scope: None,
                },
                QuotaWindow {
                    duration_minutes: 10080,
                    remaining_percent: 40,
                    resets_at: None,
                    scope: Some("Fable \"x\"".into()),
                },
            ],
        });
        snapshot.claude_quota_failure = Some(QuotaFailure {
            at: 1_720_000_002,
            reason: QuotaFailureReason::InvalidWindow,
        });
        snapshot.google_quota = Some(GoogleQuota {
            state: GoogleQuotaState::Stale,
            observed_at: 1_720_000_003,
            windows: vec![
                QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 100,
                    resets_at: Some(1_720_000_600),
                    scope: Some("Gemini: \"g\",x".into()),
                },
                QuotaWindow {
                    duration_minutes: 10080,
                    remaining_percent: 0,
                    resets_at: None,
                    scope: Some("Claude and GPT models".into()),
                },
            ],
        });
        snapshot.google_quota_failure = Some(QuotaFailure {
            at: 1_720_000_004,
            reason: QuotaFailureReason::Start,
        });
        snapshot.attention_queue = vec![
            eon_workspace_protocol::v53::QueueEntry {
                workspace: "s1".into(),
                tab: "t1".into(),
                target: "p1".into(),
                attention: snapshot.tabs[0].columns[0].panes[0]
                    .attention
                    .clone()
                    .unwrap(),
            },
            eon_workspace_protocol::v53::QueueEntry {
                workspace: "s2".into(),
                tab: "t\"2".into(),
                target: "p\\2".into(),
                attention: Attention {
                    state: AttentionState::Finished,
                    ..snapshot.tabs[0].columns[0].panes[2]
                        .attention
                        .clone()
                        .unwrap()
                },
            },
        ];
        let output = json(&snapshot);
        assert!(output.contains(r#""attention_rollup":"needs-input","panes":[{"id":"p1","#));
        assert!(
            output.contains(
                r#""attention":{"state":"needs-input","app":"codex","name":"eon \"9a\"","kind":"permission","progress":40,"title":"secret \"title\"","message":"secret \"message\"\\path","changed_at":1720000000123,"stale":true,"others":3}}"#
            ),
            "{output}"
        );
        assert!(output.contains(
            r#""label":"p2  unavailable","pinned_name":null,"tag":null,"state":"live","stopped_reason":null,"attention":null}"#
        ));
        assert!(output.contains(
            r#""attention":{"state":"working","app":null,"name":null,"kind":null,"progress":null,"title":null,"message":null,"changed_at":1720000000456,"stale":false,"others":0}}"#
        ));
        assert!(output.contains(
            r#""attention":{"state":"unavailable","app":null,"name":null,"kind":null,"progress":null,"title":null,"message":null,"changed_at":null,"stale":null,"others":null}}"#
        ));
        assert!(output.ends_with(concat!(
            r#"],"sidebar":"closed","codex_quota":{"state":"stale","observed_at":1720000000000,"windows":[{"duration_minutes":300,"remaining_percent":80,"resets_at":1720000300000,"scope":null},{"duration_minutes":10080,"remaining_percent":60,"resets_at":null,"scope":null}]}"#,
            r#","claude_quota":{"state":"fresh","observed_at":1720000001000,"windows":[{"duration_minutes":300,"remaining_percent":25,"resets_at":1720000600000,"scope":null},{"duration_minutes":10080,"remaining_percent":40,"resets_at":null,"scope":"Fable \"x\""}]}"#,
            r#","google_quota":{"state":"stale","observed_at":1720000003000,"windows":[{"duration_minutes":300,"remaining_percent":100,"resets_at":1720000600000,"scope":"Gemini: \"g\",x"},{"duration_minutes":10080,"remaining_percent":0,"resets_at":null,"scope":"Claude and GPT models"}]}"#,
            r#","codex_quota_failure":null,"claude_quota_failure":{"at":1720000002000,"reason":"invalid_window"}"#,
            r#","google_quota_failure":{"at":1720000004000,"reason":"start"}"#,
            r#","attention_queue":[{"session":"s1","tab":"t1","target":"p1","attention":{"state":"needs-input","app":"codex","name":"eon \"9a\"","kind":"permission","progress":40,"title":"secret \"title\"","message":"secret \"message\"\\path","changed_at":1720000000123,"stale":true,"others":3}},{"session":"s2","tab":"t\"2","target":"p\\2","attention":{"state":"finished","app":null,"name":null,"kind":null,"progress":null,"title":null,"message":null,"changed_at":1720000000456,"stale":false,"others":0}}],"running":null,"busy":null}"#,
            "\n"
        )));
        let mut codex = snapshot.codex_quota.clone().unwrap();
        codex.state = CodexQuotaState::Fresh;
        let claude = (
            snapshot.claude_quota.as_ref(),
            snapshot.claude_quota_failure,
        );
        let sources = serde_json::json!({"codex": "window w-default", "claude": "store"});
        assert_eq!(
            quota_facts_json(
                (Some(&codex), None),
                claude,
                sources.as_object().unwrap().clone(),
                serde_json::Map::new(),
            ),
            include_str!("../testdata/quota-facts.json")
        );
        snapshot.codex_quota.as_mut().unwrap().windows[0].resets_at = Some(18_446_744_073_709_552);
        assert!(json(&snapshot).contains(r#""resets_at":18446744073709552000"#));
        let google = snapshot.google_quota.as_mut().unwrap();
        google.observed_at = u64::MAX;
        google.windows[0].resets_at = Some(u64::MAX);
        snapshot.google_quota_failure.as_mut().unwrap().at = u64::MAX;
        let output = json(&snapshot);
        for field in ["observed_at", "resets_at", "at"] {
            assert!(output.contains(&format!("\"{field}\":18446744073709551615000")));
        }
        let human = human(&snapshot);
        assert!(human.starts_with("active t1\nsidebar closed\ninput_locked false\ntab t1 "));
        assert!(human.contains(" attention=needs-input\n"));
        assert!(human.contains(" attention=needs-input app=codex name=eon \\\"9a\\\"\n"));
        assert!(human.contains(" attention=none app=none name=none\n"));
        for omitted in ["secret", "progress", "quota", "observed", "attention_queue"] {
            assert!(!human.contains(omitted), "{human}");
        }
        for leak in ["endpoint", ".sock"] {
            assert!(!output.contains(leak) && !human.contains(leak), "{leak}");
        }
    }

    #[test]
    fn popup_identity_recovery_gate() {
        let pane = Session {
            id: "terminal-1".into(),
            endpoint: "/runtime/orbit.sock".into(),
        };
        let recover = |range| {
            WorkspaceSet::registered_recovered(
                None,
                None,
                IdAllocator::new("/runtime".into(), range).unwrap(),
                "/".into(),
                Some("/".into()),
                vec![(1, pane.clone())],
                catalog(),
            )
            .unwrap()
        };
        let mut before = recover(0);
        before
            .dispatch("old", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        let old = before.snapshot().tabs[0].popups[0].clone();
        before
            .session_ended(&old.session, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let mut recovered = recover(1);
        let tab = recovered.snapshot().active_tab;
        recovered
            .dispatch("new", None, invoke(&tab, "git"), prepared, |_| Ok(()))
            .unwrap();
        let snapshot = recovered.snapshot();
        let stale = Action::DismissPopup(PopupTarget {
            tab,
            instance: old.id.clone(),
        });
        assert!(
            check_popup_action(&snapshot, &stale).is_err(),
            "saved {} targets successor {:?} after recovery",
            old.id,
            snapshot.tabs[0].popups[0]
        );
    }

    #[test]
    fn recovery_never_retargets_pane_tab_or_session_ids() {
        let sessions = || {
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )]
        };
        let mut before = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            sessions(),
            catalog(),
        )
        .unwrap();
        before
            .dispatch("popup", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        before
            .dispatch("pane", Some("terminal-1"), new_pane(true), prepared, |_| {
                Ok(())
            })
            .unwrap();
        assert_eq!(
            before.snapshot().tabs[0].panes().nth(1).unwrap().session,
            "terminal-3"
        );
        before
            .dispatch(
                "tab",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        before
            .insert_pending(
                "/".into(),
                Some("/".into()),
                catalog(),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let old = before.snapshots();
        for range in 1..=2 {
            let mut recovered = WorkspaceSet::registered_recovered(
                None,
                None,
                IdAllocator::new("/runtime".into(), range).unwrap(),
                "/".into(),
                Some("/".into()),
                sessions(),
                catalog(),
            )
            .unwrap();
            let snapshot = recovered.snapshot();
            for session in &old {
                assert!(recovered.snapshot_in(Some(&session.workspace)).is_err());
                for tab in &session.tabs {
                    for id in std::iter::once(&tab.id).chain(tab.panes().map(|pane| &pane.id)) {
                        assert!(
                            recovered
                                .dispatch(
                                    &format!("stale-{id}"),
                                    None,
                                    Action::Workspace(WorkspaceAction::FocusId(id.clone())),
                                    prepared,
                                    |_| panic!("stale ID operated on a terminal"),
                                )
                                .is_err()
                        );
                        assert_eq!(recovered.snapshot(), snapshot);
                    }
                }
            }
        }
    }

    #[test]
    fn identity_ranges_refuse_exhaustion_before_process_effects() {
        let zero = IdAllocator::new("/runtime".into(), 0).unwrap();
        let next = IdAllocator::new("/runtime".into(), 1).unwrap();
        assert_eq!(zero.next_popup, 1);
        assert_eq!(zero.limit, next.next_popup);
        assert_eq!(zero.limit - 1, IDS_PER_SUPERVISOR);
        assert!(IdAllocator::new("/runtime".into(), usize::MAX / IDS_PER_SUPERVISOR).is_err());
        for kind in 0..5 {
            let mut set = WorkspaceSet::with_recovered_sessions(
                "/runtime".into(),
                "/".into(),
                Some("/".into()),
                vec![(
                    1,
                    Session {
                        id: "terminal-1".into(),
                        endpoint: "/runtime/orbit.sock".into(),
                    },
                )],
                catalog(),
            )
            .unwrap();
            let mut action = match kind {
                0 => {
                    set.ids.next_pane = set.ids.limit - 1;
                    new_pane(true)
                }
                1 => {
                    set.ids.next_tab = set.ids.limit - 1;
                    Action::Workspace(WorkspaceAction::CreateTab)
                }
                2 => {
                    set.ids.next_popup = set.ids.limit - 1;
                    invoke("t1", "git")
                }
                3 => {
                    set.ids.next_workspace = set.ids.limit - 1;
                    Action::Workspace(WorkspaceAction::NewWorkspace {
                        name: None,
                        focus: true,
                    })
                }
                _ => {
                    set.ids.next_session = usize::MAX - 1;
                    new_pane(true)
                }
            };
            set.dispatch("last-identity", None, action.clone(), prepared, |_| Ok(()))
                .unwrap();
            if kind == 2 {
                action = Action::InvokePopup {
                    tab: "t1".into(),
                    entry: "agent".into(),
                    expected_instance: None,
                    intent: InvokeIntent::Show,
                };
            }
            let before = set.snapshot();
            let error = set
                .dispatch("exhausted", None, action, prepared, |_| {
                    panic!("exhausted identity range operated on a terminal")
                })
                .unwrap_err();
            assert_eq!(error.code, "capacity");
            assert_eq!(set.snapshot(), before);
        }
    }

    #[test]
    fn exhausted_pane_ids_leave_pending_pairs_unchanged() {
        let mut pending = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        pending.ids.next_pane = pending.ids.limit;
        pending
            .dispatch(
                "pending",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let before = pending.snapshot();
        let tab = before
            .tabs
            .iter()
            .find(|tab| tab.id == before.active_tab)
            .unwrap();
        let pair = tab.popups[0].clone();
        for kind in 0..4 {
            let mut set = pending.clone();
            let mut operations = Vec::new();
            let operate = |operation| {
                operations.push(operation);
                Ok(())
            };
            let result = match kind {
                0 => set.dispatch(
                    "hide",
                    None,
                    Action::DismissPopup(PopupTarget {
                        tab: tab.id.clone(),
                        instance: pair.id.clone(),
                    }),
                    prepared,
                    operate,
                ),
                1 => set.dispatch(
                    "pick",
                    None,
                    Action::Workspace(WorkspaceAction::SetTabDirectory {
                        tab: tab.id.clone(),
                        directory: b"/".to_vec(),
                    }),
                    prepared,
                    operate,
                ),
                2 => set.dispatch(
                    "toggle",
                    None,
                    Action::InvokePopup {
                        tab: tab.id.clone(),
                        entry: FILES_ENTRY.into(),
                        expected_instance: Some(pair.id.clone()),
                        intent: InvokeIntent::Toggle,
                    },
                    prepared,
                    operate,
                ),
                _ => set.dismiss_pending_pairs(operate),
            };
            let error = result.unwrap_err();
            assert!(
                error.code == "capacity" && operations.is_empty() && set.snapshot() == before,
                "pending action {kind}: {error:?}; operations {operations:?}; snapshot {:?}",
                set.snapshot()
            );
        }
    }

    #[test]
    fn popup_show_preflight_allows_hidden_targets_without_mutation() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch(
            "pending",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        // Keep t1 hidden behind an established tab, rather than its pending picker.
        let pair = set.snapshot().tabs.last().unwrap().popups[0]
            .session
            .clone();
        set.session_ended(&pair, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let caller = set.workspaces[1].tabs[0]
            .panes()
            .next()
            .unwrap()
            .session
            .id
            .clone();
        for (caller, tab) in [(None, "t1"), (Some(caller.as_str()), "t2")] {
            let before = set.clone();
            let index = set.caller_workspace(caller).unwrap();
            for entry in ["git", PROJECT_ENTRY, FILES_ENTRY] {
                let mut action = invoke(tab, entry);
                let Action::InvokePopup { intent, .. } = &mut action else {
                    unreachable!()
                };
                *intent = InvokeIntent::Show;
                assert_eq!(set.workspaces[index].check_popup_show(&action), Ok(()));
            }
            assert_eq!(set, before);
        }
    }

    #[test]
    fn popup_show_preflight_refuses_stale_pending_and_transient_targets() {
        let show = |tab: &str, entry: &str| Action::InvokePopup {
            tab: tab.into(),
            entry: entry.into(),
            expected_instance: None,
            intent: InvokeIntent::Show,
        };
        let check = |set: &mut WorkspaceSet, action: Action, code: &'static str, detail: &str| {
            let before = set.clone();
            let expected = action_error(code, detail);
            assert_eq!(
                set.workspaces[0].check_popup_show(&action),
                Err(expected.clone())
            );
            assert_eq!(
                set.dispatch(
                    "refused",
                    None,
                    action,
                    |_, _| panic!("refused Show must not prepare a command"),
                    |_| panic!("refused Show must not operate on a terminal")
                ),
                Err(expected)
            );
            assert_eq!(*set, before);
        };
        let mut set = two_workspace_set(|_| Ok(()));
        set.workspaces[0]
            .catalog
            .entries
            .retain(|entry| entry.id != "agent");
        set.dispatch(
            "pending",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let pending = set.snapshot().active_tab;
        set.dispatch(
            "back",
            None,
            Action::Workspace(WorkspaceAction::FocusId("t1".into())),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        for (action, code, detail) in [
            (
                show("t1", "missing"),
                "unknown-popup",
                "popup entry missing is disabled",
            ),
            (
                show("t1", "agent"),
                "unknown-popup",
                "popup entry agent is disabled",
            ),
            (show("t99", "git"), "unknown-tab", "tab t99 is not live"),
            (show("t2", "git"), "unknown-tab", "tab t2 is not live"),
            (
                show(&pending, "git"),
                "choose-directory-first",
                "choose the pending tab directory before opening a tool",
            ),
            (
                show(&pending, PROJECT_ENTRY),
                "stale-popup",
                "invalid EONW popup target",
            ),
            (
                show(&pending, FILES_ENTRY),
                "stale-popup",
                "invalid EONW popup target",
            ),
        ] {
            check(&mut set, action, code, detail);
        }
        set.dispatch("git", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        check(
            &mut set,
            show("t1", "git"),
            "stale-popup",
            "invalid EONW popup target",
        );
        for entry in ["commands", "scrollback"] {
            let mut transient = two_workspace_set(|_| Ok(()));
            transient
                .dispatch("transient", None, invoke("t1", entry), prepared, |_| Ok(()))
                .unwrap();
            let selected = transient.snapshot().tabs[0].selected_popup.clone().unwrap();
            let detail = format!("tab t1 shows the transient popup {selected}");
            check(&mut transient, show("t1", "git"), "unavailable", &detail);
            if entry == "commands" {
                let before = transient.clone();
                let pane = transient.snapshot().tabs[0].selected_pane.clone().unwrap();
                assert_eq!(
                    transient
                        .scrollback_target("history-edit", &pane)
                        .unwrap_err(),
                    action_error("unavailable", &detail)
                );
                assert_eq!(transient, before);
            }
        }
    }

    #[test]
    fn popup_show_targets_hidden_tabs_and_keeps_session_selection() {
        for hidden_session in [false, true] {
            let mut set = two_workspace_set(|_| Ok(()));
            let owner = usize::from(hidden_session);
            let caller = set.workspaces[owner].tabs[0]
                .panes()
                .next()
                .unwrap()
                .session
                .id
                .clone();
            let caller = hidden_session.then_some(caller.as_str());
            set.dispatch(
                "tab",
                caller,
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: false,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            let target = set.workspaces[owner].tabs.last().unwrap().id.clone();
            let before = set.clone();
            let mut operations = Vec::new();
            let show = Action::InvokePopup {
                tab: target.clone(),
                entry: "git".into(),
                expected_instance: None,
                intent: InvokeIntent::Show,
            };
            set.dispatch("show", caller, show.clone(), prepared, |op| {
                operations.push(op);
                Ok(())
            })
            .unwrap();
            assert!(
                matches!(operations.as_slice(), [SessionOperation::Start { tab: Some(tab), .. }] if tab == &target)
            );
            assert_eq!(set.shown, before.shown);
            for index in 0..set.workspaces.len() {
                assert_eq!(
                    set.workspaces[index].active,
                    before.workspaces[index].active
                );
                for (old, new) in before.workspaces[index]
                    .tabs
                    .iter()
                    .zip(&set.workspaces[index].tabs)
                {
                    if old.id != target {
                        assert_eq!(new, old);
                        continue;
                    }
                    assert_eq!(new.columns, old.columns);
                    assert_eq!(new.selected_column, old.selected_column);
                    assert_eq!(new.directory, old.directory);
                    assert_eq!(new.popups.len(), old.popups.len() + 1);
                    assert_eq!(
                        new.selected_popup.as_ref(),
                        Some(&new.popups.last().unwrap().id)
                    );
                }
            }
            let accepted = set.clone();
            assert_eq!(
                set.dispatch("show", caller, show, prepared, |_| panic!(
                    "duplicate start"
                ))
                .unwrap_err()
                .code,
                "duplicate-request"
            );
            assert_eq!(set, accepted);
            let popup = set.workspaces[owner]
                .tabs
                .last()
                .unwrap()
                .popups
                .last()
                .unwrap()
                .id
                .clone();
            set.dispatch(
                "hidden-focus",
                caller,
                Action::Workspace(WorkspaceAction::FocusId(popup)),
                prepared,
                |_| panic!("hidden focus operates"),
            )
            .unwrap();
            assert_eq!(set.shown, before.shown);
            assert_eq!(
                set.workspaces[owner].tabs[set.workspaces[owner].active].id,
                target
            );
        }
    }

    /// The position of every EONW action in the classification table, so
    /// a new action fails to compile here as it does in `required_effects`.
    fn action_index(action: &Action) -> usize {
        match action {
            Action::Workspace(action) => match action {
                WorkspaceAction::Inspect => 0,
                WorkspaceAction::InspectWorkspace { .. } => 1,
                WorkspaceAction::InspectRuntime => 2,
                WorkspaceAction::InspectPresentation => 3,
                WorkspaceAction::Present { .. } => 4,
                WorkspaceAction::ReloadPresentation { .. } => 5,
                WorkspaceAction::CreateTab => 6,
                WorkspaceAction::NewWorkspace { .. } => 7,
                WorkspaceAction::SwitchWorkspace { .. } => 8,
                WorkspaceAction::RenameWorkspace { .. } => 9,
                WorkspaceAction::CloseWorkspace { .. } => 10,
                WorkspaceAction::FocusId(_) => 11,
                WorkspaceAction::Focus(_) => 12,
                WorkspaceAction::Move(_) => 13,
                WorkspaceAction::CloseTab { .. } => 14,
                WorkspaceAction::SetTabDirectory { .. } => 15,
            },
            Action::InvokePopup { .. } => 16,
            Action::DismissPopup(_) => 17,
            Action::CreateColumn => 18,
            Action::ClosePane { .. } => 19,
            Action::CloseColumn { .. } => 20,
            Action::RenamePane { .. } => 21,
            Action::MovePaneSideways(_) => 22,
            Action::Edit { .. } => 23,
            Action::CreatePane { .. } => 24,
            Action::LaunchTab { .. } => 25,
            Action::ToggleSidebar => 26,
            Action::SetSidebar { .. } => 27,
            Action::FocusAttention { .. } => 28,
            Action::NextAttention => 29,
            Action::PreviousAttention => 30,
            Action::ReadTerminal { .. } => 31,
            Action::ReadTerminalHistory { .. } => 32,
            Action::EditTerminalHistory { .. } => 33,
            Action::SendTerminal { .. } => 34,
            Action::Subscribe { .. } => 35,
            Action::InputLock(_) => 36,
            Action::RevealFiles { .. } => 37,
        }
    }

    fn record(observed: &mut Effects, operation: &SessionOperation) {
        use crate::admission::Effect::{Close, Run, Send};
        *observed = match operation {
            SessionOperation::Start { .. } => observed.with(Run),
            SessionOperation::Stop(_) => observed.with(Close),
            SessionOperation::MarkPair { .. } => *observed,
            SessionOperation::RevealFiles { fresh, .. } => observed.with(Run).with_if(!fresh, Send),
            SessionOperation::MoveFiles { .. } => observed.with(Run).with(Send),
        };
    }

    /// Alt+Shift+Y on a hidden Files moves it to the tab's current directory
    /// before showing it; hiding, Alt+Z and a fresh start do not, and a failed
    /// move still shows Files (EON-C10).
    #[test]
    fn showing_a_hidden_files_moves_it_to_the_tab_directory_first() {
        use SessionOperation::MoveFiles;
        let mut set = two_workspace_set(|_| Ok(()));
        let t = set.workspaces[0].tabs[0].id.clone();
        let requests = std::cell::Cell::new(0);
        let run = |set: &mut WorkspaceSet, action: Action, fail: bool| {
            requests.set(requests.get() + 1);
            let mut moves = Vec::new();
            let request = format!("files-{}", requests.get());
            set.dispatch(&request, None, action, prepared, |operation| {
                let MoveFiles { session, directory } = operation else {
                    return Ok(());
                };
                moves.push((session, directory));
                if fail {
                    Err("Yazi did not move".into())
                } else {
                    Ok(())
                }
            })
            .unwrap();
            moves
        };
        let shown = |set: &WorkspaceSet| set.workspaces[0].tabs[0].selected_popup.clone();
        assert!(run(&mut set, invoke(&t, FILES_ENTRY), false).is_empty());
        let files = set.workspaces[0].tabs[0].popups[0].clone();
        let toggle = |entry: &str| Action::InvokePopup {
            tab: t.clone(),
            entry: entry.into(),
            expected_instance: Some(files.id.clone()),
            intent: InvokeIntent::Toggle,
        };
        assert!(run(&mut set, toggle(FILES_ENTRY), false).is_empty());
        assert_eq!(shown(&set), None);
        let directory = Action::Workspace(WorkspaceAction::SetTabDirectory {
            tab: t.clone(),
            directory: b"/tmp".to_vec(),
        });
        assert!(run(&mut set, directory, false).is_empty());
        let moved = vec![(files.session.clone(), PathBuf::from("/tmp"))];
        assert_eq!(run(&mut set, toggle(FILES_ENTRY), false), moved);
        assert_eq!(shown(&set), Some(files.id.clone()));
        assert!(run(&mut set, toggle(FILES_ENTRY), false).is_empty());
        assert_eq!(run(&mut set, toggle(FILES_ENTRY), true), moved);
        assert_eq!(shown(&set), Some(files.id.clone()));
        assert!(run(&mut set, toggle(FILES_ENTRY), false).is_empty());
        assert!(run(&mut set, toggle(PROJECT_ENTRY), false).is_empty());
        assert_eq!(shown(&set), Some(files.id.clone()));
    }

    #[test]
    fn reveal_refusals_preserve_topology_and_a_failed_navigation_keeps_its_pair() {
        let root = TempDir::new();
        let file = root.join("target.txt");
        let missing = root.join("missing \"quotes\"\\name");
        let quoted = format!("cannot reveal \"{}\"", missing.display());
        fs::write(&file, "target").unwrap();
        let bad = root.join(std::ffi::OsStr::from_bytes(b"bad\xff"));
        if let Err(error) = fs::create_dir(&bad) {
            assert_eq!(error.raw_os_error(), Some(libc::EILSEQ), "{error}");
        } else {
            std::os::unix::fs::symlink(&bad, root.join("link")).unwrap();
            let error =
                RevealPath::validate(&format!("{}/link/../link", root.display())).unwrap_err();
            assert!(error.contains(&format!("{bad:?}")), "{error}");
        }
        let mut set = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let reveal = |tab: Option<&str>, file: &Path| Action::RevealFiles {
            tab: tab.map(str::to_owned),
            path: file.to_str().unwrap().to_owned(),
        };
        let before = set.snapshot();
        for (action, code) in [
            (reveal(None, &missing), "invalid-path"),
            (reveal(Some("bad"), &file), "invalid-tab"),
            (reveal(Some("t999"), &file), "unknown-tab"),
        ] {
            let failure = set
                .dispatch("refusal", None, action, prepared, |_| {
                    panic!("reveal refusal performed an operation")
                })
                .unwrap_err();
            assert_eq!(failure.code, code);
            assert!(!super::failure_human(&failure).contains("\\\""));
            assert!(code != "invalid-path" || super::failure_human(&failure).contains(&quoted));
            assert_eq!(set.snapshot(), before);
        }
        let mut covered = set.clone();
        covered
            .dispatch(
                "cover",
                None,
                invoke("t1", "commands"),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let covered_before = covered.snapshot();
        let failure = covered
            .dispatch("transient", None, reveal(None, &file), prepared, |_| {
                panic!("reveal displaced a transient")
            })
            .unwrap_err();
        assert_eq!(failure.code, "unavailable");
        assert_eq!(covered.snapshot(), covered_before);

        let mut operations = Vec::new();
        let failure = set
            .dispatch("first", None, reveal(None, &file), prepared, |operation| {
                let navigation = matches!(operation, SessionOperation::RevealFiles { .. });
                operations.push(operation);
                if navigation {
                    Err("Yazi did not take the request".into())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert_eq!(failure.code, "unavailable");
        let [
            SessionOperation::Start {
                session: started, ..
            },
            SessionOperation::RevealFiles {
                session,
                fresh: true,
                ..
            },
        ] = operations.as_slice()
        else {
            panic!("unexpected operations: {operations:?}")
        };
        assert_eq!(session, started);
        let snapshot = set.snapshot();
        assert_eq!(
            snapshot.tabs[0].selected_popup,
            before.tabs[0].selected_popup
        );
        assert_eq!(snapshot.tabs[0].popups[0].session, started.id);
        let mut stopped = set.clone();
        let member = &mut stopped.workspaces[0];
        let popup = &mut member.tabs[0].popups[0];
        popup.session.endpoint.clear();
        member.recovered.stopped.insert(
            popup.id.clone(),
            crate::checkpoint::Run {
                kind: crate::checkpoint::RunKind::StartIntent,
                terminal_id: started.id.clone(),
                run_id: "saved-run".into(),
            },
        );
        let unchanged = stopped.snapshot();
        let show = Action::InvokePopup {
            tab: unchanged.active_tab.clone(),
            entry: FILES_ENTRY.into(),
            expected_instance: Some(unchanged.tabs[0].popups[0].id.clone()),
            intent: InvokeIntent::Toggle,
        };
        for (id, action) in [
            ("show-stopped", show),
            ("reveal-stopped", reveal(None, &file)),
        ] {
            let error = stopped
                .dispatch(id, None, action, prepared, |_| {
                    panic!("sent a command to stopped Files")
                })
                .unwrap_err();
            assert!(error.detail.contains("start-unconfirmed"), "{error:?}");
            assert_eq!(stopped.snapshot(), unchanged);
        }
        let mut ended = set.clone();
        ended
            .session_ended(&started.id, SessionEnd::Exited, |_| {
                panic!("reconciling the ended hidden pair should do no work")
            })
            .unwrap();
        assert_eq!(ended.snapshot().tabs, before.tabs);

        set.dispatch("again", Some("terminal-1"), reveal(None, &file), prepared, |operation| {
            assert!(matches!(operation, SessionOperation::RevealFiles { ref session, fresh: false, .. }
                if session == started));
            Ok(())
        }).unwrap();
        let after = set.snapshot();
        assert_eq!(after.active_tab, before.active_tab);
        assert_eq!(after.tabs[0].directory, before.tabs[0].directory);
        assert_eq!(after.tabs[0].popups, snapshot.tabs[0].popups);
        assert_eq!(
            after.tabs[0].selected_popup.as_ref(),
            Some(&after.tabs[0].popups[0].id)
        );
    }

    /// The drift check: an observed start was classified Run, a stop Close,
    /// and any change to a workspace's tabs, panes, popups or selection, or
    /// to which workspace is shown, Arrange.
    fn assert_classified(
        before: &WorkspaceSet,
        after: &WorkspaceSet,
        mut observed: Effects,
        expected: crate::admission::Required,
        what: &str,
    ) {
        use crate::admission::Effect::{Arrange, Close, Run};
        if before.workspaces != after.workspaces
            || before.shown != after.shown
            || before.input_locked != after.input_locked
        {
            observed = observed.with(Arrange);
        }
        for effect in [Run, Close, Arrange, crate::admission::Effect::Send] {
            assert!(
                !observed.contains(effect) || expected.effects.contains(effect),
                "{what} did {effect:?} unclassified"
            );
        }
    }

    /// EON-C10 Control authority: every action, in each state that adds an
    /// effect, requires exactly the effects of design §4 (Close = may stop a
    /// terminal, Run = may start a process, Arrange = changes layout or
    /// selection, which every start or stop also does). The drift check
    /// applies each workspace-owned action and `eon edit`'s three routes, and
    /// asserts that every observed start, stop and change of layout or
    /// selection was classified, so a new effect path the classifier misses
    /// fails here.
    #[test]
    fn required_effects_classify_every_action_in_each_triggering_state() {
        use crate::admission::{Effect::*, Effects, Required};
        let effects = |list: &[crate::admission::Effect]| {
            list.iter()
                .fold(Effects::NONE, |effects, effect| effects.with(*effect))
        };
        let new = |list: &[crate::admission::Effect]| Required::new(effects(list));
        let governed = |list: &[crate::admission::Effect]| Required::governed(effects(list));
        let mut picker_catalog = catalog();
        let mut picker = picker_catalog
            .entries
            .iter()
            .find(|entry| entry.id == "agent")
            .unwrap()
            .clone();
        picker.id = "workspaces".into();
        picker.command = PopupCommand::Argv(vec![WORKSPACE_PICKER.into()]);
        picker_catalog.entries.push(picker.clone());
        // The built-in Editor popup, kept alive as Eon's is.
        let mut editor = picker;
        editor.id = "editor".into();
        editor.command = PopupCommand::Editor;
        editor.keep_alive = true;
        picker_catalog.entries.push(editor);

        // States. Workspace 0 is shown; workspace 1 holds the routed caller.
        let base = || {
            let mut set = two_workspace_set(|_| Ok(()));
            for workspace in &mut set.workspaces {
                workspace.catalog = picker_catalog.clone();
            }
            set
        };
        let tab = |set: &WorkspaceSet| set.workspaces[0].tabs[0].id.clone();
        let pane = |set: &WorkspaceSet| set.workspaces[0].tabs[0].columns[0].panes[0].id.clone();
        let with = |entry: &str| {
            let mut set = base();
            set.dispatch(
                "show",
                None,
                invoke(&tab(&set), entry),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            set
        };
        let plain = base();
        let transient = with("commands");
        let keep_alive = with("agent");
        let pair = with(FILES_ENTRY);
        let mut hidden_pair = with(FILES_ENTRY);
        let files = Action::InvokePopup {
            tab: tab(&hidden_pair),
            entry: FILES_ENTRY.into(),
            expected_instance: hidden_pair.workspaces[0].tabs[0].selected_popup.clone(),
            intent: InvokeIntent::Toggle,
        };
        hidden_pair
            .dispatch("hide", None, files.clone(), prepared, |_| Ok(()))
            .unwrap();
        let picker = with("workspaces");
        let scrollback = with("scrollback");
        let scrollback_popup = scrollback.workspaces[0].tabs[0].popups[0].id.clone();
        let mut pending = base();
        pending
            .dispatch(
                "tab",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let pending_tab = pending.workspaces[0].tabs[1].id.clone();
        let pending_pair = pending.workspaces[0].tabs[1].popups[0].id.clone();
        // Git launched at `/`, hidden, then the tab moves to `/tmp`.
        let mut retarget = with("git");
        let retarget_tab = tab(&retarget);
        let git = retarget.workspaces[0].tabs[0].popups[0].id.clone();
        retarget
            .dispatch(
                "hide",
                None,
                Action::InvokePopup {
                    tab: retarget_tab.clone(),
                    entry: "git".into(),
                    expected_instance: Some(git),
                    intent: InvokeIntent::Toggle,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        retarget
            .dispatch(
                "move",
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: retarget_tab.clone(),
                    directory: b"/tmp".to_vec(),
                }),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        // A caller in workspace 1, whose active tab shows no popup.
        let caller = plain.workspaces[1].tabs[0].columns[0].panes[0]
            .session
            .id
            .clone();

        let t = tab(&plain);
        let p = pane(&plain);
        let focus = |id: &str| Action::Workspace(WorkspaceAction::FocusId(id.into()));
        let toggle = |tab: &str, entry: &str| invoke(tab, entry);
        let dismiss = |tab: &str, instance: &str| {
            Action::DismissPopup(PopupTarget {
                tab: tab.into(),
                instance: instance.into(),
            })
        };
        let shown = |set: &WorkspaceSet| {
            set.workspaces[0].tabs[0]
                .selected_popup
                .clone()
                .expect("a popup is shown")
        };
        let down = Action::Workspace(WorkspaceAction::Focus(Direction::Down));
        let edit = || Action::Edit {
            file: b"/tmp/f".to_vec(),
        };
        let reveal = || Action::RevealFiles {
            tab: Some(t.clone()),
            path: "/tmp".into(),
        };
        // The shown workspace's first pane, as `eon edit` names its caller.
        let local = plain.workspaces[0].tabs[0].columns[0].panes[0]
            .session
            .id
            .clone();
        let ghost = Some("terminal-999");
        // (state, caller, action, required, apply through the workspace owner)
        let cases: Vec<(&WorkspaceSet, Option<&str>, Action, Required, bool)> = vec![
            (&plain, None, reveal(), new(&[Run, Arrange]), true),
            (&pair, None, reveal(), new(&[Run, Arrange, Send]), true),
            (&plain, None, inspect(), new(&[Inspect]), true),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::InspectWorkspace {
                    workspace: WorkspaceTarget::Name("1".into()),
                }),
                new(&[Inspect]),
                true,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::InspectRuntime),
                new(&[Inspect]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::InspectPresentation),
                new(&[Inspect]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::Present { workspace: true }),
                new(&[Lifecycle]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::ReloadPresentation {
                    venus: "/nix/store/venus".into(),
                    eonw: 47,
                    orbs: 1,
                    orbf: 1,
                }),
                new(&[Lifecycle]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                new(&[Run, Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: true,
                }),
                new(&[Run, Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::SwitchWorkspace {
                    workspace: WorkspaceTarget::Name("2".into()),
                }),
                new(&[Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::RenameWorkspace {
                    workspace: None,
                    name: "x".into(),
                }),
                new(&[Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::CloseWorkspace {
                    workspace: WorkspaceTarget::Name("2".into()),
                }),
                new(&[Close, Arrange]),
                false,
            ),
            // Focusing a pane dismisses its tab's popup.
            (&plain, None, focus(&p), new(&[Arrange]), true),
            (&transient, None, focus(&p), new(&[Arrange, Close]), true),
            (&keep_alive, None, focus(&p), new(&[Arrange]), true),
            (&plain, None, focus(&t), new(&[Arrange]), true),
            (
                &scrollback,
                None,
                focus(&scrollback_popup),
                governed(&[Arrange, Read]),
                true,
            ),
            (&transient, ghost, focus(&p), new(&[Arrange]), false),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::Focus(Direction::Left)),
                new(&[Arrange]),
                true,
            ),
            (&plain, None, down.clone(), new(&[Arrange]), true),
            (&transient, None, down.clone(), new(&[Arrange, Close]), true),
            (&keep_alive, None, down.clone(), new(&[Arrange]), true),
            // The caller's workspace shows no popup.
            (
                &transient,
                Some(&caller),
                down.clone(),
                new(&[Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::Move(Direction::Right)),
                new(&[Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::CloseTab { tab: t.clone() }),
                new(&[Close, Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: t.clone(),
                    directory: b"/tmp".to_vec(),
                }),
                new(&[Arrange, Run]),
                true,
            ),
            (
                &pending,
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: pending_tab.clone(),
                    directory: b"/tmp".to_vec(),
                }),
                new(&[Arrange, Run]),
                true,
            ),
            // Every intent may start an entry.
            (
                &plain,
                None,
                toggle(&t, "commands"),
                new(&[Run, Arrange]),
                true,
            ),
            (
                &transient,
                None,
                toggle(&t, "commands"),
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &transient,
                None,
                toggle(&t, "agent"),
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &keep_alive,
                None,
                toggle(&t, "agent"),
                new(&[Run, Arrange]),
                true,
            ),
            (
                &keep_alive,
                None,
                toggle(&t, "commands"),
                new(&[Run, Arrange]),
                true,
            ),
            (
                &retarget,
                None,
                toggle(&retarget_tab, "git"),
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &pending,
                None,
                toggle(&pending_tab, FILES_ENTRY),
                new(&[Run, Arrange, Close, Send]),
                true,
            ),
            // A live pair takes Runtime's own key; so does a shown picker.
            (
                &pair,
                None,
                toggle(&t, FILES_ENTRY),
                new(&[Run, Arrange, Send]),
                true,
            ),
            (
                &pair,
                None,
                toggle(&t, PROJECT_ENTRY),
                new(&[Run, Arrange, Send]),
                true,
            ),
            // Showing a hidden Files moves it with Eon's own `cd`.
            (&hidden_pair, None, files, new(&[Run, Arrange, Send]), true),
            (
                &picker,
                None,
                toggle(&t, "workspaces"),
                new(&[Run, Arrange, Send]),
                true,
            ),
            (
                &plain,
                None,
                toggle(&t, "scrollback"),
                governed(&[Run, Arrange, Read]),
                true,
            ),
            (
                &transient,
                ghost,
                toggle(&t, "scrollback"),
                new(&[Run, Arrange]),
                false,
            ),
            (
                &keep_alive,
                None,
                dismiss(&t, &shown(&keep_alive)),
                new(&[Arrange]),
                true,
            ),
            (
                &transient,
                None,
                dismiss(&t, &shown(&transient)),
                new(&[Arrange, Close]),
                true,
            ),
            (
                &pending,
                None,
                dismiss(&pending_tab, &pending_pair),
                new(&[Arrange, Close, Run]),
                true,
            ),
            (
                &plain,
                None,
                Action::CreateColumn,
                new(&[Run, Arrange]),
                true,
            ),
            (
                &transient,
                None,
                Action::CreateColumn,
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &plain,
                None,
                Action::ClosePane { pane: p.clone() },
                new(&[Close, Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::CloseColumn {
                    pane: p.clone(),
                    consent: None,
                },
                new(&[Close, Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::RenamePane {
                    pane: p.clone(),
                    name: Some("n".into()),
                    tag: None,
                },
                new(&[Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::MovePaneSideways(Side::Right),
                new(&[Arrange]),
                true,
            ),
            (&plain, Some(&local), edit(), new(&[Run, Arrange]), false),
            (
                &transient,
                Some(&local),
                edit(),
                new(&[Run, Arrange, Close]),
                false,
            ),
            (&plain, None, new_pane(true), new(&[Run, Arrange]), true),
            (
                &transient,
                None,
                new_pane(true),
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &transient,
                None,
                new_pane(false),
                new(&[Run, Arrange]),
                true,
            ),
            (
                &transient,
                None,
                pane_in(&t, true),
                new(&[Run, Arrange, Close]),
                true,
            ),
            (
                &transient,
                None,
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
                new(&[Run, Arrange]),
                true,
            ),
            (&plain, None, Action::ToggleSidebar, new(&[Arrange]), true),
            (
                &plain,
                None,
                Action::InputLock(InputLock::Toggle),
                new(&[Arrange]),
                true,
            ),
            (
                &plain,
                None,
                Action::SetSidebar { open: true },
                new(&[Arrange]),
                true,
            ),
            (
                &transient,
                None,
                Action::FocusAttention {
                    tab: t.clone(),
                    target: p.clone(),
                },
                new(&[Arrange]),
                true,
            ),
            (&plain, None, Action::NextAttention, new(&[Arrange]), false),
            (
                &plain,
                None,
                Action::PreviousAttention,
                new(&[Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::ReadTerminal { target: p.clone() },
                governed(&[Read]),
                false,
            ),
            (
                &plain,
                None,
                Action::ReadTerminalHistory { target: p.clone() },
                governed(&[Read]),
                false,
            ),
            (
                &keep_alive,
                None,
                Action::EditTerminalHistory { target: p.clone() },
                governed(&[Read, Run, Arrange]),
                false,
            ),
            (
                &plain,
                None,
                Action::SendTerminal {
                    target: eon_workspace_protocol::v53::SendTarget::Id(p.clone()),
                    input: eon_workspace_protocol::v53::TerminalInput::Enter,
                    force: false,
                },
                governed(&[Send]),
                false,
            ),
            (
                &plain,
                None,
                Action::Subscribe {
                    filter: Default::default(),
                    after: None,
                },
                new(&[Inspect]),
                false,
            ),
        ];

        let mut covered = [false; 38];
        for (state, caller, action, expected, apply) in &cases {
            covered[action_index(action)] = true;
            assert_eq!(
                required_effects(action, Some((state, *caller))),
                *expected,
                "{action:?} from {caller:?}"
            );
            if !apply {
                continue;
            }
            let mut set = (*state).clone();
            let mut observed = Effects::NONE;
            let _ = set.dispatch("drift", *caller, action.clone(), prepared, |operation| {
                record(&mut observed, &operation);
                Ok(())
            });
            assert_classified(state, &set, observed, *expected, &format!("{action:?}"));
        }

        // `eon edit`'s three routes, each from a plain tab, a transient popup
        // and a keep-alive one; reuse also with a transient over the Editor.
        let editor = |set: &WorkspaceSet| {
            let mut set = set.clone();
            set.dispatch(
                "editor",
                None,
                invoke(&tab(&set), "editor"),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            set
        };
        let editor_shown = editor(&plain);
        let mut editor_covered = editor_shown.clone();
        editor_covered
            .dispatch(
                "cover",
                None,
                invoke(&tab(&editor_covered), "commands"),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        type Route = fn() -> crate::editor::EditCommand;
        let routes: [(&str, Route); 3] = [
            ("pane", || {
                crate::editor::EditCommand::Pane(PreparedCommand {
                    argv: vec!["editor".into()],
                    listener: None,
                })
            }),
            ("popup", || {
                crate::editor::EditCommand::Popup(PreparedCommand {
                    argv: vec!["editor".into()],
                    listener: None,
                })
            }),
            ("reuse", || {
                crate::editor::EditCommand::Reuse(crate::editor::ListenerKind::Helix)
            }),
        ];
        let mut applied = 0;
        for state in [
            &plain,
            &transient,
            &keep_alive,
            &editor_shown,
            &editor_covered,
        ] {
            let expected = required_effects(&edit(), Some((state, Some(&local))));
            for (route, command) in routes {
                let mut set = state.clone();
                let mut observed = Effects::NONE;
                let mut reused = false;
                let mut rec = |op| {
                    record(&mut observed, &op);
                    Ok(())
                };
                let result = set
                    .edit(
                        "drift",
                        Some(&local),
                        b"/tmp/f".to_vec(),
                        |_, _, _, _| Ok(command()),
                        &mut rec,
                    )
                    .and_then(|reuse| match reuse {
                        Some(reuse) => {
                            reused = true;
                            assert_eq!(
                                plain
                                    .clone()
                                    .finish_edit_reuse(&reuse, |_| panic!())
                                    .unwrap_err()
                                    .code,
                                "editor-unavailable"
                            );
                            set.finish_edit_reuse(&reuse, &mut rec)
                        }
                        None => Ok(()),
                    });
                applied += usize::from(result.is_ok());
                // Opening a file in Eon's own running Editor is the same act
                // as starting one on it (ledger, Opus nit 3).
                assert!(
                    !reused || expected.effects.contains(Run),
                    "{route} reused the Editor unclassified"
                );
                assert_classified(state, &set, observed, expected, route);
            }
        }
        assert!(applied >= 7, "the edit routes ran: {applied}");
        assert_eq!(covered, [true; 38], "every action has a case");
        // Without a workspace owner or a routable caller, only the
        // unconditional effects apply.
        assert_eq!(
            required_effects(&down, None),
            new(&[Arrange]),
            "eonbase has no state effects"
        );
        assert_eq!(crate::admission::STOP, new(&[Lifecycle]));
    }

    #[test]
    fn popup_focus_selects_hidden_git_without_changing_columns() {
        let mut set = two_workspace_set(|_| Ok(()));
        set.dispatch("git", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        let git = set.workspaces[0].tabs[0].popups.last().unwrap().clone();
        set.dispatch("cover-git", None, invoke("t1", "agent"), prepared, |_| {
            Ok(())
        })
        .unwrap();
        assert_ne!(
            set.workspaces[0].tabs[0].selected_popup.as_ref(),
            Some(&git.id)
        );
        set.dispatch(
            "other-tab",
            None,
            Action::LaunchTab {
                directory: b"/".to_vec(),
                argv: Vec::new(),
                focus: true,
            },
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let before = set.workspaces[0].tabs[0].clone();
        set.dispatch(
            "focus-git",
            None,
            Action::Workspace(WorkspaceAction::FocusId(git.id.clone())),
            |_, _| panic!("focus prepares"),
            |_| panic!("focus operates"),
        )
        .unwrap();
        let tab = &set.workspaces[0].tabs[0];
        assert_eq!(set.workspaces[0].active, 0);
        assert_eq!(tab.selected_popup.as_ref(), Some(&git.id));
        assert_eq!(tab.covered_popup, None);
        assert_eq!(tab.columns, before.columns);
        assert_eq!(tab.selected_column, before.selected_column);
        assert_eq!(tab.popups, before.popups);
    }

    #[test]
    fn popup_focus_is_exact_and_never_runs_lifecycle_or_input() {
        for entry in ["git", FILES_ENTRY, "commands", "scrollback"] {
            let mut set = two_workspace_set(|_| Ok(()));
            set.dispatch("cover", None, invoke("t1", "agent"), prepared, |_| Ok(()))
                .unwrap();
            set.dispatch("popup", None, invoke("t1", entry), prepared, |_| Ok(()))
                .unwrap();
            let popup = set.workspaces[0].tabs[0].popups.last().unwrap().clone();
            if entry == "git" {
                set.workspaces[0].tabs[0].directory = "/tmp".into();
            }
            set.dispatch(
                "tab",
                None,
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            let before = set.clone();
            let focus = Action::Workspace(WorkspaceAction::FocusId(popup.id.clone()));
            set.dispatch(
                "focus",
                None,
                focus.clone(),
                |_, _| panic!("focus prepares"),
                |_| panic!("focus operates"),
            )
            .unwrap();
            let mut expected = before.workspaces.clone();
            expected[0].active = 0;
            assert_eq!(set.workspaces, expected, "{entry}");
            assert_eq!(set.shown, before.shown);
            let selected = set.workspaces.clone();
            set.dispatch(
                "same",
                None,
                focus,
                |_, _| panic!("same focus prepares"),
                |_| panic!("same focus operates"),
            )
            .unwrap();
            assert_eq!(
                set.workspaces, selected,
                "same-selected {entry} preserves covered link"
            );
            assert_eq!(set.workspaces[0].tabs[0].popups.last(), Some(&popup));
        }
    }

    #[test]
    fn popup_focus_refuses_foreign_ended_and_transient_targets_before_selection() {
        let mut set = two_workspace_set(|_| Ok(()));
        let foreign_caller = set.workspaces[1].tabs[0]
            .panes()
            .next()
            .unwrap()
            .session
            .id
            .clone();
        set.dispatch("git", None, invoke("t1", "git"), prepared, |_| Ok(()))
            .unwrap();
        let popup = set.workspaces[0].tabs[0].popups.last().unwrap().clone();
        let focus = Action::Workspace(WorkspaceAction::FocusId(popup.id.clone()));
        for (case, caller, action) in [
            ("foreign", Some(foreign_caller.as_str()), focus.clone()),
            (
                "missing",
                None,
                Action::Workspace(WorkspaceAction::FocusId("u999".into())),
            ),
        ] {
            let before = set.clone();
            let failure = set
                .dispatch(case, caller, action, prepared, |_| {
                    panic!("missing focus operates")
                })
                .unwrap_err();
            assert_eq!(failure.code, "unknown-id", "{case}");
            assert!(failure.detail.contains("tab, pane or popup identity"));
            assert_eq!(set, before);
        }
        set.dispatch(
            "transient",
            None,
            invoke("t1", "commands"),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch(
            "tab",
            None,
            Action::LaunchTab {
                directory: b"/".to_vec(),
                argv: Vec::new(),
                focus: true,
            },
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let before = set.clone();
        assert_eq!(
            set.dispatch("covered", None, focus.clone(), prepared, |_| panic!(
                "covered focus operates"
            ))
            .unwrap_err()
            .code,
            "unavailable"
        );
        assert_eq!(set, before);
        // Attention still selects the tab while leaving its transient shown.
        set.dispatch(
            "attention",
            None,
            Action::FocusAttention {
                tab: "t1".into(),
                target: popup.id.clone(),
            },
            prepared,
            |_| panic!("attention operates"),
        )
        .unwrap();
        assert_eq!(set.workspaces[0].active, 0);
        assert_eq!(set.workspaces[0].tabs[0], before.workspaces[0].tabs[0]);
        set.session_ended(&popup.session.id, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let before = set.clone();
        assert_eq!(
            set.dispatch("ended", None, focus, prepared, |_| panic!(
                "ended focus operates"
            ))
            .unwrap_err()
            .code,
            "unknown-id"
        );
        assert_eq!(set, before);
    }

    pub(crate) fn catalog() -> PopupCatalog {
        PopupCatalog {
            input_lock: crate::fixtures::input_lock(),
            released_shortcuts: Default::default(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![
                PopupDefinition {
                    id: "project".into(),
                    label: "Project".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: ALT,
                        key: "KeyZ".into(),
                    }),
                    command: PopupCommand::Argv(Vec::new()),
                    keep_alive: false,
                },
                PopupDefinition {
                    id: "agent".into(),
                    label: "Agent".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: ALT,
                        key: "KeyA".into(),
                    }),
                    command: PopupCommand::Argv(vec!["agent".into()]),
                    keep_alive: true,
                },
                PopupDefinition {
                    id: "git".into(),
                    label: "Git".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: ALT,
                        key: "KeyG".into(),
                    }),
                    command: PopupCommand::Argv(vec!["git".into()]),
                    keep_alive: true,
                },
                PopupDefinition {
                    id: "files".into(),
                    label: "Files".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: ALT,
                        key: "KeyY".into(),
                    }),
                    command: PopupCommand::Argv(vec!["files".into()]),
                    keep_alive: true,
                },
                PopupDefinition {
                    id: "commands".into(),
                    label: "Commands".into(),
                    shortcut: PopupKey::Unbound,
                    command: PopupCommand::Argv(vec!["commands".into()]),
                    keep_alive: false,
                },
                PopupDefinition {
                    id: "scrollback".into(),
                    label: "Scrollback".into(),
                    shortcut: PopupKey::Unbound,
                    command: PopupCommand::Scrollback,
                    keep_alive: false,
                },
            ],
        }
    }

    pub(crate) fn prepared(command: &PopupCommand, _: &Path) -> Result<PreparedCommand, String> {
        let argv = match command {
            PopupCommand::Argv(argv) => argv.clone(),
            PopupCommand::Editor => vec!["editor".into()],
            PopupCommand::Edit(file) => vec!["editor".into(), file.clone()],
            PopupCommand::Scrollback => vec!["snapshot-editor".into()],
            PopupCommand::AgentAuto => unreachable!(),
        };
        Ok(PreparedCommand {
            argv,
            listener: None,
        })
    }

    /// Scrollback snapshots what its active tab shows, its shown popup else
    /// its selected pane, opens as a transient over it, and its key again
    /// hides it; a tab showing no terminal, a hidden tab and a live
    /// Scrollback name no source (EON-C10).
    #[test]
    fn scrollback_snapshots_the_shown_terminal_and_covers_it_as_a_transient() {
        let mut set = two_workspace_set(|_| Ok(()));
        let request = |set: &mut WorkspaceSet, id: &str, action: Action| {
            set.dispatch(id, None, action, prepared, |_| Ok(()))
                .unwrap();
            set.snapshot().tabs.remove(0)
        };
        let tab = set.snapshot().tabs.remove(0);
        let pane = tab.selected_pane.clone().unwrap();
        let session = |set: &WorkspaceSet, id: &str| {
            let tab = set.snapshot().tabs.remove(0);
            tab.panes()
                .find(|pane| pane.id == id)
                .map(|pane| pane.session.clone())
                .or_else(|| {
                    tab.popups
                        .iter()
                        .find(|popup| popup.id == id)
                        .map(|popup| popup.session.clone())
                })
                .unwrap()
        };
        assert_eq!(
            set.scrollback_source(None, "t1", "scrollback", InvokeIntent::Toggle),
            Some((pane.clone(), session(&set, &pane)))
        );
        assert_eq!(
            set.scrollback_source(None, "t1", "commands", InvokeIntent::Toggle),
            None
        );

        // Over Git, it snapshots Git and shows Git again when it ends.
        let git = request(&mut set, "git", invoke("t1", "git")).popups[0]
            .id
            .clone();
        assert_eq!(
            set.scrollback_source(None, "t1", "scrollback", InvokeIntent::Toggle),
            Some((git.clone(), session(&set, &git)))
        );
        let tab = request(&mut set, "scrollback", invoke("t1", "scrollback"));
        let scrollback = tab.popups.last().unwrap().clone();
        assert_eq!(
            (scrollback.entry.as_str(), tab.selected_popup.as_ref()),
            ("scrollback", Some(&scrollback.id))
        );
        // A live Scrollback is no source: its key again hides it.
        assert_eq!(
            set.scrollback_source(None, "t1", "scrollback", InvokeIntent::Toggle),
            None
        );
        let toggle = |entry: &str, instance: &str| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: Some(instance.into()),
            intent: InvokeIntent::Toggle,
        };
        let tab = request(&mut set, "hide", toggle("scrollback", &scrollback.id));
        assert_eq!(tab.selected_popup.as_ref(), Some(&git));
        assert!(tab.popups.iter().all(|popup| popup.entry != "scrollback"));

        // Over a pane, its end shows the pane.
        request(&mut set, "hide-git", toggle("git", &git));
        let tab = request(&mut set, "over-pane", invoke("t1", "scrollback"));
        let ended = tab.popups.last().unwrap().session.clone();
        set.session_ended(&ended, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let tab = set.snapshot().tabs.remove(0);
        assert_eq!((tab.selected_popup, tab.selected_pane), (None, Some(pane)));

        // A hidden tab names none, nor does a pending one.
        request(
            &mut set,
            "new-tab",
            Action::Workspace(WorkspaceAction::CreateTab),
        );
        let snapshot = set.snapshot();
        assert_ne!(snapshot.active_tab, "t1");
        assert_eq!(
            set.scrollback_source(None, "t1", "scrollback", InvokeIntent::Toggle),
            None
        );
        assert_eq!(
            set.scrollback_source(
                None,
                &snapshot.active_tab,
                "scrollback",
                InvokeIntent::Toggle
            ),
            None
        );
    }

    #[test]
    fn create_column_in_a_popup_only_tab_never_overfills_a_neighbor() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        let transient = |tab: &str| Action::InvokePopup {
            tab: tab.into(),
            entry: "commands".into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        };
        for id in ["c1", "c2", "c3"] {
            workspace
                .dispatch(id, None, Action::CreateColumn, prepared, ok)
                .unwrap();
        }
        workspace
            .dispatch(
                "t2",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                ok,
            )
            .unwrap();
        let pair = workspace.snapshot().tabs[1].popups[0].session.clone();
        workspace
            .session_ended(&pair, SessionEnd::Exited, ok)
            .unwrap();
        workspace
            .dispatch("open", None, transient("t2"), prepared, ok)
            .unwrap();
        let pane = workspace.snapshot().tabs[1].columns[0].panes[0]
            .session
            .clone();
        workspace
            .session_ended(&pane, SessionEnd::Exited, ok)
            .unwrap();
        let tab = &workspace.snapshot().tabs[1];
        assert!(tab.columns.is_empty() && tab.selected_popup.is_some());

        workspace
            .dispatch("c4", None, Action::CreateColumn, prepared, ok)
            .unwrap();
        let after = workspace.snapshot();
        assert_eq!(after.tabs.len(), 1);
        assert_eq!(after.tabs[0].columns.len(), MAX_COLUMNS);
        eon_workspace_protocol::v53::encode_response(
            &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(after)),
        )
        .unwrap();
    }

    #[test]
    fn a_transient_popup_caller_never_removes_its_paneless_tab() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        workspace
            .dispatch(
                "t2",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                ok,
            )
            .unwrap();
        let pair = workspace.snapshot().tabs[1].popups[0].session.clone();
        workspace
            .session_ended(&pair, SessionEnd::Exited, ok)
            .unwrap();
        let transient = Action::InvokePopup {
            tab: "t2".into(),
            entry: "commands".into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        };
        workspace
            .dispatch("open", None, transient, prepared, ok)
            .unwrap();
        let pane = workspace.snapshot().tabs[1].columns[0].panes[0]
            .session
            .clone();
        workspace
            .session_ended(&pane, SessionEnd::Exited, ok)
            .unwrap();
        workspace
            .dispatch(
                "away",
                None,
                Action::Workspace(WorkspaceAction::FocusId("t1".into())),
                prepared,
                ok,
            )
            .unwrap();
        let caller = workspace.snapshot().tabs[1].popups[0].session.clone();

        // Its own pane create would stop the tab's last terminal, and a tab
        // without panes has nothing to move: both change nothing.
        let before = workspace.snapshot();
        for action in [
            new_pane(true),
            Action::Workspace(WorkspaceAction::Move(Direction::Down)),
        ] {
            let failure = workspace
                .dispatch("refused", Some(&caller), action, prepared, ok)
                .unwrap_err();
            assert_eq!(failure.code, "unavailable");
            assert_eq!(workspace.snapshot(), before);
        }
        // Naming t2 from t1 or from no terminal never lets the pane fall to
        // another tab when the dismissal would close t2.
        let t1 = workspace.snapshot().tabs[0].columns[0].panes[0]
            .session
            .clone();
        for caller in [None, Some(t1.as_str())] {
            let failure = workspace
                .dispatch("named", caller, pane_in("t2", true), prepared, ok)
                .unwrap_err();
            assert_eq!(failure.code, "unavailable", "{caller:?}");
            assert_eq!(workspace.snapshot(), before);
        }
        // Unfocused, the named paneless t2 gains its only, selected pane
        // under its still-shown popup, and t1 stays active and unchanged.
        let mut named = workspace.clone();
        named
            .dispatch("named-unfocused", None, pane_in("t2", false), prepared, ok)
            .unwrap();
        let snapshot = named.snapshot();
        let tab = &snapshot.tabs[1];
        assert_eq!(tab.panes().count(), 1);
        assert_eq!(
            tab.selected_pane,
            tab.columns[0].panes.first().map(|pane| pane.id.clone())
        );
        assert_eq!(tab.selected_popup, before.tabs[1].selected_popup);
        assert_eq!(snapshot.active_tab, "t1");
        assert_eq!(snapshot.tabs[0], before.tabs[0]);

        // An unfocused pane dismisses nothing, so it becomes the tab's first,
        // selected pane under its still-shown popup.
        workspace
            .dispatch("unfocused", Some(&caller), new_pane(false), prepared, ok)
            .unwrap();
        let snapshot = workspace.snapshot();
        let tab = &snapshot.tabs[1];
        assert_eq!(tab.panes().count(), 1);
        assert_eq!(
            tab.selected_pane,
            tab.columns[0].panes.first().map(|pane| pane.id.clone())
        );
        assert_eq!(tab.selected_popup, before.tabs[1].selected_popup);
        assert_eq!(snapshot.active_tab, "t1");
    }

    /// `pane create --tab` (EON-C10): the pane goes to the named tab of this
    /// session, in the caller's column only when the caller is a pane there,
    /// and the active tab and every other tab stay as they were.
    #[test]
    fn an_explicit_tab_takes_the_pane_and_keeps_every_other_selection() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let mut request = |id: &str, caller: Option<&str>, action| {
            workspace.dispatch(id, caller, action, prepared, |_| Ok(()))?;
            Ok::<_, Failure>(workspace.snapshot())
        };
        // t1: the caller p1 in column 0, column 1 (p2) selected. t2: p3 in
        // column 0, column 1 (p4) selected under a shown keep-alive popup.
        request("c1", None, Action::CreateColumn).unwrap();
        let launch = Action::LaunchTab {
            directory: b"/".to_vec(),
            argv: Vec::new(),
            focus: true,
        };
        request("t2", None, launch).unwrap();
        request("c2", None, Action::CreateColumn).unwrap();
        let show = Action::InvokePopup {
            tab: "t2".into(),
            entry: "agent".into(),
            expected_instance: None,
            intent: InvokeIntent::Show,
        };
        request("u", None, show).unwrap();
        let away = Action::Workspace(WorkspaceAction::FocusId("t1".into()));
        let before = request("away", None, away).unwrap();
        assert_eq!(before.active_tab, "t1");
        assert_eq!(before.tabs[0].selected_pane.as_deref(), Some("p2"));
        assert_eq!(before.tabs[1].selected_pane.as_deref(), Some("p4"));
        let popup = before.tabs[1].selected_popup.clone();
        assert!(popup.is_some());
        let ids = |tab: &eon_workspace_protocol::v53::Tab, column: usize| {
            tab.columns[column]
                .panes
                .iter()
                .map(|pane| pane.id.clone())
                .collect::<Vec<_>>()
        };

        // Unfocused from t1's unselected p1: t2's selected column gains the
        // pane collapsed; t2's selection and popup and all of t1 stay.
        let after = request("p5", Some("terminal-1"), pane_in("t2", false)).unwrap();
        assert_eq!(after.active_tab, "t1");
        assert_eq!(after.tabs[0], before.tabs[0]);
        assert_eq!(ids(&after.tabs[1], 1), ["p4", "p5"]);
        assert_eq!(after.tabs[1].selected_pane.as_deref(), Some("p4"));
        assert_eq!(after.tabs[1].selected_popup, popup);

        // Focused: p6 becomes t2's selected pane and t2's popup is dismissed;
        // t1, including the caller's unselected column, stays as it was.
        let after = request("p6", Some("terminal-1"), pane_in("t2", true)).unwrap();
        assert_eq!(after.active_tab, "t1");
        assert_eq!(after.tabs[0], before.tabs[0]);
        assert_eq!(ids(&after.tabs[1], 1), ["p4", "p5", "p6"]);
        assert_eq!(after.tabs[1].selected_pane.as_deref(), Some("p6"));
        assert_eq!(after.tabs[1].selected_popup, None);

        // A caller that is a pane of the named tab keeps its own column.
        let p3 = after.tabs[1].columns[0].panes[0].session.clone();
        let after = request("p7", Some(&p3), pane_in("t2", false)).unwrap();
        assert_eq!(ids(&after.tabs[1], 0), ["p3", "p7"]);
        assert_eq!(after.tabs[1].selected_pane.as_deref(), Some("p6"));
        assert_eq!(after.active_tab, "t1");

        // Refusals change nothing: an unknown tab, an unknown caller, a
        // command without a calling terminal, and a pending tab.
        let command = Action::CreatePane {
            tab: Some("t2".into()),
            argv: vec![b"claude".to_vec()],
            focus: true,
        };
        for (index, (caller, action, code)) in [
            (Some("terminal-1"), pane_in("t99", true), "unknown-tab"),
            (None, pane_in("t99", false), "unknown-tab"),
            (Some("terminal-9"), pane_in("t2", true), "unknown-caller"),
            (None, command, "caller-required"),
        ]
        .into_iter()
        .enumerate()
        {
            let failure = request(&format!("refused-{index}"), caller, action).unwrap_err();
            assert_eq!(failure.code, code);
            assert_eq!(
                request(&format!("same-{index}"), None, inspect()).unwrap(),
                after
            );
        }
        request("t3", None, Action::Workspace(WorkspaceAction::CreateTab)).unwrap();
        let pending = request("before-pending", None, inspect()).unwrap();
        let failure = request("pending", Some("terminal-1"), pane_in("t3", true)).unwrap_err();
        assert_eq!(failure.code, "choose-directory-first");
        assert_eq!(request("after-pending", None, inspect()).unwrap(), pending);
    }

    #[test]
    fn a_named_pane_cannot_dismiss_the_sole_tabs_last_transient() {
        let ok = |_| Ok(());
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let transient = Action::InvokePopup {
            tab: "t1".into(),
            entry: "commands".into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        };
        workspace
            .dispatch("open", None, transient, prepared, ok)
            .unwrap();
        workspace
            .session_ended("terminal-1", SessionEnd::Exited, ok)
            .unwrap();
        let before = workspace.snapshot();
        assert_eq!(before.tabs.len(), 1);
        assert_eq!(before.tabs[0].panes().count(), 0);
        assert!(before.tabs[0].selected_popup.is_some());
        assert_eq!(
            workspace
                .dispatch("named", None, pane_in("t1", true), prepared, |_| panic!(
                    "refusal changes nothing"
                ))
                .unwrap_err()
                .code,
            "unavailable"
        );
        assert_eq!(workspace.snapshot(), before);
        workspace
            .dispatch("unfocused", None, pane_in("t1", false), prepared, ok)
            .unwrap();
        let after = workspace.snapshot();
        assert_eq!(after.tabs.len(), 1);
        assert_eq!(after.tabs[0].id, "t1");
        assert_eq!(after.tabs[0].panes().count(), 1);
        assert_eq!(after.tabs[0].selected_popup, before.tabs[0].selected_popup);
    }

    #[test]
    fn unfocused_panes_keep_the_selection_and_the_shown_popup() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let mut request = |id: &str, caller: Option<&str>, action| {
            workspace
                .dispatch(id, caller, action, prepared, |_| Ok(()))
                .unwrap();
            workspace.snapshot()
        };
        let command = |focus| Action::CreatePane {
            tab: None,
            argv: vec![b"claude".to_vec()],
            focus,
        };
        request("p2", None, new_pane(true));

        // From the unselected p1, the pane joins the column collapsed.
        let snapshot = request("p3", Some("terminal-1"), command(false));
        let tab = &snapshot.tabs[0];
        let panes = tab.panes().map(|pane| pane.id.as_str()).collect::<Vec<_>>();
        assert_eq!(panes, ["p1", "p2", "p3"]);
        assert_eq!(tab.selected_pane.as_deref(), Some("p2"));

        // From a shown popup, the popup stays shown over the same selection.
        let snapshot = request(
            "agent",
            None,
            Action::InvokePopup {
                tab: "t1".into(),
                entry: "agent".into(),
                expected_instance: None,
                intent: InvokeIntent::Toggle,
            },
        );
        let popup = snapshot.tabs[0].popups[0].clone();
        for (id, action) in [("p4", command(false)), ("p5", new_pane(false))] {
            let tab = request(id, Some(&popup.session), action).tabs.remove(0);
            assert_eq!(tab.panes().last().map(|pane| pane.id.as_str()), Some(id));
            assert_eq!(tab.selected_pane.as_deref(), Some("p2"));
            assert_eq!(tab.selected_popup.as_deref(), Some(popup.id.as_str()));
        }

        // Focused, the same caller's pane is selected and the popup dismissed.
        let tab = request("p6", Some(&popup.session), command(true))
            .tabs
            .remove(0);
        assert_eq!(tab.selected_pane.as_deref(), Some("p6"));
        assert_eq!(tab.selected_popup, None);
    }

    #[test]
    fn launched_tabs_skip_the_picker_preserve_focus_and_roll_back_failures() {
        let root = TempDir::new();
        let directory = root.join("project");
        fs::create_dir_all(&directory).unwrap();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        workspace
            .dispatch(
                "popup",
                None,
                Action::InvokePopup {
                    tab: "t1".into(),
                    entry: "agent".into(),
                    expected_instance: None,
                    intent: InvokeIntent::Toggle,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let before = workspace.clone();
        let snapshot = workspace.snapshot();
        let caller = snapshot.tabs[0].popups[0].session.clone();
        let argv = vec![b"hx".to_vec(), b"notes \xff".to_vec()];
        let launch = |directory: &Path, command: bool, focus| Action::LaunchTab {
            directory: directory.as_os_str().as_bytes().to_vec(),
            argv: if command { argv.clone() } else { vec![] },
            focus,
        };
        let missing = root.join("missing");
        for (id, caller, directory, code) in [
            ("uncalled", None, &missing, "caller-required"),
            (
                "missing",
                Some(caller.as_str()),
                &missing,
                "invalid-directory",
            ),
        ] {
            let error = workspace
                .dispatch(
                    id,
                    caller,
                    launch(directory, true, false),
                    |_, _| panic!("rejected before preparation"),
                    |_| panic!("nothing starts"),
                )
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(workspace, before);
        }
        let error = workspace
            .dispatch(
                "prepare",
                Some(&caller),
                launch(&directory, true, false),
                |_, at| {
                    assert_eq!(at, directory);
                    Err("no command".into())
                },
                |_| panic!("nothing starts"),
            )
            .unwrap_err();
        assert_eq!(error.code, "pane-command");
        assert_eq!(workspace, before);
        let error = workspace
            .dispatch(
                "start",
                Some(&caller),
                launch(&directory, true, false),
                prepared,
                |_| Err("start failed".into()),
            )
            .unwrap_err();
        assert_eq!(error.code, "terminal-start");
        assert_eq!(workspace, before);

        let mut full = workspace.clone();
        full.ids.next_tab = usize::MAX;
        let full_before = full.clone();
        for (directory, code) in [(&missing, "invalid-directory"), (&directory, "capacity")] {
            let error = full
                .dispatch(
                    "full",
                    Some(&caller),
                    launch(directory, true, false),
                    |_, _| panic!("rejected before preparation"),
                    |_| panic!("nothing starts"),
                )
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(full, full_before);
        }

        let mut started = Vec::new();
        workspace
            .dispatch(
                "t2",
                Some(&caller),
                launch(&directory, true, false),
                |command, at| {
                    assert_eq!(at, directory);
                    prepared(command, at)
                },
                |operation| {
                    started.push(operation);
                    Ok(())
                },
            )
            .unwrap();
        let [
            SessionOperation::Start {
                directory: at,
                command: LaunchCommand::Tool(command),
                tab: None,
                ..
            },
        ] = started.as_slice()
        else {
            panic!("one command pane starts: {started:?}")
        };
        assert_eq!(at, &directory);
        assert_eq!(
            command,
            &argv
                .iter()
                .cloned()
                .map(OsString::from_vec)
                .collect::<Vec<_>>()
        );
        let after = workspace.snapshot();
        assert_eq!(after.active_tab, "t1");
        assert_eq!(after.tabs[0], snapshot.tabs[0]);
        let tab = &after.tabs[1];
        assert_eq!(tab.id, "t2");
        assert_eq!(tab.directory, directory.as_os_str().as_bytes());
        assert!(!tab.pending);
        assert_eq!(tab.panes().count(), 1);
        assert_eq!(tab.selected_pane.as_deref(), Some("p2"));
        assert!(tab.popups.is_empty());

        workspace
            .dispatch(
                "t3",
                Some(&caller),
                launch(&directory, true, true),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let after = workspace.snapshot();
        assert_eq!(after.active_tab, "t3");
        assert_eq!(after.tabs[0], snapshot.tabs[0]);
        workspace
            .dispatch(
                "t4",
                None,
                launch(&directory, false, true),
                |_, _| panic!("default panes need no command preparation"),
                |operation| {
                    assert!(matches!(operation, SessionOperation::Start {
                    directory: at, command: LaunchCommand::Pane, ..
                } if at == directory));
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(workspace.snapshot().active_tab, "t4");
    }

    #[test]
    fn attention_focus_hides_keep_alive_popups_and_never_stops_a_transient_one() {
        let mut catalog = catalog();
        catalog.entries.push(PopupDefinition {
            id: "anima".into(),
            label: "Anima".into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: ALT,
                key: "KeyN".into(),
            }),
            command: PopupCommand::Argv(vec!["anima".into()]),
            keep_alive: false,
        });
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog,
        )
        .unwrap();
        let mut stops = 0;
        let mut request = |id: &str, action| {
            workspace
                .dispatch(id, None, action, prepared, |operation| {
                    stops += usize::from(matches!(operation, SessionOperation::Stop(_)));
                    Ok(())
                })
                .map(|()| workspace.snapshot())
        };
        let invoke = |entry: &str| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: None,
            intent: InvokeIntent::Focus,
        };
        let focus = |tab: &str, target: &str| Action::FocusAttention {
            tab: tab.into(),
            target: target.into(),
        };
        request("p2", new_pane(true)).unwrap();
        let agent = request("agent", invoke("agent")).unwrap().tabs[0].popups[0]
            .id
            .clone();

        // A shown keep-alive popup is hidden, and survives, for another target.
        let tab = request("f1", focus("t1", "p1")).unwrap().tabs.remove(0);
        assert_eq!(tab.selected_pane.as_deref(), Some("p1"));
        assert_eq!(tab.selected_popup, None);
        assert_eq!(tab.popups.len(), 1);
        let tab = request("f2", focus("t1", &agent)).unwrap().tabs.remove(0);
        assert_eq!(tab.selected_popup.as_deref(), Some(agent.as_str()));

        // A shown transient popup is left alone: the action only selects the
        // tab, from another active tab too, and stops nothing.
        request("anima", invoke("anima")).unwrap();
        request("t2", Action::Workspace(WorkspaceAction::CreateTab)).unwrap();
        for (id, target) in [("f3", "p2"), ("f4", agent.as_str())] {
            let snapshot = request(id, focus("t1", target)).unwrap();
            assert_eq!(snapshot.active_tab, "t1");
            let tab = &snapshot.tabs[0];
            assert_eq!(tab.selected_pane.as_deref(), Some("p1"));
            assert_ne!(tab.selected_popup.as_deref(), Some(agent.as_str()));
            assert_eq!(tab.popups.len(), 2);
        }
        assert_eq!(stops, 0);

        // A target its tab does not hold is stale, with no fallback.
        let before = workspace.snapshot();
        let mut request = |id: &str, action| {
            workspace
                .dispatch(id, None, action, prepared, |_| Ok(()))
                .unwrap_err()
                .code
        };
        for (id, tab, target) in [("s1", "t1", "p9"), ("s2", "t2", "p1"), ("s3", "t9", "p1")] {
            assert_eq!(request(id, focus(tab, target)), "stale-target");
        }
        assert_eq!(workspace.snapshot(), before);
    }

    #[test]
    fn columns_hold_accordions_traverse_into_tabs_and_collapse_on_exit() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        let request = |workspace: &mut WorkspaceSet, id: &str, action| {
            workspace.dispatch(id, None, action, prepared, ok)
        };
        let shape = |workspace: &WorkspaceSet| {
            let tab = &workspace.snapshot().tabs[0];
            let columns = tab
                .columns
                .iter()
                .map(|column| {
                    column
                        .panes
                        .iter()
                        .map(|pane| pane.id.clone())
                        .collect::<Vec<_>>()
                        .join(",")
                        + "@"
                        + &column.expanded
                })
                .collect::<Vec<_>>();
            (columns, tab.selected_pane.clone().unwrap())
        };
        let single = workspace.snapshot();

        // A new column opens right of the selected one and takes the selection.
        request(&mut workspace, "c1", Action::CreateColumn).unwrap();
        request(&mut workspace, "c2", new_pane(true)).unwrap();
        assert_eq!(
            shape(&workspace),
            (vec!["p1@p1".into(), "p2,p3@p3".into()], "p3".into())
        );
        request(
            &mut workspace,
            "l1",
            Action::Workspace(WorkspaceAction::Focus(Direction::Left)),
        )
        .unwrap();
        request(&mut workspace, "c3", Action::CreateColumn).unwrap();
        assert_eq!(
            shape(&workspace),
            (
                vec!["p1@p1".into(), "p4@p4".into(), "p2,p3@p3".into()],
                "p4".into()
            )
        );
        request(&mut workspace, "c4", Action::CreateColumn).unwrap();
        let full = workspace.snapshot();
        let refused = request(&mut workspace, "c5", Action::CreateColumn).unwrap_err();
        assert_eq!(refused.code, "unavailable");
        assert_eq!(workspace.snapshot(), full);

        // Up/down stay within the selected column; left/right cross columns, then tabs.
        request(
            &mut workspace,
            "r1",
            Action::Workspace(WorkspaceAction::Focus(Direction::Right)),
        )
        .unwrap();
        request(
            &mut workspace,
            "u1",
            Action::Workspace(WorkspaceAction::Focus(Direction::Up)),
        )
        .unwrap();
        assert_eq!(shape(&workspace).1, "p2");
        request(
            &mut workspace,
            "f1",
            Action::Workspace(WorkspaceAction::FocusId("p1".into())),
        )
        .unwrap();
        assert_eq!(shape(&workspace).1, "p1");
        request(
            &mut workspace,
            "t2",
            Action::Workspace(WorkspaceAction::CreateTab),
        )
        .unwrap();
        assert_eq!(workspace.snapshot().active_tab, "t2");
        request(
            &mut workspace,
            "l2",
            Action::Workspace(WorkspaceAction::Focus(Direction::Left)),
        )
        .unwrap();
        // Entering a tab by moving left lands on its rightmost column.
        assert_eq!(workspace.snapshot().active_tab, "t1");
        assert_eq!(shape(&workspace).1, "p2");
        request(
            &mut workspace,
            "l3",
            Action::Workspace(WorkspaceAction::Focus(Direction::Left)),
        )
        .unwrap();
        assert_eq!(shape(&workspace).1, "p5");
        // Holding one direction walks every column of every tab, entering at the edge.
        let mut walk = Vec::new();
        for id in ["r2", "r3", "r4"] {
            request(
                &mut workspace,
                id,
                Action::Workspace(WorkspaceAction::Focus(Direction::Right)),
            )
            .unwrap();
            let snapshot = workspace.snapshot();
            walk.push(if snapshot.active_tab == "t1" {
                shape(&workspace).1
            } else {
                snapshot.active_tab
            });
        }
        assert_eq!(walk, ["p2", "t2", "p1"]);

        // Ending a column's last pane removes the column; selection moves on.
        request(
            &mut workspace,
            "f2",
            Action::Workspace(WorkspaceAction::FocusId("p5".into())),
        )
        .unwrap();
        workspace
            .session_ended("terminal-5", SessionEnd::Exited, ok)
            .unwrap();
        assert_eq!(shape(&workspace).1, "p2");
        for session in ["terminal-4", "terminal-2", "terminal-3"] {
            workspace
                .session_ended(session, SessionEnd::Exited, ok)
                .unwrap();
        }
        let mut collapsed = workspace.snapshot();
        collapsed.tabs.truncate(1);
        collapsed.active_tab = "t1".into();
        assert_eq!(collapsed.tabs, single.tabs);
    }

    #[test]
    fn pane_close_targets_exact_ids_and_prunes_like_an_exit() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        let request = |workspace: &mut WorkspaceSet, id: &str, action| {
            workspace.dispatch(id, None, action, prepared, ok).unwrap()
        };
        let close = |workspace: &mut WorkspaceSet, id: &str, pane: &str| {
            let (sessions, _) = workspace.prepare_close_pane(id, None, pane)?;
            let [session] = sessions.as_slice() else {
                panic!("a non-final pane close stops only its pane");
            };
            workspace.session_ended(session, SessionEnd::Closed, ok)?;
            Ok::<_, Failure>(session.clone())
        };
        let refused = |workspace: &mut WorkspaceSet, id: &str, pane: &str| {
            let before = workspace.snapshot();
            let failure = close(workspace, id, pane).unwrap_err();
            assert_eq!(workspace.snapshot(), before);
            failure
        };

        request(&mut workspace, "c1", Action::CreateColumn);
        request(&mut workspace, "c2", new_pane(true));
        assert_eq!(close(&mut workspace, "x2", "p3").unwrap(), "terminal-3");
        assert_eq!(
            refused(&mut workspace, "x2", "p2").code,
            "duplicate-request"
        );
        assert_eq!(refused(&mut workspace, "x3", "p3").code, "unknown-pane");
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.columns.len(), 2);
        assert_eq!(tab.selected_pane.as_deref(), Some("p2"));

        // A column's last pane takes the column with it.
        close(&mut workspace, "x4", "p2").unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.columns.len(), 1);
        assert_eq!(tab.selected_pane.as_deref(), Some("p1"));

        // A covering popup refuses without a caller; a non-final tab's last pane removes it.
        request(
            &mut workspace,
            "a1",
            Action::InvokePopup {
                tab: "t1".into(),
                entry: "agent".into(),
                expected_instance: None,
                intent: InvokeIntent::Toggle,
            },
        );
        assert_eq!(
            refused(&mut workspace, "x5", "p1").detail,
            "close the popup before closing a pane"
        );
        // A validated caller can close the exact pane under a keep-alive popup.
        let agent = workspace.snapshot().tabs[0].popups[0].session.clone();
        let before = workspace.snapshot();
        assert_eq!(
            workspace
                .prepare_close_pane("x5a", Some(&agent), "p1")
                .unwrap(),
            (vec!["terminal-1".to_owned()], true)
        );
        assert_eq!(workspace.snapshot(), before);
        for (id, caller) in [("x5b", agent.as_str()), ("x5c", "terminal-1")] {
            request(&mut workspace, id, new_pane(false));
            let pane = workspace.snapshot().tabs[0]
                .panes()
                .last()
                .unwrap()
                .id
                .clone();
            // Alt+W, which names no caller, still may not close a hidden pane.
            assert_eq!(
                refused(&mut workspace, &format!("{id}-alt-w"), &pane).detail,
                "close the popup before closing a pane"
            );
            let [session] = workspace
                .prepare_close_pane(&format!("{id}-close"), Some(caller), &pane)
                .unwrap()
                .0
                .try_into()
                .unwrap();
            workspace
                .session_ended(&session, SessionEnd::Closed, ok)
                .unwrap();
            assert_eq!(workspace.snapshot(), before);
        }
        // A pane of a background tab closes by its ID, here under that tab's
        // popup by the popup's terminal, and the active pending tab, its
        // picker and the covered tab's popup stay as they were.
        request(&mut workspace, "x6-pane", new_pane(false));
        let background = workspace.snapshot().tabs[0].panes().last().unwrap().clone();
        request(
            &mut workspace,
            "t2",
            Action::Workspace(WorkspaceAction::CreateTab),
        );
        let before = workspace.snapshot();
        assert_eq!(before.active_tab, "t2");
        assert_eq!(
            workspace
                .prepare_close_pane("x6", Some(&agent), &background.id)
                .unwrap(),
            (vec![background.session.clone()], false)
        );
        workspace
            .session_ended(&background.session, SessionEnd::Closed, ok)
            .unwrap();
        let after = workspace.snapshot();
        assert_eq!(after.active_tab, "t2");
        assert_eq!(after.tabs[1], before.tabs[1]);
        assert_eq!(after.tabs[0].selected_popup, before.tabs[0].selected_popup);
        assert_eq!(after.tabs[0].selected_pane.as_deref(), Some("p1"));
        assert_eq!(after.tabs[0].panes().count(), 1);
        let pair = workspace.snapshot().tabs[1].popups[0].clone();
        request(
            &mut workspace,
            "t2-dir",
            Action::Workspace(WorkspaceAction::SetTabDirectory {
                tab: "t2".into(),
                directory: b"/".to_vec(),
            }),
        );
        workspace
            .session_ended(&pair.session, SessionEnd::Exited, ok)
            .unwrap();
        let pane = workspace.snapshot().tabs[1].selected_pane.clone().unwrap();
        close(&mut workspace, "x7", &pane).unwrap();
        let snapshot = workspace.snapshot();
        assert_eq!(snapshot.tabs.len(), 1);
        assert_eq!(snapshot.active_tab, "t1");

        // A final pane close names its pane. Runtime settles the hidden popup afterward.
        let popup = snapshot.tabs[0].popups[0].clone();
        request(
            &mut workspace,
            "a2",
            Action::InvokePopup {
                tab: "t1".into(),
                entry: "agent".into(),
                expected_instance: Some(popup.id),
                intent: InvokeIntent::Toggle,
            },
        );
        assert_eq!(workspace.snapshot().tabs[0].selected_popup, None);
        assert_eq!(
            workspace.prepare_close_pane("x8", None, "p1").unwrap(),
            (vec!["terminal-1".to_owned()], true)
        );
    }

    #[test]
    fn callers_act_in_their_own_tab_without_changing_the_active_tab() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let request = |workspace: &mut WorkspaceSet, id: &str, caller: Option<&str>, action| {
            workspace.dispatch(id, caller, action, prepared, |_| Ok(()))
        };
        request(
            &mut workspace,
            "t2",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
        )
        .unwrap();
        let pair = workspace.snapshot().tabs[1].popups[0].clone();
        request(
            &mut workspace,
            "t2-dir",
            None,
            Action::Workspace(WorkspaceAction::SetTabDirectory {
                tab: "t2".into(),
                directory: b"/".to_vec(),
            }),
        )
        .unwrap();
        workspace
            .session_ended(&pair.session, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let panes = |workspace: &WorkspaceSet, tab: &str| {
            let snapshot = workspace.snapshot();
            let tab = snapshot.tabs.iter().find(|item| item.id == tab).unwrap();
            let panes = tab.panes().map(|pane| pane.id.clone()).collect::<Vec<_>>();
            (panes, tab.selected_pane.clone().unwrap())
        };
        let active = panes(&workspace, "t2");

        // A pane in the inactive tab creates beside itself, and the user stays put.
        request(&mut workspace, "c1", Some("terminal-1"), new_pane(true)).unwrap();
        let (created, selected) = panes(&workspace, "t1");
        assert_eq!(created.len(), 2);
        assert_eq!(selected, created[1]);
        assert_eq!(workspace.snapshot().active_tab, "t2");
        assert_eq!(panes(&workspace, "t2"), active);

        // A failed action restores the selection the caller's pane took.
        let before = workspace.snapshot();
        workspace
            .dispatch(
                "c-fails",
                Some("terminal-1"),
                new_pane(true),
                prepared,
                |_| Err("start failed".into()),
            )
            .unwrap_err();
        assert_eq!(workspace.snapshot(), before);

        // The caller's tab moves; the active tab stays active.
        request(
            &mut workspace,
            "m1",
            Some("terminal-1"),
            Action::Workspace(WorkspaceAction::Move(Direction::Right)),
        )
        .unwrap();
        let snapshot = workspace.snapshot();
        let order = snapshot
            .tabs
            .iter()
            .map(|tab| tab.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            (order, snapshot.active_tab.as_str()),
            (vec!["t2", "t1"], "t2")
        );

        // Closing resolves the pane by its ID, here in the caller's background tab.
        let (sessions, _) = workspace
            .prepare_close_pane("x1", Some("terminal-1"), &created[1])
            .unwrap();
        let [session] = sessions.as_slice() else {
            panic!("a non-final pane close stops only its pane");
        };
        workspace
            .session_ended(session, SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(panes(&workspace, "t1").0, ["p1"]);

        // A popup's terminal acts for its tab's selected column.
        request(
            &mut workspace,
            "a1",
            None,
            Action::InvokePopup {
                tab: "t2".into(),
                entry: "agent".into(),
                expected_instance: None,
                intent: InvokeIntent::Toggle,
            },
        )
        .unwrap();
        let agent = workspace.snapshot().tabs[0].popups[0].session.clone();

        // A popup covering the active tab leaves another tab's pane free to
        // move; with that other tab active, the popup's own terminal is
        // refused.
        request(
            &mut workspace,
            "m2",
            Some("terminal-1"),
            Action::Workspace(WorkspaceAction::Move(Direction::Up)),
        )
        .unwrap();
        request(
            &mut workspace,
            "to-t1",
            None,
            Action::Workspace(WorkspaceAction::FocusId("t1".into())),
        )
        .unwrap();
        let before = workspace.snapshot();
        let failure = request(
            &mut workspace,
            "m3",
            Some(&agent),
            Action::Workspace(WorkspaceAction::Move(Direction::Down)),
        )
        .unwrap_err();
        assert_eq!(failure.code, "unavailable");
        assert_eq!(workspace.snapshot(), before);
        request(&mut workspace, "c2", Some(&agent), new_pane(true)).unwrap();
        assert_eq!(panes(&workspace, "t2").0.len(), active.0.len() + 1);
        assert_eq!(panes(&workspace, "t1").0, ["p1"]);

        // A caller that is no terminal of this workspace changes nothing.
        let before = workspace.snapshot();
        let failure =
            request(&mut workspace, "c3", Some("terminal-99"), new_pane(true)).unwrap_err();
        assert_eq!(failure.code, "unknown-caller");
        assert_eq!(workspace.snapshot(), before);
    }

    #[test]
    fn sideways_pane_moves_join_neighbor_stacks_split_at_edges_and_drop_emptied_columns() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        let request = |workspace: &mut WorkspaceSet, id: &str, action| {
            workspace.dispatch(id, None, action, prepared, ok)
        };
        let workspace_action = |workspace: &mut WorkspaceSet, id: &str, action| {
            request(workspace, id, Action::Workspace(action))
        };
        let sideways = |workspace: &mut WorkspaceSet, id: &str, side| {
            request(workspace, id, Action::MovePaneSideways(side))
        };
        // Each column's panes with the expanded one marked, then the selected pane.
        let layout = |workspace: &WorkspaceSet| {
            let tab = &workspace.snapshot().tabs[0];
            let columns = tab
                .columns
                .iter()
                .map(|column| {
                    column
                        .panes
                        .iter()
                        .map(|pane| {
                            if pane.id == column.expanded {
                                format!("[{}]", pane.id)
                            } else {
                                pane.id.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>();
            (columns, tab.selected_pane.clone().unwrap())
        };
        request(&mut workspace, "p", new_pane(true)).unwrap();

        // A stacked pane past the outer column opens a new column there.
        sideways(&mut workspace, "r1", Side::Right).unwrap();
        assert_eq!(
            layout(&workspace),
            (vec!["[p1]".into(), "[p2]".into()], "p2".into())
        );
        // A pane alone in the outer column stops quietly.
        let edge = workspace.snapshot();
        sideways(&mut workspace, "r2", Side::Right).unwrap();
        assert_eq!(workspace.snapshot(), edge);

        // A lone pane joins the neighbour's stack and takes its emptied column away.
        sideways(&mut workspace, "l1", Side::Left).unwrap();
        assert_eq!(layout(&workspace), (vec!["p1 [p2]".into()], "p2".into()));

        // The moved pane lands directly below the neighbour's expanded pane, not at the end.
        workspace_action(&mut workspace, "f1", WorkspaceAction::FocusId("p1".into())).unwrap();
        sideways(&mut workspace, "r3", Side::Right).unwrap();
        workspace_action(&mut workspace, "f2", WorkspaceAction::FocusId("p2".into())).unwrap();
        request(&mut workspace, "p3", new_pane(true)).unwrap();
        workspace_action(&mut workspace, "f3", WorkspaceAction::FocusId("p2".into())).unwrap();
        workspace_action(&mut workspace, "f4", WorkspaceAction::FocusId("p1".into())).unwrap();
        assert_eq!(
            layout(&workspace),
            (vec!["[p2] p3".into(), "[p1]".into()], "p1".into())
        );
        sideways(&mut workspace, "l2", Side::Left).unwrap();
        assert_eq!(layout(&workspace), (vec!["p2 [p1] p3".into()], "p1".into()));

        // The source column expands the following pane; identities and terminals stay.
        sideways(&mut workspace, "l3", Side::Left).unwrap();
        assert_eq!(
            layout(&workspace),
            (vec!["[p1]".into(), "p2 [p3]".into()], "p1".into())
        );
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.columns[0].panes[0].session, "terminal-1");

        // A stacked pane cannot open a fifth column; the move stops quietly.
        request(&mut workspace, "c1", Action::CreateColumn).unwrap();
        request(&mut workspace, "c2", Action::CreateColumn).unwrap();
        workspace_action(&mut workspace, "f5", WorkspaceAction::FocusId("p3".into())).unwrap();
        let full = workspace.snapshot();
        assert_eq!(full.tabs[0].columns.len(), MAX_COLUMNS);
        sideways(&mut workspace, "r4", Side::Right).unwrap();
        assert_eq!(workspace.snapshot(), full);
        assert_eq!(
            sideways(&mut workspace, "r4", Side::Right)
                .unwrap_err()
                .code,
            "duplicate-request"
        );

        // Removing a lone source left of its target shifts the target's index.
        workspace_action(&mut workspace, "f6", WorkspaceAction::FocusId("p5".into())).unwrap();
        sideways(&mut workspace, "r5", Side::Right).unwrap();
        assert_eq!(
            layout(&workspace),
            (
                vec!["[p1]".into(), "[p4]".into(), "p2 p3 [p5]".into()],
                "p5".into()
            )
        );
        // Moving the last pane out of a stack expands its preceding pane.
        sideways(&mut workspace, "r6", Side::Right).unwrap();
        assert_eq!(
            layout(&workspace),
            (
                vec![
                    "[p1]".into(),
                    "[p4]".into(),
                    "p2 [p3]".into(),
                    "[p5]".into()
                ],
                "p5".into()
            )
        );

        // The picker-bound pending tab refuses without changing topology.
        workspace_action(&mut workspace, "t2", WorkspaceAction::CreateTab).unwrap();
        let pending = workspace.snapshot();
        assert_eq!(
            sideways(&mut workspace, "l4", Side::Left).unwrap_err().code,
            "choose-directory-first"
        );
        assert_eq!(workspace.snapshot(), pending);
    }

    #[test]
    fn pane_moves_refuse_covering_popups_without_changing_tabs() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        for (id, action) in [
            ("stack", new_pane(true)),
            ("other-tab", Action::Workspace(WorkspaceAction::CreateTab)),
            (
                "select",
                Action::Workspace(WorkspaceAction::FocusId("t1".into())),
            ),
        ] {
            workspace
                .dispatch(id, None, action, prepared, |_| Ok(()))
                .unwrap();
        }
        for entry in ["agent", "project"] {
            for with_panes in [true, false] {
                let mut covered = workspace.clone();
                covered
                    .dispatch(
                        "open",
                        None,
                        Action::InvokePopup {
                            tab: "t1".into(),
                            entry: entry.into(),
                            expected_instance: None,
                            intent: InvokeIntent::Toggle,
                        },
                        prepared,
                        |_| Ok(()),
                    )
                    .unwrap();
                if !with_panes {
                    for session in ["terminal-1", "terminal-2"] {
                        covered
                            .session_ended(session, SessionEnd::Exited, |_| Ok(()))
                            .unwrap();
                    }
                }
                let before = covered.clone();
                for action in [
                    Action::MovePaneSideways(Side::Left),
                    Action::MovePaneSideways(Side::Right),
                    Action::Workspace(WorkspaceAction::Move(Direction::Up)),
                    Action::Workspace(WorkspaceAction::Move(Direction::Down)),
                ] {
                    assert_eq!(
                        covered
                            .dispatch("move", None, action, prepared, |_| {
                                panic!("a refused pane move must not start or stop a terminal")
                            })
                            .unwrap_err()
                            .code,
                        "unavailable"
                    );
                    assert_eq!(covered, before);
                }
            }
        }
    }

    #[test]
    fn column_moves_stay_in_their_column_popups_skip_columns_and_the_cli_reports_positions() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let ok = |_| Ok(());
        let request = |workspace: &mut WorkspaceSet, id: &str, action| {
            workspace.dispatch(id, None, action, prepared, ok)
        };
        let workspace_action = |workspace: &mut WorkspaceSet, id: &str, action| {
            request(workspace, id, Action::Workspace(action))
        };
        let panes = |workspace: &WorkspaceSet| {
            workspace.snapshot().tabs[0]
                .columns
                .iter()
                .map(|column| {
                    column
                        .panes
                        .iter()
                        .map(|pane| pane.id.clone())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        request(&mut workspace, "c1", Action::CreateColumn).unwrap();
        request(&mut workspace, "p", new_pane(true)).unwrap();

        // Moving a pane in the second column reorders only that column.
        workspace_action(&mut workspace, "m1", WorkspaceAction::Move(Direction::Up)).unwrap();
        assert_eq!(panes(&workspace), [vec!["p1"], vec!["p3", "p2"]]);
        assert_eq!(
            workspace.snapshot().tabs[0].selected_pane.as_deref(),
            Some("p3")
        );
        let moved = workspace.snapshot();
        workspace_action(&mut workspace, "m2", WorkspaceAction::Move(Direction::Up)).unwrap();
        assert_eq!(workspace.snapshot(), moved);

        let text = human(&moved);
        for line in [
            "  pane p1 column=1 expanded=true ",
            "  pane p3 column=2 expanded=true ",
            "  pane p2 column=2 expanded=false ",
        ] {
            assert!(text.contains(line), "{line:?} missing from {text}");
        }
        assert!(json(&moved).contains("{\"id\":\"p2\",\"column\":2,\"expanded\":false,"));

        // While a popup covers a tab, left/right leave it instead of crossing its columns.
        workspace_action(&mut workspace, "t2", WorkspaceAction::CreateTab).unwrap();
        workspace_action(
            &mut workspace,
            "l1",
            WorkspaceAction::Focus(Direction::Left),
        )
        .unwrap();
        workspace_action(&mut workspace, "f1", WorkspaceAction::FocusId("p1".into())).unwrap();
        request(
            &mut workspace,
            "open",
            Action::InvokePopup {
                tab: "t1".into(),
                entry: "agent".into(),
                expected_instance: None,
                intent: InvokeIntent::Toggle,
            },
        )
        .unwrap();
        workspace_action(
            &mut workspace,
            "r1",
            WorkspaceAction::Focus(Direction::Right),
        )
        .unwrap();
        let snapshot = workspace.snapshot();
        assert_eq!(snapshot.active_tab, "t2");
        assert_eq!(snapshot.tabs[0].selected_pane.as_deref(), Some("p1"));
    }

    #[test]
    fn retarget_parks_the_agent_and_restarts_git_only_on_its_next_invocation() {
        let root = TempDir::new();
        let old = root.join("old");
        let new = root.join("new");
        let newest = root.join("newest");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::create_dir_all(&newest).unwrap();
        let mut operations = Vec::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            old,
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let mut operate = |operation| {
            operations.push(operation);
            Ok(())
        };
        let invoke = |entry: &str, expected: Option<&str>| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: expected.map(Into::into),
            intent: InvokeIntent::Toggle,
        };
        let retarget = |directory: &Path| {
            Action::Workspace(WorkspaceAction::SetTabDirectory {
                tab: "t1".into(),
                directory: directory.as_os_str().as_bytes().to_vec(),
            })
        };
        for (request, entry) in [("agent", "agent"), ("git", "git")] {
            workspace
                .dispatch(request, None, invoke(entry, None), prepared, &mut operate)
                .unwrap();
        }
        let [agent, git] = workspace.snapshot().tabs[0]
            .popups
            .clone()
            .try_into()
            .unwrap();
        workspace
            .dispatch(
                "hide",
                None,
                invoke("git", Some(&git.id)),
                prepared,
                &mut operate,
            )
            .unwrap();
        assert_eq!(
            workspace.snapshot().tabs[0].popups,
            [agent.clone(), git.clone()]
        );

        let mut recovered = workspace.clone();
        let member = &mut recovered.workspaces[0];
        let run = |terminal: &str| crate::checkpoint::Run {
            kind: crate::checkpoint::RunKind::Confirmed,
            terminal_id: terminal.to_owned(),
            run_id: format!("run-{terminal}"),
        };
        member.tabs[0].popups[0].session.endpoint.clear();
        member
            .recovered
            .stopped
            .insert(agent.id.clone(), run(&agent.session));
        recovered
            .dispatch("park-stopped", None, retarget(&new), prepared, |_| {
                panic!("parking a stopped Agent must not touch a process")
            })
            .unwrap();
        let parked = recovered
            .recovery_core(1, &|id| (id != agent.session).then(|| run(id)))
            .unwrap();
        assert_eq!(
            parked.sessions[0].tabs[0].columns[0].panes[1].run,
            run(&agent.session)
        );

        // Git, opened over the Agent and then hidden, leaves the Agent hidden: it
        // parks collapsed at the end of the selected column.
        workspace
            .dispatch("retarget", None, retarget(&new), prepared, &mut operate)
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.popups, std::slice::from_ref(&git));
        assert_eq!(tab.selected_popup, None);
        assert_eq!(tab.selected_pane.as_deref(), Some("p1"));
        let panes = &tab.columns[0].panes;
        assert_eq!(panes.len(), 2);
        assert_eq!(
            (panes[1].session.as_str(), panes[1].endpoint.as_slice()),
            (agent.session.as_str(), agent.endpoint.as_slice())
        );
        let parked = panes[1].id.clone();

        // The next Agent starts fresh at the new directory; Git restarts there.
        workspace
            .dispatch("fresh", None, invoke("agent", None), prepared, &mut operate)
            .unwrap();
        workspace
            .dispatch(
                "replace",
                None,
                invoke("git", Some(&git.id)),
                prepared,
                &mut operate,
            )
            .unwrap();
        let popups = workspace.snapshot().tabs[0].popups.clone();
        assert_eq!(popups.len(), 2);
        assert!(
            popups
                .iter()
                .all(|popup| popup.id != agent.id && popup.id != git.id)
        );
        assert_eq!(
            operations
                .iter()
                .map(|operation| match operation {
                    SessionOperation::Start { directory, .. } => directory.clone(),
                    SessionOperation::Stop(id) => PathBuf::from(format!("stop {id}")),
                    SessionOperation::MarkPair { session, pending } => {
                        PathBuf::from(format!("mark {session} {pending}"))
                    }
                    SessionOperation::RevealFiles { .. } | SessionOperation::MoveFiles { .. } =>
                        unreachable!("no reveal was requested"),
                })
                .collect::<Vec<_>>(),
            [
                root.join("old"),
                root.join("old"),
                new.clone(),
                PathBuf::from(format!("stop {}", git.session)),
                new.clone(),
            ]
        );

        // A shown Agent parks as the selected, expanded pane.
        let live_git = popups
            .iter()
            .find(|popup| popup.entry == "git")
            .unwrap()
            .clone();
        let fresh = popups
            .iter()
            .find(|popup| popup.entry == "agent")
            .unwrap()
            .clone();
        workspace
            .dispatch(
                "show",
                None,
                invoke("agent", Some(&fresh.id)),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        workspace
            .dispatch("retarget-again", None, retarget(&newest), prepared, |_| {
                Err("parking starts and stops nothing".into())
            })
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.popups, std::slice::from_ref(&live_git));
        assert_eq!(tab.selected_popup, None);
        let panes = &tab.columns[0].panes;
        assert_eq!(panes[1].id, parked);
        assert_eq!(panes[2].session, fresh.session);
        assert_eq!(tab.selected_pane.as_ref(), Some(&panes[2].id));
    }

    #[test]
    fn failed_popup_retarget_start_consumes_terminal_identity() {
        use crate::sessions::session_number;

        let mut workspace = two_workspace_set(|_| Ok(()));
        let snapshot = workspace.snapshot();
        let pane = &snapshot.tabs[0].panes().next().unwrap().session;
        let tab = snapshot.active_tab;
        workspace
            .dispatch(
                "open-background-tab",
                None,
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: false,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let survivor = workspace.snapshot().tabs[1].id.clone();
        workspace
            .dispatch("open-git", None, invoke(&tab, "git"), prepared, |_| Ok(()))
            .unwrap();
        let git = workspace.snapshot().tabs[0].popups[0].clone();
        workspace
            .session_ended(pane, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let directory = std::env::current_dir().unwrap();
        workspace
            .dispatch(
                "retarget-tab",
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: tab.clone(),
                    directory: directory.as_os_str().as_bytes().to_vec(),
                }),
                prepared,
                |operation| panic!("retarget operated a terminal: {operation:?}"),
            )
            .unwrap();

        let replace = || Action::InvokePopup {
            tab: tab.clone(),
            entry: "git".into(),
            expected_instance: Some(git.id.clone()),
            intent: InvokeIntent::Toggle,
        };
        let error = workspace
            .dispatch(
                "prepare-fails",
                None,
                replace(),
                |_, _| Err("cannot prepare Git".into()),
                |operation| panic!("failed preparation operated a terminal: {operation:?}"),
            )
            .unwrap_err();
        assert_eq!(error.code, "popup-command");
        let error = workspace
            .dispatch(
                "stop-fails",
                None,
                replace(),
                prepared,
                |operation| match operation {
                    SessionOperation::Stop(id) if id == git.session => Err("stop failed".into()),
                    other => panic!("expected only the old terminal's stop, got {other:?}"),
                },
            )
            .unwrap_err();
        assert_eq!(error.code, "popup-stop");
        assert_eq!(
            workspace.snapshot().tabs[0].popups,
            std::slice::from_ref(&git)
        );

        let timeout = "terminal startup timed out; launch record remains";
        let mut operations = Vec::new();
        let error = workspace
            .dispatch("replace-git", None, replace(), prepared, |operation| {
                let start = matches!(operation, SessionOperation::Start { .. });
                operations.push(operation);
                if start { Err(timeout.into()) } else { Ok(()) }
            })
            .unwrap_err();
        assert_eq!(error.code, "popup-start");
        assert_eq!(error.detail, timeout);
        let [
            SessionOperation::Stop(stopped),
            SessionOperation::Start {
                session: timed_out,
                directory: launched_at,
                ..
            },
        ] = operations.as_slice()
        else {
            panic!("expected stop then replacement start, got {operations:?}");
        };
        assert_eq!(stopped, &git.session);
        assert_eq!(launched_at, &directory);
        let terminal_number = session_number(&timed_out.id).unwrap();
        assert_eq!(terminal_number, session_number(&git.session).unwrap() + 1);
        let snapshot = workspace.snapshot();
        assert_eq!(snapshot.tabs.len(), 1);
        assert_eq!(snapshot.active_tab, survivor);
        assert!(snapshot.tabs[0].popups.is_empty());

        let next_number = terminal_number + 1;
        let next_endpoint = terminal_endpoint(workspace.runtime_directory(), next_number);
        assert_ne!(next_endpoint, timed_out.endpoint);
        workspace
            .dispatch(
                "reopen-git",
                None,
                invoke(&survivor, "git"),
                prepared,
                |operation| {
                    let SessionOperation::Start { session, .. } = operation else {
                        panic!("expected a fresh start, got {operation:?}");
                    };
                    assert_eq!(session.id, format!("terminal-{next_number}"));
                    assert_eq!(session.endpoint, next_endpoint);
                    Ok(())
                },
            )
            .unwrap();
        let popup_number = eon_workspace_protocol::ids::ordinal(&git.id, 'u').unwrap() as usize;
        assert_eq!(
            workspace.snapshot().tabs[0].popups[0].id,
            format!("u{}", popup_number + 1)
        );
    }

    #[test]
    fn popup_switching_stops_transients_without_leaving_empty_tabs() {
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let mut operations = Vec::new();
        let mut operate = |operation| {
            operations.push(operation);
            Ok(())
        };
        let invoke = |entry: &str, expected_instance: Option<String>| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance,
            intent: InvokeIntent::Toggle,
        };

        workspace
            .dispatch(
                "agent-open",
                None,
                invoke("agent", None),
                prepared,
                &mut operate,
            )
            .unwrap();
        let agent = workspace.snapshot().tabs[0].popups[0].clone();
        workspace
            .dispatch(
                "agent-hide",
                None,
                invoke("agent", Some(agent.id.clone())),
                prepared,
                &mut operate,
            )
            .unwrap();
        workspace
            .dispatch(
                "commands-open",
                None,
                invoke("commands", None),
                prepared,
                &mut operate,
            )
            .unwrap();
        workspace
            .dispatch(
                "agent-return",
                None,
                invoke("agent", Some(agent.id.clone())),
                prepared,
                &mut operate,
            )
            .unwrap();

        let snapshot = workspace.snapshot();
        assert_eq!(
            snapshot.tabs[0].popups.as_slice(),
            std::slice::from_ref(&agent)
        );
        assert_eq!(snapshot.tabs[0].selected_popup.as_ref(), Some(&agent.id));
        assert!(matches!(
            operations.last(),
            Some(SessionOperation::Stop(id)) if id == "terminal-3"
        ));

        workspace.workspaces[0].tabs.push(Tab {
            id: "t2".into(),
            directory: "/".into(),
            pending: false,
            columns: vec![Column {
                panes: vec![Pane {
                    pinned_name: None,
                    tag: None,
                    id: "p99".into(),
                    session: Session {
                        id: "terminal-99".into(),
                        endpoint: "/runtime/terminal-99.sock".into(),
                    },
                }],
                expanded: 0,
            }],
            selected_column: Some(0),
            popups: Vec::new(),
            selected_popup: None,
            recent_popups: Vec::new(),
            covered_popup: None,
        });
        workspace
            .dispatch(
                "commands-again",
                None,
                invoke("commands", None),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        workspace
            .session_ended(&agent.session, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        workspace
            .session_ended("terminal-1", SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        assert_eq!(workspace.snapshot().tabs[0].popups[0].entry, "commands");

        let failure = workspace
            .dispatch(
                "replacement-fails",
                None,
                invoke("agent", None),
                prepared,
                |operation| match operation {
                    SessionOperation::Stop(_) | SessionOperation::MarkPair { .. } => Ok(()),
                    SessionOperation::RevealFiles { .. } | SessionOperation::MoveFiles { .. } => {
                        unreachable!("no reveal was requested")
                    }
                    SessionOperation::Start { .. } => Err("start failed".into()),
                },
            )
            .unwrap_err();
        assert_eq!(failure.code, "popup-start");
        assert_eq!(workspace.snapshot().tabs[0].id, "t2");
    }

    /// A transient popup that ends, after a workspace switch or in place,
    /// shows the keep-alive popup it covered again; over a pane it returns to
    /// the pane.
    #[test]
    fn an_ended_transient_popup_shows_the_popup_it_covered_again() {
        let mut set = two_workspace_set(|_| Ok(()));
        let request = |set: &mut WorkspaceSet, id: &str, action: Action| {
            set.dispatch(id, None, action, prepared, |_| Ok(()))
                .unwrap();
            set.snapshot().tabs.remove(0)
        };
        let switch = |workspace: &str| {
            Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: eon_workspace_protocol::v53::WorkspaceTarget::LocalId(workspace.into()),
            })
        };
        // Opens the picker over the shown terminal and returns its terminal.
        let picker = |set: &mut WorkspaceSet, id: &str| {
            let tab = request(set, id, invoke("t1", "commands"));
            let picker = tab.popups.last().unwrap();
            assert_eq!(picker.entry, "commands");
            assert_eq!(tab.selected_popup.as_ref(), Some(&picker.id));
            picker.session.clone()
        };
        let ended = |set: &mut WorkspaceSet, session: &str| {
            set.session_ended(session, SessionEnd::Exited, |_| Ok(()))
                .unwrap();
            set.snapshot().tabs.remove(0)
        };
        let pane = set.snapshot().tabs[0].selected_pane.clone();
        let agent = request(&mut set, "agent", invoke("t1", "agent")).popups[0]
            .id
            .clone();

        // The picker switches away and exits; switching back shows Agent.
        let session = picker(&mut set, "switch");
        request(&mut set, "away", switch("s2"));
        ended(&mut set, &session);
        let tab = request(&mut set, "back", switch("s1"));
        assert_eq!(tab.selected_popup.as_ref(), Some(&agent));

        // Esc exits the picker in place.
        let session = picker(&mut set, "esc");
        let tab = ended(&mut set, &session);
        assert_eq!(tab.selected_popup.as_ref(), Some(&agent));

        // A pane action whose picker stop fails changes nothing, so the
        // picker's later exit still shows Agent.
        let session = picker(&mut set, "focus-fails");
        let focus = Action::Workspace(WorkspaceAction::FocusId(pane.clone().unwrap()));
        let failed = set
            .dispatch(
                "focus",
                None,
                focus,
                prepared,
                |operation| match operation {
                    SessionOperation::Stop(_) => Err("stop failed".into()),
                    SessionOperation::Start { .. } | SessionOperation::MarkPair { .. } => Ok(()),
                    SessionOperation::RevealFiles { .. } | SessionOperation::MoveFiles { .. } => {
                        unreachable!("no reveal was requested")
                    }
                },
            )
            .unwrap_err();
        assert_eq!(failed.code, "popup-stop");
        let tab = ended(&mut set, &session);
        assert_eq!(tab.selected_popup.as_ref(), Some(&agent));

        // `eon popup hide` on the picker shows Agent again (EON-C10).
        picker(&mut set, "hide-picker");
        let shown = set.snapshot().tabs[0].selected_popup.clone().unwrap();
        let dismiss = Action::DismissPopup(PopupTarget {
            tab: "t1".into(),
            instance: shown,
        });
        let tab = request(&mut set, "dismiss", dismiss);
        assert_eq!(tab.selected_popup.as_ref(), Some(&agent));

        // Over a pane, the picker returns to the pane.
        let hide = Action::InvokePopup {
            tab: "t1".into(),
            entry: "agent".into(),
            expected_instance: Some(agent.clone()),
            intent: InvokeIntent::Toggle,
        };
        let tab = request(&mut set, "hide", hide.clone());
        assert_eq!(tab.selected_popup, None);
        let session = picker(&mut set, "over-pane");
        let tab = ended(&mut set, &session);
        assert_eq!(tab.selected_popup, None);
        assert_eq!(tab.selected_pane, pane);
        assert_eq!(tab.popups.len(), 1);

        // A pane action over the picker shows the pane, not Agent.
        let tab = request(&mut set, "show", hide);
        assert_eq!(tab.selected_popup.as_ref(), Some(&agent));
        picker(&mut set, "focus");
        let focus = Action::Workspace(WorkspaceAction::FocusId(pane.clone().unwrap()));
        let tab = request(&mut set, "focus-pane", focus);
        assert_eq!(tab.selected_popup, None);
        assert_eq!(tab.selected_pane, pane);
        assert_eq!(tab.popups.len(), 1);
    }

    pub(crate) fn launch_effect(mut operation: SessionOperation) -> SessionOperation {
        if let SessionOperation::Start { proposal, .. } = &mut operation {
            *proposal = None;
        }
        operation
    }

    /// A pick on a pending tab (EON-C18) commits it atomically: a refused
    /// directory or a failed first pane changes nothing, and a success starts
    /// exactly one first pane at the directory, hides the pair, keeps it as
    /// the tab's Files and settles its pending marker.
    #[test]
    fn a_pick_commits_a_pending_tab_with_one_first_pane_and_keeps_its_pair() {
        let root = TempDir::new();
        let selected = root.join("selected");
        fs::create_dir_all(&selected).unwrap();
        let mut launches = Vec::new();
        let mut workspace = WorkspaceSet::pending(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            catalog(),
            prepared,
            |operation| {
                launches.push(launch_effect(operation));
                Ok(())
            },
        )
        .unwrap();
        // The pair takes terminal-2: terminal-1 waits for the first pane.
        assert_eq!(
            launches,
            [SessionOperation::Start {
                proposal: None,
                session: Session {
                    id: "terminal-2".into(),
                    endpoint: root.join("terminal-2.sock"),
                },
                directory: root.clone(),
                command: LaunchCommand::Files {
                    argv: vec!["files".into()],
                    quick: true,
                    pending: true,
                },
                tab: Some("t1".into()),
            }]
        );
        let pending = workspace.snapshot();
        let pair = pending.tabs[0].popups[0].clone();
        assert_eq!(pair.entry, FILES_ENTRY);
        assert_eq!(pending.tabs[0].selected_popup.as_ref(), Some(&pair.id));
        let pick = |directory: &Path| {
            Action::Workspace(WorkspaceAction::SetTabDirectory {
                tab: "t1".into(),
                directory: directory.as_os_str().as_bytes().to_vec(),
            })
        };
        for (id, directory) in [
            ("relative", Path::new("selected")),
            ("missing", &root.join("x")),
        ] {
            assert_eq!(
                workspace
                    .dispatch(id, None, pick(directory), prepared, |_| {
                        panic!("a refused pick started a terminal")
                    })
                    .unwrap_err()
                    .code,
                "invalid-directory"
            );
            assert_eq!(workspace.snapshot(), pending);
        }
        let settle = |pending| SessionOperation::MarkPair {
            session: "terminal-2".into(),
            pending,
        };
        let first_pane = SessionOperation::Start {
            proposal: None,
            session: Session {
                id: "terminal-1".into(),
                endpoint: root.join("orbit.sock"),
            },
            directory: selected.clone(),
            command: LaunchCommand::InitialPane,
            tab: None,
        };
        // Fails when a pick commits although the pair's pending mark stays,
        // which a recovery would then read as a pending tab (eon-0nn1p.4): it
        // is refused before anything starts or changes.
        let mut operations = Vec::new();
        let refused = workspace
            .dispatch(
                "settle-fails",
                None,
                pick(&selected),
                prepared,
                |operation| {
                    operations.push(launch_effect(operation.clone()));
                    match operation {
                        SessionOperation::MarkPair { .. } => Err("cannot clear".into()),
                        _ => Ok(()),
                    }
                },
            )
            .unwrap_err();
        assert_eq!(refused.code, "terminal-start");
        assert!(
            refused.detail.ends_with("cannot clear"),
            "{}",
            refused.detail
        );
        assert_eq!(operations, [settle(false)]);
        assert_eq!(workspace.snapshot(), pending);
        // Fails when a pick whose first pane cannot start leaves its still
        // pending tab's pair unmarked.
        let mut operations = Vec::new();
        assert_eq!(
            workspace
                .dispatch("pick-fails", None, pick(&selected), prepared, |operation| {
                    operations.push(launch_effect(operation.clone()));
                    match operation {
                        SessionOperation::Start { .. } => Err("start failed".into()),
                        _ => Ok(()),
                    }
                })
                .unwrap_err()
                .code,
            "terminal-start"
        );
        assert_eq!(
            operations,
            [settle(false), first_pane.clone(), settle(true)]
        );
        assert_eq!(workspace.snapshot(), pending);
        // A mark that cannot be restored is named in the failure.
        let failure = workspace
            .dispatch(
                "restore-fails",
                None,
                pick(&selected),
                prepared,
                |operation| match operation {
                    SessionOperation::Start { .. } => Err("start failed".into()),
                    SessionOperation::MarkPair { pending: true, .. } => {
                        Err("cannot restore".into())
                    }
                    _ => Ok(()),
                },
            )
            .unwrap_err();
        assert_eq!(failure.detail, "start failed; cannot restore");
        assert_eq!(workspace.snapshot(), pending);
        let mut operations = Vec::new();
        workspace
            .dispatch("pick", None, pick(&selected), prepared, |operation| {
                operations.push(launch_effect(operation));
                Ok(())
            })
            .unwrap();
        assert_eq!(operations, [settle(false), first_pane]);
        let tab = &workspace.snapshot().tabs[0];
        assert!(!tab.pending);
        assert_eq!(tab.directory, selected.as_os_str().as_bytes());
        assert_eq!(tab.panes().count(), 1);
        assert_eq!(tab.popups, std::slice::from_ref(&pair));
        assert_eq!(tab.selected_popup, None);

        // A second, racing pick finds an established tab and only retargets it.
        workspace
            .dispatch("pick-again", None, pick(&root), prepared, |_| {
                panic!("a pick on an established tab started a terminal")
            })
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.panes().count(), 1);
        assert_eq!(tab.directory, root.as_os_str().as_bytes());
    }

    /// Closing a pending tab's pair is dismissal (EON-C18): the pair stays
    /// alive as the tab's hidden Files and the first pane starts at the tab
    /// directory; a pair that exits instead is dismissed too.
    #[test]
    fn dismissing_or_exiting_a_pending_pair_starts_the_first_pane() {
        for exited in [false, true] {
            let mut workspace = WorkspaceSet::pending(
                "/runtime".into(),
                "/start".into(),
                Some("/".into()),
                catalog(),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            let pair = workspace.snapshot().tabs[0].popups[0].clone();
            let mut operations = Vec::new();
            let operate = |operation| {
                operations.push(launch_effect(operation));
                Ok(())
            };
            if exited {
                workspace
                    .session_ended(&pair.session, SessionEnd::Exited, operate)
                    .unwrap();
            } else {
                workspace
                    .dispatch(
                        "hide",
                        None,
                        Action::DismissPopup(PopupTarget {
                            tab: "t1".into(),
                            instance: pair.id.clone(),
                        }),
                        prepared,
                        operate,
                    )
                    .unwrap();
            }
            let start = SessionOperation::Start {
                proposal: None,
                session: Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
                directory: "/start".into(),
                command: LaunchCommand::InitialPane,
                tab: None,
            };
            let tab = &workspace.snapshot().tabs[0];
            assert!(!tab.pending);
            assert_eq!(tab.directory, b"/start");
            assert_eq!(tab.panes().count(), 1);
            assert_eq!(tab.selected_popup, None);
            if exited {
                assert_eq!(operations, [start]);
                assert!(tab.popups.is_empty());
            } else {
                let settle = SessionOperation::MarkPair {
                    session: pair.session.clone(),
                    pending: false,
                };
                assert_eq!(operations, [settle, start]);
                assert_eq!(tab.popups, [pair]);
            }
        }
    }

    /// Fails when a dismissal commits a pending tab although its pair's
    /// pending mark stays (eon-0nn1p.4): the dismissal is refused before the
    /// pair hides or a pane starts, so the tab is unchanged (EON-C18).
    #[test]
    fn a_dismissal_whose_pair_stays_marked_changes_nothing() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/start".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let pending = workspace.snapshot();
        let pair = pending.tabs[0].popups[0].clone();
        let mut operations = Vec::new();
        let failure = workspace
            .dispatch(
                "hide",
                None,
                Action::DismissPopup(PopupTarget {
                    tab: "t1".into(),
                    instance: pair.id.clone(),
                }),
                prepared,
                |operation| {
                    operations.push(operation);
                    Err("cannot clear".into())
                },
            )
            .unwrap_err();
        assert_eq!(failure.code, "terminal-start");
        assert_eq!(
            operations,
            [SessionOperation::MarkPair {
                session: pair.session.clone(),
                pending: false,
            }]
        );
        assert_eq!(workspace.snapshot(), pending);
    }

    /// Fails when a dismissal whose first pane cannot start, and whose pair
    /// cannot be stopped either, leaves that pair without its pending mark: a
    /// recovery would then adopt it instead of stopping it (eon-0nn1p.4).
    #[test]
    fn a_pair_that_survives_a_failed_dismissal_keeps_its_mark() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/start".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let pair = workspace.snapshot().tabs[0].popups[0].clone();
        let mut operations = Vec::new();
        let failure = workspace
            .dispatch(
                "hide",
                None,
                Action::DismissPopup(PopupTarget {
                    tab: "t1".into(),
                    instance: pair.id.clone(),
                }),
                prepared,
                |operation| {
                    operations.push(operation.clone());
                    match operation {
                        SessionOperation::Start { .. } => Err("start failed".into()),
                        SessionOperation::Stop(_) => Err("stop failed".into()),
                        SessionOperation::MarkPair { .. } => Ok(()),
                        SessionOperation::RevealFiles { .. }
                        | SessionOperation::MoveFiles { .. } => {
                            unreachable!("no reveal was requested")
                        }
                    }
                },
            )
            .unwrap_err();
        assert_eq!(failure.code, "terminal-start");
        let mark = |pending| SessionOperation::MarkPair {
            session: pair.session.clone(),
            pending,
        };
        assert!(matches!(operations[1], SessionOperation::Start { .. }));
        assert_eq!(operations[0], mark(false));
        assert_eq!(operations[2], SessionOperation::Stop(pair.session.clone()));
        assert_eq!(operations[3..], [mark(true)]);
    }

    /// Fails when detachment names only the first pending pair whose mark
    /// stays: each refusal leaves a pair pending, and each is reported.
    #[test]
    fn detachment_reports_every_pair_it_cannot_commit() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        workspace
            .dispatch(
                "t2",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let failure = workspace
            .dismiss_pending_pairs(|operation| match operation {
                SessionOperation::MarkPair { session, .. } => Err(format!("{session} stays")),
                _ => Ok(()),
            })
            .unwrap_err();
        assert_eq!(failure.code, "terminal-start");
        assert!(
            failure.detail.contains("terminal-2 stays"),
            "{}",
            failure.detail
        );
        assert!(
            failure.detail.contains("terminal-3 stays"),
            "{}",
            failure.detail
        );
    }

    /// Detachment dismisses every pending pair in every workspace and keeps
    /// each alive (EON-C18).
    #[test]
    fn detachment_dismisses_every_pending_pair_and_keeps_it() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        for (id, action) in [
            ("t2", WorkspaceAction::CreateTab),
            (
                "s2",
                WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: false,
                },
            ),
        ] {
            workspace
                .dispatch(id, None, Action::Workspace(action), prepared, |_| Ok(()))
                .unwrap();
        }
        let mut operations = Vec::new();
        workspace
            .dismiss_pending_pairs(|operation| {
                operations.push(operation);
                Ok(())
            })
            .unwrap();
        let starts = operations
            .iter()
            .filter(|operation| matches!(operation, SessionOperation::Start { .. }))
            .count();
        let settled = operations
            .iter()
            .filter_map(|operation| match operation {
                SessionOperation::MarkPair {
                    session,
                    pending: false,
                } => Some(session.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(starts, 3);
        assert_eq!(settled, ["terminal-2", "terminal-3", "terminal-4"]);
        assert!(
            !operations
                .iter()
                .any(|operation| matches!(operation, SessionOperation::Stop(_)))
        );
        for snapshot in workspace.snapshots() {
            for tab in &snapshot.tabs {
                assert!(!tab.pending);
                assert_eq!(tab.panes().count(), 1);
                assert_eq!(tab.popups.len(), 1);
                assert_eq!(tab.selected_popup, None);
            }
        }
    }

    /// Alt+Z and Alt+Shift+Y both reach a pending tab's one pair, other
    /// entries stay refused there, and Alt+Z on a tab without a pair opens
    /// Files on quick search (EON-C18).
    #[test]
    fn project_and_files_invoke_the_tabs_one_pair() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let pair = workspace.snapshot().tabs[0].popups[0].clone();
        assert_eq!(
            workspace.pair(None, "t1", "project"),
            Some((pair.session.clone(), true))
        );
        assert_eq!(
            workspace.pair(None, "t1", "files"),
            Some((pair.session.clone(), true))
        );
        assert_eq!(workspace.pair(None, "t1", "agent"), None);
        assert_eq!(workspace.pair(None, "t9", "files"), None);
        let invoke = |entry: &str, expected: Option<&str>, intent| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: expected.map(Into::into),
            intent,
        };
        let refused = workspace
            .dispatch(
                "agent",
                None,
                invoke("agent", None, InvokeIntent::Toggle),
                prepared,
                |_| panic!("a pending tab opened a tool"),
            )
            .unwrap_err();
        assert_eq!(refused.code, "choose-directory-first");
        // Project's observed instance is the pair.
        assert_eq!(
            workspace
                .dispatch(
                    "stale",
                    None,
                    invoke("project", None, InvokeIntent::Focus),
                    prepared,
                    |_| Ok(()),
                )
                .unwrap_err()
                .code,
            "stale-popup"
        );
        let before = workspace.snapshot();
        for (id, entry) in [("focus-z", "project"), ("focus-y", "files")] {
            workspace
                .dispatch(
                    id,
                    None,
                    invoke(entry, Some(&pair.id), InvokeIntent::Focus),
                    prepared,
                    |_| panic!("focusing the pair started or stopped a terminal"),
                )
                .unwrap();
            assert_eq!(workspace.snapshot(), before);
        }
        // Toggling the shown pair closes it: dismissal.
        workspace
            .dispatch(
                "toggle-z",
                None,
                invoke("project", Some(&pair.id), InvokeIntent::Toggle),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert!(!tab.pending);
        assert_eq!(tab.selected_popup, None);
        assert_eq!(
            workspace.pair(None, "t1", "project"),
            Some((pair.session, false))
        );

        // On an established tab without a pair, Alt+Z opens Files on quick search.
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        for (entry, quick) in [("project", true), ("files", false)] {
            let mut launches = Vec::new();
            workspace
                .dispatch(
                    entry,
                    None,
                    invoke(entry, None, InvokeIntent::Toggle),
                    prepared,
                    |operation| {
                        launches.push(operation);
                        Ok(())
                    },
                )
                .unwrap();
            assert!(
                matches!(
                    &launches[..],
                    [SessionOperation::Start {
                        command: LaunchCommand::Files { quick: started, pending: false, .. },
                        ..
                    }] if *started == quick
                ),
                "{entry}: {launches:?}"
            );
            let tab = &workspace.snapshot().tabs[0];
            assert_eq!(tab.popups.len(), 1);
            assert_eq!(tab.popups[0].entry, FILES_ENTRY);
            let session = tab.popups[0].session.clone();
            workspace
                .session_ended(&session, SessionEnd::Exited, |_| Ok(()))
                .unwrap();
        }
    }

    #[test]
    fn files_keeps_its_terminal_across_retargets() {
        let root = TempDir::new();
        let next = root.join("next");
        fs::create_dir_all(&next).unwrap();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let invoke = |expected: Option<&str>| Action::InvokePopup {
            tab: "t1".into(),
            entry: "files".into(),
            expected_instance: expected.map(Into::into),
            intent: InvokeIntent::Toggle,
        };
        let mut started = Vec::new();
        workspace
            .dispatch("open", None, invoke(None), prepared, |operation| {
                started.push(operation);
                Ok(())
            })
            .unwrap();
        // A popup terminal names its owning tab for `EON_TAB`.
        assert!(matches!(
            started.as_slice(),
            [SessionOperation::Start { tab: Some(tab), .. }] if tab == "t1"
        ));
        let files = workspace.snapshot().tabs[0].popups[0].clone();
        workspace
            .dispatch("hide", None, invoke(Some(&files.id)), prepared, |_| Ok(()))
            .unwrap();
        workspace
            .dispatch(
                "retarget",
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: "t1".into(),
                    directory: next.as_os_str().as_bytes().to_vec(),
                }),
                prepared,
                |_| Err("retargeting keeps Files".into()),
            )
            .unwrap();
        workspace
            .dispatch("reopen", None, invoke(Some(&files.id)), prepared, |_| {
                Err("reopening keeps Files".into())
            })
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.popups, std::slice::from_ref(&files));
        assert_eq!(tab.selected_popup.as_ref(), Some(&files.id));
    }

    #[test]
    fn files_edits_a_file_in_a_new_helix_pane_of_its_tab() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        workspace
            .dispatch(
                "open",
                None,
                Action::InvokePopup {
                    tab: "t1".into(),
                    entry: "files".into(),
                    expected_instance: None,
                    intent: InvokeIntent::Toggle,
                },
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let files = workspace.snapshot().tabs[0].popups[0].clone();
        let edit = || b"/src/\xff.rs".to_vec();

        // An unavailable editor changes nothing.
        let before = workspace.snapshot();
        let failure = workspace
            .edit(
                "missing",
                Some(&files.session),
                edit(),
                |_, _, _, _| Err(action_error("edit-command", "no editor")),
                |_| Err("nothing starts".into()),
            )
            .unwrap_err();
        assert_eq!(failure.code, "edit-command");
        assert_eq!(workspace.snapshot(), before);

        let unavailable = workspace
            .edit(
                "no-live-editor",
                Some(&files.session),
                edit(),
                |_, _, _, _| {
                    Ok(super::super::editor::EditCommand::Reuse(
                        super::super::editor::ListenerKind::Neovim,
                    ))
                },
                |_| panic!("no terminal starts"),
            )
            .unwrap_err();
        assert_eq!(unavailable.code, "editor-unavailable");
        assert_eq!(workspace.snapshot(), before);

        let mut started = Vec::new();
        workspace
            .edit(
                "edit",
                Some(&files.session),
                edit(),
                |_, _, _, _| {
                    Ok(super::super::editor::EditCommand::Pane(PreparedCommand {
                        argv: vec!["editor".into()],
                        listener: None,
                    }))
                },
                |operation| {
                    started.push(operation);
                    Ok(())
                },
            )
            .unwrap();
        let [
            SessionOperation::Start {
                directory,
                command: LaunchCommand::Tool(argv),
                tab: None,
                ..
            },
        ] = started.as_slice()
        else {
            panic!("one editor pane starts: {started:?}");
        };
        assert_eq!(directory, &*root);
        assert_eq!(
            argv,
            &[
                "editor".into(),
                OsString::from_vec(b"/src/\xff.rs".to_vec())
            ]
        );
        // The editor is the tab's selected pane, and Files is hidden but kept.
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.panes().count(), 2);
        assert_eq!(tab.selected_pane.as_deref(), Some("p2"));
        assert_eq!(tab.popups, std::slice::from_ref(&files));
        assert_eq!(tab.selected_popup, None);
    }

    #[test]
    fn a_command_pane_runs_its_exact_argv_only_for_a_calling_terminal() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let command = || Action::CreatePane {
            tab: None,
            argv: vec![b"claude".to_vec(), b"prime \xff".to_vec()],
            focus: true,
        };
        let before = workspace.snapshot();

        // Without a calling terminal, or with an unavailable program, nothing
        // changes.
        let failure = workspace
            .dispatch("uncalled", None, command(), prepared, |_| {
                Err("nothing starts".into())
            })
            .unwrap_err();
        assert_eq!(failure.code, "caller-required");
        let failure = workspace
            .dispatch(
                "missing",
                Some("terminal-1"),
                command(),
                |_, _| Err("no claude".into()),
                |_| Err("nothing starts".into()),
            )
            .unwrap_err();
        assert_eq!(failure.code, "pane-command");
        assert_eq!(workspace.snapshot(), before);

        let mut started = Vec::new();
        workspace
            .dispatch(
                "run",
                Some("terminal-1"),
                command(),
                prepared,
                |operation| {
                    started.push(operation);
                    Ok(())
                },
            )
            .unwrap();
        let [
            SessionOperation::Start {
                directory,
                command: LaunchCommand::Tool(argv),
                ..
            },
        ] = started.as_slice()
        else {
            panic!("one command pane starts: {started:?}");
        };
        assert_eq!(directory, &*root);
        assert_eq!(
            argv,
            &["claude".into(), OsString::from_vec(b"prime \xff".to_vec())]
        );
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.panes().count(), 2);
        assert_eq!(tab.selected_pane.as_deref(), Some("p2"));
    }

    #[test]
    fn a_pick_parks_a_hidden_agent_as_the_first_pane_of_a_paneless_tab() {
        let root = TempDir::new();
        let next = root.join("next");
        fs::create_dir_all(&next).unwrap();
        let mut workspace = WorkspaceSet::with_recovered_sessions(
            root.clone(),
            root.clone(),
            Some(root.clone()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: root.join("orbit.sock"),
                },
            )],
            catalog(),
        )
        .unwrap();
        let invoke = |entry: &str, expected: Option<&str>| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: expected.map(Into::into),
            intent: InvokeIntent::Toggle,
        };
        workspace
            .dispatch("agent", None, invoke("agent", None), prepared, |_| Ok(()))
            .unwrap();
        let agent = workspace.snapshot().tabs[0].popups[0].clone();
        workspace
            .dispatch(
                "hide",
                None,
                invoke("agent", Some(&agent.id)),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        workspace
            .session_ended("terminal-1", SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        assert!(workspace.snapshot().tabs[0].columns.is_empty());
        workspace
            .dispatch("project", None, invoke("project", None), prepared, |_| {
                Ok(())
            })
            .unwrap();
        let project = workspace.snapshot().tabs[0]
            .popups
            .iter()
            .find(|popup| popup.entry == FILES_ENTRY)
            .unwrap()
            .clone();
        workspace
            .dispatch(
                "commit",
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: "t1".into(),
                    directory: next.as_os_str().as_bytes().to_vec(),
                }),
                prepared,
                |_| Err("parking starts and stops nothing".into()),
            )
            .unwrap();
        let tab = &workspace.snapshot().tabs[0];
        assert_eq!(tab.directory, next.as_os_str().as_bytes());
        assert_eq!(tab.popups, std::slice::from_ref(&project));
        let [column] = tab.columns.as_slice() else {
            panic!("the parked Agent is the tab's only column");
        };
        assert_eq!(column.panes.len(), 1);
        assert_eq!(column.panes[0].session, agent.session);
        assert_eq!(tab.selected_pane.as_ref(), Some(&column.panes[0].id));
    }

    #[test]
    fn new_tabs_start_at_home_and_reject_unavailable_home_without_mutation() {
        let root = TempDir::new();
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some(root.clone()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let initial = workspace.snapshot();
        let mut launches = Vec::new();
        workspace
            .dispatch(
                "new",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |operation| {
                    launches.push(operation);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(workspace.snapshot().tabs[0], initial.tabs[0]);
        assert_eq!(
            workspace.snapshot().tabs[1].directory,
            root.as_os_str().as_bytes()
        );
        assert!(
            matches!(&launches[..], [SessionOperation::Start { directory, command: LaunchCommand::Files { quick: true, pending: true, .. }, .. }] if directory == &*root)
        );

        let pair = workspace.snapshot().tabs[1].popups[0].session.clone();
        let error = workspace
            .session_ended(&pair, SessionEnd::Exited, |_| Err("start failed".into()))
            .unwrap_err();
        assert_eq!(error.code, "terminal-start");
        assert_eq!(workspace.snapshot(), initial);
        eon_workspace_protocol::v53::encode_response(
            &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(workspace.snapshot())),
        )
        .unwrap();

        for home in [None, Some("relative".into()), Some(root.join("missing"))] {
            workspace.workspaces[0].home = home;
            let before = workspace.snapshot();
            let error = workspace
                .dispatch(
                    "invalid",
                    None,
                    Action::Workspace(WorkspaceAction::CreateTab),
                    prepared,
                    |_| panic!("invalid home launched a terminal"),
                )
                .unwrap_err();
            assert_eq!(error.code, "invalid-directory");
            assert_eq!(workspace.snapshot(), before);
        }
    }

    #[test]
    fn a_keyless_project_still_leaves_a_pending_tab_its_pair() {
        let overridden = PopupKey::Overridden {
            default: Shortcut {
                modifiers: ALT,
                key: "KeyA".into(),
            },
            by: "agent".into(),
        };
        for (key, json_key) in [
            (
                PopupKey::Unbound,
                r#""keybinding":null,"overridden_by":null,"default_keybinding":null}"#,
            ),
            (
                overridden,
                r#""keybinding":null,"overridden_by":"agent","default_keybinding":"Alt+A"}"#,
            ),
        ] {
            let mut catalog = catalog();
            catalog.entries[0].shortcut = key.clone();
            let workspace = WorkspaceSet::pending(
                "/runtime".into(),
                "/".into(),
                Some("/".into()),
                catalog,
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            let state = workspace.snapshot();
            assert!(state.tabs[0].pending);
            assert_eq!(state.tabs[0].popups[0].entry, FILES_ENTRY);
            assert_eq!(state.entries[0].shortcut, key);
            assert!(human(&state).contains("entry=files label=Files key=Alt+Y "));
            assert!(
                json(&state).contains(&format!(r#"{{"id":"project","label":"Project",{json_key}"#))
            );
            assert!(json(&state).contains(
                r#"{"id":"agent","label":"Agent","keybinding":"Alt+A","overridden_by":null,"default_keybinding":null}"#
            ));
            eon_workspace_protocol::v53::encode_response(
                &eon_workspace_protocol::v53::Response::Snapshot(wire_snapshot(state)),
            )
            .unwrap();
        }
    }

    #[test]
    fn pending_tabs_keep_independent_pairs_and_close_only_the_selected_tab() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        workspace
            .dispatch(
                "new-t2",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let state = workspace.snapshot();
        assert_eq!(state.active_tab, "t2");
        assert_eq!(state.tabs.len(), 2);
        assert!(state.tabs.iter().all(|tab| tab.pending));
        assert_ne!(state.tabs[0].popups[0].id, state.tabs[1].popups[0].id);
        assert_ne!(
            state.tabs[0].popups[0].endpoint,
            state.tabs[1].popups[0].endpoint
        );
        let first = state.tabs[0].popups[0].clone();
        let second = state.tabs[1].popups[0].clone();

        workspace
            .dispatch(
                "focus-t1",
                None,
                Action::Workspace(WorkspaceAction::FocusId("t1".into())),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(
            workspace.prepare_close_tab("close-t1", None, "t1").unwrap(),
            std::slice::from_ref(&first.session)
        );
        workspace
            .session_ended(&first.session, SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(workspace.snapshot().active_tab, "t2");
        assert_eq!(workspace.snapshot().tabs[0].popups[0], second);
        assert!(
            workspace
                .dispatch(
                    "stale-t1",
                    None,
                    Action::Workspace(WorkspaceAction::SetTabDirectory {
                        tab: "t1".into(),
                        directory: b"/".to_vec(),
                    }),
                    prepared,
                    |_| Ok(()),
                )
                .is_err()
        );

        let before_failed_launch = workspace.snapshot();
        assert_eq!(
            workspace
                .dispatch(
                    "new-fails",
                    None,
                    Action::Workspace(WorkspaceAction::CreateTab),
                    prepared,
                    |_| Err("launch failed".into()),
                )
                .unwrap_err()
                .code,
            "popup-start"
        );
        assert_eq!(workspace.snapshot(), before_failed_launch);

        workspace
            .dispatch(
                "new-t3",
                None,
                Action::Workspace(WorkspaceAction::CreateTab),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        let third = workspace.snapshot().tabs[1].popups[0].clone();
        assert_eq!(
            workspace.prepare_close_tab("close-t3", None, "t3").unwrap(),
            std::slice::from_ref(&third.session)
        );
        workspace
            .session_ended(&third.session, SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(workspace.snapshot(), before_failed_launch);

        workspace
            .dispatch(
                "accept-t2",
                None,
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: "t2".into(),
                    directory: b"/".to_vec(),
                }),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
        assert!(!workspace.snapshot().tabs[0].pending);
        assert_eq!(workspace.snapshot().tabs[0].panes().count(), 1);
    }

    #[test]
    fn background_pending_pair_exit_keeps_the_selected_tab() {
        let mut workspace = WorkspaceSet::pending(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            catalog(),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        for number in 2..=3 {
            workspace
                .dispatch(
                    &format!("new-t{number}"),
                    None,
                    Action::Workspace(WorkspaceAction::CreateTab),
                    prepared,
                    |_| Ok(()),
                )
                .unwrap();
        }
        let second_pair = workspace.snapshot().tabs[1].popups[0].session.clone();
        workspace
            .session_ended(&second_pair, SessionEnd::Exited, |_| Ok(()))
            .unwrap();
        let snapshot = workspace.snapshot();
        assert_eq!(snapshot.active_tab, "t3");
        assert_eq!(
            snapshot
                .tabs
                .iter()
                .map(|tab| tab.id.as_str())
                .collect::<Vec<_>>(),
            ["t1", "t2", "t3"]
        );
        assert!(!snapshot.tabs[1].pending);
        assert!(snapshot.tabs[1].popups.is_empty());
        assert_eq!(snapshot.tabs[1].panes().count(), 1);
    }

    #[test]
    fn background_tab_close_preserves_foreground_state() {
        let setup = || {
            let mut set = WorkspaceSet::with_recovered_sessions(
                "/runtime".into(),
                "/".into(),
                Some("/".into()),
                vec![(
                    1,
                    Session {
                        id: "terminal-1".into(),
                        endpoint: "/runtime/orbit.sock".into(),
                    },
                )],
                catalog(),
            )
            .unwrap();
            let apply = |set: &mut WorkspaceSet, id: &str, caller: Option<&str>, action| {
                set.dispatch(id, caller, action, prepared, |_| Ok(()))
                    .unwrap();
            };
            apply(&mut set, "t1-p2", Some("terminal-1"), new_pane(false));
            apply(&mut set, "t1-git", Some("terminal-1"), invoke("t1", "git"));
            apply(
                &mut set,
                "t2",
                Some("terminal-1"),
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
            );
            apply(&mut set, "t2-col", None, Action::CreateColumn);
            apply(&mut set, "t2-agent", None, invoke("t2", "agent"));
            apply(
                &mut set,
                "t3",
                Some("terminal-1"),
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
            );
            apply(&mut set, "t3-git", None, invoke("t3", "git"));
            apply(
                &mut set,
                "focus-t2",
                None,
                Action::Workspace(WorkspaceAction::FocusId("t2".into())),
            );
            set
        };

        for (target, surviving) in [("t1", ["t2", "t3"]), ("t3", ["t1", "t2"])] {
            let mut set = setup();
            let before = set.snapshot();
            assert_eq!(before.active_tab, "t2");
            let active_before = before
                .tabs
                .iter()
                .find(|tab| tab.id == "t2")
                .unwrap()
                .clone();
            assert!(active_before.selected_popup.is_some());
            let target_tab = before.tabs.iter().find(|tab| tab.id == target).unwrap();
            let expected_sessions = target_tab
                .panes()
                .map(|pane| pane.session.clone())
                .chain(target_tab.popups.iter().map(|popup| popup.session.clone()))
                .collect::<Vec<_>>();
            assert!(expected_sessions.len() >= 2);
            let sessions = set
                .prepare_close_tab(&format!("close-{target}"), None, target)
                .unwrap();
            assert_eq!(sessions, expected_sessions);
            assert_eq!(set.snapshot(), before);
            for session in &sessions {
                set.session_ended(session, SessionEnd::Closed, |operation| {
                    assert!(
                        !matches!(operation, SessionOperation::Start { .. }),
                        "closing a background tab must not start a terminal: {operation:?}"
                    );
                    Ok(())
                })
                .unwrap();
            }
            let after = set.snapshot();
            assert_eq!(after.active_tab, "t2");
            assert_eq!(
                after
                    .tabs
                    .iter()
                    .map(|tab| tab.id.as_str())
                    .collect::<Vec<_>>(),
                surviving
            );
            assert_eq!(
                after.tabs.iter().find(|tab| tab.id == "t2").unwrap(),
                &active_before
            );
        }

        let mut set = setup();
        set.dispatch(
            "t4-pending",
            None,
            Action::Workspace(WorkspaceAction::CreateTab),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        set.dispatch(
            "refocus-t2",
            None,
            Action::Workspace(WorkspaceAction::FocusId("t2".into())),
            prepared,
            |_| Ok(()),
        )
        .unwrap();
        let before = set.snapshot();
        assert_eq!(before.active_tab, "t2");
        let active_before = before
            .tabs
            .iter()
            .find(|tab| tab.id == "t2")
            .unwrap()
            .clone();
        let pending_tab = before.tabs.iter().find(|tab| tab.id == "t4").unwrap();
        assert!(pending_tab.pending);
        let pair = pending_tab.popups[0].session.clone();
        let sessions = set.prepare_close_tab("close-t4", None, "t4").unwrap();
        assert_eq!(sessions, vec![pair.clone()]);
        assert_eq!(set.snapshot(), before);
        set.session_ended(&pair, SessionEnd::Closed, |operation| {
            assert!(
                !matches!(operation, SessionOperation::Start { .. }),
                "closing a pending background tab must not start a replacement pane: {operation:?}"
            );
            Ok(())
        })
        .unwrap();
        let after = set.snapshot();
        assert_eq!(after.active_tab, "t2");
        assert!(!after.tabs.iter().any(|tab| tab.id == "t4"));
        assert_eq!(
            after.tabs.iter().find(|tab| tab.id == "t2").unwrap(),
            &active_before
        );
    }

    #[test]
    fn pane_close_resolves_any_tab_without_selecting_it() {
        let setup = || {
            let mut set = WorkspaceSet::with_recovered_sessions(
                "/runtime".into(),
                "/".into(),
                Some("/".into()),
                vec![(
                    1,
                    Session {
                        id: "terminal-1".into(),
                        endpoint: "/runtime/orbit.sock".into(),
                    },
                )],
                catalog(),
            )
            .unwrap();
            let caller = "terminal-1".to_string();
            let apply = |set: &mut WorkspaceSet, id: &str, action_caller: Option<&str>, action| {
                set.dispatch(id, action_caller, action, prepared, |_| Ok(()))
                    .unwrap();
            };
            apply(
                &mut set,
                "t2",
                Some(&caller),
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
            );
            apply(&mut set, "t2-col", None, Action::CreateColumn);
            apply(&mut set, "t2-agent", None, invoke("t2", "agent"));
            apply(
                &mut set,
                "t3",
                Some(&caller),
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: Vec::new(),
                    focus: true,
                },
            );
            let t3_first_session = set
                .snapshot()
                .tabs
                .iter()
                .find(|tab| tab.id == "t3")
                .unwrap()
                .panes()
                .next()
                .unwrap()
                .session
                .clone();
            apply(&mut set, "t3-col2", None, Action::CreateColumn);
            apply(&mut set, "t3-p2", Some(&t3_first_session), new_pane(true));
            apply(
                &mut set,
                "focus-t2",
                None,
                Action::Workspace(WorkspaceAction::FocusId("t2".into())),
            );
            set.insert_pending(
                "/other".into(),
                Some("/other".into()),
                catalog(),
                prepared,
                |_| Ok(()),
            )
            .unwrap();
            let pair = set.workspaces[1].tabs[0].popups[0].session.id.clone();
            set.shown = 1;
            set.session_ended(&pair, SessionEnd::Exited, |_| Ok(()))
                .unwrap();
            set.shown = 0;
            set.recent_workspaces = VecDeque::from(["s1".into(), "s2".into()]);
            (set, caller)
        };

        for (close_expanded, with_caller) in [(false, true), (true, true), (true, false)] {
            let (mut set, caller) = setup();
            let before = set.snapshot();
            let recency_before = set.recent_workspaces.clone();
            assert_eq!(before.workspace, "s1");
            assert_eq!(before.active_workspace, "s1");
            assert_eq!(before.active_tab, "t2");
            let t3 = before.tabs.iter().find(|tab| tab.id == "t3").unwrap();
            assert_eq!(t3.columns.len(), 2);
            assert_eq!(t3.columns[0].panes.len(), 2);
            assert_eq!(t3.columns[1].panes.len(), 1);
            let collapsed = &t3.columns[0].panes[0];
            let expanded = &t3.columns[0].panes[1];
            assert_eq!(t3.columns[0].expanded, expanded.id);
            let (target, survivor) = if close_expanded {
                (expanded.clone(), collapsed.clone())
            } else {
                (collapsed.clone(), expanded.clone())
            };
            let request_caller = with_caller.then_some(caller.as_str());
            let (sessions, final_tab) = set
                .prepare_close_pane("close-pane", request_caller, &target.id)
                .unwrap();
            assert!(!final_tab);
            assert_eq!(sessions, vec![target.session.clone()]);
            assert_eq!(set.snapshot(), before);
            set.session_ended(&target.session, SessionEnd::Closed, |operation| {
                assert!(!matches!(operation, SessionOperation::Start { .. }));
                Ok(())
            })
            .unwrap();
            let after = set.snapshot();
            assert_eq!(after.workspace, "s1");
            assert_eq!(after.active_workspace, "s1");
            assert_eq!(set.recent_workspaces, recency_before);
            assert_eq!(after.active_tab, "t2");
            assert_eq!(after.tabs[0], before.tabs[0]);
            assert_eq!(after.tabs[1], before.tabs[1]);
            let after_t3 = after.tabs.iter().find(|tab| tab.id == "t3").unwrap();
            assert_eq!(after_t3.columns.len(), 2);
            assert_eq!(after_t3.columns[0].panes.len(), 1);
            assert_eq!(after_t3.columns[0].panes[0].id, survivor.id);
            assert_eq!(after_t3.columns[0].expanded, survivor.id);
            assert_eq!(
                after_t3.selected_pane.as_deref(),
                Some(survivor.id.as_str())
            );
        }
    }

    #[test]
    fn background_close_retains_popup_and_last_pane_guards() {
        let mut set = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            vec![(
                1,
                Session {
                    id: "terminal-1".into(),
                    endpoint: "/runtime/orbit.sock".into(),
                },
            )],
            catalog(),
        )
        .unwrap();
        let apply = |set: &mut WorkspaceSet, id: &str, caller: Option<&str>, action| {
            set.dispatch(id, caller, action, prepared, |_| Ok(()))
                .unwrap();
        };
        let new_pane = |set: &mut WorkspaceSet, id: &str| {
            apply(set, id, Some("terminal-1"), new_pane(false));
            set.snapshot().tabs[0].panes().last().unwrap().clone()
        };
        // t1 shows Git over p1, and the active t2 shows Agent over its pane.
        apply(&mut set, "t1-git", None, invoke("t1", "git"));
        apply(
            &mut set,
            "t2",
            None,
            Action::LaunchTab {
                directory: b"/".to_vec(),
                argv: Vec::new(),
                focus: true,
            },
        );
        apply(&mut set, "t2-agent", None, invoke("t2", "agent"));
        let snapshot = set.snapshot();
        assert_eq!(snapshot.active_tab, "t2");
        let pane_caller = snapshot.tabs[1].panes().next().unwrap().session.clone();
        let popup_caller = snapshot.tabs[1].popups[0].session.clone();
        let git = snapshot.tabs[0].selected_popup.clone().unwrap();

        // Under t1's popup, a validated pane or popup terminal of another tab
        // may close a pane that is not the last; Alt+W, with no caller, may not.
        let before = set.snapshot();
        for (id, caller) in [
            ("pane-caller", &pane_caller),
            ("popup-caller", &popup_caller),
        ] {
            let pane = new_pane(&mut set, &format!("{id}-pane"));
            let covered = set.snapshot();
            let refused = set
                .prepare_close_pane(&format!("{id}-alt-w"), None, &pane.id)
                .unwrap_err();
            assert_eq!(
                (refused.code.as_str(), refused.detail.as_str()),
                ("unavailable", "close the popup before closing a pane")
            );
            assert_eq!(set.snapshot(), covered);
            assert_eq!(
                set.prepare_close_pane(&format!("{id}-close"), Some(caller), &pane.id)
                    .unwrap(),
                (vec![pane.session.clone()], false)
            );
            set.session_ended(&pane.session, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
            // The active tab, both popups and every selection are as they were.
            assert_eq!(set.snapshot(), before);
            assert_eq!(set.snapshot().tabs[0].selected_popup.as_ref(), Some(&git));
        }

        // Keep-alive coverage admits the exact last pane from either caller.
        for (request, caller) in [
            ("last-from-pane", &pane_caller),
            ("last-from-popup", &popup_caller),
        ] {
            assert_eq!(
                set.prepare_close_pane(request, Some(caller), "p1").unwrap(),
                (vec!["terminal-1".to_owned()], false)
            );
            assert_eq!(set.snapshot(), before);
        }

        // With Git hidden, t1's last pane closes and t1 stays with only its
        // keep-alive popup, while t2 stays active and unchanged. Only the
        // active tab's popup toggles, so t1 is shown for that and left again.
        let focus = |id: &str| Action::Workspace(WorkspaceAction::FocusId(id.into()));
        apply(&mut set, "show-t1", None, focus("t1"));
        apply(
            &mut set,
            "hide-git",
            None,
            Action::InvokePopup {
                tab: "t1".into(),
                entry: "git".into(),
                expected_instance: Some(git.clone()),
                intent: InvokeIntent::Toggle,
            },
        );
        apply(&mut set, "show-t2", None, focus("t2"));
        assert_eq!(set.snapshot().tabs[0].selected_popup, None);
        assert_eq!(set.snapshot().tabs[1], before.tabs[1]);
        assert_eq!(
            set.prepare_close_pane("t1-last", None, "p1").unwrap(),
            (vec!["terminal-1".to_owned()], false)
        );
        set.session_ended("terminal-1", SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        let snapshot = set.snapshot();
        assert_eq!(snapshot.active_tab, "t2");
        assert_eq!(snapshot.tabs[1], before.tabs[1]);
        assert_eq!(snapshot.tabs[0].panes().count(), 0);
        assert_eq!(snapshot.tabs[0].popups, before.tabs[0].popups);
        assert_eq!(snapshot.tabs[0].selected_popup.as_ref(), Some(&git));

        // Once t2 is the sole tab, preparing its last pane changes nothing.
        let popup_only = set.prepare_close_tab("close-t1", None, "t1").unwrap();
        assert_eq!(popup_only, [before.tabs[0].popups[0].session.clone()]);
        set.session_ended(&popup_only[0], SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        let agent = set.snapshot().tabs[0].popups[0].id.clone();
        apply(
            &mut set,
            "hide-agent",
            None,
            Action::InvokePopup {
                tab: "t2".into(),
                entry: "agent".into(),
                expected_instance: Some(agent),
                intent: InvokeIntent::Toggle,
            },
        );
        let sole = set.snapshot();
        let t2_pane = sole.tabs[0].panes().next().unwrap().clone();
        assert_eq!(
            set.prepare_close_pane("close-sole-pane", None, &t2_pane.id)
                .unwrap(),
            (vec![t2_pane.session], true)
        );
        assert_eq!(set.snapshot(), sole);
    }

    #[test]
    fn tab_switch_selects_a_callers_tab_as_a_click_does_without_showing_its_session() {
        let mut set = two_workspace_set(|_| Ok(()));
        let apply = |set: &mut WorkspaceSet, id: &str, caller: Option<&str>, action| {
            set.dispatch(id, caller, action, prepared, |_| Ok(()))
        };
        let switch = |tab: &str| Action::Workspace(WorkspaceAction::FocusId(tab.into()));
        let callers = [0, 1].map(|index| {
            set.workspaces[index].tabs[0].columns[0].panes[0]
                .session
                .id
                .clone()
        });
        // Each session gets a second tab showing its Agent, then its first
        // tab is active again, with the caller's pane in it.
        for (index, caller) in callers.iter().enumerate() {
            let caller = Some(caller.as_str());
            let launch = Action::LaunchTab {
                directory: b"/".to_vec(),
                argv: Vec::new(),
                focus: true,
            };
            apply(&mut set, &format!("launch-{index}"), caller, launch).unwrap();
            let [first, second] = [0, 1].map(|tab| set.workspaces[index].tabs[tab].id.clone());
            apply(
                &mut set,
                &format!("agent-{index}"),
                caller,
                invoke(&second, "agent"),
            )
            .unwrap();
            apply(&mut set, &format!("back-{index}"), caller, switch(&first)).unwrap();
        }

        for (index, caller) in callers.iter().enumerate() {
            let before = set.clone();
            let second = before.workspaces[index].tabs[1].id.clone();
            let request = format!("switch-{index}");
            apply(&mut set, &request, Some(caller), switch(&second)).unwrap();
            // Only the caller's session's active tab moves: the Agent the
            // tab showed stays shown and the shown session stays shown.
            let mut expected = before.workspaces.clone();
            expected[index].active = 1;
            assert_eq!(set.workspaces, expected);
            assert_eq!(set.shown, 0);
            assert!(set.workspaces[index].tabs[1].selected_popup.is_some());
            if index == 0 {
                // A click on the shown session's tab has the same result.
                let mut clicked = before.clone();
                apply(&mut clicked, &request, None, switch(&second)).unwrap();
                assert_eq!(clicked.workspaces, set.workspaces);
            }
        }

        // The active tab is a harmless no-op; another session's tab or a
        // dead one fails as unknown-tab and changes nothing.
        let before = set.clone();
        let active = set.workspaces[0].tabs[1].id.clone();
        apply(&mut set, "again", Some(&callers[0]), switch(&active)).unwrap();
        assert_eq!(set.workspaces, before.workspaces);
        let foreign = set.workspaces[1].tabs[0].id.clone();
        for (id, tab) in [("foreign", foreign.as_str()), ("dead", "t99")] {
            let failure = apply(&mut set, id, Some(&callers[0]), switch(tab)).unwrap_err();
            assert_eq!(failure.code, "unknown-tab", "{tab}");
            assert_eq!(set.workspaces, before.workspaces);
            assert_eq!(set.shown, 0);
        }
    }

    #[test]
    fn hidden_callers_close_only_their_workspace_without_showing_it() {
        let mut set = two_workspace_set(|_| Ok(()));
        let s1_caller = set.workspaces[0].tabs[0].columns[0].panes[0]
            .session
            .id
            .clone();
        let s2_caller = set.workspaces[1].tabs[0].columns[0].panes[0]
            .session
            .id
            .clone();
        let apply = |set: &mut WorkspaceSet, id: &str, caller: Option<&str>, action| {
            set.dispatch(id, caller, action, prepared, |_| Ok(()))
                .unwrap();
        };
        // Give s2 a second tab (background) and a second pane on its first tab.
        apply(&mut set, "s2-p2", Some(&s2_caller), new_pane(false));
        apply(
            &mut set,
            "s2-bg-tab",
            Some(&s2_caller),
            Action::LaunchTab {
                directory: b"/".to_vec(),
                argv: Vec::new(),
                focus: false,
            },
        );
        // s2 keeps a hidden Agent; the shown s1 shows its own Agent.
        let s2_tab0 = set.workspaces[1].tabs[0].id.clone();
        apply(
            &mut set,
            "s2-agent",
            Some(&s2_caller),
            invoke(&s2_tab0, "agent"),
        );
        let s2_agent = set.workspaces[1].tabs[0].popups[0].clone();
        apply(
            &mut set,
            "s2-agent-hide",
            Some(&s2_caller),
            Action::InvokePopup {
                tab: s2_tab0.clone(),
                entry: "agent".into(),
                expected_instance: Some(s2_agent.id.clone()),
                intent: InvokeIntent::Toggle,
            },
        );
        set.shown = 0;
        let s1_tab0 = set.workspaces[0].tabs[0].id.clone();
        apply(&mut set, "s1-agent", None, invoke(&s1_tab0, "agent"));
        assert!(set.snapshot().tabs[0].selected_popup.is_some());
        let shown_before = set.workspaces[0].clone();
        let recency_before = set.recent_workspaces.clone();
        let s1_tab = set.workspaces[0].tabs[0].id.clone();
        let s1_pane = set.workspaces[0].tabs[0].columns[0].panes[0].id.clone();
        let s2_bg_tab = set.workspaces[1].tabs[1].id.clone();
        let s2_second_pane = set.workspaces[1].tabs[0].columns[0].panes[1].id.clone();
        let s2_second_pane_session = set.workspaces[1].tabs[0].columns[0].panes[1]
            .session
            .id
            .clone();

        // A caller in s1 (or None) attempting to close a tab or pane in s2 fails with unknown-tab / unknown-pane.
        let before = set.clone();
        for caller in [Some(s1_caller.as_str()), None] {
            assert_eq!(
                set.prepare_close_tab("s1-to-s2-tab", caller, &s2_bg_tab)
                    .unwrap_err()
                    .code,
                "unknown-tab"
            );
            assert_eq!(
                set.prepare_close_pane("s1-to-s2-pane", caller, &s2_second_pane)
                    .unwrap_err()
                    .code,
                "unknown-pane"
            );
            assert_eq!(set, before);
        }

        // A caller in s2 attempting to close a tab or pane in s1 fails with unknown-tab / unknown-pane.
        assert_eq!(
            set.prepare_close_tab("s2-to-s1-tab", Some(&s2_caller), &s1_tab)
                .unwrap_err()
                .code,
            "unknown-tab"
        );
        assert_eq!(
            set.prepare_close_pane("s2-to-s1-pane", Some(&s2_caller), &s1_pane)
                .unwrap_err()
                .code,
            "unknown-pane"
        );
        assert_eq!(set, before);

        // A caller in s2 closes a pane and a background tab in s2 without showing s2 or changing s1 or recency.
        let pane_sessions = set
            .prepare_close_pane("s2-close-pane", Some(&s2_caller), &s2_second_pane)
            .unwrap();
        assert_eq!(pane_sessions, (vec![s2_second_pane_session.clone()], false));
        set.session_ended(&s2_second_pane_session, SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(set.shown, 0);
        assert_eq!(set.snapshot().active_workspace, "s1");
        assert_eq!(set.snapshot().active_tab, s1_tab);
        assert_eq!(set.recent_workspaces, recency_before);
        assert_eq!(set.workspaces[1].tabs[0].panes().count(), 1);

        let tab_sessions = set
            .prepare_close_tab("s2-close-tab", Some(&s2_caller), &s2_bg_tab)
            .unwrap();
        assert_eq!(tab_sessions.len(), 1);
        set.session_ended(&tab_sessions[0], SessionEnd::Closed, |_| Ok(()))
            .unwrap();
        assert_eq!(set.shown, 0);
        assert_eq!(set.snapshot().active_workspace, "s1");
        assert_eq!(set.snapshot().active_tab, s1_tab);
        assert_eq!(set.recent_workspaces, recency_before);
        assert_eq!(set.workspaces[1].tabs.len(), 1);
        assert_eq!(set.workspaces[0], shown_before);

        // Closing the whole hidden s2 stops its popup too. The last pane is
        // a separate target. Only s2 goes, and s1 stays shown and unchanged.
        let s2_pane = set.workspaces[1].tabs[0].columns[0].panes[0].id.clone();
        let final_sessions = vec![s2_caller.clone(), s2_agent.session.id.clone()];
        let unchanged = set.clone();
        assert_eq!(
            set.prepare_close_tab("s2-final-tab", Some(&s2_caller), &s2_tab0)
                .unwrap(),
            final_sessions
        );
        assert_eq!(
            set.prepare_close_pane("s2-final-pane", Some(&s2_caller), &s2_pane)
                .unwrap(),
            (vec![s2_caller.clone()], true)
        );
        assert_eq!(set.workspaces, unchanged.workspaces);
        for session in &final_sessions {
            set.session_ended(session, SessionEnd::Closed, |_| Ok(()))
                .unwrap();
        }
        assert_eq!(set.workspaces.len(), 1);
        assert_eq!(set.shown, 0);
        assert_eq!(set.workspaces[0], shown_before);
        assert_eq!(set.snapshot().active_workspace, "s1");
    }

    #[test]
    fn keys_json_and_human_project_effective_keymap() {
        use eon_workspace_protocol::shortcuts::{
            ALT, KeyChord, OverrideSource, Platform, ReservedChords, ViewerGroup, ViewerRow,
            effective_keymap,
        };

        // Compact full-schema literal expectation covering every field, explicit nulls, and ordering.
        let compact = EffectiveKeymap {
            platform: Platform::Linux,
            sidebar: Sidebar::Closed,
            number_keys: false,
            running: true,
            groups: vec![
                ViewerGroup {
                    title: "Navigate".into(),
                    rows: vec![ViewerRow {
                        shortcut: "Ctrl+Tab / Ctrl+Shift+Tab".into(),
                        label: "Select the next or previous tab".into(),
                    }],
                },
                ViewerGroup {
                    title: "Tabs and panes".into(),
                    rows: vec![ViewerRow {
                        shortcut: "Alt+M".into(),
                        label: "Create pane (overridden by Pane Override)".into(),
                    }],
                },
            ],
            bindings: vec![
                EffectiveBinding {
                    action: "open_link",
                    group: "Host",
                    label: "Open link",
                    display: Some("Ctrl+click".into()),
                    chords: vec![KeyChord {
                        config: None,
                        display: "Ctrl+click".into(),
                    }],
                    source: "default",
                    overridden_by: Vec::new(),
                },
                EffectiveBinding {
                    action: "quit",
                    group: "Host",
                    label: "Quit: close the window, stop its terminals",
                    display: Some("Command+Q".into()),
                    chords: vec![KeyChord {
                        config: Some("Super+Q".into()),
                        display: "Command+Q".into(),
                    }],
                    source: "default",
                    overridden_by: vec![OverrideSource {
                        config: Some("Alt+Shift+Q".into()),
                        display: "Option+Shift+Q".into(),
                        kind: "popup",
                        id: "pane-maker".into(),
                        label: "Pane Override".into(),
                    }],
                },
                EffectiveBinding {
                    action: "create_pane",
                    group: "Tabs and panes",
                    label: "Create pane",
                    display: None,
                    chords: Vec::new(),
                    source: "overridden",
                    overridden_by: vec![OverrideSource {
                        config: Some("Alt+M".into()),
                        display: "Alt+M".into(),
                        kind: "popup",
                        id: "pane-maker".into(),
                        label: "Pane Override".into(),
                    }],
                },
            ],
            popups: vec![
                EffectivePopup {
                    id: "pane-maker".into(),
                    label: "Pane Override".into(),
                    keybinding: Some("Alt+M".into()),
                    display: Some("Alt+M".into()),
                    default_keybinding: None,
                    default_display: None,
                    overridden_by: None,
                    overridden_by_label: None,
                    source: "bound",
                },
                EffectivePopup {
                    id: "agent".into(),
                    label: "Agent".into(),
                    keybinding: None,
                    display: None,
                    default_keybinding: Some("Alt+Shift+L".into()),
                    default_display: Some("Alt+Shift+L".into()),
                    overridden_by: Some("pane-maker".into()),
                    overridden_by_label: Some("Pane Override".into()),
                    source: "overridden",
                },
                EffectivePopup {
                    id: "silent".into(),
                    label: "Silent Tool".into(),
                    keybinding: None,
                    display: None,
                    default_keybinding: None,
                    default_display: None,
                    overridden_by: None,
                    overridden_by_label: None,
                    source: "unbound",
                },
            ],
            reserved: ReservedChords {
                strict: vec![ReservedChord {
                    action: "toggle_viewer",
                    config: "Alt+/".into(),
                    display: "Alt+/".into(),
                }],
                focus: vec![ReservedChord {
                    action: "focus_left",
                    config: "Alt+H".into(),
                    display: "Alt+H".into(),
                }],
            },
        };
        let compact_parsed: serde_json::Value =
            serde_json::from_str(&keys_json("g1-test", Some("work"), &compact, true)).unwrap();
        assert_eq!(
            compact_parsed,
            serde_json::json!({
                "schema_version": 1,
                "generation": "g1-test",
                "window": "work",
                "platform": "linux",
                "sidebar": "closed",
                "number_keys": false,
                "number_keys_source": "config",
                "running": true,
                "input_locked": true,
                "groups": [
                    {
                        "title": "Navigate",
                        "rows": [
                            { "shortcut": "Ctrl+Tab / Ctrl+Shift+Tab", "label": "Select the next or previous tab" }
                        ]
                    },
                    {
                        "title": "Tabs and panes",
                        "rows": [
                            { "shortcut": "Alt+M", "label": "Create pane (overridden by Pane Override)" }
                        ]
                    }
                ],
                "bindings": [
                    {
                        "action": "open_link",
                        "group": "Host",
                        "label": "Open link",
                        "display": "Ctrl+click",
                        "chords": [{ "config": null, "display": "Ctrl+click" }],
                        "source": "default",
                        "overridden_by": []
                    },
                    {
                        "action": "quit",
                        "group": "Host",
                        "label": "Quit: close the window, stop its terminals",
                        "display": "Command+Q",
                        "chords": [{ "config": "Super+Q", "display": "Command+Q" }],
                        "source": "default",
                        "overridden_by": [{
                            "config": "Alt+Shift+Q",
                            "display": "Option+Shift+Q",
                            "kind": "popup",
                            "id": "pane-maker",
                            "label": "Pane Override"
                        }]
                    },
                    {
                        "action": "create_pane",
                        "group": "Tabs and panes",
                        "label": "Create pane",
                        "display": null,
                        "chords": [],
                        "source": "overridden",
                        "overridden_by": [{
                            "config": "Alt+M",
                            "display": "Alt+M",
                            "kind": "popup",
                            "id": "pane-maker",
                            "label": "Pane Override"
                        }]
                    }
                ],
                "popups": [
                    {
                        "id": "pane-maker",
                        "label": "Pane Override",
                        "keybinding": "Alt+M",
                        "display": "Alt+M",
                        "default_keybinding": null,
                        "default_display": null,
                        "overridden_by": null,
                        "overridden_by_label": null,
                        "source": "bound"
                    },
                    {
                        "id": "agent",
                        "label": "Agent",
                        "keybinding": null,
                        "display": null,
                        "default_keybinding": "Alt+Shift+L",
                        "default_display": "Alt+Shift+L",
                        "overridden_by": "pane-maker",
                        "overridden_by_label": "Pane Override",
                        "source": "overridden"
                    },
                    {
                        "id": "silent",
                        "label": "Silent Tool",
                        "keybinding": null,
                        "display": null,
                        "default_keybinding": null,
                        "default_display": null,
                        "overridden_by": null,
                        "overridden_by_label": null,
                        "source": "unbound"
                    }
                ],
                "reserved": {
                    "strict": [{ "action": "toggle_viewer", "config": "Alt+/", "display": "Alt+/" }],
                    "focus": [{ "action": "focus_left", "config": "Alt+H", "display": "Alt+H" }]
                }
            })
        );

        let entries = vec![
            SnapshotEntry {
                id: "pane-maker".into(),
                label: "Pane Override".into(),
                shortcut: PopupKey::Bound(Shortcut {
                    modifiers: ALT,
                    key: "KeyM".into(),
                }),
            },
            SnapshotEntry {
                id: "agent".into(),
                label: "Agent".into(),
                shortcut: PopupKey::Overridden {
                    default: Shortcut {
                        modifiers: ALT | eon_workspace_protocol::v53::SHIFT,
                        key: "KeyL".into(),
                    },
                    by: "pane-maker".into(),
                },
            },
            SnapshotEntry {
                id: "silent".into(),
                label: "Silent Tool".into(),
                shortcut: PopupKey::Unbound,
            },
        ];
        let keymap = effective_keymap(
            Platform::Linux,
            &entries,
            Sidebar::Closed,
            true,
            false,
            Default::default(),
            (
                &crate::fixtures::input_lock(),
                &crate::fixtures::input_lock(),
            ),
        );
        let generation = format!("g1-{:032x}", 7);
        let expected_window = format!("w-{generation}");
        let parsed: serde_json::Value =
            serde_json::from_str(&keys_json(&generation, None, &keymap, false)).unwrap();
        assert_eq!(
            parsed.as_object().unwrap().get("window"),
            Some(&serde_json::json!(expected_window))
        );
        let group_titles: Vec<&str> = parsed["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["title"].as_str().unwrap())
            .collect();
        assert_eq!(
            group_titles,
            ["Navigate", "Tabs and panes", "Projects and tools", "Host"]
        );
        let binding_actions: Vec<&str> = parsed["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|binding| binding["action"].as_str().unwrap())
            .collect();
        assert_eq!(
            binding_actions,
            [
                "next_tab",
                "previous_tab",
                "focus_left",
                "focus_right",
                "focus_up",
                "focus_down",
                "focus_tab_position",
                "next_attention",
                "previous_attention",
                "toggle_inbox",
                "cycle_focus",
                "return_to_terminal",
                "traverse_chrome_left",
                "traverse_chrome_right",
                "traverse_chrome_up",
                "traverse_chrome_down",
                "create_pane",
                "create_column",
                "create_tab",
                "close_tab",
                "close_pane",
                "toggle_zoom",
                "move_tab_left",
                "move_tab_right",
                "move_pane_left",
                "move_pane_right",
                "move_pane_up",
                "move_pane_down",
                "new_window",
                "detach",
                "quit",
                "toggle_viewer",
                "toggle_hints",
                "toggle_sidebar",
                "copy",
                "paste",
                "open_link",
                "toggle_input_lock",
            ]
        );
        assert_eq!(
            parsed["bindings"][16],
            serde_json::json!({
                "action": "create_pane",
                "group": "Tabs and panes",
                "label": "Create pane",
                "display": null,
                "chords": [],
                "source": "overridden",
                "overridden_by": [{
                    "config": "Alt+M",
                    "display": "Alt+M",
                    "kind": "popup",
                    "id": "pane-maker",
                    "label": "Pane Override"
                }]
            })
        );
        assert_eq!(parsed["popups"], compact_parsed["popups"]);
        let strict_actions: Vec<&str> = parsed["reserved"]["strict"]
            .as_array()
            .unwrap()
            .iter()
            .map(|chord| chord["action"].as_str().unwrap())
            .collect();
        assert_eq!(strict_actions.len(), 11);
        assert_eq!(strict_actions[0], "focus_tab_position");
        assert_eq!(strict_actions[10], "toggle_viewer");
        let focus_actions: Vec<&str> = parsed["reserved"]["focus"]
            .as_array()
            .unwrap()
            .iter()
            .map(|chord| chord["action"].as_str().unwrap())
            .collect();
        assert_eq!(
            focus_actions,
            ["focus_left", "focus_right", "focus_up", "focus_down"]
        );

        let human = keys_human(&generation, None, &keymap, false);
        let header = human.lines().next().unwrap();
        let window = header
            .split_whitespace()
            .find_map(|t| t.strip_prefix("window="))
            .unwrap();
        assert_eq!(window, expected_window, "{header}");
        assert!(crate::windows::window_id_argument(std::ffi::OsStr::new(window)).is_ok());
        assert!(human.starts_with(&format!(
            "window={expected_window} generation={generation} platform=linux sidebar=closed number_keys=false number_keys_source=config running=true input_locked=false\n"
        )));
        assert!(human.contains("Unbound popups\n"));
        assert!(human.contains("silent"));
        assert!(human.contains("Reserved (strict)\n"));
        assert!(human.contains("Reserved (focus)\n"));
    }
}
