//! Whole-machine CPU and memory use and one filesystem's use for the Eon Bar
//! (`docs/PRESENTATION.md`): on Linux from `/proc/stat`'s aggregate and per-CPU lines and
//! `/proc/meminfo`, on macOS from the Mach host statistics, and on both from `statvfs`.

pub use eon_workspace_protocol::launch::BarLoad;
use eon_workspace_protocol::launch::Levels;
use std::collections::VecDeque;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The Symbols Nerd Font icons that lead the CPU, RAM and disk labels: `nf-oct-cpu`,
/// `nf-fa-memory` and `nf-fa-hard_drive`. Hover and accessibility name each reading in words.
pub(crate) const CPU_ICON: char = '\u{f4bc}';
pub(crate) const RAM_ICON: char = '\u{efc5}';
pub(crate) const DISK_ICON: char = '\u{f0a0}';

/// How loaded a CPU, RAM or disk chip shows the machine; only load beyond normal colours it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Load {
    Normal,
    Notice,
    High,
    Critical,
}

impl Load {
    /// Inclusive whole-percent levels; equal levels select the stronger grade.
    fn of(percent: u64, [notice, warning, critical]: Levels) -> Self {
        if percent >= u64::from(critical) {
            Self::Critical
        } else if percent >= u64::from(warning) {
            Self::High
        } else if percent >= u64::from(notice) {
            Self::Notice
        } else {
            Self::Normal
        }
    }
}

/// The levels Venus rates the CPU, RAM and disk chips by when Eon passes none.
pub const DEFAULT_LOAD: BarLoad = BarLoad {
    ram: [60, 75, 90],
    cpu: [60, 75, 90],
    disk: [60, 75, 90],
    cpu_average_seconds: 30,
    cpu_temperature_celsius: [85, 95],
};

/// `part` of `whole` in whole percent, rounded to nearest; `whole` must be positive.
fn percent(part: u64, whole: u64) -> u64 {
    ((u128::from(part) * 200 + u128::from(whole)) / (u128::from(whole) * 2)) as u64
}

/// Symbols Nerd Font's expansion card, approved for the GPU chip.
pub(crate) const GPU_ICON: char = '\u{f08ae}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuStatus {
    Active,
    Suspended,
    Unavailable,
    Unsupported,
}

/// Sampler identity and actual measurement, retained for the system-reading parity owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuDevice {
    pub pci_bus_id: String,
    pub name: Option<String>,
    pub percent: Option<u64>,
    pub status: GpuStatus,
}

/// The busiest available NVIDIA GPU; sleeping is displayed as zero, never measured as zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuUse {
    pub devices: Vec<GpuDevice>,
    pub(crate) percent: u64,
    pub(crate) label: String,
    pub(crate) tooltip: String,
    pub(crate) description: String,
}

impl GpuUse {
    const QUERY_TIMEOUT: Duration = Duration::from_secs(1);

    /// Keeps brief lock contention from refitting the bar, while bounding a hung peer's stale value.
    pub fn update(
        current: &mut Option<Self>,
        busy_since: &mut Option<Instant>,
        reading: std::io::Result<Option<Self>>,
        now: Instant,
        poll_interval: Duration,
    ) -> bool {
        let reading = match reading {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                let since = *busy_since.get_or_insert(now);
                let budget = Self::QUERY_TIMEOUT + poll_interval;
                if now.saturating_duration_since(since) < budget {
                    return false;
                }
                None
            }
            reading => {
                *busy_since = None;
                reading.unwrap_or(None)
            }
        };
        let changed = *current != reading;
        *current = reading;
        changed
    }

    pub fn read(interval: Duration) -> std::io::Result<Option<Self>> {
        #[cfg(target_os = "linux")]
        {
            let cache = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|path| path.join("eon-gpu-v1"))
                .unwrap_or_default();
            Self::read_in(
                Path::new("/sys/bus/pci/devices"),
                &cache,
                interval,
                &mut gpu_boot_time,
                &mut query_gpu,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = interval;
            Ok(None)
        }
    }

    #[cfg(target_os = "linux")]
    fn read_in(
        pci: &Path,
        cache: &Path,
        interval: Duration,
        now: &mut impl FnMut() -> Duration,
        query: &mut impl FnMut(&str) -> Option<(u64, String)>,
    ) -> std::io::Result<Option<Self>> {
        use std::io::Read;
        let mut devices = std::fs::read_dir(pci)?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let bdf = entry.file_name().into_string().ok()?;
                (gpu_pci_id(&bdf).as_deref() == Some(bdf.as_str())).then_some(())?;
                let path = entry.path();
                let class = std::fs::read_to_string(path.join("class")).ok()?;
                class.trim().starts_with("0x03").then_some(())?;
                let vendor = std::fs::read_to_string(path.join("vendor")).ok()?;
                let device = std::fs::read_to_string(path.join("device")).ok()?;
                Some((bdf, vendor.trim() == "0x10de", device.trim().to_owned()))
            })
            .collect::<Vec<_>>();
        devices.sort();
        let mut contention = None;
        let mut cache_lock = match gpu_cache_lock(cache).transpose() {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                contention = Some(error);
                None
            }
            result => result?,
        };
        let mut gate = cache_lock.as_mut().map(|lock| &mut lock.file);
        let wait = devices.iter().filter(|(_, nvidia, _)| *nvidia).fold(
            gpu_interval(interval, None),
            |wait, (bdf, _, _)| {
                let delay =
                    std::fs::read_to_string(pci.join(bdf).join("power/autosuspend_delay_ms")).ok();
                wait.max(gpu_interval(interval, delay.as_deref()))
            },
        );
        let mut last = Vec::new();
        let gate_read = gate
            .as_mut()
            .is_some_and(|file| file.take(257).read_to_end(&mut last).is_ok());
        let last = serde_json::from_slice::<serde_json::Value>(&last)
            .ok()
            .filter(|value| value["version"] == 1);
        let boot = now();
        let ready = gate_read && gpu_gate_ready(last.as_ref(), wait, boot);
        let boot_ns = u64::try_from(boot.as_nanos()).unwrap_or(u64::MAX);
        let start = last
            .as_ref()
            .and_then(|value| value["last_gpu"].as_str())
            .and_then(|last| devices.iter().position(|(bdf, _, _)| bdf == last))
            .map_or(0, |index| index + 1);
        let selected = devices
            .iter()
            .cycle()
            .skip(start)
            .take(devices.len())
            .find(|(bdf, nvidia, _)| {
                *nvidia
                    && std::fs::read_to_string(pci.join(bdf).join("power/runtime_status"))
                        .is_ok_and(|state| state.trim() == "active")
            })
            .map(|(bdf, _, _)| bdf.clone());
        let mut active_waiting = false;
        let mut rows = Vec::new();
        for (bdf, nvidia, device_id) in &devices {
            let path = pci.join(bdf);
            let mut name = None;
            let mut percent = None;
            let mut status = if *nvidia {
                GpuStatus::Unavailable
            } else {
                GpuStatus::Unsupported
            };
            if *nvidia {
                let mut file = gate.as_ref().and_then(|_| gpu_cache_file(&cache.join(bdf)));
                if let Some(file) = &mut file {
                    let mut bytes = Vec::new();
                    if file.take(4097).read_to_end(&mut bytes).is_ok()
                        && bytes.len() <= 4096
                        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                        && value["version"] == 1
                        && value["pci_bus_id"].as_str() == Some(bdf)
                        && value["device_id"].as_str() == Some(device_id)
                    {
                        name = value["name"]
                            .as_str()
                            .filter(|name| gpu_name(name))
                            .map(str::to_owned);
                        percent = value["percent"].as_u64().filter(|value| *value <= 100);
                    }
                }
                let power = || std::fs::read_to_string(path.join("power/runtime_status")).ok();
                match power().as_deref().map(str::trim) {
                    Some("suspended") => {
                        status = GpuStatus::Suspended;
                        percent = None;
                    }
                    Some("active") => {
                        active_waiting = true;
                        if let Some(file) = &mut file {
                            if ready && selected.as_ref() == Some(bdf) {
                                percent = None;
                                let pending = serde_json::json!({"version":1,"pci_bus_id":bdf,"device_id":device_id,"name":name,"percent":null});
                                let marker = serde_json::json!({"version":1,"last_gpu":bdf,"boot_ns":boot_ns});
                                if gpu_cache_store(file, &pending).is_some()
                                    && gate.as_mut().is_some_and(|gate| gpu_cache_store(gate, &marker).is_some())
                                    // Vendor initialization can touch peers: guard every NVIDIA device.
                                    && devices.iter().filter(|(_, nvidia, _)| *nvidia).all(|(id, _, _)| {
                                        std::fs::read_to_string(pci.join(id).join("power/runtime_status"))
                                            .is_ok_and(|state| state.trim() == "active")
                                    })
                                {
                                    if let Some((use_percent, measured_name)) = query(bdf)
                                        .filter(|(value, name)| *value <= 100 && gpu_name(name))
                                    {
                                        percent = Some(use_percent);
                                        name = Some(measured_name);
                                    }
                                    let boot_ns =
                                        u64::try_from(now().as_nanos()).unwrap_or(u64::MAX);
                                    let marker = serde_json::json!({"version":1,"last_gpu":bdf,"boot_ns":boot_ns});
                                    let value = serde_json::json!({"version":1,"pci_bus_id":bdf,"device_id":device_id,"name":name,"percent":percent});
                                    if gpu_cache_store(file, &value).is_none()
                                        || !gate.as_mut().is_some_and(|gate| {
                                            gpu_cache_store(gate, &marker).is_some()
                                        })
                                    {
                                        percent = None;
                                    }
                                }
                            }
                            if percent.is_some() {
                                status = GpuStatus::Active;
                            }
                        }
                        // A suspend during a query never leaves a stale active percentage.
                        if power().as_deref().map(str::trim) == Some("suspended") {
                            percent = None;
                            status = GpuStatus::Suspended;
                        }
                    }
                    _ => {
                        percent = None;
                    }
                }
            }
            rows.push(GpuDevice {
                pci_bus_id: bdf.clone(),
                name,
                percent,
                status,
            });
        }
        let reading = Self::of(rows);
        if reading.is_none()
            && active_waiting
            && let Some(error) = contention
        {
            return Err(error);
        }
        Ok(reading)
    }

    #[cfg_attr(
        all(not(target_os = "linux"), not(test)),
        expect(dead_code, reason = "GPU sampling is Linux-only")
    )]
    pub(crate) fn of(devices: Vec<GpuDevice>) -> Option<Self> {
        let percent = devices
            .iter()
            .filter_map(|gpu| {
                if gpu.status == GpuStatus::Suspended {
                    Some(0)
                } else {
                    gpu.percent
                }
            })
            .max()?;
        let facts = devices
            .iter()
            .map(|gpu| {
                let name = gpu.name.as_deref().unwrap_or("GPU");
                let value = match gpu.status {
                    GpuStatus::Suspended => "asleep, not queried".into(),
                    GpuStatus::Active => format!("{}%", gpu.percent?),
                    GpuStatus::Unavailable => "unavailable".into(),
                    GpuStatus::Unsupported => "unsupported".into(),
                };
                Some(format!("{name} · {}: {value}", gpu.pci_bus_id))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            percent,
            label: format!("{GPU_ICON} {percent}%"),
            tooltip: format!("GPU\n{}", facts.join("\n")),
            description: format!("GPU use {percent}%; {}", facts.join("; ")),
            devices,
        })
    }
}

