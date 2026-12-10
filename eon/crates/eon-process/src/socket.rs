//! Shared Unix-domain socket path limits, stale-socket cleanup, nonblocking connect, and `bound_io`.

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketType};
use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::{fs, path::Path};

/// The longest Unix socket path this platform binds: `sun_path` less its NUL.
pub const SOCKET_PATH_BYTES: usize =
    size_of::<libc::sockaddr_un>() - std::mem::offset_of!(libc::sockaddr_un, sun_path) - 1;

/// Whether a Unix socket can bind at `path`.
pub fn socket_path_fits(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    bytes.len() <= SOCKET_PATH_BYTES && !bytes.contains(&0)
}

/// Stable inode identity `(dev, ino, ctime, ctime_nsec)` for unheld dead sockets.
pub type SocketIdentity = (u64, u64, i64, i64);

/// Extracts the 4-tuple [`SocketIdentity`] from filesystem metadata.
pub fn socket_identity_from(m: &fs::Metadata) -> SocketIdentity {
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec())
}

/// Result of probing a Unix socket pathname with a datagram connect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamSocketProbe {
    Dead,
    Missing,
    LiveStream,
    LiveDatagram,
}

/// Probes `path` with a datagram connect so a live stream reports `EPROTOTYPE` before accept queues.
pub fn probe_stream_socket(path: &Path) -> io::Result<StreamSocketProbe> {
    match UnixDatagram::unbound().and_then(|s| s.connect(path)) {
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => Ok(StreamSocketProbe::Dead),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(StreamSocketProbe::Missing),
        Err(e) if e.raw_os_error() == Some(libc::EPROTOTYPE) => Ok(StreamSocketProbe::LiveStream),
        Ok(()) => Ok(StreamSocketProbe::LiveDatagram),
        Err(e) => Err(e),
    }
}

/// Why [`remove_stale_socket`] refused or failed to remove a socket pathname.
#[derive(Debug)]
pub enum StaleSocketError {
    NotOwnedSocket,
    LiveStream,
    LiveDatagram,
    Changed,
    Inspect(io::Error),
    Probe(io::Error),
    Remove(io::Error),
}

fn unlink_if(
    path: &Path,
    on_observed: impl FnOnce(),
    matches: impl FnOnce(&fs::Metadata) -> bool,
    unlink: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    on_observed();
    let Some(meta) = meta else { return Ok(true) };
    if !meta.file_type().is_socket() || !matches(&meta) {
        return Ok(false);
    }
    match unlink(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

/// Removes a dead Unix socket owned by `uid` (and `require_mode` if set), checking 4-tuple
/// [`SocketIdentity`] before unlink and tolerating `NotFound` at every step.
pub fn remove_stale_socket(
    path: &Path,
    uid: u32,
    require_mode: Option<u32>,
) -> Result<(), StaleSocketError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(StaleSocketError::Inspect(e)),
    };
    remove_stale_socket_observed(path, &meta, uid, require_mode)
}

/// Like [`remove_stale_socket`], carrying an already-observed `meta`'s [`SocketIdentity`].
pub fn remove_stale_socket_observed(
    path: &Path,
    meta: &fs::Metadata,
    uid: u32,
    require_mode: Option<u32>,
) -> Result<(), StaleSocketError> {
    remove_stale_socket_with(path, meta, uid, require_mode, || {}, |p| fs::remove_file(p))
}

pub(crate) fn remove_stale_socket_with(
    path: &Path,
    meta: &fs::Metadata,
    uid: u32,
    require_mode: Option<u32>,
    before_recheck: impl FnOnce(),
    unlink: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), StaleSocketError> {
    use StaleSocketError as E;
    if !meta.file_type().is_socket()
        || meta.uid() != uid
        || require_mode.is_some_and(|mode| meta.mode() & 0o7777 != mode)
    {
        return Err(E::NotOwnedSocket);
    }
    let expected = socket_identity_from(meta);
    match probe_stream_socket(path) {
        Ok(StreamSocketProbe::Dead) => {}
        Ok(StreamSocketProbe::Missing) => return Ok(()),
        Ok(StreamSocketProbe::LiveStream) => return Err(E::LiveStream),
        Ok(StreamSocketProbe::LiveDatagram) => return Err(E::LiveDatagram),
        Err(e) => return Err(E::Probe(e)),
    }
    before_recheck();
    match unlink_if(path, || {}, |m| socket_identity_from(m) == expected, unlink) {
        Ok(true) => Ok(()),
        Ok(false) => Err(E::Changed),
        Err(e) => Err(E::Remove(e)),
    }
}

