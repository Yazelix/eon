use crate::{
    isolation, journey,
    json::Value,
    launcher::{self, BusPolicy, Headless, OutputSize, Renderer, WindowMode},
    suite::interrupt,
};
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process, kill_process_group, waitid,
};
use std::{
    fs, io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type DirId = (u64, u64);
const ROOT: &str = "/tmp/p";
const DRIVER_EXIT: &str = "driver-exit";
const RECEIPT: &str = "outer-exit.txt";
const TICK: Duration = Duration::from_millis(20);
const HELP: &str = "\
eon-bench installed --eon PATH --scratch DIR [--configured-shell] [--evidence DIR] [--timeout SECS] -- DRIVER [ARGS...]
Use an absolute driver path visible in the namespace, such as /bin/sh -i.
Ctrl-C stops the run. The POSIX printf probe must work with --configured-shell.";

struct Options<'a> {
    eon: &'a str,
    root: &'a str,
    configured: bool,
    evidence: Option<&'a str>,
    timeout: Option<u64>,
    driver: &'a [String],
}

fn platform(linux: bool) -> Result<()> {
    linux.then_some(()).ok_or("installed requires Linux/Sway. On Apple Silicon use mac-proof scenario --package PATH --out DIR".into())
}

fn options(args: &[String]) -> Option<Options<'_>> {
    let mut flags = args.iter();
    let (mut eon, mut root, mut configured) = (None, None, false);
    let (mut evidence, mut timeout) = (None, None);
    loop {
        match flags.next()?.as_str() {
            "--eon" if eon.is_none() => eon = Some(flags.next()?.as_str()),
            "--scratch" if root.is_none() => root = Some(flags.next()?.as_str()),
            "--configured-shell" if !configured => configured = true,
            "--evidence" if evidence.is_none() => evidence = Some(flags.next()?.as_str()),
            "--timeout" if timeout.is_none() => {
                timeout = Some(flags.next()?.parse::<u64>().ok().filter(|&n| {
                    n > 0 && Instant::now().checked_add(Duration::from_secs(n)).is_some()
                })?);
            }
            "--" if Path::new(flags.as_slice().first()?).is_absolute() => {
                return Some(Options {
                    eon: eon?,
                    root: root?,
                    configured,
                    evidence,
                    timeout,
                    driver: flags.as_slice(),
                });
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
    let Some(opts) = options(args) else {
        eprintln!("{HELP}");
        return Ok(2);
    };
    let eon = launcher::candidate(Path::new(opts.eon))?;
    if inner {
        journey::require_isolation()?;
        return inside(&eon, opts.configured, opts.driver);
    }
    let root = Path::new(opts.root);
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
        .args(opts.configured.then_some("--configured-shell"))
        .arg("--")
        .args(opts.driver);
    interrupt::install()?;
    fs::DirBuilder::new().mode(0o700).create(&out)?;
    let (owned, evidence) = match preflight(&out, opts.evidence.map(Path::new)) {
        Ok(pair) => pair,
        Err((bad_ev, err)) => {
            let _ = fs::remove_dir(&out);
            if bad_ev
                && matches!(
                    err.kind(),
                    io::ErrorKind::AlreadyExists
                        | io::ErrorKind::NotFound
                        | io::ErrorKind::InvalidInput
                )
            {
                eprintln!("eon-bench: invalid evidence directory: {err}");
                return Ok(2);
            }
            return Err(err.into());
        }
    };
    finish(&mut command, &out, owned, evidence.as_deref(), opts.timeout)
}

fn preflight(
    out: &Path,
    evidence: Option<&Path>,
) -> std::result::Result<(DirId, Option<PathBuf>), (bool, io::Error)> {
    let owned = owned_dir(out).map_err(|e| (false, e))?;
    let ev = evidence
        .map(|d| create_evidence(d, out, |dir| fs::create_dir(dir)))
        .transpose()
        .map_err(|e| (true, e))?;
    Ok((owned, ev))
}

fn create_evidence(
    path: &Path,
    scratch: &Path,
    mkdir: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let invalid = |msg| io::Error::new(io::ErrorKind::InvalidInput, msg);
    let name = path
        .file_name()
        .ok_or_else(|| invalid("missing directory name"))?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let (parent_real, scratch_real) = (fs::canonicalize(parent)?, fs::canonicalize(scratch)?);
    let target = parent_real.join(name);
    if parent_real.starts_with(&scratch_real) || target == scratch_real {
        return Err(invalid("evidence directory cannot be inside scratch"));
    }
    mkdir(&target)?;
    Ok(target)
}

struct DriverReaped(i32);

impl DriverReaped {
    fn read(path: &Path) -> io::Result<Self> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(io::Error::other("expected a regular driver report"));
        }
        let report = fs::read_to_string(path)?;
        report
            .strip_prefix("reaped=")
            .and_then(|text| text.strip_suffix('\n'))
            .and_then(|code| code.parse().ok())
            .map(Self)
            .ok_or_else(|| io::Error::other(report))
    }

    fn collect_evidence(&self, src: &Path, dst: &Path) -> io::Result<()> {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && entry.file_name() != RECEIPT {
                let target = dst.join(entry.file_name());
                if fs::rename(entry.path(), &target).is_err() {
                    fs::copy(entry.path(), &target)?;
                }
            }
        }
        Ok(())
    }

    fn remove_scratch(self, out: &Path, owned: DirId) -> io::Result<()> {
        if !same_dir(out, owned) {
            return Err(io::Error::other("scratch directory changed"));
        }
        fs::remove_dir_all(out)
    }
}

