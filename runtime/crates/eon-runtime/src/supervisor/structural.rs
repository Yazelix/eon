//! Durable workspace changes at the control and registry reply boundaries.
use super::*;
use crate::checkpoint::{Core, recovery::Error};
use eon_workspace_protocol::v53::{CheckpointEffect, Durability};

pub(super) fn tracks_checkpoint(action: &Action) -> bool {
    use WorkspaceAction::*;
    match action {
        Action::Workspace(action) => match action {
            CreateTab
            | NewWorkspace { .. }
            | SwitchWorkspace { .. }
            | RenameWorkspace { .. }
            | CloseWorkspace { .. }
            | FocusId(_)
            | Focus(_)
            | Move(_)
            | CloseTab { .. }
            | SetTabDirectory { .. } => true,
            Inspect
            | InspectWorkspace { .. }
            | InspectRuntime
            | InspectPresentation
            | Present { .. }
            | ReloadPresentation { .. } => false,
        },
        Action::InvokePopup { .. }
        | Action::DismissPopup(_)
        | Action::CreateColumn
        | Action::ClosePane { .. }
        | Action::CloseColumn { .. }
        | Action::RenamePane { .. }
        | Action::MovePaneSideways(_)
        | Action::CreatePane { .. }
        | Action::LaunchTab { .. }
        | Action::Edit { .. }
        | Action::RevealFiles { .. }
        | Action::FocusAttention { .. }
        | Action::NextAttention
        | Action::PreviousAttention
        | Action::EditTerminalHistory { .. } => true,
        Action::InputLock(_)
        | Action::ToggleSidebar
        | Action::SetSidebar { .. }
        | Action::ReadTerminal { .. }
        | Action::ReadTerminalHistory { .. }
        | Action::SendTerminal { .. }
        | Action::Subscribe { .. } => false,
    }
}

fn topology(state: &SupervisorState) -> Option<Core> {
    state
        .workspaces
        .as_ref()?
        .recovery_core(1, &|id| durability::live_run(&state.sessions, id))
        .ok()
}

// Selection can wait. Changing a column's expanded pane is structural.
fn without_selection(core: &mut Core) {
    core.shown_session = None;
    for session in &mut core.sessions {
        session.active_tab = None;
        for tab in &mut session.tabs {
            tab.selected_pane = None;
            tab.selected_popup = None;
        }
    }
}

pub(super) fn terminals(state: &SupervisorState) -> Vec<String> {
    state
        .sessions
        .iter()
        .filter(|s| !s.stopped())
        .map(|s| s.id.clone())
        .collect()
}

pub(super) fn terminal_effects(
    state: &SupervisorState,
    before: &[String],
) -> (Vec<String>, Vec<String>) {
    let after = terminals(state);
    let started = after
        .iter()
        .filter(|id| !before.contains(id))
        .cloned()
        .collect();
    let stopped = before
        .iter()
        .filter(|id| !after.contains(id))
        .cloned()
        .collect();
    (started, stopped)
}

pub(super) fn persistence_error(
    error: Error,
    started: Vec<String>,
    stopped: Vec<String>,
    registrations: Vec<String>,
    removed_placeholders: Vec<String>,
) -> Failure {
    let uncertain = matches!(
        error,
        Error::Publish(crate::private_file::PublishError::Uncertain(_))
    );
    let effect = !started.is_empty() || !stopped.is_empty() || !registrations.is_empty();
    let (code, stopped) = if effect || uncertain {
        ("checkpoint-failed", stopped)
    } else if !removed_placeholders.is_empty() {
        ("stopped-not-persisted", removed_placeholders)
    } else {
        let code = match &error {
            Error::Codec(crate::checkpoint::Error::Invalid(
                "revision exhausted" | "size" | "terminal slots" | "array size" | "core size",
            )) => "capacity",
            _ => "checkpoint-unavailable",
        };
        return failure(code, error.to_string());
    };
    let mut failed = failure(code, error.to_string());
    failed.checkpoint = Some(Box::new(CheckpointEffect {
        durability: if uncertain {
            Durability::Uncertain
        } else {
            Durability::Failed
        },
        started,
        stopped,
        registrations,
    }));
    failed
}

