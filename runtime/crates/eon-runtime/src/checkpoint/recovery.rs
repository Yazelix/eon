//! Recovery's per-generation EONR file. The caller holds the lifecycle lock through fencing.

use super::{Checkpoint, Core, Header, MAX_BYTES};
use crate::{
    control::{SocketIdentity, socket_identity_from},
    generation::{Identity, generation_directory},
    private_file::{self, PublishError, Stage},
    supervisor::validate_private_directory,
};
use std::{
    fs::{self, File},
    os::unix::fs::{FileTypeExt, MetadataExt},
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

type Completion = (u64, Result<(), Error>, Option<Checkpoint>);

#[derive(Clone, Copy)]
pub(crate) struct ObservedCheckpoint(Option<SocketIdentity>);

fn path(header: &Header) -> PathBuf {
    generation_directory(Path::new(&header.namespace), &header.generation)
        .join("recovery.checkpoint")
}

fn read(path: &Path, header: &Header) -> Result<Option<(Checkpoint, SocketIdentity)>, Error> {
    // Inspect the namespace entry itself even when the spelling ends in `/` or `/.`.
    let root = Path::new(&header.namespace).components().as_path();
    validate_private_directory(root).map_err(Error::Io)?;
    validate_private_directory(&root.join("generations")).map_err(Error::Io)?;
    private_file::read(path, MAX_BYTES)
        .map_err(Error::Io)?
        .map(|(bytes, object)| {
            Checkpoint::decode(&bytes, header, &[])
                .map(|checkpoint| (checkpoint, object))
                .map_err(Error::Codec)
        })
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

fn prepare_commit(
    path: &Path,
    header: &Header,
    core: Core,
    source: Option<ObservedCheckpoint>,
) -> Result<(Checkpoint, Option<SocketIdentity>), Error> {
    let previous = read(path, header)?;
    let object = previous.as_ref().map(|(_, object)| *object);
    if source.is_some_and(|source| source.0 != object) {
        return Err(Error::Io(checkpoint_conflict(path)));
    }
    let sections = match previous {
        Some((previous, _)) => {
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
    Ok((
        Checkpoint {
            header: header.clone(),
            core,
            sections,
        },
        object,
    ))
}

pub(crate) struct AdoptionRepair {
    pub(crate) owner: Identity,
    pub(crate) source: (Vec<u8>, File),
    pub(crate) target: Vec<u8>,
}

impl AdoptionRepair {
    fn matches_source(&self, disk: &private_file::ReadFile) -> bool {
        // The handle rules out inode reuse even after an in-place repair changes ctime.
        disk.bytes == self.source.0
            && self.source.1.metadata().is_ok_and(|metadata| {
                (metadata.dev(), metadata.ino()) == (disk.object.0, disk.object.1)
            })
    }
}

pub(crate) fn checkpoint_conflict(path: &Path) -> String {
    format!(
        "checkpoint conflict at {}; back up the file and restore the verified checkpoint before retrying",
        path.display()
    )
}

fn read_for_confirmation(path: &Path) -> Result<Option<private_file::ReadFile>, String> {
    private_file::read_pinned(path, MAX_BYTES)
        .map_err(|error| format!("{}: {error}", checkpoint_conflict(path)))
}

/// Confirm a canonical snapshot whose bytes the caller matched to the intended save.
pub(crate) fn confirm_target(
    path: &Path,
    directory: &private_file::Directory<'_>,
    target: &private_file::ReadFile,
    published: Option<&File>,
    require_owner: impl FnOnce() -> Result<(), String>,
    mut before: impl FnMut(Stage) -> Result<(), PublishError>,
) -> Result<(), Error> {
    if let Some(file) = published {
        let metadata = file
            .metadata()
            .map_err(|e| Error::Io(format!("cannot inspect {}: {e}", path.display())))?;
        if socket_identity_from(&metadata) != target.object {
            return Err(Error::Io(checkpoint_conflict(path)));
        }
    }
    // The exact bytes may have been restored since the original publication.
    before(Stage::FileSync).map_err(Error::Publish)?;
    target
        .file
        .sync_all()
        .map_err(|e| Error::Io(format!("cannot sync {}: {e}", path.display())))?;
    before(Stage::DirectorySync).map_err(Error::Publish)?;
    directory.sync().map_err(Error::Io)?;
    require_owner().map_err(Error::Io)?;
    if !read_for_confirmation(path)
        .map_err(Error::Io)?
        .is_some_and(|disk| disk.bytes == target.bytes && disk.object == target.object)
    {
        return Err(Error::Io(checkpoint_conflict(path)));
    }
    directory.check().map_err(Error::Io)
}

fn confirm(
    path: &Path,
    checkpoint: &Checkpoint,
    repair: Option<&AdoptionRepair>,
    mut before: impl FnMut(Stage) -> Result<(), PublishError>,
) -> Result<(), Error> {
    let runtime = path.parent().expect("checkpoint has a lifetime directory");
    let directory = private_file::Directory::open(runtime).map_err(Error::Io)?;
    let require_owner = || {
        let header = &checkpoint.header;
        if Identity::read(runtime)?.as_ref().is_some_and(|identity| {
            identity.matches(
                &header.generation,
                &header.created_build,
                &header.active_build,
            ) && repair.is_none_or(|repair| *identity == repair.owner)
        }) {
            Ok(())
        } else {
            Err(format!(
                "private identity at {} no longer matches the checkpoint owner",
                runtime.join("identity").display()
            ))
        }
    };
    require_owner().map_err(Error::Io)?;
    let encoded;
    let expected = if let Some(repair) = repair {
        &repair.target
    } else {
        encoded = checkpoint.encode().map_err(Error::Codec)?;
        &encoded
    };
    let disk = read_for_confirmation(path).map_err(Error::Io)?;
    if let Some(disk) = &disk
        && &disk.bytes == expected
    {
        return confirm_target(path, &directory, disk, None, require_owner, before);
    }
    if let Some(repair) = repair
        && disk
            .as_ref()
            .is_some_and(|disk| repair.matches_source(disk))
    {
        let published = private_file::publish_with(path, expected, false, |stage| {
            before(stage)?;
            if stage == Stage::Rename {
                directory.check()?;
                require_owner()?;
                if !read_for_confirmation(path)?.is_some_and(|disk| repair.matches_source(&disk)) {
                    return Err(checkpoint_conflict(path).into());
                }
            }
            Ok(())
        })
        .map_err(Error::Publish)?;
        let target = read_for_confirmation(path)
            .map_err(Error::Io)?
            .filter(|disk| &disk.bytes == expected)
            .ok_or_else(|| Error::Io(checkpoint_conflict(path)))?;
        return confirm_target(
            path,
            &directory,
            &target,
            Some(&published),
            require_owner,
            before,
        );
    }
    Err(Error::Io(checkpoint_conflict(path)))
}

enum Work {
    Publish(Core, Option<ObservedCheckpoint>),
    Confirm {
        checkpoint: Box<Checkpoint>,
        repair: Option<Arc<AdoptionRepair>>,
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
                    let completion = match work {
                        Work::Publish(core, source) => {
                            let revision = core.revision;
                            let mut written = None;
                            let result = if worker_cancelled.load(Ordering::Acquire) {
                                Err(Error::Publish(PublishError::Cancelled))
                            } else {
                                prepare_commit(&path, &header, core, source).and_then(
                                    |(checkpoint, object)| {
                                        let bytes = checkpoint.encode().map_err(Error::Codec)?;
                                        let result = private_file::publish_with(
                                            &path,
                                            &bytes,
                                            false,
                                            |stage| {
                                                before(stage)?;
                                                if stage == Stage::Rename {
                                                    if worker_cancelled.load(Ordering::Acquire) {
                                                        return Err(PublishError::Cancelled);
                                                    }
                                                    private_file::revalidate(&path, object)?;
                                                }
                                                Ok(())
                                            },
                                        );
                                        if matches!(result, Ok(_) | Err(PublishError::Uncertain(_)))
                                        {
                                            written = Some(checkpoint);
                                        }
                                        result.map(drop).map_err(Error::Publish)
                                    },
                                )
                            };
                            (revision, result, written)
                        }
                        Work::Confirm { checkpoint, repair } => {
                            let result = confirm(&path, &checkpoint, repair.as_deref(), |stage| {
                                if stage == Stage::Rename
                                    && worker_cancelled.load(Ordering::Acquire)
                                {
                                    return Err(PublishError::Cancelled);
                                }
                                #[cfg(test)]
                                if repair.is_some()
                                    && stage == Stage::DirectorySync
                                    && path.with_file_name("hold-sync").exists()
                                {
                                    return Err(PublishError::Failed(
                                        "injected pending directory sync".into(),
                                    ));
                                }
                                before(stage)
                            });
                            (checkpoint.core.revision, result, None)
                        }
                    };
                    if results.send(completion).is_err() {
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

    pub(crate) fn submit(
        &mut self,
        core: Core,
        source: Option<ObservedCheckpoint>,
    ) -> Result<(), Error> {
        if self.sender.is_none() {
            return Err(Error::Closed);
        }
        let revision = core.revision;
        if self.admitted.is_some_and(|admitted| {
            revision < admitted || (revision == admitted && !self.retry_latest)
        }) {
            return Err(Error::StaleRevision);
        }
        self.enqueue(Work::Publish(core, source))?;
        self.admitted = Some(revision);
        self.retry_latest = false;
        Ok(())
    }

    pub(crate) fn confirm(
        &mut self,
        checkpoint: Checkpoint,
        repair: Option<Arc<AdoptionRepair>>,
    ) -> Result<(), Error> {
        self.enqueue(Work::Confirm {
            checkpoint: Box::new(checkpoint),
            repair,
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
            Ok((revision, result, written)) => {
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
                Ok(Some((revision, result, written)))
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
    object: Option<SocketIdentity>,
    parent: Option<SocketIdentity>,
}

pub(crate) struct Archive {
    pub(crate) path: PathBuf,
    object: Option<SocketIdentity>,
    parent: Option<SocketIdentity>,
    bytes: Vec<u8>,
    keeps_canonical: bool,
}

#[cfg(test)]
thread_local! {
    pub(crate) static ARCHIVE_FAULT: std::cell::Cell<Option<Stage>> = const { std::cell::Cell::new(None) };
}

fn unsafe_entry(path: &Path, metadata: &fs::Metadata) -> String {
    let kind = metadata.file_type();
    let problem = if kind.is_symlink() {
        "symbolic link".into()
    } else if kind.is_dir() {
        "directory".into()
    } else if kind.is_fifo() {
        "FIFO".into()
    } else if kind.is_socket() {
        "socket".into()
    } else if !kind.is_file() {
        "non-regular file".into()
    } else if metadata.uid() != crate::supervisor::effective_uid() {
        format!(
            "owned by UID {}, expected UID {}",
            metadata.uid(),
            crate::supervisor::effective_uid()
        )
    } else {
        format!("mode {:04o}, expected 0600", metadata.mode() & 0o7777)
    };
    format!(
        "unsafe checkpoint {} ({problem}); correct its ownership or mode if it is your regular file, or move the entry aside before retrying Start",
        path.display()
    )
}

impl Archive {
    pub(crate) fn observed(&self) -> ObservedCheckpoint {
        ObservedCheckpoint(self.object.filter(|_| self.keeps_canonical))
    }

    pub(crate) fn sync(&self, runtime: &Path) -> Result<(), String> {
        let directory = private_file::Directory::open(runtime)?;
        private_file::revalidate_directory(runtime, self.parent)?;
        let canonical = runtime.join("recovery.checkpoint");
        if !private_file::read_prefix(&self.path, MAX_BYTES + 1)?
            .is_some_and(|(bytes, object)| Some(object) == self.object && bytes == self.bytes)
        {
            return Err(checkpoint_conflict(&self.path));
        }
        private_file::revalidate(&canonical, self.observed().0)?;
        #[cfg(test)]
        if ARCHIVE_FAULT.get() == Some(Stage::DirectorySync) {
            return Err("injected failure syncing preserved checkpoint".into());
        }
        directory.sync()
    }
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
            return Err(format!("checkpoint-unavailable: {}: {e}", file.display()));
        }
        let recorded = observed.and_then(Result::ok);
        if header.active_build != reader
            || recorded
                .as_ref()
                .is_some_and(|disk| disk.active_build != reader)
        {
            return Err(format!(
                "checkpoint-build-mismatch: {} checkpoint={} reader={reader} identity={}; verify the builds and move the checkpoint aside before starting again",
                file.display(),
                recorded.map_or_else(|| "unknown".into(), |disk| disk.active_build),
                header.active_build
            ));
        }
        let mut source = Self {
            checkpoint: None,
            damage: None,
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
                    ) => return Err(format!("checkpoint-unavailable: {}: {e}", file.display())),
                    Err(e) => source.damage = Some(Damage::Invalid(e.to_string())),
                }
            }
            Err(e) => {
                let unsafe_detail = fs::symlink_metadata(&file).ok().and_then(|metadata| {
                    (!private_file::owned(&metadata, private_file::Kind::File))
                        .then(|| unsafe_entry(&file, &metadata))
                });
                source.damage = Some(Damage::Io(unsafe_detail.unwrap_or(e)));
            }
            Ok(None) => {
                if object.is_some() {
                    return Err("checkpoint-unavailable: checkpoint entry disappeared".into());
                }
            }
        }
        Ok(source)
    }

    pub(crate) fn observed(&self) -> ObservedCheckpoint {
        ObservedCheckpoint(self.object)
    }

    /// No terminal survived: move the original into the archive so the lifetime can be released.
    pub(crate) fn retire(&self, runtime: &Path) -> Result<(), String> {
        let directory = private_file::Directory::open(runtime)?;
        private_file::revalidate_directory(runtime, self.parent)?;
        private_file::settle_temp(&directory, &runtime.join(".recovery.checkpoint.tmp"))?;
        self.archive(runtime, false, &mut None).map(|_| ())
    }

    /// A valid layout stays at its canonical name until its replacement is ready.
    pub(crate) fn preserve(
        &self,
        runtime: &Path,
        receipt: &mut Option<Archive>,
    ) -> Result<Option<PathBuf>, String> {
        self.archive(runtime, self.checkpoint.is_some(), receipt)
    }

    fn archive(
        &self,
        runtime: &Path,
        keep_canonical: bool,
        receipt: &mut Option<Archive>,
    ) -> Result<Option<PathBuf>, String> {
        use std::hash::{BuildHasher, RandomState};
        if let Some(Damage::Io(detail)) = &self.damage {
            return Err(detail.clone());
        }
        let Some(object) = self.object else {
            return Ok(None);
        };
        private_file::revalidate_directory(runtime, self.parent)?;
        let directory = private_file::Directory::open(runtime)?;
        let name = "recovery.checkpoint";
        let canonical = runtime.join(name);
        let bytes = private_file::read_prefix(&canonical, MAX_BYTES + 1)?
            .filter(|(_, actual)| *actual == object)
            .ok_or_else(|| checkpoint_conflict(&canonical))?
            .0;
        let random = RandomState::new();
        loop {
            let nonce = random.hash_one(crate::supervisor::request_id()).max(1);
            let target = crate::generation::recovery_stop::archive_name(nonce);
            private_file::revalidate_directory(runtime, self.parent)?;
            private_file::revalidate(&canonical, Some(object))?;
            #[cfg(test)]
            if ARCHIVE_FAULT.get() == Some(Stage::Rename) {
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
            let archive = receipt.insert(Archive {
                path: runtime.join(target),
                object: None,
                parent: self.parent,
                bytes,
                keeps_canonical: keep_canonical,
            });
            archive.object = private_file::object(&archive.path)?
                .filter(|id| (id.0, id.1) == (object.0, object.1));
            archive.sync(runtime)?;
            return Ok(Some(archive.path.clone()));
        }
    }
}
