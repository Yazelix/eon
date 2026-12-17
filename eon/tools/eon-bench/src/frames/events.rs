//! Event-path fixtures (eon-33cww.4): input-method echo, a moving caret,
//! held repeat, configure and modifier storms, judged only from Venus's own
//! `WAYLAND_DEBUG=client` protocol log.
#![cfg_attr(
    not(target_os = "linux"),
    allow(
        dead_code,
        unused_assignments,
        reason = "only the CLI runs on non-Linux hosts outside the fixture tests"
    )
)]
use super::*;
use crate::{launcher::OutputSize, response};
#[cfg(target_os = "linux")]
use native::{directory_workers, json, pause, wait, worker_done};
#[cfg(target_os = "linux")]
use std::{io::Write, os::unix::net::UnixDatagram};

#[cfg(any(target_os = "linux", test))]
mod hyprland;

const NESTED_HINT: &str =
    "use nix run .#bench-wayland -- events --compositor hyprland --renderer /dev/dri/renderD<N>";

const USAGE: &str = "eon-bench events --eon LABEL=PATH --revision LABEL=COMMIT --candidate-tree LABEL=TREE --source-tree BENCH_TREE --out NEW_DIR [OPTIONS]";
const FIXTURES: [&str; 8] = [
    "static-echo",
    "moving-caret-30",
    "moving-caret-60",
    "held-repeat",
    "configure-storm",
    "modifier-storm",
    "seat-capability",
    "key-dispatch",
];
/// Fixtures driven by the bounded echo input method instead of fcitx5.
const ECHO_FIXTURES: [&str; 3] = ["static-echo", "seat-capability", "key-dispatch"];
/// Proactive echo commits; P0's pane reached 12,000 in one epoch.
const ECHO_COMMITS: u64 = 2000;
const CARET_TICKS: u64 = 120;
const HOLD_MS: u64 = 2000;
/// Grace after the logged release for repeat bytes already in flight.
const SETTLE_MS: u64 = 300;
/// Caret moves per tick, flushed apart, so updates outnumber frames.
const CARET_MOVES: u64 = 4;
const TOGGLES: u64 = 20;
const MODES: u64 = 10;
const MODIFIER_PAIRS: u64 = 200;
const REPEAT_DELAY: u64 = 300;
const REPEAT_RATE: u64 = 25;
// evdev key codes.
const KEY_X: u32 = 45;
const KEY_A: u32 = 30;
const KEY_V: u32 = 47;
const KEY_ESC: u32 = 1;
const KEY_LEFTSHIFT: u32 = 42;
const KEY_LEFTCTRL: u32 = 29;
const KEY_KP1: u32 = 79;
const KEY_KPENTER: u32 = 96;
const KEY_F13: u32 = 183;
const KEY_UNKNOWN: u32 = 240;
#[cfg(target_os = "linux")]
const KITTY_QUERY_REPLY: &[u8] = b"\x1b[?11u";
const REPEAT_X: &[u8] = b"\x1b[120;1:2u";
#[cfg(target_os = "linux")]
const RELEASE_X: &[u8] = b"\x1b[120;1:3u";
#[cfg(target_os = "linux")]
const FENCE_PASTE: &[u8] = b"\x1b[200~EONFENCE\x1b[201~";
#[cfg(target_os = "linux")]
const DRAIN_RELEASE: &[u8] = b"\x1b[97;1:3u";
/// Expected PTY stream after `KEY_X` press + repeats under Kitty mode 11 and bracketed paste.
const KEY_DISPATCH_TAIL: &[u8] = concat!(
    "\x1b[120;1:3u",
    "\x1b[57400u\x1b[57400;1:3u",
    "\x1b[57414u\x1b[57414;1:3u",
    "\x1b[200~EONPASTE1\x1b[201~",
    "\x1b[57442u\x1b[57441u",
    "\x1b[200~EONPASTE2\x1b[201~",
    "\x1b[57441;6:3u\x1b[57442;6:3u",
    "\x1b[200~EONFENCE\x1b[201~",
    "\x1b[97u\x1b[97;1:3u",
)
.as_bytes();

pub struct Options {
    settings: suite::Settings,
    candidates: Vec<Candidate>,
    renderer: Renderer,
    compositor: &'static str,
    #[cfg(target_os = "linux")]
    source_tree: String,
    #[cfg(any(target_os = "linux", test))]
    fixtures: Vec<String>,
    #[cfg(target_os = "linux")]
    deadline: Duration,
}

fn help() -> String {
    format!(
        "{USAGE}\n\n\
Linux/Wayland only. Private compositor with real fcitx5 (an echo input method for\n\
static-echo, seat-capability and key-dispatch); never the desktop or profile.\n\
  --eon, --revision, --candidate-tree, --source-tree, --renderer  as in frames\n\
  --compositor NAME       sway (default) or hyprland with .#bench-wayland\n\
  --only FIXTURE           repeat; default all: {}\n\
  --deadline SECONDS       30..600 per cell (default 180)\n\n\
Each cell writes receipt.json with pass, fail or error and window counts from\n\
Venus's protocol log; result.json gathers them. A cell that does not pass fails\n\
the run; one that leaves private processes behind stops the remaining cells.\n\n{}",
        FIXTURES.join(", "),
        suite::settings_help()
    )
}

