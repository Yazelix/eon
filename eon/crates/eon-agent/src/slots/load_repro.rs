use crate::launch::{Failure, io_failure};
use crate::slots::private::{self, Access};
use crate::slots::{SECOND, now_ns};
use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::{fs, thread, time::Duration};

pub(super) const MIN_MEM_AVAILABLE_KIB: u64 = 6 * 1024 * 1024;
const MAX_IO_PSI_AVG60: f64 = 40.0;
const MAX_MEM_PSI_AVG60: f64 = 10.0;
const MAX_SPINNERS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct PolicyState {
    pub quiet_until: u64,
    pub load_hold_until: u64,
    pub pressure_hold_until: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pressure {
    pub mem_available_kib: u64,
    pub io_psi_avg60: f64,
    pub mem_psi_avg60: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    Ordinary,
    LoadRepro,
    QuietExempt,
}

pub(super) fn read_epoch(path: &Path) -> io::Result<u64> {
    let Some(file) = private::lockfile(path, Access::Read, true)? else {
        return Ok(0);
    };
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid {}", path.display()),
        )
    };
    let mut text = String::new();
    file.take(65).read_to_string(&mut text)?;
    let s = text.trim();
    if text.len() > 64 || s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    s.parse().map_err(|_| bad())
}

pub(super) fn read_policy(dir: &Path) -> io::Result<PolicyState> {
    Ok(PolicyState {
        quiet_until: read_epoch(&dir.join("quiet-until"))?,
        load_hold_until: read_epoch(&dir.join("load-hold-until"))?,
        pressure_hold_until: read_epoch(&dir.join("pressure-hold-until"))?,
    })
}

