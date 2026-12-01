//! AppKit event-path proof driver (`harness = false`, eon-33cww.4.2).
//! Parent supervisor owns isolation, Orbit, trace socket, deadline, and PID-pinned teardown
//! (surviving `rune::fast_exit`); child worker hosts Venus or Rune on AppKit's main thread.

#[path = "support/app_bundle.rs"]
mod app_bundle;
#[path = "support/child.rs"]
mod child;
#[path = "appkit_event_driver/judge.rs"]
mod judge;

use judge::*;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::sockopt::set_socket_recv_buffer_size,
    termios::{OptionalActions, tcgetattr, tcgetwinsize, tcsetattr},
};
use serde_json::Value;
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixDatagram, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const WORKER_FLAGS: [&str; 2] = ["--cursor-effect-v1", "none"];
const HOLD_KEY: (&str, u8) = ("18", b'1');

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn sec(n: u64) -> Duration {
    Duration::from_secs(n)
}
fn err<E: std::fmt::Display>(ctx: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{ctx}: {e}")
}

struct CellGuard {
    run_dir: PathBuf,
    children: Vec<Child>,
}

impl Drop for CellGuard {
    fn drop(&mut self) {
        let _ = fs::write(self.run_dir.join("finish"), "");
        self.children.iter_mut().rev().for_each(child::reap);
        let _ = fs::remove_dir_all(&self.run_dir);
    }
}

struct TraceCollector {
    stop: Arc<AtomicBool>,
    lines: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TraceCollector {
    fn bind(path: &Path, ack_sock: Option<PathBuf>) -> Result<Self, String> {
        let sock = UnixDatagram::bind(path).map_err(err("bind trace"))?;
        set_socket_recv_buffer_size(&sock, 256 * 1024).map_err(err("trace rcvbuf"))?;
        let to = Some(ms(50));
        sock.set_read_timeout(to).map_err(err("trace rto"))?;
        sock.set_write_timeout(to).map_err(err("trace wto"))?;
        let (stop, lines): (Arc<AtomicBool>, Arc<Mutex<Vec<String>>>) = Default::default();
        let (s2, l2) = (stop.clone(), lines.clone());
        let handle = thread::spawn(move || {
            let (mut buf, mut storm, mut kind, mut idx) = ([0u8; 4096], false, None::<char>, 0u64);
            let done = || s2.load(Ordering::Relaxed);
            while let Ok(n) = sock
                .recv(&mut buf)
                .or_else(|e| (!done()).then_some(0).ok_or(e))
            {
                if n == 0 {
                    continue;
                }
                let line = String::from_utf8_lossy(&buf[..n]).into_owned();
                if let Some(ack) = &ack_sock {
                    let mut p = line.splitn(7, '\t');
                    match (p.nth(5), p.next()) {
                        (Some("driver_open"), Some("storm")) => {
                            (storm, kind, idx) = (true, None, 0)
                        }
                        (Some("driver_close"), Some("storm")) => (storm, kind) = (false, None),
                        (Some("input"), Some("modifier Pressed")) if storm => kind = Some('P'),
                        (Some("input"), Some("modifier Released")) if storm => kind = Some('R'),
                        (Some("input_end"), _) if storm => {
                            if let Some(k) = kind.take() {
                                let _ = sock.send_to(format!("{idx}:{k}").as_bytes(), ack);
                                idx += 1;
                            }
                        }
                        _ => {}
                    }
                }
                l2.lock().unwrap().push(line);
            }
        });
        Ok(Self {
            stop,
            lines,
            handle: Some(handle),
        })
    }

    fn finish(self) -> Vec<String> {
        let lines = self.lines.clone();
        drop(self);
        std::mem::take(&mut *lines.lock().unwrap())
    }
}

impl Drop for TraceCollector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--list") {
        return ExitCode::SUCCESS;
    }
    let rc = |r: Result<bool, String>, p: &str| match r.inspect_err(|e| eprintln!("{p}: {e}")) {
        Ok(true) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    };
    if args.first().map(String::as_str) == Some("--pty-payload") {
        return rc(pty_payload(&args[1..]).map(|()| true), "pty-payload");
    }
    if env::var_os("EON_APPKIT_DRIVER_WORKER").is_some() {
        #[cfg(target_os = "macos")]
        return appkit::run_worker();
        #[cfg(not(target_os = "macos"))]
        return ExitCode::FAILURE;
    }
    let env_out = || {
        env::var("EON_APPKIT_PROOF_OUT")
            .ok()
            .filter(|s| !s.is_empty())
    };
    let Some(out) = driver_flag(&args, "--out").or_else(env_out) else {
        if has_driver_flag(&args) {
            eprintln!("appkit-event-driver: --out DIR or EON_APPKIT_PROOF_OUT is required");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    };
    rc(run_parent(&args, Path::new(&out)), "appkit-event-driver")
}

fn run_parent(args: &[String], out: &Path) -> Result<bool, String> {
    if !cfg!(target_os = "macos") {
        return Err("AppKit event driver requires macOS".into());
    }
    let host = driver_flag(args, "--host").unwrap_or_else(|| "venus".into());
    let orbit = driver_flag(args, "--orbit").ok_or("--orbit PATH is required")?;
    let mac_proof = driver_flag(args, "--mac-proof").ok_or("--mac-proof PATH is required")?;
    let secs: u64 = driver_flag(args, "--deadline")
        .unwrap_or_else(|| "180".into())
        .parse()
        .map_err(err("--deadline"))?;
    if !(30..=600).contains(&secs) {
        return Err("--deadline must be 30..=600".into());
    }
    let only = driver_flag(args, "--only");
    let fixtures: Vec<&str> = match only.as_deref() {
        Some(l) => l.split(',').filter(|s| !s.is_empty()).collect(),
        None => FIXTURES.iter().map(|(f, _)| *f).collect(),
    };
    fs::create_dir_all(out).map_err(err("mkdir"))?;
    let exe = env::current_exe().map_err(err("exe"))?;
    let (platform, mut cells, dl) = (host_platform(), Vec::new(), Duration::from_secs(secs));
    let paths = (exe.as_path(), Path::new(&orbit), Path::new(&mac_proof));
    let put = |p: PathBuf, v: &Value| {
        fs::write(p, serde_json::to_string_pretty(v).unwrap()).map_err(err("write"))
    };
    for (idx, fixture) in fixtures.into_iter().enumerate() {
        let cell_out = out.join(format!("{fixture}-{host}"));
        fs::create_dir_all(&cell_out).map_err(err("mkdir"))?;
        let (res, fails, counts) = match run_cell(paths, &host, dl, fixture, idx, &cell_out) {
            Ok((c, f)) if f.is_empty() => ("pass", f, c),
            Ok((c, f)) => ("fail", f, c),
            Err(e) => ("error", vec![e], Value::Null),
        };
        let cell = receipt_json(platform, fixture, &host, res, &fails, counts);
        put(cell_out.join("receipt.json"), &cell)?;
        cells.push(cell);
    }
    let summary = result_json(platform, &host, &WORKER_FLAGS, cells);
    put(out.join("result.json"), &summary)?;
    Ok(summary["result"] == "pass")
}

