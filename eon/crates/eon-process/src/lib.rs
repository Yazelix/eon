//! Runs a short-lived child as the leader of its own process group and collects its output
//! within a deadline and a size cap, and provides shared Unix peer-credential, process-identity,
//! and local Unix-socket helpers on Linux and macOS.
//!
//! The child's exit decides, not the end of its output (unless `eof` asks for both): what its
//! pipes hold when it exits is drained, so a descendant holding a pipe never delays the return.
//! One loop checks the exit with `waitid(WNOWAIT)`, reads each pipe without blocking and then
//! polls them for a tick that backs off from 1 ms to 20 ms. The child stays unreaped until the
//! end, so its group ID stays its own: every return signals the group and the child (unless
//! `keep_group` spares a clean exit), then reaps it, and once an identity check fails nothing
//! more is signalled.

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

#[allow(unsafe_code, reason = "native process and peer-credential APIs")]
mod platform;
pub mod socket;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub use platform::{
    ProcessInfo, die_with_parent, parse_linux_stat, peer_credentials, peer_pid, peer_uid,
    process_info,
};

const FIRST_TICK: Duration = Duration::from_millis(1);
const LAST_TICK: Duration = Duration::from_millis(20);
/// The most one read takes from a pipe before the loop asks again.
const CHUNK: u64 = 1 << 16;
/// How long a child may take to exit after SIGKILL before it is left unreaped.
const REAP: Duration = Duration::from_secs(1);

/// The bounds on one child.
pub struct Limits<'a> {
    /// When the child must have exited; `None` waits for its exit however long it takes.
    pub deadline: Option<Instant>,
    /// Inclusive byte limit across stdout and stderr. Collection reads at most one extra
    /// byte to detect [`Error::TooLarge`].
    pub max_output: usize,
    /// On a failure, SIGTERM the group and give the child this long to exit before SIGKILL.
    pub grace: Option<Duration>,
    /// Asked once a pass, before its reads; `true` stops the child with [`Error::Cancelled`].
    pub cancel: &'a dyn Fn() -> bool,
    /// After the exit, also wait for both pipes' end: what a descendant still writes is kept,
    /// and one that holds a pipe past the deadline is [`Error::Timeout`].
    pub eof: bool,
    /// After an exit with status 0 and no error, leave the group running for helpers such as
    /// `wl-copy` or `xclip`, whose forked selection owner stays in its group without `setsid`.
    pub keep_group: bool,
}

impl Limits<'static> {
    /// `deadline` from now (none on overflow) and `max_output`, without grace or cancellation.
    pub fn new(deadline: Duration, max_output: usize) -> Self {
        Self {
            deadline: Instant::now().checked_add(deadline),
            max_output,
            grace: None,
            cancel: &|| false,
            eof: false,
            keep_group: false,
        }
    }
}

/// Why a child gave no output. A child that started has had its group stopped and been reaped,
/// unless it outlived SIGKILL ([`Error::Io`]).
#[derive(Debug)]
pub enum Error {
    /// The child did not start.
    Spawn(io::Error),
    /// The deadline passed.
    Timeout,
    /// `cancel` asked to stop.
    Cancelled,
    /// The output passed `max_output`.
    TooLarge,
    /// A read, poll, wait or reap failed.
    Io(io::Error),
}

/// Spawns `command` as the leader of its own group and collects it. Stdio stays as the caller
/// set it: only piped stdout and stderr are collected.
pub fn run(command: &mut Command, limits: &Limits) -> Result<Output, Error> {
    let child = command.process_group(0).spawn().map_err(Error::Spawn)?;
    collect(child, limits)
}