#[cfg(target_os = "linux")]
fn gpu_boot_time() -> Duration {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    Duration::new(
        u64::try_from(time.tv_sec).unwrap_or(0),
        u32::try_from(time.tv_nsec).unwrap_or(0),
    )
}

#[cfg(target_os = "linux")]
fn gpu_gate_ready(gate: Option<&serde_json::Value>, wait: Duration, boot: Duration) -> bool {
    let Some(stamp) = gate.and_then(|gate| gate["boot_ns"].as_u64()) else {
        return true;
    };
    let stamp = Duration::from_nanos(stamp);
    stamp > boot || boot - stamp >= wait
}

#[cfg(target_os = "linux")]
fn gpu_interval(configured: Duration, delay: Option<&str>) -> Duration {
    let delay = delay
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|milliseconds| {
            Duration::from_millis(milliseconds).saturating_add(Duration::from_secs(1))
        })
        .unwrap_or_default();
    configured.max(Duration::from_secs(5)).max(delay)
}

#[cfg(target_os = "linux")]
fn gpu_cache_store(file: &mut std::fs::File, value: &serde_json::Value) -> Option<()> {
    use std::io::{Seek, SeekFrom, Write};
    file.seek(SeekFrom::Start(0)).ok()?;
    let bytes = value.to_string();
    file.write_all(bytes.as_bytes()).ok()?;
    file.set_len(bytes.len() as u64).ok()
}

#[cfg(target_os = "linux")]
fn gpu_cache_file(path: &Path) -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    (metadata.is_file()
        && metadata.nlink() == 1
        && metadata.mode() & 0o077 == 0
        && metadata.uid() == std::fs::metadata("/proc/self").ok()?.uid())
    .then_some(file)
}

#[cfg(target_os = "linux")]
struct GpuQueryLock {
    file: std::fs::File,
}

#[cfg(target_os = "linux")]
impl Drop for GpuQueryLock {
    fn drop(&mut self) {
        // A child can inherit the locked file description until it runs a new program.
        let _ = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::NonBlockingUnlock);
    }
}

#[cfg(target_os = "linux")]
fn gpu_cache_lock(cache: &Path) -> Option<std::io::Result<GpuQueryLock>> {
    use std::os::unix::fs::DirBuilderExt;
    if !cache.is_absolute() {
        return None;
    }
    if !cache.exists() {
        std::fs::DirBuilder::new().mode(0o700).create(cache).ok()?;
    }
    let metadata = std::fs::symlink_metadata(cache).ok()?;
    if !metadata.is_dir()
        || metadata.mode() & 0o077 != 0
        || metadata.uid() != std::fs::metadata("/proc/self").ok()?.uid()
    {
        return None;
    }
    let lock = gpu_cache_file(&cache.join("query.lock"))?;
    Some(
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
            .map(|()| GpuQueryLock { file: lock })
            .map_err(Into::into),
    )
}

#[cfg(target_os = "linux")]
fn gpu_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
}

#[cfg(target_os = "linux")]
fn gpu_pci_id(value: &str) -> Option<String> {
    let mut parts = value.split(':');
    let domain = u16::from_str_radix(parts.next()?, 16).ok()?;
    let bus = u8::from_str_radix(parts.next()?, 16).ok()?;
    let (device, function) = parts.next()?.split_once('.')?;
    if parts.next().is_some() {
        return None;
    }
    let device = u8::from_str_radix(device, 16).ok()?;
    let function = u8::from_str_radix(function, 16).ok()?;
    (device <= 31 && function <= 7)
        .then(|| format!("{domain:04x}:{bus:02x}:{device:02x}.{function:x}"))
}

#[cfg(target_os = "linux")]
fn gpu_record(bdf: &str, bytes: &[u8]) -> Option<(u64, String)> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    if text.lines().count() != 1 {
        return None;
    }
    let mut fields = text.splitn(3, ',');
    (gpu_pci_id(fields.next()?.trim()).as_deref() == Some(bdf)).then_some(())?;
    let percent = fields
        .next()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|value| *value <= 100)?;
    let name = fields.next()?.trim();
    let name = if let Some(quoted) = name.strip_prefix('"') {
        let quoted = quoted.strip_suffix('"')?;
        if quoted.replace("\"\"", "").contains('"') {
            return None;
        }
        quoted.replace("\"\"", "\"")
    } else {
        if name.contains('"') {
            return None;
        }
        name.to_owned()
    };
    gpu_name(&name).then_some((percent, name))
}

#[cfg(target_os = "linux")]
fn query_gpu(bdf: &str) -> Option<(u64, String)> {
    let mut command = crate::external_command("nvidia-smi");
    command.args([
        &format!("--id={bdf}"),
        "--query-gpu=pci.bus_id,utilization.gpu,name",
        "--format=csv,noheader,nounits",
    ]);
    gpu_command_output(&mut command, GpuUse::QUERY_TIMEOUT)
        .and_then(|bytes| gpu_record(bdf, &bytes))
}

#[cfg(target_os = "linux")]
fn gpu_command_output(command: &mut std::process::Command, timeout: Duration) -> Option<Vec<u8>> {
    use std::process::Stdio;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = eon_process::run(command, &eon_process::Limits::new(timeout, 4096)).ok()?;
    output.status.success().then_some(output.stdout)
}

/// Cumulative whole-machine CPU time since boot, in kernel ticks, and the logical CPUs online.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    busy: u64,
    total: u64,
    cpus: usize,
    per_cpu: Option<Vec<(usize, [u64; 8])>>,
    name: Option<&'static str>,
    temperature: Option<u64>,
    load_average: Option<String>,
}

impl CpuTimes {
    /// Reads `/proc/stat` on Linux and the host CPU load on macOS; other platforms have no
    /// reading.
    #[must_use]
    pub fn read() -> Option<Self> {
        static NAME: OnceLock<Option<String>> = OnceLock::new();
        static TEMPERATURE_INPUT: Mutex<Option<TemperatureInput>> = Mutex::new(None);
        let mut times = if cfg!(target_os = "linux") {
            Self::parse(&std::fs::read_to_string("/proc/stat").ok()?)?
        } else {
            let (ticks, cpus) = host::cpu_load()?;
            let mut times = Self::from_host_ticks(ticks, cpus);
            times.per_cpu = host::per_cpu_load().map(|per_cpu| {
                per_cpu
                    .into_iter()
                    .enumerate()
                    .map(|(id, [user, system, idle, nice])| {
                        (
                            id,
                            [
                                u64::from(user),
                                u64::from(nice),
                                u64::from(system),
                                u64::from(idle),
                                0,
                                0,
                                0,
                                0,
                            ],
                        )
                    })
                    .collect()
            });
            times
        };
        times.name = NAME
            .get_or_init(|| {
                if cfg!(target_os = "linux") {
                    let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
                    info.lines()
                        .filter_map(|line| line.split_once(':'))
                        .find_map(|(key, value)| {
                            (key.trim() == "model name")
                                .then(|| clean_cpu_name(value))
                                .flatten()
                        })
                } else {
                    host::cpu_name().and_then(|name| clean_cpu_name(&name))
                }
            })
            .as_deref();
        times.temperature = cfg!(target_os = "linux")
            .then(|| {
                TEMPERATURE_INPUT.lock().ok().and_then(|mut input| {
                    cpu_temperature(Path::new("/sys/class/hwmon"), &mut input)
                })
            })
            .flatten();
        times.load_average = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/loadavg")
                .ok()
                .and_then(|load| parse_load(&load))
        } else {
            host::load_average().and_then(format_load)
        };
        Some(times)
    }

    /// Takes Mach's whole-machine `HOST_CPU_LOAD_INFO` ticks, in its order user, system, idle,
    /// nice, and the logical CPUs online. Busy is user, system and nice. The counters are 32-bit
    /// and wrap, which makes the next interval go backwards and show nothing.
    fn from_host_ticks([user, system, idle, nice]: [u32; 4], cpus: usize) -> Self {
        let busy = u64::from(user) + u64::from(system) + u64::from(nice);
        Self {
            busy,
            total: busy + u64::from(idle),
            cpus,
            per_cpu: None,
            name: None,
            temperature: None,
            load_average: None,
        }
    }

    /// Parses the aggregate first line and counts the `cpuN` lines right after it, which list the
    /// logical CPUs online; a reading without them is malformed. Idle is idle plus iowait; total
    /// is the first eight fields, leaving out guest and guest_nice, which the kernel already
    /// counts in user and nice.
    pub(crate) fn parse(stat: &str) -> Option<Self> {
        let mut lines = stat.lines();
        let mut fields = lines.next()?.split_ascii_whitespace();
        if fields.next()? != "cpu" {
            return None;
        }
        let (busy, total) = cpu_totals(&linux_ticks(fields)?)?;
        let lines: Vec<_> = lines
            .take_while(|line| {
                line.strip_prefix("cpu")
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            })
            .collect();
        let cpus = lines.len();
        if cpus == 0 {
            return None;
        }
        let per_cpu = lines
            .into_iter()
            .map(|line| {
                let mut fields = line.split_ascii_whitespace();
                let id = fields.next()?.strip_prefix("cpu")?.parse().ok()?;
                let ticks = linux_ticks(fields)?;
                cpu_totals(&ticks)?;
                Some((id, ticks))
            })
            .collect::<Option<Vec<_>>>()
            .filter(|cpus| cpus.windows(2).all(|pair| pair[0].0 < pair[1].0));
        Some(Self {
            busy,
            total,
            cpus,
            per_cpu,
            name: None,
            temperature: None,
            load_average: None,
        })
    }

    fn busiest(&self, later: &Self) -> Option<(usize, u64)> {
        let (before, after) = (self.per_cpu.as_ref()?, later.per_cpu.as_ref()?);
        if before.len() != after.len() {
            return None;
        }
        let mut busiest = None;
        for (&(id, earlier), &(next_id, later)) in before.iter().zip(after) {
            if id != next_id {
                return None;
            }
            let mut deltas = [0; 8];
            // A field can go backwards even while its busy/total sums advance (e.g. iowait).
            for (delta, (before, after)) in deltas.iter_mut().zip(earlier.iter().zip(later)) {
                *delta = after.checked_sub(*before)?;
            }
            let (busy, total) = cpu_totals(&deltas)?;
            if total == 0 || busy > total {
                return None;
            }
            if busiest.is_none_or(|(_, highest_busy, highest_total)| {
                u128::from(busy) * u128::from(highest_total)
                    > u128::from(highest_busy) * u128::from(total)
            }) {
                busiest = Some((id, busy, total));
            }
        }
        busiest.map(|(id, busy, total)| (id, percent(busy, total)))
    }
}

