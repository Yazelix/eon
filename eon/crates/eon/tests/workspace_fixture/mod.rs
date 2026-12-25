use super::*;

/// Take the first free short name. Independent terminal socket paths have
/// about ten bytes to spare in the 104-byte macOS socket address field.
pub(super) fn short_window(prefix: &str) -> PathBuf {
    let root = (0_u32..)
        .map(|n| std::env::temp_dir().join(format!("{prefix}{n:x}")))
        .find(|path| match fs::create_dir(path) {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
            Err(error) => panic!("{}: {error}", path.display()),
        })
        .unwrap();
    configure_mock_desktop(&root.join("config"));
    managed_orbit_executable(&root.join("orbit"));
    detached_venus_executable(&root.join("venus"));
    root
}

pub(super) fn window_command(root: &Path) -> Command {
    let mut command = eon_command(Path::new(env!("CARGO_BIN_EXE_eon")));
    command
        .env("EON_RUNTIME_DIR", root.join("r"))
        .env("EON_CONFIG_HOME", root.join("config"))
        .env("EON_ORBIT", root.join("orbit"))
        .env("EON_VENUS", root.join("venus"))
        .env("EON_TEST_STOP", root.join("stop"));
    command
}

pub(super) fn window_run(command: &mut Command) -> &mut Command {
    command
        .arg("run")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

pub(super) fn open_window(command: &mut Command) -> String {
    let output = command.args(["window", "new"]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    stdout(&output).trim().to_owned()
}

pub(super) fn managed_orbit_executable(path: &Path) {
    let helper = std::env::current_exe().unwrap();
    executable(
        path,
        format!(
            r#"#!/bin/sh
unset EON_TEST_ORBIT_ARGC
if (LC_ALL=C; case "$*" in *[![:print:]]*) exit 0 ;; esac; exit 1); then
    i=0
    for a do
        export "EON_TEST_ORBIT_ARG_$i=$a"
        i=$((i + 1))
    done
    export EON_TEST_ORBIT_ARGC=$i
    set --
fi
EON_TEST_MANAGED_ORBIT=1 EON_TEST_SANDBOX=1 exec '{}' --exact managed_orbit_helper --nocapture -- "$@"
"#,
            helper.display()
        ),
    );
}

/// How one pair's `eon-files` started: its tab, directory and arguments.
pub(super) struct PairLaunch {
    pub(super) tab: String,
    pub(super) directory: PathBuf,
    pub(super) arguments: Vec<String>,
}

impl PairLaunch {
    pub(super) fn client_id(&self) -> u64 {
        let index = self
            .arguments
            .iter()
            .position(|argument| argument == "--client-id")
            .unwrap();
        self.arguments[index + 1].parse().unwrap()
    }
}

/// One full Eon window for the Files pair (EON-C18). Its fake Orbit runs each
/// terminal's command: `eon-files` is a stub that logs its terminal, tab,
/// directory and arguments and runs until `files-exit.SESSION` appears, `ya`
/// and `zoxide` log their arguments, panes log their terminal and directory,
/// and Venus stays until it is killed.
pub(super) struct PairWindow {
    pub(super) root: PathBuf,
    pub(super) runtime: PathBuf,
    pub(super) config: PathBuf,
    pub(super) launch: PathBuf,
    pub(super) home: PathBuf,
    xdg: PathBuf,
    pub(super) stop: PathBuf,
    pub(super) venus_pid: PathBuf,
    pub(super) lease_released: PathBuf,
    pub(super) fail_stop_once: PathBuf,
    pub(super) files_log: PathBuf,
    pub(super) ya_log: PathBuf,
    pub(super) zoxide_log: PathBuf,
    pub(super) panes_log: PathBuf,
    pub(super) binary: PathBuf,
    /// An independent window's root under `runtime`, as `eon window new`
    /// allocates one; `None` runs in the default namespace.
    window_root: Option<PathBuf>,
}

impl PairWindow {
    pub(super) fn pending_quick(&self, terminal: &str) -> Option<String> {
        let prefix = format!("{terminal}.quick.");
        let mut tokens = fs::read_dir(self.generation())
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name();
                let suffix = name.to_str()?.strip_prefix(&prefix)?;
                suffix.strip_suffix(".pending").map(str::to_owned)
            });
        let token = tokens.next();
        assert!(
            tokens.next().is_none(),
            "{terminal} registered multiple quick searches"
        );
        token
    }

    pub(super) fn quick_dispatches(&self) -> Vec<String> {
        log_lines(&self.ya_log)
            .into_iter()
            .filter(|call| call.starts_with("emit-to "))
            .collect()
    }

    pub(super) fn expect_quick_dispatch(
        &self,
        terminal: &str,
        client: u64,
        count: usize,
    ) -> String {
        let token = self
            .pending_quick(terminal)
            .unwrap_or_else(|| panic!("{terminal} did not register quick search"));
        let calls = poll_until("quick-search dispatch", WAIT, |_| {
            let calls = self.quick_dispatches();
            if calls.len() < count {
                return Err(format!("{calls:?}"));
            }
            Ok(calls)
        })
        .unwrap();
        assert_eq!(calls.len(), count, "{calls:?}");
        assert_eq!(
            calls[count - 1],
            format!("emit-to {client} plugin quick-search {token}")
        );
        assert_eq!(token.split('-').count(), 3, "{token}");
        assert!(
            token
                .split('-')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())),
            "{token}"
        );
        assert!(
            calls[..count - 1]
                .iter()
                .all(|call| call.rsplit_once(' ').unwrap().1 != token),
            "reused request token: {calls:?}"
        );
        token
    }

    pub(super) fn new() -> Self {
        let directory = temporary_directory();
        let root = fs::canonicalize(&directory).unwrap();
        let window = Self {
            // macOS resolves /tmp to /private/tmp, which would push the terminal sockets past
            // their 103 bytes; the runtime keeps the short spelling the suites' TMPDIR gives.
            runtime: directory.join("runtime"),
            config: root.join("config"),
            launch: root.join("launch"),
            home: root.join("home"),
            xdg: root.join("xdg"),
            stop: root.join("stop"),
            venus_pid: root.join("venus.pid"),
            lease_released: root.join("lease-released"),
            fail_stop_once: root.join("fail-stop-once"),
            files_log: root.join("files.log"),
            ya_log: root.join("ya.log"),
            zoxide_log: root.join("zoxide.log"),
            panes_log: root.join("panes.log"),
            binary: PathBuf::from(env!("CARGO_BIN_EXE_eon")),
            root,
            window_root: None,
        };
        configure_mock_desktop(&window.config);
        // No quota chips, so no quota read lands between two snapshots.
        fs::OpenOptions::new()
            .append(true)
            .open(window.config.join("config.toml"))
            .unwrap()
            .write_all(b"\n[bar]\nwidgets = []\n")
            .unwrap();
        let session_bin = window.root.join("session-bin");
        for directory in [&window.launch, &window.home, &window.xdg, &session_bin] {
            fs::create_dir(directory).unwrap();
        }
        managed_orbit_executable(&window.root.join("orbit"));
        admitting_venus_executable(&window.root.join("venus"));
        executable(
            &session_bin.join("eon-files"),
            r#"#!/bin/sh
session=${EON_TERMINAL%%.*}
printf '%s|%s|%s|%s\n' "$session" "$EON_TAB" "$(pwd -P)" "$*" >> "$EON_TEST_FILES_LOG"
while [ ! -e "$EON_TEST_STOP" ] && [ ! -e "$EON_TEST_FILES_EXIT.$session" ]; do sleep 0.01; done
"#,
        );
        executable(
            &session_bin.join("ya"),
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$EON_TEST_YA_LOG\"\n[ \"$1\" = exec ] && [ -e \"$EON_TEST_YA_LOG.fail\" ] && exit 1\nexit 0\n",
        );
        executable(
            &session_bin.join("zoxide"),
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$EON_TEST_ZOXIDE_LOG\"\n",
        );
        executable(
            &session_bin.join("eon-nu"),
            r#"#!/bin/sh
printf '%s|%s\n' "${EON_TERMINAL%%.*}" "$(pwd -P)" >> "$EON_TEST_PANES_LOG"
while [ ! -e "$EON_TEST_STOP" ]; do sleep 0.01; done
"#,
        );
        window
    }

    /// Starts `eon run`, with `child` as `eon run -- CHILD` when given.
    pub(super) fn spawn(&self, child: &[&str]) -> TestProcess {
        self.start_ready(self.command(child))
    }

    pub(super) fn start_ready(&self, command: Command) -> TestProcess {
        let process = self.start(command);
        wait_for_ready(&self.control());
        process
    }

    pub(super) fn start(&self, mut command: Command) -> TestProcess {
        TestProcess::spawn(&mut command, self.stop.clone())
    }

    pub(super) fn command(&self, child: &[&str]) -> Command {
        let mut command = self.command_with_arguments(&["run"]);
        if !child.is_empty() {
            command.arg("--").args(child);
        }
        command
    }

    /// Runs this window as independent window `id` under the base root.
    /// `eon window new` refuses a base whose `w/<id>/g/<generation>` sockets
    /// would not fit, and on macOS Editor listeners bind under `/private`, so
    /// the base is a short name in the suites' short TMPDIR rather than under
    /// this window's directory.
    pub(super) fn independent(mut self, id: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "w{:x}{:x}",
            std::process::id(),
            NEXT_TEST.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&base).unwrap();
        fs::DirBuilder::new()
            .mode(0o700)
            .create(base.join("w"))
            .unwrap();
        self.window_root = Some(base.join("w").join(id));
        self.runtime = base;
        self
    }

    /// The window's runtime root: the base root in the default namespace.
    pub(super) fn window_runtime(&self) -> &Path {
        self.window_root.as_deref().unwrap_or(&self.runtime)
    }

    /// Selects this window for a supervisor or CLI `command`.
    pub(super) fn select(&self, command: &mut Command) {
        command
            .env("EON_RUNTIME_DIR", &self.runtime)
            .env("EON_CONFIG_HOME", &self.config);
        if let Some(root) = &self.window_root {
            command.env("EON_WINDOW_RUNTIME_DIR", root);
        }
    }

    pub(super) fn command_with_arguments(&self, arguments: &[&str]) -> Command {
        let mut command = eon_command(&self.binary);
        command.args(arguments);
        self.select(&mut command);
        command
            .current_dir(&self.launch)
            .env("EON_ORBIT", self.root.join("orbit"))
            .env("EON_VENUS", self.root.join("venus"))
            .env("HOME", &self.home)
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_RUNTIME_DIR", &self.xdg)
            .env("EON_SESSION_BIN", self.root.join("session-bin"))
            .env("EON_TEST_RUN_CHILD", "1")
            .env("EON_TEST_STOP", &self.stop)
            .env("EON_TEST_VENUS_PID", &self.venus_pid)
            .env("EON_TEST_LEASE_RELEASED", &self.lease_released)
            .env("EON_TEST_FAIL_STOP_ONCE", &self.fail_stop_once)
            .env("EON_TEST_FILES_LOG", &self.files_log)
            .env("EON_TEST_FILES_EXIT", self.root.join("files-exit"))
            .env("EON_TEST_YA_LOG", &self.ya_log)
            .env("EON_TEST_ZOXIDE_LOG", &self.zoxide_log)
            .env("EON_TEST_PANES_LOG", &self.panes_log)
            .env("EON_TEST_ORBIT_REPLY", self.root.join("orbit-reply"))
            .env("EON_TEST_INPUT_LOG", self.root.join("input.log"))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub(super) fn generation(&self) -> PathBuf {
        generation_runtime(self.window_runtime())
    }

    pub(super) fn control(&self) -> PathBuf {
        self.generation().join("eon.sock")
    }

    pub(super) fn eon(&self, arguments: &[&str]) -> Output {
        let mut command = eon_command(&self.binary);
        command.args(arguments);
        self.select(&mut command);
        command.output().unwrap()
    }

    pub(super) fn inspect(&self, id: &str) -> Snapshot {
        match workspace_action(&self.control(), id, Action::Inspect) {
            Response::Snapshot(snapshot) => snapshot,
            response => panic!("{id}: {response:?}"),
        }
    }

    pub(super) fn invoke_popup(&self, id: &str, entry: &str, expected: Option<&str>) -> Response {
        let tab = self.inspect(&format!("{id}-tab")).active_tab;
        self.toggle_popup(id, &tab, entry, expected)
    }

    /// Toggles `entry` on `tab` in one exchange with no Inspect before it, as
    /// Venus sends a key from the snapshot it holds.
    pub(super) fn toggle_popup(
        &self,
        id: &str,
        tab: &str,
        entry: &str,
        expected: Option<&str>,
    ) -> Response {
        protocol_action(
            &self.control(),
            id,
            ProtocolAction::InvokePopup {
                tab: tab.into(),
                entry: entry.into(),
                expected_instance: expected.map(Into::into),
                intent: InvokeIntent::Toggle,
            },
        )
    }

    /// How the pair of terminal `session` started.
    pub(super) fn pair_launch(&self, session: &str) -> PairLaunch {
        let line = poll_until("pair launch", WAIT, |_| {
            log_lines(&self.files_log)
                .into_iter()
                .find(|line| line.starts_with(&format!("{session}|")))
                .ok_or(session)
        })
        .unwrap();
        let fields = line.split('|').collect::<Vec<_>>();
        PairLaunch {
            tab: fields[1].into(),
            directory: fields[2].into(),
            arguments: fields[3].split(' ').map(str::to_owned).collect(),
        }
    }

    pub(super) fn visits(&self) -> Vec<String> {
        log_lines(&self.zoxide_log)
    }

    /// The text of this window's supervisor logs; Orbit's sit apart in `orbit/`.
    pub(super) fn logs(&self) -> String {
        fs::read_dir(self.root.join("state/eon/logs"))
            .unwrap()
            .filter_map(|entry| fs::read_to_string(entry.unwrap().path()).ok())
            .collect()
    }

    /// Kills `supervisor` as a crash would and waits until the fake Orbit of
    /// every terminal its window showed has seen its lease end. Each fake
    /// Orbit notices on its own poll, and one still holding the ended lease
    /// refuses a replacement supervisor's lease as Busy.
    pub(super) fn crash(&self, supervisor: &mut TestProcess) {
        let leased = snapshot_sessions(&self.inspect("leased"));
        let _ = fs::remove_file(&self.lease_released);
        supervisor.child.kill().unwrap();
        assert!(!supervisor.child.wait().unwrap().success());
        poll_until("all named leases released", WAIT, |_| {
            let released = log_lines(&self.lease_released);
            leased
                .iter()
                .all(|session| released.contains(session))
                .then_some(())
                .ok_or_else(|| format!("{leased:?} vs {released:?}"))
        })
        .unwrap();
    }

    pub(super) fn stop_generation(&self, supervisor: &mut TestProcess) -> String {
        let id = self.window_root.as_deref().map_or_else(
            || "w-default".into(),
            |root| format!("w-{}", root.file_name().unwrap().to_str().unwrap()),
        );
        let stopped = self.eon(&["window", "stop", &id, "--json"]);
        assert!(stopped.status.success(), "{}", stdout(&stopped));
        wait_for_successful_exit(&mut supervisor.child);
        stdout(&stopped).to_owned()
    }
}

impl Drop for PairWindow {
    fn drop(&mut self) {
        let _ = fs::write(&self.stop, "");
        if !thread::panicking() {
            // Pair and pane stubs see the stop file before their directories go.
            thread::sleep(Duration::from_millis(50));
            let _ = fs::remove_dir_all(&self.root);
            if self.window_root.is_some() {
                let _ = fs::remove_dir_all(&self.runtime);
            }
        }
    }
}