pub fn options(args: &[String]) -> Result<Options> {
    let (settings, flags) = suite::parse(
        args,
        USAGE,
        help,
        &[
            "--eon",
            "--revision",
            "--candidate-tree",
            "--source-tree",
            "--renderer",
            "--compositor",
            "--only",
            "--deadline",
        ],
    )?;
    let mut compositor = None;
    for (_, value) in flags.iter().filter(|(flag, _)| flag == "--compositor") {
        let selected = match value.as_str() {
            "sway" => "sway",
            "hyprland" => "hyprland",
            _ => return Err("--compositor must be sway or hyprland".into()),
        };
        if compositor.replace(selected).is_some() {
            return Err("repeated --compositor".into());
        }
    }
    let compositor = compositor.unwrap_or("sway");
    let (candidates, source_tree, renderer, flags) = super::candidates(flags).map_err(|err| {
        if compositor == "hyprland" {
            format!("{err}; {NESTED_HINT}")
        } else {
            err
        }
    })?;
    if compositor == "hyprland" && renderer.0 == "lavapipe" {
        return Err(format!("Hyprland requires a render node; {NESTED_HINT}"));
    }
    let (mut fixtures, mut deadline) = (Vec::new(), None);
    for (flag, value) in flags {
        if flag == "--only" {
            if !FIXTURES.contains(&value.as_str()) || fixtures.contains(&value) {
                return Err("unknown or repeated fixture".into());
            }
            fixtures.push(value);
        } else if flag == "--deadline" && deadline.replace(suite::number(&flag, &value)?).is_some()
        {
            return Err("repeated --deadline".into());
        }
    }
    let deadline = deadline.unwrap_or(180);
    if !(30..=600).contains(&deadline) {
        return Err("--deadline must be 30..600".into());
    }
    if fixtures.is_empty() {
        fixtures = FIXTURES.iter().map(|s| (*s).into()).collect();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (source_tree, deadline);
    Ok(Options {
        settings,
        candidates,
        renderer,
        compositor,
        #[cfg(target_os = "linux")]
        source_tree,
        #[cfg(any(target_os = "linux", test))]
        fixtures,
        #[cfg(target_os = "linux")]
        deadline: Duration::from_secs(deadline),
    })
}

pub fn run(args: &[String], options: &Options) -> Result {
    isolate(
        args,
        &options.settings,
        &options.candidates,
        &options.renderer,
        "events",
    )
}

pub fn run_inner(options: &Options) -> Result {
    #[cfg(target_os = "linux")]
    {
        let out = &options.settings.out;
        let tools = (options.compositor == "hyprland")
            .then(|| hyprland::Tools::preflight(&options.renderer))
            .transpose()?;
        let mut cells = Vec::new();
        let (mut failed, mut aborted) = (0, None);
        'cells: for fixture in &options.fixtures {
            for candidate in &options.candidates {
                let id = format!("{fixture}-{}", candidate.label);
                let dir = out.join(&id);
                fs::create_dir(&dir).map_err(error)?;
                eprintln!("events: {id}");
                let (result, counts, failures) =
                    match sample(options, candidate, fixture, &dir, tools.as_ref()) {
                        Ok(Ok((counts, failures))) if failures.is_empty() => {
                            ("pass", counts, failures)
                        }
                        Ok(Ok((counts, failures))) => ("fail", counts, failures),
                        Ok(Err(e)) => ("error", Value::Null, vec![e]),
                        Err(e) => {
                            aborted = Some(format!("{id}: {e}"));
                            ("error", Value::Null, vec![e])
                        }
                    };
                failed += usize::from(result != "pass");
                eprintln!("events: {id} {result} {failures:?}");
                let cell = object([
                    ("run", id.as_str().into()),
                    ("fixture", fixture.as_str().into()),
                    ("candidate", candidate.label.as_str().into()),
                    ("candidate_revision", candidate.revision.as_str().into()),
                    ("candidate_tree", candidate.tree.as_str().into()),
                    ("renderer", options.renderer.0.as_str().into()),
                    ("compositor", options.compositor.into()),
                    (
                        "input_method",
                        match fixture.as_str() {
                            f if ECHO_FIXTURES.contains(&f) => "echo peer".into(),
                            _ => fs::read_to_string(dir.join("fcitx5-version.txt"))
                                .map_or("fcitx5".into(), |v| format!("fcitx5 {}", v.trim())),
                        }
                        .into(),
                    ),
                    ("result", result.into()),
                    (
                        "failures",
                        Value::Array(failures.into_iter().map(Value::from).collect()),
                    ),
                    ("counts", counts),
                ]);
                fs::write(dir.join("receipt.json"), cell.to_pretty()).map_err(error)?;
                cells.push(cell);
                if aborted.is_some() {
                    break 'cells;
                }
            }
        }
        let result = object([
            ("schema", 1u64.into()),
            ("tool", "eon-bench-events".into()),
            ("suite", "events".into()),
            ("result", if failed == 0 { "pass" } else { "fail" }.into()),
            ("source_tree", options.source_tree.as_str().into()),
            ("requested_renderer", options.renderer.0.as_str().into()),
            (
                "conditions",
                object([
                    ("compositor", options.compositor.into()),
                    ("echo_commits", ECHO_COMMITS.into()),
                    ("caret_ticks", CARET_TICKS.into()),
                    ("caret_moves_per_tick", CARET_MOVES.into()),
                    ("repeat_settle_ms", SETTLE_MS.into()),
                    ("hold_ms", HOLD_MS.into()),
                    (
                        "repeat",
                        format!("delay {REPEAT_DELAY} ms, rate {REPEAT_RATE} Hz").into(),
                    ),
                    ("fullscreen_toggles", TOGGLES.into()),
                    ("mode_changes", MODES.into()),
                    ("modifier_pairs", MODIFIER_PAIRS.into()),
                ]),
            ),
            ("cells", Value::Array(cells)),
        ]);
        fs::write(out.join("result.json"), result.to_pretty()).map_err(error)?;
        native::write_manifest(out)?;
        if let Some(cause) = aborted {
            return Err(format!("stopped after an unclean cell: {cause}"));
        }
        if failed > 0 {
            return Err(format!("{failed} event cell(s) did not pass"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = options;
        Err("events requires Linux/Wayland".into())
    }
}

#[cfg(target_os = "linux")]
fn raw_stdin() -> Result<std::io::Stdin> {
    let stdin = std::io::stdin();
    let mut mode = rustix::termios::tcgetattr(&stdin).map_err(error)?;
    mode.make_raw();
    rustix::termios::tcsetattr(&stdin, rustix::termios::OptionalActions::Now, &mode)
        .map_err(error)?;
    Ok(stdin)
}

#[cfg(target_os = "linux")]
fn poll_stdin(stdin: &std::io::Stdin, bytes: &mut [u8]) -> Result<usize> {
    let mut fd = [rustix::event::PollFd::new(
        stdin,
        rustix::event::PollFlags::IN,
    )];
    let wait = rustix::event::Timespec {
        tv_sec: 0,
        tv_nsec: 20_000_000,
    };
    if rustix::event::poll(&mut fd, Some(&wait)).map_err(error)? > 0 {
        rustix::io::read(stdin, bytes).map_err(error)
    } else {
        Ok(0)
    }
}

/// The pane child's part of a fixture, after the frames workload's `go`.
#[cfg(target_os = "linux")]
pub(super) fn payload(name: &str, root: &Path, dir: &Path, deadline: Instant) -> Option<Result> {
    let finished = || root.join("finish").is_file();
    let mut out = std::io::stdout();
    Some(match name {
        "moving-caret-30" | "moving-caret-60" => (|| {
            let (rows, _) = child::grid().ok_or("pane has no grid")?;
            let step = if name.ends_with("30") {
                33_333_333
            } else {
                16_666_667
            };
            let start = environment::monotonic_ns();
            let mut put = |text: String| write!(out, "{text}").and_then(|()| out.flush());
            for n in 0..CARET_TICKS {
                put(format!("\x1b[{rows};1H\x1b[2K{n:03}")).map_err(error)?;
                for k in 0..CARET_MOVES {
                    put(format!("\x1b[{rows};{}H", 6 + (CARET_MOVES * n + k) % 60))
                        .map_err(error)?;
                    std::thread::sleep(Duration::from_millis(2));
                }
                pause(start + (n + 1) * step, deadline)?;
            }
            put(format!("\x1b[{rows};1H")).map_err(error)?;
            child::publish(&dir.join("ticked"), "")
        })(),
        "held-repeat" => (|| {
            let stdin = raw_stdin()?;
            let (mut count, mut bytes) = (0, [0; 256]);
            child::publish(&dir.join("count"), "0")?;
            while !finished() && Instant::now() < deadline {
                let n = poll_stdin(&stdin, &mut bytes)?;
                if n > 0 {
                    count += bytes[..n].iter().filter(|b| **b == b'x').count();
                    child::publish(&dir.join("count"), &count.to_string())?;
                    write!(out, "\r{count} ")
                        .and_then(|()| out.flush())
                        .map_err(error)?;
                }
            }
            Ok(())
        })(),
        "key-dispatch" => (|| {
            let stdin = raw_stdin()?;
            write!(out, "\x1b[>11u\x1b[?2004h\x1b[?u")
                .and_then(|()| out.flush())
                .map_err(error)?;
            let (mut buf, mut chunk, mut ready) = (Vec::new(), [0; 256], false);
            wait(deadline, "the final key-dispatch drain", || {
                let n = poll_stdin(&stdin, &mut chunk)?;
                if n == 0 && finished() {
                    child::publish_bytes(&dir.join("bytes"), &buf)?;
                    return Ok(true);
                }
                if n == 0 {
                    return Ok(false);
                }
                buf.extend_from_slice(&chunk[..n]);
                if !ready {
                    if let Some(pos) = buf
                        .windows(KITTY_QUERY_REPLY.len())
                        .position(|w| w == KITTY_QUERY_REPLY)
                    {
                        buf.drain(..pos + KITTY_QUERY_REPLY.len());
                        child::publish_bytes(&dir.join("bytes"), &buf)?;
                        child::publish(&dir.join("raw"), "")?;
                        ready = true;
                    }
                } else {
                    child::publish_bytes(&dir.join("bytes"), &buf)?;
                }
                Ok(false)
            })
        })(),
        // Keep the caret on the bottom row, so every height change moves it.
        "configure-storm" => (|| {
            let mut grid = child::grid();
            while !finished() && Instant::now() < deadline {
                if child::grid() != grid {
                    grid = child::grid();
                    write!(out, "\x1b[999;1H")
                        .and_then(|()| out.flush())
                        .map_err(error)?;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        })(),
        _ => return None,
    })
}

#[cfg(target_os = "linux")]
fn sample(
    options: &Options,
    candidate: &Candidate,
    fixture: &str,
    dir: &Path,
    tools: Option<&hyprland::Tools>,
) -> Result<Result<(Value, Vec<String>)>> {
    // The outer error means the environment is no longer clean, so later
    // cells must not run; the inner one is this cell's own error.
    let deadline = Instant::now() + options.deadline;
    let mut launch = Headless::new(dir, &candidate.path, WindowMode::Fullscreen)?;
    options.renderer.apply(&mut launch)?;
    let fonts = terminals::tool("frames_fontconfig")?;
    launch
        .env
        .insert("FONTCONFIG_FILE".into(), fonts.display().to_string());
    launch.env.insert("WAYLAND_DEBUG".into(), "client".into());
    let mut sway = fs::OpenOptions::new()
        .append(true)
        .open(dir.join("sway.conf"))
        .map_err(error)?;
    write!(sway, "input type:keyboard repeat_delay {REPEAT_DELAY}\ninput type:keyboard repeat_rate {REPEAT_RATE}\n").map_err(error)?;
    if tools.is_some() {
        fs::write(
            dir.join("renderer.txt"),
            format!(
                "{}\n{}\n",
                options.renderer.0, launch.env["VK_DRIVER_FILES"]
            ),
        )
        .map_err(error)?;
        launch.env.insert(
            "EON_VENUS_FRAME_TIMINGS".into(),
            dir.join("frames.jsonl").display().to_string(),
        );
    }
    let shell = [
        std::env::current_exe()
            .map_err(error)?
            .display()
            .to_string(),
        "frames-workload".into(),
        dir.display().to_string(),
        fixture.into(),
        "1".into(),
        "-".into(),
        "-".into(),
    ];
    let shell = Value::Array(shell.into_iter().map(Value::from).collect()).to_pretty();
    fs::write(dir.join("config/config.toml"), format!("[shell]\ncommand = {}\n[anima]\nenabled = false\n[session]\nanimate_working_badge = false\n[bar]\nwidgets = []\n[terminal]\nfont_family = \"DejaVu Sans Mono\"\nfont_size = 16\n", shell.trim())).map_err(error)?;
    fs::write(
        dir.join("payload.vt"),
        "\x1b[0m\x1b[2J\x1b[HEON EVENTS READY\x1b[999;1H\x1b[?25h\x1b[2 q",
    )
    .map_err(error)?;
    let mut collector = if fixture == "key-dispatch" {
        let trace = Path::new(&launch.env["XDG_RUNTIME_DIR"]).join("trace");
        let socket = UnixDatagram::bind(&trace).map_err(error)?;
        launch
            .env
            .insert("EON_BENCH_TRACE".into(), trace.display().to_string());
        launch
            .env
            .insert("EON_BENCH_TRACE_BLOCKING".into(), "1".into());
        Some(response::Collector::start(
            socket,
            fs::File::create(dir.join("trace.tsv")).map_err(error)?,
        )?)
    } else {
        None
    };
    let mut events = Vec::new();
    let mut nested = None;
    let mut kd = None;
    let measured = drive(
        &mut launch,
        fixture,
        deadline,
        tools,
        &mut nested,
        collector.as_ref(),
        &mut events,
        &mut kd,
    );
    let stopped = launch.stop_eon();
    let _ = child::publish(&dir.join("finish"), "");
    let _ = child::publish(&dir.join("release"), "");
    let graceful = nested
        .as_ref()
        .map_or(Ok(()), |nested| nested.stop(&mut launch));
    for err in [&stopped, &graceful]
        .into_iter()
        .filter_map(|r| r.as_ref().err())
    {
        eprintln!("events cleanup: {err}");
    }
    // Daemonized children leave cleanup's tree; remember every marked one.
    let scanned = fs::read_dir("/proc").map(|entries| {
        for entry in entries.flatten() {
            if let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) {
                launch.processes.remember(pid);
            }
        }
    });
    let cleaned = launch.processes.cleanup();
    scanned.map_err(error)?;
    let trace_ok = match collector.as_mut() {
        Some(c) => c
            .finish(response::COLLECTOR_STOP)
            .and_then(|()| c.drain(&mut events))
            .and_then(|()| response::trace_complete_for(&events, &["venus", "runtime", "orbit"])),
        None => Ok(()),
    };
    let own = std::process::id();
    let left = || -> Result<Vec<String>> {
        Ok(crate::launcher::namespace_processes()?
            .into_keys()
            .filter(|pid| *pid != 1 && *pid != own)
            .map(|pid| {
                let line = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
                format!(
                    "{pid} {}",
                    String::from_utf8_lossy(&line).replace('\0', " ")
                )
            })
            .collect())
    };
    // Killed processes may still be exiting; give them the same second.
    let settled = Instant::now() + Duration::from_secs(1);
    while !left()?.is_empty() && Instant::now() < settled {
        std::thread::sleep(Duration::from_millis(10));
    }
    let left = left()?;
    if tools.is_some() {
        let owned = &launch.processes.known;
        fs::write(dir.join("cleanup.txt"), format!(
            "eon_stop={stopped:?}\nhyprland_exit={graceful:?}\nowned={owned:?}\nremaining={left:?}\n"
        )).map_err(error)?;
    }
    if !cleaned || !left.is_empty() {
        return Err(format!("private processes remain after cleanup: {left:?}"));
    }
    Ok(measured.and_then(|(counts, failures, windows)| {
        stopped.and(graceful).and(trace_ok)?;
        let (mut counts, failures) = match kd {
            Some(kd) => {
                let log = Log::read(&dir.join("eon.log"))?;
                key_dispatch(
                    &log,
                    &kd.bytes,
                    &events,
                    kd.step3,
                    kd.fence_start,
                    kd.before_fence,
                    kd.sends,
                )
            }
            None => (counts, failures),
        };
        // Readiness evidence: the eon.log byte offsets bounding each window; the
        // first is where the startup barrier released.
        if let Value::Object(fields) = &mut counts {
            let bytes = windows.iter().map(|&b| Value::from(b as u64)).collect();
            fields.push(("window_bytes".into(), Value::Array(bytes)));
        }
        Ok((counts, failures))
    }))
}

#[cfg(target_os = "linux")]
struct KeyDispatch {
    step3: std::ops::Range<usize>,
    fence_start: usize,
    before_fence: usize,
    sends: u64,
    bytes: Vec<u8>,
}

/// Waits until the log stops growing across two polls 100 ms apart.
#[cfg(target_os = "linux")]
fn quiet(log: &Path, deadline: Instant) -> Result<usize> {
    let size = || fs::metadata(log).map(|m| m.len() as usize).map_err(error);
    let mut last = size()?;
    loop {
        pause(environment::monotonic_ns() + 100_000_000, deadline)?;
        let now = size()?;
        if now == last {
            return Ok(now);
        }
        last = now;
    }
}

#[cfg(target_os = "linux")]
#[expect(
    clippy::too_many_arguments,
    reason = "borrows the fixture session state owned by sample()"
)]
fn drive<'a>(
    launch: &mut Headless,
    fixture: &str,
    deadline: Instant,
    tools: Option<&'a hyprland::Tools>,
    state: &mut Option<hyprland::Nested<'a>>,
    collector: Option<&response::Collector>,
    events: &mut Vec<response::Event>,
    kd_out: &mut Option<KeyDispatch>,
) -> Result<(Value, Vec<String>, Vec<usize>)> {
    let dir = launch.out.clone();
    let path = dir.join("eon.log");
    let log = || Log::read(&path);
    let size = || fs::metadata(&path).map(|m| m.len() as usize).map_err(error);
    let sway = tools
        .map_or(Some("sway"), |tools| tools.sway.to_str())
        .ok_or("non-UTF8 Sway path")?;
    launch.start_sway_until(sway, BusPolicy::Private, deadline)?;
    launch.output_size.check_outputs(&terminals::sway(
        launch,
        deadline,
        &["-t", "get_outputs", "-r"],
    )?)?;
    if let Some(tools) = tools {
        hyprland::Nested::start(tools, state, launch, deadline)?;
    }
    let nested = state.as_ref();
    // The headless seat has no keyboard until this one joins; without it Venus
    // gets no wl_keyboard and no text input.
    let mut keyboard = seat::Keyboard::new(&seat::socket(launch))?;
    launch.start_eon()?;
    let dispatch = |launch: &Headless, sway: &str, hypr: &str| match nested {
        Some(nested) => nested.dispatch(launch, deadline, hypr),
        None => terminals::sway(launch, deadline, &[sway]).map(|_| ()),
    };
    // The workspace starts its shell once the CLI names the tab's directory.
    let here = dir.to_str().ok_or("non-UTF8 output")?;
    wait(deadline, "candidate workspace CLI", || {
        Ok(native::eon(
            launch,
            deadline,
            &["tab", "directory", "t1", "--json", "--", here],
        )
        .is_ok())
    })?;
    wait(deadline, "pane workload", || {
        Ok(directory_workers(&dir)?.len() == 1)
    })?;
    child::publish(&dir.join("setup"), "")?;
    let worker = directory_workers(&dir)?.remove(0);
    wait(deadline, "pane payload", || {
        Ok(worker.join("ready").is_file())
    })?;
    // As in P0: focus away, start the input method, focus back, so keyboard
    // focus and the text input's enter arrive together once attached (Sway
    // enters text inputs only while an input method exists).
    wait(deadline, "the Venus window", || {
        if let Some(nested) = nested {
            return Ok(nested.fullscreen(launch, deadline).is_some());
        }
        let tree = terminals::sway(launch, deadline, &["-t", "get_tree", "-r"])?;
        Ok(terminals::window(&tree).is_some())
    })?;
    dispatch(
        launch,
        "workspace away",
        r#"hl.dsp.focus({ workspace = "2" })"#,
    )?;
    let mut echo = None;
    if ECHO_FIXTURES.contains(&fixture) {
        echo = Some(seat::Echo::new(&seat::socket(launch))?);
    } else {
        let profile = dir.join("fcitx/fcitx5");
        fs::create_dir_all(&profile).map_err(error)?;
        fs::write(profile.join("profile"), "[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=keyboard-us\n\n[Groups/0/Items/0]\nName=keyboard-us\nLayout=\n\n[GroupOrder]\n0=Default\n").map_err(error)?;
        let fcitx5 = terminals::tool("fcitx5")?;
        let version = terminals::call(launch, deadline, &fcitx5, &["--version"])?;
        fs::write(dir.join("fcitx5-version.txt"), version).map_err(error)?;
        launch.env.insert(
            "XDG_CONFIG_HOME".into(),
            dir.join("fcitx").display().to_string(),
        );
        let started = launch.spawn(
            fcitx5.to_str().ok_or("non-UTF8 fcitx5 path")?,
            &[
                "--disable",
                "all",
                "--enable",
                "wayland,waylandim,keyboard,dbus",
            ],
            "fcitx5.log",
        );
        launch.env.remove("XDG_CONFIG_HOME");
        started?;
        wait(deadline, "fcitx5 input method", || {
            Ok(fs::read_to_string(dir.join("fcitx5.log"))
                .is_ok_and(|t| t.contains(".get_input_method(")))
        })?;
    }
    dispatch(
        launch,
        "workspace back_and_forth",
        r#"hl.dsp.focus({ workspace = "1" })"#,
    )?;
    // Startup readiness: the IME is active and Venus has published its caret.
    // Builds before 30dde7b1 leave keyboard focus on the tabs when the pane
    // attaches after their first snapshot, which keeps IME off; Escape returns
    // it to the terminal, as P0 did, and repeats while Venus may not have
    // applied the attachment yet (elsewhere the pane gets one ESC byte).
    let mut escaped: Option<Instant> = None;
    wait(deadline, "active input method", || {
        let active = match &mut echo {
            Some(echo) => echo.active()?,
            None => fs::read_to_string(dir.join("fcitx5.log")).is_ok_and(|t| activated(&t)),
        };
        if !active && escaped.is_none_or(|at| at.elapsed() >= Duration::from_millis(500)) {
            keyboard.key(KEY_ESC, true)?;
            keyboard.key(KEY_ESC, false)?;
            escaped = Some(Instant::now());
        }
        Ok(active)
    })?;
    wait(deadline, "Venus caret publication", || Ok(log()?.ready()))?;
    if let Some(nested) = nested.filter(|_| fixture == "configure-storm") {
        nested.capture(launch, deadline)?;
    }
    let start = quiet(&path, deadline)?;
    let rows = || -> Result<u64> {
        json(launch, deadline, &["pane", "read", "p1", "--json"])?
            .get("rows")
            .and_then(Value::as_u64)
            .ok_or("candidate lacks pane rows".into())
    };
    let mut custom = None;
    let windows = match fixture {
        "static-echo" => {
            let echo = echo.as_mut().ok_or("missing echo")?;
            echo.burst(ECHO_COMMITS as u32, Duration::from_millis(2))?;
            vec![start, quiet(&path, deadline)?]
        }
        "moving-caret-30" | "moving-caret-60" => {
            child::publish(&dir.join("go"), "")?;
            // The payload parks the caret in column 1 after its last tick, so
            // the motion has been presented once that publication is logged.
            wait(deadline, "the parked caret", || {
                Ok(worker.join("ticked").is_file() && log()?.parked(start))
            })?;
            let tail = quiet(&path, deadline)?;
            pause(environment::monotonic_ns() + 1_000_000_000, deadline)?;
            vec![start, tail, quiet(&path, deadline)?]
        }
        "held-repeat" => {
            child::publish(&dir.join("go"), "")?;
            wait(deadline, "raw sink", || Ok(worker.join("count").is_file()))?;
            let count = || -> Result<u64> {
                fs::read_to_string(worker.join("count"))
                    .map_err(error)?
                    .parse()
                    .map_err(error)
            };
            let start = quiet(&path, deadline)?;
            keyboard.key(KEY_X, true)?;
            pause(environment::monotonic_ns() + HOLD_MS * 1_000_000, deadline)?;
            keyboard.key(KEY_X, false)?;
            keyboard.roundtrip()?;
            wait(deadline, "logged key release", || {
                Ok(log()?.released(start, KEY_X))
            })?;
            // A bounded settle for bytes in flight at the release: a stuck
            // repeat never settles, so it must show up in the dwell instead.
            pause(
                environment::monotonic_ns() + SETTLE_MS * 1_000_000,
                deadline,
            )?;
            let fence = size()?;
            let info = log()?.repeat(start).filter(|r| r.0 > 0);
            let (held, info) = (count()?, info.ok_or("no repeat_info")?);
            let dwell = info.1 + 3 * 1000 / info.0;
            pause(environment::monotonic_ns() + dwell * 1_000_000, deadline)?;
            custom = Some(held_repeat(
                &log()?,
                start,
                fence,
                held,
                count()?.saturating_sub(held),
                info,
            ));
            vec![start, fence]
        }
        "configure-storm" => {
            child::publish(&dir.join("go"), "")?;
            for step in 0..TOGGLES {
                let from = size()?;
                dispatch(
                    launch,
                    "fullscreen toggle",
                    r#"hl.dsp.window.fullscreen({ mode = "fullscreen", action = "toggle", layout_aware = false })"#,
                )?;
                wait(deadline, "an acknowledged same-size configure", || {
                    Ok(log()?.configured(from, launch.output_size)
                        && nested
                            .is_none_or(|n| n.fullscreen(launch, deadline) == Some(step % 2 == 0)))
                })?;
            }
            let middle = quiet(&path, deadline)?;
            let mut end = middle;
            for step in 0..MODES {
                let mut mode = launch.output_size;
                if step % 2 == 0 {
                    mode.height -= 40;
                }
                let (rows_before, from) = (rows()?, size()?);
                let frames = log()?.window(from, usize::MAX).frames;
                terminals::sway(launch, deadline, &[&format!("output * mode {mode}")])?;
                wait(deadline, "a resized grid and frame", || {
                    let log = log()?;
                    Ok(nested.is_none_or(|n| n.resized(launch, deadline, mode))
                        && rows()? != rows_before
                        && log.window(from, usize::MAX).frames > frames
                        && log.configured(from, mode))
                })?;
                end = quiet(&path, deadline)?;
            }
            vec![start, middle, end]
        }
        "seat-capability" => {
            let output = launch.output_size;
            drop(seat::Pointer::centered(
                &seat::socket(launch),
                1,
                output.width,
                output.height,
            )?);
            wait(deadline, "a released pointer", || {
                Ok(log()?
                    .between(start, usize::MAX)
                    .any(|k| *k == Kind::Release))
            })?;
            let toggled = size()?;
            echo.as_mut().ok_or("missing echo")?.text("eon", "eon")?;
            // The echo's roundtrip put its text ahead of this Shift fence.
            keyboard.tap(KEY_LEFTSHIFT)?;
            wait(deadline, "the fence key", || {
                Ok(log()?.released(toggled, KEY_LEFTSHIFT))
            })?;
            vec![start, toggled, size()?]
        }
        "modifier-storm" => {
            // A virtual keyboard's keys do not move the seat's modifier
            // state; the depressed mask (Shift 1, Ctrl 4) has to be sent.
            for pair in 0..MODIFIER_PAIRS {
                let (key, mask) = if pair % 2 == 0 {
                    (KEY_LEFTSHIFT, 1)
                } else {
                    (KEY_LEFTCTRL, 4)
                };
                keyboard.key(key, true)?;
                keyboard.modifiers(mask)?;
                keyboard.key(key, false)?;
                keyboard.modifiers(0)?;
            }
            keyboard.roundtrip()?;
            wait(deadline, "every modifier event", || {
                Ok(log()?.window(start, usize::MAX).modifiers >= 2 * MODIFIER_PAIRS)
            })?;
            vec![start, quiet(&path, deadline)?]
        }
        "key-dispatch" => {
            let (windows, state) = drive_key_dispatch(
                launch,
                &dir,
                &worker,
                &path,
                &mut keyboard,
                collector.ok_or("missing trace collector")?,
                events,
                deadline,
            )?;
            *kd_out = Some(state);
            return Ok((Value::Null, Vec::new(), windows));
        }
        _ => return Err("unknown fixture".into()),
    };
    let (counts, failures) = match custom {
        Some(verdict) => verdict,
        None => judge(fixture, &log()?, &windows),
    };
    Ok((counts, failures, windows))
}

#[cfg(target_os = "linux")]
#[expect(
    clippy::too_many_arguments,
    reason = "borrows the fixture session state owned by drive()"
)]
fn drive_key_dispatch(
    launch: &Headless,
    dir: &Path,
    worker: &Path,
    log_path: &Path,
    kb: &mut seat::Keyboard,
    collector: &response::Collector,
    events: &mut Vec<response::Event>,
    deadline: Instant,
) -> Result<(Vec<usize>, KeyDispatch)> {
    let mut cb = seat::Clipboard::new(&seat::socket(launch))?;
    let bytes_path = worker.join("bytes");
    let log = || Log::read(log_path);
    let size = || {
        fs::metadata(log_path)
            .map(|m| m.len() as usize)
            .map_err(error)
    };
    let pty = || fs::read(&bytes_path).map_err(error);
    struct Pump<'a> {
        deadline: Instant,
        collector: &'a response::Collector,
        cb: &'a mut seat::Clipboard,
        ev: &'a mut Vec<response::Event>,
    }
    impl Pump<'_> {
        fn until(
            &mut self,
            what: &str,
            mut ok: impl FnMut(&[response::Event]) -> Result<bool>,
        ) -> Result {
            wait(self.deadline, what, || {
                self.collector.drain(self.ev)?;
                self.cb.pump(Duration::ZERO)?;
                ok(self.ev)
            })
        }
    }
    let mut p = Pump {
        deadline,
        collector,
        cb: &mut cb,
        ev: events,
    };
    child::publish(&dir.join("go"), "")?;
    p.until("raw Kitty stdin", |_| Ok(worker.join("raw").is_file()))?;
    let start = quiet(log_path, deadline)?;
    p.collector.drain(p.ev)?;
    let (s1, e1) = (size()?, p.ev.len());
    kb.key(KEY_X, true)?;
    p.until("held repeat", |_| {
        Ok(pty()?.windows(REPEAT_X.len()).any(|w| w == REPEAT_X))
    })?;
    kb.key(KEY_X, false)?;
    kb.roundtrip()?;
    p.until("held repeat release", |ev| {
        Ok(log()?.released(s1, KEY_X)
            && has_input(ev, e1, "key Released", "key_released", Some("held=0"))
            && pty()?.windows(RELEASE_X.len()).any(|w| w == RELEASE_X))
    })?;
    for code in [KEY_KP1, KEY_KPENTER] {
        let (from, ev_from) = (size()?, p.ev.len());
        kb.tap(code)?;
        p.until("numpad release", |ev| {
            Ok(log()?.released(from, code)
                && has_input(ev, ev_from, "key Released", "key_released", Some("held=0")))
        })?;
    }
    let (s3, step3_start) = (size()?, p.ev.len());
    kb.tap(KEY_UNKNOWN)?;
    p.until("unidentified key", |ev| {
        Ok(log()?.released(s3, KEY_UNKNOWN)
            && has_input(
                ev,
                step3_start,
                "unidentified Pressed",
                "terminal_queued",
                None,
            )
            && venus_events(&ev[step3_start..], "input", Some("unidentified Released")).any(|e| {
                response::input_has_stage(ev, e, "terminal_queued", None)
                    && response::input_has_stage(ev, e, "key_released", Some("held=0"))
            }))
    })?;
    let step3_end = p.ev.len();
    for (text, chord) in [("EONPASTE1", false), ("EONPASTE2", true)] {
        let before_ends = venus_events(p.ev, "paste_end", None).count();
        p.cb.set(seat::TEXT, text.as_bytes())?;
        let from = size()?;
        let key = if chord {
            kb.key(KEY_LEFTCTRL, true)?;
            kb.key(KEY_LEFTSHIFT, true)?;
            kb.modifiers(5)?;
            KEY_V
        } else {
            KEY_F13
        };
        kb.key(key, true)?;
        kb.roundtrip()?;
        let bracketed = format!("\x1b[200~{text}\x1b[201~").into_bytes();
        p.until("paste completion", |ev| {
            Ok(pty()?.ends_with(&bracketed)
                && venus_events(ev, "paste_end", None).count() > before_ends)
        })?;
        let end_seq = venus_events(p.ev, "paste_end", None)
            .map(|e| e.seq)
            .max()
            .ok_or("missing paste_end")?;
        let after = environment::monotonic_ns();
        p.until("paste repeats", |ev| {
            Ok(venus_events(ev, "input", Some("key Pressed"))
                .filter(|e| e.at > after && e.seq > end_seq)
                .count()
                >= 2)
        })?;
        let rel = p.ev.len();
        kb.key(key, false)?;
        if chord {
            kb.key(KEY_LEFTSHIFT, false)?;
            kb.key(KEY_LEFTCTRL, false)?;
            kb.modifiers(0)?;
        }
        kb.roundtrip()?;
        p.until("paste drain", |ev| {
            Ok(log()?.released(from, key)
                && (!chord
                    || (log()?.released(from, KEY_LEFTCTRL)
                        && has_input(
                            ev,
                            rel,
                            "modifier Released",
                            "key_released",
                            Some("held=0"),
                        )))
                && has_input(ev, rel, "key Released", "input_end", None)
                && venus_events(ev, "paste_begin", None).count()
                    == venus_events(ev, "paste_end", None).count())
        })?;
    }
    let before_fence = venus_events(p.ev, "paste_begin", None).count();
    p.cb.set(seat::TEXT, b"EONFENCE")?;
    let (s4c, fence_start) = (size()?, p.ev.len());
    kb.tap(KEY_F13)?;
    p.until("fresh paste fence", |ev| {
        Ok(
            has_input(ev, fence_start, "key Pressed", "paste_begin", None)
                && venus_events(ev, "paste_end", None).count() > before_fence
                && pty()?.windows(FENCE_PASTE.len()).any(|w| w == FENCE_PASTE)
                && log()?.released(s4c, KEY_F13)
                && has_input(ev, fence_start, "key Released", "input_end", None),
        )
    })?;
    let (s_drain, drain_ev) = (size()?, p.ev.len());
    kb.tap(KEY_A)?;
    p.until("PTY drain barrier", |ev| {
        Ok(log()?.released(s_drain, KEY_A)
            && has_input(ev, drain_ev, "key Released", "key_released", Some("held=0"))
            && pty()?
                .windows(DRAIN_RELEASE.len())
                .any(|w| w == DRAIN_RELEASE))
    })?;
    child::publish(&dir.join("finish"), "")?;
    p.until("drained PTY", |_| worker_done(worker))?;
    p.collector.drain(p.ev)?;
    Ok((
        vec![start, size()?],
        KeyDispatch {
            step3: step3_start..step3_end,
            fence_start,
            before_fence,
            sends: p.cb.sends(),
            bytes: pty()?,
        },
    ))
}

