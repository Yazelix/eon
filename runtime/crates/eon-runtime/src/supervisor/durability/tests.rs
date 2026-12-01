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
                    &mut Vec::new(),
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
    Header {
        namespace: root.to_str().unwrap().into(),
        generation: LIFE.into(),
        created_build: LIFE.into(),
        active_build: LIFE.into(),
    }
}

fn launch_initial_pane(
    root: &std::path::Path,
    fail_confirmation_sync: bool,
) -> (
    StartPump,
    Vec<RunningSession>,
    crate::session_registry::Registration,
) {
    let runtime = crate::generation::generation_directory(root, LIFE);
    prepare_runtime(&runtime).unwrap();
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
    let worker = Worker::start_with(header(root), move |stage| {
        if stage == Stage::Rename {
            revision += 1;
            crash_start_at(if revision == 1 {
                "before-intent"
            } else {
                "after-ready"
            });
        }
        if stage == Stage::DirectorySync && revision == 2 && fail_confirmation_sync {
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
    let registry = Registry::in_test_directory(root.join("sessions"));
    let member = registry.create(None).unwrap();
    let log = DiagnosticLog::open_in(Ok(root.join("logs")), LIFE, "eon");
    let mut rows = Vec::new();
    let mut initial = vec!["sleep".into(), "60".into()];
    WorkspaceSet::registered_pending(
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
    (pump, rows, member)
}

#[test]
fn uncertain_initial_confirmation_keeps_the_ready_run_and_reports_registration() {
    let root = TempDir::private();
    let (mut pump, mut rows, member) = launch_initial_pane(&root, true);
    let report = pump.bootstrap_checkpoint_failure(Some(&member)).unwrap();
    let failure = pump.durability.last_checkpoint_failure.as_ref().unwrap();
    let effect = failure.checkpoint.as_ref().unwrap();
    assert_eq!(failure.code, "checkpoint-failed");
    assert_eq!(
        effect.durability,
        eon_workspace_protocol::v52::Durability::Uncertain
    );
    assert_eq!(effect.started, [rows[0].id.clone()]);
    assert_eq!(effect.registrations, [member.id]);
    assert!(report.contains("uncertain"));
    assert_eq!(fs::read_to_string(root.join("starts")).unwrap(), "start\n");
    sessions::stop_managed_sessions(&mut rows, Duration::from_secs(5)).unwrap();
}

#[test]
fn crash_across_start_publication_never_replays_a_missing_or_live_run() {
    use std::{env, os::unix::process::ExitStatusExt, path::PathBuf, process::Command};
    if let Some(root) = env::var_os("EON_TEST_START_CUT_ROOT") {
        launch_initial_pane(&PathBuf::from(root), false);
        panic!("Start did not reach the requested crash point");
    }
    for cut in [
        "before-intent",
        "before-record",
        "empty-record",
        "after-ready",
        "after-confirmation",
    ] {
        let root = TempDir::private();
        let image = env::current_exe().unwrap();
        let status = Command::new(image)
            .args(["--exact","supervisor::durability::tests::crash_across_start_publication_never_replays_a_missing_or_live_run"])
            .env("EON_TEST_START_CUT_ROOT",root.as_os_str()).env(CUT,cut).status().unwrap();
        assert_eq!(status.signal(), Some(9), "{cut}");
        let runtime = crate::generation::generation_directory(&root, LIFE);
        let record = crate::workspace::terminal_endpoint(&runtime, 1).with_extension("sock.record");
        let file = runtime.join("recovery.checkpoint");
        let acquired = sessions::acquire_generation_sessions(
            &runtime,
            crate::supervisor::LaunchMode::Workspace,
            LIFE,
            &[],
            None,
            Instant::now() + Duration::from_secs(6),
        );
        let spawned = fs::read_to_string(root.join("starts")).unwrap_or_default();
        if cut == "before-intent" {
            assert!(acquired.unwrap().is_empty());
            assert!(!file.exists() && !record.exists() && spawned.is_empty());
            continue;
        }
        let saved = Checkpoint::decode(&fs::read(file).unwrap(), &header(&root), &[]).unwrap();
        let slot = &saved.core.sessions[0].tabs[0].columns[0].panes[0];
        if cut == "empty-record" {
            let error = acquired
                .err()
                .expect("the incomplete record must refuse the complete acquisition");
            assert!(error.contains("record"), "{error}");
            assert_eq!(fs::metadata(record).unwrap().len(), 0);
            assert!(spawned.is_empty());
        } else if cut == "before-record" {
            assert!(acquired.unwrap().is_empty());
            assert!(!record.exists() && spawned.is_empty());
        } else {
            let mut acquired = acquired.unwrap();
            let registry = Registry::in_test_directory(root.join("sessions"));
            let restored = WorkspaceSet::restore_crashed(
                &saved.core,
                &acquired,
                IdAllocator::new(runtime.clone(), 1).unwrap(),
                Some(registry),
                None,
                &root,
                crate::workspace::tests::catalog(),
            )
            .unwrap()
            .0;
            let actual: Vec<_> = acquired
                .iter()
                .map(|s| (s.id.clone(), s.run_id().to_owned()))
                .collect();
            sessions::stop_managed_sessions(&mut acquired, Duration::from_secs(5)).unwrap();
            assert_eq!(
                actual,
                [(slot.run.terminal_id.clone(), slot.run.run_id.clone())]
            );
            let pane = &restored.snapshots()[0].tabs[0].columns[0].panes[0];
            assert_eq!(pane.id, slot.id);
            assert_eq!(pane.session, slot.run.terminal_id);
            assert!(!pane.endpoint.is_empty());
            assert_eq!(spawned, "start\n");
            assert_eq!(fs::read_to_string(root.join("starts")).unwrap(), spawned);
        }
        assert_eq!(
            slot.run.kind,
            if cut == "after-confirmation" {
                RunKind::Confirmed
            } else {
                RunKind::StartIntent
            }
        );
    }
}
