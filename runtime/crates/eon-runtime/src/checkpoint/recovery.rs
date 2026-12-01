//! Recovery's per-generation EONR file. The caller holds the lifecycle lock through fencing.

use super::{Checkpoint, Core, Header, MAX_BYTES};
use crate::{
    generation::{Identity, generation_directory},
    private_file::{self, PublishError, Stage},
    supervisor::validate_private_directory,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
};

const MAX_PENDING: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Codec(super::Error),
    Io(String),
    Publish(PublishError),
    StaleRevision,
    TerminalHighWaterDecreased,
    SlotRemapped,
    Busy,
    Closed,
    WorkerEnded,
}

pub(crate) type Completion = (u64, Result<(), Error>);

fn path(header: &Header) -> PathBuf {
    generation_directory(Path::new(&header.namespace), &header.generation)
        .join("recovery.checkpoint")
}

fn read(path: &Path, header: &Header) -> Result<Option<Checkpoint>, Error> {
    // Inspect the namespace entry itself even when the spelling ends in `/` or `/.`.
    let root = Path::new(&header.namespace).components().as_path();
    validate_private_directory(root).map_err(Error::Io)?;
    validate_private_directory(&root.join("generations")).map_err(Error::Io)?;
    private_file::read(path, MAX_BYTES)
        .map_err(Error::Io)?
        .map(|(bytes, _)| Checkpoint::decode(&bytes, header, &[]).map_err(Error::Codec))
        .transpose()
}

fn slots(core: &Core) -> impl Iterator<Item = (&str, &super::Run)> {
    core.sessions.iter().flat_map(|s| &s.tabs).flat_map(|tab| {
        tab.columns
            .iter()
            .flat_map(|c| &c.panes)
            .map(|p| (p.id.as_str(), &p.run))
            .chain(tab.popups.iter().map(|p| (p.id.as_str(), &p.run)))
    })
}

fn commit(
    path: &Path,
    header: &Header,
    core: Core,
    before: impl FnMut(Stage) -> Result<(), PublishError>,
) -> Result<(), Error> {
    let sections = match read(path, header)? {
        Some(previous) => {
            if core.revision <= previous.core.revision {
                return Err(Error::StaleRevision);
            }
            if core.terminal_id_high_water < previous.core.terminal_id_high_water {
                return Err(Error::TerminalHighWaterDecreased);
            }
            let retained: std::collections::HashMap<_, _> = slots(&previous.core).collect();
            for (id, next) in slots(&core) {
                if retained.get(id).is_some_and(|old| {
                    old.terminal_id != next.terminal_id
                        || old.run_id != next.run_id
                        || (old.kind == super::RunKind::Confirmed
                            && next.kind == super::RunKind::StartIntent)
                }) {
                    return Err(Error::SlotRemapped);
                }
            }
            previous.sections
        }
        None => Vec::new(),
    };
    let checkpoint = Checkpoint {
        header: header.clone(),
        core,
        sections,
    };
    let bytes = checkpoint.encode().map_err(Error::Codec)?;
    private_file::publish_with(path, &bytes, false, before).map_err(Error::Publish)
}

/// Check both canonical files before accepting a delayed directory sync.
pub(crate) fn verify_published<'a>(
    runtime: &'a Path,
    expected: &[u8],
    owner: Option<&Identity>,
) -> Result<private_file::Directory<'a>, String> {
    let directory = private_file::Directory::open(runtime)?;
    if let Some(owner) = owner
        && Identity::read(runtime)?.as_ref() != Some(owner)
    {
        return Err("private identity no longer matches the adopted build and launcher".into());
    }
    if !private_file::read(&runtime.join("recovery.checkpoint"), MAX_BYTES)?
        .is_some_and(|(bytes, _)| bytes == expected)
    {
        return Err("canonical checkpoint no longer matches the published revision".into());
    }
    directory.check()?;
    Ok(directory)
}

enum Work {
    Publish(Core),
    Confirm {
        checkpoint: Box<Checkpoint>,
        owner: Option<Identity>,
    },
}

