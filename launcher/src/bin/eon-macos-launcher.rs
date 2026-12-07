//! LaunchServices adapter for the Nix app. Runtime still owns the managed environment.
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStringExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// A safety bound: a broken login startup must not prevent the app from opening.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PATH_BYTES: u64 = 64 * 1024;
const APP_LOG_BYTES: u64 = 1 << 20;
// Catch immediate wrapper failures without holding LaunchServices through window startup.
const HANDOFF_WINDOW: Duration = Duration::from_millis(250);

// O_NOFOLLOW | O_NONBLOCK from Darwin sys/fcntl.h and Linux UAPI asm/fcntl.h.
#[cfg(target_os = "macos")]
const LOG_OPEN_FLAGS: i32 = 0x0100 | 0x0004;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const LOG_OPEN_FLAGS: i32 = 0x20000 | 0x0800;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const LOG_OPEN_FLAGS: i32 = 0x8000 | 0x0800;

// SAFETY: these are the C library's `uid_t getuid(void)` and `int kill(pid_t, int)`,
// with `uid_t` a u32 and `pid_t` an i32 on macOS and Linux. Both take and return
// integers only, with no pointer or memory precondition, so a call cannot break
// memory safety and they are declared safe.
#[expect(unsafe_code, reason = "LaunchServices adapter uses C process APIs")]
unsafe extern "C" {
    safe fn getuid() -> u32;
    safe fn kill(pid: i32, signal: i32) -> i32;
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Self::create_in(&env::temp_dir(), stamp)
    }

    fn create_in(directory: &Path, stamp: u128) -> io::Result<Self> {
        let prefix = format!("eon-app-{}-{stamp}", std::process::id());
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        // Bound the work before launch can fall back to its inherited PATH.
        for attempt in 0..1024 {
            let path = directory.join(format!("{prefix}-{attempt}"));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free app scratch directory name",
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Only the dedicated file carries the value; failed startup kills its private group.
fn run(command: &mut Command, deadline: Instant) -> io::Result<()> {
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = command.spawn()?;
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other(format!("login command exited {status}")))
                };
            }
            Err(error) => break Err(error),
            Ok(None) if Instant::now() >= deadline => {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "login PATH timed out",
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
        }
    };
    if result.is_err() {
        // Kill the child's process group: `process_group(0)` made the child its leader, so
        // descendants still in that group get the signal too. Eon's own group never does.
        kill(-(child.id() as i32), 9);
    }
    let _ = child.wait();
    result
}

fn read_value(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PATH_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PATH_BYTES || bytes.contains(&0) {
        return Err(io::Error::other("invalid or oversized login PATH"));
    }
    Ok(bytes)
}

fn account_shell(scratch: &Path, deadline: Instant) -> io::Result<PathBuf> {
    let output = scratch.join("account");
    let uid = getuid();
    run(
        Command::new("/usr/bin/dscacheutil")
            .args(["-q", "user", "-a", "uid", &uid.to_string()])
            .stdout(File::create(&output)?),
        deadline,
    )?;
    let record = read_value(&output)?;
    record
        .split(|byte| *byte == b'\n')
        .find_map(|line| line.strip_prefix(b"shell: "))
        .map(|shell| PathBuf::from(OsString::from_vec(shell.to_vec())))
        .filter(|shell| shell.is_absolute())
        .ok_or_else(|| io::Error::other("account database has no absolute login shell"))
}

fn path_command(
    shell: &Path,
    output: &Path,
    printenv: &str,
) -> io::Result<(&'static [&'static str], String)> {
    let name = shell.file_name().and_then(|name| name.to_str());
    let arguments: &[&str] = match name {
        Some("nu") => &["--login", "--interactive", "--commands"],
        Some("bash" | "zsh") => &["-l", "-i", "-c"],
        _ => return Err(io::Error::other("unsupported account login shell")),
    };
    // The private filename is quoted as data; never evaluate startup output.
    let quoted = output
        .to_str()
        .ok_or_else(|| io::Error::other("non-UTF-8 temporary path"))?;
    if name == Some("nu") && quoted.contains('\'') {
        return Err(io::Error::other(
            "Nushell response path contains an apostrophe",
        ));
    }
    let script = if name == Some("nu") {
        format!("^{printenv} PATH out> '{quoted}'")
    } else {
        format!("{printenv} PATH > '{}'", quoted.replace('\'', "'\\''"))
    };
    Ok((arguments, script))
}

