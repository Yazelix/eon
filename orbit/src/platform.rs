//! The host's one platform seam: every `libc` call, the descriptor flags,
//! process groups, signals, polling and socket options they take, and every
//! difference between Linux and macOS. Elsewhere `libc` supplies only errno
//! names for the errors the host builds and classifies.

use crate::{errno, pid::positive_pid};
use rustix::{fs::OFlags, io::FdFlags};
use std::{
    ffi::{OsString, c_int},
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd, RawFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    process::{Child, Command},
    sync::{
        OnceLock,
        atomic::{AtomicI32, Ordering},
    },
};

pub(crate) use libc::pid_t;
pub(crate) use libc::{O_CLOEXEC, O_NOFOLLOW, O_NONBLOCK, POLLERR, POLLHUP, POLLIN, POLLOUT};
pub(crate) use rustix::process::Signal;

/// This process's effective user ID.
pub(crate) fn effective_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// The device number in the same form as std's Unix MetadataExt.
pub(crate) fn stat_device(stat: &rustix::fs::Stat) -> u64 {
    #[cfg(target_os = "linux")]
    let device = stat.st_dev;
    #[cfg(target_os = "macos")]
    let device = stat.st_dev as u64;
    device
}

/// A pipe whose ends close on exec, nonblocking if asked.
pub(crate) fn pipe(nonblocking: bool) -> io::Result<(File, File)> {
    let (reader, writer) = io::pipe()?;
    let reader = File::from(OwnedFd::from(reader));
    let writer = File::from(OwnedFd::from(writer));
    if nonblocking {
        set_fd_flags(&reader, OFlags::NONBLOCK)?;
        set_fd_flags(&writer, OFlags::NONBLOCK)?;
    }
    Ok((reader, writer))
}

/// Writes one byte to `fd`; async-signal-safe, for a signal handler's wake.
fn wake(fd: RawFd) {
    // SAFETY: errno is this thread's live storage. write is async-signal-safe,
    // reads static storage and retains no pointer; invalid/full pipes only fail.
    unsafe {
        let location = errno_location();
        let saved = *location;
        libc::write(fd, b"x".as_ptr().cast(), 1);
        *location = saved;
    }
}

/// Reads the nonblocking `fd` until it is empty.
fn drain(fd: impl AsFd) {
    let fd = fd.as_fd();
    let mut drained = [0u8; 64];
    while matches!(rustix::io::read(fd, &mut drained), Ok(1..)) {}
}

/// The termination signal the host received, or 0.
static TERMINATION_SIGNAL: AtomicI32 = AtomicI32::new(0);
static SIGNAL_WRITE: AtomicI32 = AtomicI32::new(-1);
/// Both ends live for the process; only this module can access the writer.
static SIGNAL_PIPE: OnceLock<(File, File)> = OnceLock::new();

extern "C" fn note_termination(number: c_int) {
    TERMINATION_SIGNAL.store(number, Ordering::Relaxed);
    wake(SIGNAL_WRITE.load(Ordering::Relaxed));
}

pub(crate) fn termination_signal() -> c_int {
    TERMINATION_SIGNAL.load(Ordering::Relaxed)
}

pub(crate) fn clear_termination() {
    TERMINATION_SIGNAL.store(0, Ordering::Relaxed);
}

/// The permanent wake reader, absent before the handler is installed.
pub(crate) fn termination_reader() -> Option<BorrowedFd<'static>> {
    SIGNAL_PIPE.get().map(|(read, _)| read.as_fd())
}

