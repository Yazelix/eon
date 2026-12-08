//! Private file I/O; callers serialize publication with their lifecycle lock.
use crate::{
    control::{SocketIdentity, socket_identity_from},
    supervisor::{effective_uid, validate_private_directory},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Instant,
};

pub(crate) struct Directory<'a> {
    pub(crate) path: &'a Path,
    pub(crate) file: File,
    identity: SocketIdentity,
}

impl<'a> Directory<'a> {
    pub(crate) fn open(path: &'a Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let metadata = file.metadata().map_err(|e| e.to_string())?;
        if !owned(&metadata, Kind::Directory) {
            return Err(format!("unsafe private directory {}", path.display()));
        }
        let identity = socket_identity_from(&metadata);
        revalidate_directory(path, Some(identity))?;
        Ok(Self {
            path,
            file,
            identity,
        })
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        revalidate_directory(self.path, Some(self.identity))
    }

    pub(crate) fn sync(&self) -> Result<(), String> {
        self.check()?;
        self.file
            .sync_all()
            .map_err(|e| format!("cannot sync {}: {e}", self.path.display()))
    }
}

pub(crate) enum Kind {
    File,
    Socket,
    Directory,
}

/// This user's own object of `kind`: mode 0600, or 0700 for a directory, with no special bits.
pub(crate) fn owned(metadata: &fs::Metadata, kind: Kind) -> bool {
    let (matches, mode) = match kind {
        Kind::File => (metadata.is_file(), 0o600),
        Kind::Socket => (metadata.file_type().is_socket(), 0o600),
        Kind::Directory => (metadata.is_dir(), 0o700),
    };
    matches && metadata.uid() == effective_uid() && metadata.mode() & 0o7777 == mode
}

/// Creates `path` as a new owned mode-0600 file, open to read and append,
/// preserving the `io::Error` kind for callers that branch on it.
pub(crate) fn create_io(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

/// Creates `path` as a new owned mode-0600 file, open to read and append,
/// formatting errors with the file path.
pub(crate) fn create(path: &Path) -> Result<File, String> {
    create_io(path).map_err(|error| format!("cannot create {}: {error}", path.display()))
}

/// How `PrivateLock::acquire` opens its file.
pub(crate) enum Access {
    Read,
    Write,
    Create,
}

/// An flock on a private file, released on drop: a concurrent fork can
/// retain the open description until exec.
pub(crate) struct PrivateLock {
    file: File,
    /// Whether `acquire` created the file.
    pub(crate) created: bool,
}

impl PrivateLock {
    /// Opens the owned mode-0600 regular file at `path` by `access` without
    /// following a link or waiting on a FIFO, and flocks it by `deadline`. A
    /// holder that outlasts it is `WouldBlock`.
    pub(crate) fn acquire(
        path: &Path,
        access: Access,
        shared: bool,
        deadline: Instant,
    ) -> io::Result<Self> {
        let create = matches!(access, Access::Create);
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(!matches!(access, Access::Read))
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
        let (file, created) = match options.create_new(create).open(path) {
            Err(error) if create && error.kind() == io::ErrorKind::AlreadyExists => {
                (options.create_new(false).open(path)?, false)
            }
            opened => (opened?, create),
        };
        if created {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        if !owned(&file.metadata()?, Kind::File) {
            let detail = format!("{} must be an owned mode-0600 regular file", path.display());
            return Err(io::Error::other(detail));
        }
        crate::platform::lock_until(&file, shared, deadline)?;
        Ok(Self { file, created })
    }

    /// Flocks `file`, which the caller opened and validates, by `deadline`.
    pub(crate) fn hold(file: File, shared: bool, deadline: Instant) -> io::Result<Self> {
        crate::platform::lock_until(&file, shared, deadline)?;
        Ok(file.into())
    }
}

/// A lock descriptor carried through exec, its flock still held.
impl From<File> for PrivateLock {
    fn from(file: File) -> Self {
        Self {
            file,
            created: false,
        }
    }
}

impl std::ops::Deref for PrivateLock {
    type Target = File;
    fn deref(&self) -> &File {
        &self.file
    }
}

impl std::ops::DerefMut for PrivateLock {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.file
    }
}

impl Drop for PrivateLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

pub(super) fn object(path: &Path) -> Result<Option<SocketIdentity>, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(socket_identity_from(&metadata))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}

