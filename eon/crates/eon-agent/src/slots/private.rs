//! Owner-only slot state: directories and small records no other account can swap or read.
//! `noun` names the state's owner in error tokens (`unsafe-{noun}-state-directory`, ...).
use crate::launch::ensure_parent;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

/// Owned by this user with no group or other permission bits.
pub fn owner_only(meta: &fs::Metadata) -> bool {
    meta.uid() == rustix::process::geteuid().as_raw() && meta.mode() & 0o077 == 0
}

/// Creates `path` if absent, then checks it is an owner-only directory of this user.
pub fn directory(path: &Path, noun: &str) -> Result<(), String> {
    ensure_parent(&path.join("entry")).map_err(|_| format!("{noun}-state-directory"))?;
    check(path, noun)
}

/// Checks without creating: `path` must be a directory owned by this user with no group or
/// other permission bits.
pub fn check(path: &Path, noun: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| format!("{noun}-state-directory"))?;
    if !metadata.is_dir() || !owner_only(&metadata) {
        return Err(format!("unsafe-{noun}-state-directory"));
    }
    Ok(())
}

/// Opens `path`, checked on the descriptor itself so a swapped path, link, FIFO or another
/// user's file is never used. A mode open to group or others is refused unless `loose`.
fn open(path: &Path, options: &mut OpenOptions, loose: bool) -> io::Result<Option<File>> {
    let file = match options
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let meta = file.metadata()?;
    let own = meta.is_file() && meta.uid() == rustix::process::geteuid().as_raw();
    if !own || !(loose || owner_only(&meta)) {
        return Err(io::Error::other(format!(
            "unsafe owner-only file {}",
            path.display()
        )));
    }
    Ok(Some(file))
}

/// Reads a small owner-only JSON record; `None` when it does not exist.
pub fn read<T: serde::de::DeserializeOwned>(path: &Path, noun: &str) -> Result<Option<T>, String> {
    let unsafe_record = || format!("unsafe-or-unreadable-{noun}-record");
    let Some(file) =
        open(path, OpenOptions::new().read(true), false).map_err(|_| unsafe_record())?
    else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("{noun}-record-read"))?;
    if bytes.len() > 65536 {
        return Err(unsafe_record());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| format!("{noun}-record-format"))
}

/// How `lockfile` opens a lockfile: `Write`/`Create` for flock; `Append` adds `O_APPEND`.
pub enum Access {
    Read,
    Write,
    Create,
    Append,
}

/// Opens this user's file at `path` by `access`, never re-moding it; `None` when absent.
/// `Create` and `Append` also create it and its parent. Loose mode is refused unless `loose`.
pub fn lockfile(path: &Path, access: Access, loose: bool) -> io::Result<Option<File>> {
    let create = matches!(access, Access::Create | Access::Append);
    if create {
        ensure_parent(path)?;
    }
    let mut options = OpenOptions::new();
    let (write, append) = (
        !matches!(access, Access::Read),
        matches!(access, Access::Append),
    );
    options.read(true).write(write).append(append);
    open(
        path,
        options.create(create).truncate(false).mode(0o600),
        loose,
    )
}

/// Flocks `file` exclusively, waiting up to `wait`, or as long as it takes when `None`; `false`
/// when another holder outlasts `wait`.
pub(crate) fn lock(file: &File, wait: Option<Duration>) -> io::Result<bool> {
    let Some(wait) = wait else {
        return file.lock().map(|()| true);
    };
    let until = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}
