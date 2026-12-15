//! Bounded machine pressure and 1 Hz telemetry for `eon-bench response`
//! (docs/DEVELOPMENT.md). Each profile runs as separate
//! `eon-bench pressure-worker` children with their own deadlines, so a memory
//! hog never swaps the driver's heap and a stuck driver cannot leave pressure
//! running. The sampler reads host-wide procfs counters, the bench's own cgroup
//! and the counters of the processes the driver owns; never terminal contents
//! or another process's memory, so a busy foreign process cannot stall it.

use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use eon_process::die_with_parent;

use crate::{
    environment::{self, monotonic_ns},
    json::{Value, object},
};

type Result<T = ()> = std::result::Result<T, String>;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// The bounds eon-stress-responsive-ap1j6.1 approved; no flag exceeds them.
const MAX_SECONDS: u64 = 120;
const MIN_SECONDS: u64 = 10;
const WARMUP: Duration = Duration::from_secs(5);
const STOP_GRACE: Duration = Duration::from_secs(2);
const SEQUENTIAL_FILE: u64 = 512 * MIB;
const METADATA_FILE: usize = 4096;
const MAX_ALLOCATED: u64 = 2 * GIB;
const START_FREE: u64 = 15 * GIB;
const ABORT_FREE: u64 = 10 * GIB;
const MAX_MEMORY_MIB: u64 = 64 * 1024;
/// Room left for the driver, Eon and the kernel beside a memory hog, in its
/// cgroup and on the host above the guard.
const MEMORY_HEADROOM: u64 = 512 * MIB;
const SAMPLE_PERIOD: Duration = Duration::from_secs(1);
const SAMPLER_LAG: Duration = Duration::from_secs(5);
const TMPFS_MAGIC: u64 = 0x0102_1994;
/// Warm cases in one response run; each gets at most one pressure window.
pub(crate) const WARM_CASES: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Profile {
    None,
    CpuHalf,
    CpuAll,
    Disk,
    Memory,
}
impl Profile {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "cpu-half" => Self::CpuHalf,
            "cpu-all" => Self::CpuAll,
            "disk" => Self::Disk,
            "memory" => Self::Memory,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::CpuHalf => "cpu-half",
            Self::CpuAll => "cpu-all",
            Self::Disk => "disk",
            Self::Memory => "memory",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub profile: Profile,
    pub seconds: u64,
    pub workers: u64,
    pub memory_mib: u64,
    pub guard_available_mib: u64,
}
pub const FLAGS: [&str; 5] = [
    "--pressure",
    "--pressure-seconds",
    "--pressure-workers",
    "--pressure-memory-mib",
    "--guard-available-mib",
];
impl Settings {
    pub fn parse(values: &HashMap<&str, &str>) -> Result<Self> {
        let profile = values.get("--pressure").copied().unwrap_or("none");
        let profile = Profile::parse(profile)
            .ok_or("--pressure must be none, cpu-half, cpu-all, disk or memory")?;
        let number = |key: &str, min: u64, max: u64| -> Result<Option<u64>> {
            values
                .get(key)
                .map(|value| {
                    value
                        .parse::<u64>()
                        .ok()
                        .filter(|n| (min..=max).contains(n))
                        .ok_or(format!("{key} must be {min}..{max}"))
                })
                .transpose()
        };
        let only = |key: &str, allowed: bool| -> Result {
            if values.contains_key(key) && !allowed {
                return Err(format!(
                    "{key} does not apply to --pressure {}",
                    profile.name()
                ));
            }
            Ok(())
        };
        only("--pressure-seconds", profile != Profile::None)?;
        only("--pressure-workers", profile == Profile::Disk)?;
        only("--pressure-memory-mib", profile == Profile::Memory)?;
        let memory_mib = number("--pressure-memory-mib", 1, MAX_MEMORY_MIB)?;
        if profile == Profile::Memory && memory_mib.is_none() {
            return Err("--pressure memory needs --pressure-memory-mib".into());
        }
        let settings = Self {
            profile,
            seconds: number("--pressure-seconds", MIN_SECONDS, MAX_SECONDS)?.unwrap_or(60),
            workers: number("--pressure-workers", 1, 2)?.unwrap_or(1),
            memory_mib: memory_mib.unwrap_or(0),
            guard_available_mib: number("--guard-available-mib", 0, 1 << 20)?.unwrap_or(6144),
        };
        if settings.allocated() > MAX_ALLOCATED {
            return Err("disk pressure would allocate more than 2 GiB".into());
        }
        Ok(settings)
    }
    /// Bytes the disk workers may hold on the filesystem at once.
    fn allocated(&self) -> u64 {
        match self.profile {
            Profile::Disk => self.workers * (SEQUENTIAL_FILE + METADATA_FILE as u64),
            _ => 0,
        }
    }
    /// The longest a run's warm cases can spend under pressure, stop included.
    pub(crate) fn total(&self) -> Duration {
        match self.profile {
            Profile::None => Duration::ZERO,
            _ => (Duration::from_secs(self.seconds) + STOP_GRACE) * WARM_CASES,
        }
    }
    pub(crate) fn value(&self) -> Value {
        object([
            ("profile", self.profile.name().into()),
            (
                "seconds_per_case",
                (self.profile != Profile::None)
                    .then_some(self.seconds)
                    .into(),
            ),
            ("warmup_ms", (WARMUP.as_millis() as u64).into()),
            (
                "workers",
                (self.profile == Profile::Disk)
                    .then_some(self.workers)
                    .into(),
            ),
            (
                "memory_mib",
                (self.profile == Profile::Memory)
                    .then_some(self.memory_mib)
                    .into(),
            ),
            ("guard_available_mib", self.guard_available_mib.into()),
            ("abort_free_bytes", ABORT_FREE.into()),
            ("sequential_file_bytes", SEQUENTIAL_FILE.into()),
            ("metadata_file_bytes", (METADATA_FILE as u64).into()),
        ])
    }
}

fn failure(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// `name value` (vmstat) and `Name: value kB` (meminfo, memory.events) lines.
fn keyed(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()?.trim_end_matches(':') != key {
            return None;
        }
        fields.next()?.parse().ok()
    })
}

/// The `total=` microseconds of a PSI file's `some` and `full` lines.
fn psi(text: &str) -> (Option<u64>, Option<u64>) {
    let total = |kind: &str| {
        text.lines()
            .find(|line| line.starts_with(kind))?
            .split_whitespace()
            .find_map(|field| field.strip_prefix("total=")?.parse().ok())
    };
    (total("some "), total("full "))
}

