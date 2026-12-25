//! Use the existing detached supervisor with two actual Orbit leases. Only the
//! post-reply observation and the filesystem fault are controlled by the test.
use super::*;
use crate::{generation::cleanup_metadata, test_support::ChildGuard};
use eon_workspace_protocol::stop;
use std::os::unix::net::UnixListener;

#[test]
fn stop_cli_process() {
    let Some(root) = env::var_os("EON_TEST_R9_CLI").map(PathBuf::from) else {
        return;
    };
    if env::var_os("EON_TEST_R9_FRESH").is_some() {
        let mut inputs = inputs(&root, "a");
        inputs.venus = root.join("venus");
        assert_eq!(
            launch_current(
                &inputs,
                LaunchMode::Workspace,
                &["sh".into(), "-c".into(), "exec sleep 60".into()],
                true,
                false,
                "eon",
                &LaunchOptions {
                    directory: Some(root.clone()),
                    ..Default::default()
                },
            )
            .unwrap(),
            0
        );
        return;
    }
    if env::var_os("EON_TEST_R9_LAUNCH_GATE").is_some() {
        let result = launch_current(
            &inputs(&root, "a"),
            LaunchMode::Workspace,
            &[],
            true,
            false,
            "eon",
            &LaunchOptions::default(),
        );
        panic!("launch probe escaped reservation: {result:?}");
    }
    let status = crate::windows::stop_window(
        &inputs(&root, "a"),
        OsStr::new(&format!("w-{LIFE}")),
        Some(OsStr::new(LIFE)),
        true,
    )
    .unwrap();
    assert_eq!(status, i32::from(root.join("partial-stop").exists()));
}

