use super::*;
use crate::{
    diagnostics::DiagnosticLog,
    editor::Sockets,
    managed_environment::PreparedCommand,
    private_file::Stage,
    session_registry::Registry,
    sessions::{self, FailedStarts},
    supervisor::{PairStart, apply_session_operation, prepare_runtime},
    test_support::TempDir,
    workspace::{IdAllocator, WorkspaceSet},
};
use std::{fs, sync::mpsc, thread};

#[test]
fn a_temporary_start_waits_for_directory_sync_before_creating_the_record_or_spawning() {
    let root = TempDir::private();
    let generation = "g1-00000000000000000000000000000001";
    let runtime = crate::generation::generation_directory(&root, generation);
    prepare_runtime(&runtime).unwrap();
    let mut inputs = crate::fixtures::inputs();
    inputs.orbit = root.join("orbit-wrapper");
    let marker = root.join("starts");
    sessions::tests::script(
        &inputs.orbit,
        &format!(
            "#!/bin/sh\necho start >> '{}'\nexec \"$ORBIT_BIN\" \"$@\"\n",
            marker.display(),
        ),
    );
    let header = Header {
        namespace: root.to_str().unwrap().into(),
        generation: generation.into(),
        created_build: generation.into(),
        active_build: generation.into(),
    };
    let (pause, paused) = mpsc::sync_channel(0);
    let (release, released) = mpsc::sync_channel(0);
    let timeout = Duration::from_secs(10);
    let mut once = Some((pause, released));
    let worker = Worker::start_with(header.clone(), move |stage| {
        if stage == Stage::DirectorySync
            && let Some((pause, released)) = once.take()
        {
            pause.send(()).unwrap();
            released
                .recv_timeout(timeout)
                .expect("the observer released the directory sync");
        }
        Ok(())
    })
    .unwrap();
    let mut pump = StartPump::default();
    pump.durability.header = Some(header.clone());
    pump.durability.worker = Some(worker);
    let registry = Registry::in_test_directory(root.join("sessions"));
    let member = registry.create(None).unwrap();
    let log = DiagnosticLog::open_in(Ok(root.join("logs")), generation, "eon");
    let mut rows = Vec::new();
    thread::scope(|scope| {
        let (header, runtime, marker) = (&header, &runtime, &marker);
        scope.spawn(move || {
            paused
                .recv_timeout(timeout)
                .expect("the writer reached directory sync");
            let bytes = fs::read(runtime.join("recovery.checkpoint")).unwrap();
            let saved = Checkpoint::decode(&bytes, header, &[]).unwrap();
            assert_eq!(saved.core.terminal_id_high_water, 2);
            assert!(saved.core.sessions[0].tabs[0].popups.is_empty());
            assert!(!runtime.join("terminal-2.sock.record").exists());
            assert!(!marker.exists());
            release.send(()).unwrap();
        });
        let (_workspace, fallback) = WorkspaceSet::registered_pending(
            Some(registry),
            member,
            IdAllocator::new(runtime.clone(), 0).unwrap(),
            root.to_path_buf(),
            None,
            crate::workspace::tests::catalog(),
            true,
            |_, _| {
                Ok(PreparedCommand {
                    argv: vec!["sh".into(), "-c".into(), "exec sleep 90".into()],
                    listener: None,
                })
            },
            |operation| {
                apply_session_operation(
                    &inputs,
                    &root,
                    &log,
                    generation,
                    &mut rows,
                    &mut FailedStarts::default(),
                    &mut pump,
                    &mut crate::supervisor::InitialPane::default(),
                    &mut Sockets::default(),
                    operation,
                    PairStart::Later,
                    None,
                    None,
                )
            },
        )
        .unwrap();
        assert_eq!(fallback, None);
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "terminal-2");
    assert_eq!(fs::read_to_string(&marker).unwrap(), "start\n");
    sessions::stop_managed_sessions(&mut rows, Duration::from_secs(5)).unwrap();
}

const CUT: &str = "EON_TEST_CRASH_START_AT";
const LIFE: &str = "g1-00000000000000000000000000000001";

pub(crate) fn crash_start_at(point: &str) {
    if std::env::var(CUT).as_deref() == Ok(point) {
        rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL)
            .unwrap();
    }
}

