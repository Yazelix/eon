//! Classify the whole acquired set before allocating a registry identity or starting Venus.
use super::*;
use crate::checkpoint::{
    Header,
    recovery::{Archive, Error, Source},
};
use eon_workspace_protocol::v53::{Recovery, RecoveryState};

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

#[cfg(test)]
mod tests;
