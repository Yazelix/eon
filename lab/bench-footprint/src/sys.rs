//! Processes, scratch directories and host facts, the same on Linux and macOS.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Runs `cmd` to completion and returns its stdout, or an error naming the
/// program and the tail of its stderr.
pub fn run(cmd: &mut Command) -> Result<String> {
    let output = cmd
        .output()
        .map_err(|err| format!("cannot run {}: {err}", program(cmd)))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr.trim().chars().rev().take(400).collect();
        let tail: String = tail.chars().rev().collect();
        return Err(format!("{} failed ({}): {tail}", program(cmd), output.status).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Runs `cmd` and reports only whether it exited successfully; a program that
/// cannot start counts as failure.
pub fn succeeds(cmd: &mut Command) -> bool {
    cmd.output().is_ok_and(|output| output.status.success())
}

/// Runs `cmd` and returns its wall time in seconds.
pub fn timed(cmd: &mut Command) -> Result<f64> {
    let start = Instant::now();
    run(cmd)?;
    Ok(start.elapsed().as_secs_f64())
}

fn program(cmd: &Command) -> String {
    let args: Vec<_> = cmd.get_args().take(2).map(OsStr::to_string_lossy).collect();
    format!("{} {}", cmd.get_program().to_string_lossy(), args.join(" "))
}

/// The first `name` on `PATH`, else the first of `fallbacks` that exists
/// (macOS keeps `sysctl` in `/usr/sbin`, which a Nix shell's `PATH` may lack).
pub fn find_program(name: &str, fallbacks: &[&str]) -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    });
    on_path.or_else(|| {
        fallbacks
            .iter()
            .map(PathBuf::from)
            .find(|path| path.is_file())
    })
}

/// Flushes dirty pages so one measurement's writeback does not land in the
/// next one's timing. It cannot drop the page cache, which needs root. On
/// Linux `sync(2)` waits for writeback; on macOS it only schedules it
/// (`MNT_NOWAIT`), a limitation the report's method states.
pub fn sync() -> Result<()> {
    let sync = find_program("sync", &["/bin/sync", "/usr/bin/sync"]).ok_or("no sync program")?;
    run(&mut Command::new(sync)).map(drop)
}

/// A directory under the work directory that [`Scratch::remove`] deletes,
/// read-only Nix store trees included.
pub struct Scratch {
    path: Option<PathBuf>,
}

impl Scratch {
    pub fn new(base: &Path, prefix: &str) -> Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("{prefix}-{}-{n}", std::process::id()));
        fs::create_dir_all(base)?;
        fs::create_dir(&path).map_err(|err| format!("cannot create {}: {err}", path.display()))?;
        Ok(Self { path: Some(path) })
    }

    pub fn path(&self) -> &Path {
        self.path.as_deref().expect("scratch directory is live")
    }

    /// Deletes the directory, reporting a failure instead of leaking it.
    pub fn remove(mut self) -> Result<()> {
        let path = self.path.take().expect("scratch directory is live");
        rm_tree(&path).map_err(|err| format!("cannot remove {}: {err}", path.display()).into())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(path) = self.path.take()
            && let Err(err) = rm_tree(&path)
        {
            eprintln!(
                "[bench-footprint] warning: cannot remove {}: {err}",
                path.display()
            );
        }
    }
}

/// Removes `root` after making its directories writable. Symlinks are never
/// followed, so a link into `/nix/store` keeps its target's mode.
pub fn rm_tree(root: &Path) -> io::Result<()> {
    match make_writable(root) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    }
    fs::remove_dir_all(root)
}

fn make_writable(dir: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(dir)?.file_type().is_dir() {
        return Ok(());
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            make_writable(&entry.path())?;
        }
    }
    Ok(())
}