/// One serial publisher with bounded requests and completions.
pub(crate) struct Worker {
    sender: Option<SyncSender<Work>>,
    receiver: Receiver<Completion>,
    cancelled: Arc<AtomicBool>,
    pending: usize,
    admitted: Option<u64>,
    retry_latest: bool,
}

impl Worker {
    pub(crate) fn start(header: Header) -> Result<Self, Error> {
        #[cfg(test)]
        if let Some(path) = std::env::var_os("EON_TEST_STOP_WRITER_GATE") {
            let before_rename =
                std::env::var("EON_UPDATE_TEST_FAULT").as_deref() == Ok("checkpoint-rename-gate");
            let mut enabled = true;
            return Self::start_with(header, move |stage| {
                if enabled
                    && stage
                        == if before_rename {
                            Stage::Rename
                        } else {
                            Stage::DirectorySync
                        }
                {
                    use std::io::Read;
                    let mut gate = std::os::unix::net::UnixStream::connect(&path)
                        .map_err(|e| e.to_string())?;
                    let mut response = [0];
                    gate.set_read_timeout(Some(std::time::Duration::from_secs(45)))
                        .and_then(|()| gate.read_exact(&mut response))
                        .map_err(|e| e.to_string())?;
                    if before_rename && response == [0] {
                        enabled = false;
                        return Err(PublishError::Failed("test failure before rename".into()));
                    }
                }
                Ok(())
            });
        }
        Self::start_with(header, |_| Ok(()))
    }