/// Removes `path` while it is still a socket with `(dev, ino) == expected`, tolerating `NotFound`.
/// Clears `expected` once `path` is observed (or missing), before unlink, so a failed `unlink`
/// never retries after a listener fd has closed.
pub fn unlink_owned_socket(path: &Path, expected: &mut Option<(u64, u64)>) -> io::Result<bool> {
    unlink_owned_socket_with(path, expected, |p| fs::remove_file(p))
}

pub(crate) fn unlink_owned_socket_with(
    path: &Path,
    expected: &mut Option<(u64, u64)>,
    unlink: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<bool> {
    let Some(id) = *expected else { return Ok(true) };
    let same = |m: &fs::Metadata| (m.dev(), m.ino()) == id;
    unlink_if(path, || *expected = None, same, unlink)
}

/// A Unix stream socket with `CLOEXEC` (and `SO_NOSIGPIPE` on macOS), optionally nonblocking.
pub fn stream_socket(nonblocking: bool) -> io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    let socket = {
        let nb = if nonblocking {
            net::SocketFlags::NONBLOCK
        } else {
            net::SocketFlags::empty()
        };
        net::socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            net::SocketFlags::CLOEXEC | nb,
            None,
        )?
    };
    #[cfg(target_os = "macos")]
    let socket = {
        let socket = net::socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)?;
        net::sockopt::set_socket_nosigpipe(&socket, true)?;
        if nonblocking {
            rustix::io::ioctl_fionbio(&socket, true)?;
        }
        socket
    };
    Ok(socket)
}

/// Connects without blocking on a full accept queue: maps `EAGAIN`/`EWOULDBLOCK` to `TimedOut`
/// and restores blocking mode on success.
pub fn connect_unix_stream(path: &Path) -> io::Result<UnixStream> {
    let (addr, socket) = (SocketAddrUnix::new(path)?, stream_socket(true)?);
    // On EINTR or EINPROGRESS: no retry; other errnos pass through unchanged and drop socket.
    match net::connect(&socket, &addr) {
        Ok(()) => {}
        Err(e) if e == Errno::AGAIN || e == Errno::WOULDBLOCK => {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "socket accept queue full",
            ));
        }
        Err(e) => return Err(e.into()),
    }
    rustix::io::ioctl_fionbio(&socket, false)?;
    Ok(UnixStream::from(socket))
}

