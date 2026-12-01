//! The Stop CLI keeps a reservation through its observation. The separate guard
//! serializes publication and reclamation without waiting on the running owner.
use super::{ENDPOINTS, valid_generation};
use crate::{
    control::{SocketIdentity, remove_stale_socket, socket_identity_from},
    private_file::{self, Access, Directory, Kind, PrivateLock},
    supervisor::{
        effective_uid, lock_supervisor_lifecycle, supervisor_lock_path, validate_private_directory,
    },
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Instant,
};

const RESERVATION: &str = "recovery.stop-reservation";
const CHECKPOINT: &str = "recovery.checkpoint";
const ARCHIVE_PREFIX: &str = "recovery.checkpoint.preserved.";

pub(crate) fn archive_name(nonce: u64) -> String {
    format!("{ARCHIVE_PREFIX}{nonce}")
}

fn is_archive(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|s| s.strip_prefix(ARCHIVE_PREFIX))
        .is_some_and(|n| {
            !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u64>().is_ok()
        })
}

fn namespace(runtime: &Path) -> Result<(&Path, &str), String> {
    let id = runtime
        .file_name()
        .and_then(OsStr::to_str)
        .filter(|id| valid_generation(id))
        .ok_or("invalid Stop reservation lifetime")?;
    let parent = runtime
        .parent()
        .filter(|parent| parent.file_name() == Some(OsStr::new("generations")))
        .ok_or("invalid Stop reservation directory")?;
    let root = parent
        .parent()
        .ok_or("missing Stop reservation namespace")?;
    validate_private_directory(root)?;
    validate_private_directory(parent)?;
    Ok((root, id))
}

fn guard(runtime: &Path) -> Result<Option<PrivateLock>, String> {
    let (root, id) = namespace(runtime)?;
    let path = root.join(format!("stop-{id}.lock"));
    match PrivateLock::acquire(&path, Access::Create, false, Instant::now()) {
        Ok(lock) => {
            verify_file(&lock, &path)?;
            Ok(Some(lock))
        }
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(format!("cannot lock {}: {e}", path.display())),
    }
}

fn verify_file(file: &File, path: &Path) -> Result<SocketIdentity, String> {
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !private_file::owned(&metadata, Kind::File) || metadata.nlink() != 1 || metadata.len() != 0 {
        return Err(format!("unsafe Stop reservation object {}", path.display()));
    }
    let identity = socket_identity_from(&metadata);
    private_file::revalidate(path, Some(identity))?;
    Ok(identity)
}

fn sync_stop_directory(dir: &Directory<'_>) -> Result<(), String> {
    #[cfg(test)]
    if std::env::var_os("EON_TEST_STOP_FAIL_DIR_SYNC").as_deref() == Some(dir.path.as_os_str()) {
        return Err("injected generation directory sync failure".into());
    }
    dir.sync()
}

pub(crate) struct Reservation<'a> {
    directory: Directory<'a>,
    lock: PrivateLock,
}

impl<'a> Reservation<'a> {
    pub(super) fn try_new(runtime: &'a Path, supervisor: SocketIdentity) -> Option<Self> {
        let _guard = guard(runtime).ok()??;
        let directory = Directory::open(runtime).ok()?;
        private_file::revalidate(&runtime.join("eon.sock"), Some(supervisor)).ok()?;
        let path = runtime.join(RESERVATION);
        let lock = PrivateLock::acquire(&path, Access::Create, false, Instant::now()).ok()?;
        verify_file(&lock, &path).ok()?;
        directory.check().ok()?;
        Some(Self { directory, lock })
    }

    /// Called only for a matching Stopped frame, without the namespace launch lock.
    pub(super) fn finish(self) -> bool {
        #[cfg(test)]
        if let Some(path) = std::env::var_os("EON_TEST_STOP_OBSERVATION_GATE") {
            use std::io::Read;
            let mut peer = std::os::unix::net::UnixStream::connect(path).unwrap();
            peer.set_read_timeout(Some(std::time::Duration::from_secs(45)))
                .unwrap();
            peer.read_exact(&mut [0]).unwrap();
        }
        self.inspect().unwrap_or(false)
    }

