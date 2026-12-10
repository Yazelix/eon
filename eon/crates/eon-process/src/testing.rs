//! Shared test-only Unix socket fixtures.
use rustix::io::{Errno, FdFlags, fcntl_setfd, ioctl_fionbio};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketType};
use std::{os::unix::net::*, path::Path};

/// Returns a Unix stream listener at `path` and the connected clients keeping its accept queue full.
pub fn busy_listener(path: &Path) -> (UnixListener, Vec<UnixStream>) {
    let address = SocketAddrUnix::new(path).unwrap();
    let listener = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    fcntl_setfd(&listener, FdFlags::CLOEXEC).unwrap();
    net::bind(&listener, &address).unwrap();
    net::listen(&listener, 1).unwrap(); // Darwin treats a backlog of zero as somaxconn.
    let mut queued = Vec::new();
    for _ in 0..16 {
        let client = net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
        fcntl_setfd(&client, FdFlags::CLOEXEC).unwrap();
        ioctl_fionbio(&client, true).unwrap();
        match net::connect(&client, &address) {
            Ok(()) => queued.push(UnixStream::from(client)),
            Err(Errno::AGAIN | Errno::CONNREFUSED) if !queued.is_empty() => {
                return (UnixListener::from(listener), queued);
            }
            Err(error) => panic!("cannot fill backlog after {}: {error}", queued.len()),
        }
    }
    panic!("backlog never filled after {} connections", queued.len());
}
