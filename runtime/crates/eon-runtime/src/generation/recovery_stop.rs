//! The Stop CLI keeps a reservation through its observation. The separate guard
//! serializes publication and reclamation without waiting on the running owner.
use super::{ENDPOINTS, Identity, valid_generation};
use crate::{
    control::{SocketIdentity, remove_stale_socket, socket_identity_from},
    private_file::{self, Access, Directory, Kind, PrivateLock},
    supervisor::{
        effective_uid, lock_supervisor_lifecycle, supervisor_lock_path, validate_private_directory,
    },
};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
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
        .ok_or("missing Stop reservation directory")?;
    let root = parent
        .parent()
        .ok_or("missing Stop reservation namespace")?;
    let namespace = super::Namespace::from_root(root);
    if !namespace.admits_lifetime(runtime) {
        return Err("invalid Stop reservation directory".into());
    }
    validate_private_directory(root)?;
    validate_private_directory(parent)?;
    Ok((root, id))
}

fn guard(runtime: &Path) -> Result<Option<PrivateLock>, String> {
    let (root, id) = namespace(runtime)?;
    let path = root.join(format!("stop-{id}.lock"));
    match PrivateLock::acquire(&path, Access::Create, false, Instant::now()) {
        Ok(lock) => {
            let object = verify_file(&lock, &path)?;
            if confirmed(&lock, &path, object)? {
                return Err(format!("nonempty Stop guard {}", path.display()));
            }
            Ok(Some(lock))
        }
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(format!("cannot lock {}: {e}", path.display())),
    }
}

fn verify_file(file: &File, path: &Path) -> Result<SocketIdentity, String> {
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !private_file::owned(&metadata, Kind::File) || metadata.nlink() != 1 {
        return Err(format!("unsafe Stop reservation object {}", path.display()));
    }
    let identity = socket_identity_from(&metadata);
    private_file::revalidate(path, Some(identity))?;
    Ok(identity)
}

fn confirmed(file: &File, path: &Path, object: SocketIdentity) -> Result<bool, String> {
    let mut bytes = [0; 2];
    let n = file.read_at(&mut bytes, 0).map_err(|e| e.to_string())?;
    if verify_file(file, path)? != object {
        return Err(format!("Stop reservation changed: {}", path.display()));
    }
    match &bytes[..n] {
        [] => Ok(false),
        [1] => Ok(true),
        _ => Err(format!(
            "invalid Stop reservation marker {}",
            path.display()
        )),
    }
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
    identity: SocketIdentity,
}

impl<'a> Reservation<'a> {
    pub(super) fn try_new(runtime: &'a Path, supervisor: SocketIdentity) -> Option<Self> {
        let _guard = guard(runtime).ok()??;
        let directory = Directory::open(runtime).ok()?;
        private_file::revalidate(&runtime.join("eon.sock"), Some(supervisor)).ok()?;
        let identity = private_file::object(&runtime.join("identity")).ok()??;
        Identity::read(runtime).ok()??;
        private_file::revalidate(&runtime.join("identity"), Some(identity)).ok()?;
        if !retire_orphan(&directory).ok()? {
            return None;
        }
        directory.check().ok()?;
        let path = runtime.join(RESERVATION);
        let lock = PrivateLock::acquire(&path, Access::Create, false, Instant::now()).ok()?;
        let reserved = verify_file(&lock, &path).ok()?;
        if !lock.created || confirmed(&lock, &path, reserved).ok()? {
            return None;
        }
        directory.check().ok()?;
        Some(Self {
            directory,
            lock,
            identity,
        })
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

    fn inspect(self) -> Result<bool, String> {
        let dir = &self.directory;
        let (root, id) = namespace(dir.path)?;
        let _lifecycle = lock_supervisor_lifecycle(&supervisor_lock_path(root, id))?;
        let Some(_guard) = guard(dir.path)? else {
            return Ok(false);
        };
        let path = dir.path.join(RESERVATION);
        dir.check()?;
        let reserved = verify_file(&self.lock, &path)?;
        let proof = (|| -> Result<Entries, String> {
            if !confirmed(&self.lock, &path, reserved)? {
                return Err("Stop reservation is unconfirmed".into());
            }
            let entries = inspect(dir, Some(reserved), [None, None])??;
            if entries.identity != Some(self.identity) {
                return Err("Stop identity changed before confirmation".into());
            }
            entries.revalidate(dir)?;
            sync_stop_directory(dir)?;
            Ok(entries)
        })();
        drop(self.lock);
        let released = proof.and_then(|entries| {
            entries.release(dir)?;
            Ok(entries.retained.len() == 1)
        });
        // Even a negative observation releases our own still verified record.
        remove_checked(dir, RESERVATION, reserved)?;
        sync_stop_directory(dir)?;
        if released? {
            dir.check()?;
            fs::remove_dir(dir.path).map_err(|e| e.to_string())?;
        }
        Ok(true)
    }
}

type Sockets = [Option<(u64, u64)>; 2];

struct Entries {
    launcher: Option<SocketIdentity>,
    identity: Option<SocketIdentity>,
    retained: Vec<(PathBuf, SocketIdentity)>,
}

impl Entries {
    fn revalidate(&self, dir: &Directory<'_>) -> Result<(), String> {
        dir.check()?;
        private_file::revalidate(&dir.path.join("eon"), self.launcher)?;
        private_file::revalidate(&dir.path.join("identity"), self.identity)?;
        for (path, expected) in &self.retained {
            private_file::revalidate(path, Some(*expected))?;
        }
        Ok(())
    }