    pub(crate) fn start_with(
        header: Header,
        mut before: impl FnMut(Stage) -> Result<(), PublishError> + Send + 'static,
    ) -> Result<Self, Error> {
        header.validate().map_err(Error::Codec)?;
        let path = path(&header);
        let (sender, operations) = mpsc::sync_channel::<Work>(MAX_PENDING);
        let (results, receiver) = mpsc::sync_channel(MAX_PENDING);
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        thread::Builder::new()
            .name("eon-recovery-checkpoint".into())
            .spawn(move || {
                while let Ok(work) = operations.recv() {
                    let (revision, result) = match work {
                        Work::Publish(core) => {
                            let revision = core.revision;
                            let result = if worker_cancelled.load(Ordering::Acquire) {
                                Err(Error::Publish(PublishError::Cancelled))
                            } else {
                                commit(&path, &header, core, |stage| {
                                    before(stage)?;
                                    if stage == Stage::Rename
                                        && worker_cancelled.load(Ordering::Acquire)
                                    {
                                        return Err(PublishError::Cancelled);
                                    }
                                    Ok(())
                                })
                            };
                            (revision, result)
                        }
                        Work::Confirm { checkpoint, owner } => {
                            let runtime =
                                path.parent().expect("checkpoint has a lifetime directory");
                            let result = (|| {
                                let bytes = checkpoint.encode().map_err(Error::Codec)?;
                                let directory = verify_published(runtime, &bytes, owner.as_ref())
                                    .map_err(Error::Io)?;
                                #[cfg(test)]
                                if crate::update::fault("checkpoint-adoption-sync")
                                    && runtime.join("hold-sync").exists()
                                {
                                    return Err(Error::Io(
                                        "injected pending directory sync".into(),
                                    ));
                                }
                                directory.sync().map_err(Error::Io)
                            })();
                            (checkpoint.core.revision, result)
                        }
                    };
                    if results.send((revision, result)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| Error::Io(format!("cannot start checkpoint worker: {error}")))?;
        Ok(Self {
            sender: Some(sender),
            receiver,
            cancelled,
            pending: 0,
            admitted: None,
            retry_latest: false,
        })
    }

    pub(crate) fn submit(&mut self, core: Core) -> Result<(), Error> {
        if self.sender.is_none() {
            return Err(Error::Closed);
        }
        let revision = core.revision;
        if self.admitted.is_some_and(|admitted| {
            revision < admitted || (revision == admitted && !self.retry_latest)
        }) {
            return Err(Error::StaleRevision);
        }
        self.enqueue(Work::Publish(core))?;
        self.admitted = Some(revision);
        self.retry_latest = false;
        Ok(())
    }

    pub(crate) fn confirm(
        &mut self,
        checkpoint: Checkpoint,
        owner: Option<Identity>,
    ) -> Result<(), Error> {
        self.enqueue(Work::Confirm {
            checkpoint: Box::new(checkpoint),
            owner,
        })
    }

    fn enqueue(&mut self, work: Work) -> Result<(), Error> {
        let sender = self.sender.as_ref().ok_or(Error::Closed)?;
        if self.pending == MAX_PENDING {
            return Err(Error::Busy);
        }
        sender.try_send(work).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => Error::Busy,
            mpsc::TrySendError::Disconnected(_) => Error::WorkerEnded,
        })?;
        self.pending += 1;
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> Result<Option<Completion>, Error> {
        if self.pending == 0 {
            return Ok(None);
        }
        match self.receiver.try_recv() {
            Ok((revision, result)) => {
                self.pending -= 1;
                // Keep the admission watermark even when its write failed.
                self.retry_latest = self.admitted == Some(revision)
                    && matches!(
                        &result,
                        Err(Error::Io(_)
                            | Error::Codec(_)
                            | Error::SlotRemapped
                            | Error::TerminalHighWaterDecreased
                            | Error::Publish(PublishError::Failed(_)))
                    );
                Ok(Some((revision, result)))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => {
                self.cancel();
                self.pending = 0;
                Err(Error::WorkerEnded)
            }
        }
    }

    /// Close admission immediately. An in-progress rename still reports its real result.
    pub(crate) fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.sender = None;
    }

    /// Draining completions acknowledges that no further rename can occur.
    pub(crate) fn is_fenced(&self) -> bool {
        self.sender.is_none() && self.pending == 0
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests;

#[derive(Debug, Clone)]
pub(crate) enum Damage {
    Invalid(String),
    Io(String),
    Capacity,
}

impl Damage {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid",
            Self::Io(_) => "io-failure",
            Self::Capacity => "over-capacity",
        }
    }

    pub(crate) fn detail(&self) -> &str {
        match self {
            Self::Invalid(detail) | Self::Io(detail) => detail,
            Self::Capacity => "saved layout and extra live terminals exceed capacity",
        }
    }
}

/// The inspected object is retained through any preserve-before-replace operation.
pub(crate) struct Source {
    pub(crate) checkpoint: Option<Checkpoint>,
    pub(crate) damage: Option<Damage>,
    #[cfg(test)]
    pub(crate) fail_preserve: Option<Stage>,
    object: Option<crate::control::SocketIdentity>,
    parent: Option<crate::control::SocketIdentity>,
}

impl Source {
    pub(crate) fn inspect(header: &Header, reader: &str) -> Result<Self, String> {
        let root = Path::new(&header.namespace).components().as_path();
        validate_private_directory(root)?;
        validate_private_directory(&root.join("generations"))?;
        let file = path(header);
        let directory = file.parent().ok_or("missing generation directory")?;
        validate_private_directory(directory)?;
        let parent = private_file::object(directory)?;
        let object = private_file::object(&file)?;
        // Even an oversize file with a readable foreign header must remain untouched.
        let bytes = private_file::read_prefix(&file, MAX_BYTES + 1);
        let observed = bytes
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(|(bytes, _)| super::Header::decode(&mut super::Decoder::new(bytes)));
        if let Some(Err(e @ super::Error::UnsupportedVersion(_))) = &observed {
            return Err(format!("checkpoint-unavailable: {e}"));
        }
        let recorded = observed.and_then(Result::ok);
        if header.active_build != reader
            || recorded
                .as_ref()
                .is_some_and(|disk| disk.active_build != reader)
        {
            return Err(format!(
                "checkpoint-build-mismatch: checkpoint={} reader={reader} identity={}",
                recorded.map_or_else(|| "unknown".into(), |disk| disk.active_build),
                header.active_build
            ));
        }
        let mut source = Self {
            checkpoint: None,
            damage: None,
            #[cfg(test)]
            fail_preserve: None,
            object,
            parent,
        };
        match bytes {
            Ok(Some((bytes, actual))) => {
                if Some(actual) != object {
                    return Err("checkpoint-unavailable: checkpoint entry changed".into());
                }
                match Checkpoint::decode(&bytes, header, &[]) {
                    Ok(checkpoint) => source.checkpoint = Some(checkpoint),
                    Err(
                        e @ (super::Error::UnknownRequiredSection(_)
                        | super::Error::UnsupportedVersion(_)),
                    ) => return Err(format!("checkpoint-unavailable: {e}")),
                    Err(e) => source.damage = Some(Damage::Invalid(e.to_string())),
                }
            }
            Err(e) => source.damage = Some(Damage::Io(e)),
            Ok(None) => {
                if object.is_some() {
                    return Err("checkpoint-unavailable: checkpoint entry disappeared".into());
                }
            }
        }
        Ok(source)
    }

    /// No terminal survived: move the original into the archive so the lifetime can be released.
    pub(crate) fn retire(&self, runtime: &Path) -> Result<(), String> {
        let directory = private_file::Directory::open(runtime)?;
        private_file::revalidate_directory(runtime, self.parent)?;
        private_file::settle_temp(&directory, &runtime.join(".recovery.checkpoint.tmp"))?;
        self.archive(runtime, false).map(|_| ())
    }

    /// A valid layout stays at its canonical name until its replacement is ready.
    pub(crate) fn preserve(&self, runtime: &Path) -> Result<Option<PathBuf>, String> {
        self.archive(runtime, self.checkpoint.is_some())
    }

    fn archive(&self, runtime: &Path, keep_canonical: bool) -> Result<Option<PathBuf>, String> {
        use std::hash::{BuildHasher, RandomState};
        let Some(object) = self.object else {
            if let Some(error) = &self.damage {
                return Err(error.detail().to_owned());
            }
            return Ok(None);
        };
        private_file::revalidate_directory(runtime, self.parent)?;
        let directory = private_file::Directory::open(runtime)?;
        let name = "recovery.checkpoint";
        let canonical = runtime.join(name);
        let random = RandomState::new();
        loop {
            let nonce = random.hash_one(crate::supervisor::request_id()).max(1);
            let target = crate::generation::recovery_stop::archive_name(nonce);
            private_file::revalidate_directory(runtime, self.parent)?;
            private_file::revalidate(&canonical, Some(object))?;
            let metadata = std::fs::symlink_metadata(&canonical).map_err(|e| e.to_string())?;
            if !private_file::owned(&metadata, private_file::Kind::File) {
                return Err(format!(
                    "unsafe checkpoint {}; leave it in place",
                    canonical.display()
                ));
            }
            #[cfg(test)]
            if self.fail_preserve == Some(Stage::Rename) {
                return Err("injected failure before preserving checkpoint".into());
            }
            let result = if keep_canonical {
                rustix::fs::linkat(
                    &directory.file,
                    name,
                    &directory.file,
                    target.as_str(),
                    rustix::fs::AtFlags::empty(),
                )
            } else {
                rustix::fs::renameat_with(
                    &directory.file,
                    name,
                    &directory.file,
                    target.as_str(),
                    rustix::fs::RenameFlags::NOREPLACE,
                )
            };
            if result == Err(rustix::io::Errno::EXIST) {
                continue;
            }
            result.map_err(|e| format!("cannot preserve {}: {e}", canonical.display()))?;
            // Linking or renaming changes ctime. Check inode identity on the
            // resulting name before treating this archived source as protected.
            let archived = runtime.join(&target);
            if private_file::object(&archived)?.map(|id| (id.0, id.1)) != Some((object.0, object.1))
            {
                return Err("preserved checkpoint object changed".into());
            }
            #[cfg(test)]
            if self.fail_preserve == Some(Stage::DirectorySync) {
                return Err("injected failure syncing preserved checkpoint".into());
            }
            directory.sync()?;
            private_file::revalidate_directory(runtime, self.parent)?;
            return Ok(Some(runtime.join(target)));
        }
    }
}