fn header(root: &std::path::Path) -> Header {
    let build = crate::generation::current_generation(&crate::fixtures::inputs()).unwrap();
    Header {
        namespace: root.to_str().unwrap().into(),
        generation: LIFE.into(),
        created_build: build.clone(),
        active_build: build,
    }
}

#[test]
fn saturated_terminal_send_has_no_effect_during_checkpoint_publication() {
    use crate::control::{ControlListener, ControlResponse, send_action_from_until};
    use crate::supervisor::tests::{lease_untouched, leased_window};
    use eon_workspace_protocol::v53::{Action, Response, SendTarget, TerminalInput};

    let root = TempDir::private();
    let (mut state, lease, pane) = leased_window(&root);
    let socket = root.join("eon.sock");
    let control = ControlListener::bind(&socket).unwrap();
    let terminal = &state.sessions[0];
    let caller = sessions::terminal_identity(&terminal.id, terminal.run_id());
    let timeout = Duration::from_secs(10);
    let _stalled = control.stall_test_client(&caller, Instant::now() + timeout * 2);
    state.start_pump = control.start_pump(state.log.clone());

    let header = header(&root);
    prepare_runtime(&crate::generation::generation_directory(&root, LIFE)).unwrap();
    let (pause, paused) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let worker = Worker::start_with(header.clone(), move |stage| {
        if stage == Stage::Rename {
            pause.send(()).unwrap();
            released.recv_timeout(timeout).unwrap();
        }
        Ok(())
    })
    .unwrap();
    state.start_pump.durability.header = Some(header);
    state.start_pump.durability.worker = Some(worker);
    let core = Core {
        revision: 1,
        sessions: vec![],
        shown_session: None,
        terminal_id_high_water: 0,
    };
    let reply = thread::scope(|scope| {
        let client = scope.spawn(move || {
            paused.recv_timeout(timeout).unwrap();
            let action = Action::SendTerminal {
                target: SendTarget::Id(pane),
                input: TerminalInput::Enter,
                force: true,
            };
            let reply =
                send_action_from_until(&socket, Some(caller), action, Instant::now() + timeout);
            release.send(()).unwrap();
            reply.unwrap()
        });
        state
            .publish_core(&crate::fixtures::inputs(), Some(&root), core, None, None)
            .unwrap();
        client.join().unwrap()
    });
    assert!(
        matches!(reply, ControlResponse::Workspace(Response::Failure(ref f)) if f.code == "supervisor-unavailable"),
        "{reply:?}"
    );
    assert!(lease_untouched(&lease), "refused send reached the terminal");
}