fn owned_dir(path: &Path) -> io::Result<DirId> {
    let info = fs::symlink_metadata(path)?;
    if !info.is_dir() {
        return Err(io::Error::other("not a directory"));
    }
    Ok((info.dev(), info.ino()))
}

#[derive(Default)]
struct RunState {
    harness_exit: Option<i32>,
    timed_out: bool,
    fatal: bool,
    errors: Vec<String>,
}

impl RunState {
    fn fail(&mut self, msg: impl Into<String>) {
        self.fatal = true;
        self.errors.push(msg.into());
    }
}

fn finish(
    command: &mut std::process::Command,
    out: &Path,
    owned: DirId,
    evidence: Option<&Path>,
    timeout: Option<u64>,
) -> Result<i32> {
    let mut state = RunState::default();
    if interrupt::check().is_ok() {
        match eon_process::die_with_parent(command).spawn() {
            Err(err) => state.fail(format!("spawn: {err}")),
            Ok(mut child) => {
                let run_deadline =
                    timeout.and_then(|s| Instant::now().checked_add(Duration::from_secs(s)));
                let mut grace = None;
                let (res, forced) = wait_group(&mut child, exited_nowait, |_| {
                    if run_deadline.is_some_and(|end| Instant::now() >= end) {
                        state.timed_out = true;
                    }
                    if !state.timed_out && interrupt::check().is_ok() {
                        return false;
                    }
                    if let Some(end) = grace {
                        return Instant::now() >= end;
                    }
                    // Startup can take 30s, scoped Stop 25s and launcher cleanup 2s.
                    grace = Some(Instant::now() + Duration::from_secs(60));
                    let cancel = out.join("cancel");
                    !same_dir(out, owned)
                        || (fs::create_dir(&cancel).is_err() && !cancel_marker(&cancel))
                });
                match res {
                    Ok(code) => state.harness_exit = Some(code),
                    Err(err) => state.fail(format!("Bubblewrap wait: {err}")),
                }
                if forced {
                    state.fatal |= !state.timed_out;
                    state.errors.push("Bubblewrap forced kill".into());
                }
            }
        }
    }
    finalize(out, owned, evidence, state, &|| interrupt::check().is_err())
}

