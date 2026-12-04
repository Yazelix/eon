//! The crate's sole unsafe module: parent-death `pre_exec`, Unix peer credentials, and
//! macOS `proc_pidinfo`.

use std::{
    io,
    os::fd::{AsFd, AsRawFd},
    process::Command,
};

/// What the kernel reports about a process that still has its PID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessInfo {
    /// Start identity in clock ticks since boot on Linux, or microseconds since the Unix epoch on macOS.
    pub start: u64,
    pub parent: u32,
    pub group: u32,
    /// Whether the process is stopped (`T`/`t` on Linux, `SSTOP` on macOS).
    pub stopped: bool,
    /// Whether the process has exited and awaits reaping (`Z`/`X` on Linux, `SZOMB` on macOS).
    pub ended: bool,
}

/// Has `command`'s process get SIGKILL when this process dies, however it dies, and refuse to
/// start if this process died before it could ask. Linux only: macOS has no parent-death
/// signal, so elsewhere this changes nothing. The signal follows the spawning thread, so callers
/// spawn from a thread that outlives the child.
pub fn die_with_parent(command: &mut Command) -> &mut Command {
    #[cfg(target_os = "linux")]
    {
        use rustix::process::{self, Signal};
        use std::os::unix::process::CommandExt;
        let parent = process::getpid();
        // SAFETY: the hook runs in the forked child before exec and makes only the prctl and
        // getppid system calls; errno converts to io::Error without allocating.
        unsafe {
            command.pre_exec(move || {
                process::set_parent_process_death_signal(Some(Signal::KILL))?;
                if process::getppid() != Some(parent) {
                    return Err(rustix::io::Errno::SRCH.into());
                }
                Ok(())
            });
        }
    }
    command
}

pub(crate) fn peer_pid_value(pid: libc::pid_t) -> io::Result<u32> {
    u32::try_from(pid)
        .ok()
        .filter(|&pid| pid != 0)
        .ok_or_else(|| io::Error::from_raw_os_error(libc::EPROTO))
}

/// The raw PID and effective UID of a Unix stream's peer. Preserves legal PID 0 on Linux.
#[cfg(target_os = "linux")]
pub fn peer_credentials(stream: impl AsFd) -> io::Result<(libc::pid_t, libc::uid_t)> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: credentials and length are valid writable storage and stream keeps the descriptor
    // open. libc preserves legal PID 0, which rustix 1.1.4 cannot represent (eon-ojwmi).
    if unsafe {
        libc::getsockopt(
            stream.as_fd().as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &raw mut length,
        )
    } == -1
    {
        return Err(io::Error::last_os_error());
    }
    if length as usize != std::mem::size_of::<libc::ucred>() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid peer credentials length",
        ));
    }
    Ok((credentials.pid, credentials.uid))
}

/// The effective UID of a Unix stream's peer.
#[cfg(target_os = "linux")]
pub fn peer_uid(stream: impl AsFd) -> io::Result<u32> {
    Ok(peer_credentials(stream)?.1)
}

/// The positive PID of a Unix stream's peer, rejecting non-positive PIDs with `EPROTO`.
#[cfg(target_os = "linux")]
pub fn peer_pid(stream: impl AsFd) -> io::Result<u32> {
    peer_pid_value(peer_credentials(stream)?.0)
}

#[cfg(target_os = "macos")]
fn raw_peer_pid(stream: impl AsFd) -> io::Result<libc::pid_t> {
    let mut pid: libc::pid_t = 0;
    let mut length = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: no supported safe API reads Darwin LOCAL_PEERPID; pid points to writable pid_t
    // storage of the declared length and stream keeps the descriptor open.
    if unsafe {
        libc::getsockopt(
            stream.as_fd().as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &raw mut length,
        )
    } == -1
    {
        return Err(io::Error::last_os_error());
    }
    if length as usize != std::mem::size_of::<libc::pid_t>() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid peer process ID length",
        ));
    }
    Ok(pid)
}

