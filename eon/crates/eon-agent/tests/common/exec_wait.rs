//! Shared by `tests/launch.rs` and `tests/gate.rs`.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Child,
    thread,
    time::{Duration, Instant},
};

/// Waits until `ready` accepts `child`'s `/proc` entry. `spawn` returns as soon as the kernel
/// releases the parent during exec, before the new image's argv and environment are set up.
/// Until then /proc shows an empty cmdline and environ, so a cap scan cannot match the process.
/// On timeout kills and reaps `child`, runs `cleanup`, then panics with the timeout.
pub fn wait_until_exec(
    child: &mut Child,
    cleanup: impl FnOnce(),
    ready: impl Fn(Option<&Path>, &[u8], &[u8]) -> bool,
) {
    let process = PathBuf::from(format!("/proc/{}", child.id()));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let exe = fs::read_link(process.join("exe")).ok();
        let cmdline = fs::read(process.join("cmdline")).unwrap_or_default();
        let environ = fs::read(process.join("environ")).unwrap_or_default();
        if ready(exe.as_deref(), &cmdline, &environ) {
            return;
        }
        if Instant::now() >= deadline {
            let _ = (child.kill(), child.wait());
            cleanup();
            panic!(
                "child {} did not finish exec within 10s: exe {exe:?}, cmdline {:?}, environ {} bytes",
                child.id(),
                String::from_utf8_lossy(&cmdline),
                environ.len(),
            );
        }
        thread::sleep(Duration::from_millis(1));
    }
}
