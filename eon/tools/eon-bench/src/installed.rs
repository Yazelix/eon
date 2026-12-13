use crate::{
    isolation, journey,
    json::Value,
    launcher::{self, BusPolicy, Headless, OutputSize, Renderer, WindowMode},
    suite::interrupt,
};
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    cell::{Cell, RefCell},
    fs, io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        process::{CommandExt, ExitStatusExt},
    },
    path::Path,
    process::{Child, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const ROOT: &str = "/tmp/p";
const STARTED: &str = "driver-started";
const TICK: Duration = Duration::from_millis(20);
const HELP: &str = "\
eon-bench installed --eon PATH --scratch DIR [--configured-shell] -- DRIVER [ARGS...]
Use an absolute driver path visible in the namespace, such as /bin/sh -i.
Ctrl-C stops the run. The POSIX printf probe must work with --configured-shell.";

fn platform(linux: bool) -> Result<()> {
    linux.then_some(()).ok_or("installed requires Linux/Sway. On Apple Silicon use mac-proof scenario --package PATH --out DIR".into())
}

fn options(args: &[String]) -> Option<(&str, &str, bool, &[String])> {
    let mut flags = args.iter();
    let (mut eon, mut root, mut configured) = (None, None, false);
    loop {
        match flags.next()?.as_str() {
            "--eon" if eon.is_none() => eon = Some(flags.next()?.as_str()),
            "--scratch" if root.is_none() => root = Some(flags.next()?.as_str()),
            "--configured-shell" if !configured => configured = true,
            "--" if Path::new(flags.as_slice().first()?).is_absolute() => {
                return Some((eon?, root?, configured, flags.as_slice()));
            }
            _ => return None,
        }
    }
}

pub fn run(args: &[String], inner: bool) -> Result<i32> {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{HELP}");
        return Ok(0);
    }
    platform(cfg!(target_os = "linux"))?;
    let Some((eon, root, configured, driver)) = options(args) else {
        eprintln!("{HELP}");
        return Ok(2);
    };
    let eon = launcher::candidate(Path::new(eon))?;
    if inner {
        journey::require_isolation()?;
        return inside(&eon, configured, driver);
    }
    let root = Path::new(root);
    let parent = root.parent().filter(|path| !path.as_os_str().is_empty());
    let out = fs::canonicalize(parent.unwrap_or(Path::new(".")))?
        .join(root.file_name().ok_or("scratch needs a directory name")?);
    out.to_str().ok_or("non-UTF8 scratch path")?;
    let eon = eon.to_str().ok_or("non-UTF8 candidate")?;
    let exe = std::env::current_exe()?;
    let mut command = isolation::command_at(&out, Path::new(ROOT), &[&exe]);
    isolation::display(&mut command, None);
    command
        .process_group(0)
        .args(["--new-session", "--setenv", journey::PARENT_PID_NS]);
    let pid_namespace = fs::read_link("/proc/self/ns/pid")?;
    command.arg(pid_namespace).arg("--").arg(exe);
    command.args(["installed-inner", "--eon", eon, "--scratch", ROOT]);
    command
        .args(configured.then_some("--configured-shell"))
        .arg("--")
        .args(driver);
    interrupt::install()?;
    fs::DirBuilder::new().mode(0o700).create(&out)?;
    finish(&mut command, &out)
}

fn owned_dir(path: &Path) -> io::Result<(u64, u64)> {
    let info = fs::symlink_metadata(path)?;
    if !info.is_dir() {
        return Err(io::Error::other("not a directory"));
    }
    Ok((info.dev(), info.ino()))
}

fn finish(command: &mut std::process::Command, out: &Path) -> Result<i32> {
    let owned = owned_dir(out)?;
    let evidence = || format!("scratch retained at {}", out.display());
    let child = eon_process::die_with_parent(command)
        .spawn()
        .map_err(|err| format!("{err}. {}", evidence()))?;
    let deadline = Cell::new(None);
    let status = collect(child, &|| {
        if interrupt::check().is_ok() {
            return false;
        }
        if let Some(end) = deadline.get() {
            return Instant::now() >= end;
        }
        // Startup can take 30s, scoped Stop 25s and launcher cleanup 2s.
        deadline.set(Some(Instant::now() + Duration::from_secs(60)));
        let cancel = out.join("cancel");
        !same_dir(out, owned) || (fs::create_dir(&cancel).is_err() && !cancel_marker(&cancel))
    })
    .map_err(|err| format!("Bubblewrap: {err}. {}", evidence()))?;
    if !same_dir(out, owned) {
        return Err("scratch directory changed".into());
    }
    if status != 0 && !out.join(STARTED).exists() {
        eprintln!("eon-bench: {}", evidence());
    } else {
        fs::remove_dir_all(out)?;
    }
    interrupt::check()?;
    Ok(status)
}

