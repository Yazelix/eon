//! Runs a short-lived check as the leader of its own process group, within a deadline and a
//! 1 MiB cap on the one stream it pipes. The child's exit decides: what the pipe holds then is
//! drained, so a descendant holding the pipe open never delays rota. The child stays unreaped
//! until the end, so its PID still names its group when the group is killed.

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const MAX: usize = 1 << 20;
const TICK: Duration = Duration::from_millis(10);
/// How long rota waits for a process it killed to exit before giving up on it, so a process
/// stuck in uninterruptible I/O cannot hold rota up.
pub(crate) const REAP: Duration = Duration::from_secs(1);

pub enum Why {
    Spawn(io::Error),
    Timeout,
    TooLarge,
    Io(io::Error),
}

/// `problem`, then `and` and "still running after SIGKILL" when the child is not `gone`.
pub fn report(gone: bool, problem: &str, and: &str) -> String {
    match gone {
        true => problem.to_string(),
        false => format!("{problem}{and}still running after SIGKILL"),
    }
}

/// Runs `command` with stdin null, piping stderr when `stderr` and stdout otherwise (the other
/// is null). Returns its status and what the pipe held. Every return ends the group with `kill`;
/// an error says why, and whether the child is gone or outlived SIGKILL and was given up on.
pub fn run(
    command: &mut Command,
    limit: Duration,
    stderr: bool,
    kill: fn(&mut Child),
) -> Result<(ExitStatus, Vec<u8>), (Why, bool)> {
    let piped = |yes| if yes { Stdio::piped() } else { Stdio::null() };
    command.stdin(Stdio::null()).process_group(0);
    command.stdout(piped(!stderr)).stderr(piped(stderr));
    let mut child = command.spawn().map_err(|e| (Why::Spawn(e), true))?;
    let pipe = (child.stdout.take().map(OwnedFd::from)).or(child.stderr.take().map(OwnedFd::from));
    let gathered = gather(&child, pipe.map(File::from), limit);
    kill(&mut child);
    let why = match gathered.map(|bytes| child.wait().map(|status| (status, bytes))) {
        Ok(Ok(done)) => return Ok(done),
        Ok(Err(e)) => Why::Io(e),
        Err(why) => why,
    };
    let gone = gather(&child, None, REAP).is_ok() && child.wait().is_ok();
    Err((why, gone))
}

/// SIGKILLs `child`'s group, and `child` in case it left it, only while `child` is unreaped so
/// its PID names only that group.
pub fn kill_group(child: &mut Child) {
    if exited(child).is_ok() {
        let _ = rustix::process::kill_process_group(Pid::from_child(child), Signal::KILL);
        let _ = child.kill();
    }
}

/// Whether `child` has exited, leaving it unreaped.
fn exited(child: &Child) -> io::Result<bool> {
    let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    Ok(rustix::process::waitid(WaitId::Pid(Pid::from_child(child)), flags)?.is_some())
}

/// Reads `pipe` until `child` exits, then returns what it held; `child` stays unreaped.
fn gather(child: &Child, mut pipe: Option<File>, limit: Duration) -> Result<Vec<u8>, Why> {
    let (until, mut bytes) = (Instant::now().checked_add(limit), Vec::new());
    if let Some(file) = &pipe {
        rustix::io::ioctl_fionbio(file, true).map_err(|e| Why::Io(e.into()))?;
    }
    loop {
        // Checked before the drain, so everything written before the exit is read below.
        let done = exited(child).map_err(Why::Io)?;
        if let Some(file) = &pipe {
            match file
                .take((MAX + 1 - bytes.len()) as u64)
                .read_to_end(&mut bytes)
            {
                Ok(_) => pipe = None,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(Why::Io(e)),
            }
            if bytes.len() > MAX {
                return Err(Why::TooLarge);
            }
        }
        if done {
            return Ok(bytes);
        }
        if until.is_some_and(|until| Instant::now() >= until) {
            return Err(Why::Timeout);
        }
        sleep(TICK);
    }
}