fn finalize(
    out: &Path,
    owned: DirId,
    evidence: Option<&Path>,
    mut state: RunState,
    is_interrupted: &dyn Fn() -> bool,
) -> Result<i32> {
    let reaped = if !same_dir(out, owned) {
        state.fail("scratch directory changed");
        None
    } else if state.harness_exit.is_some() {
        DriverReaped::read(&out.join(DRIVER_EXIT))
            .inspect_err(|err| state.errors.push(format!("driver reap unconfirmed: {err}")))
            .ok()
    } else {
        None
    };
    if let Some(reaped) = &reaped
        && let Some(ev) = evidence
    {
        let driver_out = out.join("out");
        if fs::symlink_metadata(&driver_out).is_ok_and(|meta| meta.is_dir())
            && let Err(err) = reaped.collect_evidence(&driver_out, ev)
        {
            state.fail(format!("collect evidence: {err}"));
        }
    }
    let driver_exit = reaped.as_ref().map(|status| status.0);
    let harness_failure = state.harness_exit.filter(|&code| code != 0);
    let interrupted = is_interrupted();
    let mut outer_exit = if state.fatal || interrupted {
        1
    } else if state.timed_out {
        124
    } else {
        harness_failure.or(driver_exit).unwrap_or(1)
    };
    if outer_exit != 0 && same_dir(out, owned) {
        state
            .errors
            .push(format!("scratch retained at {}", out.display()));
    }
    let write_receipt = |outer_exit, errors: &[String]| -> io::Result<()> {
        let error = errors.join("; ");
        if evidence.is_some() && !error.is_empty() {
            eprintln!("eon-bench: {error}");
        }
        let opt = |v: Option<i32>| v.map_or_else(|| "none".into(), |n| n.to_string());
        let mut text = format!(
            "outer_exit={outer_exit}\nharness_exit={}\ndriver_exit={}\ntimed_out={}\ninterrupted={interrupted}\n",
            opt(state.harness_exit),
            opt(driver_exit),
            state.timed_out,
        );
        if !error.is_empty() {
            text.push_str(&format!("error={}\n", error.replace('\n', " ")));
        }
        match evidence {
            Some(ev) => fs::write(ev.join(RECEIPT), text),
            None if outer_exit != 0 => io::Write::write_all(&mut io::stderr(), text.as_bytes()),
            None => Ok(()),
        }
    };
    write_receipt(outer_exit, &state.errors)?;
    if let Some(reaped) = reaped.filter(|_| outer_exit == 0)
        && let Err(err) = reaped.remove_scratch(out, owned)
    {
        outer_exit = 1;
        write_receipt(outer_exit, &[format!("remove scratch: {err}")])?;
    }
    Ok(outer_exit)
}

fn same_dir(path: &Path, owned: DirId) -> bool {
    owned_dir(path).is_ok_and(|current| current == owned)
}

fn exited_nowait(pid: Pid) -> io::Result<bool> {
    let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    Ok(waitid(WaitId::Pid(pid), flags)?.is_some())
}

fn wait_group(
    child: &mut Child,
    mut exited: impl FnMut(Pid) -> io::Result<bool>,
    mut escalate: impl FnMut(Pid) -> bool,
) -> (io::Result<i32>, bool) {
    let pid = Pid::from_child(child);
    let (mut forced, mut wait_err) = (false, None);
    loop {
        match exited(pid) {
            Ok(true) => break,
            Ok(false) if escalate(pid) => {
                forced = true;
                break;
            }
            Ok(false) => sleep(TICK),
            Err(err) => {
                wait_err = Some(err);
                break;
            }
        }
    }
    // Sweep lingering descendants while the leader stays unreaped (PGID remains owned).
    if wait_err.is_none() {
        let _ = kill_process_group(pid, Signal::KILL);
        let _ = kill_process(pid, Signal::KILL);
    }
    let reap_end = Instant::now() + Duration::from_secs(1);
    let reaped = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s.code().unwrap_or(128 + s.signal().unwrap_or(0))),
            Ok(None) if Instant::now() < reap_end => sleep(Duration::from_millis(5)),
            Ok(None) => break Err(io::ErrorKind::TimedOut.into()),
            Err(err) => break Err(err),
        }
    };
    (wait_err.map_or(reaped, Err), forced)
}