/// Collects `child`, which must lead its own group (`process_group(0)`), within `limits`. The
/// caller must be its only waiter (no other reaper, SIGCHLD not ignored): its PID names its
/// group only while it is unreaped.
pub fn collect(mut child: Child, limits: &Limits) -> Result<Output, Error> {
    let mut leader = Leader(Some(Pid::from_child(&child)));
    let gathered = leader.gather(&mut child, limits);
    if let (Err(_), Some(grace)) = (&gathered, limits.grace) {
        leader.signal(Signal::TERM);
        let _ = leader.settle(grace);
    }
    // A clean exit stops what the child left behind too, unless `keep_group` spares it: its
    // status is read before the reap, while its PID still names the group. Outliving SIGKILL
    // is always an error.
    if !(limits.keep_group && matches!(&gathered, Ok((exit, _)) if exit.exit_status() == Some(0))) {
        leader.signal(Signal::KILL);
    }
    let status = leader.settle(REAP).and_then(|()| child.wait());
    let (status, (_, [stdout, stderr])) = (status.map_err(Error::Io)?, gathered?);
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// The unreaped child's PID, until a check of it fails: after that it is never trusted again.
struct Leader(Option<Pid>);

impl Leader {
    /// The child's exit status once available, leaving it unreaped.
    fn exited(&mut self) -> io::Result<Option<rustix::process::WaitIdStatus>> {
        let pid = self.0.ok_or(rustix::io::Errno::CHILD)?;
        let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        // WNOHANG never sleeps, so this never fails with EINTR.
        let exited = waitid(WaitId::Pid(pid), flags).inspect_err(|_| self.0 = None);
        Ok(exited?)
    }

    /// Signals the child's group, and the child in case it left it, while it checks as unreaped.
    fn signal(&mut self, signal: Signal) {
        if let (Ok(_), Some(pid)) = (self.exited(), self.0) {
            let _ = kill_process_group(pid, signal);
            let _ = rustix::process::kill_process(pid, signal);
        }
    }

    /// Waits up to `within` for the child to exit; past that, `TimedOut`.
    fn settle(&mut self, within: Duration) -> io::Result<()> {
        let end = Instant::now().checked_add(within);
        let mut tick = FIRST_TICK;
        while self.exited()?.is_none() {
            let left = end.map_or(tick, |end| end.saturating_duration_since(Instant::now()));
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(tick.min(left));
            tick = (tick * 2).min(LAST_TICK);
        }
        Ok(())
    }

    /// Reads the child's pipes until it exits (with `eof`, also until both end), then returns its
    /// exit status and what they held. A pipe at its end is closed and never polled again. All
    /// pipes are dropped on return, so a writer stopping on a closed pipe gets no further.
    fn gather(
        &mut self,
        child: &mut Child,
        limits: &Limits,
    ) -> Result<(rustix::process::WaitIdStatus, [Vec<u8>; 2]), Error> {
        let pipes = [
            child.stdout.take().map(OwnedFd::from),
            child.stderr.take().map(OwnedFd::from),
        ];
        let mut pipes = pipes.map(|pipe| pipe.map(File::from));
        for pipe in pipes.iter().flatten() {
            rustix::io::ioctl_fionbio(pipe, true).map_err(|e| Error::Io(e.into()))?;
        }
        let mut remaining = limits.max_output;
        let (mut output, mut tick) = ([Vec::new(), Vec::new()], FIRST_TICK);
        loop {
            if (limits.cancel)() {
                return Err(Error::Cancelled);
            }
            let left = match limits.deadline {
                Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                None => tick,
            };
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            // Checked before the reads, so everything written before the exit is in the pipes.
            let exit = self.exited().map_err(Error::Io)?;
            for (pipe, bytes) in pipes.iter_mut().zip(&mut output) {
                let Some(file) = pipe else { continue };
                // After the exit, only what the pipe holds now, so a writer left behind cannot
                // extend the call; before it, one chunk, so the loop asks again between reads.
                let budget = match exit.is_some() && !limits.eof {
                    true => rustix::io::ioctl_fionread(&*file).map_err(|e| Error::Io(e.into()))?,
                    false => CHUNK,
                };
                let budget = budget.min((remaining as u64).saturating_add(1));
                let before = bytes.len();
                let read = (&*file).take(budget).read_to_end(bytes);
                // Even WouldBlock can leave bytes in the vector.
                remaining = remaining
                    .checked_sub(bytes.len() - before)
                    .ok_or(Error::TooLarge)?;
                match read {
                    Ok(count) if count as u64 == budget => {}
                    Ok(_) => *pipe = None,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(Error::Io(e)),
                }
            }
            if let Some(exit) = exit
                && (!limits.eof || pipes.iter().all(Option::is_none))
            {
                return Ok((exit, output));
            }
            wait(&pipes, tick.min(left)).map_err(Error::Io)?;
            tick = (tick * 2).min(LAST_TICK);
        }
    }
}

#[cfg(test)]
static POLLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Waits up to `timeout` for an open pipe to be readable; with none, just waits.
fn wait(pipes: &[Option<File>; 2], timeout: Duration) -> io::Result<()> {
    #[cfg(test)]
    POLLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut ready: Vec<_> = pipes
        .iter()
        .flatten()
        .map(|pipe| PollFd::new(pipe, PollFlags::IN))
        .collect();
    let timeout = Timespec::try_from(timeout).expect("a tick fits a timespec");
    match poll(&mut ready, Some(&timeout)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests;