fn linux_ticks(mut fields: std::str::SplitAsciiWhitespace<'_>) -> Option<[u64; 8]> {
    let mut ticks = [0_u64; 8];
    for tick in &mut ticks {
        *tick = fields.next()?.parse().ok()?;
    }
    Some(ticks)
}

fn cpu_totals(ticks: &[u64; 8]) -> Option<(u64, u64)> {
    let total = ticks
        .iter()
        .try_fold(0_u64, |sum, tick| sum.checked_add(*tick))?;
    Some((total - ticks[3] - ticks[4], total))
}

fn clean_cpu_name(name: &str) -> Option<String> {
    let name = name
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(C)", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!name.is_empty()).then_some(name)
}

fn parse_load(load: &str) -> Option<String> {
    format_load(load.split_ascii_whitespace().next()?.parse().ok()?)
}

fn format_load(load: f64) -> Option<String> {
    (load.is_finite() && load >= 0.0).then(|| format!("{load:.1}"))
}

struct TemperatureInput {
    path: PathBuf,
    driver: &'static str,
    label: &'static str,
}

impl TemperatureInput {
    fn read(&self) -> Option<u64> {
        let name = std::fs::read_to_string(self.path.parent()?.join("name")).ok()?;
        let stem = self.path.file_name()?.to_str()?.strip_suffix("_input")?;
        let label =
            std::fs::read_to_string(self.path.with_file_name(format!("{stem}_label"))).ok()?;
        if name.trim() != self.driver || label.trim() != self.label {
            return None;
        }
        read_temperature(&self.path)
    }
}

/// Only CPU package sensors: ACPI/board zones do not measure this CPU.
fn cpu_temperature(root: &Path, cached: &mut Option<TemperatureInput>) -> Option<u64> {
    if let Some(temperature) = cached.as_ref().and_then(TemperatureInput::read) {
        return Some(temperature);
    }
    *cached = None;
    let mut devices = std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    devices.sort();
    for device in devices {
        let Ok(name) = std::fs::read_to_string(device.join("name")) else {
            continue;
        };
        let (driver, labels): (&str, &[&str]) = match name.trim() {
            "coretemp" => ("coretemp", &["Package id 0"]),
            "k10temp" => ("k10temp", &["Tctl", "Tdie"]),
            _ => continue,
        };
        let Ok(entries) = std::fs::read_dir(&device) else {
            continue;
        };
        let mut paths = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect::<Vec<_>>();
        paths.sort();
        for wanted in labels {
            for path in &paths {
                let Some(stem) = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_suffix("_label"))
                else {
                    continue;
                };
                if !stem
                    .strip_prefix("temp")
                    .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                {
                    continue;
                }
                if std::fs::read_to_string(path)
                    .ok()
                    .is_none_or(|label| label.trim() != *wanted)
                {
                    continue;
                }
                let input = device.join(format!("{stem}_input"));
                if let Some(temperature) = read_temperature(&input) {
                    *cached = Some(TemperatureInput {
                        path: input,
                        driver,
                        label: wanted,
                    });
                    return Some(temperature);
                }
            }
        }
    }
    None
}

fn read_temperature(path: &Path) -> Option<u64> {
    let millidegrees = std::fs::read_to_string(path)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    (millidegrees <= 150_000).then(|| (millidegrees + 500) / 1000)
}

/// CPU use between two readings, as shown in the workspace header.
#[derive(Debug, PartialEq, Eq)]
pub struct CpuUse {
    pub(crate) percent: u64,
    pub(crate) label: String,
    /// The hover list: one fact per line, without the use the label shows.
    pub(crate) tooltip: String,
    /// The accessible value: every fact in one sentence.
    pub(crate) description: String,
    pub(crate) load: Load,
}

impl CpuUse {
    /// Whole-percent use between two readings. Counters that did not advance or went backwards
    /// give no value rather than a false 0% or 100%.
    #[must_use]
    pub(crate) fn between(earlier: &CpuTimes, later: &CpuTimes) -> Option<Self> {
        let total = later.total.checked_sub(earlier.total)?;
        let busy = later.busy.checked_sub(earlier.busy)?;
        if total == 0 || busy > total {
            return None;
        }
        let percent = percent(busy, total);
        let cpus = later.cpus;
        let plural = if cpus == 1 { "" } else { "s" };
        Some(Self {
            percent,
            label: format!("{CPU_ICON} {percent}%"),
            tooltip: format!(
                "CPU{}\n{cpus} logical CPU{plural}{}",
                later
                    .name
                    .map_or(String::new(), |name| format!(" · {name}")),
                later
                    .temperature
                    .map_or(String::new(), |temperature| format!(" · {temperature} °C"))
            ),
            description: format!(
                "CPU use {percent}% across {cpus} logical CPU{plural}, over the last 2 seconds{}{}",
                later.name.map_or(String::new(), |name| format!("; {name}")),
                later
                    .temperature
                    .map_or(String::new(), |temperature| format!("; {temperature} °C"))
            ),
            load: Load::Normal,
        })
    }
}

/// The CPU readings since the last break, back to the newest one at least the averaging window
/// old, so hover can give the average over the whole window beside the shown use. Each reading's
/// counters advance from the one before it, or the readings start over.
#[derive(Debug, Default)]
pub struct CpuReadings {
    readings: VecDeque<(Instant, CpuTimes)>,
}

impl CpuReadings {
    /// Records a reading taken at `now`, or a failed one, and returns the use since the previous
    /// reading, judged against the configured use levels and with the average over
    /// `levels.cpu_average` once the readings span it. A failed reading, one taken `gap` or more
    /// after the previous, or one that gives no use starts over, so every value compares readings
    /// about one interval apart.
    pub fn push(
        &mut self,
        now: Instant,
        times: Option<CpuTimes>,
        gap: Duration,
        levels: BarLoad,
    ) -> Option<CpuUse> {
        let shown = self
            .readings
            .back()
            .filter(|(taken, _)| now.duration_since(*taken) < gap)
            .zip(times.as_ref())
            .and_then(|((_, earlier), later)| CpuUse::between(earlier, later));
        if shown.is_none() {
            self.readings.clear();
        }
        let times = times?;
        let busiest = self
            .readings
            .back()
            .and_then(|(_, earlier)| earlier.busiest(&times));
        if let Some((_, earlier)) = self.readings.back_mut() {
            earlier.per_cpu = None;
        }
        let temperature = times.temperature;
        let load_average = times.load_average.clone();
        self.readings.push_back((now, times));
        let window = Duration::from_secs(levels.cpu_average_seconds.into());
        while self
            .readings
            .get(1)
            .is_some_and(|(taken, _)| now.duration_since(*taken) >= window)
        {
            self.readings.pop_front();
        }
        let mut shown = shown?;
        shown.load = Load::of(shown.percent, levels.cpu);
        let (words, line) = match shown.load {
            Load::Normal => ("", ""),
            Load::Notice => (": elevated use", "\nElevated use"),
            Load::High => (": under high load", "\nUnder high load"),
            Load::Critical => (": under heavy load", "\nUnder heavy load"),
        };
        shown.description.push_str(words);
        if let Some(average) = self.average(now, window) {
            let seconds = window.as_secs();
            shown.description.push_str(&format!(
                "; {average}% on average over the last {seconds} seconds"
            ));
            shown.tooltip.push_str(&format!(
                "\n{average}% on average over the last {seconds} s"
            ));
        }
        if let Some((cpu, percent)) = busiest {
            shown
                .tooltip
                .push_str(&format!("\nCPU {cpu} at {percent}%"));
            shown
                .description
                .push_str(&format!("; CPU {cpu} at {percent}%"));
        }
        if let Some(load) = load_average {
            shown.tooltip.push_str(&format!("\nLoad {load} over 1 min"));
            shown
                .description
                .push_str(&format!("; Load {load} over 1 min"));
        }
        shown.tooltip.push_str(line);
        if let Some(temperature) = temperature {
            let [warning, critical] = levels.cpu_temperature_celsius;
            let thermal = Load::of(temperature, [warning, warning, critical]);
            if thermal != Load::Normal {
                shown.load = shown.load.max(thermal);
                shown.tooltip.push_str("\nRunning hot");
                shown.description.push_str("; running hot");
            }
        }
        Some(shown)
    }

    /// Whole-percent use over exactly the last `window`, once the readings span it. Only the share
    /// of the oldest interval inside the window counts, taking use as even within it.
    fn average(&self, now: Instant, window: Duration) -> Option<u64> {
        let ((first, earliest), (next, after)) = (self.readings.front()?, self.readings.get(1)?);
        let latest = &self.readings.back()?.1;
        // Pruning keeps `next` younger than the window, so the share is in [0, 1).
        let outside = (now.duration_since(*first).checked_sub(window)?).as_secs_f64()
            / next.duration_since(*first).as_secs_f64();
        let at_start =
            |from: u64, to: u64| from as f64 + (to.saturating_sub(from)) as f64 * outside;
        let busy = latest.busy as f64 - at_start(earliest.busy, after.busy);
        let total = latest.total as f64 - at_start(earliest.total, after.total);
        (total > 0.0).then(|| (busy / total * 100.0).round().clamp(0.0, 100.0) as u64)
    }
}

/// Memory use from one reading, as shown in the workspace header.
#[derive(Debug, PartialEq, Eq)]
pub struct RamUse {
    pub(crate) label: String,
    /// The hover list: one fact per line, without the percentage the label shows.
    pub(crate) tooltip: String,
    /// The accessible value: every fact in one sentence.
    pub(crate) description: String,
    pub(crate) load: Load,
    pub(crate) percent: u64,
}

impl RamUse {
    /// Reads `/proc/meminfo` on Linux and the host memory statistics on macOS; other platforms
    /// have no reading.
    #[must_use]
    pub fn read() -> Option<Self> {
        if cfg!(target_os = "linux") {
            return Self::parse(&std::fs::read_to_string("/proc/meminfo").ok()?);
        }
        let (pages, page_size, memsize) = host::memory()?;
        Self::from_host_pages(pages, page_size, memsize)
    }