/// A cgroup v2 limit file: a number, or `max` for none.
fn limit(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

/// The unified-hierarchy path in `/proc/self/cgroup`.
fn cgroup_path(text: &str) -> Option<PathBuf> {
    let path = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    Some(Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/')))
}

fn own_cgroup() -> Option<PathBuf> {
    cgroup_path(&fs::read_to_string("/proc/self/cgroup").ok()?)
}

fn statfs(path: &Path) -> Result<rustix::fs::StatFs> {
    rustix::fs::statfs(path)
        .map_err(|error| format!("{}: {}", path.display(), std::io::Error::from(error)))
}

fn free_bytes(path: &Path) -> Option<u64> {
    let stat = statfs(path).ok()?;
    Some(stat.f_bavail as u64 * stat.f_bsize as u64)
}

/// Why a profile cannot start here, checked before each window against the snapshot `now`.
fn preflight(
    settings: &Settings,
    directory: &Path,
    cgroup: Option<&Path>,
    now: &Snapshot,
) -> Result {
    match settings.profile {
        Profile::None | Profile::CpuHalf | Profile::CpuAll => Ok(()),
        Profile::Disk => {
            let stat = statfs(directory)?;
            if stat.f_type as u64 == TMPFS_MAGIC {
                return Err(format!(
                    "disk pressure needs a real filesystem; {} is tmpfs",
                    directory.display()
                ));
            }
            let free = stat.f_bavail as u64 * stat.f_bsize as u64;
            if free < START_FREE {
                return Err(format!(
                    "disk pressure needs 15 GiB free; {} has {} MiB",
                    directory.display(),
                    free / MIB
                ));
            }
            Ok(())
        }
        Profile::Memory => {
            let cgroup = cgroup.ok_or("memory pressure needs a cgroup v2 hierarchy")?;
            let read = |name: &str| fs::read_to_string(cgroup.join(name)).ok();
            let max = read("memory.max").as_deref().and_then(limit);
            let (Some(max), Some(_)) = (max, now.swap_max) else {
                return Err(format!(
                    "memory pressure needs memory.max and memory.swap.max on {}; run under \
                     systemd-run --user --scope -p MemoryMax=... -p MemorySwapMax=...",
                    cgroup.display()
                ));
            };
            let current = now.cgroup[0]
                .ok_or_else(|| format!("{} has no memory.current", cgroup.display()))?;
            let request = settings.memory_mib * MIB;
            if current + request + MEMORY_HEADROOM > max {
                return Err(format!(
                    "--pressure-memory-mib {} plus the {} MiB the cgroup already uses and \
                     512 MiB headroom exceeds memory.max {} MiB",
                    settings.memory_mib,
                    current / MIB,
                    max / MIB
                ));
            }
            // Swap must hold what reclaim moves above memory.high, with headroom to spare.
            let high = read("memory.high").unwrap_or_default();
            let high = limit(&high).or((high.trim() == "max").then_some(max));
            let high =
                high.ok_or_else(|| format!("unusable memory.high in {}", cgroup.display()))?;
            let excess = (current + request).saturating_sub(high.min(max));
            let room = now.swap_room().unwrap_or(0);
            if excess + MEMORY_HEADROOM > room {
                return Err(format!(
                    "--pressure-memory-mib {} needs {} MiB of swap room above memory.high, but \
                     the cgroup and host leave {} MiB (unreadable counts as none)",
                    settings.memory_mib,
                    (excess + MEMORY_HEADROOM) / MIB,
                    room / MIB
                ));
            }
            let available =
                now.memory[0].ok_or("MemAvailable is missing from /proc/meminfo")? * 1024;
            if available < request + settings.guard_available_mib * MIB + MEMORY_HEADROOM {
                return Err(format!(
                    "--pressure-memory-mib {} would leave the host's {} MiB MemAvailable \
                     within 512 MiB of the {} MiB guard",
                    settings.memory_mib,
                    available / MIB,
                    settings.guard_available_mib
                ));
            }
            Ok(())
        }
    }
}

/// One process's counters, or several summed per command name with their `count`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Process {
    count: u64,
    cpu_ticks: u64,
    major_faults: u64,
    rss_kb: u64,
    swap_kb: u64,
    write_bytes: u64,
}

#[derive(Clone, Debug, Default)]
struct Snapshot {
    at: u64,
    /// Total stall microseconds: cpu some, io some, io full, memory some, memory full.
    psi: [Option<u64>; 5],
    /// pswpin, pswpout, pgmajfault.
    vm: [Option<u64>; 3],
    /// MemAvailable, Dirty, Writeback, SwapFree (kB).
    memory: [Option<u64>; 4],
    /// memory.current, memory.swap.current, oom + oom_kill events.
    cgroup: [Option<u64>; 3],
    /// memory.swap.max, None when unlimited or unreadable.
    swap_max: Option<u64>,
    /// memory.events high, memory.stat pgsteal and workingset_refault_anon.
    reclaim: [Option<u64>; 3],
    free: Option<u64>,
    /// Owned processes by PID and start time, with their command names.
    processes: BTreeMap<(u32, String), (String, Process)>,
}
const COLUMNS: &str = "at_ns\tkind\tlabel\tcpu_some_us\tio_some_us\tio_full_us\tmemory_some_us\tmemory_full_us\tpswpin\tpswpout\tpgmajfault\tmem_available_kb\tdirty_kb\twriteback_kb\tswap_free_kb\tcgroup_current\tcgroup_swap\tcgroup_oom\tcgroup_swap_max\tcgroup_high\tcgroup_reclaimed\tcgroup_anon_refaults\tfree_bytes\tprocesses";
impl Snapshot {
    fn read(cgroup: Option<&Path>, directory: &Path, owned: &[(u32, String)]) -> Self {
        let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let (cpu, _) = psi(&read("/proc/pressure/cpu"));
        let (io_some, io_full) = psi(&read("/proc/pressure/io"));
        let (memory_some, memory_full) = psi(&read("/proc/pressure/memory"));
        let vmstat = read("/proc/vmstat");
        let meminfo = read("/proc/meminfo");
        let group = |name: &str| cgroup.and_then(|c| fs::read_to_string(c.join(name)).ok());
        let events = group("memory.events");
        let stat = group("memory.stat").unwrap_or_default();
        let processes = owned
            .iter()
            .filter_map(|(pid, identity)| {
                Some(((*pid, identity.clone()), process(*pid, identity)?))
            })
            .collect();
        Self {
            at: monotonic_ns(),
            psi: [cpu, io_some, io_full, memory_some, memory_full],
            vm: ["pswpin", "pswpout", "pgmajfault"].map(|key| keyed(&vmstat, key)),
            memory: ["MemAvailable", "Dirty", "Writeback", "SwapFree"]
                .map(|key| keyed(&meminfo, key)),
            cgroup: [
                group("memory.current").as_deref().and_then(limit),
                group("memory.swap.current").as_deref().and_then(limit),
                events.as_deref().map(|text| {
                    keyed(text, "oom").unwrap_or(0) + keyed(text, "oom_kill").unwrap_or(0)
                }),
            ],
            swap_max: group("memory.swap.max").as_deref().and_then(limit),
            reclaim: [
                events.as_deref().and_then(|text| keyed(text, "high")),
                keyed(&stat, "pgsteal"),
                keyed(&stat, "workingset_refault_anon"),
            ],
            free: free_bytes(directory),
            processes,
        }
    }
    /// Swap the cgroup may still use, bounded by the host's free swap.
    fn swap_room(&self) -> Option<u64> {
        Some(
            self.swap_max?
                .saturating_sub(self.cgroup[1]?)
                .min(self.memory[3]? * 1024),
        )
    }
    fn row(&self, kind: &str, label: &str) -> String {
        let cell = |value: &Option<u64>| value.map(|n| n.to_string()).unwrap_or_default();
        let mut row = format!("{}\t{kind}\t{label}", self.at);
        for value in self
            .psi
            .iter()
            .chain(&self.vm)
            .chain(&self.memory)
            .chain(&self.cgroup)
            .chain([&self.swap_max])
            .chain(&self.reclaim)
            .chain([&self.free])
        {
            row.push('\t');
            row.push_str(&cell(value));
        }
        row.push('\t');
        row.push_str(
            &named(self.processes.values())
                .iter()
                .map(|(name, p)| {
                    format!(
                        "{name}:n={},cpu_ticks={},majflt={},rss_kb={},swap_kb={},write_bytes={}",
                        p.count, p.cpu_ticks, p.major_faults, p.rss_kb, p.swap_kb, p.write_bytes
                    )
                })
                .collect::<Vec<_>>()
                .join(";"),
        );
        row.push('\n');
        row
    }
}

/// Processes summed per command name, which keeps rows and records bounded.
fn named<'a>(
    processes: impl IntoIterator<Item = &'a (String, Process)>,
) -> BTreeMap<String, Process> {
    let mut named = BTreeMap::<String, Process>::new();
    for (name, process) in processes {
        let entry = named.entry(name.clone()).or_default();
        entry.count += process.count;
        entry.cpu_ticks += process.cpu_ticks;
        entry.major_faults += process.major_faults;
        entry.rss_kb += process.rss_kb;
        entry.swap_kb += process.swap_kb;
        entry.write_bytes += process.write_bytes;
    }
    named
}

/// One owned process's counters, by its command name; None once its PID
/// no longer names the process with this start time.
fn process(pid: u32, identity: &str) -> Option<(String, Process)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (head, rest) = stat.rsplit_once(") ")?;
    let name = head.split_once(" (")?.1.to_owned();
    let fields = rest.split_whitespace().collect::<Vec<_>>();
    // Field 22 of proc(5), the start time the launcher records as identity.
    if fields.get(19) != Some(&identity) {
        return None;
    }
    let field = |index: usize| fields.get(index)?.parse::<u64>().ok();
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let io = fs::read_to_string(format!("/proc/{pid}/io")).unwrap_or_default();
    Some((
        name,
        Process {
            count: 1,
            // Fields 12, 14 and 15 of proc(5), counted after the command name.
            major_faults: field(9)?,
            cpu_ticks: field(11)? + field(12)?,
            rss_kb: keyed(&status, "VmRSS").unwrap_or(0),
            swap_kb: keyed(&status, "VmSwap").unwrap_or(0),
            write_bytes: keyed(&io, "write_bytes").unwrap_or(0),
        },
    ))
}

/// Why pressure must not run now, if it must not. A counter a guard needs and
/// cannot read stops pressure too, rather than leaving it unwatched.
fn guard(settings: &Settings, now: &Snapshot, oom_baseline: Option<u64>) -> Option<String> {
    let Some(available) = now.memory[0] else {
        return Some("MemAvailable is missing from /proc/meminfo".into());
    };
    if available * 1024 <= settings.guard_available_mib * MIB {
        return Some(format!(
            "host MemAvailable {} MiB is at or below the {} MiB guard",
            available / 1024,
            settings.guard_available_mib
        ));
    }
    if settings.profile == Profile::Disk {
        let Some(free) = now.free else {
            return Some("the pressure filesystem's free space is unreadable".into());
        };
        if free < ABORT_FREE {
            return Some(format!(
                "pressure filesystem has {} MiB free, below 10 GiB",
                free / MIB
            ));
        }
    }
    // Half the headroom preflight left beyond the hog's swap stays free for the kill.
    let room = now.swap_room().unwrap_or(0);
    if settings.profile == Profile::Memory && room <= MEMORY_HEADROOM / 2 {
        return Some(format!(
            "swap room is down to {} MiB (unreadable counts as none)",
            room / MIB
        ));
    }
    match (now.cgroup[2], oom_baseline) {
        (Some(now), Some(before)) if now > before => Some(format!(
            "{} new OOM events in the bench's cgroup",
            now - before
        )),
        (None, Some(_)) => Some("the bench cgroup's memory.events became unreadable".into()),
        (_, None) if settings.profile == Profile::Memory => {
            Some("memory pressure needs the bench cgroup's memory.events".into())
        }
        _ => None,
    }
}

#[derive(Clone, Debug, Default)]
struct Peaks {
    dirty_kb: u64,
    writeback_kb: u64,
    min_available_kb: Option<u64>,
    /// Peak RSS and swap summed per command name.
    owned: BTreeMap<String, (u64, u64)>,
    /// Each owned process's newest snapshot time and name, and highest cumulative counters.
    last: BTreeMap<(u32, String), (u64, String, Process)>,
}
impl Peaks {
    fn add(&mut self, snapshot: &Snapshot) {
        self.dirty_kb = self.dirty_kb.max(snapshot.memory[1].unwrap_or(0));
        self.writeback_kb = self.writeback_kb.max(snapshot.memory[2].unwrap_or(0));
        if let Some(available) = snapshot.memory[0] {
            self.min_available_kb = Some(
                self.min_available_kb
                    .map_or(available, |m| m.min(available)),
            );
        }
        for (name, process) in named(snapshot.processes.values()) {
            let peak = self.owned.entry(name).or_default();
            peak.0 = peak.0.max(process.rss_kb);
            peak.1 = peak.1.max(process.swap_kb);
        }
        for (key, (name, process)) in &snapshot.processes {
            let entry = (snapshot.at, name.clone(), process.clone());
            let (at, seen, last) = self.last.entry(key.clone()).or_insert(entry);
            (*at, *seen) = (*at, seen.clone()).max((snapshot.at, name.clone())); // newest name
            last.cpu_ticks = last.cpu_ticks.max(process.cpu_ticks);
            last.major_faults = last.major_faults.max(process.major_faults);
            last.write_bytes = last.write_bytes.max(process.write_bytes);
        }
    }
}

