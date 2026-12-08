//! Classify the whole acquired set before allocating a registry identity or starting Venus.
use super::*;
use crate::checkpoint::{
    Header,
    recovery::{Archive, Error, Source},
};
use eon_workspace_protocol::v53::{Recovery, RecoveryState};

/// Discovery may inspect an additional tombstone. Count only surviving live
/// candidates, before taking any lease or interpreting a damaged checkpoint.
pub(super) fn check_live_bound(count: usize) -> Result<(), String> {
    let limit = eon_workspace_protocol::v53::MAX_SESSIONS;
    if count > limit {
        return Err(format!(
            "capacity: recovery discovered {count} live terminals; limit is {limit}"
        ));
    }
    Ok(())
}

pub(super) fn header(root: &Path, identity: &Identity) -> Result<Header, String> {
    Ok(Header {
        namespace: root
            .to_str()
            .ok_or("checkpoint-unavailable: namespace is not UTF-8")?
            .into(),
        generation: identity.generation.clone(),
        created_build: identity.created_build.clone(),
        active_build: identity.active_build.clone(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "validated recovery resources stay explicit"
)]
pub(super) fn open(
    pump: &mut StartPump,
    source: Source,
    header: Header,
    runtime: &Path,
    sessions: &[RunningSession],
    ids: workspace::IdAllocator,
    registry: Option<Registry>,
    catalog: managed_environment::PopupCatalog,
    directory: &Path,
) -> Result<(WorkspaceSet, Option<String>), String> {
    let mut failure = source.damage.clone();
    let restored = if let Some(checkpoint) = &source.checkpoint {
        match WorkspaceSet::restore_crashed(
            &checkpoint.core,
            sessions,
            ids.clone(),
            registry.clone(),
            env::home_dir(),
            directory,
            catalog.clone(),
        ) {
            Ok(result) => Some(result),
            Err(reason) => {
                failure = Some(reason);
                None
            }
        }
    } else {
        None
    };
    let mut report = Recovery {
        state: RecoveryState::Restored,
        code: "checkpoint-restored".into(),
        detail: "restored the original workspace".into(),
        preserved_path: None,
    };
    let mut archive = None;
    let mut preserved = Ok(None);
    let (mut set, target) = if let Some(result) = restored {
        result
    } else {
        let mut set = WorkspaceSet::registered_recovered(
            registry,
            None,
            ids,
            directory.to_owned(),
            env::home_dir(),
            sessions
                .iter()
                .map(|session| {
                    (
                        session.number,
                        workspace::Session {
                            id: session.id.clone(),
                            endpoint: session.endpoint.clone(),
                        },
                    )
                })
                .collect(),
            catalog,
        )?;
        if let Some(checkpoint) = &source.checkpoint {
            set.advance_recovered_allocator(checkpoint.core.terminal_id_high_water)?;
        }
        report.state = RecoveryState::Degraded;
        report.code = failure
            .as_ref()
            .map_or("absent", |damage| damage.code())
            .into();
        report.detail = failure
            .as_ref()
            .map_or("recovery checkpoint missing", |damage| damage.detail())
            .into();
        preserved = source.preserve(runtime, &mut archive);
        let target = set.snapshot().workspace;
        (set, Some(target))
    };
    if let Some(target) = &target {
        set.registered_recovery(target, Err(crate::session_registry::Failure::busy()));
    }
    let publish = preserved.and_then(|path| {
        report.preserved_path = path.map(|p| p.as_os_str().as_bytes().to_owned());
        let observed = archive
            .as_ref()
            .map_or_else(|| source.observed(), Archive::observed);
        let previous = source.checkpoint.as_ref().map_or(0, |c| c.core.revision);
        pump.open_checkpoint(header.clone(), source.checkpoint)?;
        let revision = previous
            .checked_add(1)
            .ok_or("capacity: checkpoint revisions exhausted")?;
        let core = set
            .recovery_core(revision, &|id| super::durability::live_run(sessions, id))
            .map_err(|e| e.to_string())?;
        pump.commit_checkpoint(core, Some(observed))
            .map_err(|e| format!("cannot publish recovered workspace: {e}"))
    });
    if let Err(e) = publish {
        if report.detail != e {
            report.detail = format!("{}; {e}", report.detail);
        }
        if !pump.durability.sync_pending() {
            pump.refuse_checkpoint(e);
            pump.durability.recovery_retry = Some(Retry { header, archive });
        }
    }
    report.detail.truncate(
        report
            .detail
            .floor_char_boundary(eon_workspace_protocol::v53::MAX_DETAIL_BYTES),
    );
    set.set_recovery(report);
    Ok((set, target))
}

pub(super) struct Retry {
    header: Header,
    archive: Option<Archive>,
}

impl SupervisorState {
    pub(super) fn repair_before_start(
        &mut self,
        inputs: &Inputs,
        config: &Path,
    ) -> Result<(), Failure> {
        let Some(mut retry) = self.start_pump.durability.recovery_retry.take() else {
            return Ok(());
        };
        self.rebuild_checkpoint(inputs, config, &mut retry)
            .map_err(|error| {
                if !self.start_pump.durability.sync_pending() {
                    self.start_pump.refuse_checkpoint(error.to_string());
                    self.start_pump.durability.recovery_retry = Some(retry);
                }
                let failure = structural::persistence_error(error, vec![], vec![], vec![], vec![]);
                if failure.checkpoint.is_some() {
                    self.start_pump.durability.last_checkpoint_failure = Some(failure.clone());
                }
                failure
            })
    }

    fn rebuild_checkpoint(
        &mut self,
        inputs: &Inputs,
        config: &Path,
        retry: &mut Retry,
    ) -> Result<(), Error> {
        let runtime = self
            .workspaces
            .as_ref()
            .unwrap()
            .runtime_directory()
            .to_owned();
        let root = Path::new(&retry.header.namespace);
        validate_private_directory(root).map_err(Error::Io)?;
        if !Namespace::from_root(root).admits_lifetime(&runtime) {
            return Err(Error::Io("invalid recovery lifetime directory".into()));
        }
        let identity = Identity::read(&runtime).map_err(Error::Io)?;
        if !identity.is_some_and(|identity| {
            identity.matches(
                &retry.header.generation,
                &retry.header.created_build,
                &retry.header.active_build,
            )
        }) {
            return Err(Error::Io(format!(
                "private identity at {} no longer matches the checkpoint owner",
                runtime.join("identity").display()
            )));
        }
        let set = self.workspaces.as_mut().unwrap();
        if let Some(archive) = &retry.archive {
            archive.sync(&runtime).map_err(Error::Io)?;
            set.record_recovery_archive(&archive.path);
        }
        let source = Source::inspect(&retry.header, &self.active_build).map_err(Error::Io)?;
        let original = source.checkpoint.as_ref().map(|saved| &saved.core);
        let revision = original.map_or(0, |core| core.revision);
        let mut core = set
            .recovery_core(revision, &|id| durability::live_run(&self.sessions, id))
            .map_err(Error::Codec)?;
        if let Some(original) = original {
            core.terminal_id_high_water = core
                .terminal_id_high_water
                .max(original.terminal_id_high_water);
        }
        let next =
            revision
                .checked_add(1)
                .ok_or(Error::Codec(crate::checkpoint::Error::Invalid(
                    "revision exhausted",
                )))?;
        if retry.archive.is_none()
            && (source.damage.is_some() || original.is_some_and(|saved| *saved != core))
            && let Some(path) = source
                .preserve(&runtime, &mut retry.archive)
                .map_err(Error::Io)?
        {
            set.record_recovery_archive(&path);
        }
        let observed = retry
            .archive
            .as_ref()
            .map_or_else(|| source.observed(), Archive::observed);
        set.advance_recovered_allocator(core.terminal_id_high_water)
            .map_err(Error::Io)?;
        core.revision = next;
        self.start_pump
            .open_checkpoint(retry.header.clone(), source.checkpoint)
            .map_err(Error::Io)?;
        self.publish_core(inputs, Some(config), core, Some(observed), None)
    }
}

#[test]
fn recovery_marker_sweep_leaves_unknown_or_unsafe_residue_occupying_the_lifetime() {
    use crate::test_support::TempDir;
    use std::fs;
    use std::os::unix::fs::symlink;

    let root = TempDir::private();
    let build = "g1-00000000000000000000000000000001";
    let runtime = crate::generation::generation_directory(&root, build);
    prepare_runtime(&runtime).unwrap();
    Identity::initial(build, build, None)
        .publish(&runtime)
        .unwrap();
    let target = root.join("untouched");
    fs::write(&target, b"keep").unwrap();
    for (name, link) in [
        ("notes.sock.pending", false),
        ("notes.quick", false),
        ("notes.quick.1-2-3.pending", false),
        ("terminal-2.sock.pending", true),
        ("terminal-2.quick", true),
        ("terminal-2.quick.1-2-3.pending", true),
    ] {
        let path = runtime.join(name);
        if link {
            symlink(&target, &path).unwrap();
        } else {
            crate::private_file::create(&path).unwrap();
        }
        sessions::settle_recovered_sessions(&runtime, vec![], Instant::now(), true).unwrap();
        let error = cleanup_metadata(&runtime).unwrap_err();
        assert!(error.contains(path.to_str().unwrap()), "{error}");
        assert_eq!(fs::symlink_metadata(&path).unwrap().is_symlink(), link);
        assert!(runtime.join("identity").is_file());
        fs::remove_file(path).unwrap();
    }
    assert_eq!(fs::read(&target).unwrap(), b"keep");
    cleanup_metadata(&runtime).unwrap();
}

#[test]
fn an_extra_live_run_beside_256_saved_slots_preserves_the_old_inode_and_opens_a_flat_checkpoint() {
    use crate::{checkpoint as disk, private_file, test_support::TempDir};
    use eon_workspace_protocol::v53::MAX_SESSIONS;
    use std::{
        fs,
        os::unix::{ffi::OsStringExt, fs::MetadataExt},
    };
    let root = TempDir::private();
    assert!(check_live_bound(MAX_SESSIONS).is_ok());
    assert!(
        check_live_bound(MAX_SESSIONS + 1)
            .unwrap_err()
            .starts_with("capacity:")
    );
    let mut full = disk::tests::full_slots(MAX_SESSIONS);
    full.header.namespace = root.to_str().unwrap().into();
    let runtime = crate::generation::generation_directory(&root, &full.header.generation);
    prepare_runtime(&runtime).unwrap();
    let file = runtime.join("recovery.checkpoint");
    let bytes = full.encode().unwrap();
    private_file::publish(&file, &bytes).unwrap();
    let inode = fs::metadata(&file).unwrap().ino();
    let mut live = [sessions::tests::leased_orbit_at(
        &runtime,
        MAX_SESSIONS + 1,
        "exec sleep 30",
        Duration::from_secs(5),
    )];
    let pair = live[0].run_id().to_string();
    let mut pump = StartPump::default();
    let source = Source::inspect(&full.header, &full.header.active_build).unwrap();
    let (set, fresh_registration) = open(
        &mut pump,
        source,
        full.header.clone(),
        &runtime,
        &live,
        workspace::IdAllocator::new(runtime.clone(), 1).unwrap(),
        None,
        workspace::tests::catalog(),
        &root,
    )
    .unwrap();
    let snapshot = set.snapshot();
    assert_eq!(fresh_registration, Some(snapshot.workspace.clone()));
    let report = snapshot.recovery.unwrap();
    assert_eq!(report.code, "over-capacity");
    let archive = PathBuf::from(OsString::from_vec(report.preserved_path.unwrap()));
    assert_eq!(fs::metadata(&archive).unwrap().ino(), inode);
    assert_eq!(fs::read(archive).unwrap(), bytes);
    let fresh = disk::Checkpoint::decode(&fs::read(file).unwrap(), &full.header, &[]).unwrap();
    let panes = &fresh.core.sessions[0].tabs[0].columns[0].panes;
    assert_eq!(panes.len(), 1);
    assert_eq!(panes[0].run.run_id, pair);
    assert_eq!(fresh.core.terminal_id_high_water, 257);
    assert!(fresh.core.revision > full.core.revision);
    // After another crash this member is now from a checkpoint, still with
    // a null ID. The allocator reservation alone cannot become a saved ID.
    let (mut set, _) = WorkspaceSet::restore_crashed(
        &fresh.core,
        &live,
        workspace::IdAllocator::new(runtime.clone(), 2).unwrap(),
        None,
        None,
        &root,
        workspace::tests::catalog(),
    )
    .unwrap();
    let mut registry = Registry::in_test_directory(root.join("sessions"));
    registry.inject(Some(session_registry::Fault::RecordBeforePublish));
    let error = registry.create(None).unwrap_err();
    let reserved = error.reserved_id.clone().unwrap();
    set.registered_recovery(&snapshot.workspace, Err(error));
    assert!(matches!(
        set.next_registration(),
        Some((target, session_registry::Operation::Lookup(id))) if target == snapshot.workspace && id == reserved
    ));
    let pending = set
        .recovery_core(3, &|id| super::durability::live_run(&live, id))
        .unwrap();
    assert!(pending.sessions[0].persistent_id.is_none());
    set.registration_started(&snapshot.workspace);
    set.registered_recovery(&snapshot.workspace, registry.lookup(&reserved));
    assert!(set.next_registration().is_none());
    assert!(set.snapshot().workspaces[0].registration_error.is_some());
    assert_eq!(
        sessions::stop_managed_sessions(&mut live, Duration::from_secs(5)).unwrap(),
        ["terminal-257"]
    );
}

#[test]
fn failed_archive_rename_or_directory_sync_retains_the_original_and_refuses_writes() {
    use crate::{
        checkpoint::{self as disk, recovery::ARCHIVE_FAULT},
        private_file::{self, Stage},
        test_support::TempDir,
    };
    use std::{fs, os::unix::fs::MetadataExt};
    let root = TempDir::private();
    let mut expected = disk::tests::full_slots(2);
    expected.header.namespace = root.to_str().unwrap().into();
    let runtime = crate::generation::generation_directory(&root, &expected.header.generation);
    prepare_runtime(&runtime).unwrap();
    let canonical = runtime.join("recovery.checkpoint");
    let log = DiagnosticLog::open_in(Ok(root.join("log")), &expected.header.generation, "eon");
    let mut live = [sessions::tests::leased_orbit_at(
        &runtime,
        1,
        "exec sleep 90",
        Duration::from_secs(5),
    )];
    for fault in [Stage::Rename, Stage::DirectorySync] {
        private_file::publish(&canonical, b"damaged").unwrap();
        let inode = fs::metadata(&canonical).unwrap().ino();
        let source = Source::inspect(&expected.header, &expected.header.active_build).unwrap();
        ARCHIVE_FAULT.set(Some(fault));
        let mut pump = StartPump::default();
        let (set, _) = open(
            &mut pump,
            source,
            expected.header.clone(),
            &runtime,
            &live,
            workspace::IdAllocator::new(runtime.clone(), 1).unwrap(),
            None,
            workspace::tests::catalog(),
            &root,
        )
        .unwrap();
        ARCHIVE_FAULT.set(None);
        let snapshot = set.snapshot();
        assert!(snapshot.tabs[0].columns[0].panes[0].live);
        let report = snapshot.recovery.unwrap();
        assert_eq!(report.state, RecoveryState::Degraded);
        assert!(report.preserved_path.is_none());
        assert!(sessions::read_history(&mut live[0], &log).is_ok());
        assert!(pump.commit_checkpoint(expected.core.clone(), None).is_err());
        assert_eq!(canonical.exists(), fault == Stage::Rename);
        let entries: Vec<_> = fs::read_dir(&runtime)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("recovery.checkpoint")
            })
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(fs::metadata(&entries[0]).unwrap().ino(), inode);
        assert_eq!(fs::read(&entries[0]).unwrap(), b"damaged");
        let retry = pump.durability.recovery_retry.unwrap();
        if fault == Stage::DirectorySync {
            let archive = retry.archive.unwrap();
            archive.sync(&runtime).unwrap();
            assert_eq!(archive.path, entries[0]);
            assert!(!canonical.exists());
            private_file::publish(&archive.path, b"different checkpoint").unwrap();
            assert!(
                archive
                    .sync(&runtime)
                    .unwrap_err()
                    .contains("checkpoint conflict")
            );
        } else {
            assert!(retry.archive.is_none());
        }
    }
    sessions::stop_managed_sessions(&mut live, Duration::from_secs(5)).unwrap();
}