fn same_dir(path: &Path, owned: (u64, u64)) -> bool {
    owned_dir(path).is_ok_and(|current| current == owned)
}

fn collect(child: Child, cancel: &dyn Fn() -> bool) -> Result<i32> {
    let limits = eon_process::Limits {
        deadline: None,
        max_output: 0,
        grace: None,
        cancel,
        eof: false,
    };
    let output = eon_process::collect(child, &limits).map_err(|err| format!("{err:?}"))?;
    let status = output.status;
    Ok(status.code().unwrap_or(128 + status.signal().unwrap_or(0)))
}

fn cancel_marker(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| !entry.is_symlink())
}

fn cancelled() -> bool {
    cancel_marker(&Path::new(ROOT).join("cancel"))
}

fn inside(eon: &Path, configured: bool, driver: &[String]) -> Result<i32> {
    let mut launch = Headless::create(
        Path::new(ROOT),
        eon.into(),
        WindowMode::Fullscreen,
        OutputSize::DEFAULT,
        true,
    )?;
    let until = Instant::now() + Duration::from_secs(30);
    let result = (|| -> Result<i32> {
        Renderer("lavapipe".into()).apply(&mut launch)?;
        if !configured {
            let shell = std::env::var("EON_BENCH_SH")?;
            let config = format!(
                "[shell]\ncommand = ['env', 'PS1=EON-proof> ', {shell:?}, '--norc', '-i']\n"
            );
            fs::write(launch.out.join("config/config.toml"), config)?;
        }
        launch.start_compositor(BusPolicy::Private)?;
        if cancelled() {
            return Err("interrupted".into());
        }
        launch.start_eon_with(&["--dir", "/tmp/p/home", "--no-anima"])?;
        let (window, pane) = readiness(&mut launch, configured, until)?;
        let path = format!("{}:{}", eon.parent().unwrap().display(), launch.env["PATH"]);
        let mut command = launch.command(&driver[0]);
        command.envs([
            ("PATH", path),
            ("EON_BENCH_WINDOW", window),
            ("EON_BENCH_PANE", pane),
        ]);
        let child = command
            .process_group(0)
            .args(&driver[1..])
            .stdin(Stdio::inherit())
            .spawn()?;
        let group = Pid::from_child(&child);
        let started = fs::write(launch.out.join(STARTED), []);
        let supervisor = RefCell::new(&mut launch.processes.children[launch.eon_child.unwrap()]);
        let outcome = collect(child, &|| {
            if started.is_ok()
                && !cancelled()
                && supervisor
                    .borrow_mut()
                    .try_wait()
                    .is_ok_and(|status| status.is_none())
            {
                return false;
            }
            let _ = kill_process_group(group, Signal::HUP);
            sleep(Duration::from_secs(2));
            true
        });
        started?;
        outcome
    })();
    let stop = launch.stop_eon();
    let clean = launch.processes.cleanup();
    match (result, stop) {
        (result, Ok(())) if clean => result,
        (result, stop) => {
            Err(format!("run {result:?}, Stop {stop:?}, cleanup success {clean}").into())
        }
    }
}