    /// Whole-percent use as btop computes it: MemTotal minus MemAvailable, over MemTotal. A
    /// reading without both fields, or with MemAvailable above MemTotal, gives no value rather
    /// than a guess or a false 0%.
    pub(crate) fn parse(meminfo: &str) -> Option<Self> {
        let field = |name: &str| -> Option<u64> {
            let line = meminfo
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
            match line.split_ascii_whitespace().collect::<Vec<_>>()[..] {
                [kib, "kB"] => kib.parse().ok(),
                _ => None,
            }
        };
        let total = field("MemTotal")?;
        let used = total.checked_sub(field("MemAvailable")?)?;
        Self::of(used, total, f64::from(1 << 20))
    }

    /// Whole-percent use as Activity Monitor's Memory Used computes it from Mach's
    /// `HOST_VM_INFO64` page counts, internal, purgeable, wired and compressed: app memory
    /// (internal pages less purgeable ones), wired and compressed pages, over the physical memory
    /// in bytes. Purgeable pages above internal ones, or use above the physical memory, give no
    /// value; so does a zero page size, which would read as 0%.
    fn from_host_pages(
        [internal, purgeable, wired, compressed]: [u64; 4],
        page_size: u64,
        memsize: u64,
    ) -> Option<Self> {
        if page_size == 0 {
            return None;
        }
        let used = internal
            .checked_sub(purgeable)?
            .checked_add(wired)?
            .checked_add(compressed)?
            .checked_mul(page_size)?;
        Self::of(used, memsize, f64::from(1 << 30))
    }

    /// `used` of `total`, in units of which `per_gib` make a GiB; no value for an empty total or
    /// use above it.
    fn of(used: u64, total: u64, per_gib: f64) -> Option<Self> {
        if total == 0 || used > total {
            return None;
        }
        let percent = percent(used, total);
        let (used, total) = (used as f64 / per_gib, total as f64 / per_gib);
        Some(Self {
            label: format!("{RAM_ICON} {percent}%"),
            tooltip: format!("RAM\n{used:.1} GiB used of {total:.1} GiB"),
            description: format!("RAM use {percent}%, {used:.1} GiB of {total:.1} GiB"),
            load: Load::Normal,
            percent,
        })
    }

    /// This reading judged against the configured levels, with the pressure named in words.
    #[must_use]
    pub fn rated(mut self, levels: BarLoad) -> Self {
        self.load = Load::of(self.percent, levels.ram);
        let (words, line) = match self.load {
            Load::Normal => ("", ""),
            Load::Notice => (": elevated use", "\nElevated use"),
            Load::High => (": under pressure", "\nUnder pressure"),
            Load::Critical => (": under heavy pressure", "\nUnder heavy pressure"),
        };
        self.description.push_str(words);
        self.tooltip.push_str(line);
        self
    }
}

/// The use of the filesystem holding one path, from one reading, as shown in the Eon Bar.
#[derive(Debug, PartialEq, Eq)]
pub struct DiskUse {
    pub(crate) label: String,
    /// The hover list: one fact per line, without the use the label shows.
    pub(crate) tooltip: String,
    /// The accessible value: every fact in one sentence.
    pub(crate) description: String,
    pub(crate) load: Load,
    pub(crate) percent: u64,
}

impl DiskUse {
    /// Reads the filesystem holding `path` with `statvfs` on Linux and macOS. A failed call, or
    /// another platform, gives no value.
    #[must_use]
    pub fn read(path: &Path) -> Option<Self> {
        let (blocks, free, available, fragment) = statvfs(path)?;
        // Hover names the mount point, or the measured path when it cannot be found.
        let mount = mount_point(path);
        Self::of(
            blocks,
            free,
            available,
            fragment,
            &mount.as_deref().unwrap_or(path).display().to_string(),
        )
    }

    /// Whole-percent use as GNU df computes it from `statvfs` counts in `fragment`-byte units: used
    /// blocks (all less free ones) over used and unprivileged-available ones, so space reserved
    /// for root counts as neither, rounded up. Free space is the available blocks. An empty
    /// filesystem size, free blocks above all blocks, nothing used or available, or a size past
    /// `u64` bytes gives no value rather than a false 0%.
    pub(crate) fn of(
        blocks: u64,
        free: u64,
        available: u64,
        fragment: u64,
        mount: &str,
    ) -> Option<Self> {
        let size = blocks.checked_mul(fragment)?;
        let used = blocks.checked_sub(free)?.checked_mul(fragment)?;
        let available = available.checked_mul(fragment)?;
        let counted = used.checked_add(available)?;
        if size == 0 || counted == 0 {
            return None;
        }
        let percent = (u128::from(used) * 100).div_ceil(u128::from(counted)) as u64;
        let gib = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let (size, available) = (gib(size), gib(available));
        Some(Self {
            label: format!("{DISK_ICON} {percent}%"),
            tooltip: format!("Disk \u{b7} {mount}\n{available:.1} GiB free of {size:.1} GiB"),
            description: format!(
                "Disk use {percent}% of {size:.1} GiB on {mount}, {available:.1} GiB free"
            ),
            load: Load::Normal,
            percent,
        })
    }

    /// This reading judged against the configured levels, with how full it is named in words.
    #[must_use]
    pub fn rated(mut self, levels: BarLoad) -> Self {
        self.load = Load::of(self.percent, levels.disk);
        let (words, line) = match self.load {
            Load::Normal => ("", ""),
            Load::Notice => (": elevated use", "\nElevated use"),
            Load::High => (": filling up", "\nFilling up"),
            Load::Critical => (": nearly full", "\nNearly full"),
        };
        self.description.push_str(words);
        self.tooltip.push_str(line);
        self
    }
}

/// The total, free and unprivileged-available blocks of the filesystem holding `path`, and its
/// fragment size.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn statvfs(path: &Path) -> Option<(u64, u64, u64, u64)> {
    let stats = rustix::fs::statvfs(path).ok()?;
    Some((
        stats.f_blocks,
        stats.f_bfree,
        stats.f_bavail,
        stats.f_frsize,
    ))
}

/// Other platforms have no filesystem reading.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn statvfs(_: &Path) -> Option<(u64, u64, u64, u64)> {
    None
}

/// The mount point of the filesystem holding `path`, without reading mount tables: the topmost
/// ancestor of its canonical form on the same device. None when that cannot be read.
fn mount_point(path: &Path) -> Option<std::path::PathBuf> {
    let path = std::fs::canonicalize(path).ok()?;
    let device = std::fs::metadata(&path).ok()?.dev();
    let mut mount = path.as_path();
    while let Some(parent) = mount.parent() {
        if std::fs::metadata(parent).ok()?.dev() != device {
            break;
        }
        mount = parent;
    }
    Some(mount.to_path_buf())
}

/// The macOS host calls: only port, CPU, load and memory readers allow unsafe code;
/// `eon-b4vh` tracks removing these native seams (`docs/CRATES.md`).
#[cfg(target_os = "macos")]
mod host {
    use std::mem::{offset_of, size_of};
    use std::sync::OnceLock;

    /// One send right to the host port for the life of the process, so repeated readings do not
    /// add references to it. libc points Mach calls at the mach2 crate, which Venus does not use.
    #[expect(unsafe_code, reason = "Darwin Mach host port")]
    #[expect(deprecated, reason = "reuse the existing Mach FFI bindings")]
    fn port() -> libc::host_t {
        static PORT: OnceLock<libc::host_t> = OnceLock::new();
        // SAFETY: no safe std/rustix Mach port API exists; this argument-free call returns a
        // send right deliberately retained, never released, for the process lifetime.
        *PORT.get_or_init(|| unsafe { libc::mach_host_self() })
    }

    /// Whole-machine ticks per CPU state and the logical CPUs online.
    #[expect(unsafe_code, reason = "Darwin aggregate CPU counters")]
    pub(super) fn cpu_load() -> Option<([u32; 4], usize)> {
        let mut info = libc::host_cpu_load_info { cpu_ticks: [0; 4] };
        let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
        // SAFETY: no safe std/rustix Mach CPU API exists. info is writable and count bounds
        // its length in integer_t units.
        let status = unsafe {
            libc::host_statistics(
                port(),
                libc::HOST_CPU_LOAD_INFO,
                (&raw mut info).cast(),
                &raw mut count,
            )
        };
        if status != libc::KERN_SUCCESS || count != libc::HOST_CPU_LOAD_INFO_COUNT {
            return None;
        }
        let cpus = std::thread::available_parallelism().ok()?.get();
        Some((info.cpu_ticks, cpus))
    }

    #[expect(unsafe_code, reason = "Darwin CPU identity")]
    pub(super) fn cpu_name() -> Option<String> {
        let mut name = [0_u8; 256];
        let mut len = name.len();
        // SAFETY: no safe existing CPU-brand API exists. The key is NUL-terminated, the
        // output has len writable bytes, and no value is set.
        let status = unsafe {
            libc::sysctlbyname(
                c"machdep.cpu.brand_string".as_ptr(),
                name.as_mut_ptr().cast(),
                &raw mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if status != 0 || len == 0 || len > name.len() {
            return None;
        }
        let bytes = &name[..len];
        let end = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..end]).ok().map(str::to_owned)
    }

    #[expect(unsafe_code, reason = "Darwin load average")]
    pub(super) fn load_average() -> Option<f64> {
        let mut load = 0.0;
        // SAFETY: std/rustix have no Darwin load API; load is writable for one requested double.
        (unsafe { libc::getloadavg(&raw mut load, 1) } == 1).then_some(load)
    }

