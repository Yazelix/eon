//! Canonical same-boot checkpoint, owned by the supervisor through its start pump.
use super::{RunningSession, StartPump, SupervisorState};
use crate::{
    checkpoint::{
        Checkpoint, Core, Header, Run, RunKind, Section,
        recovery::{Error, ObservedCheckpoint, Worker},
    },
    control::failure,
    private_file::PublishError,
    workspace::StartProposal,
};
use eon_workspace_protocol::v52::Failure;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const SELECTION_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) enum InitialRetry {
    #[default]
    None,
    AwaitingPane,
    Running(String),
}

#[derive(Default)]
pub(crate) struct Durability {
    #[cfg(test)]
    pub(crate) model_export: bool,
    pub(super) initial_retry: InitialRetry,
    pub(crate) last_checkpoint_failure: Option<Failure>,
    pub(crate) unregistered_workspace: Option<String>,
    header: Option<Header>,
    worker: Option<Worker>,
    committed: Option<Checkpoint>,
    published: Published,
    refused: Option<String>,
    pub(super) recovery_retry: Option<super::recovery::Retry>,
    pub(super) selection: Option<Instant>,
    pub(crate) action_failure: Option<Failure>,
    waiting: bool,
    stopping: bool,
}

#[derive(Default)]
enum Published {
    #[default]
    Durable,
    NeedsSync {
        repair: Option<Arc<crate::checkpoint::recovery::AdoptionRepair>>,
    },
}

impl Durability {
    pub(super) fn sync_pending(&self) -> bool {
        matches!(self.published, Published::NeedsSync { .. })
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Codec(error) => error.fmt(f),
            Self::Io(detail) => f.write_str(detail),
            Self::Publish(PublishError::Failed(detail) | PublishError::Uncertain(detail)) => {
                f.write_str(detail)
            }
            _ => write!(f, "{self:?}"),
        }
    }
}

pub(super) fn live_run(sessions: &[RunningSession], id: &str) -> Option<Run> {
    sessions.iter().find(|row| row.id == id).map(|row| Run {
        kind: RunKind::Confirmed,
        terminal_id: id.to_owned(),
        run_id: row.run_id().to_owned(),
    })
}

fn runs(core: &mut Core) -> impl Iterator<Item = &mut Run> {
    core.sessions
        .iter_mut()
        .flat_map(|s| &mut s.tabs)
        .flat_map(|tab| {
            tab.columns
                .iter_mut()
                .flat_map(|c| &mut c.panes)
                .map(|p| &mut p.run)
                .chain(tab.popups.iter_mut().map(|p| &mut p.run))
        })
}

impl StartPump {
    pub(super) fn bootstrap_checkpoint_failure(
        &mut self,
        registration: Option<&crate::session_registry::Registration>,
    ) -> Option<String> {
        let failed = self.durability.action_failure.as_mut()?;
        let registered = registration.iter().map(|reg| reg.id.clone()).collect();
        super::structural::include_external_effects(failed, vec![], vec![], registered);
        self.durability.last_checkpoint_failure = Some(failed.clone());
        Some(crate::workspace::failure_json(failed).trim_end().to_owned())
    }

    pub(super) fn finished_initial(&mut self, terminal: &str) -> bool {
        if matches!(&self.durability.initial_retry, InitialRetry::Running(id) if id == terminal) {
            self.durability.initial_retry = InitialRetry::None;
            return true;
        }
        terminal == "terminal-1"
    }

    pub(crate) fn open_checkpoint(
        &mut self,
        header: Header,
        existing: Option<Checkpoint>,
    ) -> Result<(), String> {
        let worker = Worker::start(header.clone()).map_err(|e| e.to_string())?;
        self.durability = Durability {
            header: Some(header),
            worker: Some(worker),
            committed: existing,
            ..Default::default()
        };
        Ok(())
    }

    pub(super) fn adoption_needs_sync(
        &mut self,
        repair: crate::checkpoint::recovery::AdoptionRepair,
        detail: &str,
    ) {
        self.durability.published = Published::NeedsSync {
            repair: Some(Arc::new(repair)),
        };
        self.durability.last_checkpoint_failure = Some(super::structural::persistence_error(
            Error::Publish(PublishError::Uncertain(detail.into())),
            vec![],
            vec![],
            vec![],
            vec![],
        ));
    }

    pub(super) fn begin_sync_confirmation(&mut self) -> Result<Core, Error> {
        let writer = &mut self.durability;
        if writer.waiting || writer.stopping {
            return Err(Error::Busy);
        }
        let Published::NeedsSync { repair } = &writer.published else {
            return Err(Error::Closed);
        };
        let saved = writer.committed.as_ref().ok_or(Error::Closed)?;
        writer
            .worker
            .as_mut()
            .ok_or(Error::Closed)?
            .confirm(saved.clone(), repair.clone())?;
        writer.waiting = true;
        Ok(saved.core.clone())
    }

