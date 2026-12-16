//! Test harness mechanics shared by Runtime's unit tests: guarded roots,
//! guarded children and bounded waits. Supplied inputs live in `fixtures`.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Duration;
use std::{fs, io, ops::Deref, thread};

/// A `temporary_directory()` root removed on drop. A failed removal fails a
/// passing test; a panicking test only tries, since a second panic aborts.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub(crate) fn new() -> Self {
        Self(crate::supervisor::temporary_directory())
    }

    /// A root only its owner may enter (0o700).
    pub(crate) fn private() -> Self {
        let root = Self::new();
        fs::set_permissions(&root.0, fs::Permissions::from_mode(0o700)).unwrap();
        root
    }
}

impl Deref for TempDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<OsStr> for TempDir {
    fn as_ref(&self) -> &OsStr {
        self.0.as_os_str()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        match fs::remove_dir_all(&self.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound && !thread::panicking() => {
                panic!("cannot remove {}: {error}", self.0.display())
            }
            _ => {}
        }
    }
}

/// A child killed and reaped on drop; `finish` does both checked.
pub(crate) struct ChildGuard(Option<Child>);

impl ChildGuard {
    pub(crate) fn new(child: Child) -> Self {
        Self(Some(child))
    }

    pub(crate) fn finish(mut self) {
        let mut child = self.0.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

impl Deref for ChildGuard {
    type Target = Child;
    fn deref(&self) -> &Child {
        self.0.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for ChildGuard {
    fn deref_mut(&mut self) -> &mut Child {
        self.0.as_mut().unwrap()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = (child.kill(), child.wait());
        }
    }
}

/// Hang watchdog for tests that spawn real children.
pub(crate) const HANG: Duration = Duration::from_secs(30);

/// Waits up to `bound` for `ready`, backing off 1 to 25 ms between probes,
/// and panics with `what` when it never holds.
pub(crate) fn wait_until(what: &str, bound: Duration, mut ready: impl FnMut() -> bool) {
    wait_for(what, bound, || ready().then_some(()))
}

/// `wait_until` for a probe that yields its value.
pub(crate) fn wait_for<T>(what: &str, bound: Duration, mut ready: impl FnMut() -> Option<T>) -> T {
    eon_test_support::poll_until(what, bound, |_| ready().ok_or("not yet"))
        .unwrap_or_else(|error| panic!("{error}"))
}
