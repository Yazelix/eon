//! EON-C43 host observations and the clear interval that every waiter shares.

use super::{ADMISSION_LOCK_TIMEOUT, Gate, SlotPolicy, err};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs::File, io, io::Read, path::Path, time::Duration};

// `stat` grows with CPUs and interrupts; the other files stay far smaller.
const MAX_PROC_BYTES: u64 = 4 * 1024 * 1024;
/// Room for the largest `ClearSpan` as a state field and the mark after it, reserved at enqueue.
pub(super) const CLEAR_SPAN_HEADROOM: usize = 320;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sample {
    /// Boot clock before the files, rounded down, and after them, rounded up: no interval is short.
    pub(super) at_ms: u64,
    pub(super) done_ms: u64,
    /// One-minute average: it decays for a minute or more after work ends and names no job.
    pub(super) load: f64,
    pub(super) cpus: u32,
    pub(super) total_kib: u64,
    pub(super) available_kib: u64,
    pub(super) memory_pressure: f64,
    pub(super) io_pressure: f64,
}

impl Sample {
    /// Reads the procfs mounted at `proc`; `clock` is the boot clock. Every observation is required,
    /// and a stall such as a suspend makes them all too old to use.
    pub(super) fn read(
        proc: &Path,
        clock: impl Fn() -> io::Result<Duration>,
    ) -> Result<Self, String> {
        let now = || clock().map_err(|e| format!("boot clock: {e}"));
        let at = now()?;
        let (total_kib, available_kib) = observe(proc, "meminfo", parse_memory)?;
        let mut sample = Self {
            at_ms: at.as_millis() as u64,
            done_ms: 0,
            load: observe(proc, "loadavg", parse_load)?,
            cpus: observe(proc, "stat", parse_cpus)?,
            total_kib,
            available_kib,
            memory_pressure: observe(proc, "pressure/memory", parse_pressure)?,
            io_pressure: observe(proc, "pressure/io", parse_pressure)?,
        };
        let done = now()?;
        sample.done_ms = done.as_nanos().div_ceil(1_000_000) as u64;
        let fresh = (at..=at + ADMISSION_LOCK_TIMEOUT).contains(&done);
        fresh.then_some(sample).ok_or("host sample stalled".into())
    }

    /// Reason codes of the conditions that are not clear.
    pub(super) fn over_limits(&self, p: &SlotPolicy) -> Vec<&'static str> {
        let percent = self.available_kib as f64 * 100.0 / self.total_kib as f64;
        let floor_kib = p.min_available_memory_mib.saturating_mul(1024);
        // One division of the kernel's whole hundredths rounds as the limit's decimal text does.
        let load_per_cpu = (self.load * 100.0).round() / (100.0 * f64::from(self.cpus));
        let pressed = self.memory_pressure >= p.max_memory_pressure_percent;
        let clear = [
            ("load", load_per_cpu < p.max_load_per_cpu),
            ("memory_percent", percent >= p.min_available_memory_percent),
            ("memory_floor", self.available_kib >= floor_kib),
            ("memory_pressure", !pressed),
            ("io_pressure", self.io_pressure < p.max_io_pressure_percent),
        ];
        clear.iter().filter(|c| !c.1).map(|c| c.0).collect()
    }
}

/// Unbroken clear samples of all waiters, under the policy values they were judged by.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct ClearSpan {
    boot_id: String,
    since_ms: u64,
    seen_ms: u64,
    limits: [f64; 6],
}