fn run_cell(
    (exe, orbit, mac_proof): (&Path, &Path, &Path),
    host: &str,
    timeout: Duration,
    fixture: &str,
    idx: usize,
    cell_out: &Path,
) -> Result<(Value, Vec<String>), String> {
    let stderr_path = cell_out.join("venus.stderr.log");
    let metrics_path = cell_out.join("metrics.json");
    for p in [&metrics_path, &cell_out.join("trace.log")] {
        if let Err(e) = fs::remove_file(p)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(format!("remove {}: {e}", p.display()));
        }
    }
    let run_dir = match env::var_os("EON_APPKIT_RUN_ROOT").filter(|s| !s.is_empty()) {
        Some(root) => PathBuf::from(root).join(idx.to_string()),
        None => PathBuf::from(format!("/tmp/ev-{}-{idx}", std::process::id())),
    };
    let _ = fs::remove_dir_all(&run_dir);
    let mut db = fs::DirBuilder::new();
    db.mode(0o700).create(&run_dir).map_err(err("tmp"))?;
    let mut guard = CellGuard {
        run_dir: run_dir.clone(),
        children: Vec::new(),
    };
    let (trace_sock, orbit_sock) = (run_dir.join("t.sock"), run_dir.join("o.sock"));
    let ack_sock = (fixture == "modifier-storm").then(|| run_dir.join("m.sock"));
    let collector = TraceCollector::bind(&trace_sock, ack_sock)?;
    let spawn = |mut c: Command, f: fs::File, tag| {
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(f));
        c.spawn().map_err(err(tag))
    };
    let start_orbit = |g: &mut CellGuard| -> Result<(), String> {
        let log = fs::File::create(cell_out.join("orbit.stderr.log")).map_err(err("orbit log"))?;
        let s = orbit_sock.to_string_lossy();
        let (e, d) = (exe.to_string_lossy(), run_dir.to_string_lossy());
        let mut cmd = Command::new(orbit);
        cmd.args(["serve", &s, "--", &e, "--pty-payload", fixture, &d]);
        let i = g.children.len();
        g.children.push(spawn(cmd, log, "orbit")?);
        let end = Instant::now() + sec(10);
        while !orbit_sock.exists() && Instant::now() < end {
            if let Ok(Some(st)) = g.children[i].try_wait() {
                return Err(format!("orbit exited {st} before publishing socket"));
            }
            thread::sleep(ms(20));
        }
        if !orbit_sock.exists() {
            return Err("orbit socket did not appear".into());
        }
        Ok(())
    };
    let mut need_orbit = fixture.starts_with("moving-caret-");
    if !need_orbit {
        start_orbit(&mut guard)?;
    }
    let stderr_file = fs::File::create(&stderr_path).map_err(err("stderr"))?;
    let worker_idx = guard.children.len();
    let id = format!("appkit-worker.{}-{idx}", std::process::id());
    let worker = app_bundle::worker(&run_dir, exe, "appkit_event_driver-worker", &id)
        .map_err(err("worker bundle"))?;
    let mut cmd = Command::new(worker);
    cmd.args(WORKER_FLAGS).arg(&orbit_sock).envs([
        ("EON_APPKIT_DRIVER_WORKER", Path::new("1")),
        ("EON_APPKIT_FIXTURE", Path::new(fixture)),
        ("EON_APPKIT_HOST", Path::new(host)),
        ("EON_APPKIT_DIR", &run_dir),
        ("EON_APPKIT_METRICS", &metrics_path),
        ("EON_APPKIT_MAC_PROOF", mac_proof),
        ("EON_BENCH_TRACE", &trace_sock),
    ]);
    guard.children.push(spawn(cmd, stderr_file, "worker")?);
    let (end, mut metrics_at) = (Instant::now() + timeout, None::<Instant>);
    let status = loop {
        if need_orbit && run_dir.join("primed").exists() {
            if let Err(e) = start_orbit(&mut guard) {
                break Err(e);
            }
            need_orbit = false;
        }
        if metrics_at.is_none() && metrics_path.exists() {
            metrics_at = Some(Instant::now());
        }
        match guard.children[worker_idx].try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) if metrics_at.is_some_and(|t| t.elapsed() >= sec(10)) => {
                break Err("worker still running 10s after metrics.json".into());
            }
            Ok(None) if Instant::now() < end => thread::sleep(ms(25)),
            _ => break Err("cell timed out".into()),
        }
    };
    drop(guard);
    let raw_trace = collector.finish();
    let res = status.and_then(|st| {
        let trace = parse_trace(&raw_trace, expected_windows(fixture));
        let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
        let raw = fs::read_to_string(&metrics_path).unwrap_or_default();
        let v: Value = serde_json::from_str(&raw)
            .map_err(|_| format!("worker exited {st} without metrics.json"))?;
        let (counts, mut failures) = evaluate(fixture, &v, &trace, &stderr);
        if !st.success() && failures.is_empty() {
            failures.push(format!("worker exited {st}"));
        }
        Ok((counts, failures))
    });
    if !matches!(&res, Ok((_, f)) if f.is_empty()) {
        let _ = fs::write(cell_out.join("trace.log"), raw_trace.join("\n"));
    }
    res
}

fn atomic_write(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("tmp");
    let _ = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
}