#[test]
fn a_stop_received_during_start_pump_publication_precedes_queued_changes() {
    use crate::control::{ControlListener, Incoming};
    use eon_workspace_protocol::{
        stop,
        v53::{Action, Request, WorkspaceAction, encode_request},
    };
    use std::{io::Write, os::unix::net::UnixStream};

    let root = TempDir::private();
    let runtime = crate::generation::generation_directory(&root, LIFE);
    prepare_runtime(&runtime).unwrap();
    let control = ControlListener::bind(&runtime.join("eon.sock")).unwrap();
    let log = DiagnosticLog::open_in(Ok(root.join("logs")), LIFE, "eon");
    let mut pump = control.start_pump(log);
    let (pause, paused) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let timeout = Duration::from_secs(5);
    pump.durability.worker = Some(
        Worker::start_with(header(&root), move |stage| {
            if stage == Stage::Rename {
                pause.send(()).unwrap();
                released.recv_timeout(timeout).unwrap();
            }
            Ok(())
        })
        .unwrap(),
    );
    pump.durability.header = Some(header(&root));
    let core = Core {
        revision: 1,
        terminal_id_high_water: 0,
        shown_session: None,
        sessions: vec![],
    };
    let mut core = core;
    pump.begin_checkpoint(&mut core, None).unwrap();
    paused.recv_timeout(timeout).unwrap();

    let socket = runtime.join("eon.sock");
    let connect = |bytes: &[u8]| {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.write_all(bytes).unwrap();
        stream
    };
    let _queued = connect(
        &encode_request(&Request {
            id: "new-tab".into(),
            caller: None,
            action: Action::Workspace(WorkspaceAction::CreateTab),
        })
        .unwrap(),
    );
    let _wrong_stop =
        connect(&stop::encode_request("g1-00000000000000000000000000000002").unwrap());
    pump.wait(Instant::now() + Duration::from_millis(100));
    let wrong_did_not_cancel = !pump.durability.stopping;

    let _stop = connect(&stop::encode_request(LIFE).unwrap());
    pump.wait(Instant::now() + Duration::from_millis(100));
    let cancelled = pump.durability.stopping;
    let first = pump.next_held().and_then(|client| client.incoming.ok());
    let next = pump.next_held().and_then(|client| client.incoming.ok());
    release.send(()).unwrap();
    pump.fence_checkpoint();

    assert!(wrong_did_not_cancel);
    assert!(cancelled);
    assert!(matches!(first, Some(Incoming::Stop(ref generation)) if generation == LIFE));
    assert!(matches!(next, Some(Incoming::Request(ref request)) if request.id == "new-tab"));
}

fn launch_initial_pane(
    root: &std::path::Path,
    mut fail_confirmation_sync: bool,
) -> (
    WorkspaceSet,
    StartPump,
    Vec<RunningSession>,
    crate::session_registry::Registration,
) {
    let runtime = crate::generation::generation_directory(root, LIFE);
    prepare_runtime(&runtime).unwrap();
    let build = header(root).active_build;
    crate::generation::Identity::initial(LIFE, &build, None)
        .publish(&runtime)
        .unwrap();
    let mut inputs = crate::fixtures::inputs();
    inputs.orbit = root.join("orbit-wrapper");
    sessions::tests::script(
        &inputs.orbit,
        &format!(
            "#!/bin/sh\necho start >> '{}'\nexec \"$ORBIT_BIN\" \"$@\"\n",
            root.join("starts").display(),
        ),
    );
    let mut revision = 0;
    let mut fail_retry_file_sync = false;
    let canonical = runtime.join("recovery.checkpoint");
    let rename_race = root.join("checkpoint-rename-race");
    let worker = Worker::start_with(header(root), move |stage| {
        if stage == Stage::Write {
            fail_retry_file_sync = false;
        }
        if stage == Stage::FileSync && std::mem::take(&mut fail_retry_file_sync) {
            return Err(PublishError::Failed("confirmation file sync".into()));
        }
        if stage == Stage::Rename {
            if let Ok(bytes) = fs::read(&rename_race) {
                use std::io::Write;
                fs::remove_file(&rename_race).unwrap();
                crate::private_file::create(&canonical)
                    .unwrap()
                    .write_all(&bytes)
                    .unwrap();
            }
            revision += 1;
            crash_start_at(if revision == 1 {
                "before-intent"
            } else {
                "after-ready"
            });
        }
        if stage == Stage::DirectorySync && revision == 2 && fail_confirmation_sync {
            fail_confirmation_sync = false;
            fail_retry_file_sync = true;
            return Err(PublishError::Uncertain(
                "confirmation directory sync".into(),
            ));
        }
        Ok(())
    })
    .unwrap();
    let mut pump = StartPump::default();
    pump.durability.header = Some(header(root));
    pump.durability.worker = Some(worker);
    let registry = Registry::in_test_directory(root.join("state/eon/sessions"));
    let member = registry.create(None).unwrap();
    let log = DiagnosticLog::open_in(Ok(root.join("logs")), LIFE, "eon");
    let mut rows = Vec::new();
    let mut initial = crate::supervisor::InitialPane::pending(vec!["sleep".into(), "60".into()]);
    let (set, _) = WorkspaceSet::registered_pending(
        Some(registry),
        member.clone(),
        IdAllocator::new(runtime, 0).unwrap(),
        root.into(),
        None,
        crate::workspace::tests::catalog(),
        false,
        |_, _| unreachable!(),
        |op| {
            apply_session_operation(
                &inputs,
                root,
                &log,
                LIFE,
                &mut rows,
                &mut FailedStarts::default(),
                &mut pump,
                &mut initial,
                &mut Sockets::default(),
                op,
                PairStart::Later,
                None,
                None,
            )
        },
    )
    .unwrap();
    crash_start_at("after-confirmation");
    (set, pump, rows, member)
}