    fn release(&self, dir: &Directory<'_>) -> Result<(), String> {
        self.revalidate(dir)?;
        if let Some(launcher) = self.launcher {
            remove_checked(dir, "eon", launcher)?;
        }
        if let Some(identity) = self.identity {
            remove_checked(dir, "identity", identity)?;
        }
        sync_stop_directory(dir)
    }
}

fn remove_checked(dir: &Directory<'_>, name: &str, object: SocketIdentity) -> Result<(), String> {
    let path = dir.path.join(name);
    dir.check()?;
    private_file::revalidate(&path, Some(object))?;
    #[cfg(test)]
    if name == "eon"
        && std::env::var_os("EON_TEST_STOP_FAIL_UNLINK_EON").as_deref()
            == Some(dir.path.as_os_str())
    {
        return Err("injected eon launcher unlink failure".into());
    }
    fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))
}

/// An inspection error fails the operation. Residue defers directory cleanup.
fn inspect(
    dir: &Directory<'_>,
    reservation: Option<SocketIdentity>,
    sockets: Sockets,
) -> Result<Result<Entries, String>, String> {
    let mut entries = Entries {
        launcher: None,
        identity: None,
        retained: Vec::new(),
    };
    let mut saw_reservation = false;
    let mut dds_socket = None;
    dir.check()?;
    for entry in fs::read_dir(dir.path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        let identity = socket_identity_from(&metadata);
        match name.to_str() {
            Some("identity")
                if private_file::owned(&metadata, Kind::File) && metadata.nlink() == 1 =>
            {
                entries.identity = Some(identity);
                continue;
            }
            Some("eon")
                if metadata.file_type().is_symlink() && metadata.uid() == effective_uid() =>
            {
                entries.launcher = Some(identity);
                continue;
            }
            Some("dds.sock") => {
                dds_socket = Some(path);
                continue;
            }
            Some(RESERVATION) if reservation == Some(identity) => {
                saw_reservation = true;
            }
            _ if is_archive(&name) && private_file::owned(&metadata, Kind::File) => {}
            _ if ENDPOINTS
                .iter()
                .position(|endpoint| name == *endpoint)
                .is_some_and(|i| {
                    sockets[i] == Some((identity.0, identity.1))
                        && private_file::owned(&metadata, Kind::Socket)
                }) => {}
            _ => {
                return Ok(Err(format!(
                    "retaining metadata: unsafe or active object or residue {}",
                    path.display()
                )));
            }
        }
        entries.retained.push((path, identity));
    }
    if let Some(path) = dds_socket {
        remove_stale_socket(&path, "Eon supervisor")
            .and_then(|()| private_file::revalidate(&path, None))
            .map_err(|_| {
                format!(
                    "retaining metadata: unsafe or active object {}",
                    path.display()
                )
            })?;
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
    // The CLI owns the flock. Only the short-lived guard serializes this write.
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(&path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return inspect(&dir, None, sockets)??.release(&dir);
        }
        Err(e) => return Err(format!("cannot open {}: {e}", path.display())),
    };
    let reserved = verify_file(&file, &path)?;
    let entries = inspect(&dir, Some(reserved), sockets)??;
    if entries.identity.is_none()
        || Identity::read(runtime)?.is_none()
        || confirmed(&file, &path, reserved)?
    {
        return Err(format!(
            "cannot confirm Stop reservation {}",
            path.display()
        ));
    }
    entries.revalidate(&dir)?;
    let written = file.write_at(&[1], 0).map_err(|e| e.to_string())?;
    let marked = (|| {
        let current = verify_file(&file, &path)?;
        dir.check()?;
        if written == 1
            && (current.0, current.1) == (reserved.0, reserved.1)
            && confirmed(&file, &path, current)?
        {
            Ok(())
        } else {
            Err(format!(
                "cannot confirm Stop reservation {}",
                path.display()
            ))
        }
    })();
    if marked.is_err() {
        // An unverified confirmation must not be used by the CLI.
        let _ = file.set_len(0);
    }
    marked
}