    #[expect(unsafe_code, reason = "Darwin per-CPU counters")]
    #[expect(deprecated, reason = "reuse the existing Mach FFI bindings")]
    pub(super) fn per_cpu_load() -> Option<Vec<[u32; 4]>> {
        let mut cpus = 0;
        let mut info = std::ptr::null_mut();
        let mut count = 0;
        // SAFETY: no safe existing Mach processor API exists. All output pointers are writable;
        // Mach allocates and initializes the returned count integers.
        let status = unsafe {
            libc::host_processor_info(
                port(),
                libc::PROCESSOR_CPU_LOAD_INFO,
                &raw mut cpus,
                &raw mut info,
                &raw mut count,
            )
        };
        if status != libc::KERN_SUCCESS {
            return None;
        }
        // The supported Darwin target is 64-bit; count and cpus are 32-bit.
        let bytes = count as usize * size_of::<libc::integer_t>();
        let valid = !info.is_null() && cpus > 0 && cpus as usize * 4 == count as usize;
        let result = if valid {
            // SAFETY: no safe slice API borrows this Mach-owned allocation. The successful call
            // initialized count integers in page-aligned storage; valid checks non-null and four
            // integers per CPU. A u32 count fits isize bytes on 64-bit Darwin. The slice is copied
            // into a Vec before the allocation is released.
            let ticks = unsafe { std::slice::from_raw_parts(info, count as usize) };
            Some(
                ticks
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|ticks| {
                        [
                            ticks[0] as u32,
                            ticks[1] as u32,
                            ticks[2] as u32,
                            ticks[3] as u32,
                        ]
                    })
                    .collect(),
            )
        } else {
            None
        };
        if !info.is_null() {
            // SAFETY: no safe existing API frees Mach allocations. Return the non-null allocation,
            // in bytes, to the receiving task, after its borrowed slice has been copied and dropped.
            let released = unsafe {
                libc::vm_deallocate(
                    libc::mach_task_self(),
                    info as libc::vm_address_t,
                    bytes as libc::vm_size_t,
                )
            };
            if released != libc::KERN_SUCCESS {
                return None;
            }
        }
        result
    }

    /// Internal, purgeable, wired and compressed page counts, the page size in bytes and the
    /// physical memory in bytes.
    #[expect(unsafe_code, reason = "Darwin VM counters")]
    pub(super) fn memory() -> Option<([u64; 4], u64, u64)> {
        let mut stats = libc::vm_statistics64 {
            free_count: 0,
            active_count: 0,
            inactive_count: 0,
            wire_count: 0,
            zero_fill_count: 0,
            reactivations: 0,
            pageins: 0,
            pageouts: 0,
            faults: 0,
            cow_faults: 0,
            lookups: 0,
            hits: 0,
            purges: 0,
            purgeable_count: 0,
            speculative_count: 0,
            decompressions: 0,
            compressions: 0,
            swapins: 0,
            swapouts: 0,
            compressor_page_count: 0,
            throttled_count: 0,
            external_page_count: 0,
            internal_page_count: 0,
            total_uncompressed_pages_in_compressor: 0,
            swapped_count: 0,
            total_tag_storage_pages: 0,
            nontag_pageable_tag_storage_pages: 0,
            nontag_wired_tag_storage_pages: 0,
            free_tag_storage_pages: 0,
            tag_storing_tag_storage_pages: 0,
            total_tagged_pages: 0,
            resident_tagged_pages: 0,
            compressed_tagged_pages: 0,
            tagged_compressions: 0,
            tagged_decompressions: 0,
            compressed_tag_storage_bytes: 0,
            speculative_pages_created: 0,
            speculative_pages_activated: 0,
            swap_count: 0,
            empty_tag_storing_tag_storage_pages: 0,
            executable_count: 0,
            shared_region_count: 0,
            boot_stolen_count: 0,
            secluded_count: 0,
            active_internal_count: 0,
            inactive_internal_count: 0,
            active_external_count: 0,
            inactive_external_count: 0,
            purgeable_pageable_count: 0,
            purgeable_wired_count: 0,
            background_internal_count: 0,
            background_external_count: 0,
            donated_count: 0,
            realtime_count: 0,
            max_mem_count: 0,
            phantom_ghosts_found: 0,
            phantom_ghosts_added: 0,
        };
        // Revision 1, the first with the internal and compressor counts. libc's struct can be
        // newer than the running kernel's, and a count above the kernel's makes it log an error.
        let rev1 = (offset_of!(libc::vm_statistics64, swapped_count) / size_of::<libc::integer_t>())
            as libc::mach_msg_type_number_t;
        let mut count = rev1;
        // SAFETY: no safe existing Mach VM API exists. stats is writable and count bounds
        // the initialized record's revision-1 prefix in integer_t units.
        let status = unsafe {
            libc::host_statistics64(
                port(),
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &raw mut count,
            )
        };
        if status != libc::KERN_SUCCESS || count != rev1 {
            return None;
        }
        let pages = [
            stats.internal_page_count,
            stats.purgeable_count,
            stats.wire_count,
            stats.compressor_page_count,
        ]
        .map(u64::from);
        // rustix casts sysconf's signed result to usize; reject a negative return as before.
        let page_size = isize::try_from(rustix::param::page_size()).ok()? as u64;
        let memsize = objc2::rc::autoreleasepool(|_| {
            objc2_foundation::NSProcessInfo::processInfo().physicalMemory()
        });
        (memsize != 0).then_some((pages, page_size, memsize))
    }
}

/// Other platforms have no host reading.
#[cfg(not(target_os = "macos"))]
mod host {
    pub(super) fn cpu_load() -> Option<([u32; 4], usize)> {
        None
    }

    pub(super) fn cpu_name() -> Option<String> {
        None
    }
    pub(super) fn load_average() -> Option<f64> {
        None
    }
    pub(super) fn per_cpu_load() -> Option<Vec<[u32; 4]>> {
        None
    }

