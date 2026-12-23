//! On-demand native input-to-visible-response proof on a private headless Sway.

use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{Read, Write},
    os::unix::{fs::DirBuilderExt, net::UnixDatagram},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    environment::{self, monotonic_ns},
    json::{Value, object},
    launcher::{BusPolicy, Headless, WindowMode, live_identity, process_state},
    picture::{Picture, Rect},
    pressure::{self, Pressure, Settings},
    result::utc_timestamp,
    sha256,
    stats::Summary,
};

type Result<T = ()> = std::result::Result<T, String>;

pub const HELP: &str = "\
eon-bench response --eon /nix/store/.../bin/eon --out DIR [OPTIONS]

Runs idle native clicks and keys in its own headless Sway, HOME, D-Bus and
Eon roots. Requires sway, swaymsg, wdotool, grim, dbus-daemon and timeout on
PATH. Never connects to the ambient display or Eon runtime. Linux only.

  --samples N       repetitions per case (default 100; 1..1000)
  --bound-ms N      warm input-to-visible budget (default 250; 1..10000)
  --sensitivity S   normal (default), drop, missing, delay or invalid: typing controls
  --topology-screen yes  screen idle busy-writer topologies after warm cases
  --pressure P            none (default), cpu-half, cpu-all, disk or memory
  --pressure-seconds N    window per warm case, 5 s warm-up included (default 60; 10..120)
  --pressure-workers N    disk: sequential writers and fsync workers, each (default 1; 1..2)
  --pressure-memory-mib N memory, required: MiB one worker keeps touching; needs a
                          cgroup with memory.max and memory.swap.max (systemd-run --scope)
  --guard-available-mib N abort pressure at host MemAvailable <= N MiB (default 6144)

Cases: tab click/key, pane click/key, popup open, Shortcuts button, inbox
filter click and typing. A raw terminal fixture supplies a visible identity
and response counter. Local dialogs use calibrated opposite-state image
regions. Captures bracket visibility; model/present timestamps alone never
pass. Writes DIR/result.json, trace.tsv, telemetry.tsv (1 Hz PSI, swap,
writeback and owned-process counters), logs and PPM captures, including
failed samples. DIR must not exist. Pressure, if chosen, runs only during
warm cases, each in its own bounded window; it never builds or changes an
installed profile. Exit 0: all attempted inputs pass; 1: failure/inconclusive; 2: usage.
Sensitivity runs are expected to exit 1: drop explicitly discards one key;
missing omits its effect without refusal;
delay holds its response for twice the budget; invalid suppresses one driver
send, which must report unobserved ingress. Not part of default eon-test.
See docs/DEVELOPMENT.md for the isolated candidate recipe.";

pub struct Options {
    eon: PathBuf,
    out: PathBuf,
    samples: usize,
    bound: Duration,
    sensitivity: String,
    pressure: Settings,
    topology_screen: bool,
}

pub fn options(arguments: &[String]) -> Result<Options> {
    let mut values = HashMap::new();
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        if matches!(flag.as_str(), "--help" | "-h") {
            println!("{HELP}");
            return Err(String::new());
        }
        if !matches!(
            flag.as_str(),
            "--eon" | "--out" | "--samples" | "--bound-ms" | "--sensitivity" | "--topology-screen"
        ) && !pressure::FLAGS.contains(&flag.as_str())
        {
            return Err(format!("unknown argument {flag}\n{HELP}"));
        }
        let value = arguments.next().ok_or(format!("{flag} needs a value"))?;
        if values.insert(flag.as_str(), value.as_str()).is_some() {
            return Err(format!("{flag} is repeated"));
        }
    }
    let number = |key, default, max| -> Result<usize> {
        values
            .get(key)
            .copied()
            .unwrap_or(default)
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0 && n <= max)
            .ok_or(format!("invalid {key}"))
    };
    let sensitivity = values.get("--sensitivity").copied().unwrap_or("normal");
    if !matches!(
        sensitivity,
        "normal" | "drop" | "missing" | "delay" | "invalid"
    ) {
        return Err("--sensitivity must be normal, drop, missing, delay or invalid".into());
    }
    let pressure = Settings::parse(&values)?;
    let topology_screen = values.get("--topology-screen") == Some(&"yes");
    if values.contains_key("--topology-screen")
        && (!topology_screen
            || pressure.profile != pressure::Profile::None
            || sensitivity != "normal")
    {
        return Err("--topology-screen requires yes, normal sensitivity and no pressure".into());
    }
    Ok(Options {
        eon: PathBuf::from(values.get("--eon").ok_or("--eon is required")?),
        out: PathBuf::from(values.get("--out").ok_or("--out is required")?),
        samples: number("--samples", "100", 1000)?,
        bound: Duration::from_millis(number("--bound-ms", "250", 10000)? as u64),
        sensitivity: sensitivity.into(),
        pressure,
        topology_screen,
    })
}

fn failure(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Clone, Debug)]
pub(crate) struct Event {
    pub(crate) owner: String,
    pub(crate) pid: u32,
    pub(crate) seq: u64,
    pub(crate) at: u64,
    pub(crate) lost: u64,
    pub(crate) stage: String,
    pub(crate) detail: String,
}
impl Event {
    pub(crate) fn parse(line: &str) -> Result<Self> {
        let fields: Vec<_> = line.splitn(7, '\t').collect();
        if fields.len() != 7 {
            return Err("incomplete trace packet".into());
        }
        Ok(Self {
            owner: fields[0].into(),
            pid: fields[1].parse().map_err(failure)?,
            seq: fields[2].parse().map_err(failure)?,
            at: fields[3].parse().map_err(failure)?,
            lost: fields[4].parse().map_err(failure)?,
            stage: fields[5].into(),
            detail: fields[6].into(),
        })
    }
}

fn trace_complete(events: &[Event]) -> Result {
    trace_complete_for(events, &["venus", "runtime", "orbit", "fixture"])
}

pub(crate) fn trace_complete_for(events: &[Event], owners: &[&str]) -> Result {
    let mut processes = BTreeMap::<u32, Vec<&Event>>::new();
    for event in events {
        processes.entry(event.pid).or_default().push(event);
    }
    for owner in owners {
        if !events.iter().any(|event| event.owner == *owner) {
            return Err(format!("missing {owner} instrumentation"));
        }
    }
    for (pid, mut events) in processes {
        events.sort_by_key(|event| (event.at, event.seq));
        let mut lifetimes: Vec<Vec<&Event>> = Vec::new();
        for event in events {
            if event.stage == "start" && event.seq == 0 {
                lifetimes.push(Vec::new());
            }
            lifetimes
                .last_mut()
                .ok_or(format!("missing trace start for {pid}"))?
                .push(event);
        }
        for mut lifetime in lifetimes {
            lifetime.sort_by_key(|event| event.seq);
            let owner = &lifetime[0].owner;
            for (expected, event) in lifetime.iter().enumerate() {
                if event.seq != expected as u64
                    || event.lost != 0
                    || event.owner != *owner
                    || (expected != 0 && event.stage == "start")
                {
                    return Err(format!(
                        "trace loss/duplicate for {pid} at sequence {expected}"
                    ));
                }
            }
            // exec ends this producer; the same PID can then start another instrumented program.
            if !matches!(lifetime.last().unwrap().stage.as_str(), "end" | "exec") {
                return Err(format!("incomplete trace lifecycle for {pid}"));
            }
        }
    }
    Ok(())
}

fn fixture_accounted(events: &[Event], pid: u32, next: u64, lost: u64) -> bool {
    let mut records: Vec<_> = events
        .iter()
        .filter(|e| e.owner == "fixture" && e.pid == pid)
        .collect();
    records.sort_by_key(|e| e.seq);
    lost == 0
        && records.len() as u64 == next
        && records
            .iter()
            .enumerate()
            .all(|(seq, e)| e.seq == seq as u64 && e.lost == 0)
        && records.last().is_some_and(|e| e.stage == "end")
}
fn primary_inputs<'a>(events: &'a [Event], class: &str) -> Vec<&'a Event> {
    events
        .iter()
        .filter(|e| e.owner == "venus" && e.stage == "input" && e.detail == class)
        .collect()
}
pub(crate) fn input_has_stage(
    events: &[Event],
    input: &Event,
    stage: &str,
    detail: Option<&str>,
) -> bool {
    let end = events
        .iter()
        .filter(|e| {
            e.owner == "venus"
                && e.pid == input.pid
                && e.seq > input.seq
                && matches!(e.stage.as_str(), "input" | "input_end")
        })
        .min_by_key(|e| e.seq);
    end.is_some_and(|end| {
        end.stage == "input_end"
            && (stage == "input_end"
                || events.iter().any(|e| {
                    e.owner == "venus"
                        && e.pid == input.pid
                        && e.seq > input.seq
                        && e.seq < end.seq
                        && e.stage == stage
                        && detail.is_none_or(|d| e.detail == d)
                }))
    })
}
fn receipts_match(events: &[Event], pid: u32, count: u32, expected: usize) -> bool {
    let receipts: Vec<_> = events
        .iter()
        .filter(|e| e.owner == "fixture" && e.stage == "fixture_input")
        .collect();
    receipts.len() == expected
        && receipts.iter().all(|e| e.pid == pid)
        && receipts
            .last()
            .is_some_and(|e| e.detail.parse::<u32>().ok() == Some(count))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    OnTime,
    Late,
    Inconclusive,
    Uncorrelated,
    Unobserved,
    Rejected,
    FixtureDropped,
    Missing,
}
impl Verdict {
    fn name(self) -> &'static str {
        match self {
            Self::OnTime => "on-time",
            Self::Late => "late",
            Self::Inconclusive | Self::Uncorrelated => "inconclusive",
            Self::Unobserved => "unobserved-ingress",
            Self::Rejected => "rejected",
            Self::FixtureDropped => "fixture-dropped",
            Self::Missing => "missing-response",
        }
    }
}
fn classify(lower: u64, upper: Option<u64>, bound: u64, rejected: bool) -> Verdict {
    match upper {
        Some(upper) if upper <= bound => Verdict::OnTime,
        Some(_) if lower > bound => Verdict::Late,
        Some(_) => Verdict::Inconclusive,
        None if rejected => Verdict::Rejected,
        None => Verdict::Missing,
    }
}