/// One pressure worker process.
struct Worker {
    kind: &'static str,
    child: Child,
    report: PathBuf,
    /// Kept once reaped: a reaped worker's PID may name another process.
    status: Option<ExitStatus>,
}
impl Worker {
    fn poll(&mut self) -> Result<Option<ExitStatus>> {
        if self.status.is_none() {
            self.status = self.child.try_wait().map_err(failure)?;
        }
        Ok(self.status)
    }
}

/// The case being measured, with its OOM baseline and its peaks since begin, then since measure.
#[derive(Default)]
struct Active {
    case: String,
    oom: Option<u64>,
    /// Whether workers run, so guards apply.
    guarded: bool,
    /// Samples read after `began` join `lifecycle` and those read after `since` the peaks.
    began: u64,
    since: Option<u64>,
    peaks: Peaks,
    /// Every sample and boundary that lands from begin to stop, for a window that never measured.
    lifecycle: Peaks,
}
impl Active {
    /// A late sample counts by when its read `started`, which `began` and `since` bound.
    fn add(&mut self, started: u64, sample: &Snapshot) {
        if let Some(since) = self.since.filter(|_| started > self.began) {
            self.lifecycle.add(sample);
            if started > since {
                self.peaks.add(sample);
            }
        }
    }
    /// Crosses `measure`, which restarts the peaks at `boundary`, or `stop`, which freezes them.
    fn cross(&mut self, started: u64, boundary: &Snapshot, measure: bool) {
        self.lifecycle.add(boundary);
        if measure {
            self.peaks = Peaks::default();
        }
        self.peaks.add(boundary);
        self.since = measure.then_some(started);
    }
}

/// The state the sampler thread shares with the driver.
struct Shared {
    stop: AtomicBool,
    file: Mutex<File>,
    active: Mutex<Option<Active>>,
    abort: Mutex<Option<String>>,
    owned: Mutex<Vec<(u32, String)>>,
    /// The open window's workers, so a tripped guard kills them at once.
    workers: Mutex<Vec<Worker>>,
}
impl Shared {
    fn write(&self, row: &str) -> Result {
        self.file
            .lock()
            .map_err(failure)?
            .write_all(row.as_bytes())
            .map_err(|error| format!("telemetry write failed: {error}"))
    }
    /// Records why pressure must stop and kills the running workers (SIGKILL, which
    /// std never sends to a reaped child); true the first time.
    fn trip(&self, reason: String) -> bool {
        let first = match self.abort.lock() {
            Ok(mut abort) if abort.is_none() => {
                *abort = Some(reason);
                true
            }
            _ => false,
        };
        if let Ok(mut workers) = self.workers.lock() {
            for worker in workers.iter_mut() {
                let _ = worker.child.kill();
            }
        }
        first
    }
    /// Trips `reason` first, so a blocked write never delays a kill, then trips on a lost row.
    fn record(&self, snapshot: &Snapshot, kind: &str, label: &str, reason: Option<String>) {
        let tripped = reason.map(|reason| (snapshot.row("abort", &reason), self.trip(reason)));
        let written = self.write(&snapshot.row(kind, label));
        if let Some((row, true)) = tripped {
            let _ = self.write(&row);
        }
        if let Err(error) = written {
            let row = snapshot.row("abort", &error);
            if self.trip(error) {
                let _ = self.write(&row);
            }
        }
    }
    fn aborted(&self) -> Result<Option<String>> {
        Ok(self.abort.lock().map_err(failure)?.clone())
    }
}

/// A running pressure window over one case's samples.
pub(crate) struct Window {
    case: String,
    guarded: bool,
    deadline: Instant,
    begin: Snapshot,
    /// Taken after warm-up: where the measured span starts.
    measure: Option<Snapshot>,
    directory: PathBuf,
    /// Whether this window made `directory`, so cleanup removes only its own.
    created: bool,
    shared: Arc<Shared>,
}
impl Drop for Window {
    /// Runs after `end`, or alone when the window never got that far.
    fn drop(&mut self) {
        if let Ok(mut workers) = self.shared.workers.lock() {
            for worker in workers.iter_mut() {
                let _ = worker.child.kill();
                let _ = worker.child.wait();
            }
            workers.clear();
        }
        if let Ok(mut active) = self.shared.active.lock() {
            *active = None;
        }
        let _ = self.created.then(|| fs::remove_dir_all(&self.directory));
    }
}

/// Telemetry for the whole run plus one pressure window per warm case.
pub(crate) struct Pressure {
    pub(crate) settings: Settings,
    /// The worker command before its arguments: the bench and `pressure-worker`.
    worker: Vec<OsString>,
    directory: PathBuf,
    cgroup: Option<PathBuf>,
    warmup: Duration,
    shared: Arc<Shared>,
    sampler: Option<thread::JoinHandle<()>>,
    pub(crate) cases: Vec<Value>,
}
impl Pressure {
    /// Starts the 1 Hz sampler, writing `out/telemetry.tsv`.
    pub(crate) fn start(settings: &Settings, out: &Path, bench: &Path) -> Result<Self> {
        Self::open(settings, out, bench, own_cgroup())
    }