#[test]
fn uncertain_initial_confirmation_keeps_the_ready_run_and_reports_registration() {
    use super::super::{
        Action, ControlResponse, Dispatched, Incoming, Principal, Request, Response,
    };
    use super::super::{dispatch_as, request_id, tests::admission_state};

    let root = TempDir::private();
    let (set, mut pump, rows, member) = launch_initial_pane(&root, true);
    let report = pump.bootstrap_checkpoint_failure(Some(&member)).unwrap();
    let failure = pump.durability.last_checkpoint_failure.as_ref().unwrap();
    let effect = failure.checkpoint.as_ref().unwrap();
    assert_eq!(failure.code, "checkpoint-failed");
    assert_eq!(
        effect.durability,
        eon_workspace_protocol::v53::Durability::Uncertain
    );
    assert_eq!(effect.started, [rows[0].id.clone()]);
    assert_eq!(effect.registrations, [member.id]);
    assert!(report.contains("save unconfirmed"));
    assert!(pump.durability.sync_pending());
    let runtime = crate::generation::generation_directory(&root, LIFE);
    let canonical = runtime.join("recovery.checkpoint");
    let pending = pump.durability.committed.as_mut().unwrap();
    pending.sections = crate::checkpoint::tests::fixture().sections;
    let intended = pending.encode().unwrap();
    let mut conflict = pending.clone();
    conflict.sections.push(crate::checkpoint::Section {
        name: "other".into(),
        required: false,
        payload: vec![],
    });
    let competing = conflict.encode().unwrap();
    let mut state = admission_state(&root, Some(set), rows);
    state.start_pump = pump;
    let mut inputs = crate::fixtures::inputs();
    inputs.orbit = root.join("orbit-wrapper");
    let request = Request {
        id: request_id(),
        caller: Some(sessions::terminal_identity(
            &state.sessions[0].id,
            state.sessions[0].run_id(),
        )),
        action: Action::CreatePane {
            tab: None,
            argv: vec!["sleep".into(), "60".into()],
            focus: false,
        },
    };
    let start = |state: &mut SupervisorState| {
        dispatch_as(
            Incoming::Request(request.clone()),
            Principal::Owner,
            state,
            &inputs,
            &root,
            &runtime,
            LIFE,
        )
    };
    let starts = || fs::read_to_string(root.join("starts")).unwrap();
    let refused = |state: &mut SupervisorState, detail: &str| {
        let Dispatched::Reply(ControlResponse::Workspace(Response::Failure(failure)), _) =
            start(state)
        else {
            panic!("Start must be refused while {detail}");
        };
        assert_eq!(failure.code, "checkpoint-unavailable", "{failure:?}");
        assert!(failure.detail.contains("save unconfirmed"), "{failure:?}");
        assert!(failure.detail.contains(detail), "{failure:?}");
        assert!(state.start_pump.durability.sync_pending());
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(starts(), "start\n");
        failure.detail
    };
    for (bytes, detail) in [
        (&competing, "checkpoint conflict"),
        (&intended, "confirmation file sync"),
    ] {
        fs::write(&canonical, bytes).unwrap();
        refused(&mut state, detail);
        assert_eq!(&fs::read(&canonical).unwrap(), bytes);
    }

    fs::write(&canonical, &competing).unwrap();
    let backup = root.join("checkpoint-backup");
    fs::rename(&canonical, &backup).unwrap();
    let entrant = b"another file appeared while the writer was publishing";
    fs::write(root.join("checkpoint-rename-race"), entrant).unwrap();
    let detail = refused(&mut state, "checkpoint conflict");
    assert!(detail.contains(canonical.to_str().unwrap()), "{detail}");
    assert!(
        detail.contains("outside this generation's runtime directory"),
        "{detail}"
    );
    assert_eq!(fs::read(&canonical).unwrap(), entrant);
    assert_eq!(fs::read(&backup).unwrap(), competing);
    let raced_backup = root.join("checkpoint-race-backup");
    fs::rename(&canonical, &raced_backup).unwrap();
    assert!(matches!(
        start(&mut state),
        Dispatched::Reply(ControlResponse::Workspace(Response::Snapshot(_)), _)
    ));
    assert!(!state.start_pump.durability.sync_pending());
    assert!(
        state
            .start_pump
            .durability
            .last_checkpoint_failure
            .is_none()
    );
    assert_eq!(state.sessions.len(), 2);
    assert_eq!(starts(), "start\nstart\n");
    assert_eq!(fs::read(backup).unwrap(), competing);
    assert_eq!(fs::read(raced_backup).unwrap(), entrant);
    let saved = Checkpoint::decode(&fs::read(&canonical).unwrap(), &header(&root), &[]).unwrap();
    assert_eq!(saved.sections, crate::checkpoint::tests::fixture().sections);
    sessions::stop_managed_sessions(&mut state.sessions, Duration::from_secs(5)).unwrap();
}

