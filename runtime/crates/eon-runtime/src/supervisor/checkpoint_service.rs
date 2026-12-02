//! Service independent control operations while a top-level topology write is in flight.
use super::*;
use crate::checkpoint::{
    Core,
    recovery::{Error, ObservedCheckpoint},
};
use crate::control::{Client, finish_client};

struct StartClients<'a> {
    request_id: Option<&'a str>,
    served: bool,
    // At most one entry per bounded, existing tab.
    focus: Vec<(String, String)>,
}

impl SupervisorState {
    pub(super) fn with_workspace_operations<R>(
        &mut self,
        inputs: &Inputs,
        config: &Path,
        can_start: bool,
        request_id: Option<&str>,
        apply: impl FnOnce(
            &mut WorkspaceSet,
            &mut dyn FnMut(SessionOperation) -> Result<(), String>,
        ) -> R,
    ) -> R {
        let mut working = self
            .workspaces
            .take()
            .expect("operation has a workspace owner");
        let interactive = can_start && self.start_pump.checkpoint_enabled();
        if interactive {
            self.workspaces = Some(working.clone());
        }
        let mut clients = StartClients {
            request_id,
            served: false,
            focus: Vec::new(),
        };
        let result = apply(&mut working, &mut |op| {
            self.operate_while_serving(inputs, config, op, &mut clients)
        });
        if let Some(served) = self.workspaces.take()
            && clients.served
        {
            working.merge_start_clients(&served, &clients.focus);
        }
        self.workspaces = Some(working);
        result
    }

    fn operate_while_serving(
        &mut self,
        inputs: &Inputs,
        config: &Path,
        op: SessionOperation,
        clients: &mut StartClients<'_>,
    ) -> Result<(), String> {
        let mut prepared = None;
        if self.workspaces.is_some()
            && self.start_pump.checkpoint_enabled()
            && let SessionOperation::Start {
                session,
                proposal: Some(proposal),
                ..
            } = &op
        {
            let id = request_id();
            if let Some(core) =
                self.start_pump
                    .start_intent_core(proposal, &self.sessions, &session.id, &id)?
            {
                let result = self.publish_start(inputs, config, core, proposal, clients);
                self.start_pump.finish_start_intent(proposal, result)?;
            }
            prepared = Some((session.id.clone(), id, proposal.clone()));
        }
        let venus = self.presentation_name();
        apply_session_operation(
            inputs,
            config,
            &self.log,
            &self.component_generation,
            &mut self.sessions,
            &mut self.failed_starts,
            &mut self.start_pump,
            &mut self.initial_child,
            &mut self.editor_sockets,
            op,
            PairStart::Later,
            venus,
            prepared.as_ref().map(|(_, run, _)| run.as_str()),
        )?;
        if let Some((terminal, run, proposal)) = prepared {
            let result = self
                .start_pump
                .confirmation_core(&terminal, &run)
                .and_then(|core| {
                    core.map_or(Ok(()), |core| {
                        self.publish_start(inputs, config, core, &proposal, clients)
                    })
                });
            if let Err(error) = result {
                self.start_pump.confirmation_failed(&terminal, error);
            }
        }
        Ok(())
    }

    fn publish_start(
        &mut self,
        inputs: &Inputs,
        config: &Path,
        mut core: crate::checkpoint::Core,
        proposal: &crate::workspace::StartProposal,
        clients: &mut StartClients<'_>,
    ) -> Result<(), Error> {
        self.start_pump.begin_checkpoint(&mut core, None)?;
        let mut visible = self.workspaces.take().unwrap();
        self.workspaces = Some(visible.with_proposal(proposal));
        let result = self.wait_publication(
            inputs,
            Some(config),
            &core,
            Some(&mut visible),
            Some(clients),
        );
        self.workspaces = Some(visible);
        result
    }