fn parse_psi(text: &str) -> io::Result<f64> {
    text.lines()
        .find_map(|l| {
            l.strip_prefix("some ")?
                .split_ascii_whitespace()
                .find_map(|t| t.strip_prefix("avg60="))?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing PSI some avg60"))
}

pub(super) fn read_proc_pressure_from(proc_root: &Path) -> io::Result<Pressure> {
    let mem = fs::read_to_string(proc_root.join("meminfo"))?;
    let mem_available_kib = mem
        .lines()
        .find_map(|l| {
            l.strip_prefix("MemAvailable:")?
                .split_ascii_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing MemAvailable"))?;
    Ok(Pressure {
        mem_available_kib,
        io_psi_avg60: parse_psi(&fs::read_to_string(proc_root.join("pressure/io"))?)?,
        mem_psi_avg60: parse_psi(&fs::read_to_string(proc_root.join("pressure/memory"))?)?,
    })
}

pub(super) fn read_proc_pressure() -> io::Result<Pressure> {
    read_proc_pressure_from(Path::new("/proc"))
}

pub(super) fn evaluate_admission(
    class: Class,
    now: u64,
    policy: &PolicyState,
    p: Option<&Pressure>,
) -> Result<(), &'static str> {
    if now < policy.pressure_hold_until
        || p.is_some_and(|p| {
            p.mem_available_kib < MIN_MEM_AVAILABLE_KIB
                || p.io_psi_avg60 > MAX_IO_PSI_AVG60
                || p.mem_psi_avg60 > MAX_MEM_PSI_AVG60
        })
    {
        return Err("pressure-safety-floor");
    }
    if now < policy.quiet_until && class != Class::QuietExempt {
        return Err("real-quiet-grant");
    }
    if now < policy.load_hold_until && class != Class::LoadRepro {
        return Err("cpu-load-hold");
    }
    Ok(())
}

type Gate = (AtomicBool, Mutex<(bool, bool, usize)>, Condvar);
struct SpinnerPool(Arc<Gate>, Vec<thread::JoinHandle<()>>);

impl SpinnerPool {
    fn new(count: usize) -> Self {
        let gate = Arc::new((
            AtomicBool::new(false),
            Mutex::new((true, false, 0)),
            Condvar::new(),
        ));
        let threads = (0..count)
            .map(|_| {
                let g = Arc::clone(&gate);
                thread::spawn(move || {
                    let _ = rustix::process::setpriority_process(None, 19);
                    let mut acc = 1u64;
                    loop {
                        if g.0.load(Ordering::Acquire) {
                            for _ in 0..4096 {
                                acc = acc.wrapping_mul(6364136223846793005).wrapping_add(1);
                            }
                            std::hint::black_box(acc);
                            continue;
                        }
                        let mut st = g.1.lock().unwrap_or_else(|e| e.into_inner());
                        if st.1 {
                            break;
                        }
                        if st.0 {
                            st.2 += 1;
                            g.2.notify_all();
                            while st.0 && !st.1 {
                                st = g.2.wait(st).unwrap_or_else(|e| e.into_inner());
                            }
                            st.2 -= 1;
                            g.2.notify_all();
                        }
                    }
                })
            })
            .collect();
        Self(gate, threads)
    }

    fn set_paused(&self, paused: bool) {
        if self.1.is_empty() {
            return;
        }
        if paused {
            self.0.0.store(false, Ordering::Release);
        }
        let mut st = self.0.1.lock().unwrap_or_else(|e| e.into_inner());
        st.0 = paused;
        if !paused {
            self.0.0.store(true, Ordering::Release);
            self.0.2.notify_all();
        }
        while !st.1
            && if paused {
                st.2 < self.1.len()
            } else {
                st.2 > 0
            }
        {
            st = self.0.2.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for SpinnerPool {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Release);
        {
            let mut st = self.0.1.lock().unwrap_or_else(|e| e.into_inner());
            st.1 = true;
            self.0.2.notify_all();
        }
        for h in self.1.drain(..) {
            let _ = h.join();
        }
    }
}

fn supervise_loop(
    spinners: usize,
    poll: Duration,
    mut is_done: impl FnMut() -> io::Result<Option<u8>>,
    mut observe: impl FnMut() -> io::Result<(u64, PolicyState, Pressure)>,
    mut on_transition: impl FnMut(bool),
) -> Result<u8, Failure> {
    let pool = SpinnerPool::new(spinners);
    let mut paused = true;
    loop {
        if let Some(code) = is_done().map_err(io_failure)? {
            return Ok(code);
        }
        let want = !observe().is_ok_and(|(now, pol, p)| {
            evaluate_admission(Class::LoadRepro, now, &pol, Some(&p)).is_ok()
        });
        if want != paused {
            pool.set_paused(want);
            paused = want;
            on_transition(paused);
        }
        if !poll.is_zero() {
            thread::sleep(poll);
        }
    }
}

fn help(program: &str) -> String {
    format!(
        "Fleet/experimental (hidden from user help).\n\
         Usage: {program} load-repro check --dir DIR [--class ordinary|load-repro|quiet-exempt] [--cwd DIR] [--now EPOCH] [--proc-root DIR]\n       \
                {program} load-repro run --dir DIR [--spinners N|auto] [--poll-ms MS] [--admitted] -- COMMAND..."
    )
}

fn next_arg<'a>(r: &mut &'a [String], usage: &str) -> Result<&'a str, Failure> {
    let (v, t) = r.split_first().ok_or_else(|| (2, usage.to_owned()))?;
    *r = t;
    Ok(v)
}

pub(crate) fn cli(args: &[String], program: &str) -> Result<u8, Failure> {
    let usage = help(program);
    if matches!(args, [f] if f == "--help" || f == "-h") {
        println!("{usage}");
        return Ok(0);
    }
    let Some((sub, mut rest)) = args.split_first() else {
        return Err((2, usage));
    };
    let (mut dir, mut class, mut cwd, mut now, mut proc_root) =
        (None, Class::LoadRepro, None, None, PathBuf::from("/proc"));
    let (mut spinners, mut poll_ms, mut admitted, mut argv) = (0usize, 500u64, false, &[][..]);
    while let Some((arg, tail)) = rest.split_first() {
        rest = tail;
        match (sub.as_str(), arg.as_str()) {
            (_, "--dir") => dir = Some(PathBuf::from(next_arg(&mut rest, &usage)?)),
            ("check", "--class") => {
                class = match next_arg(&mut rest, &usage)? {
                    "ordinary" => Class::Ordinary,
                    "load-repro" => Class::LoadRepro,
                    "quiet-exempt" => Class::QuietExempt,
                    _ => return Err((2, usage)),
                }
            }
            ("check", "--cwd") => cwd = Some(next_arg(&mut rest, &usage)?.to_owned()),
            ("check", "--now") => {
                now = Some(
                    next_arg(&mut rest, &usage)?
                        .parse()
                        .map_err(|_| (2, usage.clone()))?,
                )
            }
            (_, "--proc-root") => proc_root = PathBuf::from(next_arg(&mut rest, &usage)?),
            ("run", "--admitted") => admitted = true,
            ("run", "--spinners") => {
                spinners = match next_arg(&mut rest, &usage)? {
                    "auto" => thread::available_parallelism()
                        .map_or(1, usize::from)
                        .min(MAX_SPINNERS),
                    raw => raw
                        .parse()
                        .ok()
                        .filter(|n| *n <= MAX_SPINNERS)
                        .ok_or_else(|| (2, usage.clone()))?,
                }
            }
            ("run", "--poll-ms") => {
                poll_ms = next_arg(&mut rest, &usage)?
                    .parse()
                    .ok()
                    .filter(|m| (50..=5_000).contains(m))
                    .ok_or_else(|| (2, usage.clone()))?
            }
            ("run", "--") if rest.first().is_some_and(|w| !w.is_empty()) => {
                argv = rest;
                break;
            }
            _ => return Err((2, usage)),
        }
    }
    let dir = dir.ok_or_else(|| (2, usage.clone()))?;
    let observe = || {
        Ok((
            now.unwrap_or_else(|| now_ns() / SECOND),
            read_policy(&dir)?,
            read_proc_pressure_from(&proc_root)?,
        ))
    };
    if sub == "check" {
        let (ts, pol, p) = observe().map_err(|e: io::Error| (2, e.to_string()))?;
        let prio = class == Class::Ordinary
            && super::quiet::is_quarry_cwd(&Default::default(), &dir, cwd.as_deref());
        let eff = if prio { Class::QuietExempt } else { class };
        if let Err(reason) = evaluate_admission(eff, ts, &pol, Some(&p)) {
            let _ = writeln!(io::stderr(), "{program} load-repro: held ({reason})");
            return Ok(1);
        }
        return Ok(0);
    }
    if sub != "run" || argv.is_empty() {
        return Err((2, usage));
    }
    if !admitted {
        let (ts, pol, p) = observe().map_err(|e: io::Error| (2, e.to_string()))?;
        if let Err(reason) = evaluate_admission(Class::LoadRepro, ts, &pol, Some(&p)) {
            return Err((75, format!("held: {reason}")));
        }
    }
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .spawn()
        .map_err(io_failure)?;
    supervise_loop(
        spinners,
        Duration::from_millis(poll_ms),
        || {
            child.try_wait().map(|s| {
                s.map(|st| {
                    st.code()
                        .unwrap_or_else(|| 128 + st.signal().unwrap_or_default())
                        as u8
                })
            })
        },
        observe,
        |_| {},
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::os::unix::fs::symlink;

    const GREEN: Pressure = Pressure {
        mem_available_kib: MIN_MEM_AVAILABLE_KIB,
        io_psi_avg60: MAX_IO_PSI_AVG60,
        mem_psi_avg60: MAX_MEM_PSI_AVG60,
    };

    fn ps(q: u64, l: u64, p: u64) -> PolicyState {
        PolicyState {
            quiet_until: q,
            load_hold_until: l,
            pressure_hold_until: p,
        }
    }

    fn pr(mem: u64, io: f64, mp: f64) -> Pressure {
        Pressure {
            mem_available_kib: mem,
            io_psi_avg60: io,
            mem_psi_avg60: mp,
        }
    }

    #[test]
    fn admission_matrix_enforces_eon_c43_and_exact_boundaries() {
        let (floor, quiet, cpu) = (
            Err("pressure-safety-floor"),
            Err("real-quiet-grant"),
            Err("cpu-load-hold"),
        );
        let m = MIN_MEM_AVAILABLE_KIB;
        let cases = [
            (ps(0, 0, 0), GREEN, [Ok(()), Ok(()), Ok(())]),
            (ps(200, 0, 0), GREEN, [quiet, quiet, Ok(())]),
            (ps(0, 200, 0), GREEN, [cpu, Ok(()), cpu]),
            (ps(0, 0, 200), GREEN, [floor; 3]),
            (ps(0, 0, 0), pr(m - 1, 40.0, 10.0), [floor; 3]),
            (ps(0, 0, 0), pr(m, 40.1, 10.0), [floor; 3]),
            (ps(0, 0, 0), pr(m, 40.0, 10.1), [floor; 3]),
        ];
        for (pol, p, want) in cases {
            for (c, exp) in [Class::Ordinary, Class::LoadRepro, Class::QuietExempt]
                .into_iter()
                .zip(want)
            {
                assert_eq!(evaluate_admission(c, 100, &pol, Some(&p)), exp, "{c:?}");
            }
        }
        assert_eq!(
            evaluate_admission(Class::Ordinary, 100, &ps(0, 0, 0), None),
            Ok(())
        );
    }

    #[test]
    fn read_epoch_is_fail_closed_on_malformed_symlink_and_dir() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("policy");
        assert_eq!(read_epoch(&file).unwrap(), 0);
        fs::write(&file, "12345\n").unwrap();
        assert_eq!(read_epoch(&file).unwrap(), 12345);
        for bad in ["", "  \n", "-1", "+1", "abc", "18446744073709551616"] {
            fs::write(&file, bad).unwrap();
            assert_eq!(
                read_epoch(&file).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        fs::write(&file, "1".repeat(65)).unwrap();
        assert_eq!(
            read_epoch(&file).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let target = dir.path().join("target");
        fs::write(&target, "42\n").unwrap();
        symlink(&target, dir.path().join("link")).unwrap();
        assert!(read_epoch(&dir.path().join("link")).is_err());
        fs::create_dir(dir.path().join("sub")).unwrap();
        assert!(read_epoch(&dir.path().join("sub")).is_err());
    }

    #[test]
    fn spinner_lifecycle_pauses_resumes_and_fails_closed_deterministically() {
        let idle_pool = SpinnerPool::new(1);
        assert!(!idle_pool.0.0.load(Ordering::Acquire));
        drop(idle_pool);
        let low = pr(5 * 1024 * 1024, 0.0, 0.0);
        let steps = std::cell::RefCell::new(VecDeque::from([
            Ok((90, ps(200, 0, 0), GREEN)),
            Ok((100, ps(0, 160, 0), GREEN)),
            Ok((110, ps(200, 170, 0), GREEN)),
            Ok((210, ps(200, 270, 0), GREEN)),
            Ok((220, ps(0, 0, 0), low)),
            Ok((230, ps(0, 0, 0), GREEN)),
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "proc")),
        ]));
        let mut flips = Vec::new();
        let code = supervise_loop(
            2,
            Duration::ZERO,
            || Ok(steps.borrow().is_empty().then_some(42)),
            || steps.borrow_mut().pop_front().unwrap(),
            |p| flips.push(p),
        )
        .unwrap();
        assert_eq!(code, 42);
        assert_eq!(flips, [false, true, false, true, false, true]);
    }

    #[test]
    fn live_proc_boundary_and_cli_fail_closed() {
        let p = read_proc_pressure().unwrap();
        assert!(p.mem_available_kib > 0 && p.io_psi_avg60 >= 0.0 && p.mem_psi_avg60 >= 0.0);
        assert!(help("eon agent").starts_with("Fleet/experimental (hidden from user help)."));
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().display().to_string();
        let miss = dir.path().join("missing").display().to_string();
        let run = |xs: &[&str]| {
            cli(
                &xs.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
                "rota",
            )
        };
        assert_eq!(
            run(&["check", "--dir", &d, "--proc-root", &miss])
                .unwrap_err()
                .0,
            2
        );
        fs::write(dir.path().join("quiet-until"), "9999999999\n").unwrap();
        assert_eq!(
            run(&["run", "--dir", &d, "--spinners", "1", "--", "true"])
                .unwrap_err()
                .0,
            75
        );
        assert_eq!(
            run(&[
                "run",
                "--admitted",
                "--dir",
                &d,
                "--spinners",
                "1",
                "--",
                "true"
            ])
            .unwrap(),
            0
        );
        assert_eq!(
            run(&[
                "run",
                "--admitted",
                "--dir",
                &d,
                "--proc-root",
                &miss,
                "--spinners",
                "1",
                "--",
                "true"
            ])
            .unwrap(),
            0
        );
    }

    #[test]
    fn ordinary_under_priority_root_bypasses_quiet_hold_only() {
        let dir = tempfile::tempdir().unwrap();
        let (st, pr) = (dir.path().join("st"), dir.path().join("pr"));
        fs::create_dir_all(pr.join("pressure")).unwrap();
        fs::create_dir_all(&st).unwrap();
        let wproc = |mem: u64| {
            let ok = "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n";
            fs::write(pr.join("meminfo"), format!("MemAvailable: {mem} kB\n")).unwrap();
            fs::write(pr.join("pressure/io"), ok).unwrap();
            fs::write(pr.join("pressure/memory"), ok).unwrap();
        };
        wproc(8 * 1024 * 1024);
        fs::write(st.join("quiet-until"), "200\n").unwrap();
        let (sd, pd) = (st.display(), pr.display());
        let chk = |cwd: &str| {
            let s =
                format!("check --dir {sd} --class ordinary --cwd {cwd} --now 100 --proc-root {pd}");
            let a: Vec<String> = s.split_whitespace().map(Into::into).collect();
            cli(&a, "rota").unwrap()
        };
        assert_eq!(chk("/work/quarry/app"), 1);
        fs::write(st.join("priority-roots"), "/work/quarry\n").unwrap();
        assert!(chk("/work/quarry/app") == 0 && chk("/work/quarry-neighbor/app") == 1);
        for f in ["load-hold-until", "pressure-hold-until"] {
            fs::write(st.join(f), "200\n").unwrap();
            assert_eq!(chk("/work/quarry/app"), 1, "{f}");
            fs::remove_file(st.join(f)).unwrap();
        }
        wproc(5 * 1024 * 1024);
        assert_eq!(chk("/work/quarry/app"), 1);
    }
}