    /// `start` with the cgroup whose memory and OOM counters the guards read.
    fn open(
        settings: &Settings,
        out: &Path,
        bench: &Path,
        cgroup: Option<PathBuf>,
    ) -> Result<Self> {
        let directory = out.join("pressure");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(failure)?;
        let now = Snapshot::read(cgroup.as_deref(), &directory, &[]);
        preflight(settings, &directory, cgroup.as_deref(), &now)?;
        let mut file = File::create(out.join("telemetry.tsv")).map_err(failure)?;
        writeln!(file, "{COLUMNS}").map_err(failure)?;
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            file: Mutex::new(file),
            active: Mutex::new(None),
            abort: Mutex::new(None),
            owned: Mutex::new(Vec::new()),
            workers: Mutex::new(Vec::new()),
        });
        let sampler = {
            let (shared, settings, cgroup, directory) = (
                shared.clone(),
                settings.clone(),
                cgroup.clone(),
                directory.clone(),
            );
            thread::Builder::new()
                .name("telemetry".into())
                .spawn(move || sample(&shared, &settings, cgroup.as_deref(), &directory))
                .map_err(failure)?
        };
        Ok(Self {
            settings: settings.clone(),
            worker: vec![bench.into(), "pressure-worker".into()],
            directory,
            cgroup,
            warmup: WARMUP,
            shared,
            sampler: Some(sampler),
            cases: Vec::new(),
        })
    }

    /// The processes to sample: the driver's owned PIDs with their start times.
    pub(crate) fn track(&self, known: &BTreeMap<u32, String>) {
        if let Ok(mut owned) = self.shared.owned.lock() {
            *owned = known.iter().map(|(&pid, id)| (pid, id.clone())).collect();
        }
    }

    fn snapshot(&self) -> Snapshot {
        let owned = self
            .shared
            .owned
            .lock()
            .map(|o| o.clone())
            .unwrap_or_default();
        Snapshot::read(self.cgroup.as_deref(), &self.directory, &owned)
    }

    /// The workers the profile runs, with each one's amount.
    fn workers(&self) -> Vec<(&'static str, u64)> {
        match self.settings.profile {
            Profile::None => Vec::new(),
            Profile::CpuHalf | Profile::CpuAll => {
                let cpus = environment::cpus_allowed()
                    .map(|cpus| cpus.len() as u64)
                    .unwrap_or_else(environment::cpus_online);
                let threads = if self.settings.profile == Profile::CpuAll {
                    cpus
                } else {
                    (cpus / 2).max(1)
                };
                vec![("cpu", threads)]
            }
            Profile::Disk => (0..self.settings.workers)
                .flat_map(|_| {
                    [
                        ("sequential", SEQUENTIAL_FILE),
                        ("metadata", METADATA_FILE as u64),
                    ]
                })
                .collect(),
            Profile::Memory => vec![("memory", self.settings.memory_mib)],
        }
    }

    /// Opens `case`'s window: workers start and warm up before its first sample,
    /// unless the host is already unsafe for them. Callers `check` before each
    /// sample and always `end` the window.
    pub(crate) fn begin(&mut self, case: &str) -> Result<Window> {
        if let Some(reason) = self.shared.aborted()? {
            return Err(format!("pressure was aborted earlier: {reason}"));
        }
        let workers = self.workers();
        let mut window = Window {
            case: case.to_owned(),
            guarded: !workers.is_empty(),
            // Set again when the workers start.
            deadline: Instant::now(),
            begin: self.snapshot(),
            measure: None,
            directory: self.directory.join(case),
            created: false,
            shared: self.shared.clone(),
        };
        match self.launch(&mut window, workers) {
            Ok(()) => Ok(window),
            Err(error) => Err(self.close(window, Some(error)).err().unwrap_or_default()),
        }
    }

    /// Starts and warms up `window`'s workers, then takes its `measure` snapshot.
    fn launch(&mut self, window: &mut Window, workers: Vec<(&'static str, u64)>) -> Result {
        let case = window.case.clone();
        self.shared.write(&window.begin.row("begin", &case))?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&window.directory)
            .map_err(failure)?;
        window.created = true;
        if window.guarded {
            preflight(
                &self.settings,
                &self.directory,
                self.cgroup.as_deref(),
                &window.begin,
            )?;
            if let Some(reason) = guard(&self.settings, &window.begin, window.begin.cgroup[2]) {
                return Err(format!("{case} cannot start under pressure: {reason}"));
            }
        }
        let mut peaks = Peaks::default();
        peaks.add(&window.begin);
        *self.shared.active.lock().map_err(failure)? = Some(Active {
            case: case.clone(),
            oom: window.begin.cgroup[2],
            guarded: window.guarded,
            began: window.begin.at,
            since: Some(window.begin.at),
            lifecycle: peaks.clone(),
            peaks,
        });
        window.deadline = Instant::now() + Duration::from_secs(self.settings.seconds);
        let deadline_ns = monotonic_ns() + self.settings.seconds * 1_000_000_000;
        for (index, (kind, amount)) in workers.into_iter().enumerate() {
            let report = window.directory.join(format!("{kind}-{index}.json"));
            let child = spawn(
                &self.worker,
                kind,
                deadline_ns,
                amount,
                &window.directory,
                &report,
            )
            .map_err(|error| format!("{kind} pressure worker did not start: {error}"))?;
            self.shared.workers.lock().map_err(failure)?.push(Worker {
                kind,
                child,
                report,
                status: None,
            });
        }
        if window.guarded {
            let warm = Instant::now() + self.warmup;
            while Instant::now() < warm && self.shared.aborted()?.is_none() {
                thread::sleep(Duration::from_millis(50));
            }
        }
        // A failed warm-up writes no measure row.
        self.check(window)?;
        let measure = self.boundary("measure", &case)?;
        self.check(window)?;
        window.measure = Some(measure);
        Ok(())
    }

    /// Takes the `measure` or `stop` snapshot under the active lock and guards it like a sample.
    fn boundary(&self, kind: &str, case: &str) -> Result<Snapshot> {
        let mut active = self.shared.active.lock().map_err(failure)?;
        let (snapshot, read) = (self.snapshot(), monotonic_ns());
        let reason = active.as_mut().and_then(|active| {
            active.cross(read, &snapshot, kind == "measure");
            guard(&self.settings, &snapshot, active.oom).filter(|_| active.guarded)
        });
        drop(active);
        self.shared.record(&snapshot, kind, case, reason);
        Ok(snapshot)
    }

    /// Fails when pressure no longer holds: a guard tripped, a worker ended or the window closed.
    pub(crate) fn check(&self, window: &Window) -> Result {
        if let Some(reason) = self.shared.aborted()? {
            return Err(format!("pressure aborted during {}: {reason}", window.case));
        }
        if !window.guarded {
            return Ok(());
        }
        if Instant::now() >= window.deadline {
            return Err(format!(
                "the {} s pressure window ended before {} finished its samples",
                self.settings.seconds, window.case
            ));
        }
        for worker in self.shared.workers.lock().map_err(failure)?.iter_mut() {
            if let Some(status) = worker.poll()? {
                return Err(format!(
                    "{} pressure worker ended early: {status}",
                    worker.kind
                ));
            }
        }
        Ok(())
    }

    /// Closes the window: stops its workers and records what pressure the case
    /// attained. Fails when pressure did not hold through the last sample.
    pub(crate) fn end(&mut self, window: Window) -> Result {
        self.close(window, None)
    }

    /// `end`, or the cleanup of a window that `failed` to start: one record either way.
    fn close(&mut self, window: Window, failed: Option<String>) -> Result {
        let mut problems: Vec<String> = failed.iter().cloned().collect();
        if failed.is_none() && window.guarded && Instant::now() >= window.deadline {
            problems.push(format!(
                "the {} s pressure window ended before {} finished its samples",
                self.settings.seconds, window.case
            ));
        }
        // The measured span ends here, before any worker is signalled.
        let measured = window.measure.is_some();
        let stop = measured
            .then(|| self.boundary("stop", &window.case))
            .transpose()?;
        let mut workers = std::mem::take(&mut *self.shared.workers.lock().map_err(failure)?);
        let mut signalled = Vec::new();
        for worker in &mut workers {
            match worker.poll() {
                Ok(None) => {
                    // Unreaped, and only this thread reaps it now: the PID is still ours.
                    let _ = rustix::process::kill_process(
                        rustix::process::Pid::from_child(&worker.child),
                        rustix::process::Signal::TERM,
                    );
                    signalled.push(true);
                }
                Ok(Some(status)) => {
                    problems.push(format!(
                        "{} pressure worker ended before the window closed: {status}",
                        worker.kind
                    ));
                    signalled.push(false);
                }
                Err(error) => {
                    problems.push(error);
                    signalled.push(false);
                }
            }
        }
        let grace = Instant::now() + STOP_GRACE;
        let mut reports = Vec::new();
        for (worker, signalled) in workers.iter_mut().zip(signalled) {
            let status = loop {
                match worker.poll() {
                    Ok(Some(status)) => break Some(status),
                    Ok(None) if Instant::now() < grace => thread::sleep(Duration::from_millis(20)),
                    _ => break None,
                }
            };
            let report = fs::read_to_string(&worker.report)
                .ok()
                .and_then(|text| Value::parse(&text).ok());
            match status {
                None => {
                    let _ = worker.child.kill();
                    let _ = worker.child.wait();
                    problems.push(format!(
                        "{} pressure worker did not stop within 2 s",
                        worker.kind
                    ));
                }
                Some(status) if signalled && !(status.success() && report.is_some()) => {
                    problems.push(format!("{} pressure worker failed: {status}", worker.kind));
                }
                Some(_) => {}
            }
            reports.push(report.unwrap_or(Value::Null));
        }
        let active = self.shared.active.lock().map_err(failure)?.take();
        let end = self.snapshot();
        if let Err(error) = self.shared.write(&end.row("end", &window.case)) {
            problems.push(error);
        }
        // An unmeasured window keeps its lifecycle peaks, or its begin if `Active` never existed.
        let begin = active.is_none().then_some(&window.begin);
        let mut peaks = active.map_or_else(Peaks::default, |active| match stop {
            Some(_) => active.peaks,
            None => active.lifecycle,
        });
        for snapshot in begin.into_iter().chain(stop.is_none().then_some(&end)) {
            peaks.add(snapshot);
        }
        let aborted = self.shared.aborted()?;
        if let Some(reason) = aborted.as_ref().filter(|_| failed.is_none()) {
            problems.insert(
                0,
                format!("pressure aborted during {}: {reason}", window.case),
            );
        }
        self.cases.push(attainment(
            &self.settings,
            &window.case,
            [&window.begin, &end],
            window
                .measure
                .as_ref()
                .zip(stop.as_ref())
                .map(|(m, s)| [m, s]),
            &peaks,
            reports,
            aborted.or(failed),
        ));
        if let Some(Err(error)) = window
            .created
            .then(|| fs::remove_dir_all(&window.directory))
        {
            problems.push(format!("{}: {error}", window.directory.display()));
        }
        match problems.is_empty() {
            true => Ok(()),
            false => Err(problems.join("; ")),
        }
    }

    /// Stops the sampler; the file keeps every row written so far. Fails when
    /// pressure aborted or telemetry was lost at any point, after the last
    /// window's checks too.
    pub(crate) fn finish(&mut self) -> Result {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(sampler) = self.sampler.take() {
            sampler
                .join()
                .map_err(|_| "the telemetry thread panicked".to_owned())?;
        }
        let _ = fs::remove_dir(&self.directory);
        match self.shared.aborted()? {
            Some(reason) => Err(format!("pressure telemetry: {reason}")),
            None => Ok(()),
        }
    }
}
impl Drop for Pressure {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// Starts one `pressure-worker` (`worker` is the bench and `pressure-worker`),
/// with the parent-death signal every worker gets: if the driver dies, the
/// kernel kills its workers.
pub fn spawn(
    worker: &[OsString],
    kind: &str,
    deadline_ns: u64,
    amount: u64,
    directory: &Path,
    report: &Path,
) -> Result<Child> {
    let mut command = Command::new(&worker[0]);
    command
        .args(&worker[1..])
        .args([kind, &deadline_ns.to_string(), &amount.to_string()])
        .arg(directory)
        .arg(report)
        .env_remove("EON_BENCH_PRESSURE_READY");
    die_with_parent(&mut command).spawn().map_err(failure)
}

/// Every second: one telemetry row, and while workers run, the guards. A tripped
/// guard or a lost row stops pressure at once, whatever the driver is doing.
fn sample(shared: &Shared, settings: &Settings, cgroup: Option<&Path>, directory: &Path) {
    let mut last = Instant::now();
    while !shared.stop.load(Ordering::SeqCst) {
        let owned = shared.owned.lock().map(|o| o.clone()).unwrap_or_default();
        let started = monotonic_ns();
        let snapshot = Snapshot::read(cgroup, directory, &owned);
        let lag = last.elapsed();
        last = Instant::now();
        let mut reason = None;
        let label = match shared.active.lock().as_deref_mut() {
            Ok(Some(active)) => {
                active.add(started, &snapshot);
                if active.guarded {
                    reason = guard(settings, &snapshot, active.oom).or_else(|| {
                        (lag > SAMPLE_PERIOD + SAMPLER_LAG)
                            .then(|| format!("telemetry fell {} ms behind", lag.as_millis()))
                    });
                }
                active.case.clone()
            }
            _ => String::new(),
        };
        shared.record(&snapshot, "sample", &label, reason);
        let wake = last + SAMPLE_PERIOD;
        while !shared.stop.load(Ordering::SeqCst) && Instant::now() < wake {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// What a case attained over its `measured` span, or its whole `lifecycle` if never measured.
fn attainment(
    settings: &Settings,
    case: &str,
    lifecycle: [&Snapshot; 2],
    measured: Option<[&Snapshot; 2]>,
    peaks: &Peaks,
    workers: Vec<Value>,
    aborted: Option<String>,
) -> Value {
    let [begin, end] = measured.unwrap_or(lifecycle);
    // Cgroup-wide evidence, hog included: Eon's own is in `owned` (major faults, peak swap).
    let rose = |i: usize| Some(end.reclaim[i]? > begin.reclaim[i]?);
    let memory = settings.profile == Profile::Memory && measured.is_some();
    let attained = rose(1).zip(rose(2)).filter(|_| memory).map(|(a, b)| a && b);
    let at = |i: usize| measured.map(|span| span[i].at.to_string());
    let duration_ns = end.at.saturating_sub(begin.at);
    let delta = |a: Option<u64>, b: Option<u64>| -> Value {
        b.zip(a).and_then(|(b, a)| b.checked_sub(a)).into()
    };
    let reclaim = |i: usize| delta(begin.reclaim[i], end.reclaim[i]);
    let psi_names = [
        "cpu_some",
        "io_some",
        "io_full",
        "memory_some",
        "memory_full",
    ];
    let stall = |i: usize| -> Value {
        delta(begin.psi[i], end.psi[i])
            .as_u64()
            .map(|us| us / 1000)
            .into()
    };
    let share = |i: usize| -> Value {
        match (delta(begin.psi[i], end.psi[i]).as_u64(), duration_ns) {
            (Some(us), ns) if ns > 0 => (us as f64 * 1000.0 / ns as f64).into(),
            _ => Value::Null,
        }
    };
    // Per process from its begin (or first sight) to its last sample, so one that
    // exits or shares its name with a newer one keeps its own delta.
    let deltas = peaks.last.iter().map(|(key, (_, name, last))| {
        let before = begin
            .processes
            .get(key)
            .map(|(_, p)| p.clone())
            .unwrap_or_default();
        let delta = Process {
            count: 1,
            cpu_ticks: last.cpu_ticks.saturating_sub(before.cpu_ticks),
            major_faults: last.major_faults.saturating_sub(before.major_faults),
            rss_kb: 0,
            swap_kb: 0,
            write_bytes: last.write_bytes.saturating_sub(before.write_bytes),
        };
        (name.clone(), delta)
    });
    let owned = named(&deltas.collect::<Vec<_>>())
        .into_iter()
        .map(|(name, delta)| {
            let (rss, swap) = peaks.owned.get(&name).copied().unwrap_or_default();
            (
                name,
                object([
                    ("processes", delta.count.into()),
                    ("cpu_ticks", delta.cpu_ticks.into()),
                    ("major_faults", delta.major_faults.into()),
                    ("peak_rss_kb", rss.into()),
                    ("peak_swap_kb", swap.into()),
                    ("write_bytes", delta.write_bytes.into()),
                ]),
            )
        })
        .collect();
    object([
        ("case", case.into()),
        ("profile", settings.profile.name().into()),
        ("begin_ns", lifecycle[0].at.to_string().into()),
        ("measure_ns", at(0).into()),
        ("stop_ns", at(1).into()),
        ("end_ns", lifecycle[1].at.to_string().into()),
        ("duration_ms", (duration_ns / 1_000_000).into()),
        (
            "psi_stall_ms",
            Value::Object(
                psi_names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| ((*name).to_owned(), stall(i)))
                    .collect(),
            ),
        ),
        (
            "psi_share",
            Value::Object(
                psi_names
                    .iter()
                    .enumerate()
                    .map(|(i, name)| ((*name).to_owned(), share(i)))
                    .collect(),
            ),
        ),
        ("swap_in_pages", delta(begin.vm[0], end.vm[0])),
        ("swap_out_pages", delta(begin.vm[1], end.vm[1])),
        ("major_faults", delta(begin.vm[2], end.vm[2])),
        ("peak_dirty_kb", peaks.dirty_kb.into()),
        ("peak_writeback_kb", peaks.writeback_kb.into()),
        ("min_available_kb", peaks.min_available_kb.into()),
        ("cgroup_oom_events", delta(begin.cgroup[2], end.cgroup[2])),
        ("cgroup_high_events", reclaim(0)),
        ("cgroup_reclaimed_pages", reclaim(1)),
        ("cgroup_anon_refaults", reclaim(2)),
        ("cgroup_reclaim_attained", attained.into()),
        ("owned", Value::Object(owned)),
        ("workers", Value::Array(workers)),
        ("aborted", aborted.into()),
    ])
}

/// `eon-bench pressure-worker KIND DEADLINE_NS AMOUNT DIR REPORT`: one bounded
/// load until SIGTERM or the monotonic deadline, then a JSON report of its work.
pub fn worker(arguments: &[String]) -> Result {
    let [kind, deadline, amount, directory, report] = arguments else {
        return Err("pressure-worker needs kind, deadline, amount, directory and report".into());
    };
    let deadline: u64 = deadline.parse().map_err(failure)?;
    let amount: u64 = amount.parse().map_err(failure)?;
    let directory = Path::new(directory);
    {
        use crate::sys::signal::{Reset, Signal, catch};
        catch(&[Signal::TERM], Reset::Never)
            .map_err(|error| format!("SIGTERM handler: {error}"))?
            .forever();
    }
    let report_ready = std::env::var("EON_BENCH_PRESSURE_READY").is_ok_and(|value| value == "1");
    let ready = std::sync::Once::new();
    let running = |worked| {
        if report_ready && worked {
            ready.call_once(|| {
                let mut stdout = std::io::stdout().lock();
                let _ = stdout.write_all(b"R").and_then(|()| stdout.flush());
            });
        }
        crate::sys::signal::received().is_none() && monotonic_ns() < deadline
    };
    let (work, unit) = match kind.as_str() {
        "cpu" => (cpu(amount, &running), "spin batches"),
        "sequential" => (
            sequential(sequential_file(directory)?, amount, &running)?,
            "bytes buffered",
        ),
        "metadata" => (metadata(directory, amount, &running)?, "fsynced renames"),
        "memory" => (memory(amount, &running), "pages touched"),
        _ => return Err(format!("unknown pressure worker {kind}")),
    };
    let usage = crate::sys::self_usage();
    let [write_bytes, cancelled_write_bytes] = io_written();
    let value = object([
        ("kind", kind.as_str().into()),
        ("amount", amount.into()),
        ("work", work.into()),
        ("unit", unit.into()),
        ("cpu_ms", usage.cpu_ms.into()),
        ("major_faults", usage.major_faults.into()),
        ("write_bytes", write_bytes.into()),
        ("cancelled_write_bytes", cancelled_write_bytes.into()),
        ("stopped_ns", monotonic_ns().to_string().into()),
    ]);
    fs::write(report, value.to_pretty()).map_err(failure)
}

/// Bytes sent toward storage and dirty bytes cancelled, read once the workload's file closed.
#[cfg(target_os = "linux")]
fn io_written() -> [Option<u64>; 2] {
    let io = fs::read_to_string("/proc/self/io").unwrap_or_default();
    ["write_bytes", "cancelled_write_bytes"].map(|key| keyed(&io, key))
}

/// macOS counts disk bytes written and has no cancelled-write counter.
#[cfg(target_os = "macos")]
fn io_written() -> [Option<u64>; 2] {
    [crate::sys::self_disk_written(), None]
}

fn cpu(threads: u64, running: &(impl Fn(bool) -> bool + Sync)) -> u64 {
    thread::scope(|scope| {
        let spinners: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut batches = 0u64;
                    let mut x = 1u64;
                    while running(batches > 0) {
                        for _ in 0..100_000 {
                            x = std::hint::black_box(x.wrapping_mul(6_364_136_223_846_793_005) + 1);
                        }
                        batches += 1;
                    }
                    batches
                })
            })
            .collect();
        spinners.into_iter().map(|s| s.join().unwrap_or(0)).sum()
    })
}