    /// Registry and process effects may precede a normal structural publication.
    /// Reconcile the prior uncertain rename before admitting any of those effects.
    pub(super) fn confirm_before_change(
        &mut self,
        inputs: &Inputs,
        config: &Path,
        request: &Request,
        effects: admission::Effects,
    ) -> Result<(), Failure> {
        if !self.start_pump.durability.sync_pending()
            || !structural::tracks_checkpoint(&request.action)
        {
            return Ok(());
        }
        if is_navigation(&request.action)
            && !effects.contains(admission::Effect::Run)
            && !effects.contains(admission::Effect::Close)
        {
            let caller = request.caller.as_ref().and_then(|id| live_caller(self, id));
            if self.workspaces.as_ref().is_some_and(|set| {
                preview_selection(set, self.attention.as_ref(), request, caller.as_deref())
                    .is_some()
            }) {
                return Ok(());
            }
        }
        let result = self
            .start_pump
            .begin_sync_confirmation()
            .and_then(|core| self.wait_publication(inputs, Some(config), &core, None, None));
        result.map_err(|error| failure("checkpoint-unavailable",
            format!("save unconfirmed: {error}; inspect this window and resolve storage before retrying the workspace change")))
    }

    pub(super) fn publish_topology(
        &mut self,
        inputs: &Inputs,
        config: Option<&Path>,
        registration: bool,
        rollback: Option<&mut WorkspaceSet>,
    ) -> Result<(), Error> {
        let Some(core) = self.next_topology_checkpoint(registration)? else {
            return Ok(());
        };
        self.publish_core(inputs, config, core, None, rollback)
    }

    pub(super) fn publish_core(
        &mut self,
        inputs: &Inputs,
        config: Option<&Path>,
        mut core: Core,
        source: Option<ObservedCheckpoint>,
        rollback: Option<&mut WorkspaceSet>,
    ) -> Result<(), Error> {
        self.start_pump.begin_checkpoint(&mut core, source)?;
        // This full topology captures the previous selection. A later
        // navigation starts its own deadline while the worker publishes it.
        self.start_pump.durability.selection = None;
        self.wait_publication(inputs, config, &core, rollback, None)
    }