    pub(crate) fn refuse_checkpoint(&mut self, detail: String) {
        self.durability.refused = Some(detail);
    }

    pub(crate) fn checkpoint_enabled(&self) -> bool {
        self.durability.header.is_some() || self.durability.refused.is_some()
    }

    pub(crate) fn committed_checkpoint(&self) -> Option<&Checkpoint> {
        self.durability.committed.as_ref()
    }

    pub(crate) fn next_checkpoint_revision(&self) -> Result<u64, Error> {
        self.committed_checkpoint()
            .map_or(Some(1), |saved| saved.core.revision.checked_add(1))
            .ok_or(Error::Codec(crate::checkpoint::Error::Invalid(
                "revision exhausted",
            )))
    }

    pub(super) fn begin_checkpoint(
        &mut self,
        core: &mut Core,
        source: Option<ObservedCheckpoint>,
    ) -> Result<(), Error> {
        if let Some(detail) = &self.durability.refused {
            return Err(Error::Io(detail.clone()));
        }
        if self.durability.sync_pending() {
            return Err(Error::Publish(PublishError::Uncertain(
                "save unconfirmed; the next explicit workspace change will recheck storage".into(),
            )));
        }
        if self.durability.header.is_none() {
            return Ok(());
        }
        if self.durability.stopping {
            return Err(Error::Closed);
        }
        if self.durability.waiting {
            return Err(Error::Busy);
        }
        if let Some(saved) = self.committed_checkpoint() {
            core.terminal_id_high_water = core
                .terminal_id_high_water
                .max(saved.core.terminal_id_high_water);
        }
        let worker = self.durability.worker.as_mut().ok_or(Error::Closed)?;
        worker.submit(core.clone(), source)?;
        self.durability.waiting = true;
        Ok(())
    }

    pub(super) fn poll_checkpoint_completion(&mut self, core: &Core) -> Option<Result<(), Error>> {
        if self.durability.header.is_none() {
            return Some(Ok(()));
        }
        let (result, written) = match self.durability.worker.as_mut().map(Worker::poll) {
            Some(Ok(Some((revision, result, written)))) => {
                debug_assert_eq!(revision, core.revision);
                (result, written)
            }
            Some(Ok(None)) if !self.durability.stopping => return None,
            Some(Err(error)) => (Err(error), None),
            _ => (Err(Error::Closed), None),
        };
        self.durability.waiting = false;
        if self.durability.sync_pending() {
            // Only the explicit confirmation job can enter the worker in this state.
            if let Err(error) = result {
                return Some(Err(error));
            }
            self.durability.published = Published::Durable;
            self.durability.last_checkpoint_failure = None;
            return Some(if self.durability.stopping {
                Err(Error::Closed)
            } else {
                Ok(())
            });
        }
        match &result {
            Err(Error::Publish(PublishError::Uncertain(_))) => {
                // Rename already published this revision. Keep its exact core for readback;
                // another Start must neither reuse its number nor replay its effect.
                self.durability.published = Published::NeedsSync { repair: None };
                self.durability.selection = None;
            }
            Err(error) => {
                if matches!(error, Error::WorkerEnded) {
                    self.refuse_checkpoint(error.to_string());
                }
                return Some(result);
            }
            Ok(()) => {
                // A later durable core settles a failed first save for these
                // registered members. Other process-effect failures remain inspectable.
                if let Some(effect) = self
                    .durability
                    .last_checkpoint_failure
                    .as_ref()
                    .and_then(|failure| failure.checkpoint.as_ref())
                    && !effect.registrations.is_empty()
                    && effect.started.is_empty()
                    && effect.stopped.is_empty()
                    && effect.registrations.iter().all(|id| {
                        core.sessions
                            .iter()
                            .any(|member| member.persistent_id.as_ref() == Some(id))
                    })
                {
                    self.durability.last_checkpoint_failure = None;
                }
            }
        }
        self.durability.committed = written;
        Some(if self.durability.stopping {
            Err(Error::Closed)
        } else {
            result
        })
    }

    pub(crate) fn commit_checkpoint(
        &mut self,
        mut core: Core,
        source: Option<ObservedCheckpoint>,
    ) -> Result<(), Error> {
        self.begin_checkpoint(&mut core, source)?;
        loop {
            if let Some(result) = self.poll_checkpoint_completion(&core) {
                return result;
            }
            self.wait(Instant::now() + Duration::from_millis(2));
        }
    }

