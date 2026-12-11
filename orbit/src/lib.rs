use std::{
    io,
    time::{Duration, Instant},
};

mod boundary;
#[cfg(test)]
mod boundary_tests;
mod cli;
mod frame;
mod history;
pub mod host;
mod input;
mod management;
mod pid;
#[allow(unsafe_code, reason = "native signal and child-process APIs")]
mod platform;
mod pointer;
mod pty;
mod socket;
mod status;
mod visible;

/// Runs the internal `eon-orbit --job-parent` supervisor; expects fd 3 to be
/// the startup sync pipe write end installed by `spawn_job_parent`.
#[doc(hidden)]
pub fn run_job_parent(arguments: &[std::ffi::OsString]) -> io::Result<u32> {
    platform::run_job_parent(arguments)
}

/// Whether a nonblocking step finished or must wait on a descriptor.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Done,
    Blocked,
}

fn errno(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

/// A one-shot deadline the host's wait watches. The wait polls until the
/// earliest armed deadline, so no timer descriptor is needed and the same
/// loop runs on Linux and macOS.
#[derive(Debug, Default)]
pub(crate) struct Timer {
    at: Option<Instant>,
}

impl Timer {
    /// Arms the timer `milliseconds` from now, or disarms it with None.
    pub(crate) fn set(&mut self, milliseconds: Option<u32>) {
        self.at = milliseconds
            .map(|milliseconds| Instant::now() + Duration::from_millis(milliseconds.into()));
    }

    /// Whether the deadline has passed; reporting it disarms the timer.
    pub(crate) fn expired(&mut self) -> bool {
        let expired = self.at.is_some_and(|at| Instant::now() >= at);
        if expired {
            self.at = None;
        }
        expired
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.at
    }
}

#[cfg(test)]
#[path = "../tests/support/temp_dir.rs"]
mod test_temp_dir;

#[cfg(test)]
mod test_support {
    pub(crate) use crate::test_temp_dir::TempDir as TestDir;
    use std::{io, sync::Mutex};

    /// The errno a failed mechanism step reports.
    pub(crate) fn code<T>(result: io::Result<T>) -> Option<i32> {
        result.err().and_then(|error| error.raw_os_error())
    }

    /// Held for its whole body by every test that spawns a process, or that
    /// expects EOF, hangup or an error once it closes one end of a pair it
    /// made: a child forked by a concurrent test holds every descriptor until
    /// exec, and on macOS keeps a pipe or socket that is not yet close-on-exec.
    pub(crate) static FORK_AND_SOCKET_TEST: Mutex<()> = Mutex::new(());

    impl TestDir {
        pub(crate) fn new() -> Self {
            Self::create("eon-orbit").unwrap()
        }
    }

    #[test]
    fn temp_dir_returns_creation_errors_with_path() {
        let error = TestDir::create("bad\0prefix").err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("bad\0prefix"));
    }
}