    fn wait_publication(
        &mut self,
        inputs: &Inputs,
        config: Option<&Path>,
        core: &crate::checkpoint::Core,
        mut rollback: Option<&mut WorkspaceSet>,
        mut start_clients: Option<&mut StartClients<'_>>,
    ) -> Result<(), Error> {
        let configured = config
            .is_none()
            .then(configuration_directory)
            .and_then(Result::ok);
        let config = config.or(configured.as_deref());
        let runtime = self
            .workspaces
            .as_ref()
            .unwrap()
            .runtime_directory()
            .to_owned();
        let generation = self.component_generation.clone();
        loop {
            if let Some(done) = self.start_pump.poll_checkpoint_completion(core) {
                return done;
            }
            let Some(client) = self.start_pump.publication_client() else {
                thread::sleep(Duration::from_millis(2));
                continue;
            };
            let principal = principal(self.venus.as_ref(), client.peer);
            match &client.incoming {
                Ok(Incoming::Stop(target)) => {
                    if admission::admit(
                        principal,
                        None,
                        admission::STOP,
                        self.agents.terminal_access,
                    )
                    .is_ok()
                    {
                        self.start_pump.observe_stop_while_writing(target);
                    }
                    self.start_pump.defer_client(client);
                }
                Ok(Incoming::Request(request))
                    if independent(&request.action)
                        && config.is_some()
                        && !(self.start_pump.has_deferred_clients()
                            && (is_navigation(&request.action)
                                || matches!(request.action, Action::SendTerminal { .. }))) =>
                {
                    match admit_request(principal, request, self, &generation) {
                        Err(error) => {
                            finish_client(
                                client.stream,
                                Dispatched::Reply(refused(&request.action, error), false),
                            );
                        }
                        Ok(required)
                            if !required.effects.contains(admission::Effect::Run)
                                && !required.effects.contains(admission::Effect::Close) =>
                        {
                            self.serve_during_publication(
                                client,
                                inputs,
                                config.unwrap(),
                                &runtime,
                                &generation,
                                rollback.as_deref_mut(),
                                start_clients.as_deref_mut(),
                            );
                        }
                        _ => self.start_pump.defer_client(client),
                    }
                }
                Err(_) => {
                    crate::control::serve_client(client, |_, _| -> Dispatched {
                        unreachable!("malformed request")
                    });
                }
                _ => self.start_pump.defer_client(client),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn serve_during_publication(
        &mut self,
        client: Client,
        inputs: &Inputs,
        config: &Path,
        runtime: &Path,
        generation: &str,
        mut rollback: Option<&mut WorkspaceSet>,
        mut start_clients: Option<&mut StartClients<'_>>,
    ) {
        let Ok(Incoming::Request(request)) = &client.incoming else {
            unreachable!()
        };
        if start_clients
            .as_ref()
            .is_some_and(|clients| clients.request_id == Some(&request.id))
        {
            let error = failure(
                "duplicate-request",
                format!("request {} is already in progress", request.id),
            );
            finish_client(
                client.stream,
                Dispatched::Reply(refused(&request.action, error), false),
            );
            return;
        }
        let navigation = is_navigation(&request.action);
        let mut pending_selection = None;
        if rollback.is_some()
            && !matches!(
                request.action,
                Action::Workspace(
                    WorkspaceAction::InspectRuntime | WorkspaceAction::InspectPresentation
                )
            )
            && let Err(error) = self
                .workspaces
                .as_ref()
                .unwrap()
                .reject_duplicate(&request.id)
        {
            finish_client(
                client.stream,
                Dispatched::Reply(refused(&request.action, error), false),
            );
            return;
        }
        if navigation {
            let caller = request.caller.as_ref().and_then(|c| live_caller(self, c));
            let current = self.workspaces.as_ref().unwrap();
            let Some(next) =
                preview_selection(current, self.attention.as_ref(), request, caller.as_deref())
            else {
                self.start_pump.defer_client(client);
                return;
            };
            if let Some(old) = rollback.as_deref() {
                // Even a definite write failure must preserve an acknowledged focus.
                let Some(old_next) =
                    preview_selection(old, self.attention.as_ref(), request, caller.as_deref())
                else {
                    self.start_pump.defer_client(client);
                    return;
                };
                if focus(&next, caller.as_deref()) != focus(&old_next, caller.as_deref()) {
                    self.start_pump.defer_client(client);
                    return;
                }
                pending_selection = Some(next);
            }
        }
        // An in-flight arrangement with no external effect is still tentative.
        // Reads and replies use the last committed arrangement until it is durable.
        if let Some(old) = rollback.as_deref_mut() {
            std::mem::swap(self.workspaces.as_mut().unwrap(), old);
        }
        let principal = principal(self.venus.as_ref(), client.peer);
        let served = match admit_request(principal, request, self, generation) {
            Err(error) => Some((refused(&request.action, error), false)),
            Ok(required)
                if required.effects.contains(admission::Effect::Run)
                    || required.effects.contains(admission::Effect::Close) =>
            {
                None
            }
            Ok(_) => {
                let reply = dispatch_workspace_request(
                    request.clone(),
                    self,
                    inputs,
                    config,
                    runtime,
                    generation,
                    None,
                );
                self.serve_subscribers(Instant::now());
                Some(reply)
            }
        };
        if let Some(old) = rollback {
            let current = self.workspaces.as_mut().unwrap();
            std::mem::swap(current, old);
            current.copy_publication_request(old, &request.id);
        }
        let Some((reply, shutdown)) = served else {
            self.start_pump.defer_client(client);
            return;
        };
        debug_assert!(!shutdown);
        if let Some(clients) = start_clients.as_deref_mut() {
            clients.served = true;
        }
        if navigation && matches!(reply, ControlResponse::Workspace(Response::Snapshot(_))) {
            if let Some(next) = pending_selection {
                self.workspaces = Some(next);
            }
            if let Some(clients) = start_clients {
                let changed = &mut clients.focus;
                let set = self.workspaces.as_ref().unwrap();
                let caller = request.caller.as_ref().and_then(|c| live_caller(self, c));
                let caller_workspace = set.caller_workspace_id(caller.as_deref()).ok().flatten();
                for member in [None, caller_workspace.as_deref()] {
                    if let Ok(snapshot) = set.snapshot_in(member) {
                        let target = (snapshot.workspace, snapshot.active_tab);
                        if !changed.contains(&target) {
                            changed.push(target);
                        }
                    }
                }
            }
            self.defer_checkpoint_selection(Instant::now());
        }
        finish_client(client.stream, Dispatched::Reply(reply, false));
    }
}

fn independent(action: &Action) -> bool {
    is_navigation(action)
        || matches!(
            action,
            Action::ReadTerminal { .. }
                | Action::ReadTerminalHistory { .. }
                | Action::SendTerminal { .. }
                | Action::Workspace(
                    WorkspaceAction::Inspect
                        | WorkspaceAction::InspectWorkspace { .. }
                        | WorkspaceAction::InspectRuntime
                        | WorkspaceAction::InspectPresentation
                )
        )
}

fn is_navigation(action: &Action) -> bool {
    matches!(
        action,
        Action::Workspace(
            WorkspaceAction::SwitchWorkspace { .. }
                | WorkspaceAction::FocusId(_)
                | WorkspaceAction::Focus(_)
        ) | Action::FocusAttention { .. }
            | Action::NextAttention
            | Action::PreviousAttention
    )
}

/// Moving focus in a column can expand a different pane; that must await its
/// own durable commit. A preview cannot prepare, launch, stop or reveal a process.
fn preview_selection(
    set: &WorkspaceSet,
    attention: Option<&Attention>,
    request: &Request,
    caller: Option<&str>,
) -> Option<WorkspaceSet> {
    let expanded = |set: &WorkspaceSet| {
        set.snapshots()
            .into_iter()
            .flat_map(|s| s.tabs)
            .flat_map(|tab| tab.columns)
            .map(|column| column.expanded)
            .collect::<Vec<_>>()
    };
    let mut next = set.clone();
    if matches!(
        request.action,
        Action::NextAttention | Action::PreviousAttention
    ) {
        let (workspace, action, _) = attention?.jump(
            &set.snapshots(),
            matches!(request.action, Action::NextAttention),
        )?;
        let Action::FocusAttention { tab, target } = action else {
            return None;
        };
        next.jump(&request.id, caller, &workspace, &tab, &target)
            .ok()?;
    } else {
        next.apply_action(
            &request.id,
            caller,
            request.action.clone(),
            None,
            |_, _| Err("publication in progress".into()),
            |_| Err("publication in progress".into()),
        )
        .ok()?;
    }
    (expanded(set) == expanded(&next)).then_some(next)
}

#[derive(PartialEq, Eq)]
struct Selection {
    shown_workspace: String,
    caller_workspace: String,
    tab: String,
    pane: Option<String>,
    popup: Option<String>,
}

fn focus(set: &WorkspaceSet, caller: Option<&str>) -> Option<Selection> {
    let id = set.caller_workspace_id(caller).ok()?;
    let snapshot = set.snapshot_in(id.as_deref()).ok()?;
    let tab = snapshot.tabs.iter().find(|t| t.id == snapshot.active_tab)?;
    Some(Selection {
        shown_workspace: snapshot.active_workspace,
        caller_workspace: snapshot.workspace,
        tab: tab.id.clone(),
        pane: tab.selected_pane.clone(),
        popup: tab.selected_popup.clone(),
    })
}