    pub(super) fn memory() -> Option<([u64; 4], u64, u64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    struct GpuFixture(PathBuf);

    #[cfg(target_os = "linux")]
    impl GpuFixture {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("venus-gpu-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("pci")).unwrap();
            Self(root)
        }
        fn device(&self, bdf: &str, state: &str) {
            let p = self.0.join("pci").join(bdf);
            std::fs::create_dir_all(p.join("power")).unwrap();
            for (file, value) in [
                ("vendor", "0x10de"),
                ("device", "0x25ec"),
                ("class", "0x030000"),
                ("power/runtime_status", state),
                ("power/autosuspend_delay_ms", "1000"),
            ] {
                std::fs::write(p.join(file), value).unwrap();
            }
        }
        fn read_at(
            &self,
            now: &mut impl FnMut() -> Duration,
            query: &mut impl FnMut(&str) -> Option<(u64, String)>,
        ) -> Option<GpuUse> {
            GpuUse::read_in(
                &self.0.join("pci"),
                &self.0.join("cache"),
                Duration::from_secs(5),
                now,
                query,
            )
            .unwrap()
        }
        fn read(&self, query: &mut impl FnMut(&str) -> Option<(u64, String)>) -> Option<GpuUse> {
            self.read_at(&mut || Duration::ZERO, query)
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for GpuFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_production_reader_never_queries_suspended_or_unknown_devices() {
        let f = GpuFixture::new("power");
        f.device("0000:01:00.0", "suspended");
        let sleep = f.read(&mut |_| panic!("queried sleeping device")).unwrap();
        assert_eq!(sleep.percent, 0);
        assert!(sleep.tooltip.contains("asleep, not queried"));
        assert!(sleep.description.contains("0000:01:00.0"));
        for state in ["", "unknown", "suspending", "resuming", "unavailable"] {
            f.device("0000:01:00.0", state);
            assert!(f.read(&mut |_| panic!("queried {state}")).is_none());
        }
        f.device("0000:01:00.0", "active");
        f.device("0000:02:00.0", "suspended");
        assert!(
            f.read(&mut |_| panic!("vendor init beside sleeping peer"))
                .unwrap()
                .tooltip
                .contains("asleep")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_production_reader_aggregates_identity_and_shares_query_cooldown() {
        let f = GpuFixture::new("identity");
        f.device("0000:01:00.0", "active");
        f.device("0000:02:00.0", "active");
        f.read_at(&mut || Duration::from_secs(100), &mut |bdf| {
            Some((0, format!("GPU {bdf}")))
        })
        .unwrap();
        let shown = f
            .read_at(&mut || Duration::from_secs(106), &mut |bdf| {
                Some((
                    if bdf == "0000:01:00.0" { 0 } else { 78 },
                    format!("GPU {bdf}"),
                ))
            })
            .unwrap();
        assert_eq!(shown.percent, 78);
        assert!(shown.tooltip.contains("GPU 0000:01:00.0"));
        assert!(shown.tooltip.contains("GPU 0000:02:00.0"));
        assert_eq!(
            f.read_at(&mut || Duration::from_secs(110), &mut |_| panic!(
                "another window bypassed cooldown"
            )),
            Some(shown)
        );
        std::fs::write(f.0.join("pci/0000:01:00.0/device"), "0x9999").unwrap();
        let replaced = f
            .read_at(&mut || Duration::from_secs(110), &mut |_| {
                panic!("replacement bypassed cooldown")
            })
            .unwrap();
        assert_eq!(replaced.devices[0].name, None);
        assert_eq!(replaced.devices[0].percent, None);
        assert_eq!(replaced.percent, 78, "independent GPU remains valid");
        f.device("0000:01:00.0", "suspended");
        f.device("0000:02:00.0", "suspended");
        assert_eq!(
            f.read_at(&mut || Duration::from_secs(110), &mut |_| panic!(
                "queried asleep"
            ))
            .unwrap()
            .percent,
            0
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_busy_reader_keeps_the_chip_but_not_indefinitely_after_a_hang() {
        let f = GpuFixture::new("busy-display");
        f.device("0000:01:00.0", "active");
        let previous = f.read(&mut |_| Some((37, "NVIDIA".into()))).unwrap();
        let mut current = Some(previous.clone());
        let mut busy_since = None;
        let now = Instant::now();
        let busy = || Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
        assert!(!GpuUse::update(
            &mut current,
            &mut busy_since,
            busy(),
            now,
            Duration::from_secs(2)
        ));
        assert_eq!(
            current,
            Some(previous.clone()),
            "another window's query must not hide the chip"
        );
        assert!(!GpuUse::update(
            &mut current,
            &mut busy_since,
            busy(),
            now + Duration::from_secs(2),
            Duration::from_secs(2)
        ));
        assert!(GpuUse::update(
            &mut current,
            &mut busy_since,
            busy(),
            now + Duration::from_secs(5),
            Duration::from_secs(2)
        ));
        assert!(
            current.is_none(),
            "a hung peer cannot preserve a stale percentage forever"
        );
        assert!(GpuUse::update(
            &mut current,
            &mut busy_since,
            Ok(Some(previous)),
            now + Duration::from_secs(6),
            Duration::from_secs(2)
        ));
        assert!(busy_since.is_none());
        assert!(GpuUse::update(
            &mut current,
            &mut busy_since,
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            now + Duration::from_secs(7),
            Duration::from_secs(2)
        ));
        assert!(current.is_none(), "actual failures clear the reading");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_query_lock_releases_while_a_duplicate_descriptor_is_open() {
        let f = GpuFixture::new("inherited-lock");
        f.device("0000:01:00.0", "active");
        let cache = f.0.join("cache");
        let assert_busy = || {
            let contender = gpu_cache_lock(&cache).unwrap();
            assert_eq!(
                contender.err().map(|error| error.kind()),
                Some(std::io::ErrorKind::WouldBlock)
            );
        };
        let held = gpu_cache_lock(&cache).unwrap().unwrap();
        let inherited = held.file.try_clone().unwrap();
        assert_busy();
        drop(held);

        let mut clock = || {
            assert_busy();
            Duration::ZERO
        };
        let shown = f
            .read_at(&mut clock, &mut |_| {
                assert_busy();
                Some((37, "NVIDIA".into()))
            })
            .unwrap();
        assert_eq!(shown.percent, 37);
        drop(inherited);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_vendor_cooldown_covers_every_adapter_and_rotates_queries() {
        let f = GpuFixture::new("global-cooldown");
        f.device("0000:01:00.0", "active");
        f.device("0000:02:00.0", "active");
        std::fs::write(
            f.0.join("pci/0000:02:00.0/power/autosuspend_delay_ms"),
            "12000",
        )
        .unwrap();
        let mut calls = Vec::new();
        let first = f
            .read_at(&mut || Duration::from_secs(100), &mut |bdf| {
                calls.push(bdf.to_owned());
                Some((37, bdf.into()))
            })
            .unwrap();
        assert_eq!(
            calls,
            ["0000:01:00.0"],
            "a second cold adapter must not bypass vendor cooldown"
        );
        assert_eq!(first.percent, 37);
        f.read_at(&mut || Duration::from_secs(106), &mut |_| {
            panic!("queried before the largest peer delay elapsed")
        })
        .unwrap();
        let second = f
            .read_at(&mut || Duration::from_secs(114), &mut |bdf| {
                calls.push(bdf.to_owned());
                Some((78, bdf.into()))
            })
            .unwrap();
        assert_eq!(calls, ["0000:01:00.0", "0000:02:00.0"]);
        assert_eq!(second.percent, 78);
        f.read_at(&mut || Duration::from_secs(120), &mut |_| {
            panic!("another window bypassed global cooldown")
        })
        .unwrap();
        let failed = f
            .read_at(&mut || Duration::from_secs(128), &mut |bdf| {
                assert_eq!(bdf, "0000:01:00.0");
                None
            })
            .unwrap();
        assert_eq!(
            failed.percent, 78,
            "failed adapter must not erase its peer's last valid sample"
        );
        f.read_at(&mut || Duration::from_secs(130), &mut |_| {
            panic!("failed query did not consume global cooldown")
        })
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_cooldown_uses_boot_clock_over_wall_clock_and_reboots() {
        use std::{fs::FileTimes, time::SystemTime};
        let f = GpuFixture::new("boot-clock");
        f.device("0000:01:00.0", "active");
        let read = |boot, percent| {
            let query = &mut |_: &str| Some((percent, "NVIDIA".into()));
            f.read_at(&mut || boot, query).unwrap().percent
        };
        let start = Duration::from_secs(100);
        assert_eq!(read(start, 37), 37);
        let gate = f.0.join("cache/query.lock");
        let set_gate = |raw: &str, modified: SystemTime| {
            std::fs::write(&gate, raw).unwrap();
            let file = std::fs::File::options().write(true).open(&gate).unwrap();
            file.set_times(FileTimes::new().set_modified(modified))
                .unwrap();
        };
        let stamped = r#"{"version":1,"last_gpu":"0000:01:00.0","boot_ns":100000000000}"#;
        let (now, hour) = (SystemTime::now(), Duration::from_secs(3600));
        for modified in [now - hour, now + hour] {
            set_gate(stamped, modified);
            let shown = read(Duration::from_nanos(104_999_999_999), 99);
            assert_eq!(shown, 37, "queried before the exact wait");
        }
        for (raw, boot, percent) in [
            (stamped, 105, 78),
            (stamped, 99, 64),
            (r#"{"version":1,"last_gpu":"0000:01:00.0"}"#, 101, 51),
            (r#"{"version":1,"boot_ns":"bad"}"#, 101, 52),
            (r#"{"version":2,"boot_ns":100000000000}"#, 101, 53),
            ("not json", 101, 54),
        ] {
            // A file time in the future, as after a wall-clock step back, never blocks.
            set_gate(raw, now + hour);
            assert_eq!(read(Duration::from_secs(boot), percent), percent, "{raw}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_query_completion_starts_success_and_failure_cooldown() {
        use std::cell::Cell;
        for succeeded in [true, false] {
            let f = GpuFixture::new(&format!("slow-{succeeded}"));
            let bdf = "0000:01:00.0";
            f.device(bdf, "active");
            let clock = Cell::new(Duration::from_secs(100));
            let first = f.read_at(&mut || clock.get(), &mut |_| {
                clock.set(clock.get() + Duration::from_secs(1));
                succeeded.then_some((42, "NVIDIA".into()))
            });
            assert_eq!(first.is_some(), succeeded);
            clock.set(Duration::from_secs(105));
            let waiting = f.read_at(&mut || clock.get(), &mut |_| {
                panic!("cooldown started before query completion")
            });
            assert_eq!(waiting.map(|gpu| gpu.percent), succeeded.then_some(42));
            clock.set(Duration::from_secs(106));
            let second = f.read_at(&mut || clock.get(), &mut |_| Some((55, "NVIDIA".into())));
            assert_eq!(second.unwrap().percent, 55);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_dispatch_rechecks_peers_and_keeps_partial_results() {
        let f = GpuFixture::new("dispatch");
        f.device("0000:01:00.0", "active");
        f.device("0000:02:00.0", "active");
        let mut calls = 0;
        let shown = f
            .read(&mut |bdf| {
                assert_eq!(
                    bdf, "0000:01:00.0",
                    "queried a device suspended after discovery"
                );
                calls += 1;
                f.device("0000:02:00.0", "suspended");
                Some((37, "Measured NVIDIA".into()))
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(shown.percent, 37);
        assert!(shown.tooltip.contains("Measured NVIDIA"));
        assert!(shown.tooltip.contains("asleep, not queried"));
        assert_eq!(shown.devices[1].percent, None);
        assert_eq!(shown.devices[1].status, GpuStatus::Suspended);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_queries_stop_extending_idle_after_foreign_load_stops() {
        use std::cell::Cell;
        let f = GpuFixture::new("idle");
        let bdf = "0000:01:00.0";
        f.device(bdf, "active");
        std::fs::write(
            f.0.join("pci").join(bdf).join("power/autosuspend_delay_ms"),
            "unreadable",
        )
        .unwrap();
        let now = Cell::new(0);
        let touched = Cell::new(0);
        let calls = Cell::new(0);
        let mut query = |_: &str| {
            touched.set(now.get());
            calls.set(calls.get() + 1);
            Some((23, "NVIDIA".into()))
        };
        let read = |boot: Duration, query: &mut dyn FnMut(&str) -> Option<(u64, String)>| {
            GpuUse::read_in(
                &f.0.join("pci"),
                &f.0.join("cache"),
                Duration::from_secs(1),
                &mut || boot,
                &mut |bdf| query(bdf),
            )
            .unwrap()
        };
        read(Duration::from_secs(0), &mut query).unwrap();
        // Fake driver: each vendor touch restarts a four-second idle timer.
        for second in 1..=9 {
            now.set(second);
            let asleep = second - touched.get() >= 4;
            f.device(bdf, if asleep { "suspended" } else { "active" });
            std::fs::write(
                f.0.join("pci").join(bdf).join("power/autosuspend_delay_ms"),
                "unreadable",
            )
            .unwrap();
            let shown = read(Duration::from_secs(second), &mut query).unwrap();
            if asleep {
                assert_eq!(shown.devices[0].status, GpuStatus::Suspended);
            }
        }
        assert_eq!(
            calls.get(),
            1,
            "an interval at/below idle delay keeps the GPU awake"
        );
        assert_eq!(
            gpu_interval(Duration::from_secs(1), None),
            Duration::from_secs(5)
        );
        assert_eq!(
            gpu_interval(Duration::from_secs(5), Some("12000")),
            Duration::from_secs(13)
        );
        assert_eq!(
            gpu_interval(Duration::from_secs(30), Some("-1")),
            Duration::from_secs(30)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_failures_and_untrusted_cache_do_not_become_zero_or_bypass_cooldown() {
        use std::os::unix::fs::symlink;
        let f = GpuFixture::new("failure");
        let bdf = "0000:01:00.0";
        f.device(bdf, "active");
        assert!(f.read(&mut |_| None).is_none());
        assert!(
            f.read(&mut |_| panic!("failed query retried inside cooldown"))
                .is_none()
        );
        let cached = f.0.join("cache").join(bdf);
        std::fs::write(&cached, "broken").unwrap();
        assert!(
            f.read(&mut |_| panic!("bad recent cache bypassed cooldown"))
                .is_none()
        );
        let target = f.0.join("untouched");
        std::fs::write(&target, "preserve").unwrap();
        std::fs::remove_file(&cached).unwrap();
        symlink(&target, &cached).unwrap();
        assert!(
            f.read(&mut |_| panic!("followed a cache symlink"))
                .is_none()
        );
        assert_eq!(std::fs::read_to_string(target).unwrap(), "preserve");
        let _held = gpu_cache_lock(&f.0.join("cache")).unwrap().unwrap();
        let busy = GpuUse::read_in(
            &f.0.join("pci"),
            &f.0.join("cache"),
            Duration::from_secs(5),
            &mut || Duration::from_secs(0),
            &mut |_| panic!("overlapped another window's driver query"),
        );
        assert_eq!(busy.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        f.device(bdf, "suspended");
        let asleep = f
            .read(&mut |_| panic!("query during lock contention"))
            .unwrap();
        assert_eq!(asleep.percent, 0);
        assert_eq!(asleep.devices[0].status, GpuStatus::Suspended);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_records_reject_false_identity_invalid_percent_and_malformed_names() {
        let bdf = "0000:01:00.0";
        assert_eq!(
            gpu_record(bdf, b"00000000:01:00.0, 0, NVIDIA RTX 3050\n"),
            Some((0, "NVIDIA RTX 3050".into()))
        );
        assert_eq!(
            gpu_record(bdf, b"00000000:01:00.0, 100, \"NVIDIA, card\"\n"),
            Some((100, "NVIDIA, card".into()))
        );
        for value in ["-1", "101", "12.5", "NaN", "N/A", ""] {
            assert!(
                gpu_record(bdf, format!("{bdf}, {value}, NVIDIA").as_bytes()).is_none(),
                "{value}"
            );
        }
        for record in [
            "0000:02:00.0, 55, NVIDIA",
            "0000:01:00.0, 5, \"unclosed",
            "0000:01:00.0, 5, A\tB",
            "0000:01:00.0, 5, A\n0000:01:00.0, 8, B",
        ] {
            assert!(gpu_record(bdf, record.as_bytes()).is_none(), "{record}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn gpu_subprocess_failures_and_limits_are_bounded_without_hardware() {
        use std::process::Command;
        assert!(
            gpu_command_output(
                &mut Command::new("/no/such/nvidia-tool"),
                Duration::from_millis(10)
            )
            .is_none()
        );
        for script in ["exit 1", "head -c 5000 /dev/zero"] {
            assert!(
                gpu_command_output(
                    Command::new("sh").args(["-c", script]),
                    Duration::from_millis(20)
                )
                .is_none()
            );
        }
        assert_eq!(
            gpu_command_output(
                Command::new("sh").args(["-c", "printf sample"]),
                Duration::from_secs(1)
            ),
            Some(b"sample".to_vec())
        );
    }

    #[test]
    fn cpu_detail_parsers_reject_bad_readings() {
        assert_eq!(
            clean_cpu_name("  13th Gen Intel(R) Core(TM)  i5 (C) "),
            Some("13th Gen Intel Core i5".into())
        );
        assert_eq!(clean_cpu_name(" (R) (TM) (C) "), None);
        assert_eq!(parse_load("1.24 2.5 3.6 1/500 123"), Some("1.2".into()));
        for invalid in ["", "NaN", "inf", "-1.2", "no load"] {
            assert_eq!(parse_load(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn busiest_cpu_uses_matching_online_identities_and_valid_deltas() {
        let before = CpuTimes::parse(
            "cpu 100 0 0 100 0 0 0 0\ncpu0 50 0 0 50 0 0 0 0\ncpu3 50 0 0 50 0 0 0 0",
        )
        .unwrap();
        let after = CpuTimes::parse(
            "cpu 210 0 0 190 0 0 0 0\ncpu0 63 0 0 137 0 0 0 0\ncpu3 147 0 0 53 0 0 0 0",
        )
        .unwrap();
        assert_eq!(before.busiest(&after), Some((3, 97)));
        for stat in [
            "cpu 210 0 0 190 0 0 0 0\ncpu3 147 0 0 53 0 0 0 0",
            "cpu 210 0 0 190 0 0 0 0\ncpu1 63 0 0 137 0 0 0 0\ncpu3 147 0 0 53 0 0 0 0",
            "cpu 210 0 0 190 0 0 0 0\ncpu0 49 0 0 137 0 0 0 0\ncpu3 147 0 0 53 0 0 0 0",
            "cpu 210 0 0 190 0 0 0 0\ncpu0 broken\ncpu3 147 0 0 53 0 0 0 0",
        ] {
            assert_eq!(
                before.busiest(&CpuTimes::parse(stat).unwrap()),
                None,
                "{stat}"
            );
        }
        assert_eq!(before.busiest(&before), None);
        let first =
            CpuTimes::parse("cpu 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0\ncpu1 0 0 0 0 0 0 0 0")
                .unwrap();
        let rounded_tie = CpuTimes::parse(
            "cpu 1003 0 0 997 0 0 0 0\ncpu0 501 0 0 499 0 0 0 0\ncpu1 502 0 0 498 0 0 0 0",
        )
        .unwrap();
        assert_eq!(first.busiest(&rounded_tie), Some((1, 50)));
    }

    #[test]
    fn a_per_cpu_field_rollback_omits_busiest_cpu() {
        let before = CpuTimes::parse(
            "cpu 200 0 0 200 200 0 0 0\ncpu0 100 0 0 100 100 0 0 0\ncpu1 100 0 0 100 100 0 0 0",
        )
        .unwrap();
        let after = CpuTimes::parse(
            "cpu 310 0 0 300 150 0 0 0\ncpu0 150 0 0 160 50 0 0 0\ncpu1 160 0 0 140 100 0 0 0",
        )
        .unwrap();
        // CPU 0's decreasing iowait would falsely beat CPU 1's real 60% use.
        assert_eq!(before.busiest(&after), None);
        let now = Instant::now();
        let mut readings = CpuReadings::default();
        let gap = Duration::from_secs(3);
        let levels = DEFAULT_LOAD;
        readings.push(now, Some(before), gap, levels);
        let shown = readings
            .push(now + Duration::from_secs(2), Some(after), gap, levels)
            .unwrap();
        assert_eq!(shown.tooltip, "CPU\n2 logical CPUs\nElevated use");
        assert!(!shown.description.contains("CPU 0 at"));
        assert!(!shown.description.contains("CPU 1 at"));
    }

    #[test]
    fn averaged_readings_keep_per_cpu_ticks_only_for_the_latest_interval() {
        let now = Instant::now();
        let mut readings = CpuReadings::default();
        for step in 0..4 {
            let times = CpuTimes::parse(&format!(
                "cpu {step} 0 0 {step} 0 0 0 0\ncpu0 {step} 0 0 {step} 0 0 0 0"
            ))
            .unwrap();
            let shown = readings.push(
                now + Duration::from_secs(step * 2),
                Some(times),
                Duration::from_secs(3),
                DEFAULT_LOAD,
            );
            if step > 0 {
                assert!(shown.unwrap().tooltip.ends_with("CPU 0 at 50%"));
            }
        }
        assert_eq!(readings.readings.len(), 4);
        assert!(readings.readings.back().unwrap().1.per_cpu.is_some());
        assert!(
            readings
                .readings
                .iter()
                .take(3)
                .all(|(_, times)| times.per_cpu.is_none())
        );
    }

    #[test]
    fn cpu_details_follow_title_detail_layout_and_thermal_levels() {
        let now = Instant::now();
        let gap = Duration::from_secs(3);
        let levels = BarLoad {
            cpu_average_seconds: 2,
            ..DEFAULT_LOAD
        };
        let first = CpuTimes::parse("cpu 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0").unwrap();
        let mut later = CpuTimes::parse("cpu 5 0 0 95 0 0 0 0\ncpu0 5 0 0 95 0 0 0 0").unwrap();
        later.name = Some("Example CPU");
        later.load_average = Some("1.2".into());
        for (temperature, load, hot) in [
            (59, Load::Normal, false),
            (84, Load::Normal, false),
            (85, Load::High, true),
            (94, Load::High, true),
            (95, Load::Critical, true),
        ] {
            later.temperature = Some(temperature);
            let mut readings = CpuReadings::default();
            readings.push(now, Some(first.clone()), gap, levels);
            let shown = readings
                .push(
                    now + Duration::from_secs(2),
                    Some(later.clone()),
                    gap,
                    levels,
                )
                .unwrap();
            assert_eq!(shown.load, load);
            assert_eq!(
                shown.tooltip,
                format!(
                    "CPU · Example CPU\n1 logical CPU · {temperature} °C\n5% on average over the last 2 s\nCPU 0 at 5%\nLoad 1.2 over 1 min{}",
                    if hot { "\nRunning hot" } else { "" }
                )
            );
            assert_eq!(
                shown.description,
                format!(
                    "CPU use 5% across 1 logical CPU, over the last 2 seconds; Example CPU; {temperature} °C; 5% on average over the last 2 seconds; CPU 0 at 5%; Load 1.2 over 1 min{}",
                    if hot { "; running hot" } else { "" }
                )
            );
        }
    }

    #[test]
    fn cpu_keeps_the_stronger_use_or_temperature_grade() {
        let now = Instant::now();
        let gap = Duration::from_secs(3);
        let first = CpuTimes::parse("cpu 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0").unwrap();
        for (percent, temperature, load) in [
            (90, 85, Load::Critical),
            (60, 85, Load::High),
            (75, 95, Load::Critical),
            (60, 84, Load::Notice),
        ] {
            let mut later = CpuTimes::parse(&format!(
                "cpu {percent} 0 0 {} 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0",
                100 - percent
            ))
            .unwrap();
            later.temperature = Some(temperature);
            let mut readings = CpuReadings::default();
            readings.push(now, Some(first.clone()), gap, DEFAULT_LOAD);
            let shown = readings
                .push(now + Duration::from_secs(2), Some(later), gap, DEFAULT_LOAD)
                .unwrap();
            assert_eq!(shown.load, load, "{percent}% {temperature} °C");
            assert_eq!(shown.description.contains("running hot"), temperature >= 85);
        }
    }

    #[test]
    fn hwmon_selects_only_cpu_package_sensors() {
        let root = std::env::temp_dir().join(format!("venus-hwmon-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let sensor = |device: &str, name: &str, readings: &[(&str, &str, &str)]| {
            let dir = root.join(device);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("name"), name).unwrap();
            for (id, label, value) in readings {
                std::fs::write(dir.join(format!("temp{id}_label")), label).unwrap();
                std::fs::write(dir.join(format!("temp{id}_input")), value).unwrap();
            }
        };
        let mut cached = None;
        sensor("hwmon0", "acpitz\n", &[("1", "Package id 0", "98000")]);
        assert_eq!(cpu_temperature(&root, &mut cached), None);
        sensor(
            "hwmon1",
            "coretemp\n",
            &[("1", "Core 0", "80000"), ("2", "Package id 0", "59499")],
        );
        assert_eq!(cpu_temperature(&root, &mut cached), Some(59));
        assert_eq!(
            cached.as_ref().map(|input| &input.path),
            Some(&root.join("hwmon1/temp2_input"))
        );
        std::fs::write(root.join("hwmon1/temp2_input"), "60500").unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), Some(61));
        // Linux can recycle hwmon IDs without an intervening failed input read.
        std::fs::write(root.join("hwmon1/name"), "acpitz\n").unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), None);
        assert!(cached.is_none());
        std::fs::write(root.join("hwmon1/name"), "coretemp\n").unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), Some(61));
        std::fs::write(root.join("hwmon1/temp2_label"), "Board\n").unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), None);
        assert!(cached.is_none());
        std::fs::remove_dir_all(root.join("hwmon1")).unwrap();
        sensor(
            "hwmon2",
            "k10temp\n",
            &[("1", "Tdie", "60500"), ("2", "Tctl", "70500")],
        );
        assert_eq!(cpu_temperature(&root, &mut cached), Some(71));
        assert_eq!(
            cached.as_ref().map(|input| &input.path),
            Some(&root.join("hwmon2/temp2_input"))
        );
        std::fs::remove_file(root.join("hwmon2/temp2_input")).unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), Some(61));
        assert_eq!(
            cached.as_ref().map(|input| &input.path),
            Some(&root.join("hwmon2/temp1_input"))
        );
        std::fs::write(root.join("hwmon2/temp1_input"), "broken").unwrap();
        assert_eq!(cpu_temperature(&root, &mut cached), None);
        assert!(cached.is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A reading whose aggregate line is `line`, from a machine with `cpus` logical CPUs.
    fn times_on(cpus: usize, line: &str) -> CpuTimes {
        let per_cpu: String = (0..cpus)
            .map(|cpu| format!("\ncpu{cpu} 0 0 0 0 0 0 0 0"))
            .collect();
        CpuTimes::parse(&format!("{line}{per_cpu}\nintr 1 2")).unwrap()
    }

    fn times(line: &str) -> CpuTimes {
        times_on(1, line)
    }

    #[test]
    fn cpu_use_counts_iowait_idle_and_guest_once() {
        // user nice system idle iowait irq softirq steal guest guest_nice
        let earlier_line = "cpu  100 0 0 800 100 0 0 0 50 50";
        // 30 busy (10 of it steal) and 70 idle (20 of it iowait); guest moves but is not counted.
        let later_line = "cpu  115 0 5 850 120 0 0 10 90 90";
        let shown =
            CpuUse::between(&times_on(16, earlier_line), &times_on(16, later_line)).unwrap();
        assert_eq!(shown.label, "\u{f4bc} 30%");
        assert_eq!(
            shown.description,
            "CPU use 30% across 16 logical CPUs, over the last 2 seconds"
        );
        assert_eq!(shown.tooltip, "CPU\n16 logical CPUs");
        let shown = CpuUse::between(&times(earlier_line), &times(later_line)).unwrap();
        assert_eq!(
            shown.description,
            "CPU use 30% across 1 logical CPU, over the last 2 seconds"
        );
        assert_eq!(shown.tooltip, "CPU\n1 logical CPU");
        // Whole percentages round to nearest, from 0 to 100.
        let at = |busy, idle| times(&format!("cpu {busy} 0 0 {idle} 0 0 0 0"));
        for (busy, idle, label) in [
            (0, 3, "\u{f4bc} 0%"),
            (1, 199, "\u{f4bc} 1%"),
            (2, 1, "\u{f4bc} 67%"),
            (5, 0, "\u{f4bc} 100%"),
        ] {
            assert_eq!(
                CpuUse::between(&at(0, 0), &at(busy, idle)).unwrap().label,
                label
            );
        }
    }

    #[test]
    fn cpu_use_rejects_bad_readings_instead_of_showing_zero() {
        for stat in [
            "",
            "intr 1 2 3 4 5 6 7 8\ncpu0 0 0 0 0 0 0 0 0",
            "cpu0 1 2 3 4 5 6 7 8\ncpu1 0 0 0 0 0 0 0 0",
            "cpu 1 2 3 4 5 6 7\ncpu0 0 0 0 0 0 0 0 0",
            "cpu 1 2 3 4 x 6 7 8\ncpu0 0 0 0 0 0 0 0 0",
            "cpu 1 2 3 -4 5 6 7 8\ncpu0 0 0 0 0 0 0 0 0",
            "cpu 18446744073709551615 1 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0",
            // A valid aggregate line without the per-CPU lines right after it.
            "cpu 1 2 3 4 5 6 7 8",
            "cpu 1 2 3 4 5 6 7 8\nintr 1 2\ncpu0 0 0 0 0 0 0 0 0",
            "cpu 1 2 3 4 5 6 7 8\ncpux 0 0 0 0 0 0 0 0",
        ] {
            assert_eq!(CpuTimes::parse(stat), None, "{stat:?}");
        }
        let base = times("cpu 100 0 0 100 0 0 0 0");
        for later in [
            "cpu 100 0 0 100 0 0 0 0",
            "cpu 90 0 0 120 0 0 0 0",
            "cpu 120 0 0 90 0 0 0 0",
        ] {
            assert_eq!(CpuUse::between(&base, &times(later)), None, "{later:?}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn host_readers_return_native_cpu_load_and_physical_memory() {
        let (_, cpus) = host::cpu_load().expect("aggregate CPU statistics");
        assert!(cpus > 0);
        let per_cpu = host::per_cpu_load().expect("per-CPU statistics and allocation cleanup");
        assert_eq!(per_cpu.len(), cpus);
        assert!(!host::cpu_name().expect("CPU brand").trim().is_empty());
        let load = host::load_average().expect("load average");
        assert!(load.is_finite() && load >= 0.0);
        let (_, page_size, memsize) = host::memory().expect("VM statistics and physical memory");
        assert!(page_size > 0 && memsize > 0);
        let expected = std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .expect("native physical-memory comparison");
        assert!(expected.status.success(), "{expected:?}");
        assert_eq!(
            memsize,
            std::str::from_utf8(&expected.stdout)
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap()
        );
    }

    #[test]
    fn host_cpu_use_counts_user_system_and_nice_as_busy() {
        // user system idle nice
        let earlier = CpuTimes::from_host_ticks([100, 50, 800, 10], 10);
        let later = CpuTimes::from_host_ticks([115, 60, 870, 15], 10);
        let shown = CpuUse::between(&earlier, &later).unwrap();
        assert_eq!(shown.label, "\u{f4bc} 30%");
        assert_eq!(
            shown.description,
            "CPU use 30% across 10 logical CPUs, over the last 2 seconds"
        );
        // A counter that wrapped shows nothing for that interval.
        let wrapped = CpuTimes::from_host_ticks([u32::MAX, 0, 800, 0], 10);
        let after_wrap = CpuTimes::from_host_ticks([5, 0, 801, 0], 10);
        assert_eq!(CpuUse::between(&wrapped, &after_wrap), None);
    }

    #[test]
    fn host_ram_use_is_app_wired_and_compressed_over_physical_memory() {
        // internal purgeable wired compressed, in 16 KiB pages of 16 GiB: 6 GiB app memory,
        // 2 GiB wired and 1 GiB compressed.
        let gib = 1 << 16;
        let pages = [7 * gib, gib, 2 * gib, gib];
        let shown = RamUse::from_host_pages(pages, 16_384, 16 << 30).unwrap();
        assert_eq!(shown.label, "\u{efc5} 56%");
        assert_eq!(shown.description, "RAM use 56%, 9.0 GiB of 16.0 GiB");
        assert_eq!(shown.tooltip, "RAM\n9.0 GiB used of 16.0 GiB");
        for (pages, page_size, memsize) in [
            ([0, 0, 0, 0], 16_384, 0),
            ([1, 2, 0, 0], 16_384, 1 << 30),
            ([gib, 0, 0, 1], 16_384, 1 << 30),
            ([gib, 0, 0, 0], 0, 1 << 30),
            ([u64::MAX, 0, 0, 0], 16_384, u64::MAX),
        ] {
            assert_eq!(
                RamUse::from_host_pages(pages, page_size, memsize),
                None,
                "{pages:?} {page_size} {memsize}"
            );
        }
    }

    #[test]
    fn ram_use_is_total_minus_available_over_total() {
        let shown = RamUse::parse(
            "MemTotal:       32800000 kB\nMemFree:         1000000 kB\n\
             MemAvailable:   18677760 kB\nCached:         9000000 kB\n",
        )
        .unwrap();
        assert_eq!(shown.label, "\u{efc5} 43%");
        assert_eq!(shown.description, "RAM use 43%, 13.5 GiB of 31.3 GiB");
        assert_eq!(shown.tooltip, "RAM\n13.5 GiB used of 31.3 GiB");
        // Whole percentages round to nearest, from 0 to 100.
        for (total, available, label) in [
            (3, 3, "\u{efc5} 0%"),
            (200, 199, "\u{efc5} 1%"),
            (3, 1, "\u{efc5} 67%"),
            (3, 0, "\u{efc5} 100%"),
        ] {
            let meminfo = format!("MemTotal: {total} kB\nMemAvailable: {available} kB\n");
            assert_eq!(RamUse::parse(&meminfo).unwrap().label, label, "{meminfo:?}");
        }
    }

    #[test]
    fn disk_use_is_used_over_used_and_available_rounded_up_as_gnu_df_does() {
        // 4 KiB fragments of a 100 GiB filesystem: 80 GiB used, 15 GiB free to users and 5 GiB
        // reserved for root, so use is 80 of 95 GiB, 84.2% rounded up.
        let gib = 1 << 18;
        let shown = DiskUse::of(100 * gib, 20 * gib, 15 * gib, 4096, "/home").unwrap();
        assert_eq!(shown.label, "\u{f0a0} 85%");
        assert_eq!(
            shown.description,
            "Disk use 85% of 100.0 GiB on /home, 15.0 GiB free"
        );
        assert_eq!(
            shown.tooltip,
            "Disk \u{b7} /home\n15.0 GiB free of 100.0 GiB"
        );
        // GiB keep one decimal, like RAM's total.
        let shown = DiskUse::of(9 * gib + gib / 2, 3 * gib, 3 * gib, 4096, "/").unwrap();
        assert_eq!(
            shown.description,
            "Disk use 69% of 9.5 GiB on /, 3.0 GiB free"
        );
        assert_eq!(shown.tooltip, "Disk \u{b7} /\n3.0 GiB free of 9.5 GiB");
        // Whole percentages round up, from 0 to 100.
        for (blocks, free, available, label) in [
            (3, 3, 3, "\u{f0a0} 0%"),
            (1000, 999, 999, "\u{f0a0} 1%"),
            (200, 199, 199, "\u{f0a0} 1%"),
            (3, 1, 1, "\u{f0a0} 67%"),
            (3, 0, 0, "\u{f0a0} 100%"),
            // A full filesystem with root's reserve left still reads 100%.
            (10, 1, 0, "\u{f0a0} 100%"),
        ] {
            assert_eq!(
                DiskUse::of(blocks, free, available, 1, "/").unwrap().label,
                label,
                "{blocks} {free} {available}"
            );
        }
    }

    #[test]
    fn disk_use_rejects_bad_readings_instead_of_showing_zero() {
        for (blocks, free, available, fragment) in [
            // No size.
            (0, 0, 0, 4096),
            (100, 50, 50, 0),
            // Free blocks above all blocks.
            (100, 101, 50, 4096),
            // Nothing used or available.
            (100, 100, 0, 4096),
            // Sizes past u64 bytes.
            (u64::MAX, 0, 0, 2),
            (u64::MAX / 2, u64::MAX / 4, u64::MAX / 2, 2),
        ] {
            assert_eq!(
                DiskUse::of(blocks, free, available, fragment, "/"),
                None,
                "{blocks} {free} {available} {fragment}"
            );
        }
    }

    #[test]
    fn disk_use_reads_the_filesystem_holding_a_path() {
        let shown = DiskUse::read(Path::new("/")).unwrap();
        assert!(shown.label.starts_with("\u{f0a0} "), "{}", shown.label);
        assert!(
            shown.description.contains(" on /, "),
            "{}",
            shown.description
        );
        assert_eq!(mount_point(Path::new("/")), Some("/".into()));
        // A path below the root mount names the topmost ancestor on its device.
        let directory = std::env::temp_dir();
        let mount = mount_point(&directory).unwrap();
        let device = |path: &Path| std::fs::metadata(path).unwrap().dev();
        assert_eq!(device(&mount), device(&directory));
        assert!(
            mount
                .parent()
                .is_none_or(|parent| device(parent) != device(&mount))
        );
        let missing = directory.join("eon-disk-reading-missing");
        assert_eq!(DiskUse::read(&missing), None);
        assert_eq!(mount_point(&missing), None);
    }

    #[test]
    fn ram_use_rejects_bad_readings_instead_of_showing_zero() {
        for meminfo in [
            "",
            "MemTotal: 100 kB\nMemFree: 90 kB\n",
            "MemAvailable: 10 kB\n",
            "MemTotal: 0 kB\nMemAvailable: 0 kB\n",
            "MemTotal: 100 kB\nMemAvailable: 101 kB\n",
            "MemTotal: 100\nMemAvailable: 10 kB\n",
            "MemTotal: 100 kB\nMemAvailable: x kB\n",
            "MemTotal: -100 kB\nMemAvailable: 10 kB\n",
            "MemTotalX: 100 kB\nMemAvailable: 10 kB\n",
        ] {
            assert_eq!(RamUse::parse(meminfo), None, "{meminfo:?}");
        }
    }
}
