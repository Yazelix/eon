//! `update.sock` in a real full-Eon window: `supervise` in its own process,
//! with one recovered real Orbit terminal, in an isolated root.

use super::*;
use crate::test_support::TempDir;
use crate::{control, update};
use std::process::{Child, Stdio};

/// A window under test and the Orbit host it must keep alive.
struct Window {
    runtime: PathBuf,
    generation: String,
    child: Option<Child>,
    orbit: OrbitHost,
}

/// The window's Orbit host, killed and reaped once, at the latest on drop.
struct OrbitHost(Option<Pid>);

impl OrbitHost {
    fn reap(&mut self) {
        if let Some(pid) = self.0.take() {
            let _ = kill_process(pid, Signal::KILL);
            let _ = rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty());
        }
    }
}

impl Drop for OrbitHost {
    fn drop(&mut self) {
        self.reap();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = (child.kill(), child.wait());
        }
    }
}

fn snapshot_pending_reason(
    snapshot: &eon_workspace_protocol::v53::Snapshot,
) -> Result<Option<&'static str>, String> {
    let workspaces = &snapshot.workspaces;
    if let Some(error) = workspaces
        .iter()
        .find_map(|w| w.registration_error.as_ref())
    {
        if error.code == "registry-busy" {
            return Ok(Some("recovered session registration never settled"));
        }
        return Err(format!("recovered session registration failed: {error:?}"));
    }
    if workspaces.is_empty() || !workspaces.iter().all(|w| w.persistent_id.is_some()) {
        return Ok(Some("recovered session registration never settled"));
    }
    if snapshot.running.as_ref().is_none_or(|r| r.others.is_none()) {
        return Ok(Some("running windows scan never settled"));
    }
    let settled = |pane: &eon_workspace_protocol::v53::Pane| {
        pane.live
            && ![
                "  connecting",
                " · connecting",
                "  unavailable",
                " · unavailable",
            ]
            .iter()
            .any(|suffix| pane.label.ends_with(suffix))
    };
    let mut panes = snapshot.tabs.iter().flat_map(|tab| tab.panes());
    if panes
        .next()
        .is_none_or(|p| !settled(p) || !panes.all(settled))
    {
        return Ok(Some("pane metadata labels never settled"));
    }
    Ok(None)
}