fn login_path(shell: &Path, scratch: &Path, deadline: Instant) -> io::Result<OsString> {
    if deadline.saturating_duration_since(Instant::now()) < Duration::from_millis(100) {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "no time left for login PATH",
        ));
    }
    let output = scratch.join("path");
    let (arguments, script) = path_command(shell, &output, "/usr/bin/printenv")?;
    run(
        Command::new(shell)
            .args(arguments)
            .arg(script)
            .stdout(Stdio::null()),
        deadline,
    )?;
    let mut bytes = read_value(&output)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.is_empty() {
        return Err(io::Error::other("login shell returned an empty PATH"));
    }
    Ok(OsString::from_vec(bytes))
}

fn open_diagnostic(directory: &Path) -> io::Result<File> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let log_dir = File::options()
        .read(true)
        .custom_flags(LOG_OPEN_FLAGS)
        .open(directory)?;
    let metadata = log_dir.metadata()?;
    let uid = getuid();
    if !metadata.is_dir() || metadata.uid() != uid {
        return Err(io::Error::other("app log directory must be owned"));
    }
    log_dir.set_permissions(fs::Permissions::from_mode(0o700))?;
    let file = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(LOG_OPEN_FLAGS)
        .open(directory.join("app-launch.log"))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(io::Error::other(
            "app log must be an owned regular file with one link",
        ));
    }
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    // shortcut: reset on open; cap active writes if a single launch can fill significant disk space.
    if metadata.len() >= APP_LOG_BYTES {
        file.set_len(0)?;
    }
    Ok(file)
}

fn diagnostic_directory() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .map(|state| state.join("eon/logs"))
}

fn diagnostic_file() -> Option<File> {
    let directory = diagnostic_directory()?;
    open_diagnostic(&directory)
        .inspect_err(|error| eprintln!("eon app: cannot open app-launch.log: {error}"))
        .ok()
}

fn diagnostic(log: Option<&File>, message: &str) {
    eprintln!("eon app: {message}");
    if let Some(mut file) = log
        && let Err(error) = writeln!(file, "eon app: {message}")
    {
        eprintln!("eon app: cannot write app-launch.log: {error}");
    }
}

fn dispatch(command: &mut Command, log: Option<&File>, window: Duration) -> io::Result<()> {
    if let Some(log) = log {
        match log.try_clone() {
            Ok(file) => {
                command.stderr(file);
            }
            Err(error) => diagnostic(Some(log), &format!("cannot attach app-launch.log: {error}")),
        }
    }
    let mut child = command.process_group(0).spawn()?;
    let deadline = Instant::now() + window;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "Eon exited during handoff: {status}"
                )))
            };
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            // Runtime owns readiness and its own log once the dispatcher leaves.
            return Ok(());
        };
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }
}

fn launch(log: Option<&File>) -> io::Result<()> {
    let executable = env::current_exe()?;
    let contents = executable
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| io::Error::other("app launcher is missing its Contents directory"))?;
    let command = contents.join("Resources/bin/eon");
    let locator = contents.join("Resources/eon-command");
    let target = fs::read(&locator)
        .map(|bytes| PathBuf::from(OsString::from_vec(bytes)))
        .map_err(|error| io::Error::other(format!("cannot read {}: {error}", locator.display())))?;
    let package = target
        .parent()
        .and_then(Path::parent)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("app has no absolute Eon package launch input"))?;
    let imported = (|| {
        let scratch = Scratch::new()?;
        let deadline = Instant::now() + LOGIN_TIMEOUT;
        let shell = account_shell(&scratch.0, deadline)?;
        login_path(&shell, &scratch.0, deadline)
    })();
    let path = match imported {
        Ok(path) => path,
        Err(error) => {
            diagnostic(log, &format!("{error}; keeping the launch PATH"));
            env::var_os("PATH").unwrap_or_default()
        }
    };
    let path = env::join_paths(
        [package.join("libexec/eon/bin"), package.join("bin")]
            .into_iter()
            .chain(env::split_paths(&path)),
    )
    .map_err(io::Error::other)?;
    let mut child = Command::new(&command);
    child.args(env::args_os().skip(1)).env("PATH", path);
    dispatch(&mut child, log, HANDOFF_WINDOW).map_err(|error| {
        io::Error::other(format!("cannot dispatch {}: {error}", command.display()))
    })
}

