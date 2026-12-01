//! Classify the whole acquired set before allocating a registry identity or starting Venus.
use super::*;
use crate::checkpoint::{Header, recovery::Source};
use eon_workspace_protocol::v52::{Recovery, RecoveryState};

/// Discovery may inspect an additional tombstone. Count only surviving live
/// candidates, before taking any lease or interpreting a damaged checkpoint.
pub(super) fn check_live_bound(count: usize) -> Result<(), String> {
    let limit = eon_workspace_protocol::v52::MAX_SESSIONS;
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

#[allow(clippy::too_many_arguments)]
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
    let mut writable = true;
    let (mut set, target) = if let Some(result) = restored {
        result
    } else {
        let mut set = WorkspaceSet::registered_recovered(
            registry,
            None,
            ids,
            directory.to_owned(),
            env::home_dir(),
            recovered_workspace_sessions(sessions)?,
            catalog,
        )?;
        if let Some(checkpoint) = &source.checkpoint {
            set.advance_recovered_allocator(checkpoint.core.terminal_id_high_water)?;
        }
        report.state = RecoveryState::Degraded;
        report.code = match failure.as_deref() {
            None => "absent",
            Some(s) if s.starts_with("over-capacity") => "over-capacity",
            Some(s) if s.starts_with("cannot ") => "io-failure",
            Some(_) => "invalid",
        }
        .into();
        report.detail = failure.unwrap_or_else(|| "recovery checkpoint missing".into());
        match source.preserve(runtime) {
            Ok(path) => report.preserved_path = path.map(|p| p.as_os_str().as_bytes().to_owned()),
            Err(e) => {
                report.detail = format!("{}; {e}", report.detail);
                pump.refuse_checkpoint(report.detail.clone());
                writable = false;
            }
        }
        let target = set.snapshot().workspace;
        (set, Some(target))
    };
    if let Some(target) = &target {
        set.registered_recovery(target, Err(crate::session_registry::Failure::busy()));
    }
    if writable {
        let previous = source.checkpoint.as_ref().map_or(0, |c| c.core.revision);
        let publish = || -> Result<(), String> {
            pump.open_checkpoint(header, source.checkpoint)?;
            let revision = previous
                .checked_add(1)
                .ok_or("capacity: checkpoint revisions exhausted")?;
            let core = set
                .recovery_core(revision, &|id| super::durability::live_run(sessions, id))
                .map_err(|e| e.to_string())?;
            pump.commit_checkpoint(core)
                .map_err(|e| format!("cannot publish recovered workspace: {e:?}"))
        };
        if let Err(e) = publish() {
            report.detail = format!("{}; {e}", report.detail);
            pump.refuse_checkpoint(e);
        }
    }
    report.detail.truncate(
        report
            .detail
            .floor_char_boundary(eon_workspace_protocol::v52::MAX_DETAIL_BYTES),
    );
    set.set_recovery(report);
    Ok((set, target))
}

#[test]
fn an_extra_live_run_beside_256_saved_slots_preserves_the_old_inode_and_opens_a_flat_checkpoint() {
    use crate::{checkpoint as disk, private_file, test_support::TempDir};
    use eon_workspace_protocol::v52::MAX_SESSIONS;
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
    let (mut set, fresh_registration) = open(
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
    let mut registry = Registry::in_test_directory(root.join("sessions"));
    registry.inject(Some(session_registry::Fault::RecordBeforePublish));
    let error = registry.create(None).unwrap_err();
    let reserved = error.reserved_id.clone().unwrap();
    set.registered_recovery(&snapshot.workspace, Err(error));
    assert!(matches!(
        set.recovery_registration(&snapshot.workspace),
        Some(session_registry::Operation::Lookup(id)) if id == reserved
    ));
    let pending = set
        .recovery_core(3, &|id| super::durability::live_run(&live, id))
        .unwrap();
    assert!(pending.sessions[0].persistent_id.is_none());
    assert_eq!(
        sessions::stop_managed_sessions(&mut live, Duration::from_secs(5)).unwrap(),
        ["terminal-257"]
    );
}