impl Window {
    /// Starts a window whose root `prepare` may seed first, with `fault`
    /// passed to the child as `EON_UPDATE_TEST_FAULT`.
    fn start(root: &Path, prepare: impl FnOnce(&Path), fault: Option<&str>) -> Self {
        let generation = current_generation(&crate::fixtures::inputs()).unwrap();
        let runtime = crate::generation::generation_directory(root, &generation);
        prepare_runtime(&runtime).unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(root.join("config.toml"), "[bar]\nwidgets = []\n").unwrap();
        script(&root.join("venus"), ADMITTED_VENUS);
        let mut inputs = crate::fixtures::inputs();
        inputs.orbit = std::env::var_os("ORBIT_BIN")
            .expect("ORBIT_BIN names the Orbit to run")
            .into();
        crate::generation::record_launcher(&inputs, &runtime).unwrap();
        let log = DiagnosticLog::open_in(Ok(root.join("orbit-logs")), &generation, "eon");
        let live = super::super::start_orbit(
            &crate::supervisor::new_run_id(),
            &inputs,
            root,
            &runtime.join("orbit.sock"),
            "terminal-1",
            &generation,
            root,
            &["sh".into(), "-c".into(), "exec sleep 60".into()],
            true,
            None,
            &log,
            Instant::now() + Duration::from_secs(5),
            &mut sessions::FailedStarts::default(),
            &mut sessions::sleep_until,
        )
        .unwrap();
        let orbit = OrbitHost(Some(Pid::from_raw(orbit_pid(&live)).unwrap()));
        sessions::tests::release_lease(live);
        prepare(&runtime);
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "supervisor::tests::c38_supervisor_startup_process",
                "--nocapture",
            ])
            .env("EON_C38_STARTUP_ROOT", root)
            .env("HOME", root)
            .env("EON_C38_GENERATION", &generation)
            .env("XDG_STATE_HOME", root.join("state"))
            .env("EON_RUNTIME_DIR", root.join("runtime"))
            .current_dir(root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(fault) = fault {
            command.env("EON_UPDATE_TEST_FAULT", fault);
        }
        let mut window = Self {
            runtime,
            generation,
            child: Some(command.spawn().unwrap()),
            orbit,
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut pending = "the window never answered on eon.sock";
        loop {
            if let Some(snapshot) = window.snapshot() {
                match snapshot_pending_reason(&snapshot) {
                    Ok(None) => break,
                    Ok(Some(reason)) => pending = reason,
                    Err(error) => window.fail(&error),
                }
            }
            let exited = window.child.as_mut().unwrap().try_wait().unwrap().is_some();
            if exited || Instant::now() >= deadline {
                window.fail(pending);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        window
    }

    /// Fetches a workspace snapshot over `eon.sock`, if the supervisor answers.
    fn snapshot(&self) -> Option<eon_workspace_protocol::v53::Snapshot> {
        match control::send_action(
            &self.runtime.join("eon.sock"),
            Action::Workspace(WorkspaceAction::Inspect),
        ) {
            Ok(control::ControlResponse::Workspace(super::super::Response::Snapshot(snapshot))) => {
                Some(snapshot)
            }
            _ => None,
        }
    }

    /// An ordinary EONW request still gets its answer.
    fn control_answers(&self) -> bool {
        self.snapshot().is_some()
    }

    /// What a refused request must leave unchanged: the workspace snapshot,
    /// the identity record's bytes and the lifetime directory's names.
    fn state(
        &self,
    ) -> (
        eon_workspace_protocol::v53::Snapshot,
        Option<Vec<u8>>,
        Vec<std::ffi::OsString>,
    ) {
        let snapshot = self.snapshot().expect("no snapshot");
        let mut names = fs::read_dir(&self.runtime)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        (
            snapshot,
            fs::read(self.runtime.join("identity")).ok(),
            names,
        )
    }

    /// Sends `bytes` to eon.sock and returns its whole reply.
    fn send_control_raw(&self, bytes: &[u8]) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut stream = UnixStream::connect(self.runtime.join("eon.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let _ = stream.write_all(bytes);
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        reply
    }

    fn orbit_alive(&self) -> bool {
        rustix::process::test_kill_process(self.orbit.0.unwrap()).is_ok()
    }

    fn update_socket(&self) -> PathBuf {
        self.runtime.join(update::SOCKET)
    }

    /// Kills everything this window started and panics with its output.
    fn fail(&mut self, why: &str) -> ! {
        let mut child = self.child.take().unwrap();
        let _ = child.kill();
        let output = child.wait_with_output().unwrap();
        self.orbit.reap();
        panic!(
            "{why}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Stops the window as a person would, then requires a clean exit.
    fn stop(self) {
        self.stop_with_stderr();
    }

    /// `stop`, also returning what the window wrote on stderr.
    fn stop_with_stderr(mut self) -> String {
        let stopped = control::send_stop_on(
            UnixStream::connect(self.runtime.join("eon.sock")).unwrap(),
            &self.generation,
        );
        if !matches!(
            stopped,
            Ok(eon_workspace_protocol::stop::Reply::Stopped { .. })
        ) {
            self.fail("Stop was not answered");
        }
        let output = self.child.take().unwrap().wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        self.orbit.reap();
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn pid(&self) -> u32 {
        self.child.as_ref().unwrap().id()
    }

    /// Sends `bytes` to update.sock, reads to EOF, and returns the reply.
    fn send_raw(&self, bytes: &[u8]) -> Vec<u8> {
        use std::io::{Read, Write};
        let mut stream = UnixStream::connect(self.update_socket()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let _ = stream.write_all(bytes);
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        reply
    }
}

#[test]
fn the_window_serves_update_sock_beside_eon_sock_and_removes_both() {
    let root = TempDir::private();
    let window = Window::start(&root, |_| {}, None);
    let socket = window.update_socket();
    let metadata = fs::symlink_metadata(&socket).unwrap();
    assert!(std::os::unix::fs::FileTypeExt::is_socket(
        &metadata.file_type()
    ));
    assert_eq!(metadata.mode() & 0o777, 0o600);
    assert!(window.orbit_alive());
    let runtime = window.runtime.clone();
    window.stop();
    assert!(!runtime.join("eon.sock").exists());
    assert!(!runtime.join(update::SOCKET).exists());
}

#[test]
fn a_failed_update_bind_never_stops_the_window() {
    // A foreign object at the path, and an injected bind failure: the window
    // starts, serves eon.sock, keeps its terminal and stops cleanly.
    for case in ["object", "fault"] {
        let root = TempDir::private();
        let window = Window::start(
            &root,
            |runtime| {
                if case == "object" {
                    fs::write(runtime.join(update::SOCKET), b"not a socket").unwrap();
                }
            },
            (case == "fault").then_some("bind"),
        );
        match case {
            "object" => assert!(window.update_socket().is_file()),
            _ => assert!(!window.update_socket().exists()),
        }
        assert!(window.control_answers(), "{case}");
        assert!(window.orbit_alive(), "{case}");
        window.stop();
    }
}

#[test]
fn a_real_window_answers_inspect_and_keeps_serving_eonw() {
    use eon_workspace_protocol::update::{self as eonu, Code, Direction, Refused};
    let root = TempDir::private();
    let window = Window::start(&root, |_| {}, None);
    let inspected = update::inspect(
        &window.runtime,
        &window.runtime,
        Instant::now() + Duration::from_secs(10),
    )
    .unwrap_or_else(|refusal| panic!("{refusal}"));
    assert_eq!(inspected.lifetime, window.generation);
    assert_eq!(inspected.pid, window.pid());
    assert_eq!(inspected.eonw, eon_workspace_protocol::v53::VERSION);
    assert_eq!(inspected.eonr, crate::checkpoint::VERSION);
    assert!(
        inspected
            .hosts
            .iter()
            .any(|host| host.terminal == "terminal-1"),
        "{:?}",
        inspected.hosts
    );
    let before = window.state();
    assert_eq!(snapshot_pending_reason(&before.0), Ok(None));
    assert!(before.0.codex_quota.is_none() && before.0.codex_quota_failure.is_none());
    assert!(before.0.claude_quota.is_none() && before.0.claude_quota_failure.is_none());
    assert!(before.0.google_quota.is_none() && before.0.google_quota_failure.is_none());
    let mut malformed = b"EONU\x01\x00\x02\x00\x10\x00\x00\x00".to_vec();
    malformed.extend_from_slice(&[4; 16]);
    let reply = Refused::decode(&window.send_raw(&malformed), Direction::Reply).unwrap();
    assert_eq!((reply.code, reply.request), (Code::Malformed, [4; 16]));
    let commit = eonu::Preflight {
        request: [5; 16],
        lifetime: inspected.lifetime,
        expected_active_build: inspected.active_build,
        target_wrapper: b"/unused/bin/eon".to_vec(),
        target_build: "g1-00000000000000000000000000000002".into(),
        caller: None,
    };
    let reply = window.send_raw(&commit.encode_commit().unwrap());
    assert_eq!(&reply[..eonu::PREFIX_BYTES], b"EONU\x01\x00");
    let reply = Refused::decode(&reply, Direction::Reply).unwrap();
    assert_eq!(
        (reply.code, reply.request),
        (Code::Unsupported, commit.request)
    );

    // EONW bytes on the wrong socket.
    let reply = window.send_raw(b"EONW\x2f\x00\x01\x00\x00\x00\x00\x00");
    assert_eq!(
        Refused::decode(&reply, Direction::Reply).unwrap().code,
        Code::Malformed
    );
    assert_eq!(&reply[..eonu::PREFIX_BYTES], b"EONU\x01\x00");
    let reply = window.send_raw(b"EONU\x01\x00\x01\x07\x10\x00\x00\x00");
    assert_eq!(
        Refused::decode(&reply, Direction::Reply).unwrap().code,
        Code::Malformed
    );
    // An EONU frame on eon.sock gets exactly what any foreign bytes get there.
    let inspect = eonu::Inspect { request: [8; 16] }.encode().unwrap();
    let mut foreign = inspect.clone();
    foreign[..4].copy_from_slice(b"XXXX");
    let answered = window.send_control_raw(&inspect);
    assert!(!answered.is_empty());
    assert_eq!(answered, window.send_control_raw(&foreign));
    assert_eq!(window.state(), before, "refusals change nothing");
    // An unreadable identity record refuses; it is not "no launcher".
    let record = window.runtime.join("identity");
    let kept = fs::read(&record).unwrap();
    fs::write(&record, b"not an identity record").unwrap();
    let refused = update::inspect(
        &window.runtime,
        &window.runtime,
        Instant::now() + Duration::from_secs(10),
    );
    fs::write(&record, kept).unwrap();
    assert!(
        matches!(
            refused,
            Err(update::Refusal::Refused {
                code: Code::Internal,
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!(window.state(), before);
    assert!(window.control_answers());
    assert!(window.orbit_alive());
    window.stop();
}

#[test]
fn a_failing_update_accept_never_stops_the_window() {
    let root = TempDir::private();
    let window = Window::start(&root, |_| {}, Some("accept"));
    for _ in 0..3 {
        let result = update::inspect(
            &window.runtime,
            &window.runtime,
            Instant::now() + Duration::from_millis(300),
        );
        assert!(
            matches!(result, Err(update::Refusal::Unavailable(_))),
            "{result:?}"
        );
    }
    assert!(window.control_answers());
    assert!(window.orbit_alive());
    let stderr = window.stop_with_stderr();
    assert_eq!(
        stderr.matches("cannot accept an Eon Update client").count(),
        1,
        "logged once: {stderr}"
    );
}