    pub(crate) fn observe_stop_while_writing(&mut self, generation: &str) {
        if self.durability.waiting
            && self
                .durability
                .header
                .as_ref()
                .is_some_and(|h| h.generation == generation)
        {
            self.durability.stopping = true;
            if let Some(worker) = &mut self.durability.worker {
                worker.cancel();
            }
        }
    }

    pub(super) fn fence_checkpoint(&mut self) {
        if let Some(mut worker) = self.durability.worker.take() {
            worker.cancel();
            while !worker.is_fenced() {
                if worker.poll().is_err() {
                    break;
                }
                if !worker.is_fenced() {
                    self.wait(Instant::now() + Duration::from_millis(2));
                }
            }
        }
        self.durability.selection = None;
    }

    fn resume_checkpoint(&mut self) -> Result<(), Error> {
        if let Some(header) = &self.durability.header {
            self.durability.worker = Some(Worker::start(header.clone())?);
        }
        Ok(())
    }

    pub(super) fn start_intent_core(
        &mut self,
        proposal: &StartProposal,
        sessions: &[RunningSession],
        terminal: &str,
        run_id: &str,
    ) -> Result<Option<Core>, String> {
        if !self.checkpoint_enabled() {
            return Ok(None);
        }
        if let Some(failed) = &self.durability.action_failure {
            return Err(failed.detail.clone());
        }
        if let Some(failure) = proposal.registration_failure() {
            self.durability.unregistered_workspace = Some(proposal.workspace_id().to_owned());
            let detail = failure.detail.clone();
            self.durability.action_failure = Some(failure);
            return Err(detail);
        }
        let result = (|| {
            let revision = self.next_checkpoint_revision()?;
            let number = terminal
                .strip_prefix("terminal-")
                .and_then(|n| n.parse::<u64>().ok())
                .ok_or(Error::Codec(crate::checkpoint::Error::Invalid(
                    "terminal id",
                )))?;
            let member = proposal
                .session(&|id| {
                    if id == terminal {
                        Some(Run {
                            kind: RunKind::StartIntent,
                            terminal_id: terminal.to_owned(),
                            run_id: run_id.to_owned(),
                        })
                    } else {
                        live_run(sessions, id)
                    }
                })
                .map_err(Error::Codec)?;
            let mut core = self
                .committed_checkpoint()
                .map(|saved| saved.core.clone())
                .unwrap_or_else(|| Core {
                    revision,
                    sessions: Vec::new(),
                    shown_session: Some(member.id.clone()),
                    terminal_id_high_water: 0,
                });
            core.revision = revision;
            core.terminal_id_high_water = core.terminal_id_high_water.max(number);
            if let Some(old) = core.sessions.iter_mut().find(|old| old.id == member.id) {
                *old = member;
            } else {
                core.sessions.push(member);
            }
            if revision == u64::MAX && runs(&mut core).any(|run| run.terminal_id == terminal) {
                return Err(Error::Codec(crate::checkpoint::Error::Invalid(
                    "revision exhausted",
                )));
            }
            Ok::<_, Error>(Some(core))
        })();
        result.map_err(|error| self.start_intent_failed(error))
    }

    pub(super) fn finish_start_intent(
        &mut self,
        proposal: &StartProposal,
        result: Result<(), Error>,
    ) -> Result<(), String> {
        if matches!(
            &result,
            Ok(()) | Err(Error::Publish(PublishError::Uncertain(_)))
        ) {
            proposal.mark_committed();
        }
        result.map_err(|error| self.start_intent_failed(error))
    }

    fn start_intent_failed(&mut self, error: Error) -> String {
        let failed = super::structural::persistence_error(error, vec![], vec![], vec![], vec![]);
        let detail = failed.detail.clone();
        self.durability.action_failure = Some(failed);
        detail
    }

    pub(super) fn confirmation_core(
        &self,
        terminal: &str,
        run_id: &str,
    ) -> Result<Option<Core>, Error> {
        let Some(saved) = self.committed_checkpoint() else {
            return Ok(None);
        };
        let mut core = saved.core.clone();
        let Some(slot) =
            runs(&mut core).find(|run| run.terminal_id == terminal && run.run_id == run_id)
        else {
            return Ok(None);
        };
        slot.kind = RunKind::Confirmed;
        core.revision = self.next_checkpoint_revision()?;
        Ok(Some(core))
    }

    pub(super) fn confirmation_failed(&mut self, terminal: &str, error: Error) {
        self.durability.action_failure = Some(super::structural::persistence_error(
            error,
            vec![terminal.to_owned()],
            vec![],
            vec![],
            vec![],
        ));
    }
}