/// Accepts Darwin's post-peer-close `EINVAL` from socket timeout setup only on `POLLHUP`.
pub fn bound_io(stream: &UnixStream, set: io::Result<()>) -> io::Result<()> {
    let error = match set {
        Err(e) if e.raw_os_error() == Some(libc::EINVAL) => e,
        result => return result,
    };
    let mut ready = [PollFd::new(stream, PollFlags::IN)];
    loop {
        match poll(&mut ready, Some(&Timespec::default())) {
            Ok(_) if ready[0].revents().contains(PollFlags::HUP) => return Ok(()),
            Err(Errno::INTR) => {}
            _ => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{StaleSocketError as E, *};
    use rustix::fs::{OFlags, fcntl_getfl};
    use rustix::io::{FdFlags, fcntl_getfd};
    use std::io::{Read, Write};
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};
    use std::{path::PathBuf, time::Duration};

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp() -> Dir {
        use std::{os::unix::fs::DirBuilderExt, sync::atomic::*};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("ep-{:x}-{n:x}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&dir) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                res => break Dir(res.map(|()| dir).unwrap()),
            }
        }
    }

    #[test]
    fn socket_path_limit_connect_and_bound_io() {
        let root = tmp();
        let at = |n: usize| root.0.join("s".repeat(n - root.0.as_os_str().len() - 1));
        let (ok, over) = (at(SOCKET_PATH_BYTES), at(SOCKET_PATH_BYTES + 1));
        assert!(socket_path_fits(&ok) && !socket_path_fits(&over));
        let nul = std::ffi::OsStr::from_bytes(b"/tmp/a\0b");
        assert!(!socket_path_fits(Path::new(nul)));
        drop(UnixListener::bind(&ok).unwrap());
        assert!(UnixListener::bind(&over).is_err());
        let (live, busy) = (root.0.join("live.sock"), root.0.join("busy.sock"));
        let listener = UnixListener::bind(&live).unwrap();
        let s = connect_unix_stream(&live).unwrap();
        let _ = listener.accept().unwrap();
        assert!(fcntl_getfd(&s).unwrap().contains(FdFlags::CLOEXEC));
        #[cfg(target_os = "macos")]
        assert!(net::sockopt::socket_nosigpipe(&s).unwrap());
        assert!(!fcntl_getfl(&s).unwrap().contains(OFlags::NONBLOCK));
        let busy_guard = crate::testing::busy_listener(&busy);
        let (tx, rx) = std::sync::mpsc::channel();
        let w = std::thread::spawn(move || tx.send(connect_unix_stream(&busy)).ok());
        let got = rx.recv_timeout(Duration::from_secs(10));
        drop(busy_guard);
        w.join().unwrap();
        let want =
            [ErrorKind::TimedOut, ErrorKind::ConnectionRefused][cfg!(target_os = "macos") as usize];
        assert_eq!(got.expect("connect hung").unwrap_err().kind(), want);
        let einval = |s: &UnixStream| bound_io(s, Err(io::Error::from_raw_os_error(libc::EINVAL)));
        let (mut s, mut peer) = UnixStream::pair().unwrap();
        peer.write_all(b"reply").unwrap();
        let _keep = peer.try_clone().unwrap();
        peer.shutdown(std::net::Shutdown::Both).unwrap();
        drop(peer);
        einval(&s).unwrap();
        let to = bound_io(&s, Err(ErrorKind::TimedOut.into())).unwrap_err();
        assert_eq!(to.kind(), ErrorKind::TimedOut);
        let mut buf = [0; 5];
        s.read_exact(&mut buf).unwrap();
        assert_eq!((buf, s.read(&mut buf).unwrap()), (*b"reply", 0));
        let (s, mut peer) = UnixStream::pair().unwrap();
        assert_eq!(einval(&s).unwrap_err().raw_os_error(), Some(libc::EINVAL));
        peer.write_all(b"reply").unwrap();
        assert_eq!(einval(&s).unwrap_err().raw_os_error(), Some(libc::EINVAL));
    }

    #[test]
    fn stale_socket_cleanup_enforces_guards_and_tolerates_vanishing() {
        let (root, uid) = (tmp(), rustix::process::geteuid().as_raw());
        let path = root.0.join("s.sock");
        let stale = |m| remove_stale_socket(&path, uid, m);
        let del = || fs::remove_file(&path).unwrap();
        let vanish = |p: &Path| {
            fs::remove_file(p).unwrap();
            Err(ErrorKind::NotFound.into())
        };
        let dead = |mode: u32| {
            let _ = fs::remove_file(&path);
            drop(UnixListener::bind(&path).unwrap());
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            fs::symlink_metadata(&path).unwrap()
        };
        stale(Some(0o600)).unwrap();
        fs::write(&path, b"x").unwrap();
        assert!(matches!(stale(None), Err(E::NotOwnedSocket)));
        del();
        std::os::unix::fs::symlink(root.0.join("t"), &path).unwrap();
        assert!(matches!(stale(None), Err(E::NotOwnedSocket)));
        dead(0o644);
        assert!(matches!(stale(Some(0o600)), Err(E::NotOwnedSocket)));
        let wrong_uid = remove_stale_socket(&path, uid.wrapping_add(1), None);
        assert!(matches!(wrong_uid, Err(E::NotOwnedSocket)) && path.exists());
        stale(None).unwrap();
        assert!(!path.exists());
        let busy = crate::testing::busy_listener(&path);
        assert!(matches!(stale(None), Err(E::LiveStream)));
        drop(busy);
        del();
        let bound = stream_socket(false).unwrap();
        net::bind(&bound, &SocketAddrUnix::new(&path).unwrap()).unwrap();
        assert!(matches!(stale(None), Err(E::LiveStream)));
        drop(bound);
        del();
        let dgram = UnixDatagram::bind(&path).unwrap();
        assert!(matches!(stale(None), Err(E::LiveDatagram)));
        drop(dgram);
        let rm = |p: &Path| fs::remove_file(p);
        remove_stale_socket_with(&path, &dead(0o600), uid, Some(0o600), del, rm).unwrap();
        let m = dead(0o600);
        let mut repl = None;
        let swap = || {
            fs::rename(&path, root.0.join("old.sock")).unwrap();
            repl = Some(UnixListener::bind(&path).unwrap());
        };
        let res = remove_stale_socket_with(&path, &m, uid, Some(0o600), swap, rm);
        assert!(matches!(res, Err(E::Changed)) && connect_unix_stream(&path).is_ok());
        drop(repl);
        remove_stale_socket_with(&path, &dead(0o600), uid, Some(0o600), || {}, vanish).unwrap();
        let m = dead(0o600);
        let mut id = Some((m.dev(), m.ino()));
        assert!(unlink_owned_socket_with(&path, &mut id, vanish).unwrap() && id.is_none());
        assert!(unlink_owned_socket(&path, &mut Some((m.dev(), m.ino()))).unwrap());
        let held = UnixListener::bind(&path).unwrap();
        let m = fs::symlink_metadata(&path).unwrap();
        del();
        let repl = UnixListener::bind(&path).unwrap();
        let mut id = Some((m.dev(), m.ino()));
        assert!(!unlink_owned_socket(&path, &mut id).unwrap() && path.exists());
        drop((held, repl));
    }
}