fn eon_exited(launch: &mut Headless) -> io::Result<bool> {
    Ok(launch.processes.children[launch.eon_child.unwrap()]
        .try_wait()?
        .is_some())
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn live_window(value: &Value) -> Option<&str> {
    let window = value.get("windows")?.as_array()?.iter().find(|w| {
        field(w, "state") == "live"
            && w.get("current") == Some(&Value::Bool(true))
            && !field(w, "id").is_empty()
    })?;
    Some(field(window, "id"))
}

fn active_pane(value: &Value) -> Option<&str> {
    let tab = journey::first_launch::active_first_tab(value)?;
    let pane = tab.get("panes")?.as_array()?.first()?;
    (tab.get("pending") == Some(&Value::Bool(false))
        && pane.get("live")?.as_bool()?
        && !field(pane, "id").is_empty())
    .then(|| field(pane, "id"))
}

fn has_line(value: &Value, line: &str) -> bool {
    field(value, "text").lines().any(|text| text == line)
}

fn nonce_command(nonce: &str) -> (String, String) {
    (
        format!(r"printf '%s%s\n' 'eon-ok-' '{nonce}'"),
        format!("eon-ok-{nonce}"),
    )
}

fn nonce_ready(before: &Value, after: &Value, marker: &str) -> bool {
    ["window", "generation", "terminal"].iter().all(|key| {
        let value = field(before, key);
        !value.is_empty() && field(after, key) == value
    }) && matches!(
        (before.get("revision").and_then(Value::as_u64), after.get("revision").and_then(Value::as_u64)),
        (Some(before), Some(after)) if before < after
    ) && field(after, "screen") == "primary"
        && !has_line(before, marker)
        && has_line(after, marker)
}

fn readiness(launch: &mut Headless, configured: bool, until: Instant) -> Result<(String, String)> {
    let mut poll = |stage: &str, args: &[&str], ready: &dyn Fn(&Value) -> bool| -> Result<Value> {
        let mut last = String::from("no reply");
        while Instant::now() < until {
            if eon_exited(launch).map_err(|err| format!("{stage}: {err}"))? {
                return Err(format!("{stage}: private Eon exited").into());
            }
            // Once Eon starts, allow discovery to publish its window before Stop.
            if stage != "window" && cancelled() {
                return Err(format!("{stage}: interrupted").into());
            }
            let end = until.min(Instant::now() + Duration::from_secs(5));
            match launch.candidate_output_until(end, &launch.eon, args) {
                Ok(output) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    if output.status.success()
                        && let Ok(value) = Value::parse(&stdout)
                        && ready(&value)
                        && Instant::now() < until
                    {
                        return Ok(value);
                    }
                    last = journey::describe(&output);
                }
                Err(err) => last = err,
            }
            sleep(TICK);
        }
        Err(format!("{stage}: readiness deadline elapsed. Last reply: {last}").into())
    };
    let inventory = poll("window", &["window", "ls", "--json"], &|v| {
        live_window(v).is_some()
    })?;
    let window = live_window(&inventory).unwrap();
    let inspect = ["session", "--window", window, "--json"];
    let session = poll("session", &inspect, &|v| active_pane(v).is_some())?;
    let pane = active_pane(&session).unwrap();
    let read = &["pane", "read", pane, "--window", window, "--json"];
    let baseline = poll("baseline", read, &|v| {
        field(v, "screen") == "primary" && (configured || has_line(v, "EON-proof>"))
    })?;
    let nonce = format!("{:06x}", crate::environment::monotonic_ns() & 0xffffff);
    let (payload, marker) = nonce_command(&nonce);
    let send = &[
        "pane", "send", pane, "--window", window, "--enter", "--json", "--", &payload,
    ];
    poll("nonce send", send, &|_| true)?;
    poll("nonce", read, &|v| nonce_ready(&baseline, v, &marker))?;
    if cancelled() {
        return Err("nonce: interrupted".into());
    }
    Ok((window.into(), pane.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::object;
    use eon_process::socket::{SOCKET_PATH_BYTES, socket_path_fits};

    #[test]
    fn options_accept_any_flag_order_and_require_an_absolute_driver() {
        for flags in [
            ["--eon", "/eon", "--scratch", "/proof", "--configured-shell"],
            ["--configured-shell", "--scratch", "/proof", "--eon", "/eon"],
        ] {
            let args: Vec<_> = flags
                .into_iter()
                .chain(["--", "/bin/sh", "-i"])
                .map(str::to_owned)
                .collect();
            let (eon, root, configured, driver) = options(&args).unwrap();
            assert_eq!((eon, root, configured), ("/eon", "/proof", true));
            assert_eq!(driver, ["/bin/sh", "-i"]);
            assert!(options(&args[..args.len() - 2]).is_none());
            let mut relative = args;
            relative[6] = "sh".into();
            assert!(options(&relative).is_none());
        }
    }

    #[test]
    fn macos_refusal_names_the_native_proof_route() {
        assert!(platform(true).is_ok());
        assert!(
            platform(false)
                .unwrap_err()
                .to_string()
                .contains("mac-proof scenario --package PATH --out DIR")
        );
    }

    #[test]
    fn bind_is_only_at_the_short_path() {
        let out = Path::new("/run/user/1000/eon-installed-proof");
        let command = isolation::command_at(out, Path::new(ROOT), &[]);
        let args: Vec<_> = command.get_args().collect();
        let binds: Vec<_> = args.windows(3).filter(|args| args[0] == "--bind").collect();
        assert_eq!(
            binds,
            [[
                std::ffi::OsStr::new("--bind"),
                out.as_os_str(),
                std::ffi::OsStr::new(ROOT),
            ]]
            .as_slice()
        );
    }

    #[test]
    fn cleanup_identity_requires_device_and_inode() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (dev, ino) = owned_dir(dir).unwrap();
        assert!(same_dir(dir, (dev, ino)));
        assert!(!same_dir(dir, (dev ^ 1, ino)));
        assert!(!same_dir(dir, (dev, ino ^ 1)));
    }

    #[test]
    fn socket_paths_fit_only_up_to_the_platform_limit() {
        let suffix =
            "w/ffffffff/g/g1-0123456789abcdef0123456789abcdef/terminal-9999.sock.management";
        let endpoint =
            |size| Path::new(&format!("/{}", "r".repeat(size - suffix.len() - 2))).join(suffix);
        assert!(socket_path_fits(&Path::new(ROOT).join("r").join(suffix)));
        assert!(socket_path_fits(&endpoint(SOCKET_PATH_BYTES)));
        assert!(!socket_path_fits(&endpoint(SOCKET_PATH_BYTES + 1)));
    }

    #[test]
    fn inventory_requires_a_live_current_window_with_an_id() {
        for (reply, expected) in [
            (r#"{"schema_version":1,"windows":[]}"#, None),
            (
                r#"{"windows":[{"state":"live","current":true,"id":""}]}"#,
                None,
            ),
            (
                r#"{"windows":[{"state":"live","current":true,"id":"w1"}]}"#,
                Some("w1"),
            ),
        ] {
            assert_eq!(live_window(&Value::parse(reply).unwrap()), expected);
        }
    }

    #[test]
    fn selected_tab_requires_a_live_pane_after_startup() {
        for (active, pending, live, accepted) in [
            ("t1", "false", true, true),
            ("t1", "false", false, false),
            ("t1", "true", true, false),
            ("t1", "null", true, false),
            ("t2", "false", true, false),
        ] {
            let reply = format!(
                r#"{{"active_tab":"{active}","tabs":[{{"id":"t1","pending":{pending},"panes":[{{"id":"p1","live":{live}}}]}}]}}"#
            );
            assert_eq!(
                active_pane(&Value::parse(&reply).unwrap()),
                accepted.then_some("p1")
            );
        }
    }

    #[test]
    fn nonce_requires_fresh_execution_on_the_same_terminal() {
        let screen = |revision: Option<u64>, text: &str| {
            object([
                ("window", "w-g1-b0753ff90a3fe63ae985b05291bbe56d".into()),
                ("generation", "g1-b0753ff90a3fe63ae985b05291bbe56d".into()),
                ("terminal", "terminal-1".into()),
                ("revision", revision.into()),
                ("screen", "primary".into()),
                ("text", text.into()),
            ])
        };
        let (payload, marker) = nonce_command("7f29c1");
        assert_eq!(payload.as_bytes(), br"printf '%s%s\n' 'eon-ok-' '7f29c1'");
        let output = format!("{marker}\n");
        assert_eq!(output.as_bytes(), b"eon-ok-7f29c1\n");
        let baseline = screen(Some(0), "");
        let rehearsal_echo = concat!(
            "echo REHEARSAL_MARKEREnvironment config file created at: /tmp/home/.config/nushell/env.nu\n",
            "Config file created at: /tmp/home/.config/nushell/config.nu\n~\n❯ echo REHEARSAL_MARKER\n"
        );
        assert!(rehearsal_echo.contains("REHEARSAL_MARKER"));
        assert!(!nonce_ready(
            &baseline,
            &screen(Some(14), rehearsal_echo),
            "REHEARSAL_MARKER"
        ));
        for (before, after, accepted) in [
            (baseline.clone(), screen(Some(14), &payload), false),
            (baseline.clone(), screen(Some(0), &output), false),
            (screen(None, ""), screen(Some(14), &output), false),
            (baseline.clone(), screen(None, &output), false),
            (screen(Some(0), &output), screen(Some(14), &output), false),
            (baseline.clone(), screen(Some(14), &output), true),
        ] {
            assert_eq!(nonce_ready(&before, &after, &marker), accepted);
        }
        let complete = screen(Some(14), &output);
        for key in ["window", "generation", "terminal"] {
            let without = |mut value: Value| {
                if let Value::Object(entries) = &mut value {
                    entries.retain(|(name, _)| name != key);
                }
                value
            };
            assert!(!nonce_ready(&baseline, &without(complete.clone()), &marker));
            assert!(!nonce_ready(
                &without(baseline.clone()),
                &without(complete.clone()),
                &marker
            ));
        }
    }
}