fn report_launch(log: Option<&File>, result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            diagnostic(log, &error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let log = diagnostic_file();
    report_launch(log.as_ref(), launch(log.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(path: &Path, body: &str) {
        // A parallel test's fork must never inherit this script open for writing.
        let status = Command::new("/bin/sh")
            .args(["-c", "printf '%s' \"$1\" > \"$0\""])
            .arg(path)
            .arg(body)
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn handoff_reports_early_exit_and_preserves_child_stderr() {
        let scratch = Scratch::new().unwrap();
        let log = open_diagnostic(&scratch.0).unwrap();
        let oversized = APP_LOG_BYTES as usize + 1;
        let result = dispatch(
            Command::new("/bin/sh").args([
                "-c",
                "head -c \"$1\" /dev/zero >&2 && echo 'cannot start presenter' >&2; exit 7",
                "fixture",
                &oversized.to_string(),
            ]),
            Some(&log),
            LOGIN_TIMEOUT,
        );
        assert_eq!(report_launch(Some(&log), result), ExitCode::FAILURE);
        let bytes = fs::read(scratch.0.join("app-launch.log")).unwrap();
        let (stderr, summary) = bytes
            .split_at_checked(oversized)
            .expect("the failure summary must preserve the oversized child output");
        assert!(stderr.iter().all(|&byte| byte == 0));
        assert_eq!(
            summary,
            b"cannot start presenter\neon app: Eon exited during handoff: exit status: 7\n"
        );
    }

    #[test]
    fn child_still_responds_after_dispatch_returns() {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};

        let (mut dispatcher, child) = UnixStream::pair().unwrap();
        dispatcher.set_read_timeout(Some(LOGIN_TIMEOUT)).unwrap();
        dispatch(
            Command::new("bash")
                .args(["-c", "read -r -t 15 value && printf '%s' \"$value\""])
                .stdin(OwnedFd::from(child.try_clone().unwrap()))
                .stdout(OwnedFd::from(child)),
            None,
            HANDOFF_WINDOW,
        )
        .unwrap();
        dispatcher.write_all(b"survived\n").unwrap();
        let mut reply = String::new();
        dispatcher.read_to_string(&mut reply).unwrap();
        assert_eq!(reply, "survived");
    }

    #[test]
    fn commands_use_the_account_shells_syntax() {
        for name in ["bash", "zsh"] {
            let (arguments, script) =
                path_command(Path::new(name), Path::new("/tmp/a'b"), "/usr/bin/printenv").unwrap();
            assert_eq!(arguments, ["-l", "-i", "-c"]);
            assert_eq!(script, "/usr/bin/printenv PATH > '/tmp/a'\\''b'");
        }
        let (arguments, script) =
            path_command(Path::new("nu"), Path::new("/tmp/a b"), "/usr/bin/printenv").unwrap();
        assert_eq!(arguments, ["--login", "--interactive", "--commands"]);
        assert_eq!(script, "^/usr/bin/printenv PATH out> '/tmp/a b'");
        assert!(path_command(Path::new("nu"), Path::new("/tmp/a'b"), "/usr/bin/printenv").is_err());
        assert!(path_command(Path::new("ksh"), Path::new("/tmp/a"), "/usr/bin/printenv").is_err());
    }

    #[test]
    fn real_shells_write_the_path_response() {
        let scratch = Scratch::new().unwrap();
        let locate = |name| {
            env::split_paths(&env::var_os("PATH").unwrap())
                .map(|directory| directory.join(name))
                .find(|path| path.is_file())
                .expect("shell and printenv on the test PATH")
        };
        let printenv = locate("printenv");
        for name in ["bash", "nu"] {
            let output = scratch.0.join(format!("response with spaces-{name}"));
            let (arguments, script) =
                path_command(Path::new(name), &output, printenv.to_str().unwrap()).unwrap();
            let mut command = Command::new(locate(name));
            command.args(if name == "nu" {
                &["--no-config-file"][..]
            } else {
                &["--noprofile", "--norc"][..]
            });
            run(
                command
                    .args(arguments)
                    .arg(script)
                    .env("PATH", "/profile tools:/bin")
                    .stdout(Stdio::null()),
                Instant::now() + LOGIN_TIMEOUT,
            )
            .unwrap();
            assert_eq!(
                read_value(&output).unwrap(),
                b"/profile tools:/bin\n",
                "{name}"
            );
        }
    }

    #[test]
    fn scratch_allocation_skips_equal_timestamps() {
        let parent = Scratch::new().unwrap();
        let occupied = parent.0.join(format!("eon-app-{}-0-0", std::process::id()));
        fs::write(&occupied, b"keep").unwrap();

        let first = Scratch::create_in(&parent.0, 0).unwrap();
        let second = Scratch::create_in(&parent.0, 0).unwrap();
        assert_ne!(first.0, second.0);
        for scratch in [&first, &second] {
            let metadata = fs::symlink_metadata(&scratch.0).unwrap();
            assert!(metadata.is_dir());
            assert_eq!(metadata.mode() & 0o777, 0o700);
        }

        drop(first);
        assert!(second.0.is_dir());
        drop(second);
        assert_eq!(fs::read_dir(&parent.0).unwrap().count(), 1);
        assert_eq!(fs::read(occupied).unwrap(), b"keep");

        let error = Scratch::create_in(&parent.0.join("missing"), 0)
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn diagnostics_append_privately_reset_at_the_cap_and_reject_links() {
        let scratch = Scratch::new().unwrap();
        let logs = scratch.0.join("logs");
        writeln!(open_diagnostic(&logs).unwrap(), "eon app: one").unwrap();
        writeln!(open_diagnostic(&logs).unwrap(), "eon app: two").unwrap();
        let path = logs.join("app-launch.log");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "eon app: one\neon app: two\n"
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        open_diagnostic(&logs)
            .unwrap()
            .set_len(APP_LOG_BYTES)
            .unwrap();
        writeln!(open_diagnostic(&logs).unwrap(), "after the cap").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "after the cap\n");
        fs::remove_file(&path).unwrap();
        let other = scratch.0.join("other");
        File::create(&other)
            .unwrap()
            .set_len(APP_LOG_BYTES)
            .unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(open_diagnostic(&logs).is_err());
        assert_eq!(fs::metadata(&other).unwrap().len(), APP_LOG_BYTES);
        fs::remove_file(&path).unwrap();
        fs::hard_link(&other, &path).unwrap();
        assert!(open_diagnostic(&logs).is_err());
        assert_eq!(fs::metadata(other).unwrap().len(), APP_LOG_BYTES);
    }

    #[test]
    fn successful_startup_keeps_its_background_work_alive() {
        let scratch = Scratch::new().unwrap();
        let shell = scratch.0.join("bash");
        let done = scratch.0.join("done");
        script(
            &shell,
            &format!(
                "#!/bin/sh\n(sleep 0.1; printf done > '{}') &\nprintf '/bin\\n' > '{}'\n",
                done.display(),
                scratch.0.join("path").display()
            ),
        );
        login_path(&shell, &scratch.0, Instant::now() + LOGIN_TIMEOUT).unwrap();
        let deadline = Instant::now() + LOGIN_TIMEOUT;
        while !done.is_file() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(fs::read_to_string(done).unwrap(), "done");
    }

    #[test]
    fn login_import_discards_noise_preserves_path_and_bounds_failure() {
        let scratch = Scratch::new().unwrap();
        let shell = scratch.0.join("zsh");
        script(
            &shell,
            &format!(
                "#!/bin/sh\necho noise\necho noise >&2\ntest \"$1 $2 $3\" = '-l -i -c' || exit 1\nprintf '/my tools:/bin\\n' > '{}'\n",
                scratch.0.join("path").display()
            ),
        );
        assert_eq!(
            login_path(&shell, &scratch.0, Instant::now() + LOGIN_TIMEOUT).unwrap(),
            "/my tools:/bin"
        );
        script(&shell, "#!/bin/sh\nexit 1\n");
        assert!(login_path(&shell, &scratch.0, Instant::now() + LOGIN_TIMEOUT).is_err());
        let started = scratch.0.join("started");
        script(
            &shell,
            &format!(
                "#!/bin/sh\nprintf started > '{}'\nexec sleep 30\n",
                started.display()
            ),
        );
        let start = Instant::now();
        assert_eq!(
            login_path(&shell, &scratch.0, start + Duration::from_millis(30))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(
            !started.exists(),
            "the nearly expired deadline started a shell"
        );
        let start = Instant::now();
        assert_eq!(
            run(
                Command::new(&shell).stdout(Stdio::null()),
                start + Duration::from_millis(30)
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::TimedOut
        );
    }
}