/// The gate for one sample, `None` when it could not be read, and the span that replaces `last`.
pub(super) fn judge(
    sample: Option<&Sample>,
    policy: &SlotPolicy,
    boot_id: &str,
    last: Option<&ClearSpan>,
) -> (Gate, Option<ClearSpan>) {
    let sample = match sample {
        None => return (Gate::Unknown, None),
        Some(sample) if !sample.over_limits(policy).is_empty() => return (Gate::Held, None),
        Some(_) if policy.guard_clear_seconds == 0 => return (Gate::Clear, None),
        Some(sample) => sample,
    };
    // The poll period is here because it sets the gap: a longer one must not revive an old span.
    let limits = [
        policy.max_load_per_cpu,
        policy.min_available_memory_percent,
        policy.min_available_memory_mib as f64,
        policy.max_memory_pressure_percent,
        policy.max_io_pressure_percent,
        policy.poll_seconds as f64,
    ];
    // Time nobody watched is not known to be clear; one late poll and one lock wait are normal.
    let gap_s =
        (policy.poll_seconds.saturating_mul(2)).saturating_add(ADMISSION_LOCK_TIMEOUT.as_secs());
    let unbroken = |last: &&ClearSpan| {
        // Rounded up, the last end can lie 1 ms after a start that follows at once.
        let gap_ms = (sample.at_ms + 1).checked_sub(last.seen_ms);
        last.boot_id == boot_id
            && last.limits == limits
            && last.since_ms <= last.seen_ms
            && gap_ms.is_some_and(|gap| gap.saturating_sub(1) <= gap_s.saturating_mul(1000))
    };
    let last = last.filter(unbroken);
    // From the end of the first sample to the start of this one: only that time is known clear.
    let since_ms = last.map_or(sample.done_ms, |last| last.since_ms);
    let clear_ms = sample.at_ms.saturating_sub(since_ms);
    let clear = clear_ms >= policy.guard_clear_seconds.saturating_mul(1000);
    let span = ClearSpan {
        boot_id: boot_id.into(),
        since_ms,
        seen_ms: sample.done_ms,
        limits,
    };
    ([Gate::Held, Gate::Clear][usize::from(clear)], Some(span))
}

fn observe<T>(proc: &Path, name: &str, parse: fn(&str) -> Option<T>) -> Result<T, String> {
    let (path, mut text) = (proc.join(name), String::new());
    File::open(&path)
        .and_then(|file| file.take(MAX_PROC_BYTES + 1).read_to_string(&mut text))
        .map_err(|error| err(&path, error))?;
    if text.len() as u64 > MAX_PROC_BYTES {
        return Err(err(&path, "too large"));
    }
    // Without its last newline the file was cut.
    let whole = text.strip_suffix('\n').and_then(parse);
    whole.ok_or_else(|| err(&path, "malformed"))
}

/// What follows `key` on the only line that starts with it.
fn record<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut found = text.lines().filter_map(|line| line.strip_prefix(key));
    found.next().filter(|_| found.next().is_none())
}

/// Digits and a point, without the exponents, signs and names that Rust reads too.
fn number(text: &str) -> Option<f64> {
    let plain = text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    text.parse().ok().filter(|n: &f64| plain && n.is_finite())
}

fn parse_load(text: &str) -> Option<f64> {
    let mut fields = record(text, "")?.split(' ');
    let mut next = || number(fields.next()?);
    let (load, _five, _fifteen) = (next()?, next()?, next()?);
    let (running, total) = fields.next()?.split_once('/')?;
    let mut counts = [running, total, fields.next()?].into_iter();
    let whole = counts.all(|count| count.parse::<u64>().is_ok()) && fields.next().is_none();
    whole.then_some(load)
}

/// Online CPUs of the host; `available_parallelism` would follow this process's affinity.
fn parse_cpus(text: &str) -> Option<u32> {
    let mut cpus = BTreeSet::new();
    let lines = text.lines().filter_map(|line| line.strip_prefix("cpu"));
    // The line of all CPUs has a space here. Each other one holds its number and ten counters.
    for line in lines.filter(|line| !line.starts_with(' ')) {
        let fields: Option<Vec<u64>> = line.split(' ').map(|field| field.parse().ok()).collect();
        let fields = fields.filter(|fields| fields.len() > 10)?;
        if !cpus.insert(u32::try_from(fields[0]).ok()?) {
            return None;
        }
    }
    u32::try_from(cpus.len()).ok().filter(|count| *count > 0)
}

fn parse_memory(text: &str) -> Option<(u64, u64)> {
    let kib = |key| {
        let field = record(text, key)?.strip_prefix(':')?.strip_suffix(" kB")?;
        field.trim_start().parse::<u64>().ok()
    };
    let (total, available) = (kib("MemTotal")?, kib("MemAvailable")?);
    (total > 0 && available <= total).then_some((total, available))
}