fn pty_payload(args: &[String]) -> Result<(), String> {
    let [fixture, dir] = args else {
        return Err("need FIXTURE DIR".into());
    };
    let dir = Path::new(dir);
    let life = match env::var_os("EON_APPKIT_RUN_ROOT").filter(|s| !s.is_empty()) {
        Some(r) => {
            let s = UnixStream::connect(PathBuf::from(r).join("life.sock"))
                .map_err(|e| format!("life.sock: {e}"))?;
            let _ = s.set_nonblocking(true);
            Some(s)
        }
        None => None,
    };
    let life_dead = || {
        life.as_ref()
            .is_some_and(|mut s| match s.read(&mut [0; 1]) {
                Ok(0) => true,
                Ok(_) => false,
                Err(e) => !matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ),
            })
    };
    let done = || !dir.exists() || dir.join("finish").exists() || life_dead();
    let (stdin, mut out) = (io::stdin(), io::stdout());
    if let Ok(mut mode) = tcgetattr(&stdin) {
        mode.make_raw();
        let _ = tcsetattr(&stdin, OptionalActions::Now, &mode);
    }
    let winsize = || tcgetwinsize(&stdin).ok().map(|w| (w.ws_row, w.ws_col));
    let mut put = |s: &str| {
        let _ = out.write_all(s.as_bytes()).and_then(|()| out.flush());
    };
    let wait_done = || {
        while !done() {
            thread::sleep(ms(20));
        }
    };
    put(match fixture.as_str() {
        "moving-caret-30" | "moving-caret-60" => "\x1b[?25h\x1b[2 q\x1b[2J\x1b[H",
        "configure-storm" => "\x1b[?25h\x1b[2 q\x1b[2J\x1b[999;1H",
        _ => "\x1b[?25h\x1b[2 q\x1b[2J\x1b[HREADY",
    });
    if fixture == "held-repeat" {
        atomic_write(&dir.join("count.txt"), b"0");
    }
    let _ = fs::write(dir.join("ready"), "");
    match fixture.as_str() {
        "static-echo" | "held-repeat" => {
            let (mut acc, mut count, mut buf) = (Vec::new(), 0u64, [0u8; 128]);
            let wait = Timespec {
                tv_sec: 0,
                tv_nsec: 20_000_000,
            };
            let hangup = PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL;
            while !done() {
                let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
                match poll(&mut fds, Some(&wait)) {
                    Ok(1..) if fds[0].revents().contains(PollFlags::IN) => {
                        let Ok(n @ 1..) = rustix::io::read(&stdin, &mut buf) else {
                            break;
                        };
                        if fixture == "static-echo" {
                            acc.extend_from_slice(&buf[..n]);
                            atomic_write(&dir.join("committed.txt"), &acc);
                        } else {
                            count += buf[..n].iter().filter(|&&b| b == HOLD_KEY.1).count() as u64;
                            atomic_write(&dir.join("count.txt"), count.to_string().as_bytes());
                            put(&format!("\r{count} "));
                        }
                    }
                    Ok(1..) if fds[0].revents().intersects(hangup) => break,
                    Err(_) => break,
                    _ => {}
                }
            }
        }
        "moving-caret-30" | "moving-caret-60" => {
            while !dir.join("go").exists() && !done() {
                thread::sleep(ms(5));
            }
            let rows = winsize().map(|(r, _)| r).filter(|&r| r > 0).unwrap_or(24);
            let ns = if fixture.ends_with("30") {
                33_333_333
            } else {
                16_666_667
            };
            let (step, start) = (Duration::from_nanos(ns), Instant::now());
            for n in 0..CARET_TICKS {
                if done() {
                    return Ok(());
                }
                put(&format!("\x1b[{rows};1H\x1b[2K{n:03}"));
                for k in 0..CARET_MOVES {
                    put(&format!("\x1b[{rows};{}H", 6 + (CARET_MOVES * n + k) % 60));
                    thread::sleep(ms(2));
                }
                let next = start + step * (n as u32 + 1);
                if let Some(w) = next.checked_duration_since(Instant::now()) {
                    thread::sleep(w);
                }
            }
            put(&format!("\x1b[{rows};1H"));
            let _ = fs::write(dir.join("ticked"), "");
            wait_done();
        }
        "configure-storm" => {
            let mut last = winsize();
            while !done() {
                let cur = winsize();
                if cur != last {
                    last = cur;
                    put("\x1b[999;1H");
                }
                thread::sleep(ms(5));
            }
        }
        _ => wait_done(),
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod appkit {
    use super::*;
    use dispatch2::DispatchQueue;
    use objc2::{
        MainThreadMarker, msg_send,
        rc::Retained,
        runtime::{AnyObject, NSObjectProtocol},
        sel,
    };
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent,
        NSEventModifierFlags, NSEventType, NSResponder, NSRunningApplication, NSView, NSWindow,
        NSWorkspace,
    };
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventTapLocation, CGEventType, CGMouseButton,
    };
    use objc2_foundation::{
        NSNotFound, NSNotificationCenter, NSPoint, NSProcessInfo, NSRange, NSRect, NSSize, NSString,
    };
    use serde_json::json;
    use std::{
        collections::BTreeSet,
        io::{BufRead, BufReader},
    };

    type Rect = [i64; 4];

    /// Responder verified on the main thread to implement the 4 `NSTextInputClient` selectors.
    struct TextInputClient(Retained<NSResponder>);

    fn main_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
        let app = NSApplication::sharedApplication(mtm);
        app.keyWindow()
            .or_else(|| app.mainWindow())
            .or_else(|| app.windows().firstObject())
    }

    fn focused_client(
        mtm: MainThreadMarker,
    ) -> Result<(Retained<NSWindow>, TextInputClient), String> {
        let win = main_window(mtm).ok_or("no NSWindow")?;
        let has_ime = |r: &NSResponder| {
            [
                sel!(setMarkedText:selectedRange:replacementRange:),
                sel!(unmarkText),
                sel!(insertText:replacementRange:),
                sel!(firstRectForCharacterRange:actualRange:),
            ]
            .into_iter()
            .all(|s| r.respondsToSelector(s))
        };
        let view = || win.contentView().map(Retained::into_super);
        let resp = win
            .firstResponder()
            .filter(|r| has_ime(r))
            .or_else(|| view().filter(|r| has_ime(r)))
            .ok_or("no NSTextInputClient responder")?;
        Ok((win, TextInputClient(resp)))
    }

    fn focus_window(mtm: MainThreadMarker, focus: bool) -> Result<bool, String> {
        let (win, client) = focused_client(mtm)?;
        let active = NSApplication::sharedApplication(mtm).isActive();
        if active && focus {
            win.makeKeyAndOrderFront(None);
            let _ = win.makeFirstResponder(Some(&client.0));
        }
        Ok(active && win.isKeyWindow())
    }

    fn set_marked(client: &TextInputClient, _mtm: MainThreadMarker, text: &str, sel_len: usize) {
        let (s, sr) = (NSString::from_str(text), NSRange::new(0, sel_len));
        let rr = NSRange::new(NSNotFound as usize, 0);
        #[allow(unsafe_code)]
        // SAFETY: `MainThreadMarker` proves main thread; `TextInputClient` verified selector; `&*s` is valid NSString.
        let _: () = unsafe {
            msg_send![&*client.0, setMarkedText: &*s, selectedRange: sr, replacementRange: rr]
        };
    }

    fn unmark(client: &TextInputClient, _mtm: MainThreadMarker) {
        #[allow(unsafe_code)]
        // SAFETY: `MainThreadMarker` proves main thread; `TextInputClient` verified `unmarkText`.
        let _: () = unsafe { msg_send![&*client.0, unmarkText] };
    }

    fn insert_text(client: &TextInputClient, _mtm: MainThreadMarker, text: &str) {
        let s = NSString::from_str(text);
        let rr = NSRange::new(NSNotFound as usize, 0);
        #[allow(unsafe_code)]
        // SAFETY: `MainThreadMarker` proves main thread; `TextInputClient` verified selector; `&*s` is valid NSString.
        let _: () = unsafe { msg_send![&*client.0, insertText: &*s, replacementRange: rr] };
    }

    fn first_rect(client: &TextInputClient, _mtm: MainThreadMarker) -> Rect {
        let (r, null) = (NSRange::new(0, 0), std::ptr::null_mut::<NSRange>());
        #[allow(unsafe_code)]
        // SAFETY: `MainThreadMarker` proves main thread; `TextInputClient` verified selector; `actualRange` is nullable.
        let rect: NSRect =
            unsafe { msg_send![&*client.0, firstRectForCharacterRange: r, actualRange: null] };
        let (o, s) = (rect.origin, rect.size);
        [o.x, o.y, s.width, s.height].map(|v| v.round() as i64)
    }

    fn post_frame_did_change(view: &NSView, _mtm: MainThreadMarker) {
        let (obj, name): (&AnyObject, _) =
            (view, NSString::from_str("NSViewFrameDidChangeNotification"));
        #[allow(unsafe_code)]
        // SAFETY: `MainThreadMarker` proves main thread; `view` is `win.contentView()` matching `NSViewFrameDidChangeNotification`'s object type.
        unsafe {
            NSNotificationCenter::defaultCenter().postNotificationName_object(&name, Some(obj))
        };
    }

    fn on_main<R: Send, F: FnOnce(MainThreadMarker) -> R + Send>(f: F) -> R {
        let mut out = None;
        DispatchQueue::main()
            .exec_sync(|| out = Some(f(MainThreadMarker::new().expect("main queue"))));
        out.expect("main queue ran")
    }

    fn drain(t: u64) {
        thread::sleep(ms(t));
        on_main(|_| ());
    }

    fn trace_window<R>(phase: &str, f: impl FnOnce() -> R) -> R {
        on_main(|_| yazelix_venus::bench_trace("driver_open", phase));
        let out = f();
        drain(80);
        on_main(|_| yazelix_venus::bench_trace("driver_close", phase));
        out
    }

    fn caret_rect(fallback: Rect) -> Rect {
        on_main(|m| focused_client(m).map_or(fallback, |(_, c)| first_rect(&c, m)))
    }

    fn wait_until(limit: Duration, step: Duration, mut pred: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + limit;
        while Instant::now() < end && !pred() {
            thread::sleep(end.saturating_duration_since(Instant::now()).min(step));
        }
        pred()
    }

    fn wait_ready(dir: &Path) -> Result<(), String> {
        let ready = || dir.join("ready").exists() && caret_rect([0; 4])[2..].iter().all(|&v| v > 0);
        if !wait_until(Duration::from_secs(10), ms(25), ready) {
            return Err("Orbit/IME cursor area did not become ready within 10s".into());
        }
        drain(50);
        Ok(())
    }

    fn read_count(dir: &Path) -> u64 {
        fs::read_to_string(dir.join("count.txt"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0)
    }

    fn measure_dwell(dir: &Path) -> (u64, u64) {
        thread::sleep(ms(SETTLE_MS));
        let before = read_count(dir);
        thread::sleep(ms(420));
        (before, read_count(dir).saturating_sub(before))
    }

    fn resize_content_no_display(win: &NSWindow, size: NSSize) {
        let cur = win.frame();
        let mut next = win.frameRectForContentRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
        next.origin = NSPoint::new(
            cur.origin.x,
            cur.origin.y + cur.size.height - next.size.height,
        );
        win.setFrame_display(next, false);
    }

    pub fn run_worker() -> ExitCode {
        let env_s = |k| env::var(k).unwrap_or_default();
        let env_p = |k| PathBuf::from(env_s(k));
        let fixture = env_s("EON_APPKIT_FIXTURE");
        let (dir, mac_proof, out_metrics) = (
            env_p("EON_APPKIT_DIR"),
            env_p("EON_APPKIT_MAC_PROOF"),
            env_p("EON_APPKIT_METRICS"),
        );
        let host = env::var("EON_APPKIT_HOST").unwrap_or_else(|_| "venus".into());
        thread::spawn(move || {
            let (pid, mut paced) = (std::process::id().to_string(), None);
            let (bundle, startup_deadline) = (dir.join("Worker.app"), Instant::now() + sec(15));
            let (t0, mut last_seen, mut seen_log) =
                (Instant::now(), (None, false, false), Vec::new());
            let ready = wait_until(sec(15), ms(25), || {
                let want = paced.is_none_or(|t: Instant| t.elapsed() >= ms(400));
                let (focused, open) = on_main(|m| {
                    let ok = focus_window(m, true);
                    let app = NSApplication::sharedApplication(m);
                    let open = want && matches!(ok, Ok(false)) && !app.isActive() && {
                        let running = NSRunningApplication::currentApplication();
                        running.isFinishedLaunching()
                            && running.bundleIdentifier().is_some()
                            && (app.activationPolicy() == NSApplicationActivationPolicy::Regular
                                || app.setActivationPolicy(NSApplicationActivationPolicy::Regular))
                    };
                    // DIAG eon-octk1: observation only; it changes no decision.
                    let seen = (
                        NSWorkspace::sharedWorkspace()
                            .frontmostApplication()
                            .map(|f| f.processIdentifier()),
                        app.isActive(),
                        app.mainMenu().is_some(),
                    );
                    if seen != last_seen {
                        let t = t0.elapsed().as_millis();
                        let (f, a, menu) = seen;
                        seen_log.push(format!("{t}ms front={f:?} active={a} menu={menu}"));
                        last_seen = seen;
                    }
                    if open {
                        seen_log.push(format!("{}ms Open", t0.elapsed().as_millis()));
                    }
                    (matches!(ok, Ok(true)), open)
                });
                if open && Instant::now() < startup_deadline {
                    // Launch Services supplies activation context for the registered worker.
                    // If it starts a new instance, --list makes that invocation exit immediately.
                    match Command::new("/usr/bin/open")
                        .arg("-a")
                        .arg(&bundle)
                        .args(["--args", "--list"])
                        .stdin(Stdio::null())
                        .spawn()
                        .and_then(|mut open| {
                            let limit = startup_deadline.saturating_duration_since(Instant::now());
                            let mut status = None;
                            wait_until(limit.min(ms(400)), ms(10), || {
                                status = status.or_else(|| open.try_wait().ok().flatten());
                                status.is_some()
                            });
                            if status.is_none() {
                                let _ = open.kill();
                            }
                            status.map_or_else(|| open.wait(), Ok)
                        }) {
                        Ok(status) if status.success() => {}
                        result => eprintln!("activate worker with open: {result:?}"),
                    }
                }
                if open {
                    paced = Some(Instant::now());
                }
                focused
            });
            eprintln!("diag transitions: {}", seen_log.join(", "));
            eprintln!(
                "diag end ready={ready}: {} {}",
                diag_launch(),
                on_main(diag_state)
            );
            let metrics = if ready {
                let res = match fixture.as_str() {
                    "static-echo" => drive_echo(&dir),
                    "moving-caret-30" | "moving-caret-60" => drive_caret(&dir),
                    "held-repeat" => drive_repeat(&dir, &mac_proof, &pid),
                    "configure-storm" => drive_configure(&dir),
                    "modifier-storm" => drive_modifiers(&dir, &mac_proof, &pid),
                    other => Err(format!("unknown fixture {other}")),
                };
                res.unwrap_or_else(|e| json!({"driver_error": e}))
            } else {
                let (d, a, v, front_pid, front_bundle) = on_main(|m| {
                    let a = NSApplication::sharedApplication(m).isActive();
                    let v = main_window(m).is_some_and(|w| w.isVisible());
                    let d = focus_window(m, false)
                        .err()
                        .unwrap_or_else(|| "not key window".into());
                    let front = NSWorkspace::sharedWorkspace().frontmostApplication();
                    let front_pid = front.as_ref().map(|app| app.processIdentifier());
                    let front_bundle =
                        front.and_then(|app| app.bundleIdentifier().map(|id| id.to_string()));
                    (d, a, v, front_pid, front_bundle)
                });
                json!({"driver_error": format!(
                    "startup timeout (15s): {d} (active={a}, visible={v}, reopen_requested={}, worker_pid={pid}, frontmost_pid={front_pid:?}, frontmost_bundle={front_bundle:?})",
                    paced.is_some()
                )})
            };
            if !ready {
                // DIAG eon-octk1: after the original 15 s failure; its report is kept on its own
                // first, and the cell still fails whatever the ladder finds.
                let cell = out_metrics.parent().unwrap_or(Path::new("."));
                let _ = fs::write(cell.join("startup-report.json"), metrics.to_string());
                diag_stuck(cell, &pid, &bundle);
            }
            let _ = fs::write(&out_metrics, serde_json::to_string(&metrics).unwrap());
            on_main(|m| match main_window(m) {
                Some(w) => w.performClose(None),
                None => NSApplication::sharedApplication(m).terminate(None),
            });
        });
        let res = match host.as_str() {
            #[cfg(feature = "candidate-rune")]
            "rune" => yazelix_venus::run_rune_candidate(),
            "venus" => yazelix_venus::run_venus(),
            other => Err(format!("unsupported host {other}").into()),
        };
        if let Err(e) = res {
            eprintln!("worker host error: {e}");
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }

    // DIAG eon-octk1 (not for landing): what a worker stuck with Launch Services front and
    // `NSApp.isActive` false looks like, and which activation path, if any, recovers it.
    fn diag_state(m: MainThreadMarker) -> String {
        let app = NSApplication::sharedApplication(m);
        let me = NSRunningApplication::currentApplication();
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|f| f.processIdentifier());
        let win = main_window(m).map(|w| {
            format!(
                "visible={} key={} main={} can_key={} active_space={} level={} mini={}",
                w.isVisible(),
                w.isKeyWindow(),
                w.isMainWindow(),
                w.canBecomeKeyWindow(),
                w.isOnActiveSpace(),
                w.level(),
                w.isMiniaturized()
            )
        });
        #[allow(unsafe_code)]
        // SAFETY: main thread; `+[NSRunLoop currentRunLoop]` and `currentMode` (NSString or nil).
        let mode = unsafe {
            let rl: *mut AnyObject = msg_send![objc2::class!(NSRunLoop), currentRunLoop];
            let mode: *mut NSString = msg_send![rl, currentMode];
            mode.as_ref()
                .map_or_else(|| "nil".into(), |s| s.to_string())
        };
        format!(
            "app_active={} ls_active={} hidden={} ls_hidden={} running={} policy={:?} front={front:?} self={} windows={} key_window={} menu={} modal={} mode={mode} launched={} win=({})",
            app.isActive(),
            me.isActive(),
            app.isHidden(),
            me.isHidden(),
            app.isRunning(),
            app.activationPolicy(),
            std::process::id(),
            app.windows().count(),
            app.keyWindow().is_some(),
            app.mainMenu().is_some(),
            app.modalWindow().is_some(),
            me.isFinishedLaunching(),
            win.unwrap_or_default()
        )
    }

    fn diag_run(dir: &Path, name: &str, limit: Duration, prog: &str, args: &[&str]) {
        let Ok(out) = fs::File::create(dir.join(name)) else {
            return eprintln!("diag: {name} not created");
        };
        let err = out.try_clone().map_or(Stdio::null(), Stdio::from);
        let mut cmd = Command::new(prog);
        cmd.args(args).stdin(Stdio::null()).stdout(out).stderr(err);
        let Ok(mut child) = cmd.spawn() else {
            return eprintln!("diag: could not run {prog}");
        };
        let mut st = None;
        wait_until(limit, ms(50), || {
            st = st.or_else(|| child.try_wait().ok().flatten());
            st.is_some()
        });
        if st.is_none() {
            let _ = child.kill();
        }
        let res = st.map_or_else(
            || format!("killed after {limit:?}: {:?}", child.wait()),
            |s| format!("{s}"),
        );
        eprintln!("diag: {prog} -> {res}");
    }

    /// The first queued event (no dequeue) and `currentEvent`, each as type/subtype@timestamp.
    fn diag_queue(m: MainThreadMarker) -> (String, String) {
        let app = NSApplication::sharedApplication(m);
        #[allow(unsafe_code)]
        // SAFETY: main thread; NSApplication/NSEvent selectors with their documented types;
        // `subtype` is read only for the event types that have one.
        unsafe {
            let desc = |ev: *mut AnyObject| -> String {
                if ev.is_null() {
                    return "none".into();
                }
                let t: usize = msg_send![ev, type];
                let st: i16 = if (13..=15).contains(&t) {
                    msg_send![ev, subtype]
                } else {
                    -1
                };
                let ts: f64 = msg_send![ev, timestamp];
                format!("{t}/{st}@{ts:.3}")
            };
            let dm = NSString::from_str("kCFRunLoopDefaultMode");
            let nil: *mut AnyObject = std::ptr::null_mut();
            let any = u64::MAX;
            let ev: *mut AnyObject = msg_send![&*app, nextEventMatchingMask: any, untilDate: nil, inMode: &*dm, dequeue: false];
            let cur: *mut AnyObject = msg_send![&*app, currentEvent];
            (desc(ev), desc(cur))
        }
    }

    /// Which of Rune's launch mechanisms could run: its launch threads need a graphic audit
    /// session and no RUNE_LAUNCH_PLAIN; the task role decides its role raise.
    fn diag_launch() -> String {
        #[repr(C)]
        struct AuditInfo {
            auid: u32,
            mask: [u32; 2],
            port: i32,
            kind: u32,
            addr: [u32; 4],
            asid: i32,
            flags: u64,
        }
        #[allow(unsafe_code)]
        unsafe extern "C" {
            static mach_task_self_: u32;
            fn getaudit_addr(info: *mut AuditInfo, length: i32) -> i32;
            fn task_policy_get(t: u32, f: u32, i: *mut i32, c: *mut u32, d: *mut i32) -> i32;
        }
        let mut info = AuditInfo {
            auid: 0,
            mask: [0; 2],
            port: 0,
            kind: 0,
            addr: [0; 4],
            asid: 0,
            flags: 0,
        };
        let (mut role, mut count, mut default) = (0i32, 1u32, 0i32);
        #[allow(unsafe_code)]
        // SAFETY: the kernel fills structs whose sizes are passed; this task's own port.
        let (audit, policy) = unsafe {
            (
                getaudit_addr(&mut info, std::mem::size_of::<AuditInfo>() as i32),
                task_policy_get(mach_task_self_, 1, &mut role, &mut count, &mut default),
            )
        };
        let var = |k| env::var_os(k).is_some();
        format!(
            "graphic={} audit_rc={audit} role={role} role_rc={policy} plain={} after_launch={}",
            info.flags & 0x10 != 0,
            var("RUNE_LAUNCH_PLAIN"),
            var("RUNE_WINDOW_AFTER_LAUNCH")
        )
    }

    fn diag_click(m: MainThreadMarker) {
        let Some(w) = main_window(m) else { return };
        let f = w.frame();
        #[allow(unsafe_code)]
        // SAFETY: `+[NSScreen screens]` is never empty while a window is on screen; `frame` is an NSRect.
        let h = unsafe {
            let screens: *mut AnyObject = msg_send![objc2::class!(NSScreen), screens];
            let first: *mut AnyObject = msg_send![screens, firstObject];
            if first.is_null() {
                return;
            }
            let r: NSRect = msg_send![first, frame];
            r.size.height
        };
        let pt = NSPoint::new(
            f.origin.x + f.size.width / 2.0,
            h - (f.origin.y + f.size.height / 2.0),
        );
        for ty in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            if let Some(ev) = CGEvent::new_mouse_event(None, ty, pt, CGMouseButton::Left) {
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
            }
        }
    }

    /// After a startup timeout: capture first (external stack, Launch Services), then whether
    /// AppKit's queue makes progress, then one bounded recovery ladder; 30 s in all.
    fn diag_stuck(cell: &Path, pid: &str, bundle: &Path) {
        let end = Instant::now() + sec(35);
        let over = |what: &str| {
            let past = Instant::now() >= end;
            if past {
                eprintln!("diag: 35 s bound reached before {what}");
            }
            past
        };
        let capture_end = Instant::now() + sec(20);
        let left = |end: Instant| end.saturating_duration_since(Instant::now());
        // First, while it is recent: whether the window server and Launch Services sent this
        // process an activation, and what AppKit logged about it.
        let pred = format!(
            "processID == {pid} OR process == \"WindowServer\" OR process == \"launchservicesd\""
        );
        let log_args = [
            "show", "--last", "45s", "--info", "--debug", "--style", "compact",
        ];
        let mut log_args = log_args.to_vec();
        log_args.extend(["--predicate", &pred]);
        let limit = left(capture_end).min(sec(8));
        diag_run(cell, "diag-log.txt", limit, "/usr/bin/log", &log_args);
        let sample = cell.join("diag-sample.txt");
        let sample = sample.to_string_lossy();
        let args = [pid, "1", "-mayDie", "-file", &sample];
        let limit = left(capture_end).min(sec(7));
        diag_run(cell, "diag-sample.log", limit, "/usr/bin/sample", &args);
        let limit = left(capture_end).min(sec(4));
        diag_run(
            cell,
            "diag-lsappinfo.txt",
            limit,
            "/usr/bin/lsappinfo",
            &["list"],
        );
        if over("state") {
            return;
        }
        eprintln!("diag stuck: {} {}", diag_launch(), on_main(diag_state));
        // Progress: whether the same event is still first after the main queue turned 2 s.
        let (q0, t) = (on_main(diag_queue), Instant::now());
        thread::sleep(sec(2));
        let (q1, waited) = (on_main(diag_queue), t.elapsed().as_millis());
        let stalled = q0.0 != "none" && q0.0 == q1.0 && waited >= 2000;
        let (a, b, c, d) = (&q0.0, &q1.0, &q0.1, &q1.1);
        eprintln!(
            "diag queue: first {a} -> {b} current {c} -> {d} waited={waited}ms stalled={stalled}"
        );
        // Observation only: active, not made key.
        let active = || on_main(|m| NSApplication::sharedApplication(m).isActive());
        if active() {
            return eprintln!("diag rung none: active before the ladder");
        }
        // Rung away: a real deactivate/activate transition. Finder comes to the front, then
        // `open -a` asks for this worker again.
        if over("away") {
            return;
        }
        let before = on_main(diag_state);
        on_main(|_| {
            let finder = NSString::from_str("com.apple.finder");
            let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&finder);
            #[allow(deprecated)]
            let o = NSApplicationActivationOptions::ActivateIgnoringOtherApps;
            apps.iter().next().map(|f| f.activateWithOptions(o))
        });
        let me = std::process::id() as i32;
        let away = wait_until(ms(1500), ms(50), || {
            on_main(|_| {
                NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .is_some_and(|f| f.processIdentifier() != me)
            })
        });
        let mid = on_main(diag_state);
        let opened = Command::new("/usr/bin/open")
            .arg("-a")
            .arg(bundle)
            .args(["--args", "--list"])
            .stdin(Stdio::null())
            .status();
        let ok = wait_until(ms(1500), ms(50), active);
        let after = on_main(diag_state);
        eprintln!(
            "diag rung away: away={away} open={opened:?} active={ok} before=({before}) mid=({mid}) after=({after})"
        );
        if ok {
            let key = on_main(|m| matches!(focus_window(m, true), Ok(true)));
            return eprintln!("diag rung away: key after makeKeyAndOrderFront={key}");
        }
        type Rung = (&'static str, fn(MainThreadMarker));
        #[allow(deprecated)]
        let rungs: [Rung; 4] = [
            ("activate", |m| {
                NSApplication::sharedApplication(m).activate()
            }),
            ("ignoring", |m| {
                NSApplication::sharedApplication(m).activateIgnoringOtherApps(true)
            }),
            ("running", |_| {
                let o = NSApplicationActivationOptions::ActivateIgnoringOtherApps
                    | NSApplicationActivationOptions::ActivateAllWindows;
                NSRunningApplication::currentApplication().activateWithOptions(o);
            }),
            ("click", diag_click),
        ];
        for (name, rung) in rungs {
            if over(name) {
                return;
            }
            let before = on_main(diag_state);
            on_main(rung);
            let ok = wait_until(ms(1500), ms(50), active);
            let after = on_main(diag_state);
            eprintln!("diag rung {name}: active={ok} before=({before}) after=({after})");
            if ok {
                let key = on_main(|m| matches!(focus_window(m, true), Ok(true)));
                return eprintln!("diag rung {name}: key after makeKeyAndOrderFront={key}");
            }
        }
    }

    fn drive_echo(dir: &Path) -> Result<Value, String> {
        wait_ready(dir)?;
        let (mut calls, mut changes, mut last) = (0u64, 0u64, caret_rect([0; 4]));
        trace_window("echo", || {
            for _ in 0..(ECHO_COMMITS / 100) {
                on_main(|m| {
                    let Ok((_, c)) = focused_client(m) else {
                        return;
                    };
                    for _ in 0..100 {
                        set_marked(&c, m, "", 0);
                        unmark(&c, m);
                        calls += 1;
                        let r = first_rect(&c, m);
                        if r != last {
                            (changes, last) = (changes + 1, r);
                        }
                    }
                });
                thread::sleep(ms(5));
            }
        });
        on_main(|m| {
            if let Ok((_, c)) = focused_client(m) {
                set_marked(&c, m, "にほん", 3);
                insert_text(&c, m, "日本");
            }
        });
        let committed = dir.join("committed.txt");
        let got = || fs::read_to_string(&committed).is_ok_and(|s| !s.is_empty());
        wait_until(Duration::from_secs(3), ms(20), got);
        drain(150);
        thread::sleep(ms(250));
        let text = fs::read_to_string(&committed).unwrap_or_default();
        Ok(json!({"echo_calls": calls, "rect_changes": changes, "committed": text}))
    }

    fn drive_caret(dir: &Path) -> Result<Value, String> {
        let prime_rect = on_main(|m| {
            let (_, c) = focused_client(m)?;
            set_marked(&c, m, "a", 1);
            let r = first_rect(&c, m);
            unmark(&c, m);
            yazelix_venus::bench_trace("driver_prime", "pre-draw");
            Ok::<_, String>(r)
        })?;
        fs::write(dir.join("primed"), "").map_err(err("write primed"))?;
        wait_ready(dir)?;
        let col1_x = caret_rect([0; 4])[0];
        let (mut seen, mut changes, mut last) = (BTreeSet::new(), 0u64, [0i64; 4]);
        let (mut ticked, mut motion_dwelled) = (false, false);
        trace_window("motion", || {
            let _ = fs::write(dir.join("go"), "");
            let sample = |seen: &mut BTreeSet<Rect>, ch: &mut u64, last: &mut Rect| {
                let r = caret_rect(*last);
                if seen.is_empty() || r != *last {
                    *ch += u64::from(!seen.is_empty());
                    seen.insert(r);
                    *last = r;
                }
            };
            let end = Instant::now() + Duration::from_secs(30);
            while !dir.join("ticked").exists() && Instant::now() < end {
                sample(&mut seen, &mut changes, &mut last);
                thread::sleep(ms(8));
            }
            ticked = dir.join("ticked").exists();
            let (park_end, mut at_col1) = (Instant::now() + Duration::from_secs(3), None);
            while ticked && Instant::now() < park_end {
                sample(&mut seen, &mut changes, &mut last);
                if last[0] == col1_x && seen.iter().any(|r| r[0] > col1_x) {
                    if at_col1.get_or_insert_with(Instant::now).elapsed() >= ms(80) {
                        motion_dwelled = true;
                        break;
                    }
                } else {
                    at_col1 = None;
                }
                thread::sleep(ms(8));
            }
        });
        drain(150);
        let tail_start = caret_rect([0; 4]);
        let [tx, _, tw, th] = tail_start;
        let parked = ticked && motion_dwelled && tw > 0 && th > 0 && tx == col1_x;
        last = tail_start;
        let mut tail_rc = 0u64;
        trace_window("tail", || {
            let end = Instant::now() + Duration::from_secs(1);
            while Instant::now() < end {
                let r = caret_rect([0; 4]);
                if r != last {
                    (tail_rc, last) = (tail_rc + 1, r);
                }
                thread::sleep(ms(25));
            }
        });
        let moved = seen.iter().any(|r| *r != prime_rect);
        Ok(json!({
            "ticked": ticked, "parked": parked, "prime_moved": moved,
            "distinct_rects": seen.len() as u64, "rect_changes": changes, "tail_rect_changes": tail_rc,
        }))
    }

    fn drive_repeat(dir: &Path, mac_proof: &Path, pid: &str) -> Result<Value, String> {
        wait_ready(dir)?;
        let [rs, ds, is] =
            [HOLD_REPEATS, REPEAT_DELAY_MS, REPEAT_INTERVAL_MS].map(|v| v.to_string());
        let args = [pid, HOLD_KEY.0, "0", &rs, &ds, &is];
        // At `stop` bytes, closes stdin or (`hide`) hides this app; non-zero exit -> `Ok(Err(stderr))`.
        type Rep = Result<(bool, Result<u64, String>), String>;
        let run_rep = |tag: &'static str, stop: Option<u64>, hide: bool| -> Rep {
            let (mut cmd, piped) = (Command::new(mac_proof), Stdio::piped);
            cmd.arg("hold-repeat").args(args).arg("--cancel-on-eof");
            cmd.stdin(piped()).stdout(piped()).stderr(piped());
            let mut child = cmd.spawn().map_err(err(tag))?;
            let mut keep = child.stdin.take();
            let saw = stop.is_some_and(|t| wait_until(ms(1500), ms(20), || read_count(dir) >= t));
            if hide {
                on_main(|m| NSApplication::sharedApplication(m).hide(None));
            } else if stop.is_some() {
                drop(keep.take());
            }
            let o = child.wait_with_output().map_err(err(tag))?;
            drop(keep);
            if hide {
                on_main(|m| NSApplication::sharedApplication(m).unhideWithoutActivation());
            }
            drain(100);
            let e = String::from_utf8_lossy(&o.stderr);
            if !o.status.success() {
                return Ok((saw, Err(format!("{tag} exited {}: {}", o.status, e.trim()))));
            }
            let j: Value = serde_json::from_slice(&o.stdout).map_err(err(tag))?;
            Ok((saw, Ok(j["sent_repeats"].as_u64().unwrap_or(0))))
        };
        let hold_sent = trace_window("hold", || run_rep("hold-repeat", None, false))?.1?;
        let (held, dwell) = measure_dwell(dir);
        let before = read_count(dir);
        let (saw_input, cancel_sent) =
            trace_window("cancel", || run_rep("cancel", Some(before + 3), false))?;
        let (cancel_sent, (after_settle, c_dwell)) = (cancel_sent?, measure_dwell(dir));
        let base = read_count(dir);
        let (saw_f, lost) = trace_window("focus", || run_rep("focus", Some(base + 3), true))?;
        let (after_f, f_dwell) = measure_dwell(dir);
        Ok(json!({
            "hold_sent": hold_sent, "held_bytes": held, "dwell_bytes": dwell,
            "cancel_saw_input": saw_input, "cancel_bytes": after_settle.saturating_sub(before),
            "cancel_sent": cancel_sent, "cancel_dwell_bytes": c_dwell,
            "focus_saw_input": saw_f, "focus_bytes": after_f.saturating_sub(base),
            "focus_error": lost.err().unwrap_or_default(), "focus_dwell_bytes": f_dwell,
        }))
    }

    fn drive_configure(dir: &Path) -> Result<Value, String> {
        wait_ready(dir)?;
        on_main(|m| main_window(m).map(|w| w.setContentSize(NSSize::new(960.0, 600.0))));
        drain(150);
        let (mut same_rc, mut last) = (0u64, caret_rect([0; 4]));
        trace_window("same", || {
            for _ in 0..TOGGLES {
                if let Some(r) = on_main(|m| {
                    let (w, c) = focused_client(m).ok()?;
                    let view = w.contentView()?;
                    post_frame_did_change(&view, m);
                    Some(first_rect(&c, m))
                }) && r != last
                {
                    (same_rc, last) = (same_rc + 1, r);
                }
                thread::sleep(ms(5));
            }
        });
        let mut resize_rc = 0u64;
        trace_window("resize", || -> Result<(), String> {
            for i in 0..MODES {
                let h = if i.is_multiple_of(2) { 520.0 } else { 600.0 };
                on_main(|m| {
                    let (w, c) = focused_client(m)?;
                    let scale = w.backingScaleFactor();
                    let (pw, ph) = ((960.0 * scale).round() as u32, (h * scale).round() as u32);
                    yazelix_venus::bench_trace("driver_probe", format_args!("{i} {pw}x{ph}"));
                    resize_content_no_display(&w, NSSize::new(960.0, h));
                    let view = w.contentView().ok_or("no contentView")?;
                    let win_pt = view.convertPoint_toView(NSPoint::new(100.0, 100.0), None);
                    let ts = NSProcessInfo::processInfo().systemUptime();
                    let wnum = w.windowNumber();
                    for ty in [NSEventType::RightMouseDown, NSEventType::RightMouseUp] {
                        let base = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                            ty, win_pt, NSEventModifierFlags::empty(), ts, wnum, None, 0, 1, 1.0,
                        )
                        .ok_or("no RightMouse base NSEvent")?;
                        let cg = base.CGEvent().ok_or("no RightMouse CGEvent")?;
                        let bf = CGEventField::MouseEventButtonNumber;
                        CGEvent::set_integer_value_field(Some(&cg), bf, 1);
                        let ev = NSEvent::eventWithCGEvent(&cg).ok_or("no RightMouse NSEvent")?;
                        if ev.buttonNumber() != 1 {
                            return Err(format!("RightMouse buttonNumber {}", ev.buttonNumber()));
                        }
                        let loc = view.convertPoint_fromView(ev.locationInWindow(), None);
                        let r = view.bounds();
                        let inside = (r.origin.x..r.origin.x + r.size.width).contains(&loc.x)
                            && (r.origin.y..r.origin.y + r.size.height).contains(&loc.y);
                        if !inside {
                            let ew = ev.windowNumber();
                            return Err(format!("RightMouse out: {loc:?} !in {r:?} win={ew}"));
                        }
                        if ty == NSEventType::RightMouseDown {
                            c.0.rightMouseDown(&ev);
                        } else {
                            c.0.rightMouseUp(&ev);
                        }
                    }
                    Ok::<_, String>(())
                })?;
                let (end, mut changed_at) = (Instant::now() + ms(1500), None::<Instant>);
                while Instant::now() < end {
                    let r = caret_rect(last);
                    if r != last {
                        (last, resize_rc, changed_at) = (r, resize_rc + 1, Some(Instant::now()));
                    } else if changed_at.is_some_and(|t| t.elapsed() >= ms(80)) {
                        break;
                    }
                    thread::sleep(ms(10));
                }
            }
            Ok(())
        })?;
        Ok(json!({"same_rect_changes": same_rc, "resize_rect_changes": resize_rc}))
    }

    fn drive_modifiers(dir: &Path, mac_proof: &Path, pid: &str) -> Result<Value, String> {
        wait_ready(dir)?;
        let ack = UnixDatagram::bind(dir.join("m.sock")).map_err(err("bind m.sock"))?;
        ack.set_read_timeout(Some(ms(500))).map_err(err("m.sock"))?;
        let (mut changes, mut last, pairs) = (0u64, caret_rect([0; 4]), MODIFIER_PAIRS.to_string());
        let (mut missed_acks, mut extra_acks, mut driver_err) = (0u64, 0u64, None::<String>);
        let drain_extra = |buf: &mut [u8; 16]| -> Result<u64, String> {
            ack.set_nonblocking(true).map_err(err("m.sock nonblock"))?;
            let mut n = 0u64;
            while ack.recv(buf).is_ok() {
                n += 1;
            }
            ack.set_nonblocking(false).map_err(err("m.sock block"))?;
            Ok(n)
        };
        trace_window("storm", || -> Result<(), String> {
            let mut cmd = Command::new(mac_proof);
            cmd.args(["flags-changed", pid, &pairs, "--step"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            let mut child = cmd.spawn().map_err(err("flags-changed"))?;
            let mut stdin = child.stdin.take().ok_or("flags-changed stdin")?;
            let mut stdout = BufReader::new(child.stdout.take().ok_or("flags-changed stdout")?);
            let (mut line, mut buf) = (String::new(), [0u8; 16]);
            let stepped = (|| -> Result<(), String> {
                for step in 0..(2 * MODIFIER_PAIRS) {
                    let stale = drain_extra(&mut buf)?;
                    if stale > 0 {
                        extra_acks += stale;
                        return Err(format!("modifier-storm: {stale} extra acks before {step}"));
                    }
                    line.clear();
                    let n = stdin
                        .write_all(b"\n")
                        .and_then(|()| stdin.flush())
                        .and_then(|()| stdout.read_line(&mut line))
                        .map_err(err("flags-changed io"))?;
                    if n == 0 {
                        return Err("flags-changed exited early".into());
                    }
                    let exp = format!("{step}:{}", if step.is_multiple_of(2) { 'P' } else { 'R' });
                    match ack.recv(&mut buf) {
                        Ok(n) if &buf[..n] == exp.as_bytes() => {}
                        Ok(n) => {
                            extra_acks += 1;
                            let got = String::from_utf8_lossy(&buf[..n]);
                            return Err(format!("modifier-storm: ack {got:?} != {exp:?}"));
                        }
                        Err(_) => {
                            missed_acks += 1;
                            return Err(format!("modifier-storm: missed ack {exp}"));
                        }
                    }
                    let r = caret_rect([0; 4]);
                    if r != last {
                        (changes, last) = (changes + 1, r);
                    }
                }
                Ok(())
            })();
            drop(stdin);
            let status = child.wait().map_err(err("flags-changed wait"))?;
            if let Err(e) = stepped {
                driver_err = Some(e);
            } else if !status.success() {
                driver_err = Some(format!("mac-proof flags-changed exited {status}"));
            } else {
                drain(80);
                extra_acks += drain_extra(&mut buf)?;
                changes += u64::from(caret_rect([0; 4]) != last);
            }
            Ok(())
        })?;
        let mut out =
            json!({"rect_changes": changes, "missed_acks": missed_acks, "extra_acks": extra_acks});
        if let Some(e) = driver_err {
            out["driver_error"] = e.into();
        }
        Ok(out)
    }
}