#[test]
fn crash_across_start_publication_never_replays_a_missing_or_live_run() {
    use crate::{
        control, supervisor,
        test_support::{ChildGuard, wait_for},
    };
    use eon_workspace_protocol::v53::{Action, Response, WorkspaceAction};
    use std::{
        env,
        os::unix::{net::UnixStream, process::ExitStatusExt},
        path::PathBuf,
        process::Command,
    };

    const TEST: &str = "supervisor::durability::tests::crash_across_start_publication_never_replays_a_missing_or_live_run";
    if let Some(root) = env::var_os("EON_TEST_START_CUT_ROOT").map(PathBuf::from) {
        launch_initial_pane(&root, false);
        panic!("Start did not reach the requested crash point");
    }
    if let Some(root) = env::var_os("EON_TEST_START_REPLACEMENT").map(PathBuf::from) {
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = root.join("orbit-wrapper");
        inputs.venus = root.join("venus");
        let result = supervisor::launch_current(
            &inputs,
            supervisor::LaunchMode::Workspace,
            &[],
            true,
            false,
            "eon",
            &supervisor::LaunchOptions {
                directory: env::var_os("EON_TEST_HOSTLESS").map(PathBuf::from),
                lifetime: env::var_os("EON_TEST_EXACT_LIFETIME").map(|_| LIFE.into()),
                ..Default::default()
            },
        );
        fs::write(
            root.join("replacement-result"),
            match result {
                Ok(status) => format!("exit {status}"),
                Err(error) => error,
            },
        )
        .unwrap();
        return;
    }
    for cut in [
        "before-intent",
        "before-record",
        "empty-record",
        "after-ready",
        "after-confirmation",
    ] {
        let root = TempDir::private();
        let runtime = crate::generation::generation_directory(&root, LIFE);
        prepare_runtime(&runtime).unwrap();
        let header = header(&root);
        crate::generation::Identity::initial(LIFE, &header.active_build, None)
            .publish(&runtime)
            .unwrap();
        // The crashed supervisor had already allocated this lifetime.
        drop(
            supervisor::lock_supervisor_lifecycle(&supervisor::supervisor_lock_path(&root, LIFE))
                .unwrap(),
        );
        let image = env::current_exe().unwrap();
        let status = Command::new(&image)
            .args(["--exact", TEST])
            .env("EON_TEST_START_CUT_ROOT", &root)
            .env(CUT, cut)
            .status()
            .unwrap();
        assert_eq!(status.signal(), Some(9), "{cut}");

        let file = runtime.join("recovery.checkpoint");
        let record = crate::workspace::terminal_endpoint(&runtime, 1).with_extension("sock.record");
        let slot = fs::read(file).ok().map(|bytes| {
            let saved = Checkpoint::decode(&bytes, &header, &[]).unwrap();
            saved.core.sessions[0].tabs[0].columns[0].panes[0].clone()
        });
        if let Some(slot) = &slot {
            assert_eq!(
                slot.run.kind,
                if cut == "after-confirmation" {
                    RunKind::Confirmed
                } else {
                    RunKind::StartIntent
                }
            );
        }
        assert_eq!(slot.is_none(), cut == "before-intent");
        if cut == "before-intent" {
            assert!(runtime.join(".recovery.checkpoint.tmp").is_file());
        }
        assert_eq!(
            record.exists(),
            matches!(cut, "empty-record" | "after-ready" | "after-confirmation")
        );
        if cut == "empty-record" {
            assert_eq!(fs::metadata(&record).unwrap().len(), 0);
        }
        let starts = || fs::read_to_string(root.join("starts")).unwrap_or_default();
        let live = matches!(cut, "after-ready" | "after-confirmation");
        assert_eq!(starts(), if live { "start\n" } else { "" });

        sessions::tests::script(&root.join("venus"), supervisor::tests::ADMITTED_VENUS);
        fs::write(
            root.join("config.toml"),
            "[terminal]\nfont_fallbacks = []\n[anima]\nenabled = false\n[shell]\ncommand = [\"sh\", \"-c\", \"exec sleep 60\"]\n",
        )
        .unwrap();
        let fresh = matches!(cut, "before-intent" | "before-record");
        let mut command = Command::new(&image);
        if fresh {
            command.env("EON_TEST_HOSTLESS", &root);
        }
        let child = command
            .args(["--exact", TEST, "--nocapture"])
            .env("EON_TEST_START_REPLACEMENT", &root)
            .env("EON_RUNTIME_DIR", &root)
            .env_remove("EON_WINDOW_RUNTIME_DIR")
            .env("EON_CONFIG_HOME", &root)
            .env("HOME", &root)
            .env("XDG_STATE_HOME", root.join("state"))
            .current_dir(&root)
            .spawn()
            .unwrap();
        let mut child = ChildGuard::new(child);
        let result = root.join("replacement-result");
        let bound = Duration::from_secs(10);
        if fresh {
            let (generation, sock, snapshot) = wait_for(
                "fresh replacement in same launch",
                bound,
                || {
                    assert!(!result.exists(), "{cut}: {:?}", fs::read_to_string(&result));
                    let entries = fs::read_dir(root.join("generations")).ok()?;
                    for entry in entries.flatten() {
                        let generation = entry.file_name().into_string().ok()?;
                        if generation == LIFE {
                            continue;
                        }
                        let sock = entry.path().join("eon.sock");
                        if let Ok(control::ControlResponse::Workspace(Response::Snapshot(snapshot))) =
                            control::send_action(&sock, Action::Workspace(WorkspaceAction::Inspect))
                            && snapshot
                                .tabs
                                .iter()
                                .any(|tab| tab.panes().any(|pane| pane.live))
                        {
                            return Some((generation, sock, snapshot));
                        }
                    }
                    None
                },
            );
            assert!(snapshot.recovery.is_none());
            assert!(!runtime.join("identity").exists());
            assert!(!runtime.join("recovery.checkpoint").exists());
            assert!(matches!(
                control::send_stop_on(UnixStream::connect(sock).unwrap(), &generation).unwrap(),
                eon_workspace_protocol::stop::Reply::Stopped { .. }
            ));
        } else if live {
            let sock = runtime.join("eon.sock");
            let slot = slot.unwrap();
            let snapshot = wait_for("replacement snapshot", bound, || {
                assert!(!result.exists(), "{cut}: {:?}", fs::read_to_string(&result));
                match control::send_action(&sock, Action::Workspace(WorkspaceAction::Inspect)) {
                    Ok(control::ControlResponse::Workspace(Response::Snapshot(s))) => Some(s),
                    _ => None,
                }
            });
            assert_eq!(snapshot.recovery.unwrap().code, "checkpoint-restored");
            let pane = &snapshot.tabs[0].columns[0].panes[0];
            assert_eq!(pane.id, slot.id);
            assert!(pane.live);
            let status = control::probe_generation_runtime(&sock).unwrap();
            assert_eq!(status.terminal_inventory.len(), 1);
            assert_eq!(status.terminal_inventory[0].terminal, slot.run.terminal_id);
            assert_eq!(status.terminal_inventory[0].run, slot.run.run_id);
            assert!(matches!(
                control::send_stop_on(UnixStream::connect(sock).unwrap(), LIFE).unwrap(),
                eon_workspace_protocol::stop::Reply::Stopped { .. }
            ));
        }
        let result = wait_for("replacement completed", bound, || {
            fs::read_to_string(&result).ok()
        });
        assert!(child.wait().unwrap().success());
        let expected = if live || fresh { "exit 0" } else { "record" };
        assert!(result.contains(expected), "{cut}: {result}");
        if matches!(cut, "before-intent" | "before-record") {
            assert!(!result.contains("retained"), "{cut}: {result}");
            assert_eq!(
                crate::generation::NamespaceLock::acquire(
                    crate::generation::Namespace::standalone(&root)
                )
                .unwrap()
                .select(&header.active_build)
                .unwrap(),
                None
            );
        }
        assert_eq!(
            starts(),
            if live || fresh { "start\n" } else { "" },
            "{cut}"
        );
    }
}