fn parse_pressure(text: &str) -> Option<f64> {
    let mut fields = record(text, "some")?.strip_prefix(' ')?.split(' ');
    let mut next = |key: &str| number(fields.next()?.strip_prefix(key)?);
    let average = next("avg10=").filter(|average| *average <= 100.0)?;
    let _rest = (next("avg60=")?, next("avg300=")?, next("total=")?);
    fields.next().is_none().then_some(average)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::fs;

    const GIB: u64 = 1024 * 1024;

    pub(in crate::slots) fn calm(at_ms: u64) -> Sample {
        Sample {
            at_ms,
            done_ms: at_ms,
            load: 1.0,
            cpus: 16,
            total_kib: 40 * GIB,
            available_kib: 20 * GIB,
            memory_pressure: 0.0,
            io_pressure: 0.0,
        }
    }

    #[test]
    fn a_host_is_read_whole_or_refused_with_the_file_that_failed() {
        let root = TempDir::new();
        fs::create_dir(root.join("pressure")).unwrap();
        let load = "2.80 6.23 7.97 6/3646 897610\n";
        let stat = "cpu  9 0 5 80 0 0 0 0 0 0\ncpu0 4 0 2 40 0 0 0 0 0 0\ncpu2 5 0 3 40 0 0 0 0 0 0\nintr 7 0\n";
        let memory = "MemTotal:       32560008 kB\nMemFree:         2387432 kB\nMemAvailable:   19928708 kB\n";
        let psi = "some avg10=0.14 avg60=0.03 avg300=0.00 total=347\nfull avg10=0.10 avg60=0.02 avg300=0.00 total=3\n";
        let io = &psi.replace("0.14", "77.25");
        let bad_memory = [
            "MemTotal: 9 kB\nMemFree: 5 kB",
            "MemAvailable: 5 kB",
            "MemTotal: 0 kB\nMemAvailable: 0 kB",
            "MemTotal: 4 kB\nMemAvailable: 5 kB",
            "MemTotal: 9 MB\nMemAvailable: 5 MB",
            "MemTotal: 9 kB\nMemTotal: 9 kB\nMemAvailable: 5 kB",
            "MemTotal: 9 kB\nMemAvailable: 5 kB\nMemAvailable",
            "MemTotal: 9 kB\nMemAvailable: 5",
        ];
        let bad_psi = [
            "full avg10=0 avg60=0 avg300=0 total=0",
            "some avg10=0.14",
            "some avg60=0 avg10=0 avg300=0 total=0",
            "some avg10=x avg60=0 avg300=0 total=0",
            "some avg10=101 avg60=0 avg300=0 total=0",
            "some avg10=0 avg10=77 avg300=0 total=0",
            "some avg10=0 avg60=0 avg300=0 total=x",
            "some avg10=0 avg60=0 avg300=0 total=0 avg10=77",
            "some avg10=0 avg60=0 avg300=0 total=0\nsome avg10=77 avg60=0 avg300=0 total=0",
            "some avg10=0 avg60=0 avg300=0 total=0\nsome",
        ];
        let bad_load = [
            &["1", "nan 1 1 1/1 1", "inf 1 1 1/1 1", "-1 1 1 1/1 1"][..],
            &["1e-9 1 1 1/1 1", "1 x 1 1/1 1", "1 1 1 x 1", "1 1 1 1/1"],
            &["1 1 1 1/x 1", "1 1 1 1/1 1 1", "1 1 1 1/1 1\n1"],
        ]
        .concat();
        let bad_stat = [
            "cpu  9 0 5 80 0 0 0 0 0 0\nintr 7",
            "cpu0 4 0 2 40 0 0 0 0 0 0\ncpu0 4 0 2 40 0 0 0 0 0 0",
            "cpux 4 0 2 40 0 0 0 0 0 0",
            "cpu0 4 0 2 40 0 0 0 0 0 0\ncpu1",
            "cpu0 4 0 2 40 0 0 0 0 0 0\ncpu4294967296 4 0 2 40 0 0 0 0 0 0",
            "cpu0 4 0 2 40 0 0 0 0 0",
            "cpu0 4 0 2 40 0 0 0 0 0 x",
        ];
        let files: [(&str, &str, &[&str]); 5] = [
            ("loadavg", load, &bad_load),
            ("stat", stat, &bad_stat),
            ("meminfo", memory, &bad_memory),
            ("pressure/memory", psi, &bad_psi),
            ("pressure/io", io, &bad_psi),
        ];
        for (name, text, _) in files {
            fs::write(root.join(name), text).unwrap();
        }
        // The clock stands at 1 ns for the first reading and at `stall` for the second.
        for (stall, times) in [(2_000_000_001, Some((0, 2_001))), (2_000_000_002, None)] {
            let clock = std::cell::Cell::new(1);
            let read = Sample::read(&root, || Ok(Duration::from_nanos(clock.replace(stall))));
            assert_eq!(read.ok().map(|s| (s.at_ms, s.done_ms)), times);
        }
        let read = Sample::read(&root, crate::platform::boot_time).unwrap();
        let expected = Sample {
            at_ms: read.at_ms,
            done_ms: read.done_ms,
            load: 2.8,
            cpus: 2,
            total_kib: 32_560_008,
            available_kib: 19_928_708,
            memory_pressure: 0.14,
            io_pressure: 77.25,
        };
        assert!(read.at_ms > 0 && read == expected, "{read:?}");
        let refuses = |name: &str, why: &str| {
            let error = Sample::read(&root, || Ok(Duration::ZERO)).expect_err(name);
            assert!(error.contains(name) && error.contains(why), "{error}");
        };
        let oversized = " ".repeat(MAX_PROC_BYTES as usize + 1);
        for (name, text, malformed) in files {
            let path = root.join(name);
            // Without its last newline the good text is a cut file.
            let cut = ["".into(), "\n".into(), text.trim_end().into()];
            for broken in malformed.iter().map(|row| format!("{row}\n")).chain(cut) {
                fs::write(&path, broken).unwrap();
                refuses(name, "malformed");
            }
            fs::write(&path, &oversized).unwrap();
            refuses(name, "too large");
            fs::write(&path, b"\xff").unwrap();
            refuses(name, "UTF-8");
            fs::remove_file(&path).unwrap();
            refuses(name, "");
            // A directory opens but cannot be read, for root too.
            fs::create_dir(&path).unwrap();
            refuses(name, "");
            fs::remove_dir(&path).unwrap();
            fs::write(&path, text).unwrap();
        }
        // A kernel without PSI has no such directory.
        fs::remove_dir_all(root.join("pressure")).unwrap();
        refuses("pressure", "");
    }

    #[test]
    fn load_and_pressure_stay_below_their_limits_and_memory_meets_both_floors() {
        type Set = fn(&mut Sample, f64);
        let policy = crate::fixtures::inputs().slot_policy;
        let (below, met) = ([true, false, false], [false, true, true]);
        let percent: Set = |s, kib| s.available_kib = kib as u64;
        let floor: Set = |s, kib| (s.total_kib, s.available_kib) = (10 * GIB, kib as u64);
        let (memory, io): (Set, Set) = (|s, v| s.memory_pressure = v, |s, v| s.io_pressure = v);
        let rows: [(&str, Set, f64, f64, [bool; 3]); 5] = [
            ("load", |s, v| s.load = v, 12.0, 0.01, below),
            ("memory_percent", percent, 8_388_608.0, 1.0, met),
            ("memory_floor", floor, 4_194_304.0, 1.0, met),
            ("memory_pressure", memory, 10.0, 0.01, below),
            ("io_pressure", io, 50.0, 0.01, below),
        ];
        for (code, set, on, step, clear) in rows {
            for (value, clear) in [on - step, on, on + step].into_iter().zip(clear) {
                let mut sample = calm(1);
                set(&mut sample, value);
                let expected = if clear { vec![] } else { vec![code] };
                assert_eq!(sample.over_limits(&policy), expected, "{code} {value}");
            }
        }
        // As a product the first limit is 7.5600000000000005. An idle host is below any limit.
        for (limit, load, expected) in [(0.63, 7.56, vec!["load"]), (0.000_000_01, 0.0, vec![])] {
            let (mut policy, mut sample) = (policy.clone(), calm(1));
            (policy.max_load_per_cpu, sample.cpus, sample.load) = (limit, 12, load);
            assert_eq!(sample.over_limits(&policy), expected, "{limit}");
        }
    }

    #[test]
    fn only_an_unbroken_span_under_the_same_policy_opens_the_gate() {
        let policy = crate::fixtures::inputs().slot_policy;
        let at = |at_ms, last| judge(Some(&calm(at_ms)), &policy, "boot", last);
        let (first, start) = at(1_000, None);
        let (second, span) = at(11_000, start.as_ref());
        let (third, span) = at(20_000, span.as_ref());
        assert_eq!([first, second, third], [Gate::Held; 3]);
        let last = span.unwrap();
        // Samples of 2 s: at 21 s the host is known clear for 18 s, from the end of the first one.
        let mut span = None;
        for (second, clear) in [(1, false), (11, false), (21, false), (31, true)] {
            let mut slow = calm(second * 1_000);
            slow.done_ms += 2_000;
            let judged = judge(Some(&slow), &policy, "boot", span.as_ref());
            assert_eq!(judged.0 == Gate::Clear, clear, "{second}");
            span = judged.1;
        }
        let resumed = |last: &ClearSpan, policy: &SlotPolicy, sample: &Sample| {
            let (gate, span) = judge(Some(sample), policy, "boot", Some(last));
            assert_eq!(span.as_ref().unwrap().seen_ms, 21_000);
            (gate == Gate::Clear, span.unwrap().since_ms)
        };
        let (kept, anew) = ((true, 1_000), (false, 21_000));
        // The host's own size is no policy value.
        let mut resized = calm(21_000);
        (resized.cpus, resized.total_kib) = (8, 48 * GIB);
        assert_eq!(resumed(&last, &policy, &resized), kept);
        let spans: [(_, fn(&mut ClearSpan)); 6] = [
            (kept, |l| l.seen_ms = 21_001),
            (kept, |l| l.seen_ms = 9_000),
            (anew, |l| l.seen_ms = 8_999),
            (anew, |l| l.seen_ms = 21_002),
            (anew, |l| l.since_ms = 20_001),
            (anew, |l| l.boot_id = "old".into()),
        ];
        for (row, (expected, change)) in spans.into_iter().enumerate() {
            let mut last = last.clone();
            change(&mut last);
            let resumed = resumed(&last, &policy, &calm(21_000));
            assert_eq!(resumed, expected, "span {row}");
        }
        let policies: [(_, fn(&mut SlotPolicy)); 8] = [
            ((false, 1_000), |p| p.guard_clear_seconds = 21),
            (anew, |p| p.max_load_per_cpu = 0.7),
            (anew, |p| p.min_available_memory_percent = 21.0),
            (anew, |p| p.min_available_memory_mib = 4097),
            (anew, |p| p.max_memory_pressure_percent = 9.0),
            (anew, |p| p.max_io_pressure_percent = 49.0),
            (anew, |p| p.poll_seconds = 1),
            // By its own longer gap this poll would revive the span.
            (anew, |p| p.poll_seconds = 600),
        ];
        for (row, (expected, change)) in policies.into_iter().enumerate() {
            let mut policy = policy.clone();
            change(&mut policy);
            let resumed = resumed(&last, &policy, &calm(21_000));
            assert_eq!(resumed, expected, "policy {row}");
        }
        let mut busy = calm(21_000);
        busy.load = 12.0;
        let judged = judge(Some(&busy), &policy, "boot", Some(&last));
        assert_eq!(judged, (Gate::Held, None));
        let judged = judge(None, &policy, "boot", Some(&last));
        assert_eq!(judged, (Gate::Unknown, None));
        let mut at_once = policy.clone();
        at_once.guard_clear_seconds = 0;
        let judged = judge(Some(&calm(21_000)), &at_once, "boot", Some(&last));
        assert_eq!(judged, (Gate::Clear, None));
        let largest = ClearSpan {
            boot_id: "0".repeat(36),
            since_ms: u64::MAX,
            seen_ms: u64::MAX,
            limits: [1.234_567_890_123_456_7e-308; 6],
        };
        let field = format!(",\"clear\":{}", serde_json::to_string(&largest).unwrap());
        assert!(field.len() < CLEAR_SPAN_HEADROOM, "{}", field.len());
    }
}
