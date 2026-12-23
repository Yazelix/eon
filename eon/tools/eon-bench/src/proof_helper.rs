//! Bounded capture, window focus and pane readiness for installed-proof matrices.

use crate::{
    json::Value,
    launcher::{OutputSize, process_state},
    picture::{PANE_INSET, Picture, Rect, dominant_color},
    suite::interrupt,
};
use std::{
    fs::{self, DirBuilder, File},
    io::Read,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod input;

type Result<T> = std::result::Result<T, String>;

const CAPTURE_LIMIT: Duration = Duration::from_secs(10);
const PANE_CALL_LIMIT: Duration = Duration::from_secs(5);
const USAGE: &str = "\
usage: eon-bench proof-helper capture-wait OUT BASELINE [FOCUS_JSON REGION MIN [RRGGBB TOL]]
       eon-bench proof-helper focus-pid PID APP_ID
       eon-bench proof-helper wait-pane WINDOW PANE SUBSTR
       eon-bench proof-helper seat (Linux only; each -- VERB runs while the input is held)
         key CHORD... | pointer (X,Y|down|up|click|scroll)... | ime PREEDIT COMMIT [-- VERB...]...
         serve MIME FILE SENDS [-- VERB...]... | clip-read [--primary] OUT [SUBSTR]
       eon-bench proof-helper (secondary-init|secondary-check|secondary-ready|secondary-stop|secondary-wait-exit|secondary-id|check-restart) [ARGS...]
       eon-bench proof-helper (fx-harness|registry-seed ROOT TOKEN|check-registry rc ROOT TOKEN|check-registry i2)";

mod fixture;

pub(crate) struct PrivateTemp(pub(crate) PathBuf);

impl PrivateTemp {
    pub(crate) fn create(parent: &Path) -> std::io::Result<Self> {
        let mut nonce = [0u8; 8];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let id = u64::from_ne_bytes(nonce);
        let dir = parent.join(format!("eon-proof-{}-{id:016x}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for PrivateTemp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(args: &[String]) -> Result<i32> {
    match args {
        [sub, out, baseline, named @ ..] if sub == "capture-wait" => {
            let mut evidence = Value::Null;
            let result = capture_wait(Path::new(out), Path::new(baseline), named, &mut evidence);
            print!("{}", evidence.to_pretty());
            result
        }
        [sub, pid, app] if sub == "focus-pid" => focus_pid(pid, app),
        [sub, window, pane, needle] if sub == "wait-pane" => wait_pane(window, pane, needle),
        #[cfg(target_os = "linux")]
        [sub, rest @ ..] if sub == "seat" => input::run(rest),
        [sub, rest @ ..] => {
            let code = match &**sub {
                "fx-harness" | "registry-seed" | "check-registry" => fixture::run(sub, rest)?,
                s if s.starts_with("secondary-") || s == "check-restart" => {
                    crate::secondary::run(sub, rest)?
                }
                _ => 2,
            };
            if code == 2 {
                eprintln!("{USAGE}");
            }
            Ok(code)
        }
        [] => {
            eprintln!("{USAGE}");
            Ok(2)
        }
    }
}

pub(crate) fn run_tool(program: &Path, args: &[&str], deadline: Instant) -> Result<Vec<u8>> {
    let name = program.display();
    if Instant::now() >= deadline {
        return Err(format!("{name} timed out"));
    }
    let mut cmd = Command::new(program);
    eon_process::die_with_parent(&mut cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let limits = eon_process::Limits {
        deadline: Some(deadline),
        max_output: 256 * 1024,
        grace: None,
        cancel: &|| interrupt::check().is_err(),
        eof: false,
        keep_group: false,
    };
    let out = eon_process::run(&mut cmd, &limits).map_err(|e| format!("{name} failed: {e:?}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(format!("{name}: {} ({})", err.trim(), out.status))
}

fn decode_png(path: &Path, magick: &Path, raster: &Path, deadline: Instant) -> Result<Picture> {
    // Large outputs exceed the command runner's stdout limit as raw RGB.
    let src = path.to_str().ok_or("non-UTF-8 PNG path")?;
    let dst = raster.to_str().ok_or("non-UTF-8 PPM path")?;
    let args = [src, "-strip", "-alpha", "off", "-depth", "8", dst];
    let res = run_tool(magick, &args, deadline).and_then(|_| Picture::read(raster));
    let _ = fs::remove_file(raster);
    res
}

fn wait_pane(window: &str, pane: &str, needle: &str) -> Result<i32> {
    interrupt::install()?;
    let deadline = Instant::now() + CAPTURE_LIMIT;
    let args = ["pane", "read", pane, "--window", window, "--json"];
    let mut last = String::from("no reply");
    while Instant::now() < deadline {
        interrupt::check()?;
        let call_end = deadline.min(Instant::now() + PANE_CALL_LIMIT);
        match run_tool(Path::new("eon"), &args, call_end) {
            Ok(stdout) => {
                let text = String::from_utf8_lossy(&stdout);
                if text.contains(needle) && Instant::now() < deadline {
                    return Ok(0);
                }
                last = text.trim().to_owned();
            }
            Err(err) => last = err,
        }
        interrupt::check()?;
        let rem = deadline.saturating_duration_since(Instant::now());
        if !rem.is_zero() {
            sleep(rem.min(Duration::from_millis(50)));
        }
    }
    Err(format!(
        "pane {pane} did not show {needle:?} within {}s (last: {last})",
        CAPTURE_LIMIT.as_secs()
    ))
}

fn focus_pid(pid: &str, app: &str) -> Result<i32> {
    let pid = pid.parse().map_err(|_| "expected a process PID")?;
    let socket = std::env::var("SWAYSOCK").map_err(|_| "missing SWAYSOCK")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR");
    let in_bwrap = fs::read_to_string("/proc/1/comm").is_ok_and(|comm| comm.trim() == "bwrap");
    if !cfg!(target_os = "linux")
        || !in_bwrap
        || std::env::var_os("EON_BENCH_WINDOW").is_none()
        || std::env::var_os("EON_BENCH_PANE").is_none()
        || !Path::new(&socket).is_absolute()
        || Path::new(&socket).parent() != runtime.as_deref().map(Path::new)
    {
        return Err("focus-pid requires the private installed Sway socket".into());
    }
    interrupt::install()?;
    let deadline = Instant::now() + CAPTURE_LIMIT;
    let owner = process_state(pid).ok_or("requested process is missing")?;
    let sway = |args: &[&str]| {
        let args = [&["-s", &socket][..], args].concat();
        run_tool(Path::new("swaymsg"), &args, deadline)
    };
    let mut selected = None;
    let mut last = "no matching native window in Sway".into();
    while Instant::now() < deadline {
        interrupt::check()?;
        let reply = sway(&["-r", "-t", "get_tree"])
            .map_err(|err| format!("focus PID {pid} ({app}): {err}; last: {last}"))?;
        let tree = Value::parse(std::str::from_utf8(&reply).map_err(|err| err.to_string())?)?;
        if !process_state(pid).is_some_and(|stat| stat.intact(&owner.start)) {
            return Err(format!("PID {pid} exited or changed; last: {last}"));
        }
        let view = matching_view(&tree, pid, app)?;
        match (view, &selected) {
            (Some((node, identity)), None) => {
                last = node.to_pretty();
                // Sway 1.12 clears an obstructing fullscreen container before focusing by ID.
                sway(&[&format!("[con_id={}] focus", identity.0)])
                    .map_err(|err| format!("{err}; last: {last}"))?;
                selected = Some(identity);
            }
            (Some((node, identity)), Some(original)) if identity == *original => {
                last = node.to_pretty();
                if focused(node) && Instant::now() < deadline {
                    print!("{last}");
                    return Ok(0);
                }
            }
            (_, Some(_)) => return Err(format!("pinned Sway view vanished or changed: {last}")),
            (None, None) => {}
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        sleep(remaining.min(Duration::from_millis(20)));
    }
    Err(format!(
        "focus timed out for PID {pid} ({app}); last: {last}"
    ))
}

type View<'a> = (&'a Value, (u64, u32, String));

fn matching_view<'a>(tree: &'a Value, owner: u32, app: &str) -> Result<Option<View<'a>>> {
    let mut views = Vec::new();
    crate::terminals::find_window(tree, &mut |node| {
        if node.get("app_id").and_then(Value::as_str) == Some(app) {
            let id = node.get("id")?.as_u64()?;
            let pid = node.get("pid")?.as_u64()?.try_into().ok()?;
            let stat = process_state(pid)?;
            if (pid == owner || stat.parent == owner) && stat.running && !stat.exiting {
                views.push((node, (id, pid, stat.start)));
            }
        }
        None::<()>
    });
    if views.len() > 1 {
        return Err(format!("ambiguous Sway windows for PID {owner} ({app})"));
    }
    Ok(views.pop())
}

fn focused(node: &Value) -> bool {
    ["focused", "visible"]
        .into_iter()
        .all(|key| node.get(key).and_then(Value::as_bool) == Some(true))
}

struct NamedCapture<'a> {
    name: &'a str,
    rect: Rect,
    minimum: usize,
    paint: Option<([u8; 3], u8)>,
}

impl NamedCapture<'_> {
    fn accepts(&self, count: usize) -> bool {
        count >= self.minimum
    }
}

fn named_capture(args: &[String]) -> Result<NamedCapture<'_>> {
    let [path, name, minimum, color @ ..] = args else {
        return Err(USAGE.into());
    };
    let receipt = Value::parse(&fs::read_to_string(path).map_err(|err| err.to_string())?)?;
    let rect = region(&receipt, name)
        .filter(|_| focused(&receipt))
        .ok_or_else(|| format!("invalid focused window or region {name:?}"))?;
    let minimum = minimum
        .parse::<usize>()
        .ok()
        .filter(|count| (1..=rect.w as usize * rect.h as usize).contains(count))
        .ok_or("MIN must be between 1 and the region area")?;
    let paint = match color {
        [] => None,
        [rgb, tolerance] if rgb.len() == 6 && rgb.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
            let rgb = u32::from_str_radix(rgb, 16).map_err(|_| "invalid RGB")?;
            let [_, r, g, b] = rgb.to_be_bytes();
            let tolerance = tolerance.parse().map_err(|_| "invalid TOL")?;
            Some(([r, g, b], tolerance))
        }
        _ => return Err("expected optional RRGGBB TOL".into()),
    };
    Ok(NamedCapture {
        name,
        rect,
        minimum,
        paint,
    })
}

fn region(node: &Value, name: &str) -> Option<Rect> {
    let number = |rect, key| u32::try_from(node.get(rect)?.get(key)?.as_u64()?).ok();
    let x = number("rect", "x")?.checked_add(number("window_rect", "x")?)?;
    let y = number("rect", "y")?.checked_add(number("window_rect", "y")?)?;
    let w = number("window_rect", "width")?;
    let h = number("window_rect", "height")?;
    // Default Venus cells and padding (render.rs), with the sidebar fit rule in scene.rs.
    let (cell_width, row, padding) = (10, 18, 12);
    let columns = 29 * cell_width;
    let sidebar_min = (28 + 80) * cell_width + padding * 2 / 3;
    if w < columns
        || h < 8 * row
        || u64::from(x) + u64::from(w) > OutputSize::DEFAULT.width
        || u64::from(y) + u64::from(h) > OutputSize::DEFAULT.height
    {
        return None;
    }
    let full = name.strip_prefix("full-");
    if full.is_some() && !OutputSize::DEFAULT.matches(node.get("window_rect")?) {
        return None;
    }
    let (left, top, w, h) = match full.unwrap_or(name) {
        "header" => (0, 0, w, 3 * row),
        "body" => (0, 3 * row, w, h - 3 * row),
        "sidebar" if w >= sidebar_min => (0, 3 * row, columns, h - 3 * row),
        "center" => (w / 4, h / 4, w / 2, h / 2),
        "bottom" => (0, h - 8 * row, w, 8 * row),
        "notice-top" => (0, 0, w, 5 * row),
        "notice-bottom" => (0, h - 5 * row, w, 5 * row),
        _ => return None,
    };
    Some(Rect {
        x: x + left,
        y: y + top,
        w,
        h,
    })
}

fn new_pixels(base: &[u8], frame: &[u8], paint: Option<([u8; 3], u8)>) -> usize {
    let [before, after] = [base, frame].map(|data| data.as_chunks::<3>().0);
    before
        .iter()
        .zip(after)
        .filter(|(old, new)| match paint {
            Some((rgb, tol)) => {
                let matches =
                    |pixel: &[u8; 3]| pixel.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= tol);
                matches(new) && !matches(old)
            }
            None => old != new,
        })
        .count()
}