fn launch_cli(fixture: &Fixture, gate: Option<&Path>, proof_failure: bool) -> ChildGuard {
    let root = &fixture.root;
    let log = File::create(root.join("stop-cli-output")).unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "supervisor::update::handoff::tests::recovery_stop::stop_cli_process",
            "--nocapture",
        ])
        .env("EON_TEST_R9_CLI", root)
        .env("EON_RUNTIME_DIR", root)
        .env("EON_TEST_STOP_WIRE_TRACE", root.join("stop-wire"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env_remove(WINDOW_RUNTIME)
        .env_remove("EON_TEST_STOP_OBSERVATION_GATE")
        .stdin(Stdio::null())
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    if let Some(path) = gate {
        command.env("EON_TEST_STOP_OBSERVATION_GATE", path);
    }
    if proof_failure {
        command.env(
            "EON_TEST_STOP_FAIL_DIR_SYNC",
            generation_directory(root, LIFE),
        );
    }
    ChildGuard::new(command.spawn().unwrap())
}

fn cli_exited(cli: &mut ChildGuard, fixture: &Fixture, cleared: bool) {
    until("Stop CLI exit", || cli.try_wait().unwrap().is_some());
    let out = fs::read_to_string(fixture.root.join("stop-cli-output")).unwrap();
    assert!(cli.wait().unwrap().success(), "{out}");
    assert!(
        out.contains(&format!(r#""checkpoint_cleared":{cleared}"#)),
        "{out}"
    );
    let expected = stop::encode_request(LIFE)
        .unwrap()
        .into_iter()
        .chain(
            stop::encode_reply(&stop::Reply::Stopped {
                generation: LIFE.into(),
                terminals: vec!["terminal-1".into(), "terminal-2".into()],
            })
            .unwrap(),
        )
        .collect::<Vec<_>>();
    assert_eq!(fs::read(fixture.root.join("stop-wire")).unwrap(), expected);
    assert!(
        out.contains(r#""terminals":["terminal-1","terminal-2"]"#),
        "{out}"
    );
}

#[test]
fn live_stop_keeps_its_wire_and_proves_its_own_clear() {
    for case in ["clear", "archive", "contended", "cli-sync-failure"] {
        let mut fixture = Fixture::start_persistent(None);
        let root = &fixture.root;
        let runtime = generation_directory(root, LIFE);
        assert!(
            crate::supervisor::try_lock_supervisor_lifecycle(&supervisor_lock_path(root, LIFE))
                .unwrap()
                .is_none()
        );
        assert!(runtime.join("recovery.checkpoint").is_file());
        if case == "archive" {
            crate::private_file::publish(
                &runtime.join("recovery.checkpoint.preserved.1"),
                b"archive",
            )
            .unwrap();
        }
        let _guard = (case == "contended")
            .then(|| lock_supervisor_lifecycle(&root.join(format!("stop-{LIFE}.lock"))).unwrap());
        let mut cli = launch_cli(&fixture, None, case == "cli-sync-failure");
        cli_exited(&mut cli, &fixture, case == "clear" || case == "archive");
        fixture.wait();
        assert!(!runtime.join("recovery.stop-reservation").exists());
        if case == "archive" {
            assert_eq!(
                fs::read(runtime.join("recovery.checkpoint.preserved.1")).unwrap(),
                b"archive"
            );
        }
    }
}

#[test]
fn reservation_survives_owner_exit_and_releases_on_cli_death() {
    for unsynced in [false, true] {
        let mut fixture = Fixture::start_persistent(unsynced.then_some("checkpoint-unlink-sync"));
        let runtime = generation_directory(&fixture.root, LIFE);
        assert!(runtime.join("recovery.checkpoint").is_file());
        let gate = fixture.root.join("observe.sock");
        let listener = UnixListener::bind(&gate).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut cli = launch_cli(&fixture, Some(&gate), false);
        let mut peer =
            crate::test_support::wait_for("matching Stopped before inspection", START, || {
                assert!(
                    cli.try_wait().unwrap().is_none(),
                    "{}",
                    fs::read_to_string(fixture.root.join("stop-cli-output")).unwrap()
                );
                listener.accept().ok().map(|(peer, _)| peer)
            });
        fixture.wait();
        assert!(!runtime.join("eon.sock").exists() && !runtime.join("update.sock").exists());
        assert!(!runtime.join("recovery.checkpoint").exists());
        let launch_inputs = inputs(&fixture.root, "a");
        let build = current_generation(&launch_inputs).unwrap();
        assert_ne!(LIFE, build);
        let identity = Identity::read(&runtime)
            .unwrap()
            .expect("reserved identity");
        assert_eq!(identity.active_build, build);
        let reservation = runtime.join("recovery.stop-reservation");
        let marker = fs::read(&reservation).unwrap();
        assert_eq!(marker.as_slice(), if unsynced { &[][..] } else { &[1] });
        let lock = supervisor_lock_path(&fixture.root, LIFE);
        {
            let _lifecycle = crate::supervisor::try_lock_supervisor_lifecycle(&lock)
                .unwrap()
                .expect("stopping owner released lifecycle");
            let reason = cleanup_metadata(&runtime).unwrap_err();
            assert!(reason.contains("Stop CLI holds reservation"), "{reason}");
            assert!(!crate::generation::recovery_stop::prepare_reuse(&runtime).unwrap());
        }
        if unsynced {
            let old = env::var_os("EON_R9_BASELINE_CLI")
                .expect("eon-test and package checks supply the pinned historical CLI");
            // The retired image is unavailable: the old attach still runs its own
            // inventory cleaner and cannot delegate into a test process afterward.
            fs::remove_file(bin(&fixture.root, "a").join("eon")).unwrap();
            let old = Command::new(old)
                .args(["window", "attach", &LIFE[3..]])
                .env("EON_RUNTIME_DIR", &fixture.root)
                .env("XDG_STATE_HOME", fixture.root.join("state"))
                .env_remove(WINDOW_RUNTIME)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&old.stderr);
            assert!(err.contains("residue recovery.stop-reservation"), "{err}");
            assert!(runtime.join("identity").is_file());
            eprintln!("baseline window attach: {err}");
            peer.write_all(&[1]).unwrap();
            cli_exited(&mut cli, &fixture, false);
        } else {
            let root = &fixture.root;
            assert_eq!(
                NamespaceLock::acquire(crate::generation::Namespace::standalone(root))
                    .unwrap()
                    .select(&build)
                    .unwrap()
                    .as_deref(),
                Some(LIFE)
            );
            let gate = root.join("launch.sock");
            let listener = UnixListener::bind(&gate).unwrap();
            listener.set_nonblocking(true).unwrap();
            let output = File::create(root.join("launch-probe-output")).unwrap();
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "supervisor::update::handoff::tests::recovery_stop::stop_cli_process",
                    "--nocapture",
                ])
                .env("EON_TEST_R9_CLI", root)
                .env("EON_TEST_R9_LAUNCH_GATE", &gate)
                .env("EON_CONFIG_HOME", root)
                .env("EON_RUNTIME_DIR", root)
                .env("XDG_STATE_HOME", root.join("state"))
                .env_remove(WINDOW_RUNTIME)
                .stdin(Stdio::null())
                .stdout(output.try_clone().unwrap())
                .stderr(output);
            for key in eon_workspace_protocol::launch::TERMINAL_MARKERS {
                command.env_remove(key);
            }
            let mut probe = ChildGuard::new(command.spawn().unwrap());
            let mut launched =
                crate::test_support::wait_for("launch deferred by reservation", START, || {
                    assert!(
                        probe.try_wait().unwrap().is_none(),
                        "{}",
                        fs::read_to_string(root.join("launch-probe-output")).unwrap(),
                    );
                    listener.accept().ok().map(|(peer, _)| peer)
                });
            launched.set_read_timeout(Some(START)).unwrap();
            let mut selected = [0; LIFE.len()];
            launched.read_exact(&mut selected).unwrap();
            assert_eq!(selected, LIFE.as_bytes());
            {
                let _namespace =
                    NamespaceLock::try_acquire(crate::generation::Namespace::standalone(root))
                        .unwrap()
                        .expect("launch lock released");
                let _lifecycle = crate::supervisor::try_lock_supervisor_lifecycle(&lock)
                    .unwrap()
                    .expect("lifecycle lock released");
                assert!(!runtime.join("eon.sock").exists());
                let directories: Vec<_> = fs::read_dir(root.join("generations"))
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name())
                    .collect();
                assert_eq!(directories, [OsStr::new(LIFE)]);
            }
            probe.finish();
            cli.finish();
            // The next real launch must reclaim the orphan, not require a
            // caller to run metadata cleanup first.
            assert!(runtime.join("identity").is_file());
            assert_eq!(fs::read(&reservation).unwrap(), [1]);
            sessions::tests::script(
                &root.join("venus"),
                crate::supervisor::tests::ADMITTED_VENUS,
            );
            let output = File::create(root.join("fresh-launch-output")).unwrap();
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "supervisor::update::handoff::tests::recovery_stop::stop_cli_process",
                    "--nocapture",
                ])
                .env("EON_TEST_R9_CLI", root)
                .env("EON_TEST_R9_FRESH", "1")
                .env_remove("EON_TEST_R9_LAUNCH_GATE")
                .env("EON_CONFIG_HOME", root)
                .env("HOME", root)
                .env("EON_RUNTIME_DIR", root)
                .env("XDG_STATE_HOME", root.join("state"))
                .env_remove(WINDOW_RUNTIME)
                .current_dir(root)
                .stdin(Stdio::null())
                .stdout(output.try_clone().unwrap())
                .stderr(output);
            for key in eon_workspace_protocol::launch::TERMINAL_MARKERS {
                command.env_remove(key);
            }
            let mut fresh = ChildGuard::new(command.spawn().unwrap());
            let (generation, socket) =
                crate::test_support::wait_for("fresh lifetime", START, || {
                    assert!(
                        fresh.try_wait().unwrap().is_none(),
                        "{}",
                        fs::read_to_string(root.join("fresh-launch-output")).unwrap()
                    );
                    fs::read_dir(root.join("generations"))
                        .unwrap()
                        .flatten()
                        .find_map(|entry| {
                            let generation = entry.file_name().into_string().ok()?;
                            if generation == LIFE {
                                return None;
                            }
                            let socket = entry.path().join("eon.sock");
                            let reply = crate::control::probe_generation_runtime(&socket).ok()?;
                            (!reply.terminal_inventory.is_empty()).then_some((generation, socket))
                        })
                });
            assert!(!runtime.exists());
            assert!(matches!(
                send_stop_on(connect_control(&socket).unwrap(), &generation).unwrap(),
                stop::Reply::Stopped { .. }
            ));
            until("fresh supervisor exit", || {
                fresh.try_wait().unwrap().is_some()
            });
            assert!(fresh.wait().unwrap().success());
        }
    }
}

