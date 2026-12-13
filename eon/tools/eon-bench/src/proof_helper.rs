//! Bounded capture oracle and pane wait helper for installed-proof matrices.

use crate::{
    json::Value,
    launcher::OutputSize,
    picture::{PANE_INSET, Picture, dominant_color},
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

type Result<T> = std::result::Result<T, String>;

const CAPTURE_LIMIT: Duration = Duration::from_secs(10);
const PANE_CALL_LIMIT: Duration = Duration::from_secs(5);
const USAGE: &str = "\
usage: eon-bench proof-helper capture-wait OUT BASELINE
       eon-bench proof-helper wait-pane WINDOW PANE SUBSTR";

struct PrivateTemp(PathBuf);

impl PrivateTemp {
    fn create() -> std::io::Result<Self> {
        let mut nonce = [0u8; 8];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let id = u64::from_ne_bytes(nonce);
        let dir = std::env::temp_dir().join(format!("eon-proof-{}-{id:016x}", std::process::id()));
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
        [sub, out, baseline] if sub == "capture-wait" => {
            capture_wait(Path::new(out), Path::new(baseline))
        }
        [sub, window, pane, needle] if sub == "wait-pane" => wait_pane(window, pane, needle),
        _ => {
            eprintln!("{USAGE}");
            Ok(2)
        }
    }
}

fn run_tool(program: &Path, args: &[&str], deadline: Instant) -> Result<Vec<u8>> {
    if Instant::now() >= deadline {
        return Err(format!("{} timed out", program.display()));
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
    };
    let out = eon_process::run(&mut cmd, &limits)
        .map_err(|e| format!("{} failed: {e:?}", program.display()))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "{}: {} ({})",
        program.display(),
        err.trim(),
        out.status
    ))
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

fn capture_wait(out: &Path, baseline: &Path) -> Result<i32> {
    if !cfg!(target_os = "linux") {
        return Err("proof-helper capture-wait requires Linux/Sway".into());
    }
    interrupt::install()?;
    let deadline = Instant::now() + CAPTURE_LIMIT;
    let magick_os = std::env::var_os("EON_BENCH_MAGICK")
        .ok_or("missing EON_BENCH_MAGICK (use the Nix bench package)")?;
    let magick = Path::new(&magick_os);
    let tmp = PrivateTemp::create().map_err(|e| e.to_string())?;
    let raster = tmp.0.join("frame.ppm");
    let base = decode_png(baseline, magick, &raster, deadline)?;
    let out_arg = out.to_str().ok_or("non-UTF-8 PNG path")?;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        interrupt::check()?;
        let frame = match run_tool(Path::new("grim"), &["-t", "png", out_arg], deadline)
            .and_then(|_| decode_png(out, magick, &raster, deadline))
        {
            Err(_) if Instant::now() >= deadline => break,
            result => result?,
        };
        let (passed, evidence) = check_sentinel(&frame, &base)?;
        if passed && Instant::now() < deadline {
            print!("{}", evidence.to_pretty());
            return Ok(0);
        }
        last = evidence;
    }
    Err(format!(
        "{} did not show new sentinel pixels within {}s: {}",
        out.display(),
        CAPTURE_LIMIT.as_secs(),
        last.to_pretty().trim()
    ))
}

fn check_sentinel(frame: &Picture, base: &Picture) -> Result<(bool, Value)> {
    let (w, h) = (
        OutputSize::DEFAULT.width as usize,
        OutputSize::DEFAULT.height as usize,
    );
    for (label, pic) in [("baseline", base), ("capture", frame)] {
        if (pic.width, pic.height) != (w, h) {
            return Err(format!(
                "{label} is {}x{}, expected {w}x{h}",
                pic.width, pic.height
            ));
        }
    }
    let (frame_inset, base_inset) = (frame.crop(PANE_INSET)?, base.crop(PANE_INSET)?);
    let [frame_px, base_px] = [&frame_inset, &base_inset].map(|p| p.as_chunks::<3>().0);
    let marker = |p: &[u8; 3]| p[0] >= 160 && p[1] <= 96 && p[2] >= 160;
    let new_marker = frame_px
        .iter()
        .zip(base_px)
        .filter(|&(f, b)| marker(f) && !marker(b))
        .count();
    let (_, bg) = dominant_color(&frame_inset)?;
    let non_bg = (frame_px.len() - bg) as f64 / frame_px.len() as f64;
    let inset = [PANE_INSET.x, PANE_INSET.y, PANE_INSET.w, PANE_INSET.h]
        .map(|n| u64::from(n).into())
        .to_vec();
    Ok((
        non_bg > 0.002 && new_marker >= 64,
        crate::json::object([
            ("inset", Value::Array(inset)),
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
        let tmp = PrivateTemp::create().unwrap();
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