fn wait_driver(
    mut child: Child,
    sup: &mut Child,
    cancel: impl Fn() -> bool,
) -> (io::Result<i32>, bool) {
    let (mut hup_deadline, mut eon_crashed) = (None, false);
    let (res, _) = wait_group(&mut child, exited_nowait, |group| {
        if let Some(end) = hup_deadline {
            return Instant::now() >= end;
        }
        let alive = sup.try_wait().is_ok_and(|s| s.is_none());
        if !cancel() && alive {
            return false;
        }
        eon_crashed |= !alive;
        let _ = kill_process_group(group, Signal::HUP);
        hup_deadline = Some(Instant::now() + Duration::from_secs(2));
        false
    });
    eon_crashed |= !sup.try_wait().is_ok_and(|s| s.is_none());
    (res, eon_crashed)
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
        // The headless seat starts empty, and a keyboard that joins after Venus loses its first keys.
        #[cfg(target_os = "linux")]
        let _primer = {
            use crate::frames::seat;
            let socket = seat::socket(&launch);
            (seat::Keyboard::new(&socket)?, seat::Pointer::new(&socket)?)
        };
        launch.start_eon_with(&["--dir", "/tmp/p/home", "--no-anima"])?;
        let (window, pane) = readiness(&mut launch, configured, until)?;
        let path = format!("{}:{}", eon.parent().unwrap().display(), launch.env["PATH"]);
        let pid = launch.processes.children[launch.eon_child.unwrap()].id();
        let mut command = launch.command(&driver[0]);
        command.envs([
            ("PATH", path),
            ("EON_BENCH_WINDOW", window),
            ("EON_BENCH_PANE", pane),
            ("EON_BENCH_PID", pid.to_string()),
        ]);
        let child = command
            .process_group(0)
            .args(&driver[1..])
            .stdin(Stdio::inherit())
            .spawn()?;
        let supervisor = &mut launch.processes.children[launch.eon_child.unwrap()];
        let (res, eon_crashed) = wait_driver(child, supervisor, cancelled);
        let report = match &res {
            Ok(code) => format!("reaped={code}\n"),
            Err(err) => format!("wait: {err}"),
        };
        fs::write(launch.out.join(DRIVER_EXIT), report)?;
        let code = res?;
        if eon_crashed {
            return Err("private Eon exited while driver was running".into());
        }
        Ok(code)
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

pub(crate) const WORST_SOCKET: &str =
    "w/ffffffff/g/g1-0123456789abcdef0123456789abcdef/terminal-9999.sock.management";

pub(crate) fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn live_window_entry(value: &Value) -> Option<&Value> {
    value.get("windows")?.as_array()?.iter().find(|w| {
        field(w, "state") == "live"
            && w.get("current") == Some(&Value::Bool(true))
            && !field(w, "id").is_empty()
    })
}

fn live_window(value: &Value) -> Option<&str> {
    live_window_entry(value).map(|w| field(w, "id"))
}

pub(crate) fn active_pane(value: &Value) -> Option<&str> {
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

pub(crate) fn step_until(until: Instant) -> impl FnMut(bool) -> Option<Instant> {
    move |wait| {
        if wait {
            sleep(TICK);
        }
        let now = Instant::now();
        (now < until).then(|| until.min(now + Duration::from_secs(5)))
    }
}

pub(crate) fn readiness_with(
    configured: bool,
    mut step: impl FnMut(bool) -> Option<Instant>,
    mut run: impl FnMut(&str, &[&str], Instant) -> std::result::Result<(String, String), (bool, String)>,
) -> std::result::Result<(String, String, Value), String> {
    let mut poll = |stage: &str, args: &[&str], ready: &dyn Fn(&Value) -> bool| {
        let mut last = String::from("no reply");
        while let Some(end) = step(false) {
            match run(stage, args, end) {
                Ok((stdout, desc)) => {
                    if let Ok(value) = Value::parse(&stdout)
                        && ready(&value)
                        && step(false).is_some()
                    {
                        return Ok(value);
                    }
                    last = desc;
                }
                Err((true, err)) => return Err(format!("{stage}: {err}")),
                Err((false, err)) => last = err,
            }
            step(true);
        }
        Err(format!(
            "{stage}: readiness deadline elapsed. Last reply: {last}"
        ))
    };
    let inventory = poll("window", &["window", "ls", "--json"], &|v| {
        live_window(v).is_some()
    })?;
    let window = live_window(&inventory).unwrap().to_owned();
    let inspect = ["session", "--window", window.as_str(), "--json"];
    let session = poll("session", &inspect, &|v| active_pane(v).is_some())?;
    let pane = active_pane(&session).unwrap().to_owned();
    let read = &["pane", "read", pane.as_str(), "--window", &window, "--json"];
    let baseline = poll("baseline", read, &|v| {
        field(v, "screen") == "primary" && (configured || has_line(v, "EON-proof>"))
    })?;
    let nonce = format!("{:06x}", crate::environment::monotonic_ns() & 0xffffff);
    let (payload, marker) = nonce_command(&nonce);
    let send = &[
        "pane", "send", &pane, "--window", &window, "--enter", "--json", "--", &payload,
    ];
    poll("nonce send", send, &|_| true)?;
    poll("nonce", read, &|v| nonce_ready(&baseline, v, &marker))?;
    Ok((window, pane, inventory))
}

fn readiness(launch: &mut Headless, configured: bool, until: Instant) -> Result<(String, String)> {
    let (window, pane, _) = readiness_with(configured, step_until(until), |stage, args, end| {
        if eon_exited(launch).map_err(|err| (true, err.to_string()))? {
            return Err((true, "private Eon exited".into()));
        }
        // Once Eon starts, allow discovery to publish its window before Stop.
        if stage != "window" && cancelled() {
            return Err((true, "interrupted".into()));
        }
        let output = launch
            .candidate_output_until(end, &launch.eon, args)
            .map_err(|err| (false, err))?;
        let desc = journey::describe(&output);
        if output.status.success() {
            Ok((String::from_utf8_lossy(&output.stdout).into_owned(), desc))
        } else {
            Err((false, desc))
        }
    })?;
    if cancelled() {
        return Err("nonce: interrupted".into());
    }
    Ok((window, pane))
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
            let opts = options(&args).unwrap();
            assert_eq!(
                (opts.eon, opts.root, opts.configured),
                ("/eon", "/proof", true)
            );
            assert_eq!((opts.evidence, opts.timeout), (None, None));
            assert_eq!(opts.driver, ["/bin/sh", "-i"]);
            assert!(options(&args[..args.len() - 2]).is_none());
            let mut relative = args;
            relative[6] = "sh".into();
            assert!(options(&relative).is_none());
        }
        let parse = |s: &str| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let with_ev = parse("--eon /e --scratch /s --evidence /ev --timeout 30 -- /bin/sh");
        let opts = options(&with_ev).unwrap();
        assert_eq!((opts.evidence, opts.timeout), (Some("/ev"), Some(30)));
        assert!(options(&parse("--eon /e --scratch /s --timeout 0 -- /bin/sh")).is_none());
        assert!(
            options(&parse(
                "--eon /e --scratch /s --timeout 18446744073709551615 -- /bin/sh"
            ))
            .is_none()
        );
    }

    #[test]
    fn evidence_and_finalize_preserve_receipts_custody_and_interrupts() {
        let root = std::env::temp_dir().join(format!("eon-inst-ev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let prep = |p: &Path, s: &Path| create_evidence(p, s, |d| fs::create_dir(d));
        let mk = |name: &str, with_out: bool| {
            let s = root.join(format!("s-{name}"));
            fs::create_dir_all(if with_out { s.join("out") } else { s.clone() }).unwrap();
            if with_out {
                fs::write(s.join("out/ok.txt"), b"ok").unwrap();
            }
            let ev = prep(&root.join(format!("ev-{name}")), &s).unwrap();
            (s, ev)
        };
        let rcpt = |ev: &Path| fs::read_to_string(ev.join(RECEIPT)).unwrap();
        let st = |c| RunState {
            harness_exit: Some(c),
            ..Default::default()
        };
        let check_fin =
            |s: &Path, ev: &Path, state: RunState, int: &dyn Fn() -> bool, want: i32, has: &str| {
                let rc = finalize(s, owned_dir(s).unwrap(), Some(ev), state, int).unwrap();
                let text = rcpt(ev);
                assert_eq!(rc, want, "{text}");
                assert!(text.contains(has), "{text}");
                text
            };
        let (scratch, ev) = mk("main", true);
        fs::create_dir_all(scratch.join("out/sub")).unwrap();
        std::os::unix::fs::symlink(scratch.join("out/ok.txt"), scratch.join("out/link.txt"))
            .unwrap();
        fs::write(scratch.join(DRIVER_EXIT), b"reaped=3\n").unwrap();
        let miss = root.join("no/ev");
        let err_kind = |p: &Path| prep(p, &scratch).unwrap_err().kind();
        assert_eq!(err_kind(&miss), io::ErrorKind::NotFound);
        assert!(!root.join("no").exists());
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&scratch, &alias).unwrap();
        assert!(prep(&alias.join("nested"), &scratch).is_err());
        assert!(prep(&scratch.join("nested"), &alias).is_err());
        let (gone, no_dir) = (root.join("gone"), root.join("never-created"));
        assert!(matches!(preflight(&gone, Some(&no_dir)), Err((false, _))));
        assert!(!no_dir.exists());
        assert_eq!(err_kind(&ev), io::ErrorKind::AlreadyExists);
        let forced = RunState {
            harness_exit: Some(137),
            timed_out: true,
            errors: vec!["Bubblewrap forced kill".into()],
            ..Default::default()
        };
        let want_to =
            "outer_exit=124\nharness_exit=137\ndriver_exit=3\ntimed_out=true\ninterrupted=false\n";
        check_fin(&scratch, &ev, forced, &|| false, 124, want_to);
        assert_eq!(fs::read(ev.join("ok.txt")).unwrap(), b"ok");
        assert!(!ev.join("link.txt").exists());
        assert!(!ev.join("sub").exists());
        assert!(scratch.is_dir());
        let ev_err = prep(&root.join("ev-err"), &scratch).unwrap();
        let empty = RunState::default();
        let bad = finalize(&scratch, (0, 0), Some(&ev_err), empty, &|| false).unwrap();
        let r_err = rcpt(&ev_err);
        let want_none = "outer_exit=1\nharness_exit=none\ndriver_exit=none\n";
        assert_eq!(bad, 1, "changed scratch must exit 1");
        assert!(r_err.contains(want_none), "receipt: {r_err}");
        assert!(r_err.contains("scratch directory changed"), "{r_err}");
        let ev_sp = prep(&root.join("ev-spawn"), &scratch).unwrap();
        let mut cmd = std::process::Command::new("/nonexistent-eon-bench-bin");
        let own = owned_dir(&scratch).unwrap();
        let sp = finish(&mut cmd, &scratch, own, Some(&ev_sp), None).unwrap();
        let r_sp = rcpt(&ev_sp);
        assert_eq!(sp, 1, "spawn failure must exit 1");
        assert!(r_sp.contains("spawn:"), "receipt: {r_sp}");
        assert!(r_sp.contains("scratch retained at"), "receipt: {r_sp}");
        let (s1, ev1) = mk("cancel", false);
        fs::write(s1.join(DRIVER_EXIT), b"reaped=129\n").unwrap();
        let want_c =
            "outer_exit=1\nharness_exit=129\ndriver_exit=129\ntimed_out=false\ninterrupted=true\n";
        check_fin(&s1, &ev1, st(129), &|| true, 1, want_c);
        let (s2, ev2) = mk("custody", true);
        fs::write(s2.join(DRIVER_EXIT), b"reaped=0\n").unwrap();
        fs::create_dir(ev2.join("ok.txt")).unwrap();
        check_fin(&s2, &ev2, st(0), &|| false, 1, "collect evidence:");
        assert!(s2.join("out/ok.txt").exists());
        let (s3, ev3) = mk("late", true);
        fs::write(s3.join(DRIVER_EXIT), b"reaped=0\n").unwrap();
        let want_l =
            "outer_exit=1\nharness_exit=0\ndriver_exit=0\ntimed_out=false\ninterrupted=true\n";
        check_fin(&s3, &ev3, st(0), &|| ev3.join("ok.txt").exists(), 1, want_l);
        assert!(s3.is_dir());
        let (target, link) = (root.join("real-exit"), root.join("link-exit"));
        fs::write(&target, b"reaped=3\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(DriverReaped::read(&link).is_err());
        fs::write(&target, b"reaped=3\nouter_exit=0\n").unwrap();
        assert!(DriverReaped::read(&target).is_err());
        let (s4, ev4) = mk("unconf", true);
        fs::write(s4.join(DRIVER_EXIT), b"reaped=0\n").unwrap();
        let r4 = check_fin(&s4, &ev4, RunState::default(), &|| false, 1, want_none);
        assert!(!ev4.join("ok.txt").exists(), "must skip collect");
        assert!(s4.join("out/ok.txt").exists(), "must keep scratch");
        assert!(r4.contains("scratch retained at"), "receipt: {r4}");
        let (s5, ev5) = mk("rmfail", false);
        fs::write(s5.join(DRIVER_EXIT), b"reaped=0\n").unwrap();
        let locked = s5.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::write(locked.join("f"), b"x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        let r5 = check_fin(&s5, &ev5, st(0), &|| false, 1, "outer_exit=1\n");
        assert!(r5.contains("remove scratch:"), "receipt: {r5}");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
        let p_alias = root.join("ev-parent");
        std::os::unix::fs::symlink(&root, &p_alias).unwrap();
        let post = p_alias.join("post-mkdir");
        let dir = create_evidence(&post, &s4, |d| {
            fs::create_dir(d).and_then(|()| fs::remove_dir(d))
        })
        .unwrap();
        assert_eq!(dir, fs::canonicalize(&root).unwrap().join("post-mkdir"));
        let (scratch, evidence) = mk("inner-exited", true);
        fs::write(scratch.join("driver-started"), []).unwrap();
        let mut inner = std::process::Command::new("/bin/sh");
        inner.args(["-c", "exit 0"]).process_group(0);
        let owned = owned_dir(&scratch).unwrap();
        let exit = finish(&mut inner, &scratch, owned, Some(&evidence), None).unwrap();
        let receipt = rcpt(&evidence);
        assert_eq!(exit, 1, "{receipt}");
        assert!(scratch.join("out/ok.txt").is_file());
        assert!(!evidence.join("ok.txt").exists());
        assert!(receipt.contains("harness_exit=0\n"), "{receipt}");
        assert!(receipt.contains("driver_exit=none\n"), "{receipt}");
        assert!(receipt.contains("driver reap unconfirmed"), "{receipt}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn wait_group_preserves_exit_at_deadline_and_sigkill_137() {
        let spawn = |script| {
            std::process::Command::new("/bin/sh")
                .args(["-c", script])
                .process_group(0)
                .spawn()
                .unwrap()
        };
        let exited = |script| {
            let ch = spawn(script);
            while !exited_nowait(Pid::from_child(&ch)).unwrap() {
                sleep(Duration::from_millis(5));
            }
            ch
        };
        let (res1, forced1) = wait_group(&mut exited("exit 7"), exited_nowait, |_| true);
        assert_eq!(res1.unwrap(), 7);
        assert!(!forced1);
        let (res2, forced2) = wait_group(
            &mut spawn("trap '' HUP; exec sleep 30"),
            exited_nowait,
            |_| true,
        );
        assert_eq!(res2.unwrap(), 137);
        assert!(forced2);
        let mut ch3 = exited("exit 7");
        let pid3 = Pid::from_child(&ch3);
        let (err3, f3) = wait_group(&mut ch3, |_| Err(io::Error::other("waitid")), |_| false);
        assert!(err3.is_err(), "probe error must return Err");
        assert!(!f3, "probe error must not mark forced kill");
        assert!(exited_nowait(pid3).is_err(), "zombie must be reaped");
        let mut ch5 = spawn("exec sleep 30");
        let t0 = Instant::now();
        let (err5, f5) = wait_group(&mut ch5, |_| Err(io::Error::other("waitid")), |_| false);
        let elapsed = t0.elapsed();
        let still_live = ch5.try_wait().unwrap().is_none();
        ch5.kill().unwrap();
        ch5.wait().unwrap();
        assert!(still_live, "fixture must still be live after the wait");
        assert!(err5.is_err(), "live probe error must return Err");
        assert!(!f5, "live probe error must not mark forced kill");
        assert!(elapsed < Duration::from_secs(5), "reap must be bounded");
        let (mut sup, drv) = (exited("exit 1"), exited("exit 0"));
        let (res4, crashed) = wait_driver(drv, &mut sup, || false);
        assert_eq!(res4.unwrap(), 0);
        assert!(crashed);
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
        let endpoint = |size| {
            Path::new(&format!("/{}", "r".repeat(size - WORST_SOCKET.len() - 2))).join(WORST_SOCKET)
        };
        assert!(socket_path_fits(
            &Path::new(ROOT).join("r").join(WORST_SOCKET)
        ));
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

    #[test]
    fn readiness_with_walks_stages_and_reports_last_reply_on_failure() {
        let mut marker = String::new();
        let mut reads = 0u32;
        let mut budget = 16u8;
        let end = Instant::now();
        let win = r#"{"windows":[{"state":"live","current":true,"id":"w1","generation":"g1","started_at":10}]}"#;
        let ses = r#"{"active_tab":"t1","tabs":[{"id":"t1","pending":false,"panes":[{"id":"p1","live":true}]}]}"#;
        let hdr = r#""window":"w1","generation":"g1","terminal":"t1","screen":"primary""#;
        let run = |_: &str, args: &[&str], _: Instant| {
            let reply = match args {
                ["window", ..] => win.to_owned(),
                ["session", ..] => ses.to_owned(),
                ["pane", "send", ..] => {
                    let hex = args.last().unwrap().split('\'').nth(5).unwrap();
                    marker = format!("eon-ok-{hex}");
                    "{}".to_owned()
                }
                ["pane", "read", ..] => {
                    reads += 1;
                    let text = if reads == 1 { "EON-proof>" } else { &marker };
                    format!(r#"{{{hdr},"revision":{reads},"text":"{text}"}}"#)
                }
                _ => return Err((true, "unexpected".into())),
            };
            Ok((reply.clone(), reply))
        };
        let step_ok = |wait: bool| {
            budget = budget.saturating_sub(u8::from(wait));
            (budget > 0).then_some(end)
        };
        let (w, p, inv) = readiness_with(false, step_ok, run).unwrap();
        assert_eq!((w.as_str(), p.as_str()), ("w1", "p1"));
        assert_eq!(field(live_window_entry(&inv).unwrap(), "generation"), "g1");
        let mut left = 2u8;
        let step_timeout = |wait: bool| {
            left = left.saturating_sub(u8::from(wait));
            (left > 0).then_some(end)
        };
        let err =
            readiness_with(false, step_timeout, |_, _, _| Err((false, "last".into()))).unwrap_err();
        assert!(err.contains("window: readiness deadline elapsed. Last reply: last"));
        let once = |wait: bool| (!wait).then_some(end);
        let aborted =
            readiness_with(false, once, |_, _, _| Err((true, "exited".into()))).unwrap_err();
        assert_eq!(aborted, "window: exited");
    }
}