/// Installs `handler` for each signal in `signals`; `handler` must be
/// `SIG_IGN`, `SIG_DFL`, or an async-signal-safe `extern "C" fn(c_int)`.
fn install_signals(signals: &[c_int], handler: libc::sighandler_t) -> io::Result<()> {
    for &sig in signals {
        // SAFETY: callers pass only SIG_IGN, SIG_DFL, or an async-signal-safe handler.
        if unsafe { libc::signal(sig, handler) } == libc::SIG_ERR {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Installs the audited handler with its own permanent nonblocking wake pipe.
pub(crate) fn on_termination() -> io::Result<()> {
    if SIGNAL_PIPE.get().is_none() {
        let _ = SIGNAL_PIPE.set(pipe(true)?);
    }
    let (reader, writer) = SIGNAL_PIPE.get().unwrap();
    drain(reader);
    SIGNAL_WRITE.store(writer.as_raw_fd(), Ordering::Relaxed);
    install_signals(
        &[libc::SIGINT, libc::SIGTERM, libc::SIGHUP],
        note_termination as *const () as libc::sighandler_t,
    )
}

fn errno_location() -> *mut c_int {
    // SAFETY: both accessors return this thread's live errno storage without
    // allocation or locking, including when called in a signal handler.
    unsafe {
        #[cfg(target_os = "linux")]
        {
            libc::__errno_location()
        }
        #[cfg(target_os = "macos")]
        {
            libc::__error()
        }
    }
}

/// Waits up to `timeout` milliseconds, or forever when it is -1, for one of
/// `fds`' events; returns each slot's ready events in order. An absent
/// descriptor is skipped, as poll skips a negative descriptor.
pub(crate) fn poll<'fd>(
    fds: impl IntoIterator<Item = (Option<BorrowedFd<'fd>>, i16)>,
    timeout: i32,
) -> io::Result<Vec<i16>> {
    use rustix::event::{PollFd, PollFlags, Timespec};
    let fds: Vec<_> = fds.into_iter().collect();
    let mut pollfds: Vec<_> = fds
        .iter()
        .filter_map(|&(fd, events)| {
            Some(PollFd::from_borrowed_fd(
                fd?,
                PollFlags::from_bits_retain(events as _),
            ))
        })
        .collect();
    let timeout = (timeout >= 0).then(|| Timespec {
        tv_sec: (timeout / 1000).into(),
        tv_nsec: ((timeout % 1000) * 1_000_000).into(),
    });
    rustix::event::poll(&mut pollfds, timeout.as_ref())?;
    let mut ready = pollfds.iter();
    Ok(fds
        .iter()
        .map(|(fd, _)| {
            if fd.is_some() {
                ready.next().unwrap().revents().bits() as _
            } else {
                0
            }
        })
        .collect())
}

/// Spawns while the worker's borrowed pipe ends remain owned by the caller.
pub(crate) fn spawn_worker(
    mut command: Command,
    reader: &File,
    writer: &File,
) -> io::Result<Child> {
    // SAFETY: the borrowed Files keep both descriptors live through spawn;
    // the owned Command cannot retain this hook afterwards. configure_worker
    // only runs async-signal-safe calls in the child, where 3/4 are reserved.
    unsafe {
        let reader = BorrowedFd::borrow_raw(reader.as_raw_fd());
        let writer = BorrowedFd::borrow_raw(writer.as_raw_fd());
        command.pre_exec(move || configure_worker(reader, writer));
    }
    command.spawn()
}

/// Spawns the PTY child with its already-owned stdin as controlling terminal.
pub(crate) fn spawn_child(command: Command, parent: pid_t) -> io::Result<Child> {
    spawn_child_with(command, parent, None)
}

pub(crate) fn spawn_job_parent(command: Command, parent: pid_t) -> io::Result<(Child, u32)> {
    let (mut reader, writer) = pipe(false)?;
    let mut child = spawn_child_with(command, parent, Some(&writer))?;
    drop(writer);
    let mut bytes = [0u8; 4];
    let code = match reader
        .read_exact(&mut bytes)
        .map(|()| i32::from_ne_bytes(bytes))
    {
        Ok(pid) if pid > 0 => return Ok((child, pid as u32)),
        Ok(neg) if neg < 0 => -neg,
        _ => {
            let _ = child.kill();
            libc::EIO
        }
    };
    let _ = child.wait();
    Err(errno(code))
}

fn spawn_child_with(mut command: Command, parent: pid_t, sync: Option<&File>) -> io::Result<Child> {
    // SAFETY: the production Command owns PTY stdin (and optional sync pipe) through spawn and
    // exec; configure_child runs only async-signal-safe calls, and this owned Command is dropped
    // after spawn, so its hook cannot be reused.
    unsafe {
        let sync = sync.map(|file| BorrowedFd::borrow_raw(file.as_raw_fd()));
        command.pre_exec(move || {
            configure_child(parent, BorrowedFd::borrow_raw(libc::STDIN_FILENO), sync)
        });
    }
    command.spawn()
}

fn dup2_fd(from: RawFd, to: RawFd) -> io::Result<()> {
    // SAFETY: called only in a freshly forked child for reserved descriptors >= 3; dup2 is
    // async-signal-safe and clears CLOEXEC on `to`.
    if unsafe { libc::dup2(from, to) == -1 } {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Moves the fact pipe's reader to descriptor 3 and the decision pipe's
/// writer to 4 in the Bend worker. Only async-signal-safe calls run.
fn configure_worker(reader: BorrowedFd<'_>, writer: BorrowedFd<'_>) -> io::Result<()> {
    // On Linux the worker dies with the host; elsewhere it exits when the
    // host's end of its fact pipe closes.
    #[cfg(target_os = "linux")]
    rustix::process::set_parent_process_death_signal(Some(Signal::KILL))?;
    // Move both ends above 4 first; keep both attempts and the old error order.
    // Copies close on exec/child exit, including after a failed setup.
    let reader = rustix::io::fcntl_dupfd_cloexec(reader, 10).map(IntoRawFd::into_raw_fd);
    let writer = rustix::io::fcntl_dupfd_cloexec(writer, 10).map(IntoRawFd::into_raw_fd);
    let writer = writer?;
    let reader = reader?;
    dup2_fd(reader, 3)?;
    dup2_fd(writer, 4)
}

/// A PTY of this size: its nonblocking master and its blocking slave, both
/// closed on exec.
pub(crate) fn open_pty(cols: u16, rows: u16) -> io::Result<(File, File)> {
    use rustix::{
        fs::Mode,
        pty::{self, OpenptFlags},
    };
    // openpt rewrites Linux ENOSPC to EAGAIN; glibc's getpt does not.
    #[cfg(target_os = "linux")]
    let master = rustix::fs::open(c"/dev/ptmx", OFlags::RDWR, Mode::empty())?;
    #[cfg(target_os = "macos")]
    let master = pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    pty::grantpt(&master)?;
    pty::unlockpt(&master)?;
    let open_slave = || {
        // On Darwin, pinned rustix reports a ptsname_r failure as OS error -1
        // rather than errno. Keep safe ownership and fail startup in that case.
        let name = pty::ptsname(&master, Vec::new())?;
        rustix::fs::open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty())
    };
    #[cfg(target_os = "linux")]
    let slave = pty::ioctl_tiocgptpeer(&master, OpenptFlags::RDWR | OpenptFlags::NOCTTY)
        .or_else(|_| open_slave())?;
    #[cfg(target_os = "macos")]
    let slave = open_slave()?;
    finish_pty(master, slave, cols, rows)
}

/// Sizes a new PTY, then sets its master nonblocking and both ends close-on-exec.
fn finish_pty(master: OwnedFd, slave: OwnedFd, cols: u16, rows: u16) -> io::Result<(File, File)> {
    set_window_size(&slave, cols, rows, 0, 0)?;
    set_fd_flags(&master, OFlags::NONBLOCK)?;
    set_fd_flags(&slave, OFlags::empty())?;
    Ok((File::from(master), File::from(slave)))
}

fn set_fd_flags(fd: impl AsFd, status: OFlags) -> io::Result<()> {
    let fd = fd.as_fd();
    let old_status = rustix::fs::fcntl_getfl(fd)?;
    rustix::fs::fcntl_setfl(fd, old_status | status)?;
    let old_descriptor = rustix::io::fcntl_getfd(fd)?;
    rustix::io::fcntl_setfd(fd, old_descriptor | FdFlags::CLOEXEC)?;
    Ok(())
}

/// Tells the PTY master's terminal its size in cells and pixels.
pub(crate) fn set_window_size(
    master: impl AsFd,
    cols: u16,
    rows: u16,
    width: u16,
    height: u16,
) -> io::Result<()> {
    let winsize = rustix::termios::Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: width,
        ws_ypixel: height,
    };
    rustix::termios::tcsetwinsize(master, winsize).map_err(Into::into)
}

/// The PTY master's foreground process group, if it has one.
#[cfg(target_os = "linux")]
pub(crate) fn foreground_group(master: impl AsFd) -> Option<pid_t> {
    rustix::termios::tcgetpgrp(master)
        .ok()
        .map(|group| group.as_raw_pid())
}

/// The PTY master's foreground process group, if it has one.
#[cfg(target_os = "macos")]
pub(crate) fn foreground_group(master: impl AsFd) -> Option<pid_t> {
    // SAFETY: the borrowed descriptor stays live, and libc preserves a zero PID.
    // Keep this until eon-ojwmi: rustix 1.1.4 makes zero an invalid NonZero PID.
    let group = unsafe { libc::tcgetpgrp(master.as_fd().as_raw_fd()) };
    (group > 0).then_some(group)
}

/// The most processes the background count walks below the child.
const BACKGROUND_WALK: usize = 512;

/// The terminal's background processes (ORB-C15): processes below `child`
/// that descend, by parent process, from a member of the `foreground` group,
/// are outside it, are neither stopped nor zombies, and started at least 1 s
/// ago. A walk that reaches 512 processes or counts 255 reports 255.
pub(crate) fn background_processes(
    child: pid_t,
    foreground: Option<pid_t>,
) -> (u8, orbit_protocol::management::ProgramProcesses) {
    use orbit_protocol::management::{
        MAX_BACKGROUND_IDENTITIES, ProcessIdentity, ProgramProcesses,
    };
    let mut census = ProgramProcesses::default();
    let (Some(foreground), Some(clock)) = (foreground, Clock::now()) else {
        return (0, census);
    };
    let Some(root) = process(child, &clock) else {
        return (0, census);
    };
    census.complete = true;
    census.foreground = process(foreground, &clock).and_then(|leader| {
        (leader.group == foreground && leader.start != 0).then_some(ProcessIdentity {
            pid: foreground.try_into().ok()?,
            start: leader.start,
        })
    });
    // Each pending process and whether its children descend from a member.
    let mut pending = vec![(child, root.group == foreground)];
    let (mut walked, mut count) = (0, 0u8);
    while let Some((parent, below)) = pending.pop() {
        for pid in children(parent, BACKGROUND_WALK - walked) {
            walked += 1;
            if walked == BACKGROUND_WALK {
                census.complete = false;
                return (u8::MAX, census);
            }
            // A process that exited, or whose pid was reused, is skipped.
            let Some(process) = process(pid, &clock).filter(|process| process.parent == parent)
            else {
                continue;
            };
            let member = process.group == foreground;
            if below && !member && process.running && process.settled {
                count += 1;
                if census.background.len() < MAX_BACKGROUND_IDENTITIES
                    && process.start != 0
                    && !census
                        .background
                        .iter()
                        .any(|identity| identity.pid == pid as u32)
                {
                    census.background.push(ProcessIdentity {
                        pid: pid as u32,
                        start: process.start,
                    });
                } else {
                    census.complete = false;
                }
                if count == u8::MAX {
                    census.complete = false;
                    return (count, census);
                }
            }
            pending.push((pid, below || member));
        }
    }
    (count, census)
}

/// One process as the background count reads it.
struct Process {
    start: u64,
    parent: pid_t,
    group: pid_t,
    /// Neither stopped nor a zombie.
    running: bool,
    /// Started at least 1 s before the count.
    settled: bool,
}

/// Boot ticks on Linux or epoch microseconds on macOS, matching `ProcessInfo::start`.
struct Clock {
    now: u64,
    second: u64,
}

#[cfg(target_os = "linux")]
impl Clock {
    fn now() -> Option<Self> {
        let second = rustix::param::clock_ticks_per_second();
        let time = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
        let now = u64::try_from(time.tv_sec).ok()? * second
            + u64::try_from(time.tv_nsec).ok()? * second / 1_000_000_000;
        Some(Self { now, second })
    }
}

/// At most `limit` children of `pid`, from every thread's list.
#[cfg(target_os = "linux")]
fn children(pid: pid_t, limit: usize) -> Vec<pid_t> {
    let mut found = Vec::new();
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return found;
    };
    for task in tasks.flatten() {
        let Ok(children) = std::fs::read_to_string(task.path().join("children")) else {
            continue;
        };
        for child in children.split_whitespace() {
            if found.len() == limit {
                return found;
            }
            found.extend(child.parse::<pid_t>().ok());
        }
    }
    found
}

#[cfg(target_os = "macos")]
impl Clock {
    fn now() -> Option<Self> {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        Some(Self {
            now: u64::try_from(since.as_micros()).ok()?,
            second: 1_000_000,
        })
    }
}

/// At most `limit` children of `pid`.
#[cfg(target_os = "macos")]
fn children(pid: pid_t, limit: usize) -> Vec<pid_t> {
    let mut pids = vec![0 as pid_t; limit];
    let size = std::mem::size_of_val(pids.as_slice()) as libc::c_int;
    // SAFETY: proc_listchildpids fills at most `size` bytes of the owned
    // buffer and returns how many pids it wrote.
    let found = unsafe { libc::proc_listchildpids(pid, pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(found).unwrap_or(0));
    pids
}

fn process(pid: pid_t, clock: &Clock) -> Option<Process> {
    let info = eon_process::process_info(u32::try_from(pid).ok()?).ok()??;
    Some(Process {
        start: info.start,
        parent: info.parent.try_into().ok()?,
        group: info.group.try_into().ok()?,
        running: !info.stopped && !info.ended,
        settled: info.start.saturating_add(clock.second) <= clock.now,
    })
}

/// Fails unless `parent` still parents this process, then makes it a session
/// leader with stdin as controlling terminal. Only async-signal-safe calls run.
fn configure_child(
    parent: pid_t,
    stdin: BorrowedFd<'_>,
    sync: Option<BorrowedFd<'_>>,
) -> io::Result<()> {
    // On Linux the child hears SIGHUP if the host dies; elsewhere the closed
    // PTY master hangs it up.
    #[cfg(target_os = "linux")]
    rustix::process::set_parent_process_death_signal(Some(Signal::HUP))?;
    if rustix::process::getppid().map_or(0, |pid| pid.as_raw_pid()) != parent {
        return Err(errno(libc::ESRCH));
    }
    if let Some(sync) = sync {
        let copy = rustix::io::fcntl_dupfd_cloexec(sync, 10)?.into_raw_fd();
        dup2_fd(copy, 3)?;
    }
    rustix::process::setsid()?;
    rustix::process::ioctl_tiocsctty(stdin)?;
    Ok(())
}

const JOB_RETIRED: i32 = i32::MIN;
static JOB_CHILD: AtomicI32 = AtomicI32::new(0);
const JOB_STOPS: [c_int; 3] = [libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU];
const JOB_FWDS: [c_int; 3] = [libc::SIGHUP, libc::SIGTERM, libc::SIGUSR1];

extern "C" fn forward_signal(sig: c_int) {
    let out = match sig {
        libc::SIGUSR1 => libc::SIGKILL,
        libc::SIGTERM => libc::SIGTERM,
        _ => libc::SIGHUP,
    };
    let pid = JOB_CHILD.load(Ordering::Acquire);
    if pid > 0 {
        // SAFETY: errno_location is this thread's live storage; kill is async-signal-safe.
        unsafe {
            let location = errno_location();
            let saved = *location;
            libc::kill(-pid, out);
            *location = saved;
        }
    } else if pid != JOB_RETIRED && pid != -libc::SIGKILL {
        JOB_CHILD.store(-out, Ordering::Release);
    }
}

fn take_sync_pipe() -> io::Result<File> {
    use io::ErrorKind::InvalidInput;
    use rustix::fs::{FileType, fcntl_getfl, fstat};
    // SAFETY: validates descriptor 3 is an open writable FIFO before taking ownership.
    unsafe {
        let fd = BorrowedFd::borrow_raw(3);
        let ok = fstat(fd).is_ok_and(|s| FileType::from_raw_mode(s.st_mode) == FileType::Fifo)
            && fcntl_getfl(fd).is_ok_and(|f| (f & OFlags::ACCMODE) == OFlags::WRONLY);
        if !ok {
            return Err(io::Error::new(InvalidInput, "invalid fd 3 sync pipe"));
        }
        rustix::io::fcntl_setfd(fd, FdFlags::CLOEXEC)?;
        Ok(File::from(OwnedFd::from_raw_fd(3)))
    }
}

fn should_resume_stop(sig: Option<c_int>) -> bool {
    sig.is_some_and(|s| JOB_STOPS.contains(&s))
}

fn retire_and_reap(target: &AtomicI32, mut reap: impl FnMut() -> Result<(), rustix::io::Errno>) {
    target.store(JOB_RETIRED, Ordering::SeqCst);
    while matches!(reap(), Err(rustix::io::Errno::INTR)) {}
}

fn disable_core_dumps() {
    use rustix::process::{self, Resource, Rlimit};
    let zero = Rlimit {
        current: Some(0),
        maximum: Some(0),
    };
    let _ = process::setrlimit(Resource::Core, zero);
    #[cfg(target_os = "linux")]
    let _ = process::set_dumpable_behavior(process::DumpableBehavior::NotDumpable);
}

/// Session-leader job-control parent for `--resume-stops` (ORB-C12).
pub(crate) fn run_job_parent(arguments: &[OsString]) -> io::Result<u32> {
    use rustix::process::{self, WaitId, WaitIdOptions as Wio, WaitOptions};
    let (program, args) = match arguments {
        [sep, program, args @ ..] if sep == "--" => (program, args),
        _ => return Err(errno(libc::EINVAL)),
    };
    let mut sync = take_sync_pipe()?;
    JOB_CHILD.store(0, Ordering::Release);
    install_signals(&JOB_STOPS, libc::SIG_IGN)?;
    install_signals(&JOB_FWDS, forward_signal as *const () as libc::sighandler_t)?;
    let mut command = Command::new(program);
    command.args(args).process_group(0);
    // SAFETY: only async-signal-safe calls run in the forked command before exec;
    // this owned Command is dropped after spawn.
    unsafe {
        command.pre_exec(|| {
            let stdin = BorrowedFd::borrow_raw(libc::STDIN_FILENO);
            rustix::termios::tcsetpgrp(stdin, process::getpid())?;
            install_signals(&JOB_STOPS, libc::SIG_DFL)?;
            install_signals(&JOB_FWDS, libc::SIG_DFL)
        });
    }
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = sync.write_all(&(-error.raw_os_error().unwrap_or(libc::EIO)).to_ne_bytes());
            return Ok(1);
        }
    };
    let pid = positive_pid(child.id() as pid_t).ok_or_else(|| errno(libc::EIO))?;
    let pending = JOB_CHILD.swap(pid.as_raw_pid(), Ordering::AcqRel);
    if pending < 0
        && pending != JOB_RETIRED
        && let Some(sig) = Signal::from_named_raw(-pending)
    {
        let _ = process::kill_process_group(pid, sig);
    }
    let _ = sync.write_all(&pid.as_raw_pid().to_ne_bytes());
    drop(sync);
    loop {
        match process::waitid(WaitId::Pid(pid), Wio::EXITED | Wio::STOPPED | Wio::NOWAIT) {
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
            Ok(Some(status)) if status.stopped() => {
                let _ = process::waitid(WaitId::Pid(pid), Wio::STOPPED | Wio::NOHANG);
                if should_resume_stop(status.stopping_signal()) {
                    let _ = rustix::termios::tcsetpgrp(io::stdin(), pid);
                    let _ = process::kill_process_group(pid, Signal::CONT);
                }
            }
            Ok(Some(status)) => {
                retire_and_reap(&JOB_CHILD, || {
                    process::waitpid(Some(pid), WaitOptions::empty()).map(|_| ())
                });
                if let Some(code) = status.exit_status() {
                    return Ok(code as u32);
                }
                if let Some(sig) = status.terminating_signal() {
                    disable_core_dumps();
                    // SAFETY: default disposition + raise propagates ProcessOutcome::Signal.
                    unsafe {
                        libc::signal(sig, libc::SIG_DFL);
                        libc::raise(sig);
                    }
                }
                return Ok(1);
            }
            Ok(None) => return Ok(1),
        }
    }
}

/// Signals the initial child group, with a PID retry before setsid or when
/// Darwin refuses the zombie job parent's group.
pub(crate) fn signal_initial_child(pid: pid_t, sig: Signal, job_parent: bool) -> io::Result<()> {
    use rustix::{io::Errno, process};
    let raw = positive_pid(pid).ok_or_else(|| errno(libc::EINVAL))?;
    match process::kill_process_group(raw, sig) {
        Ok(()) => Ok(()),
        Err(Errno::SRCH) => signal_process(pid, sig),
        Err(Errno::PERM) if job_parent => signal_process(pid, sig),
        Err(error) => Err(error.into()),
    }
}

fn signal_process(pid: pid_t, sig: Signal) -> io::Result<()> {
    signal_group_with(pid, sig, rustix::process::kill_process)
}

/// Signals a process group; an already-gone group is benign.
pub(crate) fn signal_group(group: pid_t, signal: Signal) -> io::Result<()> {
    signal_group_with(group, signal, rustix::process::kill_process_group)
}

pub(crate) fn signal_group_with(
    group: pid_t,
    signal: Signal,
    kill: impl FnOnce(rustix::process::Pid, Signal) -> Result<(), rustix::io::Errno>,
) -> io::Result<()> {
    let group = positive_pid(group).ok_or_else(|| errno(libc::EINVAL))?;
    match kill(group, signal) {
        Ok(()) | Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// A zero-length send, which fails only once the peer can no longer read.
/// It never raises SIGPIPE on Linux.
pub(crate) fn send_nothing(stream: &UnixStream) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let flags = rustix::net::SendFlags::NOSIGNAL;
    #[cfg(not(target_os = "linux"))]
    let flags = rustix::net::SendFlags::empty();
    rustix::net::send(stream, &[], flags)?;
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn send_bench_trace(
    mut send: impl FnMut() -> io::Result<usize>,
    timeout: std::time::Duration,
    drop_mode: &std::sync::atomic::AtomicBool,
) -> io::Result<usize> {
    use std::{
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };
    let start = Instant::now();
    loop {
        let error = match send() {
            Ok(sent) => return Ok(sent),
            Err(error) => error,
        };
        let interrupted = error.kind() == io::ErrorKind::Interrupted;
        if !interrupted
            && error.kind() != io::ErrorKind::WouldBlock
            && error.raw_os_error() != Some(libc::ENOBUFS)
        {
            return Err(error);
        }
        if drop_mode.load(Ordering::Relaxed) {
            return Err(error);
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            drop_mode.store(true, Ordering::Relaxed);
            return Err(io::ErrorKind::TimedOut.into());
        }
        if !interrupted {
            // Darwin's writable sender can still have a full datagram receiver.
            std::thread::sleep(Duration::from_millis(1).min(remaining));
        }
    }
}

/// Shrinks the socket's send buffer, so a test can fill it.
#[cfg(test)]
pub(crate) fn set_send_buffer(stream: &UnixStream, size: usize) -> io::Result<()> {
    rustix::net::sockopt::set_socket_send_buffer_size(stream, size).map_err(Into::into)
}

/// The effective user ID of the socket's peer.
pub(crate) fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    eon_process::peer_uid(stream)
}

/// The process ID of the socket's peer, as the kernel recorded it when the
/// peer connected (ORB-C3).
pub(crate) fn peer_pid(stream: &UnixStream) -> io::Result<u32> {
    eon_process::peer_pid(stream)
}

/// The kernel's start time of process `pid` (ticks since boot on Linux,
/// microseconds on macOS).
pub(crate) fn process_start_identity(pid: u32) -> io::Result<u64> {
    eon_process::process_info(pid)?
        .map(|info| info.start)
        .filter(|&start| start != 0)
        .ok_or_else(|| errno(libc::EPROTO))
}

#[cfg(test)]
mod descriptor_tests {
    use super::*;
    use std::io::{Read, Write};

    fn observe_errno(operation: impl FnOnce()) -> c_int {
        // SAFETY: the pointer is this thread's errno. The supplied operation
        // only invokes our non-panicking handler; restore errno before returning.
        unsafe {
            let location = errno_location();
            let saved = *location;
            *location = libc::EDOM;
            operation();
            let observed = *location;
            *location = saved;
            observed
        }
    }

    #[test]
    fn termination_installer_owns_and_reuses_a_nonblocking_pipe() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        // eon-test runs this signal-disposition test in its own nextest process.
        on_termination().unwrap();
        let (reader, writer) = SIGNAL_PIPE.get().unwrap();
        let descriptors = (reader.as_raw_fd(), writer.as_raw_fd());
        for fd in [reader, writer] {
            assert!(
                rustix::fs::fcntl_getfl(fd)
                    .unwrap()
                    .contains(OFlags::NONBLOCK)
            );
            assert!(
                rustix::io::fcntl_getfd(fd)
                    .unwrap()
                    .contains(FdFlags::CLOEXEC)
            );
        }
        let saved_signal = TERMINATION_SIGNAL.swap(0, Ordering::Relaxed);
        note_termination(libc::SIGTERM);
        let signal = termination_signal();
        let ready = poll([(termination_reader(), POLLIN)], 0).unwrap();
        on_termination().unwrap();
        let drained = poll([(termination_reader(), POLLIN)], 0).unwrap();
        let installed = SIGNAL_WRITE.load(Ordering::Relaxed);
        note_termination(libc::SIGINT);
        let mut byte = [0];
        let read = rustix::io::read(termination_reader().unwrap(), &mut byte);
        TERMINATION_SIGNAL.store(saved_signal, Ordering::Relaxed);
        assert_eq!(signal, libc::SIGTERM);
        assert_eq!(ready, [POLLIN]);
        assert_eq!(drained, [0]);
        assert_eq!(installed, descriptors.1);
        let (reader, writer) = SIGNAL_PIPE.get().unwrap();
        assert_eq!((reader.as_raw_fd(), writer.as_raw_fd()), descriptors);
        assert_eq!(read.unwrap(), 1);
        assert_eq!(&byte, b"x");
    }

    #[test]
    fn termination_wake_preserves_errno_even_when_the_pipe_is_full() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        // eon-test also isolates each nextest test in its own process.
        let (mut reader, writer) = pipe(true).unwrap();
        let bytes = [0];
        loop {
            match rustix::io::write(&writer, &bytes) {
                Ok(_) => {}
                Err(rustix::io::Errno::AGAIN) => break,
                result => panic!("fill wake pipe: {result:?}"),
            }
        }
        let saved_write = SIGNAL_WRITE.swap(writer.as_raw_fd(), Ordering::Relaxed);
        let saved_signal = TERMINATION_SIGNAL.swap(0, Ordering::Relaxed);
        let full_errno = observe_errno(|| note_termination(libc::SIGTERM));
        let full_signal = termination_signal();
        drain(&reader);
        let ready_errno = observe_errno(|| note_termination(libc::SIGINT));
        let ready_signal = termination_signal();
        SIGNAL_WRITE.store(saved_write, Ordering::Relaxed);
        TERMINATION_SIGNAL.store(saved_signal, Ordering::Relaxed);
        assert_eq!(full_errno, libc::EDOM);
        assert_eq!(full_signal, libc::SIGTERM);
        assert_eq!(ready_errno, libc::EDOM);
        assert_eq!(ready_signal, libc::SIGINT);
        let mut byte = [0];
        reader.read_exact(&mut byte).unwrap();
        assert_eq!(&byte, b"x");
    }

    #[test]
    fn a_fresh_pty_has_no_foreground_group() {
        let (master, slave) = open_pty(80, 24).unwrap();
        assert_eq!(foreground_group(&master), None);
        for (fd, nonblocking) in [(&master, true), (&slave, false)] {
            assert!(
                rustix::io::fcntl_getfd(fd)
                    .unwrap()
                    .contains(FdFlags::CLOEXEC)
            );
            assert_eq!(
                rustix::fs::fcntl_getfl(fd)
                    .unwrap()
                    .contains(OFlags::NONBLOCK),
                nonblocking
            );
        }
        let size = rustix::termios::tcgetwinsize(&slave).unwrap();
        assert_eq!(
            (size.ws_col, size.ws_row, size.ws_xpixel, size.ws_ypixel),
            (80, 24, 0, 0)
        );
        let settings = rustix::termios::tcgetattr(&slave).unwrap();
        assert!(
            settings
                .local_modes
                .contains(rustix::termios::LocalModes::ICANON | rustix::termios::LocalModes::ECHO)
        );
    }

    /// A child must not start at a size the terminal does not have.
    #[test]
    fn a_pty_that_cannot_be_sized_fails() {
        let null = || OwnedFd::from(File::open("/dev/null").unwrap());
        assert!(finish_pty(null(), null(), 80, 24).is_err());
    }

    #[test]
    fn signals_validate_ids_and_fall_back_to_the_direct_child() {
        use rustix::process::{WaitId, WaitIdOptions as Wio, waitid};
        use std::{os::unix::process::ExitStatusExt, process::Command};

        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        for pid in [0, -1, i32::MIN] {
            assert!(positive_pid(pid).is_none());
            for result in [
                signal_initial_child(pid, Signal::CONT, false),
                signal_group(pid, Signal::CONT),
                signal_process(pid, Signal::CONT),
            ] {
                assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::EINVAL));
            }
        }
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let result = signal_initial_child(child.id().try_into().unwrap(), Signal::KILL, false);
        if result.is_err() {
            child.kill().unwrap();
        }
        let status = child.wait().unwrap();
        result.unwrap();
        assert_eq!(status.signal(), Some(libc::SIGKILL));

        let mut child = Command::new("true").process_group(0).spawn().unwrap();
        let pid = positive_pid(child.id().try_into().unwrap()).unwrap();
        let exited = loop {
            match waitid(WaitId::Pid(pid), Wio::EXITED | Wio::NOWAIT) {
                Err(rustix::io::Errno::INTR) => continue,
                result => break result,
            }
        };
        let plain_cont = signal_initial_child(pid.as_raw_pid(), Signal::CONT, false);
        let signals = [Signal::HUP, Signal::USR1, Signal::CONT]
            .map(|sig| signal_initial_child(pid.as_raw_pid(), sig, true));
        assert!(child.wait().unwrap().success());
        assert!(exited.unwrap().unwrap().exited());
        if cfg!(target_os = "macos") {
            assert_eq!(plain_cont.unwrap_err().raw_os_error(), Some(libc::EPERM));
        } else {
            plain_cont.unwrap();
        }
        signals.into_iter().for_each(Result::unwrap);
    }

    #[test]
    fn polling_skips_slots_and_drain_reads_until_empty() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let (mut reader, mut writer) = pipe(true).unwrap();
        let slots = [
            (None, POLLIN),
            (Some(reader.as_fd()), POLLIN),
            (None, POLLOUT),
        ];
        assert_eq!(poll(slots, 0).unwrap(), [0, 0, 0]);
        writer.write_all(&[b'x'; 200]).unwrap();
        assert_eq!(poll(slots, 0).unwrap(), [0, POLLIN, 0]);
        drain(&reader);
        assert_eq!(poll(slots, 0).unwrap(), [0, 0, 0]);
        assert_eq!(
            reader.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(writer);
        drain(&reader);
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn pipes_keep_descriptor_flags_and_deliver_eof() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        for nonblocking in [false, true] {
            let (mut reader, mut writer) = pipe(nonblocking).unwrap();
            for end in [&reader, &writer] {
                assert!(
                    rustix::io::fcntl_getfd(end)
                        .unwrap()
                        .contains(FdFlags::CLOEXEC)
                );
                assert_eq!(
                    rustix::fs::fcntl_getfl(end)
                        .unwrap()
                        .contains(OFlags::NONBLOCK),
                    nonblocking
                );
            }
            set_fd_flags(&reader, OFlags::empty()).unwrap();
            if nonblocking {
                assert_eq!(
                    reader.read(&mut [0]).unwrap_err().kind(),
                    io::ErrorKind::WouldBlock
                );
            }
            writer.write_all(b"pipe").unwrap();
            let mut bytes = [0; 4];
            reader.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"pipe");
            set_fd_flags(&reader, OFlags::NONBLOCK).unwrap();
            drop(writer);
            assert_eq!(reader.read(&mut bytes).unwrap(), 0);
        }
    }
}