impl Rect {
    fn parse(text: &str) -> Option<Self> {
        let n: Vec<f64> = text
            .split_whitespace()
            .map(str::parse)
            .collect::<std::result::Result<_, _>>()
            .ok()?;
        if n.len() != 4 || n.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return None;
        }
        Some(Self {
            x: n[0].round() as u32,
            y: n[1].round() as u32,
            w: n[2].round() as u32,
            h: n[3].round() as u32,
        })
    }
}
impl Picture {
    fn barcode(&self, rect: Rect, grid: [f64; 3]) -> Option<u32> {
        let [width, height, padding] = grid;
        let mut code = 0;
        for bit in 0..32 {
            let x = (f64::from(rect.x) + padding + (f64::from(bit) + 0.5) * width).floor() as usize;
            let y = (f64::from(rect.y) + padding + 2.5 * height).floor() as usize;
            let pixel = self.pixel(x, y)?;
            let value = if pixel.iter().all(|&v| v > 220) {
                1
            } else if pixel.iter().all(|&v| v < 30) {
                0
            } else {
                return None;
            };
            code = (code << 1) | value;
        }
        Some(code)
    }
}

pub(crate) const COLLECTOR_STOP: Duration = Duration::from_secs(5);
pub(crate) struct Collector {
    receiver: mpsc::Receiver<Event>,
    alive: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Collector {
    pub(crate) fn start(socket: UnixDatagram, file: impl Write + Send + 'static) -> Result<Self> {
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .map_err(failure)?;
        let (sender, receiver) = mpsc::sync_channel(262_144);
        let alive = Arc::new(AtomicBool::new(true));
        let failed = Arc::new(AtomicBool::new(false));
        let (running, had_error) = (Arc::clone(&alive), Arc::clone(&failed));
        let thread = thread::spawn(move || {
            let mut file = std::io::BufWriter::new(file);
            let mut bytes = [0; 4097];
            loop {
                match socket.recv(&mut bytes) {
                    Ok(length) => {
                        let event = std::str::from_utf8(&bytes[..length])
                            .map_err(failure)
                            .and_then(|text| {
                                if length > 4096 {
                                    return Err("oversize trace packet".into());
                                }
                                writeln!(file, "{text}").map_err(failure)?;
                                Event::parse(text)
                            });
                        match event {
                            Ok(event) => {
                                if sender.try_send(event).is_err() {
                                    had_error.store(true, Ordering::Relaxed);
                                }
                            }
                            Err(_) => {
                                had_error.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        if !running.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    Err(_) => {
                        had_error.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
            if file.flush().is_err() {
                had_error.store(true, Ordering::Relaxed);
            }
        });
        Ok(Self {
            receiver,
            alive,
            failed,
            thread: Some(thread),
        })
    }
    pub(crate) fn wait_presented(
        &self,
        pid: u32,
        after: u64,
        revision: u64,
        limit: Duration,
    ) -> Result<u64> {
        let deadline = Instant::now() + limit;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let Ok(event) = self.receiver.recv_timeout(remaining) else {
                break;
            };
            if event.owner == "venus"
                && event.pid == pid
                && event.stage == "present_revision"
                && event.at >= after
                && let Some(visible) = event
                    .detail
                    .split_once(" Some(")
                    .and_then(|(_, value)| value.strip_suffix(')'))
                    .and_then(|value| value.parse::<u64>().ok())
                && visible >= revision
            {
                return Ok(visible);
            }
        }
        if self.failed.load(Ordering::Relaxed) {
            return Err("trace collector lost records or could not write its log".into());
        }
        Err(format!(
            "Venus did not present terminal revision {revision} within {limit:?}"
        ))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn drain(&self, out: &mut Vec<Event>) -> Result {
        for event in self.receiver.try_iter() {
            if out.len() >= 250_000 {
                return Err("trace record bound exceeded".into());
            }
            out.push(event);
        }
        if self.failed.load(Ordering::Relaxed) {
            return Err("trace collector lost records or could not write its log".into());
        }
        Ok(())
    }

    /// Stops the reader; a log write still stalled after `limit` fails instead of hanging.
    pub(crate) fn finish(&mut self, limit: Duration) -> Result {
        self.alive.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let stop = Instant::now() + limit;
            while !thread.is_finished() {
                if Instant::now() >= stop {
                    return Err("trace collector did not stop".into());
                }
                thread::sleep(Duration::from_millis(5));
            }
            thread.join().map_err(|_| "trace collector panicked")?;
        }
        if self.failed.load(Ordering::Relaxed) {
            return Err("trace collector lost records or could not write its log".into());
        }
        Ok(())
    }
}
impl Drop for Collector {
    fn drop(&mut self) {
        let _ = self.finish(COLLECTOR_STOP);
    }
}

struct Session {
    launch: Headless,
    collector: Collector,
    pressure: Pressure,
    deadline: Instant,
    events: Vec<Event>,
    targets: HashMap<String, Rect>,
    grid: Option<[f64; 3]>,
}
impl Session {
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        self.launch.command(program)
    }
    fn call(&mut self, program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Result<String> {
        if crate::sys::signal::received().is_some() {
            return Err("response run cancelled".into());
        }
        if Instant::now() >= self.deadline {
            return Err(
                "response run exceeded its deadline (15 minutes plus pressure windows)".into(),
            );
        }
        let mut command = self.command("timeout");
        let result = command
            .arg("10s")
            .arg(program)
            .args(args)
            .output()
            .map_err(failure)?;
        self.pump()?;
        if !result.status.success() {
            return Err(format!(
                "command failed ({}): {}",
                result.status,
                String::from_utf8_lossy(&result.stderr)
            ));
        }
        String::from_utf8(result.stdout).map_err(failure)
    }
    fn eon(&mut self, args: &[&str]) -> Result<Value> {
        let program = self.launch.eon.clone();
        let output = self.call(program, args)?;
        Value::parse(&output)
    }
    fn native(&mut self, args: &[&str]) -> Result {
        let mut all = vec!["--backend", "wlr-protocols"];
        all.extend_from_slice(args);
        self.call("wdotool", &all).map(|_| ())
    }
    fn pump(&mut self) -> Result {
        for event in self.collector.receiver.try_iter() {
            if self.events.len() >= 1_000_000 {
                return Err("trace record bound exceeded".into());
            }
            if event.owner == "venus"
                && event.stage == "target"
                && let Some((name, rect)) = event.detail.split_once(' ')
            {
                self.targets.insert(
                    name.into(),
                    Rect::parse(rect).ok_or("bad target rectangle")?,
                );
            }
            if event.owner == "venus" && event.stage == "grid" {
                let numbers: Vec<f64> = event
                    .detail
                    .split_whitespace()
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()
                    .map_err(failure)?;
                self.grid = Some(numbers.try_into().map_err(|_| "bad grid")?);
            }
            // Retain private instrumented descendants before their parent can exit.
            if !self.launch.processes.known.contains_key(&event.pid) {
                self.launch.processes.remember(event.pid);
                self.pressure.track(&self.launch.processes.known);
            }
            self.events.push(event);
        }
        if self.collector.failed.load(Ordering::Relaxed) {
            return Err("trace collector failed".into());
        }
        Ok(())
    }
    fn fixture_command(&mut self, pid: u32, message: &str) -> Result<String> {
        if !self
            .launch
            .processes
            .known
            .get(&pid)
            .is_some_and(|identity| live_identity(pid, identity))
        {
            return Err(format!("fixture {pid} is no longer owned/live"));
        }
        let directory = Path::new(&self.launch.env["XDG_RUNTIME_DIR"]);
        let reply_path = directory.join("reply");
        let target = directory.join(format!("f{pid}"));
        let _ = fs::remove_file(&reply_path);
        let socket = UnixDatagram::bind(&reply_path).map_err(failure)?;
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .map_err(failure)?;
        socket
            .set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(failure)?;
        socket
            .send_to(message.as_bytes(), &target)
            .map_err(failure)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut bytes = [0; 128];
        loop {
            self.pump()?;
            match socket.recv_from(&mut bytes) {
                Ok((length, source)) if source.as_pathname() == Some(target.as_path()) => {
                    return std::str::from_utf8(&bytes[..length])
                        .map(str::to_owned)
                        .map_err(failure);
                }
                Ok(_) => return Err("unexpected fixture control peer".into()),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(failure(e)),
            }
            if Instant::now() >= deadline {
                return Err(format!("fixture {pid} {message} handshake timed out"));
            }
        }
    }
    fn finish_fixtures(&mut self) -> Result {
        self.pump()?;
        let pids: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.owner == "fixture" && e.stage == "start")
            .map(|e| e.pid)
            .collect();
        for pid in pids {
            let ack = self.fixture_command(pid, "finish")?;
            let numbers = ack
                .split_whitespace()
                .map(str::parse::<u64>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(failure)?;
            let [ack_pid, next, lost] = numbers.as_slice() else {
                return Err("invalid fixture final accounting".into());
            };
            if *ack_pid != u64::from(pid) || *lost != 0 {
                return Err(format!("fixture {pid} final trace loss"));
            }
            self.until(
                3,
                &format!("fixture {pid} final trace missing"),
                |session| Ok(fixture_accounted(&session.events, pid, *next, *lost).then_some(())),
            )?;
        }
        Ok(())
    }
    fn until<T>(
        &mut self,
        seconds: u64,
        error: &str,
        mut check: impl FnMut(&mut Self) -> Result<Option<T>>,
    ) -> Result<T> {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            self.pump()?;
            if let Some(value) = check(self)? {
                return Ok(value);
            }
            if Instant::now() >= deadline {
                return Err(error.into());
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn latest_venus(&self, stage: &str) -> Option<&Event> {
        self.events
            .iter()
            .rev()
            .find(|e| e.owner == "venus" && e.stage == stage)
    }
    fn wait(&mut self, after: u64, expected: &str) -> Result {
        self.until(15, &format!("no presented {expected}"), |session| {
            let has_frame = session
                .latest_venus("present_revision")
                .is_some_and(|event| !event.detail.ends_with(" None"));
            Ok((has_frame
                && session.latest_venus("present").is_some_and(|event| {
                    event.at >= after
                        && event.detail.split_whitespace().any(|word| {
                            if expected == "popup=+" {
                                word.starts_with("popup=") && word != "popup=-"
                            } else {
                                word == expected
                            }
                        })
                }))
            .then_some(()))
        })
    }
    fn focus(&mut self, target: &str) -> Result {
        let tab = target.starts_with('t');
        if tab {
            self.eon(&["tab", "switch", target, "--json"])?;
        } else {
            self.eon(&["focus", target, "--json"])?;
        }
        self.wait(0, &format!("{}={target}", if tab { "tab" } else { "pane" }))
    }
    fn verify_focus(&mut self) -> Result {
        let tree = Value::parse(&self.call("swaymsg", &["-t", "get_tree", "-r"])?)?;
        let node = crate::terminals::find_window(&tree, &mut |value| {
            (value.get("focused").and_then(Value::as_bool) == Some(true)).then_some(value)
        })
        .ok_or("private compositor has no focused surface")?;
        let pid = node
            .get("pid")
            .and_then(Value::as_u64)
            .ok_or("private focus is not a client")?;
        if !self
            .events
            .iter()
            .any(|e| e.owner == "venus" && u64::from(e.pid) == pid)
        {
            return Err("private focused surface is not the instrumented Venus".into());
        }
        Ok(())
    }
    fn key(&mut self, key: &str) -> Result {
        self.native(&["key", key])
    }
    fn click(&mut self, target: &str) -> Result {
        let rect = *self
            .targets
            .get(target)
            .ok_or(format!("no native target {target}"))?;
        let x = (rect.x + rect.w / 2).to_string();
        let y = (rect.y + rect.h / 2).to_string();
        self.native(&["mousemove", &x, &y])?;
        self.native(&["click", "1"])
    }
    fn capture(&mut self, name: &str, rect: Option<Rect>) -> Result<(Picture, u64, u64)> {
        let path = self.launch.out.join(name);
        let geometry = rect.map(|r| format!("{},{} {}x{}", r.x, r.y, r.w, r.h));
        let mut args = vec!["-t", "ppm"];
        if let Some(geometry) = &geometry {
            args.extend(["-g", geometry.as_str()]);
        }
        args.push(path.to_str().ok_or("non-UTF8 output path")?);
        let begin = monotonic_ns();
        self.call("grim", &args)?;
        let end = monotonic_ns();
        let picture = Picture::read(&path)?;
        if rect.is_some_and(|r| picture.width != r.w as usize || picture.height != r.h as usize) {
            return Err("capture region dimensions changed".into());
        }
        Ok((picture, begin, end))
    }
    fn reference(&mut self, name: &str, rect: Rect) -> Result<Vec<u8>> {
        self.capture(name, None)?.0.crop(rect)
    }
}

fn start(options: &Options) -> Result<Session> {
    let mut launch = Headless::new(&options.out, &options.eon, WindowMode::Fullscreen)?;
    let out = launch.out.clone();
    let runtime = PathBuf::from(&launch.env["XDG_RUNTIME_DIR"]);
    let bench = std::env::current_exe().map_err(failure)?;
    let socket_path = runtime.join("trace");
    let argv = Value::Array(vec![
        bench.display().to_string().into(),
        "response-fixture".into(),
        socket_path.display().to_string().into(),
        runtime.display().to_string().into(),
        options.sensitivity.as_str().into(),
        (options.bound.as_millis() * 2).to_string().into(),
    ])
    .to_pretty();
    let config = format!(
        "[shell]\ncommand = {}\n[anima]\nenabled = false\n[sidebar]\nenabled = {}\n[terminal]\nbackground_opacity = 1.0\n[popups.git]\ncommand = {}\nkeep_alive = true\n",
        argv.trim(),
        !options.topology_screen,
        argv.trim()
    );
    fs::write(out.join("config/config.toml"), config).map_err(failure)?;
    let socket = UnixDatagram::bind(&socket_path).map_err(failure)?;
    let env = &mut launch.env;
    env.insert("EON_BENCH_TRACE".into(), socket_path.display().to_string());
    if options.topology_screen {
        // Busy writers can fill the trace socket: wait there instead of losing records.
        env.insert("EON_BENCH_TRACE_BLOCKING".into(), "1".into());
    }
    let pressure = Pressure::start(&options.pressure, &out, &bench)?;
    let mut session = Session {
        launch,
        pressure,
        collector: Collector::start(
            socket,
            File::create(out.join("trace.tsv")).map_err(failure)?,
        )?,
        // Every warm case's pressure window is bounded, so pressure adds at most its total.
        deadline: Instant::now() + Duration::from_secs(15 * 60) + options.pressure.total(),
        events: Vec::new(),
        targets: HashMap::new(),
        grid: None,
    };
    let executable = session.launch.eon.clone();
    let versions = session.call(executable, &["versions"])?;
    fs::write(out.join("versions.txt"), versions).map_err(failure)?;
    session.launch.start_compositor(BusPolicy::Session)?;
    session.launch.spawn("wdotool", &["prime"], "prime.log")?;
    session.launch.start_eon()?;
    session.pressure.track(&session.launch.processes.known);
    session.wait(0, "popup=+")?;
    // Escape is the documented startup-picker dismissal; no shell/zoxide timing dependency.
    session.key("Escape")?;
    session.wait(0, "popup=-")?;
    Ok(session)
}

#[derive(Clone)]
enum Stimulus {
    Burst(usize),
    Key(&'static str),
    Click(String),
}
enum Oracle {
    Terminal { pid: u32, count: u32, rect: Rect },
    Region { rect: Rect, pixels: Vec<u8> },
}
struct Case {
    name: &'static str,
    initial: String,
    expected: String,
    stimulus: Stimulus,
    oracle: Oracle,
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or(format!("missing string {key}"))
}
fn active_tab(snapshot: &Value) -> Result<&Value> {
    let selected = field(snapshot, "active_tab")?;
    snapshot
        .get("tabs")
        .and_then(Value::as_array)
        .and_then(|tabs| {
            tabs.iter()
                .find(|tab| field(tab, "id").ok() == Some(selected))
        })
        .ok_or("no active tab".into())
}
fn terminal_pid(session: &mut Session, pane: Option<&str>) -> Result<u32> {
    let snapshot = session.eon(&["session", "--json"])?;
    let tab = active_tab(&snapshot)?;
    let (collection, id) = match pane {
        Some(pane) => ("panes", pane),
        None => ("popups", field(tab, "selected_popup")?),
    };
    let expected = |entry: &&Value| field(entry, "id").ok() == Some(id);
    let entry = tab
        .get(collection)
        .and_then(Value::as_array)
        .and_then(|entries| entries.iter().find(expected))
        .ok_or("no expected terminal")?;
    let terminal = field(entry, "terminal")?;
    let prefix = format!("{terminal}.");
    session.until(10, &format!("no fixture for {terminal}"), |session| {
        Ok(session
            .events
            .iter()
            .find(|e| e.owner == "fixture" && e.stage == "start" && e.detail.starts_with(&prefix))
            .map(|e| e.pid))
    })
}
fn latest_count(session: &Session, pid: u32) -> u32 {
    session
        .events
        .iter()
        .rev()
        .find(|e| e.pid == pid && e.stage == "fixture_input")
        .and_then(|e| e.detail.parse().ok())
        .unwrap_or(0)
}
fn barcode(pid: u32, count: u32) -> u32 {
    ((pid & 65535) << 16) | count
}

fn distinct_barcodes<const N: usize>(pids: [u32; N]) -> Result {
    let mut identities = pids.map(|pid| barcode(pid, 0));
    identities.sort_unstable();
    if identities.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(
            "fixture identities alias in the visible barcode; rerun with fresh PIDs".into(),
        );
    }
    Ok(())
}

fn event_value(event: &Event) -> Value {
    object([
        ("owner", event.owner.as_str().into()),
        ("pid", u64::from(event.pid).into()),
        ("sequence", event.seq.into()),
        ("at_ns", event.at.to_string().into()),
        ("stage", event.stage.as_str().into()),
        ("detail", event.detail.as_str().into()),
    ])
}

fn measure(
    session: &mut Session,
    options: &Options,
    case: &Case,
    ordinal: usize,
) -> Result<(Value, Verdict)> {
    if let Stimulus::Click(target) = &case.stimulus {
        let rect = *session
            .targets
            .get(target)
            .ok_or(format!("no click target {target}"))?;
        session.native(&[
            "mousemove",
            &(rect.x + rect.w / 2).to_string(),
            &(rect.y + rect.h / 2).to_string(),
        ])?;
    }
    session.verify_focus()?;
    let rect = match &case.oracle {
        Oracle::Terminal { rect, .. } => {
            let [width, height, padding] = session.grid.ok_or("missing grid metrics")?;
            let w = (padding + 32.0 * width).ceil() as u32;
            let h = (padding + 3.0 * height).ceil() as u32;
            if w > rect.w || h > rect.h {
                return Err("fixture barcode does not fit the terminal viewport".into());
            }
            Rect { w, h, ..*rect }
        }
        Oracle::Region { rect, .. } => *rect,
    };
    let prefix = format!("{}-{ordinal}", case.name);
    let screen = TOPOLOGIES.contains(&case.name);
    let capture_prefix = format!("{prefix}-");
    let capture_prefix = if screen { &capture_prefix } else { "" };
    let before_file = format!("{capture_prefix}before.ppm");
    let before = session.capture(&before_file, Some(rect))?.0;
    let after_file = format!("{capture_prefix}after.ppm");
    let local = Rect { x: 0, y: 0, ..rect };
    let matches = |picture: &Picture, session: &Session| -> Result<bool> {
        match &case.oracle {
            Oracle::Terminal { pid, count, .. } => Ok(picture
                .barcode(local, session.grid.ok_or("missing grid metrics")?)
                == Some(barcode(*pid, *count))),
            Oracle::Region { pixels, .. } => Ok(picture.crop(local)? == *pixels),
        }
    };
    if matches(&before, session)? {
        return Err(format!("{} has no opposite-state visual oracle", case.name));
    }
    if case.name == "typing" && matches!(options.sensitivity.as_str(), "drop" | "missing" | "delay")
    {
        let Oracle::Terminal { pid, .. } = case.oracle else {
            return Err("typing requires fixture".into());
        };
        if session.fixture_command(pid, "arm")? != "armed" {
            return Err("fixture did not arm".into());
        }
    }
    let first_event = session.events.len();
    let begin = monotonic_ns();
    let mut sent = Vec::new();
    let injected = !(options.sensitivity == "invalid" && case.name == "typing");
    match &case.stimulus {
        Stimulus::Key(key) => {
            if injected {
                session.key(key)?;
            }
        }
        Stimulus::Click(_) => {
            session.native(&["click", "1"])?;
        }
        Stimulus::Burst(count) => {
            for _ in 0..*count {
                let at = monotonic_ns();
                session.key("x")?;
                sent.push(object([
                    ("sent_ns", at.to_string().into()),
                    ("send_completed_ns", monotonic_ns().to_string().into()),
                ]));
            }
        }
    }
    let send_end = monotonic_ns();
    let mut lower = 0;
    let mut upper = None;
    let mut capture_times = Vec::new();
    // In idle tests a missing response still gets a post-deadline drain; never retry input.
    'phases: for (drain, seconds, pause) in [(false, 10, 20), (true, 30, 100)] {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while !drain || Instant::now() < deadline {
            let (picture, requested, captured) = session.capture(&after_file, Some(rect))?;
            capture_times.push(object([
                ("requested_ns", requested.to_string().into()),
                ("completed_ns", captured.to_string().into()),
            ]));
            if matches(&picture, session)? {
                upper = Some(captured - begin);
                break 'phases;
            }
            lower = requested.saturating_sub(begin);
            if !drain && Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(pause));
        }
    }
    session.pump()?;
    let end = monotonic_ns();
    let events: Vec<_> = session.events[first_event..]
        .iter()
        .filter(|event| event.at >= begin && event.at <= end)
        .cloned()
        .collect();
    let expected_inputs = if let Stimulus::Burst(count) = case.stimulus {
        count
    } else {
        1
    };
    let primary = if matches!(case.stimulus, Stimulus::Click(_)) {
        "pointer Pressed"
    } else {
        "key Pressed"
    };
    let ingress = primary_inputs(&events, primary);
    let rejected = ingress
        .iter()
        .any(|input| input_has_stage(&events, input, "input_rejected", None));
    let mut verdict = classify(lower, upper, options.bound.as_nanos() as u64, rejected);
    if upper.is_none()
        && events
            .iter()
            .any(|e| e.owner == "fixture" && e.stage == "fixture_drop")
    {
        verdict = Verdict::FixtureDropped;
    }
    if upper.is_some() {
        if ingress.len() != expected_inputs {
            verdict = Verdict::Uncorrelated;
        }
        let expected = session.latest_venus("present").is_some_and(|e| {
            e.at >= begin
                && e.detail
                    .split_whitespace()
                    .any(|word| word == case.expected)
        });
        if !expected || ingress.is_empty() {
            verdict = Verdict::Uncorrelated;
        }
        // State from the independent CLI must agree with the native response.
        let snapshot = session.eon(&["session", "--json"])?;
        let (key, value) = case.expected.split_once('=').ok_or("bad expected state")?;
        if key == "tab" && field(&snapshot, "active_tab")? != value
            || key == "pane" && field(active_tab(&snapshot)?, "selected_pane")? != value
        {
            return Err(format!("{} responded on the wrong target", case.name));
        }
        if let Oracle::Terminal { pid, count, .. } = case.oracle
            && matches!(case.stimulus, Stimulus::Key("x") | Stimulus::Burst(_))
            && (!receipts_match(&events, pid, count, expected_inputs)
                || latest_count(session, pid) != count)
        {
            verdict = Verdict::Uncorrelated;
        }
    }
    if let Oracle::Terminal { pid, .. } = case.oracle
        && matches!(case.stimulus, Stimulus::Key("x") | Stimulus::Burst(_))
        && events
            .iter()
            .any(|e| e.owner == "fixture" && e.stage == "fixture_input" && e.pid != pid)
    {
        verdict = Verdict::Uncorrelated;
    }
    let stage_values = events.iter().map(event_value).collect();
    for input in &mut sent {
        let at = field(input, "sent_ns")?.parse::<u64>().map_err(failure)?;
        if let Value::Object(fields) = input {
            fields.push((
                "visible_upper_ns".into(),
                upper.map(|duration| begin + duration - at).into(),
            ));
        }
    }
    if ingress.is_empty() && upper.is_none() {
        verdict = Verdict::Unobserved;
    }
    let sample = object([
        ("case", case.name.into()),
        ("ordinal", (ordinal as u64).into()),
        ("status", verdict.name().into()),
        ("attempted_ns", begin.to_string().into()),
        ("injected", injected.into()),
        ("sent_ns", injected.then(|| begin.to_string()).into()),
        ("send_completed_ns", send_end.to_string().into()),
        ("burst_inputs", Value::Array(sent)),
        (
            "capture_region",
            object([
                ("x", u64::from(rect.x).into()),
                ("y", u64::from(rect.y).into()),
                ("width", u64::from(rect.w).into()),
                ("height", u64::from(rect.h).into()),
            ]),
        ),
        ("visible_lower_ns", lower.into()),
        ("visible_upper_ns", upper.into()),
        ("captures", Value::Array(capture_times)),
        ("stages", Value::Array(stage_values)),
    ]);
    if !screen && verdict != Verdict::OnTime {
        fs::copy(
            session.launch.out.join("before.ppm"),
            session.launch.out.join(format!("{prefix}-before.ppm")),
        )
        .map_err(failure)?;
        fs::copy(
            session.launch.out.join("after.ppm"),
            session.launch.out.join(format!("{prefix}-after.ppm")),
        )
        .map_err(failure)?;
    }
    Ok((sample, verdict))
}

fn attempt(
    session: &mut Session,
    options: &Options,
    case: &Case,
    ordinal: usize,
    samples: &mut Vec<Value>,
) -> Result<Verdict> {
    let attempted = monotonic_ns();
    match measure(session, options, case, ordinal) {
        Ok((sample, verdict)) => {
            samples.push(sample);
            Ok(verdict)
        }
        Err(error) => {
            samples.push(object([
                ("case", case.name.into()),
                ("ordinal", (ordinal as u64).into()),
                ("status", "harness-error".into()),
                ("attempted_ns", attempted.to_string().into()),
                ("error", error.as_str().into()),
            ]));
            Err(error)
        }
    }
}

fn route_after_switch(
    session: &mut Session,
    options: &Options,
    name: &'static str,
    expected: &str,
    pid: u32,
    ordinal: usize,
    samples: &mut Vec<Value>,
) -> Result<Verdict> {
    // Header navigation keeps chrome focus; Escape changes only keyboard focus, not attachment.
    session.key("Escape")?;
    let rect = terminal_rect(session)?;
    let case = Case {
        name,
        initial: String::new(),
        expected: expected.into(),
        stimulus: Stimulus::Key("x"),
        oracle: Oracle::Terminal {
            pid,
            count: latest_count(session, pid) + 1,
            rect,
        },
    };
    attempt(session, options, &case, ordinal, samples)
}
fn count_verdict(verdict: Verdict, failures: &mut usize, name: &str, ordinal: usize) -> Result {
    match verdict {
        Verdict::OnTime => Ok(()),
        Verdict::Late | Verdict::Inconclusive => {
            *failures += 1;
            Ok(())
        }
        _ => Err(format!("{name} sample {ordinal}: {}", verdict.name())),
    }
}

fn cases(
    session: &mut Session,
    options: &Options,
    samples: &mut Vec<Value>,
    topology_attempts: &mut Vec<Value>,
) -> Result {
    let mut timing_failures = 0;
    session.eon(&["pane", "create", "--json"])?;
    let directory = session
        .launch
        .out
        .to_str()
        .ok_or("non-UTF8 output path")?
        .to_owned();
    session.eon(&["tab", "create", "--dir", &directory, "--json"])?;
    session.focus("p1")?;
    let p1 = terminal_pid(session, Some("p1"))?;
    let r1 = terminal_rect(session)?;
    session.focus("p2")?;
    let p2 = terminal_pid(session, Some("p2"))?;
    let r2 = terminal_rect(session)?;
    session.focus("t2")?;
    let p3 = terminal_pid(session, Some("p3"))?;
    let r3 = terminal_rect(session)?;
    let mut cases = Vec::new();
    for (name, stimulus) in [
        ("tab-click", Stimulus::Click("tab-t2".into())),
        ("tab-key", Stimulus::Key("ctrl+Tab")),
        ("pane-click", Stimulus::Click("pane-p2".into())),
        ("pane-key", Stimulus::Key("alt+j")),
    ] {
        let (initial, expected, pid, rect) = if name.starts_with("tab-") {
            ("t1", "tab=t2", p3, r3)
        } else {
            ("p1", "pane=p2", p2, r2)
        };
        cases.push(Case {
            name,
            initial: initial.into(),
            expected: expected.into(),
            stimulus,
            oracle: Oracle::Terminal {
                pid,
                count: 0,
                rect,
            },
        });
    }
    session.focus("p1")?;
    let cold_begin = monotonic_ns();
    let cold_event = session.events.len();
    session.key("alt+shift+j")?;
    session.wait(0, "popup=+")?;
    let popup = terminal_pid(session, None)?;
    distinct_barcodes([p1, p2, p3, popup])?;
    let popup_rect = terminal_rect(session)?;
    let snapshot = session.eon(&["session", "--json"])?;
    let popup_id = field(active_tab(&snapshot)?, "selected_popup")?.to_owned();
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut cold_lower = 0;
    let (requested, captured, cold_visible) = loop {
        let (picture, requested, captured) = session.capture("cold-popup.ppm", None)?;
        let visible = picture.barcode(popup_rect, session.grid.ok_or("missing popup grid")?)
            == Some(barcode(popup, 0));
        if visible || Instant::now() >= deadline {
            break (requested, captured, visible);
        }
        cold_lower = requested.saturating_sub(cold_begin);
        thread::sleep(Duration::from_millis(20));
    };
    let cold_verdict = if cold_visible {
        classify(
            cold_lower,
            Some(captured - cold_begin),
            6_000_000_000,
            false,
        )
    } else {
        Verdict::Inconclusive
    };
    samples.push(object([
        ("case", "popup-cold".into()),
        ("ordinal", 0u64.into()),
        ("status", cold_verdict.name().into()),
        ("sent_ns", cold_begin.to_string().into()),
        ("bound_ms", 6000u64.into()),
        ("visible_lower_ns", cold_lower.into()),
        ("visible_upper_ns", Some(captured - cold_begin).into()),
        ("capture_requested_ns", requested.to_string().into()),
        ("capture_completed_ns", captured.to_string().into()),
        (
            "stages",
            Value::Array(
                session.events[cold_event..]
                    .iter()
                    .map(event_value)
                    .collect(),
            ),
        ),
    ]));
    if !cold_visible {
        return Err("cold popup did not visibly respond within six seconds".into());
    }
    timing_failures += usize::from(cold_verdict != Verdict::OnTime);
    session.key("alt+shift+j")?;
    session.wait(0, "popup=-")?;
    cases.push(Case {
        name: "popup",
        initial: "p1".into(),
        expected: format!("popup={popup_id}"),
        stimulus: Stimulus::Key("alt+shift+j"),
        oracle: Oracle::Terminal {
            pid: popup,
            count: 0,
            rect: popup_rect,
        },
    });
    session.key("alt+slash")?;
    session.wait(0, "viewer=true")?;
    let rect = *session
        .targets
        .get("dialog")
        .ok_or("missing viewer rectangle")?;
    // The static title band, clear of scrolling contents and the terminal behind it.
    // A notched dialog title rises into the top bar, whose live chips (CPU, RAM)
    // would change the band between captures, so the band starts below the bar.
    let bar = session
        .targets
        .iter()
        .filter(|(name, _)| name.starts_with("control-"))
        .map(|(_, control)| control.y + control.h)
        .max()
        .unwrap_or(0);
    let region = Rect {
        x: rect.x + 10,
        y: (rect.y + 10).max(bar + 4),
        w: rect.w.saturating_sub(20),
        h: 30,
    };
    let reference = session.reference("viewer-reference.ppm", region)?;
    let mut controls = Vec::new();
    let mut captured = true;
    for (name, primary) in [("key", "key Pressed"), ("inside-click", "pointer Pressed")] {
        session.pump()?;
        let first_event = session.events.len();
        let begin = monotonic_ns();
        if name == "key" {
            session.key("x")?;
        } else {
            session.click("dialog")?;
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            session.pump()?;
            let events = &session.events[first_event..];
            let inputs = primary_inputs(events, primary);
            if inputs.len() == 1 && input_has_stage(events, inputs[0], "input_consumed", None) {
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let (control, _, end) = session.capture(&format!("capture-control-{name}.ppm"), None)?;
        let events: Vec<_> = session.events[first_event..]
            .iter()
            .filter(|e| e.at >= begin && e.at <= end)
            .cloned()
            .collect();
        let inputs = primary_inputs(&events, primary);
        let consumed =
            inputs.len() == 1 && input_has_stage(&events, inputs[0], "input_consumed", None);
        let leaked = events
            .iter()
            .any(|e| e.stage == "fixture_input" || e.stage == "terminal_queue");
        let ok = control.crop(region)? == reference && !leaked && consumed;
        captured &= ok;
        controls.push(object([
            ("stimulus", name.into()),
            ("captured", ok.into()),
            ("sent_ns", begin.to_string().into()),
            ("checked_ns", end.to_string().into()),
            (
                "stages",
                Value::Array(events.iter().map(event_value).collect()),
            ),
        ]));
    }
    samples.push(object([
        ("case", "dialog-capture-control".into()),
        ("ordinal", 0u64.into()),
        (
            "status",
            if captured { "captured" } else { "inconclusive" }.into(),
        ),
        ("stimuli", Value::Array(controls)),
    ]));
    if !captured {
        return Err("dialog did not separately capture both control inputs".into());
    }
    session.key("Escape")?;
    session.wait(0, "viewer=false")?;
    cases.extend(
        [
            ("shortcuts-key", Stimulus::Key("alt+slash")),
            (
                "shortcuts-click",
                Stimulus::Click("control-Shortcuts".into()),
            ),
        ]
        .map(|(name, stimulus)| Case {
            name,
            initial: "p1".into(),
            expected: "viewer=true".into(),
            stimulus,
            oracle: Oracle::Region {
                rect: region,
                pixels: reference.clone(),
            },
        }),
    );
    session.key("alt+q")?;
    session.wait(0, "inbox=true")?;
    let filter = *session
        .targets
        .get("filter-NeedsInput")
        .ok_or("missing inbox filter rectangle")?;
    session.click("filter-NeedsInput")?;
    session.wait(0, "filter=NeedsInput")?;
    let reference = session.reference("filter-reference.ppm", filter)?;
    session.key("Left")?;
    session.wait(0, "filter=All")?;
    session.key("Escape")?;
    session.wait(0, "inbox=false")?;
    cases.push(Case {
        name: "menu-click",
        initial: "p1".into(),
        expected: "filter=NeedsInput".into(),
        stimulus: Stimulus::Click("filter-NeedsInput".into()),
        oracle: Oracle::Region {
            rect: filter,
            pixels: reference,
        },
    });
    cases.extend(
        [
            ("typing", Stimulus::Key("x"), 1),
            ("typing-burst", Stimulus::Burst(8), 8),
        ]
        .map(|(name, stimulus, count)| Case {
            name,
            initial: "p1".into(),
            expected: "pane=p1".into(),
            stimulus,
            oracle: Oracle::Terminal {
                pid: p1,
                count,
                rect: r1,
            },
        }),
    );
    let mut run_case = |session: &mut Session, mut case: Case| -> Result {
        let initial_failures = timing_failures;
        let window = session.pressure.begin(case.name)?;
        let measured = (|| -> Result {
            for ordinal in 0..options.samples {
                session.pressure.check(&window)?;
                session.focus(&case.initial)?;
                session.key("Escape")?;
                if case.name == "menu-click" {
                    session.key("alt+q")?;
                    session.wait(0, "inbox=true")?;
                    session.wait(0, "filter=All")?;
                }
                if let Oracle::Terminal {
                    pid, ref mut count, ..
                } = case.oracle
                {
                    *count = latest_count(session, pid)
                        + match case.stimulus {
                            Stimulus::Burst(n) => n as u32,
                            _ => u32::from(case.name == "typing"),
                        };
                }
                let verdict = attempt(session, options, &case, ordinal, samples)?;
                count_verdict(verdict, &mut timing_failures, case.name, ordinal)?;
                let routing = match case.name {
                    "tab-click" => Some(("tab-click-route", p3)),
                    "tab-key" => Some(("tab-key-route", p3)),
                    "pane-click" => Some(("pane-click-route", p2)),
                    "pane-key" => Some(("pane-key-route", p2)),
                    "popup" => Some(("popup-route", popup)),
                    "column-click" => Some(("column-click-route", p2)),
                    "column-key" => Some(("column-key-route", p2)),
                    _ => None,
                };
                if let Some((name, pid)) = routing {
                    let verdict = route_after_switch(
                        session,
                        options,
                        name,
                        &case.expected,
                        pid,
                        ordinal,
                        samples,
                    )?;
                    count_verdict(verdict, &mut timing_failures, name, ordinal)?;
                }
                match case.name {
                    "popup" => {
                        session.key("alt+shift+j")?;
                        session.wait(0, "popup=-")?;
                    }
                    "shortcuts-click" | "shortcuts-key" => {
                        session.key("Escape")?;
                        session.wait(0, "viewer=false")?;
                    }
                    "menu-click" => {
                        session.key("Escape")?;
                        session.wait(0, "inbox=false")?;
                    }
                    _ => {}
                }
            }
            Ok(())
        })();
        let ended = session.pressure.end(window);
        measured?;
        ended?;
        println!(
            "{}: {} samples, {} timing failures",
            case.name,
            options.samples,
            timing_failures - initial_failures
        );
        Ok(())
    };
    for case in cases {
        run_case(session, case)?;
    }
    session.focus("p2")?;
    session.eon(&["pane", "move", "right", "--json"])?;
    session.until(15, "new column layout was not presented", |s| {
        Ok(s.targets.contains_key("column-0").then_some(()))
    })?;
    session.focus("p2")?;
    // Both expanded terminals are already visible; focus changes the pane header.
    let rect = *session
        .targets
        .get("pane-p2")
        .ok_or("missing column header")?;
    let reference = session.reference("column-reference.ppm", rect)?;
    for stimulus in [Stimulus::Click("column-1".into()), Stimulus::Key("alt+l")] {
        let case = Case {
            name: if matches!(stimulus, Stimulus::Click(_)) {
                "column-click"
            } else {
                "column-key"
            },
            initial: "p1".into(),
            expected: "pane=p2".into(),
            stimulus,
            oracle: Oracle::Region {
                rect,
                pixels: reference.clone(),
            },
        };
        run_case(session, case)?;
    }
    if timing_failures != 0 {
        return Err(format!(
            "{timing_failures} late or inconclusive timing samples; see result.json"
        ));
    }
    if options.topology_screen {
        screen(
            session,
            options,
            topology_attempts,
            [p1, p2, p3, popup],
            &popup_id,
        )?;
    }
    Ok(())
}

const TOPOLOGIES: [&str; 5] = [
    "one_unfocused_column",
    "two_unfocused_columns",
    "hidden_tab_collapsed_control",
    "zoom_hidden_columns",
    "popup_covered",
];
const BUSY_LINE: &[u8; 32] = b"0123456789abcdef0123456789abcd\r\n";
const BUSY_BYTES: usize = 64 * 1024;
const BUSY_SEQUENCES: u64 = 240;
const BUSY_MARKER: u32 = 60_000;

fn writer_record(events: &[Event], pane: &str, pid: u32) -> Value {
    let completed = events
        .iter()
        .filter(|e| e.owner == "fixture" && e.pid == pid && e.stage == "busy_dsr");
    let started = |e: &Event| e.owner == "fixture" && e.pid == pid && e.stage == "busy_start";
    let requested = u64::from(events.iter().any(started)) * BUSY_SEQUENCES;
    let replies = completed.clone().map(|e| e.detail.parse::<u64>().ok());
    let complete = requested != 0 && replies.eq((1..=requested).map(Some));
    let completed_dsr = Value::Array(completed.map(event_value).collect());
    object([
        ("pane", pane.into()),
        ("pid", u64::from(pid).into()),
        ("requested_bytes", (BUSY_BYTES as u64 * requested).into()),
        ("requested_sequences", requested.into()),
        ("completed_dsr", completed_dsr),
        ("complete", complete.into()),
    ])
}

/// Whether the writer behind `host` worked through the response: the host read its output between
/// the key and the first frame that shows the answer, and its last batch ended after the bound.
fn writer_busy(events: &[Event], pids: [u32; 3], sent: u64, bound: Duration) -> bool {
    let first = |pid, stage, after| {
        let found = |e: &&Event| e.pid == pid && e.stage == stage && e.at > after;
        events.iter().filter(found).map(|e| e.at).min()
    };
    let [target, writer, host] = pids;
    let input = first(target, "fixture_input", sent).unwrap_or(u64::MAX);
    let mut frames = events.iter().filter(|e| e.stage == "present_revision");
    let old = frames.clone().rfind(|e| e.at <= input);
    let shown = frames.find(|e| e.at > input && old.is_some_and(|old| e.detail != old.detail));
    first(host, "pty_read", sent).is_some_and(|read| shown.is_some_and(|frame| read < frame.at))
        && first(writer, "busy_dsr", sent + bound.as_nanos() as u64).is_some()
}

fn screen_result(attempts: &[Value]) -> Value {
    let selected = attempts.len() == TOPOLOGIES.len()
        && attempts.iter().zip(TOPOLOGIES).all(|(a, name)| {
            field(a, "topology").ok() == Some(name) && field(a, "status").ok() == Some("on-time")
        });
    let selected_topology = selected.then_some(TOPOLOGIES[1]);
    let rationale = selected_topology.map_or("inconclusive: not all five on time; no sidebar", |_| {
        "fixed in advance, not measured as best: two visible writers, hidden controls; no sidebar"
    });
    object([
        ("attempts", Value::Array(attempts.to_vec())),
        ("selected_topology", selected_topology.into()),
        ("rationale", rationale.into()),
    ])
}

fn verify_screen_layout(layout: &Value, expected: &[&str]) -> Result {
    let tab = active_tab(layout)?;
    let expanded: Vec<_> = tab
        .get("panes")
        .and_then(Value::as_array)
        .ok_or("missing screen panes")?
        .iter()
        .filter(|p| p.get("expanded").and_then(Value::as_bool) == Some(true))
        .filter_map(|p| field(p, "id").ok())
        .collect();
    if field(tab, "selected_pane")? != "p1"
        || expanded.len() != expected.len()
        || !expected.iter().all(|p| expanded.contains(p))
    {
        return Err("wrong writer topology".into());
    }
    Ok(())
}

fn toggle_zoom(session: &mut Session, change: std::cmp::Ordering) -> Result {
    let width = terminal_rect(session)?.w;
    session.key("alt+shift+z")?;
    session.until(15, "zoom did not resize the selected pane", |s| {
        Ok((terminal_rect(s)?.w.cmp(&width) == change).then_some(()))
    })
}

fn screen(
    session: &mut Session,
    options: &Options,
    attempts: &mut Vec<Value>,
    [p1, p2, p3, popup]: [u32; 4],
    popup_id: &str,
) -> Result {
    let created = session.eon(&["pane", "create", "--json"])?;
    let extra = field(created.get("created").ok_or("no created pane")?, "pane")?;
    let p4 = terminal_pid(session, Some(extra))?;
    distinct_barcodes([p1, p2, p3, popup, p4])?;
    session.focus("p2")?;
    let mut timing_failures = 0;
    for (ordinal, name) in TOPOLOGIES.into_iter().enumerate() {
        let writers: &[(&str, u32)] = match ordinal {
            0 => &[("p2", p2)],
            2 => &[("p2", p2), ("p3", p3)],
            _ => &[("p2", p2), (extra, p4)],
        };
        let first = session.events.len();
        let mut samples = Vec::new();
        let mut layout = Value::Null;
        let mut artifacts = ["setup", "0-before", "0-after"]
            .map(|suffix| format!("{name}-{suffix}.ppm"))
            .to_vec();
        let marker = BUSY_MARKER + ordinal as u32;
        let result = (|| -> Result<Verdict> {
            let moves: &[(&str, &str)] = match ordinal {
                1 => &[(extra, "right")],
                2 => &[("p2", "left")],
                3 => &[("p2", "right"), ("p2", "right")],
                _ => &[],
            };
            for &(pane, direction) in moves {
                session.focus(pane)?;
                session.eon(&["pane", "move", direction, "--json"])?;
            }
            session.focus("p1")?;
            if ordinal == 3 {
                toggle_zoom(session, std::cmp::Ordering::Greater)?;
            }
            let (target, expected) = if ordinal == 4 {
                session.key("alt+shift+j")?;
                session.wait(0, "popup=+")?;
                (popup, format!("popup={popup_id}"))
            } else {
                (p1, "pane=p1".to_owned())
            };
            layout = session.eon(&["session", "--json"])?;
            let expected_panes: &[&str] = match ordinal {
                0 => &["p1", "p2"],
                2 => &["p1", extra],
                _ => &["p1", "p2", extra],
            };
            verify_screen_layout(&layout, expected_panes)?;
            session.capture(&format!("{name}-setup.ppm"), None)?;
            for &(_, pid) in writers {
                if session.fixture_command(pid, &format!("b{ordinal}"))? != "busy" {
                    return Err("writer did not start".into());
                }
            }
            let verdict =
                route_after_switch(session, options, name, &expected, target, 0, &mut samples)?;
            let sent: u64 = field(&samples[0], "sent_ns")?.parse().map_err(failure)?;
            for &(pane, pid) in writers {
                session.until(20, &format!("{pane}: writer incomplete"), |session| {
                    if crate::sys::signal::received().is_some() {
                        return Err("screen cancelled".into());
                    }
                    let report = writer_record(&session.events[first..], pane, pid);
                    Ok((report.get("complete") == Some(&true.into())).then_some(()))
                })?;
                // The host is the writer's nearest ancestor that reads a PTY.
                let events = &session.events;
                let reads = |pid| events.iter().any(|e| e.pid == pid && e.stage == "pty_read");
                let mut host = pid;
                while !reads(host) {
                    host = process_state(host).ok_or("writer has no host")?.parent;
                }
                if !writer_busy(&events[first..], [target, pid, host], sent, options.bound) {
                    return Err(format!("{pane}: writer not busy during the response"));
                }
            }
            if ordinal == 4 {
                session.key("alt+shift+j")?;
                session.wait(0, "popup=-")?;
            }
            if ordinal == 3 {
                toggle_zoom(session, std::cmp::Ordering::Less)?;
            }
            for (pane, pid, count) in writers
                .iter()
                .map(|&(pane, pid)| (pane, pid, marker))
                .chain([("p1", p1, latest_count(session, p1))])
            {
                session.focus(pane)?;
                let file = format!("{name}-{pane}-reveal.ppm");
                artifacts.push(file.clone());
                session.until(10, &format!("{pane} final state not revealed"), |session| {
                    let picture = session.capture(&file, None)?.0;
                    let actual = picture
                        .barcode(terminal_rect(session)?, session.grid.ok_or("missing grid")?);
                    Ok((actual == Some(barcode(pid, count))).then_some(()))
                })?;
            }
            session.key("Escape")?;
            let count = latest_count(session, target);
            if !receipts_match(&session.events[first..], target, count, 1) {
                return Err("unexpected fixture receipt".into());
            }
            // A slow response is an observation: keep it and screen the next topology.
            count_verdict(verdict, &mut timing_failures, name, 0)?;
            Ok(verdict)
        })();
        let result = result.and_then(|verdict| session.pump().map(|()| verdict));
        let status = result.as_ref().map_or("fail", |verdict| verdict.name());
        let writers = writers
            .iter()
            .map(|&(pane, pid)| writer_record(&session.events[first..], pane, pid))
            .collect();
        artifacts.retain(|file| session.launch.out.join(file).is_file());
        let artifacts = Value::Array(artifacts.into_iter().map(Value::from).collect());
        attempts.push(object([
            ("topology", name.into()),
            ("artifacts", artifacts),
            ("layout", layout),
            ("response", Value::Array(samples)),
            ("marker", u64::from(marker).into()),
            ("writers", Value::Array(writers)),
            ("status", status.into()),
            ("error", result.as_ref().err().map(String::as_str).into()),
        ]));
        result?;
    }
    if timing_failures != 0 {
        return Err(format!("{timing_failures} late or inconclusive topologies"));
    }
    Ok(())
}

fn terminal_rect(session: &Session) -> Result<Rect> {
    session
        .targets
        .get("terminal")
        .copied()
        .ok_or("missing terminal viewport".into())
}

/// SIGINT and SIGTERM cancel a response run, which then cleans up and fails;
/// the previous actions return when it ends.
#[cfg(target_os = "linux")]
fn catch_interrupts() -> Result<crate::sys::signal::Caught> {
    use crate::sys::signal::{Reset, Signal, catch};
    catch(&[Signal::INT, Signal::TERM], Reset::Never)
        .map_err(|_| "cannot install response cleanup handlers".into())
}

fn summary_value(summary: Option<Summary>) -> Value {
    summary
        .map(|s| {
            object([
                ("count", (s.n as u64).into()),
                ("median", s.median.into()),
                ("p95", s.p95.into()),
                ("min", s.min.into()),
                ("max", s.max.into()),
            ])
        })
        .into()
}

pub fn run(options: &Options) -> Result {
    if !cfg!(target_os = "linux") {
        return Err("response currently requires Linux/Wayland".into());
    }
    #[cfg(target_os = "linux")]
    let _interrupts = catch_interrupts()?;
    let eon = crate::launcher::candidate(&options.eon)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&options.out)
        .map_err(failure)?;
    let started = utc_timestamp(SystemTime::now());
    let load = environment::load()?;
    let mut samples = Vec::new();
    let mut events = Vec::new();
    let mut pressure_cases = Vec::new();
    let mut topology_attempts = Vec::new();
    let mut private_survivors = None;
    let outcome = (|| {
        let mut session = start(options)?;
        let outcome = cases(&mut session, options, &mut samples, &mut topology_attempts);
        let teardown = (|| -> Result {
            // Explicitly stop only the private root. The Child/PID cleanup guard handles failure.
            // Teardown must still run after cancellation or the measurement deadline.
            let fixtures_finished = session.finish_fixtures();
            let telemetry = session.pressure.finish();
            pressure_cases = std::mem::take(&mut session.pressure.cases);
            let stopped = session.launch.stop_eon();
            let first_cleaned = session.launch.processes.cleanup();
            let collected = session.collector.finish(COLLECTOR_STOP);
            let pumped = session.pump();
            let cleaned = session.launch.processes.cleanup() && first_cleaned;
            private_survivors = Some(session.launch.processes.survivors() as u64);
            if !cleaned {
                return Err(
                    "private process cleanup did not finish; runtime roots retained".into(),
                );
            }
            pumped?;
            events = session.events.clone();
            collected?;
            trace_complete(&events)?;
            fixtures_finished?;
            stopped?;
            telemetry?;
            Ok(())
        })();
        match (outcome, teardown) {
            (Err(measurement), Err(teardown)) => Err(format!("{measurement}; {teardown}")),
            (Err(error), _) | (_, Err(error)) => Err(error),
            _ => Ok(()),
        }
    })();
    let build = environment::build()?;
    let summary = Summary::of(
        &samples
            .iter()
            .filter_map(|sample| {
                sample
                    .get("visible_upper_ns")
                    .and_then(Value::as_u64)
                    .map(|ns| ns as f64 / 1_000_000.0)
            })
            .collect::<Vec<_>>(),
    );
    let mut grouped = BTreeMap::<&str, Vec<&Value>>::new();
    for sample in &samples {
        grouped
            .entry(field(sample, "case")?)
            .or_default()
            .push(sample);
    }
    let cells = grouped
        .into_iter()
        .map(|(case, samples)| {
            let values = samples
                .iter()
                .filter_map(|sample| {
                    sample
                        .get("visible_upper_ns")
                        .and_then(Value::as_u64)
                        .map(|n| n as f64 / 1_000_000.0)
                })
                .collect::<Vec<_>>();
            let stats = summary_value(Summary::of(&values));
            let counts = [
                "on-time",
                "late",
                "inconclusive",
                "rejected",
                "fixture-dropped",
                "missing-response",
                "unobserved-ingress",
                "harness-error",
                "captured",
            ]
            .into_iter()
            .map(|status| {
                (
                    status,
                    (samples
                        .iter()
                        .filter(|sample| {
                            sample.get("status").and_then(Value::as_str) == Some(status)
                        })
                        .count() as u64)
                        .into(),
                )
            });
            object([
                ("case", case.into()),
                ("attempted", (samples.len() as u64).into()),
                ("outcomes", object(counts)),
                ("visible_upper_ms", stats),
            ])
        })
        .collect();
    let topology_screen = options
        .topology_screen
        .then(|| screen_result(&topology_attempts));
    let result = object([
        ("schema", 2u64.into()),
        ("tool", "eon-bench-response".into()),
        ("tool_version", env!("CARGO_PKG_VERSION").into()),
        (
            "suite",
            if options.pressure.profile == pressure::Profile::None {
                "idle-response"
            } else {
                "pressure-response"
            }
            .into(),
        ),
        ("started_at", started.into()),
        ("finished_at", utc_timestamp(SystemTime::now()).into()),
        (
            "settings",
            object([
                ("samples_per_case", (options.samples as u64).into()),
                ("bound_ms", (options.bound.as_millis() as u64).into()),
                ("sensitivity", options.sensitivity.as_str().into()),
                ("compositor_renderer", "headless-pixman".into()),
                ("warm_capture", "response region only".into()),
                ("pressure", options.pressure.value()),
            ]),
        ),
        (
            "environment",
            object([
                ("kernel", environment::kernel().into()),
                ("os", environment::os().into()),
                ("cpu", environment::cpu_model().into()),
                ("cpus_online", environment::cpus_online().into()),
                ("load_start", load.into()),
                ("load_end", environment::load()?.into()),
                (
                    "gpu_adapters",
                    Value::Array(
                        events
                            .iter()
                            .filter(|e| e.owner == "venus" && e.stage == "gpu")
                            .map(|e| {
                                object([
                                    ("pid", u64::from(e.pid).into()),
                                    ("software", e.detail.starts_with("software=true ").into()),
                                    (
                                        "adapter",
                                        e.detail
                                            .split_once(' ')
                                            .map(|(_, info)| info)
                                            .unwrap_or(&e.detail)
                                            .into(),
                                    ),
                                ])
                            })
                            .collect(),
                    ),
                ),
            ]),
        ),
        (
            "build",
            object([
                ("bench", build.path.into()),
                ("bench_sha256", build.sha256.into()),
                ("bench_profile", build.profile.into()),
                (
                    "bench_source",
                    build
                        .source
                        .map(|source| {
                            object([
                                ("commit", source.commit.into()),
                                ("dirty", source.dirty.into()),
                                ("from", source.from.into()),
                            ])
                        })
                        .into(),
                ),
                ("eon", eon.display().to_string().into()),
                ("eon_sha256", sha256::file_hex(&eon)?.into()),
            ]),
        ),
        (
            "result",
            if outcome.is_ok() { "pass" } else { "fail" }.into(),
        ),
        ("error", outcome.as_ref().err().map(String::as_str).into()),
        ("cells", Value::Array(cells)),
        ("pressure_cases", Value::Array(pressure_cases)),
        ("samples", Value::Array(samples)),
        ("topology_screen", topology_screen.into()),
        ("private_survivors", private_survivors.into()),
        ("trace_records", (events.len() as u64).into()),
        (
            "tools",
            Value::Array(
                [
                    "sway",
                    "swaymsg",
                    "wdotool",
                    "grim",
                    "dbus-daemon",
                    "timeout",
                ]
                .into_iter()
                .map(|name| {
                    let path = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                        .map(|directory| directory.join(name))
                        .find(|path| path.is_file())
                        .and_then(|path| fs::canonicalize(path).ok());
                    object([
                        ("name", name.into()),
                        (
                            "path",
                            path.as_ref().map(|path| path.display().to_string()).into(),
                        ),
                        (
                            "sha256",
                            path.as_ref()
                                .and_then(|path| sha256::file(path).ok())
                                .into(),
                        ),
                    ])
                })
                .collect(),
            ),
        ),
        ("visible_upper_ms", summary_value(summary)),
    ]);
    fs::write(options.out.join("result.json"), result.to_pretty()).map_err(failure)?;
    outcome
}

/// The private fixture: deterministic text plus an independently decoded visible counter.
pub fn fixture(arguments: &[String]) -> Result {
    let [collector, directory, fault, delay] = arguments else {
        return Err("fixture needs collector, control directory, fault and delay".into());
    };
    let input = File::from(
        std::io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(failure)?,
    );
    let _raw = crate::writer::RawInput::enter(&input).map_err(failure)?;
    let socket = UnixDatagram::unbound().map_err(failure)?;
    socket.connect(collector).map_err(failure)?;
    let blocking = std::env::var_os("EON_BENCH_TRACE_BLOCKING").is_some();
    socket.set_nonblocking(!blocking).map_err(failure)?;
    let control = UnixDatagram::bind(Path::new(directory).join(format!("f{}", std::process::id())))
        .map_err(failure)?;
    control
        .set_write_timeout(Some(Duration::from_millis(100)))
        .map_err(failure)?;
    let mut sequence = 0;
    let mut lost = 0;
    let mut trace = |stage: &str, detail: &str| {
        let packet = format!(
            "fixture\t{}\t{sequence}\t{}\t{lost}\t{stage}\t{detail}",
            std::process::id(),
            monotonic_ns()
        );
        sequence += 1;
        if socket.send(packet.as_bytes()).is_err() {
            lost += 1;
        }
        (sequence, lost)
    };
    trace("start", &std::env::var("EON_TERMINAL").map_err(failure)?);
    let delay = delay.parse::<u64>().map_err(failure)?;
    let mut armed = false;
    let mut finished = false;
    let mut output = File::from(
        std::io::stdout()
            .as_fd()
            .try_clone_to_owned()
            .map_err(failure)?,
    );
    let draw = |output: &mut File, count: u32| -> Result {
        write!(
            output,
            "\x1b[?25l\x1b[Hfixture {}\x1b[2;1Hkey: {} count: {count:05}\x1b[3;1H",
            std::process::id(),
            if count == 0 { '-' } else { 'x' }
        )
        .map_err(failure)?;
        let code = barcode(std::process::id(), count);
        for bit in (0..32).rev() {
            let c = if code & (1 << bit) == 0 { 0 } else { 255 };
            write!(output, "\x1b[48;2;{c};{c};{c}m ").map_err(failure)?;
        }
        write!(output, "\x1b[0m").map_err(failure)
    };
    draw(&mut output, 0)?;
    let mut count = 0;
    loop {
        use rustix::event::{PollFd, PollFlags, Timespec};
        let mut poll = [
            PollFd::new(&input, PollFlags::IN),
            PollFd::new(&control, PollFlags::IN),
        ];
        let second = Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };
        match rustix::event::poll(&mut poll, Some(&second)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(failure(std::io::Error::from(error))),
            Ok(_) => {}
        }
        if !poll[1].revents().is_empty() {
            let mut bytes = [0; 32];
            let (length, peer) = control.recv_from(&mut bytes).map_err(failure)?;
            let peer = peer
                .as_pathname()
                .ok_or("fixture command needs a reply path")?;
            match &bytes[..length] {
                b"arm" if !finished => {
                    armed = true;
                    control.send_to(b"armed", peer).map_err(failure)?;
                }
                [b'b', digit @ b'0'..=b'4'] if !finished => {
                    let marker = BUSY_MARKER + u32::from(*digit - b'0');
                    trace("busy_start", &marker.to_string());
                    control.send_to(b"busy", peer).map_err(failure)?;
                    let payload = BUSY_LINE.repeat(BUSY_BYTES / BUSY_LINE.len());
                    for n in 1..=BUSY_SEQUENCES {
                        output.write_all(&payload).map_err(failure)?;
                        if n == BUSY_SEQUENCES {
                            output.write_all(b"\x1b[2J").map_err(failure)?;
                            draw(&mut output, marker)?;
                        }
                        output
                            .write_all(crate::writer::STATUS_QUERY)
                            .map_err(failure)?;
                        crate::writer::wait_for_reply(&mut &input, Duration::from_secs(3), true)?;
                        trace("busy_dsr", &n.to_string());
                    }
                    continue;
                }
                b"finish" if !finished => {
                    let (next, lost) = trace("end", "");
                    control
                        .send_to(
                            format!("{} {next} {lost}", std::process::id()).as_bytes(),
                            peer,
                        )
                        .map_err(failure)?;
                    // Keep the PTY alive until product Stop; finishing one must not close a tab's peers.
                    finished = true;
                }
                _ => return Err("invalid fixture command".into()),
            }
        }
        if !poll[0].revents().is_empty() {
            let mut bytes = [0; 64];
            let length = (&input).read(&mut bytes).map_err(failure)?;
            if length == 0 {
                return if finished {
                    Ok(())
                } else {
                    Err("fixture EOF before finish handshake".into())
                };
            }
            if finished {
                continue;
            }
            for &byte in &bytes[..length] {
                if byte != b'x' {
                    continue;
                }
                count += 1;
                trace("fixture_input", &count.to_string());
                let faulty = std::mem::take(&mut armed);
                if faulty && fault == "drop" {
                    trace("fixture_drop", &count.to_string());
                    continue;
                }
                if faulty && fault == "missing" {
                    continue;
                }
                if faulty && fault == "delay" {
                    thread::sleep(Duration::from_millis(delay));
                }
                draw(&mut output, count)?;
                trace("fixture_output", &count.to_string());
            }
        }
    }
}

use std::os::fd::AsFd;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn busy_writer_requires_a_start_and_every_dsr_in_order() {
        let event = |stage: &str, detail: u64| {
            Event::parse(&format!("fixture\t42\t1\t100\t0\t{stage}\t{detail}")).unwrap()
        };
        let mut events = vec![event("busy_start", 1)];
        events.extend((1..=BUSY_SEQUENCES).map(|n| event("busy_dsr", n)));
        let get = |events: &[Event], pid, key| {
            let record = writer_record(events, "p2", pid);
            record.get(key).cloned().unwrap()
        };
        let requested = |events: &[Event], pid| get(events, pid, "requested_sequences").as_u64();
        assert_eq!(requested(&events, 42), Some(BUSY_SEQUENCES));
        assert_eq!(requested(&events[1..], 42), Some(0));
        assert_eq!(requested(&events, 43), Some(0));
        let complete = |events: &[Event], pid| get(events, pid, "complete").as_bool();
        assert_eq!(complete(&events, 42), Some(true));
        assert_eq!(complete(&events[..events.len() - 1], 42), Some(false));
        assert_eq!(complete(&events, 43), Some(false));
        assert_eq!(complete(&events[1..], 42), Some(false));
        assert_eq!(get(&events, 42, "requested_bytes"), 15_728_640u64.into());
        events[1].detail = "2".into();
        assert_eq!(complete(&events, 42), Some(false));
    }

    #[test]
    fn writer_must_write_before_the_answering_frame_and_end_after_the_bound() {
        // A recorded run whose writer 47 on host 44 paused at the key, in ms with the key at 100.
        let recorded = "orbit 44 0 62 0 pty_read 2066,fixture 47 0 63 0 busy_dsr 1,venus 9 0 87 0 present_revision 165 Some(29),fixture 37 0 125 0 fixture_input 10,orbit 34 0 126 0 pty_read 241,venus 9 0 137 0 present_revision 165 Some(29),venus 9 0 157 0 present_revision 166 Some(31),orbit 44 0 163 0 pty_read 2145,fixture 47 0 1327 0 busy_dsr 12";
        let event = |row: &str| Event::parse(&row.replace(' ', "\t")).unwrap();
        let busy = |rows: &str| {
            let events: Vec<_> = rows.split(',').map(event).collect();
            writer_busy(&events, [37, 47, 44], 100, Duration::from_nanos(250))
        };
        assert!(!busy(recorded));
        let working = recorded.replace("44 0 163", "44 0 140");
        assert!(busy(&working));
        assert!(!busy(&working.replace("47 0 1327", "47 0 350")));
        assert!(!busy(&working.replace("9 0 157", "9 0 139")));
    }

    #[test]
    fn screen_layout_needs_p1_selected_and_the_exact_expanded_panes() {
        let layout_json = r#"{"active_tab":"t1","tabs":[{"id":"t1","selected_pane":"p1","panes":[{"id":"p1","expanded":true},{"id":"p2","expanded":false}]}]}"#;
        let layout = Value::parse(layout_json).unwrap();
        assert!(verify_screen_layout(&layout, &["p1"]).is_ok());
        assert!(verify_screen_layout(&layout, &["p1", "p2"]).is_err());
        assert!(verify_screen_layout(&layout, &[]).is_err());
        let wrong = layout_json.replace(r#""selected_pane":"p1""#, r#""selected_pane":"p2""#);
        let wrong = Value::parse(&wrong).unwrap();
        assert!(verify_screen_layout(&wrong, &["p1"]).is_err());
    }

    #[test]
    fn topology_selection_needs_every_named_attempt_in_order_and_on_time() {
        let attempts = |late: usize| {
            let status = |n: usize| if n == late { "late" } else { "on-time" };
            let attempt = |(n, name): (usize, &&str)| {
                object([("topology", (*name).into()), ("status", status(n).into())])
            };
            TOPOLOGIES.iter().enumerate().map(attempt).collect()
        };
        let selected = |attempts: &[Value]| {
            let result = screen_result(attempts);
            let selected = result.get("selected_topology").cloned().unwrap();
            let rationale = field(&result, "rationale").unwrap();
            assert_eq!(rationale.contains("inconclusive"), selected == Value::Null);
            assert_ne!(rationale.contains("not measured"), selected == Value::Null);
            selected
        };
        let mut passed: Vec<_> = attempts(TOPOLOGIES.len());
        assert_eq!(selected(&passed), "two_unfocused_columns".into());
        assert_eq!(selected(&passed[..2]), Value::Null);
        assert_eq!(selected(&attempts(3)), Value::Null);
        passed.swap(0, 1);
        assert_eq!(selected(&passed), Value::Null);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn collector_finish_fails_while_an_unread_full_pipe_stalls_its_log() {
        let (_reader, log) = std::io::pipe().unwrap();
        rustix::io::ioctl_fionbio(&log, true).unwrap();
        while rustix::io::write(&log, &[0]).is_ok() {}
        rustix::io::ioctl_fionbio(&log, false).unwrap();
        let (socket, sender) = UnixDatagram::pair().unwrap();
        sender.send(b"venus\t1\t0\t1\t0\tstart\t").unwrap();
        let mut collector = Collector::start(socket, log).unwrap();
        assert!(collector.finish(Duration::from_millis(50)).is_err());
    }
    #[test]
    fn classification_keeps_late_missing_and_uncertain_separate() {
        assert_eq!(classify(20, Some(40), 50, false), Verdict::OnTime);
        assert_eq!(classify(60, Some(80), 50, false), Verdict::Late);
        assert_eq!(classify(40, Some(80), 50, false), Verdict::Inconclusive);
        assert_eq!(classify(60, None, 50, true), Verdict::Rejected);
        assert_eq!(classify(60, None, 50, false), Verdict::Missing);
        assert_eq!(classify(60, Some(80), 50, true), Verdict::Late);
    }
    #[test]
    fn complete_trace_needs_all_owners_no_gaps_and_an_end() {
        let mut events = Vec::new();
        for (pid, owner) in ["venus", "runtime", "orbit", "fixture"].iter().enumerate() {
            for (seq, stage) in ["start", "end"].iter().enumerate() {
                events.push(
                    Event::parse(&format!("{owner}\t{pid}\t{seq}\t100\t0\t{stage}\t")).unwrap(),
                );
            }
        }
        assert!(trace_complete(&events).is_ok());
        let mut missing = events.clone();
        missing.remove(1);
        assert!(trace_complete(&missing).is_err());
        let fixture_pid = events.iter().find(|e| e.owner == "fixture").unwrap().pid;
        assert!(fixture_accounted(&events, fixture_pid, 2, 0));
        let mut last_lost = events.clone();
        last_lost.retain(|e| !(e.pid == fixture_pid && e.stage == "end"));
        assert!(trace_complete(&last_lost).is_err());
        assert!(!fixture_accounted(&last_lost, fixture_pid, 2, 0));
        assert!(!fixture_accounted(&events, fixture_pid, 3, 0));
        assert!(!fixture_accounted(&events, fixture_pid, 2, 1));
        let mut gap = events.clone();
        gap[1].seq = 2;
        assert!(trace_complete(&gap).is_err());
        let mut loss = events.clone();
        loss[1].lost = 1;
        assert!(trace_complete(&loss).is_err());
        events.reverse();
        assert!(trace_complete(&events).is_ok());
        let runtime = events
            .iter_mut()
            .find(|event| event.owner == "runtime" && event.stage == "end")
            .unwrap();
        runtime.stage = "exec".into();
        let pid = runtime.pid;
        events.push(Event::parse(&format!("runtime\t{pid}\t0\t200\t0\tstart\t")).unwrap());
        events.push(Event::parse(&format!("runtime\t{pid}\t1\t201\t0\tend\t")).unwrap());
        assert!(trace_complete(&events).is_ok());
        events.retain(|event| event.stage != "exec");
        assert!(trace_complete(&events).is_err());
    }
    #[test]
    fn each_modal_stimulus_needs_its_own_consumption_and_routes_reject_other_receipts() {
        let event = |seq, stage, detail| {
            Event::parse(&format!("venus\t1\t{seq}\t100\t0\t{stage}\t{detail}")).unwrap()
        };
        let events = vec![
            event(0, "input", "key Pressed"),
            event(1, "input_end", ""),
            event(2, "input", "pointer Pressed"),
            event(3, "input_consumed", "dialog-pointer"),
            event(4, "input_end", ""),
        ];
        let key = primary_inputs(&events, "key Pressed");
        let pointer = primary_inputs(&events, "pointer Pressed");
        assert!(!input_has_stage(&events, key[0], "input_consumed", None));
        assert!(input_has_stage(&events, pointer[0], "input_consumed", None));
        let mut no_key = events.clone();
        no_key.remove(0);
        assert!(primary_inputs(&no_key, "key Pressed").is_empty());
        let mut released = events.clone();
        released.extend([
            event(5, "input", "pointer Released"),
            event(6, "input_rejected", "geometry"),
            event(7, "input_end", ""),
        ]);
        assert!(!input_has_stage(
            &released,
            pointer[0],
            "input_rejected",
            None
        ));
        let mut receipts = vec![Event::parse("fixture\t2\t1\t100\t0\tfixture_input\t7").unwrap()];
        assert!(receipts_match(&receipts, 2, 7, 1));
        assert!(!receipts_match(&receipts, 3, 7, 1));
        receipts.push(Event::parse("fixture\t3\t1\t101\t0\tfixture_input\t1").unwrap());
        assert!(!receipts_match(&receipts, 2, 7, 1));
        assert_ne!(Verdict::FixtureDropped.name(), Verdict::Missing.name());
    }
    #[test]
    fn visible_barcode_and_regions_detect_the_wrong_identity_counter_and_crop() {
        for count in [7, 60_000] {
            let mut picture = Picture {
                width: 32,
                height: 3,
                pixels: vec![0; 32 * 3 * 3],
            };
            let code = barcode(123, count);
            for bit in 0..32 {
                if code & (1 << (31 - bit)) != 0 {
                    picture.pixels[(64 + bit) * 3..(65 + bit) * 3].fill(255);
                }
            }
            let rect = Rect {
                x: 0,
                y: 0,
                w: 32,
                h: 3,
            };
            assert_eq!(picture.barcode(rect, [1.0, 1.0, 0.0]), Some(code));
            assert_ne!(
                picture.barcode(rect, [1.0, 1.0, 0.0]),
                Some(barcode(124, count))
            );
            assert_ne!(
                picture.barcode(rect, [1.0, 1.0, 0.0]),
                Some(barcode(123, count + 1))
            );
            let mut canvas = Picture {
                width: 40,
                height: 10,
                pixels: vec![0; 40 * 10 * 3],
            };
            for y in 0..3 {
                for x in 0..32 {
                    let at = ((y + 4) * 40 + x + 3) * 3;
                    canvas.pixels[at..at + 3].copy_from_slice(picture.pixel(x, y).unwrap());
                }
            }
            let crop = Picture {
                width: 32,
                height: 3,
                pixels: canvas.crop(Rect { x: 3, y: 4, ..rect }).unwrap(),
            };
            assert_eq!(crop.barcode(rect, [1.0, 1.0, 0.0]), Some(code));
            assert!(
                picture
                    .crop(Rect {
                        x: 31,
                        y: 0,
                        w: 2,
                        h: 1
                    })
                    .is_err()
            );
        }
    }
}