impl SupervisorState {
    /// Automatic picker completion and natural exit have no requesting client.
    pub(super) fn publish_observed_terminals(&mut self, inputs: &crate::Inputs, before: &[String]) {
        let (started, stopped) = super::structural::terminal_effects(self, before);
        let failed = if let Some(mut failed) = self.start_pump.durability.action_failure.take() {
            super::structural::include_external_effects(&mut failed, started, stopped, vec![]);
            failed
        } else if let Err(error) = self.commit_observed_topology(inputs, false) {
            super::structural::persistence_error(error, started, stopped, vec![], vec![])
        } else {
            return;
        };
        self.log
            .note(crate::workspace::failure_json(&failed).trim_end());
        self.start_pump.durability.last_checkpoint_failure = Some(failed);
    }

    pub(super) fn commit_observed_topology(
        &mut self,
        inputs: &crate::Inputs,
        registration: bool,
    ) -> Result<(), Error> {
        self.publish_topology(inputs, None, registration, None)
    }

    pub(super) fn next_topology_checkpoint(
        &mut self,
        registration: bool,
    ) -> Result<Option<Core>, Error> {
        if !self.start_pump.checkpoint_enabled() {
            return Ok(None);
        }
        let Some(workspaces) = &self.workspaces else {
            return Ok(None);
        };
        let saved = self.start_pump.committed_checkpoint();
        let mut core = workspaces
            .recovery_core(saved.map_or(0, |s| s.core.revision), &|id| {
                live_run(&self.sessions, id)
            })
            .map_err(Error::Codec)?;
        if let Some(saved) = saved {
            core.terminal_id_high_water = core
                .terminal_id_high_water
                .max(saved.core.terminal_id_high_water);
            // The Start's confirmation can already include the whole action.
            if !registration
                && core == saved.core
                && self.start_pump.durability.refused.is_none()
                && !self.start_pump.durability.sync_pending()
                && !self.start_pump.durability.stopping
            {
                self.start_pump.durability.selection = None;
                return Ok(None);
            }
        }
        core.revision = self.start_pump.next_checkpoint_revision()?;
        Ok(Some(core))
    }

    pub(super) fn defer_checkpoint_selection(&mut self, now: Instant) {
        if self.start_pump.checkpoint_enabled()
            && !self.start_pump.durability.stopping
            && !self.start_pump.durability.sync_pending()
        {
            self.start_pump
                .durability
                .selection
                .get_or_insert(now + SELECTION_INTERVAL);
        }
    }

    pub(super) fn poll_checkpoint_selection(&mut self, now: Instant, inputs: &crate::Inputs) {
        if !self.start_pump.durability.stopping
            && !self.start_pump.durability.sync_pending()
            && self
                .start_pump
                .durability
                .selection
                .is_some_and(|deadline| now >= deadline)
        {
            self.start_pump.durability.selection = None;
            if let Err(error) = self.commit_observed_topology(inputs, false) {
                self.log
                    .note(&format!("cannot save workspace selection: {error}"));
                let durability = if matches!(error, Error::Publish(PublishError::Uncertain(_))) {
                    eon_workspace_protocol::v52::Durability::Uncertain
                } else {
                    eon_workspace_protocol::v52::Durability::Failed
                };
                let mut failed = failure("checkpoint-failed", error.to_string());
                failed.checkpoint = Some(Box::new(eon_workspace_protocol::v52::CheckpointEffect {
                    durability,
                    started: vec![],
                    stopped: vec![],
                    registrations: vec![],
                }));
                self.start_pump.durability.last_checkpoint_failure = Some(failed);
            }
        }
    }

    pub(super) fn fence_checkpoint_for_stop(&mut self) {
        self.start_pump.durability.stopping = true;
        self.start_pump.fence_checkpoint();
    }

    pub(super) fn park_checkpoint(&mut self) {
        self.start_pump.fence_checkpoint();
    }

    pub(super) fn resume_checkpoint(&mut self) {
        if let Err(error) = self.start_pump.resume_checkpoint() {
            self.start_pump.refuse_checkpoint(error.to_string());
        }
    }

    pub(super) fn checkpoint_export(
        &self,
    ) -> Result<(u64, Vec<Section>), crate::checkpoint::Error> {
        let writer = &self.start_pump.durability;
        if writer.refused.is_some() || writer.selection.is_some() || writer.sync_pending() {
            return Err(crate::checkpoint::Error::Unsettled(
                "the recovery checkpoint is not settled",
            ));
        }
        if let Some(saved) = writer.committed.as_ref() {
            return Ok((saved.core.revision, saved.sections.clone()));
        }
        // The standalone Update model tests supply their own topology and no store.
        #[cfg(test)]
        if writer.model_export && writer.header.is_none() {
            return Ok((1, Vec::new()));
        }
        Err(crate::checkpoint::Error::Unsettled(
            "no recovery revision is durably committed",
        ))
    }
}

#[cfg(test)]
pub(crate) mod tests;
