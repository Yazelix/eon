//! The crate's only unsafe code: the fork-to-exec hook that asks for a parent-death signal.

use std::process::Command;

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