/// fcitx5's own protocol log shows its input method bound and activated.
fn activated(log: &str) -> bool {
    let mut bound = false;
    log.lines()
        .filter_map(message)
        .any(|(request, interface, _, name, _)| {
            bound |=
                request && interface == "zwp_input_method_manager_v2" && name == "get_input_method";
            bound && !request && interface == "zwp_input_method_v2" && name == "activate"
        })
}

/// One fixture verdict: named window counts and every failed requirement.
struct Verdict(Vec<(String, Value)>, Vec<String>);
impl Verdict {
    fn new(log: &Log) -> Self {
        Self(Vec::new(), log.error.iter().cloned().collect())
    }
    fn tally(&mut self, name: &str, tally: &Tally) {
        let fields = [
            ("frames", tally.frames),
            ("publications", tally.publications),
            ("most_per_epoch", tally.most_per_epoch),
            ("distinct_rectangles", tally.distinct),
            ("dones", tally.dones),
            ("enables", tally.enables),
            ("modifiers", tally.modifiers),
            ("configures", tally.configures),
        ];
        self.0
            .push((name.into(), object(fields.map(|(k, v)| (k, v.into())))));
    }
    /// No caret publication and no re-enable inside `w`.
    fn silent(&mut self, w: &Tally, when: &str) {
        self.require(
            w.publications == 0,
            format!("{} publications {when}", w.publications),
        );
        self.require(w.enables == 0, format!("{} enables {when}", w.enables));
    }
    fn require(&mut self, ok: bool, what: String) {
        if !ok {
            self.1.push(what);
        }
    }
    fn done(self) -> (Value, Vec<String>) {
        (Value::Object(self.0), self.1)
    }
}