#[cfg(test)]
mod bench_trace_tests {
    use super::{
        AtomicI32, JOB_RETIRED, OsString, disable_core_dumps, retire_and_reap, run_job_parent,
        send_bench_trace, should_resume_stop,
    };
    use std::{
        io,
        os::unix::net::UnixDatagram,
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::Duration,
    };

    fn full_queue() -> (UnixDatagram, UnixDatagram, u64) {
        let (sender, receiver) = UnixDatagram::pair().unwrap();
        sender.set_nonblocking(true).unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        for sequence in 0u64..100_000 {
            match sender.send(&sequence.to_le_bytes()) {
                Ok(8) => (),
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.raw_os_error() == Some(libc::ENOBUFS) =>
                {
                    return (sender, receiver, sequence);
                }
                result => panic!("cannot fill trace queue: {result:?}"),
            }
        }
        panic!("trace queue did not fill");
    }

    #[test]
    fn bench_trace_retries_a_full_queue_until_it_drains() {
        let (sender, receiver, queued) = full_queue();
        let drop_mode = AtomicBool::new(false);
        let (release, wait) = mpsc::channel();
        let mut retries = 0;
        std::thread::scope(|scope| {
            let reader = scope.spawn(move || {
                wait.recv_timeout(Duration::from_secs(10)).unwrap();
                let mut packet = [0; 8];
                for sequence in 0..=queued {
                    assert_eq!(receiver.recv(&mut packet).unwrap(), 8);
                    assert_eq!(u64::from_le_bytes(packet), sequence);
                }
                receiver.set_nonblocking(true).unwrap();
                assert_eq!(
                    receiver.recv(&mut packet).unwrap_err().kind(),
                    io::ErrorKind::WouldBlock
                );
            });
            assert_eq!(
                send_bench_trace(
                    || {
                        let result = sender.send(&queued.to_le_bytes());
                        if result.is_err() {
                            retries += 1;
                            if retries == 1 {
                                release.send(()).unwrap();
                            }
                        }
                        result
                    },
                    Duration::from_secs(10),
                    &drop_mode
                )
                .unwrap(),
                8
            );
            reader.join().unwrap();
        });
        assert!(retries > 0, "the receiver drained before any retry");
        assert!(!drop_mode.load(Ordering::Relaxed));
    }