#[test]
fn repaired_checkpoint_allows_start_in_the_same_window_after_preservation() {
    use crate::{
        checkpoint::{self as disk, recovery::ARCHIVE_FAULT},
        private_file::{self, Stage},
        test_support::{TempDir, wait_for},
    };
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    let root = TempDir::private();
    let generation = "g1-00000000000000000000000000000001";
    let identity = Identity::initial(generation, generation, None);
    let header = header(&root, &identity).unwrap();
    let runtime = crate::generation::generation_directory(&root, generation);
    let path = runtime.join("recovery.checkpoint");
    let config = root.join("config.toml");
    fs::write(&config, "[shell]\ncommand = [\"/bin/sh\"]\n").unwrap();
    prepare_runtime(&runtime).unwrap();
    identity.publish(&runtime).unwrap();
    let live =
        sessions::tests::leased_orbit_at(&runtime, 1, "exec sleep 90", Duration::from_secs(5));
    let original_run = live.run_id().to_owned();
    let mut original = disk::tests::full_slots(2);
    original.header = header.clone();
    original.core.terminal_id_high_water = 8;
    let original_pane = &mut original.core.sessions[0].tabs[0].columns[0].panes[0];
    original_pane.run.run_id.clone_from(&original_run);
    original_pane.pinned_name = Some("saved-only name".into());
    original.sections.push(disk::Section {
        name: "external".into(),
        required: false,
        payload: vec![1, 2, 3],
    });
    let bytes = original.encode().unwrap();
    private_file::publish(&path, &bytes).unwrap();
    let inode = fs::metadata(&path).unwrap().ino();
    let registry = Registry::in_test_directory(root.join("state/eon/sessions"));
    let mut inputs = crate::fixtures::inputs();
    inputs.orbit = std::env::var_os("ORBIT_BIN").unwrap().into();
    let start = |state: &mut SupervisorState| {
        dispatch_as(
            Incoming::Request(Request {
                id: request_id(),
                caller: None,
                action: Action::CreatePane {
                    tab: None,
                    argv: vec![],
                    focus: false,
                },
            }),
            Principal::Owner,
            state,
            &inputs,
            &root,
            &runtime,
            generation,
        )
    };
    let reject = |state: &mut SupervisorState| {
        let Dispatched::Reply(ControlResponse::Workspace(Response::Failure(failure)), _) =
            start(state)
        else {
            panic!("Start must fail before preservation and registration are confirmed");
        };
        assert_eq!(state.sessions.len(), 1);
        assert_eq!(state.sessions[0].run_id(), original_run);
        failure
    };
    let archives = || {
        fs::read_dir(&runtime)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|entry| {
                entry
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("recovery.checkpoint.preserved.")
            })
            .collect::<Vec<_>>()
    };
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let source = Source::inspect(&header, generation).unwrap();
    let mut pump = StartPump::default();
    let (set, target) = open(
        &mut pump,
        source,
        header.clone(),
        &runtime,
        std::slice::from_ref(&live),
        workspace::IdAllocator::new(runtime.clone(), 1).unwrap(),
        Some(registry.clone()),
        workspace::tests::catalog(),
        &root,
    )
    .unwrap();
    let mut state = tests::admission_state(&root, Some(set), vec![live]);
    state.start_pump = pump;
    state.registry_worker = Some(session_registry::Worker::start(registry.clone()).unwrap());
    state
        .workspaces
        .as_mut()
        .unwrap()
        .queue_registration(&target.unwrap());
    state.poll_registry(&inputs, &root, &runtime, generation);
    assert!(state.registry_pending.is_none());
    let denied = reject(&mut state);
    for detail in [
        path.to_str().unwrap(),
        "mode 0644",
        "expected 0600",
        "move the entry aside",
    ] {
        assert!(denied.detail.contains(detail), "{denied:?}");
    }
    assert!(archives().is_empty());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    ARCHIVE_FAULT.set(Some(Stage::DirectorySync));
    for _ in 0..2 {
        assert!(
            reject(&mut state)
                .detail
                .contains("syncing preserved checkpoint")
        );
        assert!(
            state
                .workspaces
                .as_ref()
                .unwrap()
                .snapshot()
                .recovery
                .unwrap()
                .preserved_path
                .is_none()
        );
        assert!(registry.list().unwrap().is_empty());
        let [archive] = archives().try_into().unwrap();
        assert_eq!(fs::metadata(&archive).unwrap().ino(), inode);
        assert_eq!(fs::metadata(&path).unwrap().ino(), inode);
        assert_eq!(fs::read(&archive).unwrap(), bytes);
    }
    ARCHIVE_FAULT.set(None);
    assert_eq!(reject(&mut state).code, "registry-busy");
    wait_for("C38 registration", Duration::from_secs(5), || {
        state.poll_registry(&inputs, &root, &runtime, generation);
        state.registry_pending.is_none().then_some(())
    });
    assert!(matches!(
        start(&mut state),
        Dispatched::Reply(ControlResponse::Workspace(Response::Snapshot(_)), _)
    ));
    assert_eq!(
        state
            .sessions
            .iter()
            .map(|run| run.id.as_str())
            .collect::<Vec<_>>(),
        ["terminal-1", "terminal-9"]
    );
    assert_eq!(state.sessions[0].run_id(), original_run);
    let [archive] = archives().try_into().unwrap();
    assert_eq!(
        state
            .workspaces
            .as_ref()
            .unwrap()
            .snapshot()
            .recovery
            .unwrap()
            .preserved_path
            .as_deref(),
        Some(archive.as_os_str().as_bytes())
    );
    assert_eq!(fs::metadata(&archive).unwrap().ino(), inode);
    let archived = disk::Checkpoint::decode(&fs::read(&archive).unwrap(), &header, &[]).unwrap();
    assert_eq!(archived, original);
    let saved = disk::Checkpoint::decode(&fs::read(&path).unwrap(), &header, &[]).unwrap();
    assert_eq!(saved.sections, original.sections);
    assert_eq!(saved.core.terminal_id_high_water, 9);
    assert_eq!(registry.list().unwrap().len(), 1);
    sessions::stop_managed_sessions(&mut state.sessions, Duration::from_secs(5)).unwrap();
}