/// Replaces the home directory with `~` wherever it starts a path (at the
/// start, after whitespace or after `=`, and ending there or at `/`), so a
/// recorded command names no account.
pub fn redact_home(text: &str, home: Option<&str>) -> String {
    let Some(home) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| h.len() > 1)
    else {
        return text.to_owned();
    };
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(home) {
        let after = &rest[at + home.len()..];
        out.push_str(&rest[..at]);
        let starts = out
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == '=');
        let ends = after
            .chars()
            .next()
            .is_none_or(|c| c == '/' || c.is_whitespace());
        let whole = starts && ends;
        out.push_str(if whole { "~" } else { home });
        rest = after;
    }
    out + rest
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ` (Hinnant's civil-from-days).
pub fn now_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

/// The 1, 5 and 15 minute load averages as `uptime` prints them, on Linux
/// and macOS alike, so a report shows how busy the shared machine was.
pub fn load_average() -> Option<String> {
    let out = run(&mut Command::new("uptime")).ok()?;
    let (_, rest) = out.split_once("load average")?;
    Some(rest.split_once(':')?.1.trim().to_owned())
}

#[derive(Serialize)]
pub struct Hardware {
    pub os: String,
    pub arch: String,
    pub cpu: Option<String>,
    pub cpu_count: usize,
    pub ram_gib: Option<f64>,
    pub nix_version: String,
}

/// CPU, memory, OS and Nix version: `/proc` on Linux, `sysctl` on macOS.
pub fn hardware() -> Result<Hardware> {
    let (cpu, ram) = if cfg!(target_os = "macos") {
        (
            sysctl("machdep.cpu.brand_string"),
            sysctl("hw.memsize").and_then(|bytes| bytes.parse::<u64>().ok()),
        )
    } else {
        let field = |file: &str, key: &str| {
            fs::read_to_string(file).ok().and_then(|text| {
                text.lines()
                    .find(|line| line.starts_with(key))
                    .and_then(|line| line.split_once(':'))
                    .map(|(_, value)| value.trim().to_owned())
            })
        };
        let ram = field("/proc/meminfo", "MemTotal").and_then(|kib| {
            kib.trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()
                .map(|kib| kib * 1024)
        });
        (field("/proc/cpuinfo", "model name"), ram)
    };
    let os = run(Command::new("uname").arg("-sr")).map_or_else(
        |_| std::env::consts::OS.to_owned(),
        |out| out.trim().to_owned(),
    );
    Ok(Hardware {
        os,
        arch: std::env::consts::ARCH.to_owned(),
        cpu,
        cpu_count: std::thread::available_parallelism().map_or(1, usize::from),
        ram_gib: ram.map(|bytes| (bytes as f64 / 1_073_741_824.0 * 10.0).round() / 10.0),
        nix_version: run(Command::new("nix").arg("--version"))?.trim().to_owned(),
    })
}

fn sysctl(key: &str) -> Option<String> {
    let sysctl = find_program("sysctl", &["/usr/sbin/sysctl", "/sbin/sysctl"])?;
    let value = run(Command::new(sysctl).args(["-n", key])).ok()?;
    Some(value.trim().to_owned()).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_home_replaces_only_a_real_home() {
        let cmd = "bench-footprint --out-md /home/me/r/f.md --repo /home/mex \
                   --work-dir /mnt/home/me/work --out-json=/home/me/j";
        let want = "bench-footprint --out-md ~/r/f.md --repo /home/mex \
                    --work-dir /mnt/home/me/work --out-json=~/j";
        for (home, want) in [
            (Some("/home/me"), want),
            (Some("/home/me/"), want),
            (Some("/"), cmd),
            (None, cmd),
        ] {
            assert_eq!(redact_home(cmd, home), want, "{home:?}");
        }
    }

    /// A read-only tree holding a link to a read-only directory outside it:
    /// removal succeeds and leaves the link's target and its mode alone.
    #[test]
    fn rm_tree_never_touches_symlink_targets() {
        let base = std::env::temp_dir();
        let outside = Scratch::new(&base, "bench-footprint-test-outside").unwrap();
        let inside = Scratch::new(&base, "bench-footprint-test-inside").unwrap();
        let tree = inside.path().join("store");
        fs::create_dir_all(tree.join("sub")).unwrap();
        std::os::unix::fs::symlink(outside.path(), tree.join("sub/link")).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        for dir in [outside.path().to_owned(), tree.join("sub"), tree.clone()] {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
        }
        inside.remove().unwrap();
        assert_eq!(mode(outside.path()), 0o555);
        outside.remove().unwrap();
    }
}