pub(super) enum Release {
    Released,
    Occupied(String),
}

enum Record {
    Absent,
    Held,
    Orphan(PrivateLock, SocketIdentity),
}

fn reservation(dir: &Directory<'_>) -> Result<Record, String> {
    let path = dir.path.join(RESERVATION);
    let lock = match PrivateLock::acquire(&path, Access::Write, false, Instant::now()) {
        Ok(lock) => lock,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Record::Absent),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Record::Held),
        Err(e) => return Err(format!("cannot validate {}: {e}", path.display())),
    };
    dir.check()?;
    let object = verify_file(&lock, &path)?;
    confirmed(&lock, &path, object)?;
    Ok(Record::Orphan(lock, object))
}

fn retire_orphan(dir: &Directory<'_>) -> Result<bool, String> {
    match reservation(dir)? {
        Record::Absent => Ok(true),
        Record::Held => Ok(false),
        Record::Orphan(_lock, object) => {
            remove_checked(dir, RESERVATION, object)?;
            Ok(true)
        }
    }
}

/// After taking a dead owner's lifecycle, even a directly selected lifetime
/// must let its Stop CLI inspect first. Retire the stale control endpoint under
/// the guard so a previously confirmed CLI cannot reserve the replacement.
pub(crate) fn prepare_reuse(runtime: &Path) -> Result<bool, String> {
    let Some(_guard) = guard(runtime)? else {
        return Ok(false);
    };
    let dir = Directory::open(runtime)?;
    if !retire_orphan(&dir)? {
        return Ok(false);
    }
    remove_stale_socket(&runtime.join("eon.sock"), "Eon supervisor")?;
    dir.check()?;
    Ok(true)
}

/// Under lifecycle ownership, release metadata and reclaim an orphaned reservation.
pub(super) fn cleanup(runtime: &Path) -> Result<Release, String> {
    let Some(_guard) = guard(runtime)? else {
        return Ok(Release::Occupied("Stop reservation guard is busy".into()));
    };
    let dir = Directory::open(runtime)?;
    let reservation = match reservation(&dir)? {
        Record::Held => return Ok(Release::Occupied("Stop CLI holds reservation".into())),
        Record::Absent => None,
        Record::Orphan(lock, object) => Some((lock, object)),
    };
    for endpoint in ENDPOINTS {
        let _ = remove_stale_socket(&runtime.join(endpoint), "Eon supervisor");
    }
    let reserved = reservation.as_ref().map(|(_, object)| *object);
    match inspect(&dir, reserved, [None, None])? {
        Err(reason) => Ok(Release::Occupied(reason)),
        Ok(entries) => {
            // Automatic cleanup must preserve evidence of a malformed identity.
            if entries.identity.is_some() {
                Identity::read(runtime)?.ok_or("generation identity disappeared during cleanup")?;
            }
            entries.release(&dir)?;
            if let Some((_lock, object)) = reservation {
                remove_checked(&dir, RESERVATION, object)?;
                sync_stop_directory(&dir)?;
            }
            if entries.retained.len() == usize::from(reserved.is_some()) {
                dir.check()?;
                fs::remove_dir(runtime).map_err(|e| e.to_string())?;
            }
            Ok(Release::Released)
        }
    }
}

#[cfg(test)]
mod tests;