    fn inspect(&self) -> Result<bool, String> {
        let dir = &self.directory;
        let (root, id) = namespace(dir.path)?;
        let _lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(root, id))?;
        let Some(_guard) = guard(dir.path)? else {
            return Ok(false);
        };
        let path = dir.path.join(RESERVATION);
        dir.check()?;
        let reserved = verify_file(&self.lock, &path)?;
        let cleared = matches!(inspect(dir, Some(reserved), [None, None]), Ok(Ok(entries))
            if entries.metadata.is_empty() && entries.revalidate(dir).is_ok() && sync_stop_directory(dir).is_ok());
        // Even a negative observation releases our own still verified record.
        if dir.check().is_ok()
            && verify_file(&self.lock, &path).is_ok()
            && fs::remove_file(path).is_ok()
        {
            // A retained archive or other residue naturally prevents rmdir.
            let _ = fs::remove_dir(dir.path);
        }
        Ok(cleared)
    }
}

type Sockets = [Option<(u64, u64)>; 2];

struct Entries {
    metadata: Vec<(PathBuf, SocketIdentity)>,
    retained: Vec<(PathBuf, SocketIdentity)>,
}

impl Entries {
    fn revalidate(&self, dir: &Directory<'_>) -> Result<(), String> {
        dir.check()?;
        for (path, expected) in self.metadata.iter().chain(&self.retained) {
            private_file::revalidate(path, Some(*expected))?;
        }
        Ok(())
    }