/// The effective UID of a Unix stream's peer.
#[cfg(target_os = "macos")]
pub fn peer_uid(stream: impl AsFd) -> io::Result<u32> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: std peer_cred is unstable and rustix has no getpeereid wrapper; the live stream
    // and writable UID/GID storage remain valid for this call.
    if unsafe { libc::getpeereid(stream.as_fd().as_raw_fd(), &raw mut uid, &raw mut gid) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(uid)
}

/// The positive PID of a Unix stream's peer, rejecting non-positive PIDs with `EPROTO`.
#[cfg(target_os = "macos")]
pub fn peer_pid(stream: impl AsFd) -> io::Result<u32> {
    peer_pid_value(raw_peer_pid(stream)?)
}

/// The raw PID and effective UID of a Unix stream's peer.
#[cfg(target_os = "macos")]
pub fn peer_credentials(stream: impl AsFd) -> io::Result<(libc::pid_t, libc::uid_t)> {
    Ok((raw_peer_pid(&stream)?, peer_uid(stream)?))
}

/// The kernel record of process `pid`, or `None` when no process has that PID.
#[cfg(target_os = "linux")]
pub fn process_info(pid: u32) -> io::Result<Option<ProcessInfo>> {
    process_stat(std::fs::File::open(format!("/proc/{pid}/stat")))
}

/// Reads an opened `/proc/<pid>/stat`. A process reaped after the open reads as `ESRCH` and, as
/// on macOS, returns `Ok(None)`.
#[cfg(target_os = "linux")]
pub(crate) fn process_stat(file: io::Result<std::fs::File>) -> io::Result<Option<ProcessInfo>> {
    let mut stat = Vec::new();
    match file.and_then(|mut file| io::Read::read_to_end(&mut file, &mut stat)) {
        Ok(_) => {}
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(libc::ESRCH) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    parse_linux_stat(&stat).map(Some)
}

/// Parses the bytes of a Linux `/proc/<pid>/stat` file.
pub fn parse_linux_stat(stat: &[u8]) -> io::Result<ProcessInfo> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid process stat");
    let end = stat
        .iter()
        .rposition(|&byte| byte == b')')
        .ok_or_else(invalid)?;
    let mut fields = std::str::from_utf8(&stat[end + 1..])
        .map_err(|_| invalid())?
        .split_whitespace();
    let state = fields.next().ok_or_else(invalid)?;
    let parent = fields
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(invalid)?;
    // Linux do_task_stat reports pgid = -1 while an exiting task is being reaped.
    let group = fields
        .next()
        .and_then(|value| value.parse::<libc::pid_t>().ok())
        .map(|value| u32::try_from(value).unwrap_or(0))
        .ok_or_else(invalid)?;
    let start = fields
        .nth(16)
        .and_then(|value| value.parse().ok())
        .ok_or_else(invalid)?;
    Ok(ProcessInfo {
        start,
        parent,
        group,
        stopped: matches!(state, "T" | "t"),
        ended: matches!(state, "Z" | "X"),
    })
}

/// The kernel record of process `pid`, or `None` when no process has that PID.
#[cfg(target_os = "macos")]
pub fn process_info(pid: u32) -> io::Result<Option<ProcessInfo>> {
    if pid == 0 {
        return Ok(None);
    }
    let Ok(pid_value) = libc::pid_t::try_from(pid) else {
        return Ok(None);
    };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // A nonzero argument makes libproc report zombies too, so their start identity is still checked.
    // SAFETY: no std/rustix libproc API exists; zero is valid for this integer record, and
    // proc_pidinfo writes at most size bytes into its live storage.
    let (read, info) = unsafe {
        let mut info = std::mem::zeroed::<libc::proc_bsdinfo>();
        let read = libc::proc_pidinfo(
            pid_value,
            libc::PROC_PIDTBSDINFO,
            1,
            (&raw mut info).cast(),
            size,
        );
        (read, info)
    };
    if read <= 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(None);
        }
        return Err(error);
    }
    if read != size || info.pbi_pid != pid || info.pbi_start_tvusec >= 1_000_000 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid process info",
        ));
    }
    let start = info
        .pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(info.pbi_start_tvusec))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid process start"))?;
    Ok(Some(ProcessInfo {
        start,
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        stopped: info.pbi_status == libc::SSTOP,
        ended: info.pbi_status == libc::SZOMB,
    }))
}