#[test]
fn hostless_recovery_refuses_damaged_checkpoint_and_never_redirects_exact_attach() {
    use std::{env, process::Command};
    const TEST: &str = "supervisor::durability::tests::crash_across_start_publication_never_replays_a_missing_or_live_run";
    for case in ["damaged", "unsafe", "exact"] {
        let root = TempDir::private();
        let runtime = crate::generation::generation_directory(&root, LIFE);
        prepare_runtime(&runtime).unwrap();
        let header = header(&root);
        crate::generation::Identity::initial(LIFE, &header.active_build, None)
            .publish(&runtime)
            .unwrap();
        drop(
            crate::supervisor::lock_supervisor_lifecycle(&crate::supervisor::supervisor_lock_path(
                &root, LIFE,
            ))
            .unwrap(),
        );
        let canonical = runtime.join("recovery.checkpoint");
        if case == "damaged" {
            crate::private_file::publish(&canonical, b"invalid").unwrap();
        }
        if case == "unsafe" {
            std::os::unix::fs::symlink(root.join("elsewhere"), &canonical).unwrap();
        }
        let mut child = Command::new(env::current_exe().unwrap());
        child
            .args(["--exact", TEST, "--nocapture"])
            .env("EON_TEST_START_REPLACEMENT", &root)
            .env("EON_RUNTIME_DIR", &root)
            .env_remove("EON_WINDOW_RUNTIME_DIR")
            .env("EON_CONFIG_HOME", &root)
            .env("HOME", &root)
            .env("XDG_STATE_HOME", root.join("state"))
            .current_dir(&root);
        if case == "exact" {
            child.env("EON_TEST_EXACT_LIFETIME", "1");
        }
        let result = child.output().unwrap();
        assert!(result.status.success(), "{result:?}");
        let result = fs::read_to_string(root.join("replacement-result")).unwrap();
        assert!(result.contains("no live recovery"), "{case}: {result}");
        if case == "exact" {
            assert!(result.contains("named lifetime has ended"), "{result}");
            assert!(!runtime.exists());
        } else {
            assert!(result.contains("retained"), "{case}: {result}");
            assert!(runtime.join("identity").exists());
            if case == "damaged" {
                assert_eq!(fs::read(&canonical).unwrap(), b"invalid");
            } else {
                assert_eq!(fs::read_link(&canonical).unwrap(), root.join("elsewhere"));
            }
        }
        assert!(
            fs::read_dir(root.join("generations"))
                .unwrap()
                .all(|entry| { entry.unwrap().file_name() == LIFE }),
            "no fresh lifetime without authorization"
        );
        assert!(!root.join("starts").exists());
    }
}
