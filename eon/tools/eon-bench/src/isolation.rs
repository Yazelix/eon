//! Namespace containment shared by memory and display suites.
use crate::{environment, suite};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(crate) fn bwrap_path() -> std::ffi::OsString {
    std::env::var_os("EON_BENCH_BWRAP").unwrap_or_else(|| "bwrap".into())
}

fn bwrap() -> Command {
    Command::new(bwrap_path())
}

fn namespaces(command: &mut Command) {
    command.args([
        "--die-with-parent",
        "--unshare-pid",
        "--unshare-net",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--tmpfs",
        "/run",
        "--chdir",
        "/",
    ]);
}

pub(crate) fn command(out: &Path, tools: &[&Path]) -> Command {
    command_at(out, out, tools)
}

pub(crate) fn command_at(out: &Path, target: &Path, tools: &[&Path]) -> Command {
    let mut command = bwrap();
    command.args(["--ro-bind", "/", "/"]);
    namespaces(&mut command);
    command.args([
        "--unsetenv",
        "DISPLAY",
        "--unsetenv",
        "WAYLAND_DISPLAY",
        "--unsetenv",
        "DBUS_SESSION_BUS_ADDRESS",
        "--unsetenv",
        "SWAYSOCK",
        "--unsetenv",
        "HYPRLAND_INSTANCE_SIGNATURE",
    ]);
    for path in [
        "/home",
        "/root",
        "/nix/var/nix/profiles/per-user",
        "/etc/profiles/per-user",
    ] {
        if Path::new(path).exists() {
            command.arg("--tmpfs").arg(path);
        }
    }
    command.arg("--bind").arg(out).arg(target);
    for tool in tools {
        if !tool.as_os_str().is_empty() {
            command.arg("--ro-bind").arg(tool).arg(tool);
        }
    }
    command
}

pub(crate) fn display(command: &mut Command, render_node: Option<&Path>) {
    command.arg("--dir").arg(environment::user_runtime_parent());
    if let Some(node) = render_node {
        command.arg("--dev-bind").arg(node).arg(node);
    }
}

pub(crate) fn display_suite(out: &Path, exe: &Path, render_node: Option<&Path>) -> Command {
    let mut command = self::command(out, &[exe]);
    display(&mut command, render_node);
    command
}

pub(crate) const JOURNEY_EVIDENCE: &str = "/evidence";

/// The installed journey needs no host files outside of the immutable Nix
/// store, its newly created output directory, the bench executable itself and
/// the read-only `binds` (source, destination) a bundle candidate brings.
pub(crate) fn journey(
    out: &Path,
    exe: &Path,
    shell: &Path,
    binds: &[(PathBuf, PathBuf)],
) -> Result<Command, String> {
    let uid = rustix::process::geteuid().as_raw();
    let gid = rustix::process::getegid().as_raw();
    let passwd = out.join("sandbox-passwd");
    let group = out.join("sandbox-group");
    fs::write(
        &passwd,
        format!("journey:x:{uid}:{gid}:Eon journey:{JOURNEY_EVIDENCE}/home:/bin/sh\n"),
    )
    .and_then(|()| fs::write(&group, format!("journey:x:{gid}:\n")))
    .map_err(|error| error.to_string())?;
    let mut command = bwrap();
    command.args(["--new-session", "--ro-bind", "/nix/store", "/nix/store"]);
    namespaces(&mut command);
    command
        .arg("--symlink")
        .arg(shell)
        .arg("/bin/sh")
        .arg("--ro-bind")
        .arg(passwd)
        .arg("/etc/passwd")
        .arg("--ro-bind")
        .arg(group)
        .arg("/etc/group")
        .arg("--bind")
        .arg(out)
        .arg(JOURNEY_EVIDENCE)
        .arg("--ro-bind")
        .arg(exe)
        .arg(exe);
    for (source, destination) in binds {
        command.arg("--ro-bind").arg(source).arg(destination);
    }
    display(&mut command, None);
    Ok(command)
}

pub(crate) fn run(command: &mut Command) -> Result<(), String> {
    run_until(command, None)
}