pub(super) fn include_external_effects(
    error: &mut Failure,
    started: Vec<String>,
    stopped: Vec<String>,
    registrations: Vec<String>,
) {
    if started.is_empty() && stopped.is_empty() && registrations.is_empty() {
        return;
    }
    let effect = error.checkpoint.get_or_insert_with(|| {
        Box::new(CheckpointEffect {
            durability: Durability::Failed,
            started: vec![],
            stopped: vec![],
            registrations: vec![],
        })
    });
    for (reported, additional) in [
        (&mut effect.started, started),
        (&mut effect.stopped, stopped),
        (&mut effect.registrations, registrations),
    ] {
        for id in additional {
            if !reported.contains(&id) {
                reported.push(id);
            }
        }
    }
    error.code = "checkpoint-failed".into();
}

fn stopped_slots(workspaces: Option<&WorkspaceSet>) -> Vec<String> {
    workspaces
        .into_iter()
        .flat_map(WorkspaceSet::snapshots)
        .flat_map(|s| s.tabs)
        .flat_map(|tab| {
            tab.columns
                .into_iter()
                .flat_map(|c| c.panes)
                .filter(|p| p.stopped_reason.is_some())
                .map(|p| p.session)
                .chain(
                    tab.popups
                        .into_iter()
                        .filter(|p| p.stopped_reason.is_some())
                        .map(|p| p.session),
                )
        })
        .collect()
}

fn retry_registration(state: &mut SupervisorState, target: Option<String>) -> Option<Failure> {
    if state.stopping.is_some() || state.start_pump.durability.sync_pending() {
        return None;
    }
    let target = target?;
    let workspaces = state.workspaces.as_mut()?;
    let operation = workspaces.recovery_registration(&target)?;
    if let Some(pending) = &state.registry_pending {
        if !matches!(pending, RegistryPending::Recovery(active) if active == &target) {
            workspaces.queue_registration(&target);
        }
        return None;
    }
    if state.registry_worker.is_none() {
        let registry = session_registry::Registry::new().ok()?;
        let worker = session_registry::Worker::start(registry.clone()).ok()?;
        workspaces.set_recovery_registry(registry);
        state.registry_worker = Some(worker);
    }
    state.submit_recovery_registration(target, operation)
}