fn capture_wait(out: &Path, baseline: &Path, args: &[String], last: &mut Value) -> Result<i32> {
    if !cfg!(target_os = "linux") {
        return Err("proof-helper capture-wait requires Linux/Sway".into());
    }
    interrupt::install()?;
    let deadline = Instant::now() + CAPTURE_LIMIT;
    let named = (!args.is_empty())
        .then(|| named_capture(args))
        .transpose()?;
    if named.is_some() && out.symlink_metadata().is_ok() {
        return Err(format!("capture output already exists: {}", out.display()));
    }
    let magick_os = std::env::var_os("EON_BENCH_MAGICK")
        .ok_or("missing EON_BENCH_MAGICK (use the Nix bench package)")?;
    let magick = Path::new(&magick_os);
    let parent = out.parent().unwrap_or(Path::new("."));
    let tmp = PrivateTemp::create(parent).map_err(|err| err.to_string())?;
    let raster = tmp.0.join("frame.ppm");
    let staged = tmp.0.join("frame.png");
    let staged_arg = staged.to_str().ok_or("non-UTF-8 PNG path")?;
    let rect = named.as_ref().map_or(PANE_INSET, |capture| capture.rect);
    let base = capture_crop(&decode_png(baseline, magick, &raster, deadline)?, rect)?;
    while Instant::now() < deadline {
        interrupt::check()?;
        let frame = match run_tool(Path::new("grim"), &["-t", "png", staged_arg], deadline)
            .and_then(|_| decode_png(&staged, magick, &raster, deadline))
        {
            Err(_) if Instant::now() >= deadline => break,
            result => result?,
        };
        let crop = capture_crop(&frame, rect)?;
        fs::rename(&staged, out).map_err(|err| format!("publish {}: {err}", out.display()))?;
        let (passed, evidence) = if let Some(capture) = &named {
            let count = new_pixels(&base, &crop, capture.paint);
            let (rgb, tolerance) = capture.paint.unzip();
            let rgb = rgb.map(|[r, g, b]| format!("{r:02x}{g:02x}{b:02x}"));
            (
                capture.accepts(count),
                crate::json::object([
                    ("region", capture.name.into()),
                    ("rect", rect_json(rect)),
                    ("width", (frame.width as u64).into()),
                    ("height", (frame.height as u64).into()),
                    ("minimum_pixels", (capture.minimum as u64).into()),
                    ("rgb", rgb.into()),
                    ("tolerance", tolerance.map(u64::from).into()),
                    ("new_pixels", (count as u64).into()),
                ]),
            )
        } else {
            check_sentinel(&crop, &base)?
        };
        *last = evidence;
        if passed && Instant::now() < deadline {
            return Ok(0);
        }
    }
    interrupt::check()?;
    eprintln!("eon-bench: {}: capture predicate timed out", out.display());
    Ok(124)
}