fn judge(fixture: &str, log: &Log, windows: &[usize]) -> (Value, Vec<String>) {
    let mut v = Verdict::new(log);
    let window = |n: usize| log.window(windows[n], windows[n + 1]);
    match fixture {
        "static-echo" => {
            let w = window(0);
            v.tally("echo", &w);
            v.require(
                w.dones >= ECHO_COMMITS / 2,
                format!("{} done < {}", w.dones, ECHO_COMMITS / 2),
            );
            v.require(
                w.most_per_epoch <= 1,
                format!("{} publications in one epoch", w.most_per_epoch),
            );
            v.require(
                w.enables == 0,
                format!("{} enables during the echo", w.enables),
            );
        }
        "seat-capability" => {
            let text = window(1);
            v.tally("text", &text);
            let count = |n: usize, kind: Kind| {
                log.between(windows[n], windows[2])
                    .filter(|k| **k == kind)
                    .count()
            };
            let destroys = count(0, Kind::Destroy);
            let (preedits, commits) = (count(1, Kind::Preedit), count(1, Kind::Commit));
            let dones = text.dones;
            v.require(destroys == 0, format!("{destroys} text-input destroys"));
            v.require(
                preedits >= 1 && commits >= 1 && dones >= 2,
                format!("{preedits} preedits, {commits} commits, {dones} dones after the change"),
            );
        }
        "configure-storm" => {
            let (same, changing) = (window(0), window(1));
            v.tally("unchanged", &same);
            v.tally("changing", &changing);
            v.require(
                same.configures >= TOGGLES,
                format!("{} same-size configures < {TOGGLES}", same.configures),
            );
            v.require(
                changing.configures >= MODES,
                format!("{} resize configures < {MODES}", changing.configures),
            );
            v.silent(&same, "on unchanged configures");
            let bound = changing.frames.min(MODES + 1);
            v.require(
                (1..=bound).contains(&changing.publications),
                format!(
                    "{} resize publications outside 1..={bound}",
                    changing.publications
                ),
            );
        }
        "modifier-storm" => {
            let w = window(0);
            v.tally("storm", &w);
            v.require(
                w.modifiers >= 2 * MODIFIER_PAIRS,
                format!("{} modifiers < {}", w.modifiers, 2 * MODIFIER_PAIRS),
            );
            v.silent(&w, "during modifiers");
        }
        _ => {
            let (motion, tail) = (window(0), window(1));
            v.tally("motion", &motion);
            v.tally("tail", &tail);
            v.require(
                motion.distinct >= 2,
                format!("{} distinct rectangles < 2", motion.distinct),
            );
            v.require(
                motion.publications <= motion.frames + 1,
                format!(
                    "{} publications > {} frames + 1",
                    motion.publications, motion.frames
                ),
            );
            v.silent(&tail, "in the static tail");
        }
    }
    v.done()
}