#[cfg(target_os = "linux")]
fn sequential_file(directory: &Path) -> Result<File> {
    fs::OpenOptions::new()
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_TMPFILE)
        .open(directory)
        .map_err(|error| format!("{}: unnamed file: {error}", directory.display()))
}

#[cfg(target_os = "macos")]
fn sequential_file(directory: &Path) -> Result<File> {
    let path = directory.join(format!("sequential-{}", std::process::id()));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|error| format!("{}: temporary file: {error}", path.display()))?;
    fs::remove_file(&path)
        .map_err(|error| format!("{}: unlink temporary file: {error}", path.display()))?;
    Ok(file)
}

/// Buffered writes that rewrite one file of at most `cap` bytes in place, never
/// truncating dirty pages, for writeback to drain. The file has no name before writes, so
/// its blocks return when this process dies, however it dies. Linux uses
/// O_TMPFILE; macOS can leave one empty file if killed between create and unlink.
/// The file closes on return, so the caller reads IO counters only after it.
fn sequential(mut file: File, cap: u64, running: &impl Fn(bool) -> bool) -> Result<u64> {
    let chunk: Vec<u8> = (0..MIB).map(|i| (i % 251) as u8).collect();
    let (mut written, mut offset) = (0u64, 0u64);
    while running(written > 0) {
        if offset + MIB > cap {
            file.seek(SeekFrom::Start(0)).map_err(failure)?;
            offset = 0;
        }
        file.write_all(&chunk).map_err(failure)?;
        offset += MIB;
        written += MIB;
    }
    Ok(written)
}

/// Journal pressure: create, write, fsync, rename, fsync the directory, unlink.
/// A worker killed mid-loop can leave one 4 KiB file in its window's directory.
fn metadata(directory: &Path, size: u64, running: &impl Fn(bool) -> bool) -> Result<u64> {
    let block = vec![0x5a; size as usize];
    let parent = File::open(directory).map_err(failure)?;
    let (temporary, done) = (
        directory.join(format!("metadata-{}.tmp", std::process::id())),
        directory.join(format!("metadata-{}", std::process::id())),
    );
    let mut operations = 0;
    let result = (|| {
        while running(operations > 0) {
            let mut file = File::create(&temporary).map_err(failure)?;
            file.write_all(&block).map_err(failure)?;
            file.sync_all().map_err(failure)?;
            fs::rename(&temporary, &done).map_err(failure)?;
            parent.sync_all().map_err(failure)?;
            fs::remove_file(&done).map_err(failure)?;
            operations += 1;
        }
        Ok(operations)
    })();
    let _ = fs::remove_file(&temporary);
    let _ = fs::remove_file(&done);
    result
}