fn capture_crop(pic: &Picture, rect: Rect) -> Result<Vec<u8>> {
    let expected = OutputSize::DEFAULT;
    let actual = (pic.width as u64, pic.height as u64);
    if actual != (expected.width, expected.height) {
        return Err(format!("capture size {actual:?}, expected {expected}"));
    }
    pic.crop(rect)
}

fn rect_json(rect: Rect) -> Value {
    let coords = [rect.x, rect.y, rect.w, rect.h].map(u64::from);
    Value::Array(coords.into_iter().map(Value::from).collect())
}

fn check_sentinel(frame_inset: &[u8], base_inset: &[u8]) -> Result<(bool, Value)> {
    let [frame_px, base_px] = [frame_inset, base_inset].map(|p| p.as_chunks::<3>().0);
    let marker = |p: &[u8; 3]| p[0] >= 160 && p[1] <= 96 && p[2] >= 160;
    let new_marker = frame_px
        .iter()
        .zip(base_px)
        .filter(|&(f, b)| marker(f) && !marker(b))
        .count();
    let (_, bg) = dominant_color(frame_inset)?;
    let non_bg = (frame_px.len() - bg) as f64 / frame_px.len() as f64;
    Ok((
        non_bg > 0.002 && new_marker >= 64,
        crate::json::object([
            ("inset", rect_json(PANE_INSET)),
            ("non_background_share", non_bg.into()),
            ("floor", 0.002.into()),
            ("new_marker_pixels", (new_marker as u64).into()),
        ]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn view(width: u32, height: u32) -> Value {
        Value::parse(&format!(
            r#"{{"focused":true,"visible":true,"rect":{{"x":32,"y":16}},"window_rect":{{"x":2,"y":4,"width":{width},"height":{height}}}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn region_tracks_content_bounds() {
        let node = view(640, 480);
        let Rect { x, y, w, h } = region(&node, "header").unwrap();
        assert_eq!((x, y, w, h), (34, 20, 640, 54));
        for (width, height) in [(1247, 480), (640, 781), (289, 480), (640, 143)] {
            assert!(
                region(&view(width, height), "header").is_none(),
                "{width}x{height}"
            );
        }
        assert!(region(&view(1087, 480), "sidebar").is_none());
        assert!(region(&view(1088, 480), "sidebar").is_some());
        assert!(region(&node, "full-header").is_none());
        let full = Value::parse(
            r#"{"rect":{"x":0,"y":0},"window_rect":{"x":0,"y":0,"width":1280,"height":800}}"#,
        )
        .unwrap();
        assert!(region(&full, "full-header").is_some());
        assert!(region(&node, "typo").is_none());
        assert!(region(&Value::Null, "header").is_none());
    }

    #[test]
    fn named_capture_validates_threshold_and_colour() {
        let temp = PrivateTemp::create(&std::env::temp_dir()).unwrap();
        let receipt = temp.0.join("focus.json");
        fs::write(&receipt, view(640, 480).to_pretty()).unwrap();
        let parse = |args: &[&str], count| {
            let mut invocation = vec![receipt.to_str().unwrap().to_owned()];
            invocation.extend(args.iter().map(|arg| (*arg).to_owned()));
            named_capture(&invocation).map(|capture| (capture.paint, capture.accepts(count)))
        };
        let settings = ["header", "2", "fF00aA", "255"];
        assert_eq!(
            parse(&settings, 2).unwrap(),
            (Some(([255, 0, 170], 255)), true)
        );
        assert!(!parse(&settings, 1).unwrap().1);
        assert_eq!(parse(&["header", "34560"], 34560).unwrap(), (None, true));
        for invalid in [
            &["header", "0"][..],
            &["header", "34561"],
            &["header", "1", "ff00aa"],
            &["header", "1", "ff00a", "0"],
            &["header", "1", "fg00aa", "0"],
            &["header", "1", "ff00aa", "256"],
            &["header", "1", "ff00aa", "-1"],
        ] {
            assert!(parse(invalid, 2).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn changed_pixels_are_local_to_the_crop() {
        let view = Picture::parse(b"P6 2 1 255\nABCDEF").unwrap();
        let inset = Rect {
            x: 1,
            y: 0,
            w: 1,
            h: 1,
        };
        let crop = |pixels| Picture::parse(pixels).unwrap().crop(inset).unwrap();
        let base = view.pixel(1, 0).unwrap();
        assert_eq!(new_pixels(base, &crop(b"P6 2 1 255\nXYZDEF"), None), 0);
        assert_eq!(new_pixels(base, &crop(b"P6 2 1 255\nABCDEZ"), None), 1);
        assert!(view.crop(Rect { x: 2, ..inset }).is_err());
    }

    #[test]
    fn colour_requires_new_matching_pixels() {
        let paint = Some(([255, 0, 255], 1));
        let clear = [12, 12, 12];
        let near = [254, 1, 254];
        assert_eq!(new_pixels(&near, &near, paint), 0);
        assert_eq!(new_pixels(&clear, &[253, 1, 254], paint), 0);
        assert_eq!(new_pixels(&clear, &near, paint), 1);
    }

    #[test]
    fn hidden_target_cannot_confirm_focus() {
        for (visible, focus, ready) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let view =
                crate::json::object([("visible", visible.into()), ("focused", focus.into())]);
            assert_eq!(focused(&view), ready);
        }
    }

    fn paint(pic: &mut Picture, ys: std::ops::Range<usize>, xs: std::ops::Range<usize>) {
        for y in ys {
            for x in xs.clone() {
                let i = (y * pic.width + x) * 3;
                pic.pixels[i..i + 3].copy_from_slice(&[255, 0, 255]);
            }
        }
    }

    #[test]
    fn freshness_requires_new_sentinel_pixels() {
        let check_sentinel = |frame: &Picture, base: &Picture| {
            super::check_sentinel(
                &capture_crop(frame, PANE_INSET)?,
                &capture_crop(base, PANE_INSET)?,
            )
        };
        let solid = |w, h, v| Picture {
            width: w,
            height: h,
            pixels: vec![v; w * h * 3],
        };
        let mut base = solid(1280, 800, 20);
        assert!(check_sentinel(&base, &solid(640, 480, 0)).is_err());
        assert!(!check_sentinel(&base, &base).unwrap().0);
        paint(&mut base, 130..145, 340..440);
        let mut unrelated = solid(1280, 800, 20);
        paint(&mut unrelated, 130..145, 340..440);
        unrelated.pixels[(200 * 1280 + 500) * 3] = 200;
        let (passed, ev) = check_sentinel(&unrelated, &base).unwrap();
        assert!(!passed && ev.get("new_marker_pixels").and_then(Value::as_u64) == Some(0));
        let mut fresh = solid(1280, 800, 20);
        paint(&mut fresh, 130..145, 340..440);
        let (passed, ev) = check_sentinel(&fresh, &solid(1280, 800, 20)).unwrap();
        assert!(passed && ev.get("new_marker_pixels").and_then(Value::as_u64) == Some(1500));
    }

    #[test]
    fn deadline_kills_tool_and_decode_uses_private_0700_temp() {
        let tmp = PrivateTemp::create(&std::env::temp_dir()).unwrap();
        let dir = tmp.0.clone();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let (png, ppm) = (dir.join("base.png"), dir.join("base.ppm"));
        fs::write(&png, b"").unwrap();
        fs::write(&ppm, b"keep").unwrap();
        let (sh, tmp_ppm) = (Path::new("/bin/sh"), dir.join("99.ppm"));
        let lim = Instant::now() + Duration::from_secs(2);
        assert!(decode_png(&png, sh, &tmp_ppm, lim).is_err());
        assert_eq!(fs::read(&ppm).unwrap(), b"keep");
        let start = Instant::now();
        assert!(
            run_tool(
                sh,
                &["-c", "exec sleep 5"],
                start + Duration::from_millis(120)
            )
            .is_err()
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(tmp);
        assert!(!dir.exists());
    }
}