fn held_repeat(
    log: &Log,
    start: usize,
    fence: usize,
    held: u64,
    leaked: u64,
    (rate, delay): (u64, u64),
) -> (Value, Vec<String>) {
    let mut v = Verdict::new(log);
    let hold = log.window(start, fence);
    v.tally("hold", &hold);
    let floor = 1 + HOLD_MS.saturating_sub(delay) * rate / 1000 / 2;
    v.0.extend([
        ("repeat_rate".into(), rate.into()),
        ("repeat_delay_ms".into(), delay.into()),
        ("held_bytes".into(), held.into()),
        ("dwell_bytes".into(), leaked.into()),
    ]);
    v.require(held >= floor, format!("{held} repeated bytes < {floor}"));
    v.require(hold.frames > 0, "no frame during the hold".into());
    v.require(leaked == 0, format!("{leaked} bytes after the release"));
    v.done()
}

fn venus_events<'a>(
    events: &'a [response::Event],
    stage: &'a str,
    detail: Option<&'a str>,
) -> impl Iterator<Item = &'a response::Event> {
    events.iter().filter(move |e| {
        e.owner == "venus" && e.stage == stage && detail.is_none_or(|d| e.detail == d)
    })
}

#[cfg(target_os = "linux")]
fn has_input(
    events: &[response::Event],
    from: usize,
    detail: &str,
    stage: &str,
    stage_detail: Option<&str>,
) -> bool {
    venus_events(&events[from..], "input", Some(detail))
        .any(|e| response::input_has_stage(events, e, stage, stage_detail))
}

fn key_dispatch(
    log: &Log,
    bytes: &[u8],
    events: &[response::Event],
    step3: std::ops::Range<usize>,
    fence_start: usize,
    before_fence: usize,
    sends: u64,
) -> (Value, Vec<String>) {
    let mut v = Verdict::new(log);
    let (mut rest, mut repeats) = (bytes.strip_prefix(b"\x1b[120u"), 0u64);
    while let Some(next) = rest.and_then(|s| s.strip_prefix(REPEAT_X)) {
        repeats += 1;
        rest = Some(next);
    }
    let slice = events.get(step3).unwrap_or(&[]);
    let presses = venus_events(slice, "input", Some("unidentified Pressed"))
        .filter(|e| response::input_has_stage(events, e, "terminal_queued", None))
        .count();
    let releases = venus_events(slice, "input", Some("unidentified Released"))
        .filter(|e| {
            response::input_has_stage(events, e, "terminal_queued", None)
                && response::input_has_stage(events, e, "key_released", Some("held=0"))
        })
        .count();
    let begins = venus_events(events, "paste_begin", None).count();
    let ends = venus_events(events, "paste_end", None).count();
    let fence_begins = venus_events(
        events.get(fence_start..).unwrap_or(&[]),
        "input",
        Some("key Pressed"),
    )
    .filter(|e| response::input_has_stage(events, e, "paste_begin", None))
    .count();
    v.0.extend([
        ("repeats".into(), repeats.into()),
        ("pty_bytes".into(), (bytes.len() as u64).into()),
        ("unidentified_presses".into(), (presses as u64).into()),
        ("unidentified_releases".into(), (releases as u64).into()),
        ("paste_begins".into(), (begins as u64).into()),
        ("paste_ends".into(), (ends as u64).into()),
        ("clipboard_sends".into(), sends.into()),
    ]);
    v.require(repeats >= 1, format!("{repeats} native repeats < 1"));
    v.require(
        rest == Some(KEY_DISPATCH_TAIL),
        format!("unexpected PTY stream: {}", bytes.escape_ascii()),
    );
    v.require(
        presses == 1 && releases == 1,
        format!("unidentified trace ({presses} presses, {releases} releases) != (1, 1)"),
    );
    v.require(
        begins == 3
            && ends == 3
            && begins == before_fence + 1
            && ends == before_fence + 1
            && fence_begins == 1,
        format!(
            "paste counts ({begins}/{ends}, before fence {before_fence}, fence presses {fence_begins}) != 3/3 fresh"
        ),
    );
    v.done()
}