    fn release(&self, dir: &Directory<'_>) -> Result<(), String> {
        self.revalidate(dir)?;
        for (path, expected) in &self.metadata {
            private_file::revalidate(path, Some(*expected))?;
            fs::remove_file(path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
        }
        sync_stop_directory(dir)
    }
}

/// An inspection error fails the operation. Known residue merely keeps the lifetime occupied.
fn inspect(
    dir: &Directory<'_>,
    reservation: Option<SocketIdentity>,
    sockets: Sockets,
) -> Result<Result<Entries, String>, String> {
    let mut entries = Entries {
        metadata: Vec::new(),
        retained: Vec::new(),
    };
    let mut saw_reservation = false;
    dir.check()?;
    for entry in fs::read_dir(dir.path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        let identity = socket_identity_from(&metadata);
        let removable = match name.to_str() {
            Some("identity") if private_file::owned(&metadata, Kind::File) => true,
            Some("eon")
                if metadata.file_type().is_symlink() && metadata.uid() == effective_uid() =>
            {
                true
            }
            Some(RESERVATION) if reservation == Some(identity) => {
                saw_reservation = true;
                false
            }
            _ if is_archive(&name) && private_file::owned(&metadata, Kind::File) => false,
            _ if ENDPOINTS
                .iter()
                .position(|endpoint| name == *endpoint)
                .is_some_and(|i| {
                    sockets[i] == Some((identity.0, identity.1))
                        && private_file::owned(&metadata, Kind::Socket)
                }) =>
            {
                false
            }
            _ => {
                return Ok(Err(format!(
                    "retaining metadata: unsafe or active object or residue {}",
                    path.display()
                )));
            }
        };
        if removable {
            entries.metadata.push((path, identity));
        } else {
            entries.retained.push((path, identity));
        }
    }
    if reservation.is_some() != saw_reservation {
        return Err("Stop reservation disappeared during inspection".into());
    }
    Ok(Ok(entries))
}

/// Called by the live owner under its lifecycle lock after draining all writers.
pub(crate) fn clear(runtime: &Path, sockets: Sockets) -> Result<(), String> {
    let dir = Directory::open(runtime)?;
    let path = runtime.join(CHECKPOINT);
    if let Some(expected) = private_file::object(&path)? {
        let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !private_file::owned(&metadata, Kind::File) {
            return Err(format!("unsafe checkpoint {}", path.display()));
        }
        dir.check()?;
        private_file::revalidate(&path, Some(expected))?;
        fs::remove_file(&path).map_err(|e| format!("cannot clear {}: {e}", path.display()))?;
    }
    sync_stop_directory(&dir)?;
    let Some(_guard) = guard(runtime)? else {
        return Err("Stop reservation guard is busy".into());
    };
    let path = runtime.join(RESERVATION);
    let reservation = match fs::symlink_metadata(&path) {
        Ok(m) if private_file::owned(&m, Kind::File) && m.nlink() == 1 && m.len() == 0 => {
            Some(socket_identity_from(&m))
        }
        Ok(_) => return Err(format!("unsafe Stop reservation {}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    inspect(&dir, reservation, sockets)??.release(&dir)
}

/// Only these directories can be released during a build lookup. Ordinary
/// dormant lifetimes (including a new allocation) retain their identity.
pub(super) fn has_release_evidence(path: &Path) -> Result<bool, String> {
    for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if name == RESERVATION || is_archive(&name) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) enum Release {
    Released,
    Occupied(String),
}

enum Record {
    Absent,
    Held,
    Reclaimed,
}

fn reclaim_orphan(dir: &Directory<'_>) -> Result<Record, String> {
    let path = dir.path.join(RESERVATION);
    let lock = match PrivateLock::acquire(&path, Access::Write, false, Instant::now()) {
        Ok(lock) => lock,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Record::Absent),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Record::Held),
        Err(e) => return Err(format!("cannot validate {}: {e}", path.display())),
    };
    dir.check()?;
    verify_file(&lock, &path)?;
    fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    Ok(Record::Reclaimed)
}

/// After taking a dead owner's lifecycle, even a directly selected lifetime
/// must let its Stop CLI inspect first. Retire the stale control endpoint under
/// the guard so a previously confirmed CLI cannot reserve the replacement.
pub(crate) fn prepare_reuse(runtime: &Path) -> Result<bool, String> {
    let Some(_guard) = guard(runtime)? else {
        return Ok(false);
    };
    let dir = Directory::open(runtime)?;
    if matches!(reclaim_orphan(&dir)?, Record::Held) {
        return Ok(false);
    }
    remove_stale_socket(&runtime.join("eon.sock"), "Eon supervisor")?;
    dir.check()?;
    Ok(true)
}

/// Under lifecycle ownership, reclaim an orphaned reservation and release the metadata.
/// Archive-only matching must observe this operation's directory sync result.
pub(super) fn cleanup(
    runtime: &Path,
    archives_or_reservation_only: bool,
) -> Result<Release, String> {
    let Some(_guard) = guard(runtime)? else {
        return Ok(Release::Occupied("Stop reservation guard is busy".into()));
    };
    let dir = Directory::open(runtime)?;
    match reclaim_orphan(&dir)? {
        Record::Held => return Ok(Release::Occupied("Stop CLI holds reservation".into())),
        Record::Absent if archives_or_reservation_only && !has_release_evidence(runtime)? => {
            return Ok(Release::Occupied("retained lifetime".into()));
        }
        _ => {}
    }
    for endpoint in ENDPOINTS {
        let _ = remove_stale_socket(&runtime.join(endpoint), "Eon supervisor");
    }
    match inspect(&dir, None, [None, None])? {
        Err(reason) => Ok(Release::Occupied(reason)),
        Ok(entries) => {
            entries.release(&dir)?;
            if entries.retained.is_empty() {
                dir.check()?;
                fs::remove_dir(runtime).map_err(|e| e.to_string())?;
            }
            Ok(Release::Released)
        }
    }
}

#[cfg(test)]
mod tests;