pub(super) fn revalidate(path: &Path, expected: Option<SocketIdentity>) -> Result<(), String> {
    if object(path)? != expected {
        return Err(format!(
            "{} changed before publication or cleanup",
            path.display()
        ));
    }
    Ok(())
}

pub(super) fn revalidate_directory(
    path: &Path,
    expected: Option<SocketIdentity>,
) -> Result<(), String> {
    validate_private_directory(path)?;
    if object(path)?.map(|id| (id.0, id.1)) != expected.map(|id| (id.0, id.1)) {
        return Err(format!("{} directory was replaced", path.display()));
    }
    Ok(())
}

fn validate(file: &File, path: &Path, uid: u32) -> Result<SocketIdentity, String> {
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o600 {
        return Err(format!(
            "{} must be an owned mode-0600 regular file",
            path.display()
        ));
    }
    let identity = socket_identity_from(&metadata);
    revalidate(path, Some(identity))?;
    Ok(identity)
}

fn open(path: &Path) -> Result<Option<(File, SocketIdentity)>, String> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot open {}: {error}", path.display())),
    };
    let identity = validate(&file, path, effective_uid())?;
    Ok(Some((file, identity)))
}

/// The private file's bytes and the identity they were read from.
pub(super) fn read(
    path: &Path,
    maximum: usize,
) -> Result<Option<(Vec<u8>, SocketIdentity)>, String> {
    Ok(read_pinned(path, maximum)?.map(|read| (read.bytes, read.object)))
}

pub(super) struct ReadFile {
    pub(super) bytes: Vec<u8>,
    pub(super) object: SocketIdentity,
    pub(super) file: File,
}

pub(super) fn read_pinned(path: &Path, maximum: usize) -> Result<Option<ReadFile>, String> {
    let file = read_prefix_pinned(path, maximum.saturating_add(1))?;
    if file.as_ref().is_some_and(|read| read.bytes.len() > maximum) {
        return Err(format!("{} exceeds {maximum} bytes", path.display()));
    }
    Ok(file)
}

/// Read at most `limit` bytes, retaining the verified file and directory
/// identity checks even when the caller only examines a format header.
pub(super) fn read_prefix(
    path: &Path,
    limit: usize,
) -> Result<Option<(Vec<u8>, SocketIdentity)>, String> {
    Ok(read_prefix_pinned(path, limit)?.map(|read| (read.bytes, read.object)))
}

fn read_prefix_pinned(path: &Path, limit: usize) -> Result<Option<ReadFile>, String> {
    let directory = path.parent().ok_or("private file has no parent")?;
    // A missing directory holds no file.
    let Some(parent) = object(directory)? else {
        return Ok(None);
    };
    validate_private_directory(directory)?;
    let Some((file, expected)) = open(path)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    (&file)
        .take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if validate(&file, path, effective_uid())? != expected {
        return Err(format!("{} changed while it was read", path.display()));
    }
    revalidate_directory(directory, Some(parent))?;
    Ok(Some(ReadFile {
        bytes,
        object: expected,
        file,
    }))
}

/// Publishes through this publisher's fixed temp, which the caller's lock serializes.
pub(super) fn publish(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_with(path, bytes, PublishMode::Replace, |_| Ok(()))
        .map(drop)
        .map_err(PublishError::into_detail)
}

/// Distinguishes failure before publication from a directory-sync failure after rename.
pub(super) fn publish_outcome(path: &Path, bytes: &[u8]) -> Result<Result<(), String>, String> {
    publication_outcome(publish_with(path, bytes, PublishMode::Replace, |_| Ok(())))
}

#[cfg(test)]
pub(super) fn publish_sync(
    path: &Path,
    bytes: &[u8],
    unique: bool,
    sync_directory: impl FnOnce(&File) -> io::Result<()>,
) -> Result<Result<(), String>, String> {
    let mode = if unique { PublishMode::Unserialized } else { PublishMode::Replace };
    publication_outcome(publish_with_sync(path, bytes, mode, |_| Ok(()), sync_directory))
}