#[derive(Debug, PartialEq)]
enum Kind {
    Frame,
    /// `zwp_text_input_v3.enable`; each opens an epoch.
    Enable,
    /// A committed text-input state in an enable epoch; the enable commit
    /// counts only when it carries a rectangle.
    Publication(u64, Option<[i64; 4]>),
    Done,
    Modifiers,
    Configure(OutputSize),
    Close,
    Serial(u32),
    Ack(u32),
    /// `wl_keyboard.key`: (evdev code, pressed).
    Key(u64, bool),
    Repeat(u64, u64),
    /// `wl_pointer.release`, sent once a seat loses its pointer.
    Release,
    Destroy,
    /// A received `zwp_text_input_v3.preedit_string`.
    Preedit,
    /// A received `zwp_text_input_v3.commit_string`.
    Commit,
}

/// Venus's protocol log, by byte offset of each message's line end.
#[derive(Default)]
struct Log {
    events: Vec<(usize, Kind)>,
    error: Option<String>,
}

#[derive(Default, Debug, PartialEq)]
struct Tally {
    frames: u64,
    publications: u64,
    most_per_epoch: u64,
    distinct: u64,
    dones: u64,
    enables: u64,
    modifiers: u64,
    configures: u64,
}

/// `[ts] {queue}  -> interface#id.message(args)`: (request, interface, id, message, args).
fn message(line: &str) -> Option<(bool, &str, &str, &str, &str)> {
    let rest = line.split_once("] ")?.1.trim_start();
    let rest = match rest.strip_prefix('{') {
        Some(queued) => queued.split_once('}')?.1.trim_start(),
        None => rest,
    };
    let (request, rest) = match rest.strip_prefix("-> ") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let (interface, rest) = rest.split_once('#')?;
    let (id, rest) = rest.split_once('.')?;
    let (name, args) = rest.split_once('(')?;
    Some((request, interface, id, name, args.strip_suffix(')')?))
}