#[test]
fn stop_drains_the_published_rename_before_unlink_and_reply() {
    serve_while_publishing(false);
}

#[test]
fn acknowledged_navigation_survives_a_failed_structural_write() {
    serve_while_publishing(true);
}

#[test]
fn failed_checkpoint_on_natural_exit_keeps_other_terminals_serviceable() {
    use crate::control::{ControlResponse::Workspace, send_action};
    use eon_workspace_protocol::v53::{Action, Response, WorkspaceAction};

    let mut fixture = Fixture::start_persistent(Some("checkpoint-rename-gate"));
    let listener = UnixListener::bind(fixture.root.join("worker.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    crate::test_support::wait_for(
        "Orbit's second terminal to read its exit gate",
        START,
        || {
            OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(fixture.root.join("exit-gate"))
                .ok()
        },
    )
    .write_all(b"exit\n")
    .unwrap();
    let mut held = crate::test_support::wait_for("publication after natural exit", START, || {
        listener.accept().ok().map(|(stream, _)| stream)
    });
    let socket = fixture.path("eon.sock");
    assert_eq!(
        use_terminal_while_publishing(&socket, "p1").tabs[0]
            .panes()
            .count(),
        1
    );
    held.write_all(&[0]).unwrap();
    let reply = send_action(&socket, Action::Workspace(WorkspaceAction::Inspect)).unwrap();
    let Workspace(Response::Snapshot(snapshot)) = reply else {
        panic!("Inspect after failed reap publication: {reply:?}");
    };
    let failure = snapshot
        .checkpoint_failure
        .expect("async checkpoint failure is visible");
    assert!(
        failure.detail.contains("test failure before rename"),
        "{failure:?}"
    );
    assert_eq!(snapshot.tabs[0].panes().count(), 1);
    assert_eq!(
        use_terminal_while_publishing(&socket, "p1").tabs[0]
            .panes()
            .count(),
        1
    );
    let mut cli = launch_cli(&fixture, None, false);
    until("Stop after failed reap publication", || {
        cli.try_wait().unwrap().is_some()
    });
    assert!(cli.wait().unwrap().success());
    fixture.wait();
}

#[test]
fn start_serves_existing_terminals_during_intent_and_confirmation() {
    use crate::control::{ControlResponse::Workspace, send_action};
    use eon_workspace_protocol::v53::{Action, Response, Side, WorkspaceAction};
    let mut fixture = Fixture::start_persistent(Some("checkpoint-writer-gate"));
    let listener = UnixListener::bind(fixture.root.join("worker.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    let gate = || {
        crate::test_support::wait_for("Start publication", START, || {
            listener.accept().ok().map(|(s, _)| s)
        })
    };
    let socket = fixture.path("eon.sock");
    let spawn = |action| {
        let socket = socket.clone();
        thread::spawn(move || send_action(&socket, action).unwrap())
    };
    let split = spawn(Action::MovePaneSideways(Side::Right));
    gate().write_all(&[1]).unwrap();
    assert!(matches!(
        split.join().unwrap(),
        Workspace(Response::Snapshot(_))
    ));
    let build = current_generation(&inputs(&fixture.root, "a")).unwrap();
    let header = crate::checkpoint::Header {
        namespace: fixture.root.to_str().unwrap().into(),
        generation: LIFE.into(),
        created_build: build.clone(),
        active_build: build,
    };
    let caller = crate::sessions::terminal_identity("terminal-1", &fixture.live_host(1).run_id);
    let directory = fixture.root.as_os_str().as_bytes().to_vec();
    let start_socket = socket.clone();
    let create = thread::spawn(move || {
        crate::control::send_action_from(
            Ok(&start_socket),
            Some(caller),
            Action::LaunchTab {
                directory,
                argv: vec![
                    b"/bin/sh".to_vec(),
                    b"-c".to_vec(),
                    b"exec sleep 60".to_vec(),
                ],
                focus: true,
            },
        )
        .unwrap()
    });
    for (index, target) in ["p1", "p2"].into_iter().enumerate() {
        let mut held = gate();
        let bytes = fs::read(fixture.path("recovery.checkpoint")).unwrap();
        let saved = crate::checkpoint::Checkpoint::decode(&bytes, &header, &[]).unwrap();
        let slot = saved.core.sessions[0]
            .tabs
            .iter()
            .flat_map(|t| &t.columns)
            .flat_map(|c| &c.panes)
            .find(|p| p.run.terminal_id == "terminal-4")
            .expect("same new run at both barriers");
        assert_eq!(
            slot.run.kind,
            if index == 0 {
                crate::checkpoint::RunKind::StartIntent
            } else {
                crate::checkpoint::RunKind::Confirmed
            }
        );
        let record = fixture.path(&format!("{}.sock.record", slot.run.terminal_id));
        assert_eq!(record.exists(), index == 1);
        let inspected = use_terminal_while_publishing(&socket, target);
        assert_eq!(inspected.tabs[0].panes().count(), 2);
        held.write_all(&[1]).unwrap();
    }
    crate::test_support::wait_for("new pane response", START, || {
        if let Ok((mut held, _)) = listener.accept() {
            held.write_all(&[1]).unwrap();
        }
        create.is_finished().then_some(())
    });
    let reply = create.join().unwrap();
    let Workspace(Response::Snapshot(complete)) = reply else {
        panic!("Start failed: {reply:?}\n{}", fixture.transcript())
    };
    assert_eq!(complete.tabs[0].selected_pane.as_deref(), Some("p2"));
    assert_eq!(
        complete
            .tabs
            .iter()
            .map(|tab| tab.panes().count())
            .sum::<usize>(),
        3
    );
    let new_session = spawn(Action::Workspace(WorkspaceAction::NewWorkspace {
        name: Some("live-start".into()),
        focus: true,
    }));
    let mut held = gate();
    let bytes = fs::read(fixture.path("recovery.checkpoint")).unwrap();
    let fresh = crate::checkpoint::Checkpoint::decode(&bytes, &header, &[]).unwrap();
    assert_eq!(
        fresh.core.sessions.len(),
        2,
        "new member's intent must own this gate"
    );
    let new_id = fresh.core.sessions[1].persistent_id.as_ref().unwrap();
    assert_ne!(Some(new_id), fresh.core.sessions[0].persistent_id.as_ref());
    assert!(fresh.core.terminal_id_high_water > 4);
    let focus = send_action(
        &socket,
        Action::Workspace(WorkspaceAction::FocusId("p1".into())),
    )
    .unwrap();
    assert!(
        matches!(focus, Workspace(Response::Snapshot(ref s)) if s.tabs[0].selected_pane.as_deref()==Some("p1")),
        "{focus:?}"
    );
    let mut stop = UnixStream::connect(&socket).unwrap();
    stop.write_all(&stop::encode_request(LIFE).unwrap())
        .unwrap();
    until(
        "Stop reached existing terminals during the new member's intent",
        || !fixture.record(1).exists() && !fixture.record(4).exists(),
    );
    held.write_all(&[1]).unwrap();
    let mut reply = Vec::new();
    stop.set_read_timeout(Some(START)).unwrap();
    stop.read_to_end(&mut reply).unwrap();
    assert!(matches!(
        stop::decode_reply(&reply).unwrap(),
        stop::Reply::Stopped { .. }
    ));
    let _ = new_session.join().unwrap();
    fixture.wait();
}

fn use_terminal_while_publishing(
    socket: &Path,
    target: &str,
) -> eon_workspace_protocol::v53::Snapshot {
    use crate::control::{ControlResponse::Workspace, send_action};
    use eon_workspace_protocol::v53::{Action, Response, TerminalInput, WorkspaceAction};
    let action = |request| send_action(socket, request).unwrap();
    assert!(matches!(
        action(Action::ReadTerminal {
            target: "p1".into()
        }),
        Workspace(Response::Text(_))
    ));
    assert!(matches!(
        action(Action::SendTerminal {
            target: "p1".into(),
            input: TerminalInput::Paste("x".into()),
            force: true
        }),
        Workspace(Response::Sent(_))
    ));
    let Workspace(Response::Snapshot(focused)) =
        action(Action::Workspace(WorkspaceAction::FocusId(target.into())))
    else {
        panic!("focus was unavailable")
    };
    assert_eq!(focused.tabs[0].selected_pane.as_deref(), Some(target));
    let Workspace(Response::Snapshot(inspected)) =
        action(Action::Workspace(WorkspaceAction::Inspect))
    else {
        panic!("Inspect was unavailable")
    };
    assert_eq!(inspected.tabs[0].selected_pane.as_deref(), Some(target));
    inspected
}

fn serve_while_publishing(rollback: bool) {
    use eon_workspace_protocol::v53::Action;
    let fault = if rollback {
        "checkpoint-rename-gate"
    } else {
        "checkpoint-writer-gate"
    };
    let mut fixture = Fixture::start_persistent(Some(fault));
    let listener = UnixListener::bind(fixture.root.join("worker.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    use crate::control::{ControlResponse::Workspace, send_action};
    use eon_workspace_protocol::v53::{Response, Side, WorkspaceAction};
    // Give each live terminal its own column. Focusing the other column is
    // selection-only, so it can proceed while the rename awaits storage.
    let socket = fixture.path("eon.sock");
    let layout = thread::spawn(move || send_action(&socket, Action::MovePaneSideways(Side::Right)));
    let mut first = crate::test_support::wait_for("two columns", START, || {
        listener.accept().ok().map(|(s, _)| s)
    });
    first.write_all(&[1]).unwrap();
    assert!(matches!(
        layout.join().unwrap().unwrap(),
        Workspace(Response::Snapshot(_))
    ));
    let pane = "p1".to_owned();
    let socket = fixture.path("eon.sock");
    let rename = thread::spawn(move || {
        crate::control::send_action(
            &socket,
            Action::RenamePane {
                pane,
                tag: None,
                name: Some("holding writer".into()),
            },
        )
    });
    let mut gate = crate::test_support::wait_for("writer after rename", START, || {
        listener.accept().ok().map(|(s, _)| s)
    });
    let socket = fixture.path("eon.sock");
    let action = |request| send_action(&socket, request).unwrap();
    let inspected = use_terminal_while_publishing(&socket, "p2");
    let original = inspected.tabs[0].panes().find(|p| p.id == "p1").unwrap();
    assert_ne!(original.pinned_name.as_deref(), Some("holding writer"));
    if rollback {
        gate.write_all(&[0]).unwrap();
        let failed = rename.join().unwrap().unwrap();
        assert!(
            matches!(failed, Workspace(Response::Failure(ref f)) if f.code == "checkpoint-unavailable"),
            "{failed:?}"
        );
        let Workspace(Response::Snapshot(restored)) =
            action(Action::Workspace(WorkspaceAction::Inspect))
        else {
            panic!("Inspect unavailable after rollback")
        };
        assert_eq!(restored.tabs[0].selected_pane.as_deref(), Some("p2"));
        assert_ne!(
            restored.tabs[0]
                .panes()
                .find(|p| p.id == "p1")
                .unwrap()
                .pinned_name
                .as_deref(),
            Some("holding writer")
        );
        fixture.stop();
        return;
    }
    let mut stop = UnixStream::connect(fixture.path("eon.sock")).unwrap();
    stop.write_all(&stop::encode_request(LIFE).unwrap())
        .unwrap();
    until("Stop completed terminal cleanup", || {
        !fixture.record(1).exists() && !fixture.record(2).exists()
    });
    assert!(fixture.path("recovery.checkpoint").is_file());
    stop.set_nonblocking(true).unwrap();
    assert_eq!(
        stop.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    gate.write_all(&[1]).unwrap();
    stop.set_nonblocking(false).unwrap();
    stop.set_read_timeout(Some(START)).unwrap();
    let mut reply = vec![];
    stop.read_to_end(&mut reply).unwrap();
    assert_eq!(
        stop::decode_reply(&reply).unwrap(),
        stop::Reply::Stopped {
            generation: LIFE.into(),
            terminals: vec!["terminal-1".into(), "terminal-2".into()]
        }
    );
    let _ = rename.join().unwrap();
    fixture.wait();
    assert!(!fixture.path("recovery.checkpoint").exists());
}

#[test]
fn partial_stop_returns_the_stopped_targets_while_supervisor_owns_lifecycle() {
    use rustix::process::{Pid, Signal, kill_process};
    struct Paused(Pid);
    impl Drop for Paused {
        fn drop(&mut self) {
            let _ = kill_process(self.0, Signal::CONT);
        }
    }
    let fixture = Fixture::start_persistent(None);
    let host = fixture.live_host(2);
    let pid = Pid::from_raw(host.process_id as i32).unwrap();
    kill_process(pid, Signal::STOP).unwrap();
    let paused = Paused(pid);
    fs::write(fixture.root.join("partial-stop"), b"").unwrap();
    let path = fixture.root.join("observation.sock");
    let gate = UnixListener::bind(&path).unwrap();
    gate.set_nonblocking(true).unwrap();
    let mut cli = launch_cli(&fixture, Some(&path), false);
    until("partial Stop CLI exit", || {
        cli.try_wait().unwrap().is_some()
    });
    let output = fs::read_to_string(fixture.root.join("stop-cli-output")).unwrap();
    assert!(cli.wait().unwrap().success(), "{output}");
    assert!(output.contains("stopped [terminal-1]"), "{output}");
    assert_eq!(gate.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    assert!(
        crate::supervisor::try_lock_supervisor_lifecycle(&supervisor_lock_path(
            &fixture.root,
            LIFE
        ))
        .unwrap()
        .is_none()
    );
    assert!(!fixture.record(1).exists() && fixture.record(2).exists());
    let wire = fs::read(fixture.root.join("stop-wire")).unwrap();
    let request = stop::encode_request(LIFE).unwrap();
    let reply = wire.strip_prefix(request.as_slice()).unwrap();
    assert!(
        matches!(stop::decode_reply(reply).unwrap(), stop::Reply::Failure { code, .. } if code == "stop-failed")
    );
    // Drop tears down the isolated fixture; this case sent exactly one Reserved Stop.
    drop(paused);
}

#[test]
fn large_partial_stop_identifies_every_target_within_the_failure_wire_budget() {
    let root = crate::test_support::TempDir::private();
    let log = DiagnosticLog::open_in(Ok(root.to_path_buf()), LIFE, "workspace");
    let dense: Vec<_> = (1000..1256).map(|n| format!("terminal-{n}")).collect();
    assert_eq!(
        crate::supervisor::partial_stop_targets(&dense, &log),
        "stopped terminal numbers [1000-1255]"
    );
    let sparse: Vec<_> = (0..256u64)
        .map(|n| format!("terminal-{}", u64::MAX - 2 * n))
        .collect();
    let detail = crate::supervisor::partial_stop_targets(&sparse, &log);
    let path = detail.strip_prefix("256 stopped targets in ").unwrap();
    assert!(
        fs::read_to_string(path)
            .unwrap()
            .contains(&format!("stopped [{}]", sparse.join(", ")))
    );
    stop::encode_reply(&stop::Reply::Failure {
        code: "stop-failed".into(),
        detail,
    })
    .unwrap();
}