pub(super) fn dispatch(
    request: Request,
    state: &mut SupervisorState,
    inputs: &Inputs,
    config: &Path,
    runtime: &Path,
    generation: &str,
    registration: Option<Registration>,
) -> (ControlResponse, bool) {
    if !state.start_pump.checkpoint_enabled() || !tracks_checkpoint(&request.action) {
        return dispatch_workspace_request(
            request,
            state,
            inputs,
            config,
            runtime,
            generation,
            registration,
        );
    }
    let created = registration
        .as_ref()
        .filter(|_| {
            matches!(
                request.action,
                Action::Workspace(WorkspaceAction::NewWorkspace { .. })
            )
        })
        .cloned();
    let registered: Vec<_> = registration
        .as_ref()
        .map(|r| r.id.clone())
        .into_iter()
        .collect();
    let mut old = state.workspaces.clone();
    let before = topology(state);
    let running = terminals(state);
    state.start_pump.durability.action_failure = None;
    state.start_pump.durability.unregistered_workspace = None;
    let (mut reply, shutdown) = dispatch_workspace_request(
        request,
        state,
        inputs,
        config,
        runtime,
        generation,
        registration,
    );
    // A confirmed last close retires the lifetime rather than saving empty
    // topology. Preserve Ended so the service loop completes Stop cleanup.
    if shutdown {
        return (reply, shutdown);
    }
    if let Some(mut error) = state.start_pump.durability.action_failure.take() {
        if let (Some(created), Some(members)) = (created, &mut state.workspaces) {
            members.retain_failed_registration(created);
        }
        let (started, stopped) = terminal_effects(state, &running);
        include_external_effects(&mut error, started, stopped, registered);
        let target = state.start_pump.durability.unregistered_workspace.take();
        if let Some(progress) = retry_registration(state, target)
            && error.checkpoint.is_none()
        {
            error = progress;
        }
        if error.checkpoint.is_some() {
            state.start_pump.durability.last_checkpoint_failure = Some(error.clone());
        }
        return (
            ControlResponse::Workspace(Response::Failure(error)),
            shutdown,
        );
    }
    let after = topology(state);
    if registered.is_empty() && before.is_some() && before == after {
        return (reply, shutdown);
    }
    if let (Some(mut a), Some(mut b)) = (before, after) {
        without_selection(&mut a);
        without_selection(&mut b);
        if registered.is_empty() && a == b {
            state.defer_checkpoint_selection(Instant::now());
            return (reply, shutdown);
        }
    }
    let (started, stopped) = terminal_effects(state, &running);
    let reversible = registered.is_empty() && started.is_empty() && stopped.is_empty();
    let rollback = if reversible { old.as_mut() } else { None };
    if let Err(error) =
        state.publish_topology(inputs, Some(config), !registered.is_empty(), rollback)
    {
        let slots = stopped_slots(state.workspaces.as_ref());
        let removed = stopped_slots(old.as_ref())
            .into_iter()
            .filter(|id| !slots.contains(id))
            .collect();
        if reversible
            && !matches!(
                error,
                Error::Publish(crate::private_file::PublishError::Uncertain(_))
            )
        {
            state.workspaces = old;
        }
        let failure = persistence_error(error, started, stopped, registered, removed);
        state.start_pump.durability.last_checkpoint_failure = Some(failure.clone());
        reply = ControlResponse::Workspace(Response::Failure(failure));
    } else if let ControlResponse::Workspace(Response::Snapshot(snapshot)) = &mut reply {
        // Independent navigation may have completed while the directory synced.
        if let Ok(current) = state.workspace_snapshot_in(Some(&snapshot.workspace)) {
            *snapshot = current;
        }
    }
    (reply, shutdown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoint::{Checkpoint, Header};
    use crate::test_support::TempDir;
    use crate::workspace::Session;

    #[test]
    fn last_close_ends_the_lifetime_even_when_checkpoint_storage_is_unavailable() {
        let root = TempDir::private();
        let generation = "g1-00000000000000000000000000000001";
        let runtime = crate::generation::generation_directory(&root, generation);
        prepare_runtime(&runtime).unwrap();
        let (run, peer, _) = sessions::tests::tombstoned_session(
            &runtime,
            1,
            orbit_protocol::management::TerminationReason::NaturalExit,
        );
        let members = WorkspaceSet::with_recovered_sessions(
            runtime.clone(),
            root.to_path_buf(),
            Some(root.to_path_buf()),
            vec![(
                1,
                Session {
                    id: run.id.clone(),
                    endpoint: run.endpoint.clone(),
                },
            )],
            workspace::tests::catalog(),
        )
        .unwrap();
        let pane = members.snapshot().tabs[0].columns[0].panes[0].id.clone();
        let mut state = super::super::tests::admission_state(&root, Some(members), vec![run]);
        let inputs = crate::fixtures::inputs();
        state
            .start_pump
            .open_checkpoint(
                Header {
                    namespace: root.to_str().unwrap().into(),
                    generation: generation.into(),
                    created_build: generation.into(),
                    active_build: generation.into(),
                },
                None,
            )
            .unwrap();
        state
            .publish_topology(&inputs, Some(&root), false, None)
            .unwrap();
        crate::generation::Identity::initial(generation, generation, None)
            .publish(&runtime)
            .unwrap();
        let control = ControlListener::bind(&runtime.join("eon.sock")).unwrap();
        let log = state.log.clone();
        let cleanup = GenerationCleanup::new(&runtime, &log);
        state
            .start_pump
            .refuse_checkpoint("storage unavailable".into());
        drop(peer);
        let (reply, shutdown) = dispatch_control_request(
            Request {
                id: "last-close".into(),
                caller: None,
                action: Action::ClosePane { pane },
            },
            &mut state,
            &inputs,
            &root,
            &runtime,
            generation,
        );
        assert!(shutdown);
        assert!(
            matches!(reply, ControlResponse::Workspace(Response::Ended(_))),
            "{reply:?}"
        );
        // This is the branch that service takes only for a confirmed stop.
        complete_workspace_stop(&mut state, &cleanup, &control, None);
        assert!(!runtime.join("recovery.checkpoint").exists());
        assert!(!runtime.join("identity").exists());
    }

    #[test]
    fn structural_replies_follow_publication_and_selection_has_one_deadline() {
        let root = TempDir::private();
        let generation = "g1-00000000000000000000000000000001";
        let runtime = crate::generation::generation_directory(&root, generation);
        prepare_runtime(&runtime).unwrap();
        let (run, _lease, _) = sessions::tests::tombstoned_session(
            &runtime,
            1,
            orbit_protocol::management::TerminationReason::NaturalExit,
        );
        let members = WorkspaceSet::with_recovered_sessions(
            runtime.clone(),
            root.to_path_buf(),
            Some(root.to_path_buf()),
            vec![(
                1,
                Session {
                    id: run.id.clone(),
                    endpoint: run.endpoint.clone(),
                },
            )],
            workspace::tests::catalog(),
        )
        .unwrap();
        let pane = members.snapshot().tabs[0].columns[0].panes[0].id.clone();
        let mut state = super::super::tests::admission_state(&root, Some(members), vec![run]);
        let inputs = crate::fixtures::inputs();
        let header = Header {
            namespace: root.to_str().unwrap().into(),
            generation: generation.into(),
            created_build: generation.into(),
            active_build: generation.into(),
        };
        state
            .start_pump
            .open_checkpoint(header.clone(), None)
            .unwrap();
        let disk = || {
            Checkpoint::decode(
                &fs::read(runtime.join("recovery.checkpoint")).unwrap(),
                &header,
                &[],
            )
            .unwrap()
            .core
        };
        let rename = |id: &str, name: &str, state: &mut SupervisorState| {
            let request = Request {
                id: id.into(),
                caller: None,
                action: Action::RenamePane {
                    pane: pane.clone(),
                    name: Some(name.into()),
                    tag: Some("work".into()),
                },
            };
            dispatch_control_request(request, state, &inputs, &root, &runtime, generation).0
        };
        let reply = rename("pin", "first", &mut state);
        assert!(
            matches!(reply, ControlResponse::Workspace(Response::Snapshot(_))),
            "{reply:?}"
        );
        let first = disk();
        let saved = &first.sessions[0].tabs[0].columns[0].panes[0];
        assert_eq!(saved.pinned_name.as_deref(), Some("first"));
        assert_eq!(saved.tag.as_deref(), Some("work"));

        let members = state.workspaces.as_mut().unwrap();
        let registry = members.registry().clone();
        let other = registry.create(Some("second")).unwrap();
        // C38 has committed the registration. A pre-intent file error must
        // leave the ID usable, without an Orbit Start or a second registration.
        let canonical = runtime.join("recovery.checkpoint");
        let original_file = runtime.join("saved-in-test");
        fs::rename(&canonical, &original_file).unwrap();
        fs::create_dir(&canonical).unwrap();
        let create = Request {
            id: "new-session".into(),
            caller: None,
            action: Action::Workspace(WorkspaceAction::NewWorkspace {
                name: other.name.clone(),
                focus: false,
            }),
        };
        let (reply, _) = dispatch(
            create,
            &mut state,
            &inputs,
            &root,
            &runtime,
            generation,
            Some(other.clone()),
        );
        let ControlResponse::Workspace(Response::Failure(ref failure)) = reply else {
            panic!("{reply:?}")
        };
        assert_eq!(failure.code, "checkpoint-failed", "{failure:?}");
        assert_eq!(
            failure
                .checkpoint
                .as_ref()
                .unwrap()
                .registrations
                .as_slice(),
            std::slice::from_ref(&other.id)
        );
        assert_eq!(state.sessions.len(), 1);
        let member = state.workspaces.as_ref().unwrap().snapshot();
        let persistent = format!("ps-{}", other.id);
        assert_eq!(
            member
                .workspaces
                .iter()
                .filter(|m| m.persistent_id.as_deref() == Some(persistent.as_str()))
                .count(),
            1
        );
        let unsaved = member
            .workspaces
            .iter()
            .find(|m| m.persistent_id.as_deref() == Some(persistent.as_str()))
            .unwrap();
        let notice = state
            .workspace_snapshot_in(None)
            .unwrap()
            .checkpoint_failure
            .unwrap();
        assert!(
            notice.detail.contains(&format!(
                "not saved to the workspace checkpoint ({})",
                unsaved.id
            )),
            "{notice:?}"
        );
        assert!(
            unsaved.registration_error.is_none(),
            "the registration itself succeeded"
        );
        fs::remove_dir(&canonical).unwrap();
        fs::rename(&original_file, &canonical).unwrap();
        state
            .publish_topology(&inputs, Some(&root), true, None)
            .unwrap();
        assert!(
            state
                .workspace_snapshot_in(None)
                .unwrap()
                .checkpoint_failure
                .is_none()
        );
        let baseline = disk().revision;
        let select = Request {
            id: "select".into(),
            caller: None,
            action: Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: WorkspaceTarget::PersistentId(persistent.clone()),
            }),
        };
        let reply =
            dispatch_control_request(select, &mut state, &inputs, &root, &runtime, generation).0;
        assert!(
            matches!(reply, ControlResponse::Workspace(Response::Snapshot(_))),
            "{reply:?}"
        );
        let now = state
            .start_pump
            .durability
            .selection
            .expect("selection was deferred")
            - Duration::from_millis(250);
        for elapsed in [50, 150, 249] {
            let tick = now + Duration::from_millis(elapsed);
            state.defer_checkpoint_selection(tick);
            state.poll_checkpoint_selection(tick, &inputs);
            assert_eq!(disk().revision, baseline);
        }
        fs::rename(&canonical, &original_file).unwrap();
        fs::create_dir(&canonical).unwrap();
        let tick = now + Duration::from_millis(250);
        state.poll_checkpoint_selection(tick, &inputs);
        let failure = state
            .workspace_snapshot_in(None)
            .unwrap()
            .checkpoint_failure
            .unwrap();
        assert_eq!(failure.code, "checkpoint-failed");
        let effect = failure.checkpoint.unwrap();
        assert!(
            effect.started.is_empty()
                && effect.stopped.is_empty()
                && effect.registrations.is_empty()
        );

        fs::remove_dir(&canonical).unwrap();
        fs::rename(&original_file, &canonical).unwrap();
        state.defer_checkpoint_selection(tick);
        state.poll_checkpoint_selection(tick + Duration::from_millis(250), &inputs);
        assert_eq!(disk().revision, baseline + 1);
        assert!(
            state
                .workspace_snapshot_in(None)
                .unwrap()
                .checkpoint_failure
                .is_none()
        );

        let original = first.sessions[0].persistent_id.clone().unwrap();
        let back = Request {
            id: "back".into(),
            caller: None,
            action: Action::Workspace(WorkspaceAction::SwitchWorkspace {
                workspace: WorkspaceTarget::PersistentId(format!("ps-{original}")),
            }),
        };
        dispatch_control_request(back, &mut state, &inputs, &root, &runtime, generation);
        state
            .start_pump
            .refuse_checkpoint("test write failure".into());
        let reply = rename("lost-pin", "second", &mut state);
        let ControlResponse::Workspace(Response::Failure(failure)) = reply else {
            panic!("{reply:?}")
        };
        assert_eq!(failure.code, "checkpoint-unavailable");
        assert_eq!(
            state.workspaces.as_ref().unwrap().snapshot().tabs[0].columns[0].panes[0]
                .pinned_name
                .as_deref(),
            Some("first")
        );
        assert_eq!(
            disk().sessions[0].tabs[0].columns[0].panes[0]
                .pinned_name
                .as_deref(),
            Some("first")
        );

        let changed = registry
            .rename(&original, Some("persisted"))
            .unwrap()
            .unwrap();
        let request = Request {
            id: "registry".into(),
            caller: None,
            action: Action::Workspace(WorkspaceAction::RenameWorkspace {
                workspace: Some(WorkspaceTarget::PersistentId(format!("ps-{original}"))),
                name: "persisted".into(),
            }),
        };
        let (reply, _) = dispatch(
            request,
            &mut state,
            &inputs,
            &root,
            &runtime,
            generation,
            Some(changed),
        );
        let ControlResponse::Workspace(Response::Failure(failure)) = reply else {
            panic!("{reply:?}")
        };
        assert_eq!(failure.code, "checkpoint-failed");
        assert_eq!(
            failure.checkpoint.unwrap().registrations.as_slice(),
            std::slice::from_ref(&original)
        );
        assert_eq!(
            registry.lookup(&original).unwrap().unwrap().name.as_deref(),
            Some("persisted")
        );
    }
}