fn publication_outcome(result: Result<File, PublishError>) -> Result<Result<(), String>, String> {
    match result {
        Ok(_) => Ok(Ok(())),
        Err(PublishError::Uncertain(detail)) => Ok(Err(detail)),
        Err(error) => Err(error.into_detail()),
    }
}

/// last rename wins and replaces whatever entry `path` held.
pub(super) fn publish_unique(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_with(path, bytes, PublishMode::Unserialized, |_| Ok(()))
        .map(drop)
        .map_err(PublishError::into_detail)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Write,
    FileSync,
    Rename,
    DirectorySync,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PublishError {
    Failed(String),
    Uncertain(String),
    Cancelled,
}

impl From<String> for PublishError {
    fn from(detail: String) -> Self {
        Self::Failed(detail)
    }
}

impl PublishError {
    pub(super) fn into_detail(self) -> String {
        match self {
            Self::Failed(detail) | Self::Uncertain(detail) => detail,
            Self::Cancelled => "publication cancelled before rename".into(),
        }
    }
}

/// Under the publisher's lifecycle lock, settle its private fixed temp after a crash.
pub(crate) fn settle_temp(directory: &Directory<'_>, temporary: &Path) -> Result<(), String> {
    if let Some((file, identity)) = open(temporary)? {
        if file.metadata().map_err(|e| e.to_string())?.nlink() != 1 {
            return Err(format!("unsafe publisher temp {}", temporary.display()));
        }
        directory.check()?;
        revalidate(temporary, Some(identity))?;
        fs::remove_file(temporary)
            .map_err(|error| format!("cannot settle {}: {error}", temporary.display()))?;
    }
    Ok(())
}

pub(super) enum PublishMode {
    Replace,
    Unserialized,
    NoReplace,
}

/// Returns the open staged object after publishing and syncing it.
pub(super) fn publish_with(
    path: &Path,
    bytes: &[u8],
    mode: PublishMode,
    before: impl FnMut(Stage) -> Result<(), PublishError>,
) -> Result<File, PublishError> {
    publish_with_sync(path, bytes, mode, before, File::sync_all)
}

fn publish_with_sync(
    path: &Path,
    bytes: &[u8],
    mode: PublishMode,
    mut before: impl FnMut(Stage) -> Result<(), PublishError>,
    sync_directory: impl FnOnce(&File) -> io::Result<()>,
) -> Result<File, PublishError> {
    let directory = path
        .parent()
        .ok_or_else(|| "private file has no parent".to_owned())?;
    let handle = Directory::open(directory)?;
    let expected = if matches!(mode, PublishMode::Replace) {
        Some(open(path)?.map(|(_, identity)| identity))
    } else {
        None
    };
    let name = path
        .file_name()
        .ok_or("private file has no name".to_owned())?;
    let unique = matches!(mode, PublishMode::Unserialized);
    let mut temporary_name = std::ffi::OsString::from(".");
    temporary_name.push(name);
    temporary_name.push(if unique {
        format!(".{}", crate::supervisor::request_id())
    } else {
        ".tmp".into()
    });
    let temporary = directory.join(&temporary_name);
    if !unique {
        settle_temp(&handle, &temporary)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(&temporary)
        .map_err(|error| format!("cannot create {}: {error}", temporary.display()))?;
    validate(&file, &temporary, effective_uid())?;
    let mut published = false;
    let result = (|| {
        before(Stage::Write)?;
        file.write_all(bytes)
            .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
        before(Stage::FileSync)?;
        file.sync_all()
            .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
        handle.check()?;
        if let Some(expected) = expected {
            revalidate(path, expected)?;
        }
        validate(&file, &temporary, effective_uid())?;
        before(Stage::Rename)?;
        let rename = if matches!(mode, PublishMode::NoReplace) {
            rustix::fs::renameat_with(
                &handle.file,
                &temporary_name,
                &handle.file,
                name,
                rustix::fs::RenameFlags::NOREPLACE,
            )
            .map_err(io::Error::from)
        } else {
            fs::rename(&temporary, path)
        };
        rename.map_err(|error| format!("cannot publish {}: {error}", path.display()))?;
        published = true;
        before(Stage::DirectorySync)
            .map_err(PublishError::into_detail)
            .and_then(|()| {
                handle.check()?;
                sync_directory(&handle.file)
                    .map_err(|e| format!("cannot sync {}: {e}", handle.path.display()))
            })
            .map_err(|detail| {
                PublishError::Uncertain(format!(
                    "{} publication is uncertain after rename: {detail}",
                    path.display()
                ))
            })
    })();
    if !published && validate(&file, &temporary, effective_uid()).is_ok() {
        let _ = fs::remove_file(&temporary);
    }
    result.map(|()| file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{supervisor::prepare_runtime, test_support::TempDir};

    #[test]
    fn publication_settles_its_crashed_temp_and_replaces_whole_record() {
        let root = TempDir::private();
        prepare_runtime(&root).unwrap();
        let path = root.join("identity");
        publish(&path, b"old").unwrap();
        let temp = root.join(".identity.tmp");
        fs::create_dir(&temp).unwrap();
        assert!(publish(&path, b"must not publish").is_err());
        assert_eq!(read(&path, 100).unwrap().unwrap().0, b"old");
        assert!(temp.is_dir());
        fs::remove_dir(&temp).unwrap();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .unwrap();
        file.write_all(b"interrupted").unwrap();
        file.sync_all().unwrap();
        publish(&path, b"new whole record").unwrap();
        assert_eq!(read(&path, 100).unwrap().unwrap().0, b"new whole record");
        assert!(!temp.exists());
        // Unserialized publishers replace a link or a loose entry, and none loses to another.
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), &path).unwrap();
        publish_unique(&path, b"unique").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| (0..20).for_each(|_| publish_unique(&path, b"unique").unwrap()));
            }
        });
        assert_eq!(read(&path, 100).unwrap().unwrap().0, b"unique");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        let error = publish_with(
            &path,
            b"committed but uncertain",
            PublishMode::Replace,
            |stage| {
                if stage == Stage::DirectorySync {
                    return Err("injected sync failure".to_owned().into());
                }
                Ok(())
            },
        )
        .unwrap_err()
        .into_detail();
        assert!(error.contains("uncertain after rename"), "{error}");
        assert_eq!(
            read(&path, 100).unwrap().unwrap().0,
            b"committed but uncertain"
        );
    }

    #[test]
    fn ownership_and_replacement_validation_prevents_unlinking_other_objects() {
        let root = TempDir::private();
        prepare_runtime(&root).unwrap();
        let path = root.join("identity");
        publish(&path, b"old").unwrap();
        let (opened, _) = open(&path).unwrap().unwrap();
        let expected = object(&path).unwrap();
        assert!(validate(&opened, &path, effective_uid().wrapping_add(1)).is_err());
        fs::rename(&path, root.join("old")).unwrap();
        publish(&path, b"replacement").unwrap();
        assert!(validate(&opened, &path, effective_uid()).is_err());
        assert!(revalidate(&path, expected).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        // A lock is its owner's private file, flocked until it drops.
        use Access::{Create, Read};
        let (lock, now) = (root.join("lock"), Instant::now());
        let held = PrivateLock::acquire(&lock, Create, false, now).unwrap();
        assert!(held.created);
        let busy = PrivateLock::acquire(&lock, Create, true, now).err();
        assert_eq!(busy.unwrap().kind(), io::ErrorKind::WouldBlock);
        drop(held);
        assert!(
            !PrivateLock::acquire(&lock, Read, false, now)
                .unwrap()
                .created
        );
        std::os::unix::fs::symlink(&lock, root.join("link")).unwrap();
        assert!(PrivateLock::acquire(&root.join("link"), Read, false, now).is_err());
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(PrivateLock::acquire(&lock, Read, false, now).is_err());
        let absent = PrivateLock::acquire(&root.join("absent"), Read, false, now).err();
        assert_eq!(absent.unwrap().kind(), io::ErrorKind::NotFound);
        // A FIFO in its place neither blocks the open nor counts as a lock.
        crate::fixtures::make_fifo(&root.join("fifo"));
        assert!(PrivateLock::acquire(&root.join("fifo"), Read, false, now).is_err());
        // `create_io` preserves `AlreadyExists` on files/links and other error kinds verbatim.
        assert_eq!(
            create_io(&lock).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        std::os::unix::fs::symlink(root.join("missing-target"), root.join("dangling")).unwrap();
        assert_eq!(
            create_io(&root.join("dangling")).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            create_io(&root.join("absent/file")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}