/// Keeps `mib` of anonymous pages resident by rewriting one byte per page.
fn memory(mib: u64, running: &impl Fn(bool) -> bool) -> u64 {
    let mut pages = vec![0u8; (mib * MIB) as usize];
    let mut touched = 0;
    'outer: loop {
        for chunk in pages.chunks_mut(4096 * 256) {
            if !running(touched > 0) {
                break 'outer;
            }
            for page in chunk.chunks_mut(4096) {
                page[0] = page[0].wrapping_add(1);
                touched += 1;
            }
        }
    }
    std::hint::black_box(&pages);
    touched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(pairs: &[(&'static str, &'static str)]) -> Result<Settings> {
        Settings::parse(&pairs.iter().copied().collect())
    }

    #[test]
    fn settings_reject_bounds_beyond_the_approved_envelope() {
        // A cap that silently grows would let a matrix run exceed what was approved.
        assert_eq!(settings(&[]).unwrap().profile, Profile::None);
        assert!(settings(&[("--pressure", "cpu-all"), ("--pressure-seconds", "121")]).is_err());
        assert!(settings(&[("--pressure", "cpu-all"), ("--pressure-seconds", "9")]).is_err());
        assert!(settings(&[("--pressure", "disk"), ("--pressure-workers", "3")]).is_err());
        assert!(settings(&[("--pressure", "memory")]).is_err());
        assert!(settings(&[("--pressure", "cpu-half"), ("--pressure-workers", "2")]).is_err());
        assert!(settings(&[("--pressure-seconds", "30")]).is_err());
        assert!(settings(&[("--pressure", "fork-bomb")]).is_err());
        let disk = settings(&[("--pressure", "disk"), ("--pressure-workers", "2")]).unwrap();
        assert!(disk.allocated() <= MAX_ALLOCATED);
        assert_eq!(disk.total(), Duration::from_secs(62) * WARM_CASES);
    }

    #[test]
    fn procfs_and_cgroup_parsers_read_the_kernel_formats() {
        let pressure = "some avg10=1.00 avg60=0.50 avg300=0.10 total=123456\n\
                        full avg10=0.00 avg60=0.00 avg300=0.00 total=789\n";
        assert_eq!(psi(pressure), (Some(123456), Some(789)));
        assert_eq!(
            psi("some avg10=0.00 avg60=0.00 avg300=0.00 total=5\n"),
            (Some(5), None)
        );
        assert_eq!(keyed("pswpin 10\npswpout 20\n", "pswpout"), Some(20));
        assert_eq!(
            keyed("MemAvailable:   1024 kB\nDirty: 7 kB\n", "Dirty"),
            Some(7)
        );
        assert_eq!(keyed("low 0\noom 2\noom_kill 1\n", "oom"), Some(2));
        assert_eq!(keyed("pgsteal_kswapd 4\npgsteal 9\n", "pgsteal"), Some(9));
        assert_eq!(limit("max\n"), None);
        assert_eq!(limit("8589934592\n"), Some(8 << 30));
        assert_eq!(
            cgroup_path("0::/user.slice/run-1.scope\n"),
            Some(PathBuf::from("/sys/fs/cgroup/user.slice/run-1.scope"))
        );
    }

    #[test]
    fn guards_trip_on_low_memory_low_disk_new_oom_events_and_lost_counters() {
        let disk = settings(&[("--pressure", "disk")]).unwrap();
        let mut now = Snapshot {
            memory: [Some(8 << 20), None, None, None],
            free: Some(20 * GIB),
            cgroup: [None, None, Some(0)],
            ..Snapshot::default()
        };
        assert_eq!(guard(&disk, &now, Some(0)), None);
        now.memory[0] = Some(6 << 20);
        assert!(
            guard(&disk, &now, Some(0))
                .unwrap()
                .contains("MemAvailable")
        );
        now.memory[0] = Some(8 << 20);
        now.free = Some(9 * GIB);
        assert!(guard(&disk, &now, Some(0)).unwrap().contains("free"));
        now.free = Some(20 * GIB);
        now.cgroup[2] = Some(1);
        assert!(guard(&disk, &now, Some(0)).unwrap().contains("OOM"));
        // A counter a guard cannot read stops pressure instead of leaving it unwatched.
        now.cgroup[2] = None;
        assert!(
            guard(&disk, &now, Some(0))
                .unwrap()
                .contains("memory.events")
        );
        now.cgroup[2] = Some(0);
        now.free = None;
        assert!(guard(&disk, &now, Some(0)).unwrap().contains("free space"));
        now.free = Some(20 * GIB);
        now.memory[0] = None;
        assert!(
            guard(&disk, &now, Some(0))
                .unwrap()
                .contains("MemAvailable")
        );
        let memory =
            settings(&[("--pressure", "memory"), ("--pressure-memory-mib", "64")]).unwrap();
        now.memory[0] = Some(8 << 20);
        (now.cgroup[1], now.swap_max, now.memory[3]) = (Some(0), Some(GIB), Some(8 << 20));
        assert!(
            guard(&memory, &now, None)
                .unwrap()
                .contains("memory.events")
        );
        // Memory pressure keeps half its swap headroom, in the cgroup and on the host.
        for (room, fine) in [(257, true), (256, false)] {
            (now.cgroup[1], now.memory[3]) = (Some(GIB - room * MIB), Some(8 << 20));
            assert_eq!(guard(&memory, &now, Some(0)).is_none(), fine);
            (now.cgroup[1], now.memory[3]) = (Some(0), Some(room << 10));
            assert_eq!(guard(&memory, &now, Some(0)).is_none(), fine);
        }
        (now.memory[3], now.swap_max) = (Some(8 << 20), None);
        assert!(guard(&memory, &now, Some(0)).unwrap().contains("swap"));
    }

    #[test]
    fn memory_refuses_without_a_containing_cgroup_limit_or_headroom() {
        // A hog outside a bounded cgroup, or filling it, its swap or the host, risks swap or OOM.
        let memory =
            settings(&[("--pressure", "memory"), ("--pressure-memory-mib", "64")]).unwrap();
        let root = scratch("cgroup");
        // MiB the cgroup holds and swaps (of 1 GiB), and the host's available and free swap.
        let host = |current: u64, swap: u64, available: u64, swap_free: u64| Snapshot {
            memory: [Some(available << 10), None, None, Some(swap_free << 10)],
            cgroup: [Some(current * MIB), Some(swap * MIB), None],
            swap_max: Some(GIB),
            ..Snapshot::default()
        };
        let plenty = host(128, 0, 65536, 4096);
        let check = |now: &Snapshot| preflight(&memory, &root, Some(&root), now);
        assert!(preflight(&memory, &root, None, &plenty).is_err());
        let (gib, high) = ("1073741824", "104857600");
        for (max, high, current, swap, available, swap_free, why) in [
            ("max", "max", 128, 0, 65536, 4096, "memory.max"),
            (gib, "max", 128, 0, 65536, 4096, ""),
            // What the driver and Eon already hold counts against the limit.
            (gib, "max", 600, 0, 65536, 4096, "already uses"),
            // The hog may not bring the host within the headroom of the guard.
            (gib, "max", 128, 0, 6144 + 512 + 63, 4096, "guard"),
            (gib, "max", 128, 0, 6144 + 512 + 64, 4096, ""),
            // Only `max` means no memory.high, so nothing else falls back to memory.max.
            (gib, "", 128, 0, 65536, 4096, "memory.high"),
            (gib, "1G", 128, 0, 65536, 4096, "memory.high"),
            // 192 - 100 MiB above memory.high must fit in swap with 512 MiB to spare.
            (gib, high, 128, 420, 65536, 4096, ""),
            (gib, high, 128, 421, 65536, 4096, "swap room"),
            (gib, high, 128, 0, 65536, 604, ""),
            (gib, high, 128, 0, 65536, 603, "swap room"),
        ] {
            fs::write(root.join("memory.max"), max).unwrap();
            fs::write(root.join("memory.high"), high).unwrap();
            let refused = check(&host(current, swap, available, swap_free)).err();
            let refused = refused.unwrap_or_default();
            assert_eq!(refused.is_empty(), why.is_empty(), "{why}: {refused}");
            assert!(refused.contains(why), "{why}: {refused}");
        }
        // Every counter the admission needs must be readable, and swap limited.
        let mut unreadable = [(); 5].map(|_| plenty.clone());
        (unreadable[0].memory[0], unreadable[1].memory[3]) = (None, None);
        (unreadable[2].cgroup[1], unreadable[3].swap_max) = (None, None);
        unreadable[4].swap_max = Some(0);
        let room = "swap room";
        let whys = ["MemAvailable", room, room, "memory.swap.max", room];
        for (now, why) in unreadable.iter().zip(whys) {
            let refused = check(now).unwrap_err();
            assert!(refused.contains(why), "{why}: {refused}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let out = std::env::temp_dir().join(format!("eon-bench-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
        out
    }

    /// A controller whose workers run `script` in sh with the worker's arguments
    /// ($1 kind, $4 window directory, $5 report), without the 5 s warm-up.
    #[cfg(target_os = "linux")]
    fn controller(name: &str, script: &str, guard_mib: &'static str) -> (PathBuf, Pressure) {
        controller_in(name, script, guard_mib, own_cgroup())
    }

    #[cfg(target_os = "linux")]
    fn controller_in(
        name: &str,
        script: &str,
        guard_mib: &'static str,
        cgroup: Option<PathBuf>,
    ) -> (PathBuf, Pressure) {
        let out = scratch(name);
        let cpu = settings(&[
            ("--pressure", "cpu-half"),
            ("--pressure-seconds", "10"),
            ("--guard-available-mib", guard_mib),
        ])
        .unwrap();
        let mut pressure = Pressure::open(&cpu, &out, Path::new("/nonexistent"), cgroup).unwrap();
        let sh = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join("sh"))
            .find(|sh| sh.exists())
            .unwrap();
        pressure.worker = vec![sh.into(), "-c".into(), script.into(), "worker".into()];
        pressure.warmup = Duration::ZERO;
        (out, pressure)
    }

    #[cfg(target_os = "linux")]
    fn running(pressure: &Pressure) -> usize {
        let mut workers = pressure.shared.workers.lock().unwrap();
        workers
            .iter_mut()
            .map(|worker| worker.poll().unwrap())
            .filter(Option::is_none)
            .count()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn lost_telemetry_kills_the_workers_at_once_and_fails_the_run() {
        // The sampler stops pressure itself: a driver stuck in a long measurement
        // must not keep a hog running past a tripped guard.
        let (out, mut pressure) = controller("trip", "exec sleep 60", "0");
        let window = pressure.begin("typing").unwrap();
        assert_eq!(running(&pressure), 1);
        *pressure.shared.file.lock().unwrap() = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let tripped = Instant::now();
        while running(&pressure) > 0 {
            assert!(
                tripped.elapsed() < Duration::from_secs(3),
                "worker outlived the trip"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let checked = pressure.check(&window).unwrap_err();
        assert!(checked.contains("telemetry write failed"), "{checked}");
        let ended = pressure.end(window).unwrap_err();
        assert!(
            ended.starts_with("pressure aborted during typing: telemetry write failed"),
            "{ended}"
        );
        let [case] = pressure.cases.as_slice() else {
            panic!("{:?}", pressure.cases);
        };
        assert!(case.get("aborted").and_then(Value::as_str).is_some());
        // The abort fails the run: no later case starts.
        assert!(
            pressure
                .begin("tab-key")
                .map(|_| ())
                .unwrap_err()
                .contains("aborted")
        );
        assert!(pressure.finish().is_err());
        fs::remove_dir_all(&out).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_new_oom_event_kills_the_workers_at_once_and_fails_the_run() {
        // A resource guard tripping mid-window, through the sampler, not only guard(),
        // while every telemetry write blocks: the kill must not wait for the write.
        let cgroup = scratch("oom-cgroup");
        fs::write(cgroup.join("memory.events"), "oom 0\noom_kill 0\n").unwrap();
        let (out, mut pressure) = controller_in("oom", "exec sleep 60", "0", Some(cgroup.clone()));
        let window = pressure.begin("typing").unwrap();
        assert_eq!(running(&pressure), 1);
        // Right after a sample row lands, the next sample is about 1 s away: block
        // its writes (the file lock is the telemetry gate) and add the OOM event.
        let rows = || {
            fs::read_to_string(out.join("telemetry.tsv"))
                .unwrap()
                .lines()
                .count()
        };
        let written = rows();
        while rows() == written {
            thread::sleep(Duration::from_millis(5));
        }
        let gate = pressure.shared.file.lock().unwrap();
        fs::write(cgroup.join("memory.events"), "oom 0\noom_kill 1\n").unwrap();
        let tripped = Instant::now();
        while running(&pressure) > 0 {
            assert!(
                tripped.elapsed() < Duration::from_secs(3),
                "worker outlived the trip while telemetry was blocked"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let blocked = rows();
        drop(gate);
        let ended = pressure.end(window).unwrap_err();
        assert!(
            ended.starts_with("pressure aborted during typing: 1 new OOM events"),
            "{ended}"
        );
        let finished = pressure.finish().unwrap_err();
        assert!(finished.contains("OOM"), "{finished}");
        // The blocked rows were written once the gate opened, the abort among them.
        let telemetry = fs::read_to_string(out.join("telemetry.tsv")).unwrap();
        assert!(telemetry.lines().count() > blocked);
        assert!(
            telemetry
                .lines()
                .any(|row| row.split('\t').nth(1) == Some("abort"))
        );
        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(&cgroup).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn telemetry_lost_after_the_last_window_still_fails_the_run() {
        let out = scratch("late-loss");
        let none = settings(&[]).unwrap();
        let mut pressure = Pressure::start(&none, &out, Path::new("/nonexistent")).unwrap();
        let window = pressure.begin("typing").unwrap();
        pressure.end(window).unwrap();
        // The last window closed cleanly; the sampler then loses its file during shutdown.
        *pressure.shared.file.lock().unwrap() = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let lost = Instant::now();
        while pressure.shared.aborted().unwrap().is_none() {
            assert!(
                lost.elapsed() < Duration::from_secs(3),
                "the sampler kept going"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let finished = pressure.finish().unwrap_err();
        assert!(finished.contains("telemetry write failed"), "{finished}");
        fs::remove_dir_all(&out).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unsafe_starting_conditions_start_no_worker() {
        let marker = scratch("unsafe-marker").join("started");
        let script = format!("touch '{}'; exec sleep 60", marker.display());
        // No host has the 1 TiB the guard demands, so MemAvailable is always below it.
        let (out, mut pressure) = controller("unsafe", &script, "1048576");
        let refused = pressure.begin("typing").map(|_| ()).unwrap_err();
        assert!(refused.contains("cannot start under pressure"), "{refused}");
        assert!(refused.contains("MemAvailable"), "{refused}");
        thread::sleep(Duration::from_millis(100));
        assert!(!marker.exists());
        assert!(pressure.shared.workers.lock().unwrap().is_empty());
        assert!(pressure.shared.active.lock().unwrap().is_none());
        pressure.finish().unwrap();
        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(marker.parent().unwrap()).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn failed_starts_keep_one_record_and_clean_up() {
        // A case that never got to measure must still show in result.json, with why.
        let cgroup = scratch("failed-cgroup");
        let events = cgroup.join("memory.events");
        fs::write(&events, "oom 0\noom_kill 0\n").unwrap();
        let trip = format!("printf 'oom 0\\noom_kill 1\\n' > {events:?}; exec sleep 60");
        let sleep = "exec sleep 60";
        for (guard, script, worker, expected) in [
            ("1048576", sleep, None, "cannot start under pressure"),
            ("0", sleep, Some("/none"), "did not start"),
            ("0", &trip, None, "OOM"),
        ] {
            let (out, mut pressure) = controller_in("failed", script, guard, Some(cgroup.clone()));
            pressure.worker[0] = worker.map_or(pressure.worker[0].clone(), Into::into);
            // The guard trip ends the warm-up early, so nothing waits it out.
            pressure.warmup = Duration::from_secs(10);
            let error = pressure.begin("typing").map(|_| ()).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert_eq!(pressure.cases.len(), 1);
            let case = pressure.cases[0].clone();
            let aborted = case.get("aborted").and_then(Value::as_str);
            assert!(aborted.is_some_and(|a| a.contains(expected)), "{error}");
            let min = case.get("min_available_kb").and_then(Value::as_u64);
            assert_eq!(case.get("measure_ns"), Some(&Value::Null));
            assert!(pressure.shared.workers.lock().unwrap().is_empty());
            assert!(pressure.shared.active.lock().unwrap().is_none());
            assert!(!out.join("pressure/typing").exists());
            let _ = pressure.finish();
            let telemetry = fs::read_to_string(out.join("telemetry.tsv")).unwrap();
            let marked = |kind: &str| telemetry.contains(&format!("\t{kind}\ttyping\t"));
            assert!(marked("begin") && marked("end") && !marked("measure"));
            // The record's peaks span the window from its begin snapshot.
            let begin = telemetry.lines().find(|row| row.contains("\tbegin\t"));
            let available = begin.and_then(|row| row.split('\t').nth(11)?.parse().ok());
            assert!(min.is_some() && min <= available, "{min:?} {available:?}");
            fs::remove_dir_all(&out).unwrap();
        }
        fs::remove_dir_all(&cgroup).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_worker_that_ends_early_fails_its_case_and_is_never_signalled() {
        let (out, mut pressure) = controller(
            "early",
            r#"while [ ! -e "$4/stop" ]; do sleep 0.05; done; exit 0"#,
            "0",
        );
        let window = pressure.begin("typing").unwrap();
        fs::write(window.directory.join("stop"), "").unwrap();
        let stopped = Instant::now();
        let error = loop {
            if let Err(error) = pressure.check(&window) {
                break error;
            }
            assert!(stopped.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(20));
        };
        assert!(error.contains("ended early"), "{error}");
        // check reaped it; the kept status is what stops end signalling its PID.
        assert!(pressure.shared.workers.lock().unwrap()[0].status.is_some());
        let ended = pressure.end(window).unwrap_err();
        assert!(ended.contains("ended before the window closed"), "{ended}");
        assert!(
            !ended.contains("did not stop") && !ended.contains("failed"),
            "{ended}"
        );
        pressure.finish().unwrap();
        fs::remove_dir_all(&out).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_case_that_outlasts_its_window_fails_after_measuring() {
        // Workers stop at the window's deadline, so samples taken after it ran unpressured.
        // Their stop is not measured: the trap's `high 9` lands after the stop snapshot.
        let cgroup = scratch("overrun-cgroup");
        let events = cgroup.join("memory.events");
        fs::write(&events, "oom 0\nhigh 0\n").unwrap();
        let script = format!(
            r#"trap 'printf "oom 0\nhigh 9\n" > {events:?}; echo "{{}}" > "$5"; exit 0' TERM; : > "$4/ready"; while :; do sleep 0.05; done"#
        );
        let (out, mut pressure) = controller_in("overrun", &script, "0", Some(cgroup.clone()));
        let mut window = pressure.begin("typing").unwrap();
        let started = Instant::now();
        while !window.directory.join("ready").exists() {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(pressure.check(&window), Ok(()));
        window.deadline = Instant::now();
        let ended = pressure.end(window).unwrap_err();
        assert!(
            ended.contains("window ended before typing finished"),
            "{ended}"
        );
        // The worker itself stopped cleanly on SIGTERM with its report.
        assert!(!ended.contains("worker"), "{ended}");
        assert_eq!(pressure.cases.len(), 1);
        let high = pressure.cases[0].get("cgroup_high_events");
        assert_eq!(high, Some(&Value::from(0)));
        pressure.finish().unwrap();
        let telemetry = fs::read_to_string(out.join("telemetry.tsv")).unwrap();
        let high = COLUMNS.split('\t').position(|c| c == "cgroup_high");
        let end = telemetry.lines().find(|r| r.contains("\tend\t")).unwrap();
        assert_eq!(high.and_then(|i| end.split('\t').nth(i)), Some("9"));
        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(&cgroup).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn boundaries_keep_unmeasured_peaks_and_guard_the_stop_snapshot() {
        let cgroup = scratch("stop-cgroup");
        let events = cgroup.join("memory.events");
        fs::write(&events, "oom 0\noom_kill 0\n").unwrap();
        let (out, mut pressure) = controller_in("stop", "exec sleep 60", "0", Some(cgroup.clone()));
        let mut window = pressure.begin("late").unwrap();
        let mut guard = pressure.shared.active.lock().unwrap();
        let active = guard.as_mut().unwrap();
        // The cutoff for samples follows the end of the measure snapshot's read.
        assert!(active.since > window.measure.as_ref().map(|measure| measure.at));
        active.lifecycle.min_available_kb = Some(1); // seen in warm-up
        drop(guard);
        // A lost measure row, late trip or deadline leaves the window unmeasured.
        window.measure = None;
        assert!(pressure.close(window, Some("late".into())).is_err());
        let case = pressure.cases[0].clone();
        let min = case.get("min_available_kb").and_then(Value::as_u64);
        assert_eq!(min, Some(1));
        assert_eq!(case.get("measure_ns"), Some(&Value::Null));
        // An OOM event after the last sample must still fail the case it hit.
        let window = pressure.begin("typing").unwrap();
        // No sampler tick may see the event first.
        pressure.shared.stop.store(true, Ordering::SeqCst);
        pressure.sampler.take().unwrap().join().unwrap();
        fs::write(&events, "oom 0\noom_kill 1\n").unwrap();
        assert!(pressure.end(window).unwrap_err().contains("OOM"));
        let _ = pressure.finish();
        fs::remove_dir_all(&out).unwrap();
        fs::remove_dir_all(&cgroup).unwrap();
    }

    #[cfg(target_os = "linux")]
    fn start_time(pid: u32) -> String {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        stat.rsplit_once(") ")
            .unwrap()
            .1
            .split_whitespace()
            .nth(19)
            .unwrap()
            .to_owned()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn every_case_gets_marked_telemetry_and_an_attainment_record() {
        // Without the markers and record, a matrix result could not say what pressure a case saw.
        let out = scratch("telemetry");
        let none = settings(&[]).unwrap();
        let mut pressure = Pressure::start(&none, &out, Path::new("/nonexistent")).unwrap();
        // Only a PID whose start time still matches is attributed (no PID-reuse
        // sampling), and a process that exits mid-case keeps its counters.
        let mut short = Command::new("sleep").arg("0.2").spawn().unwrap();
        let me = std::process::id();
        pressure.track(&BTreeMap::from([
            (me, start_time(me)),
            (short.id(), start_time(short.id())),
            (1, "0".to_owned()),
        ]));
        let window = pressure.begin("typing").unwrap();
        assert_eq!(pressure.check(&window), Ok(()));
        short.wait().unwrap();
        pressure.end(window).unwrap();
        pressure.finish().unwrap();
        let telemetry = fs::read_to_string(out.join("telemetry.tsv")).unwrap();
        let mut rows = telemetry.lines();
        assert_eq!(rows.next(), Some(COLUMNS));
        let columns = COLUMNS.split('\t').count();
        let marker = |kind: &str| -> Vec<&str> {
            let row = telemetry
                .lines()
                .find(|row| row.split('\t').nth(1) == Some(kind))
                .unwrap();
            row.split('\t').collect()
        };
        for kind in ["begin", "measure", "stop", "end"] {
            let row = marker(kind);
            assert_eq!(row.len(), columns, "{row:?}");
            assert_eq!(row[2], "typing");
        }
        let [case] = pressure.cases.as_slice() else {
            panic!("{:?}", pressure.cases);
        };
        assert_eq!(case.get("case").and_then(Value::as_str), Some("typing"));
        assert_eq!(case.get("workers").and_then(Value::as_array), Some(&[][..]));
        assert!(
            case.get("psi_stall_ms")
                .and_then(|p| p.get("cpu_some"))
                .is_some()
        );
        assert_eq!(case.get("aborted"), Some(&Value::Null));
        let owned = case.get("owned").and_then(Value::as_object).unwrap();
        assert_eq!(owned.len(), 2, "{owned:?}");
        for (name, process) in owned {
            assert_eq!(
                process.get("processes").and_then(Value::as_u64),
                Some(1),
                "{name}"
            );
        }
        assert!(owned.iter().any(|(name, _)| name == "sleep"), "{owned:?}");
        // The measured span sits in the window, and its peaks include the measure snapshot.
        let number = |text: &str| text.parse::<u64>().unwrap();
        let ns = |key: &str| number(case.get(key).and_then(Value::as_str).unwrap());
        let span = ["begin_ns", "measure_ns", "stop_ns", "end_ns"].map(ns);
        assert!(span.is_sorted(), "{span:?}");
        let measure = marker("measure");
        let field = |key: &str| case.get(key).and_then(Value::as_u64).unwrap();
        assert!(field("peak_dirty_kb") >= number(measure[12]));
        assert!(field("peak_writeback_kb") >= number(measure[13]));
        assert!(field("min_available_kb") <= number(measure[11]));
        assert!(!out.join("pressure").exists());
        fs::remove_dir_all(&out).unwrap();
    }

    #[test]
    fn attainment_spans_measure_to_stop_and_reports_contained_reclaim() {
        // Warm-up and worker stop must not dilute what a case measured.
        let memory =
            settings(&[("--pressure", "memory"), ("--pressure-memory-mib", "64")]).unwrap();
        let cpu = settings(&[("--pressure", "cpu-half")]).unwrap();
        let snap = |at, n| Snapshot {
            at,
            vm: [Some(n); 3],
            reclaim: [Some(n); 3],
            ..Snapshot::default()
        };
        let (begin, measure, end) = (snap(0, 0), snap(5_000_000_000, 10), snap(17 << 30, 99));
        let mut stop = snap(15_000_000_000, 30);
        let record = |s: &Settings, stop: &Snapshot, measured: bool| {
            let span = measured.then_some([&measure, stop]);
            let peaks = Peaks::default();
            let case = attainment(s, "case", [&begin, &end], span, &peaks, vec![], None);
            let get = |key| case.get(key).and_then(Value::as_u64);
            let keys = ["duration_ms", "swap_in_pages", "cgroup_high_events"];
            (keys.map(get), case.get("cgroup_reclaim_attained").cloned())
        };
        let counts = [Some(10_000), Some(20), Some(20)];
        assert_eq!(record(&memory, &stop, true), (counts, Some(true.into())));
        // Null, never absent, when unmeasured or outside the memory profile.
        assert_eq!(record(&memory, &stop, false).1, Some(Value::Null));
        assert_eq!(record(&cpu, &stop, true).1, Some(Value::Null));
        // Reclaim without anon refaults never swapped anything back in.
        stop.reclaim[2] = Some(10);
        assert_eq!(record(&memory, &stop, true).1, Some(false.into()));
    }

    #[test]
    fn samples_read_across_a_boundary_stay_out_of_the_peaks() {
        // The sampler reads outside the active lock, so a sample can land after a boundary.
        let snap = |at, kb| Snapshot {
            at,
            memory: [Some(kb), Some(kb), None, None],
            processes: BTreeMap::from([((1, String::new()), (kb.to_string(), Default::default()))]),
            ..Snapshot::default()
        };
        let mut active = Active::default();
        active.cross(0, &snap(0, 900), true); // warm-up, which measure restarts
        active.add(0, &snap(0, 1)); // read before begin, landed after it
        let mut m = snap(10, 500); // the measure snapshot, which reads 10 CPU ticks
        m.processes.values_mut().for_each(|p| p.1.cpu_ticks = 10);
        active.cross(10, &m, true);
        active.add(9, &snap(12, 100)); // read before measure with fewer ticks, stamped after it
        let (_, name, last) = &active.lifecycle.last[&(1, String::new())];
        assert_eq!((name.as_str(), last.cpu_ticks), ("100", 10)); // newest name, highest ticks
        active.add(11, &snap(11, 300));
        active.cross(20, &snap(20, 400), false);
        active.add(15, &snap(15, 50)); // read before stop, landed after it
        active.add(21, &snap(21, 10));
        let (peaks, all) = (&active.peaks, &active.lifecycle); // lifecycle keeps warm-up
        assert_eq!((peaks.dirty_kb, peaks.min_available_kb), (500, Some(300)));
        assert_eq!((all.dirty_kb, all.min_available_kb), (900, Some(100)));
    }

    #[test]
    fn sequential_wraps_without_dropping_its_written_range() {
        // Truncating at a wrap cancels dirty pages before writeback reaches the disk.
        let path = scratch("sequential-wrap").join("file");
        let writes = std::cell::Cell::new(0);
        let running = |_| writes.replace(writes.get() + 1) < 3;
        let file = File::create(&path).unwrap();
        assert_eq!(sequential(file, 2 * MIB, &running).unwrap(), 3 * MIB);
        assert_eq!(fs::metadata(&path).unwrap().len(), 2 * MIB);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn sequential_file_is_private_unlinked_and_on_the_requested_filesystem() {
        use std::os::unix::fs::MetadataExt;

        let directory = scratch("sequential-file");
        let mut file = sequential_file(&directory).unwrap();
        let metadata = file.metadata().unwrap();
        assert_eq!(metadata.dev(), fs::metadata(&directory).unwrap().dev());
        assert_eq!(metadata.mode() & 0o777, 0o600);
        assert_eq!(metadata.nlink(), 0);
        file.write_all(b"pressure").unwrap();
        assert_eq!(file.metadata().unwrap().len(), 8);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        drop(file);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        fs::remove_dir(&directory).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sequential_file_refuses_to_overwrite_an_existing_file() {
        let directory = scratch("sequential-existing");
        let path = directory.join(format!("sequential-{}", std::process::id()));
        fs::write(&path, b"keep").unwrap();
        assert!(sequential_file(&directory).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"keep");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn workers_stop_at_their_deadline_and_leave_no_files() {
        // A worker that outlives its window or leaves files behind would leak pressure.
        let directory =
            std::env::temp_dir().join(format!("eon-bench-workers-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let until = monotonic_ns() + 200_000_000;
        let running = |_| monotonic_ns() < until;
        let started = Instant::now();
        assert!(cpu(1, &running) > 0);
        assert!(started.elapsed() < Duration::from_secs(2));
        let until = monotonic_ns() + 200_000_000;
        let running = |_| monotonic_ns() < until;
        assert!(
            sequential(sequential_file(&directory).unwrap(), 2 * MIB, &running).unwrap() >= MIB
        );
        let until = monotonic_ns() + 200_000_000;
        let running = |_| monotonic_ns() < until;
        assert!(metadata(&directory, 4096, &running).unwrap() > 0);
        let until = monotonic_ns() + 100_000_000;
        let running = |_| monotonic_ns() < until;
        assert!(memory(1, &running) >= 256);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        fs::remove_dir(&directory).unwrap();
    }
}