    #[test]
    fn bench_trace_timeout_switches_later_records_to_drop_mode() {
        let (sender, _receiver, _) = full_queue();
        let drop_mode = AtomicBool::new(false);
        let error = send_bench_trace(
            || sender.send(b"lost"),
            Duration::from_millis(5),
            &drop_mode,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(drop_mode.load(Ordering::Relaxed));
        let mut attempts = 0;
        let error = send_bench_trace(
            || {
                attempts += 1;
                sender.send(b"also lost")
            },
            Duration::from_secs(2),
            &drop_mode,
        )
        .unwrap_err();
        assert!(
            error.kind() == io::ErrorKind::WouldBlock
                || error.raw_os_error() == Some(libc::ENOBUFS)
        );
        assert_eq!(attempts, 1, "drop mode must not wait again");
    }

    #[test]
    fn bench_trace_drop_mode_does_not_retry_interrupted_sends() {
        let drop_mode = AtomicBool::new(true);
        let mut attempts = 0;
        let error = send_bench_trace(
            || {
                attempts += 1;
                assert_eq!(attempts, 1, "drop mode retried EINTR");
                Err(io::Error::from_raw_os_error(libc::EINTR))
            },
            Duration::from_secs(10),
            &drop_mode,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(attempts, 1);
    }

    #[test]
    fn bench_trace_permanent_errors_do_not_retry() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        for closed in [false, true] {
            let (sender, receiver) = UnixDatagram::pair().unwrap();
            sender.set_nonblocking(true).unwrap();
            let packet = vec![0; if closed { 8 } else { 1024 * 1024 }];
            let _receiver = (!closed).then_some(receiver);
            let drop_mode = AtomicBool::new(false);
            let mut attempts = 0;
            let error = send_bench_trace(
                || {
                    attempts += 1;
                    sender.send(&packet)
                },
                Duration::from_secs(2),
                &drop_mode,
            )
            .unwrap_err();
            if !closed {
                assert_eq!(error.raw_os_error(), Some(libc::EMSGSIZE));
            }
            assert_eq!(attempts, 1);
            assert!(!drop_mode.load(Ordering::Relaxed));
        }
    }

    #[test]
    fn job_stop_decision_resumes_only_job_control_signals() {
        for (sig, expect) in [
            (Some(libc::SIGTSTP), true),
            (Some(libc::SIGTTIN), true),
            (Some(libc::SIGTTOU), true),
            (Some(libc::SIGSTOP), false),
            (None, false),
        ] {
            assert_eq!(should_resume_stop(sig), expect);
        }
    }

    #[test]
    fn run_job_parent_rejects_invalid_fd3() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let err = run_job_parent(&[OsString::from("--"), OsString::from("true")]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(err.to_string().contains("fd 3"), "{err}");
    }

    #[test]
    fn job_target_retires_before_reap_releases_pid() {
        let target = AtomicI32::new(4242);
        let mut calls = 0;
        retire_and_reap(&target, || {
            assert_eq!(target.load(Ordering::Acquire), JOB_RETIRED);
            calls += 1;
            if calls == 1 {
                Err(rustix::io::Errno::INTR)
            } else {
                Ok(())
            }
        });
        assert_eq!(calls, 2);
    }

    #[test]
    fn disable_core_dumps_zeroes_rlimit_and_dumpability() {
        use rustix::process::{self, Resource, Rlimit};
        let _ = process::setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(4096),
                maximum: None,
            },
        );
        #[cfg(target_os = "linux")]
        let _ = process::set_dumpable_behavior(process::DumpableBehavior::Dumpable);
        disable_core_dumps();
        let lim = process::getrlimit(Resource::Core);
        assert_eq!((lim.current, lim.maximum), (Some(0), Some(0)));
        #[cfg(target_os = "linux")]
        assert_eq!(
            process::dumpable_behavior().unwrap(),
            process::DumpableBehavior::NotDumpable
        );
    }
}