pub(crate) fn run_until(command: &mut Command, deadline: Option<Instant>) -> Result<(), String> {
    command.stdin(Stdio::null());
    suite::interrupt::install()?;
    let mut child = eon_process::die_with_parent(command)
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        let expired = deadline.is_some_and(|deadline| Instant::now() >= deadline);
        if expired || suite::interrupt::check().is_err() {
            let _ = child.kill();
            let _ = child.wait();
            break Err(if expired {
                "isolated run deadline elapsed".into()
            } else {
                "isolated run interrupted".into()
            });
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break if status.success() {
                Ok(())
            } else {
                Err(format!("isolated run: {status}"))
            };
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    };

    struct JourneyFixture(PathBuf);

    impl Drop for JourneyFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn journey_hides_alternate_roots_and_has_no_controlling_terminal() {
        const PROBE: &str = "EON_BENCH_JOURNEY_ISOLATION_PROBE";
        let host_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        if let Some(root) = std::env::var_os(PROBE) {
            let root = Path::new(&root);
            assert!(!host_file.exists());
            assert!(UnixStream::connect(root.join("ambient.sock")).is_err());
            assert!(fs::File::open("/dev/tty").is_err());
            fs::write(Path::new(JOURNEY_EVIDENCE).join("probe"), "private").unwrap();
            return;
        }

        assert!(host_file.is_file());
        let root = Path::new("/tmp").join(format!("ebj-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let fixture = JourneyFixture(root);
        let root = &fixture.0;
        let out = root.join("cobalt");
        fs::create_dir(&out).unwrap();
        let socket = root.join("ambient.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        assert!(UnixStream::connect(&socket).is_ok());
        let exe = std::env::current_exe().unwrap();
        let shell = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("sh"))
            .find(|path| path.starts_with("/nix/store") && path.is_file())
            .unwrap();
        let (_master, slave) = crate::pty::open(24, 80).unwrap();
        let mut command = journey(&out, &exe, &shell, &[]).unwrap();
        let output = crate::sys::own_session_on_stdin(&mut command)
            .stdin(slave)
            .env(PROBE, root)
            .arg("--")
            .arg(&exe)
            .args([
                "--exact",
                "isolation::tests::journey_hides_alternate_roots_and_has_no_controlling_terminal",
            ])
            .output()
            .unwrap();
        let evidence = fs::read_to_string(out.join("probe"));
        let mut blocked = journey(&out, &exe, &shell, &[]).unwrap();
        blocked.args([
            "--",
            "/bin/sh",
            "-c",
            "printf ready >/evidence/ready; exec sleep 30",
        ]);
        let blocked = run_until(&mut blocked, Some(Instant::now() + Duration::from_secs(2)));
        let was_ready = out.join("ready").is_file();
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        assert_eq!(evidence.unwrap(), "private");
        assert!(was_ready);
        assert_eq!(blocked.unwrap_err(), "isolated run deadline elapsed");
    }

    #[test]
    fn display_namespace_hides_runtime_and_tmp_and_keeps_host_files_read_only() {
        let root = std::env::current_dir()
            .unwrap()
            .join(format!(".isolation-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let runtime = Path::new("/run").join(format!("isolation-test-{}", std::process::id()));
        fs::create_dir(&runtime).unwrap();
        let hidden = runtime.join("ambient.sock");
        let listener = std::os::unix::net::UnixListener::bind(&hidden).unwrap();
        let tmp = std::env::temp_dir().join(format!("isolation-test-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let hidden_tmp = tmp.join("ambient.sock");
        let tmp_listener = std::os::unix::net::UnixListener::bind(&hidden_tmp).unwrap();
        let out = runtime.join("out");
        fs::create_dir(&out).unwrap();
        let victim = root.join("host-file");
        fs::write(&victim, "unchanged").unwrap();
        let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|dir| dir.join("sh"))
            .find(|p| p.is_file())
            .unwrap();
        let mut isolated = command(&out, &[]);
        display(&mut isolated, None);
        let output = isolated
            .arg("--")
            .arg(sh)
            .args([
                "-c",
                r#"
            set -eu
            test ! -e "$1"
            test ! -e "$4"
            if test -e "$2"; then
                if (echo changed > "$2") 2>/dev/null; then exit 1; fi
            fi
            test -z "${DISPLAY+x}${WAYLAND_DISPLAY+x}${DBUS_SESSION_BUS_ADDRESS+x}"
            readlink /proc/self/ns/pid > "$3/pid-namespace"
            readlink /proc/self/ns/net > "$3/net-namespace"
        "#,
                "sh",
            ])
            .arg(&hidden)
            .arg(&victim)
            .arg(&out)
            .arg(&hidden_tmp)
            .env("DISPLAY", ":parent-display")
            .env("WAYLAND_DISPLAY", "parent-wayland")
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/parent-bus")
            .output()
            .unwrap();
        let contents = fs::read_to_string(&victim).unwrap();
        let pid = fs::read_to_string(out.join("pid-namespace"));
        let net = fs::read_to_string(out.join("net-namespace"));
        drop(listener);
        drop(tmp_listener);
        fs::remove_dir_all(tmp).unwrap();
        fs::remove_dir_all(runtime).unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(contents, "unchanged");
        for (observed, namespace) in [(pid, "pid"), (net, "net")] {
            assert_ne!(
                observed.unwrap().trim(),
                fs::read_link(format!("/proc/self/ns/{namespace}"))
                    .unwrap()
                    .to_str()
                    .unwrap()
            );
        }
    }

    #[test]
    fn home_files_and_filesystem_sockets_are_unreachable() {
        const PROBE: &str = "EON_BENCH_HOME_PROBE";
        if let Some(home) = std::env::var_os(PROBE) {
            let home = std::path::PathBuf::from(home);
            assert!(fs::read(home.join("host-file")).is_err());
            assert!(std::os::unix::net::UnixStream::connect(home.join("ambient.sock")).is_err());
            return;
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("home-isolation-{nonce}"));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("host-file"), "private").unwrap();
        let socket = root.join("ambient.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert!(std::os::unix::net::UnixStream::connect(&socket).is_ok());
        let out = root.join("out");
        fs::create_dir(&out).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut inner = command(&out, &[&exe]);
        inner.arg("--").arg(&exe).args([
            "--exact",
            "isolation::tests::home_files_and_filesystem_sockets_are_unreachable",
            "--nocapture",
        ]);
        // A controlled host home also exercises checkouts outside /home.
        let output = Command::new(inner.get_program())
            .args([
                "--ro-bind",
                "/",
                "/",
                "--proc",
                "/proc",
                "--tmpfs",
                "/home",
                "--bind",
            ])
            .arg(&root)
            .arg("/home/bench-fixture")
            .arg("--ro-bind")
            .arg(&exe)
            .arg(&exe)
            .arg("--")
            .arg(inner.get_program())
            .args(inner.get_args())
            .env(PROBE, "/home/bench-fixture")
            .output()
            .unwrap();
        drop(listener);
        fs::remove_dir_all(&root).unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}