impl Log {
    #[cfg(target_os = "linux")]
    fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).map_err(error)?;
        Ok(Self::parse(&text))
    }
    fn parse(text: &str) -> Self {
        let mut log = Log::default();
        let (mut surface, mut shell, mut toplevel) = (None, None, None);
        let (mut attached, mut open, mut enabling) = (false, false, false);
        let (mut rect, mut offset, mut epochs) = (None, 0, 0);
        let numbers = |args: &str| -> Vec<i64> {
            args.split(", ")
                .map(|a| a.trim().parse().unwrap_or(-1))
                .collect()
        };
        for line in text.split_inclusive('\n') {
            offset += line.len();
            let Some((request, interface, id, name, args)) = message(line.trim_end()) else {
                continue;
            };
            let kind = match (request, interface, name) {
                (true, "xdg_wm_base", "get_xdg_surface") if surface.is_none() => {
                    if let Some((xdg, wl)) = args
                        .strip_prefix("new id xdg_surface#")
                        .and_then(|args| args.split_once(", wl_surface#"))
                    {
                        shell = Some(xdg);
                        surface = Some(wl);
                    }
                    None
                }
                (true, "xdg_surface", "get_toplevel") if shell == Some(id) => {
                    toplevel = args.strip_prefix("new id xdg_toplevel#");
                    None
                }
                (true, "wl_surface", "attach") if surface == Some(id) => {
                    attached = !args.starts_with("nil");
                    None
                }
                (true, "wl_surface", "commit") if surface == Some(id) => {
                    std::mem::take(&mut attached).then_some(Kind::Frame)
                }
                (true, "zwp_text_input_v3", "enable") => {
                    if rect.is_some() {
                        log.error
                            .get_or_insert("uncommitted cursor rectangle at re-enable".into());
                    }
                    (epochs, open, enabling, rect) = (epochs + 1, true, true, None);
                    Some(Kind::Enable)
                }
                (true, "zwp_text_input_v3", "set_cursor_rectangle") => {
                    let n = numbers(args);
                    rect = (n.len() == 4).then(|| [n[0], n[1], n[2], n[3]]);
                    None
                }
                // The enable commit publishes only a rectangle sent with it.
                (true, "zwp_text_input_v3", "commit") if std::mem::take(&mut enabling) => {
                    rect.take().map(|r| Kind::Publication(epochs, Some(r)))
                }
                (true, "zwp_text_input_v3", "commit") if open => {
                    Some(Kind::Publication(epochs, rect.take()))
                }
                (true, "zwp_text_input_v3", "disable") | (false, "zwp_text_input_v3", "leave") => {
                    if rect.is_some() {
                        log.error
                            .get_or_insert("uncommitted cursor rectangle at epoch end".into());
                    }
                    (open, enabling) = (false, false);
                    None
                }
                (false, "zwp_text_input_v3", "done") => Some(Kind::Done),
                (true, "zwp_text_input_v3", "destroy") => Some(Kind::Destroy),
                (false, "zwp_text_input_v3", "preedit_string") => Some(Kind::Preedit),
                (false, "zwp_text_input_v3", "commit_string") => Some(Kind::Commit),
                (true, "wl_pointer", "release") => Some(Kind::Release),
                (false, "wl_keyboard", "modifiers") => Some(Kind::Modifiers),
                (false, "wl_keyboard", "key") => {
                    let n = numbers(args);
                    (n.len() == 4 && (0..=1).contains(&n[3]))
                        .then(|| Kind::Key(n[2] as u64, n[3] == 1))
                }
                (false, "wl_keyboard", "repeat_info") => {
                    let n = numbers(args);
                    (n.len() == 2).then(|| Kind::Repeat(n[0].max(0) as u64, n[1].max(0) as u64))
                }
                (false, "xdg_toplevel", "configure") if toplevel == Some(id) => {
                    let mut fields = args.split(", ");
                    fields
                        .next()
                        .and_then(|w| w.parse().ok())
                        .zip(fields.next().and_then(|h| h.parse().ok()))
                        .map(|(width, height)| Kind::Configure(OutputSize { width, height }))
                }
                (false, "xdg_toplevel", "close") if toplevel == Some(id) && args.is_empty() => {
                    line.ends_with('\n').then_some(Kind::Close)
                }
                (false, "xdg_surface", "configure") if shell == Some(id) => {
                    args.parse().ok().map(Kind::Serial)
                }
                (true, "xdg_surface", "ack_configure") if shell == Some(id) => {
                    args.parse().ok().map(Kind::Ack)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                log.events.push((offset, kind));
            }
        }
        if rect.is_some() {
            log.error
                .get_or_insert("uncommitted cursor rectangle at the end of the log".into());
        }
        log
    }
    fn between(&self, from: usize, to: usize) -> impl Iterator<Item = &Kind> {
        // An event belongs to the window its line ends in: from < at <= to.
        self.events
            .iter()
            .filter(move |(at, _)| *at > from && *at <= to)
            .map(|(_, k)| k)
    }
    fn window(&self, from: usize, to: usize) -> Tally {
        let mut tally = Tally::default();
        let (mut epochs, mut rects) = (BTreeMap::new(), std::collections::BTreeSet::new());
        for kind in self.between(from, to) {
            match kind {
                Kind::Frame => tally.frames += 1,
                Kind::Publication(epoch, rect) => {
                    tally.publications += 1;
                    *epochs.entry(epoch).or_insert(0) += 1;
                    rects.extend(*rect);
                }
                Kind::Done => tally.dones += 1,
                Kind::Enable => tally.enables += 1,
                Kind::Modifiers => tally.modifiers += 1,
                Kind::Configure(_) => tally.configures += 1,
                _ => {}
            }
        }
        tally.most_per_epoch = epochs.into_values().max().unwrap_or(0);
        tally.distinct = rects.len() as u64;
        tally
    }
    /// An enable epoch has published a caret rectangle.
    fn ready(&self) -> bool {
        self.events
            .iter()
            .any(|(_, k)| matches!(k, Kind::Publication(_, Some(_))))
    }
    /// The last caret rectangle after `from` is its leftmost, after motion.
    fn parked(&self, from: usize) -> bool {
        let xs: Vec<_> = self
            .between(from, usize::MAX)
            .filter_map(|k| match k {
                Kind::Publication(_, Some(r)) => Some(r[0]),
                _ => None,
            })
            .collect();
        xs.iter().min() == xs.last() && xs.first() != xs.last()
    }
    fn released(&self, from: usize, key: u32) -> bool {
        // A release is `wl_keyboard.key(serial, time, key, 0)`.
        self.between(from, usize::MAX)
            .any(|k| *k == Kind::Key(key.into(), false))
    }
    fn configured(&self, from: usize, size: OutputSize) -> bool {
        let (mut pending, mut serial) = (false, None);
        self.between(from, usize::MAX).any(|kind| {
            match *kind {
                Kind::Configure(received) => pending = size == received,
                Kind::Serial(received) => serial = std::mem::take(&mut pending).then_some(received),
                Kind::Ack(ack) => return serial == Some(ack),
                _ => {}
            }
            false
        })
    }
    /// The last (rate, delay ms) before `before`.
    fn repeat(&self, before: usize) -> Option<(u64, u64)> {
        self.between(0, before)
            .filter_map(|k| match k {
                Kind::Repeat(rate, delay) => Some((*rate, *delay)),
                _ => None,
            })
            .last()
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn close_received(path: &Path, after: usize) -> Result<bool> {
    let log = Log::read(path)?;
    Ok(log
        .between(after, usize::MAX)
        .any(|kind| *kind == Kind::Close))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENABLE: &str = "[1.0]  -> xdg_wm_base#14.get_xdg_surface(new id xdg_surface#29, wl_surface#28)\n[1.0]  -> xdg_surface#29.get_toplevel(new id xdg_toplevel#30)\n[1.1]  -> zwp_text_input_v3#21.enable()\n[1.2]  -> zwp_text_input_v3#21.set_content_type(0, 0)\n[1.3]  -> zwp_text_input_v3#21.commit()\n";

    fn rect(y: u32) -> String {
        format!(
            "[2.0]  -> zwp_text_input_v3#21.set_cursor_rectangle(8, {y}, 10, 19)\n[2.1]  -> zwp_text_input_v3#21.commit()\n"
        )
    }
    const FRAME: &str = "[3.0] {mesa vk display queue}  -> wl_surface#28.attach(wl_buffer#58, 0, 0)\n[3.1] {mesa vk display queue}  -> wl_surface#28.commit()\n";
    const DONE: &str = "[4.0] zwp_text_input_v3#21.done(7)\n";
    /// A re-enable that publishes its rectangle in the enable commit.
    const REENABLE: &str = "[4.1]  -> zwp_text_input_v3#21.enable()\n[4.2]  -> zwp_text_input_v3#21.set_cursor_rectangle(8, 10, 10, 19)\n[4.3]  -> zwp_text_input_v3#21.commit()\n";
    fn judged(fixture: &str, text: &str, windows: &[usize]) -> Vec<String> {
        judge(fixture, &Log::parse(text), windows).1
    }

    #[test]
    fn static_echo_limits_publications_per_epoch() {
        let mut text = format!("{ENABLE}{}", rect(10));
        let start = text.len();
        text += &DONE.repeat(1000);
        assert!(judged("static-echo", &text, &[start, text.len()]).is_empty());
        text += &(rect(10) + &rect(10));
        assert_eq!(
            judged("static-echo", &text, &[start, text.len()]),
            ["2 publications in one epoch"]
        );
        assert_eq!(
            judged("static-echo", ENABLE, &[ENABLE.len(), ENABLE.len()]),
            ["0 done < 1000"]
        );
        // Re-enable churn: one publication per epoch, each in an enable commit.
        let mut churn = format!("{ENABLE}{}", rect(10));
        let start = churn.len();
        churn += &(DONE.repeat(1000) + &REENABLE.repeat(2));
        assert_eq!(
            judged("static-echo", &churn, &[start, churn.len()]),
            ["2 enables during the echo"]
        );
        assert_eq!(
            Log::parse(&churn).window(start, churn.len()).publications,
            2
        );
    }

    #[test]
    fn seat_capability_requires_preedit_and_commit_on_one_text_input() {
        let release = "[5.1]  -> wl_pointer#37.release()\n";
        assert_eq!(Log::parse(release).events, [(release.len(), Kind::Release)]);
        // Red (winit 11ebb0da): `remove_capability` destroys the text input before the release.
        let gone = "[5.0]  -> zwp_text_input_v3#21.destroy()\n";
        let red = format!("{ENABLE}{gone}{release}");
        let green = format!("{ENABLE}{release}");
        let pre = "[6.0] zwp_text_input_v3#21.preedit_string(\"eon\", 0, 3)\n";
        let (com, done) = ("[6.1] zwp_text_input_v3#21.commit_string(\"eon\")\n", DONE);
        // Judges `toggle`, then `tail` after the change.
        let after = |toggle: &str, tail: &[&str]| {
            let log = format!("{toggle}{}", tail.concat());
            let windows = [ENABLE.len(), toggle.len(), log.len()];
            judged("seat-capability", &log, &windows)
        };
        let texts = |p, c, d| format!("{p} preedits, {c} commits, {d} dones after the change");
        let destroy = "1 text-input destroys";
        assert_eq!(after(&red, &[FRAME]), [destroy.to_string(), texts(0, 0, 0)]);
        assert_eq!(after(&red, &[pre, done, com, done]), [destroy]);
        // A destroy after the change point counts too.
        assert_eq!(after(&green, &[gone, pre, done, com, done]), [destroy]);
        assert!(after(&green, &[pre, done, com, done]).is_empty());
        assert_eq!(after(&green, &[pre, done]), [texts(1, 0, 1)]);
        assert_eq!(after(&green, &[pre, done, done]), [texts(1, 0, 2)]);
        assert_eq!(after(&green, &[com, done, done]), [texts(0, 1, 2)]);
        assert_eq!(after(&green, &[pre, com, done]), [texts(1, 1, 1)]);
        assert_eq!(after(&green, &[done, done]), [texts(0, 0, 2)]);
        // Text before the change does not count for after it.
        let early = format!("{green}{pre}{done}{com}{done}");
        assert_eq!(after(&early, &[]), [texts(0, 0, 0)]);
    }

    #[test]
    fn publication_counts_commit_once_and_tracks_epoch_across_window_start() {
        let text = format!("{ENABLE}{}{}", rect(10), rect(30));
        let start = ENABLE.len() + rect(10).len();
        let log = Log::parse(&text);
        assert!(log.ready());
        assert_eq!(log.window(0, text.len()).publications, 2);
        assert_eq!(log.window(start, text.len()).publications, 1);
        assert_eq!(log.window(start, text.len()).most_per_epoch, 1);
        assert!(!Log::parse(ENABLE).ready());
        let dangling =
            format!("{ENABLE}[5.0]  -> zwp_text_input_v3#21.set_cursor_rectangle(1, 2, 3, 4)\n");
        assert!(Log::parse(&dangling).error.is_some());
        let closed = format!("{dangling}[5.1]  -> zwp_text_input_v3#21.disable()\n");
        assert_eq!(
            Log::parse(&closed).error.as_deref(),
            Some("uncommitted cursor rectangle at epoch end")
        );
        let reopened = format!("{dangling}{REENABLE}");
        assert_eq!(
            Log::parse(&reopened).error.as_deref(),
            Some("uncommitted cursor rectangle at re-enable")
        );
        assert!(Log::parse(&format!("{ENABLE}{REENABLE}")).ready());
    }

    #[test]
    fn moving_caret_bounds_by_frames_and_requires_motion() {
        let start = ENABLE.len();
        let tail = |t: &str| [start, t.len(), t.len()];
        let good = format!("{ENABLE}{FRAME}{}{FRAME}{}", rect(10), rect(30));
        assert!(judged("moving-caret-30", &good, &tail(&good)).is_empty());
        let flood = format!("{good}{}", rect(30).repeat(2));
        assert_eq!(
            judged("moving-caret-30", &flood, &tail(&flood)),
            ["4 publications > 2 frames + 1"]
        );
        let still = format!("{ENABLE}{FRAME}{}", rect(10));
        assert_eq!(
            judged("moving-caret-60", &still, &tail(&still)),
            ["1 distinct rectangles < 2"]
        );
    }

    #[test]
    fn moving_caret_waits_for_the_parked_caret() {
        let at = |x| {
            format!(
                "[2.2]  -> zwp_text_input_v3#21.set_cursor_rectangle({x}, 30, 10, 19)\n[2.3]  -> zwp_text_input_v3#21.commit()\n"
            )
        };
        let motion = format!("{ENABLE}{}{}", at(8), at(16));
        assert!(!Log::parse(&motion).parked(0));
        assert!(Log::parse(&format!("{motion}{}", at(0))).parked(0));
        assert!(!Log::parse(&format!("{ENABLE}{}", at(0))).parked(0));
    }

    #[test]
    fn moving_caret_static_tail_must_be_silent() {
        let motion = format!("{ENABLE}{FRAME}{}{FRAME}{}", rect(10), rect(30));
        let text = format!("{motion}{DONE}{}", rect(30));
        assert_eq!(
            judged(
                "moving-caret-30",
                &text,
                &[ENABLE.len(), motion.len(), text.len()]
            ),
            ["1 publications in the static tail"]
        );
    }

    #[test]
    fn presented_frames_count_main_surface_attach_commit_only() {
        let noise = "[6.0]  -> wl_surface#40.attach(wl_buffer#9, 0, 0)\n[6.1]  -> wl_surface#40.commit()\n[6.2]  -> wl_surface#28.attach(nil, 0, 0)\n[6.3]  -> wl_surface#28.commit()\n[6.4]  -> wl_surface#28.commit()\n[6.5] wl_callback#50.done(1)\n[6.6] wl_display#1.delete_id(50)\n";
        let text = format!("{ENABLE}{FRAME}{noise}");
        assert_eq!(Log::parse(&text).window(0, text.len()).frames, 1);
    }

    #[test]
    fn held_repeat_fails_on_starved_repeats_and_on_dwell_bytes() {
        let text = format!("[0.1] wl_keyboard#20.repeat_info(25, 300)\n{ENABLE}{FRAME}");
        let log = Log::parse(&text);
        let (start, info) = (text.len() - FRAME.len(), (25, 300));
        assert_eq!(log.repeat(start), Some(info));
        assert!(
            held_repeat(&log, start, text.len(), 22, 0, info)
                .1
                .is_empty()
        );
        assert_eq!(
            held_repeat(&log, start, text.len(), 21, 0, info).1,
            ["21 repeated bytes < 22"]
        );
        assert_eq!(
            held_repeat(&log, start, text.len(), 40, 3, info).1,
            ["3 bytes after the release"]
        );
        assert_eq!(
            held_repeat(&log, start, start, 40, 0, info).1,
            ["no frame during the hold"]
        );
    }

    #[test]
    fn toplevel_decoder_checks_close_and_configure_storm() {
        let trace = format!(
            "{ENABLE}[2] xdg_toplevel#31.close()\n[3] -> xdg_toplevel#30.close()\n[4] xdg_toplevel#30.close()\n"
        );
        let log = Log::parse(&format!("{trace}[5] xdg_toplevel#30.close()"));
        assert_eq!(log.events[1..], [(trace.len(), Kind::Close)]);
        let configure = |h: u32| {
            format!(
                "[7.0] xdg_toplevel#30.configure(1280, {h}, array[4])\n[7.0] xdg_surface#29.configure(9)\n[7.1]  -> xdg_surface#29.ack_configure(9)\n"
            )
        };
        let same = format!("{ENABLE}{}", configure(800).repeat(TOGGLES as usize));
        let resized = format!(
            "{same}{}",
            format!("{}{FRAME}", configure(760)).repeat(MODES as usize)
        );
        let good = format!("{resized}{}", rect(40));
        let windows = [ENABLE.len(), same.len(), good.len()];
        assert!(judged("configure-storm", &good, &windows).is_empty());
        let resized_mode = OutputSize {
            width: 1280,
            height: 760,
        };
        assert!(Log::parse(&good).configured(same.len(), resized_mode));
        for wrong in [
            "xdg_surface#29.ack_configure(8)",
            "xdg_surface#31.ack_configure(9)",
        ] {
            let wrong = good.replace("xdg_surface#29.ack_configure(9)", wrong);
            assert!(!Log::parse(&wrong).configured(same.len(), resized_mode));
        }
        assert_eq!(
            judged(
                "configure-storm",
                &resized,
                &[ENABLE.len(), same.len(), resized.len()]
            ),
            ["0 resize publications outside 1..=10"]
        );
        let doubled = format!(
            "{same}{}",
            format!("{}{FRAME}{}{}", configure(760), rect(40), rect(50)).repeat(MODES as usize)
        );
        assert_eq!(
            judged(
                "configure-storm",
                &doubled,
                &[ENABLE.len(), same.len(), doubled.len()]
            ),
            ["20 resize publications outside 1..=10"]
        );
        let configs = &same[ENABLE.len()..];
        let noisy = format!("{ENABLE}{}{configs}{}", rect(40), &good[same.len()..]);
        let middle = ENABLE.len() + rect(40).len() + configs.len();
        assert_eq!(
            judged(
                "configure-storm",
                &noisy,
                &[ENABLE.len(), middle, noisy.len()]
            ),
            ["1 publications on unchanged configures"]
        );
        let short = format!("{ENABLE}{}", configure(800));
        assert_eq!(
            judged(
                "configure-storm",
                &short,
                &[ENABLE.len(), short.len(), short.len()]
            )
            .len(),
            3
        );
    }

    #[test]
    fn modifier_storm_counts_inside_window_and_requires_2n() {
        let modifier = "[8.0] wl_keyboard#20.modifiers(9, 1, 0, 0, 0)\n";
        let key = format!("[8.1] wl_keyboard#20.key(9, 1, {KEY_LEFTSHIFT}, 1)\n");
        let text = format!(
            "{ENABLE}{modifier}{}{}",
            modifier.repeat(399),
            key.repeat(2)
        );
        let from = ENABLE.len() + modifier.len();
        let windows = [from, text.len()];
        assert_eq!(
            judged("modifier-storm", &text, &windows),
            ["399 modifiers < 400"]
        );
        let full = format!("{text}{modifier}{}", rect(10));
        assert_eq!(
            judged("modifier-storm", &full, &[from, full.len()]),
            ["1 publications during modifiers"]
        );
        let churn = format!("{text}{modifier}{REENABLE}");
        assert_eq!(
            judged("modifier-storm", &churn, &[from, churn.len()]),
            [
                "1 publications during modifiers",
                "1 enables during modifiers"
            ]
        );
    }

    #[test]
    fn fcitx5_readiness_requires_bound_and_activated_input_method() {
        let bound = "[1.0]  -> zwp_input_method_manager_v2#9.get_input_method(wl_seat#3, new id zwp_input_method_v2#10)\n";
        let active = "[2.0] zwp_input_method_v2#10.activate()\n";
        assert!(activated(&format!("{bound}{active}")));
        assert!(!activated(bound));
        assert!(!activated(active));
        assert!(!activated(&format!(
            "{bound}[2.0]  -> zwp_input_method_v2#10.commit(0)\n"
        )));
    }

    #[test]
    fn events_options_select_known_fixtures_and_bound_the_deadline() {
        let hash = "0".repeat(40);
        let args = |extra: &str| {
            format!("--out /x --eon edge=/nix/store/c/bin/eon --revision edge={hash} --candidate-tree edge={hash} --source-tree {hash} {extra}").split_whitespace().map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(options(&args("")).unwrap().fixtures.len(), 8);
        assert_eq!(options(&args("")).unwrap().compositor, "sway");
        assert!(options(&args("--compositor sway")).is_ok());
        for bad in [
            "unknown",
            "sway --compositor sway",
            "hyprland",
            "hyprland --renderer lavapipe",
        ] {
            assert!(
                options(&args(&format!("--compositor {bad}"))).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            options(&args("--only held-repeat")).unwrap().fixtures,
            ["held-repeat"]
        );
        assert_eq!(
            options(&args("--only key-dispatch")).unwrap().fixtures,
            ["key-dispatch"]
        );
        assert!(options(&args("--only typing")).is_err());
        assert!(options(&args("--deadline 5")).is_err());
    }

    #[test]
    fn key_dispatch_verifies_stream_unidentified_and_paste_fences() {
        let ev = |seq, stage, detail| {
            response::Event::parse(&format!("venus\t1\t{seq}\t100\t0\t{stage}\t{detail}")).unwrap()
        };
        let trace = vec![
            ev(0, "input", "unidentified Pressed"),
            ev(1, "terminal_queued", ""),
            ev(2, "input_end", ""),
            ev(3, "input", "unidentified Released"),
            ev(4, "terminal_queued", ""),
            ev(5, "key_released", "held=0"),
            ev(6, "input_end", ""),
            ev(7, "paste_begin", ""),
            ev(8, "paste_end", ""),
            ev(9, "paste_begin", ""),
            ev(10, "paste_end", ""),
            ev(11, "input", "key Pressed"),
            ev(12, "paste_begin", ""),
            ev(13, "input_end", ""),
            ev(14, "paste_end", ""),
        ];
        let stream = |prefix: &[u8], tail: &[u8]| [prefix, tail].concat();
        let good = stream(b"\x1b[120u\x1b[120;1:2u", KEY_DISPATCH_TAIL);
        let log = Log::default();
        // Extra repeats pass, and the clipboard send count is diagnostic only.
        let multi = stream(b"\x1b[120u\x1b[120;1:2u\x1b[120;1:2u", KEY_DISPATCH_TAIL);
        for (bytes, sends) in [(&good, 3), (&good, 9), (&multi, 3)] {
            assert!(
                key_dispatch(&log, bytes, &trace, 0..7, 11, 2, sends)
                    .1
                    .is_empty()
            );
        }
        // Whole-stream PTY mutations: dropped repeat, repeat=false, numpad->End, leaked byte, duplicate paste, missing fence.
        let replace = |from: &[u8], to: &[u8]| {
            let pos = good.windows(from.len()).position(|w| w == from).unwrap();
            [&good[..pos], to, &good[pos + from.len()..]].concat()
        };
        let numpad_lost = replace(b"\x1b[57400u", b"\x1b[F");
        let paste1 = b"\x1b[200~EONPASTE1\x1b[201~";
        let dup_paste = replace(paste1, &paste1.repeat(2));
        let leaked = [&good[..], b"x"].concat();
        let no_fence =
            good[..good.len() - b"\x1b[200~EONFENCE\x1b[201~\x1b[97u\x1b[97;1:3u".len()].to_vec();
        for (name, bytes) in [
            ("dropped repeat", stream(b"\x1b[120u", KEY_DISPATCH_TAIL)),
            (
                "repeat false",
                stream(b"\x1b[120u\x1b[120u", KEY_DISPATCH_TAIL),
            ),
            ("numpad lost", numpad_lost),
            ("duplicate paste", dup_paste),
            ("leaked trailing byte", leaked),
            ("missing fence", no_fence),
        ] {
            assert!(
                !key_dispatch(&log, &bytes, &trace, 0..7, 11, 2, 3)
                    .1
                    .is_empty(),
                "{name} must fail"
            );
        }
        // Trace mutations: Lang1 rewrite, unscoped terminal_queued, missing held=0, unattached/extra/stale fence paste.
        let mut lang1 = trace.clone();
        lang1[0].detail = "key Pressed".into();
        lang1[3].detail = "key Released".into();
        let mut unscoped = trace.clone();
        unscoped[1].seq = 2;
        unscoped[2].seq = 1;
        let mut no_held0 = trace.clone();
        no_held0.remove(5);
        let mut extra_paste = trace.clone();
        extra_paste.push(ev(15, "paste_begin", ""));
        extra_paste.push(ev(16, "paste_end", ""));
        let mut stray_fence = trace.clone();
        stray_fence[12].seq = 13;
        stray_fence[13].seq = 12;
        for (name, events, before_fence) in [
            ("Lang1 physical key rewrite", lang1, 2),
            ("unscoped terminal_queued", unscoped, 2),
            ("missing held=0", no_held0, 2),
            ("extra paste admission", extra_paste, 2),
            ("unattached fence paste", stray_fence, 2),
            ("stale fence admission", trace.clone(), 3),
        ] {
            assert!(
                !key_dispatch(&log, &good, &events, 0..7, 11, before_fence, 3)
                    .1
                    .is_empty(),
                "{name} must fail"
            );
        }
    }
}
