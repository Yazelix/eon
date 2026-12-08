//! Persistent supervisor and startup-failure diagnostics. Desktop launchers may
//! discard stderr, so failure output needs a home that outlives the launch.

use super::{
    generation::valid_generation, managed_environment::nonempty_environment_path,
    report::GpuAdapter, supervisor::effective_uid,
};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
    sync::{Arc, Mutex, PoisonError},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const RETAINED_LOGS: usize = 20;
/// Startup-failure records are pruned apart, so failed launches never evict supervisor logs.
const RETAINED_LAUNCH_LOGS: usize = 5;
const UNASSIGNED_LAUNCH: &str = "launch";
const RETAINED_ORBIT_LOGS: usize = 100;
const LOG_BYTES: u64 = 1 << 20;
/// Copied output stops this far below the bound, so a full log still records
/// how Eon Desktop and the supervisor ended.
const RECORD_RESERVE: u64 = 64 << 10;

pub(super) struct DiagnosticLog {
    sink: Mutex<Option<Sink>>,
    /// Where this supervisor's Orbit hosts keep their stderr: the `orbit`
    /// directory inside the log's own, which the log prune never enters.
    orbit_directory: Result<PathBuf, String>,
    /// The messages `note_once` has already noted.
    noted: Mutex<HashSet<String>>,
}

struct Sink {
    path: PathBuf,
    file: File,
    written: u64,
    truncated: bool,
}

impl DiagnosticLog {
    /// Opens this supervisor's log in `$XDG_STATE_HOME/eon/logs`; a log that cannot
    /// be created is reported on stderr and leaves the supervisor without one.
    pub(super) fn open(generation: &str, mode: &str) -> Arc<Self> {
        Self::open_in(Self::directory(), generation, mode)
    }

    pub(super) fn open_in(
        directory: Result<PathBuf, String>,
        generation: &str,
        mode: &str,
    ) -> Arc<Self> {
        let log = Self::open_sink(directory, generation);
        log.record(&format!(
            "supervisor started: generation {generation}, {mode} mode, pid {}",
            process::id()
        ));
        log
    }

    pub(super) fn startup_failure(generation: Option<&str>, mode: &str, reason: &'static str) {
        let generation = generation.filter(|id| valid_generation(id));
        let generation = generation.unwrap_or("unassigned");
        let log = Self::open_sink(Self::directory(), UNASSIGNED_LAUNCH);
        log.record(&format!(
            "startup failed: {reason}, generation {generation}, {mode} mode, pid {}",
            process::id()
        ));
    }

    fn directory() -> Result<PathBuf, String> {
        state_directory()
            .map(|state| state.join("logs"))
            .ok_or_else(|| "neither XDG_STATE_HOME nor HOME is an absolute path".to_string())
    }

    fn open_sink(directory: Result<PathBuf, String>, generation: &str) -> Arc<Self> {
        let orbit_directory = directory
            .as_ref()
            .map(|directory| directory.join("orbit"))
            .map_err(Clone::clone);
        let sink = directory
            .and_then(|directory| create(&directory, generation))
            .inspect_err(|error| {
                let _ = writeln!(
                    io::stderr(),
                    "eon: warning: diagnostic log unavailable: {error}"
                );
            })
            .ok();
        Arc::new(Self {
            sink: Mutex::new(sink),
            orbit_directory,
            noted: Mutex::default(),
        })
    }

    pub(super) fn orbit_directory(&self) -> Result<&Path, &str> {
        self.orbit_directory.as_deref().map_err(String::as_str)
    }

    /// Appends one timestamped line.
    pub(super) fn record(&self, message: &str) {
        self.append(format!("{} {message}\n", timestamp()).as_bytes(), true);
    }

    /// Where the full line was written, for a diagnostic that exceeds a wire bound.
    pub(super) fn record_location(&self, message: &str) -> Option<PathBuf> {
        let bytes = format!("{} {message}\n", timestamp());
        if self.append(bytes.as_bytes(), true) {
            self.sink
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .map(|s| s.path.clone())
        } else {
            None
        }
    }

    /// Records a supervisor diagnostic and prints it on stderr.
    pub(super) fn note(&self, message: &str) {
        self.record(message);
        let _ = writeln!(io::stderr(), "{message}");
    }

    /// Notes `message` unless this log already noted it, so a diagnostic that every
    /// reread of the same input repeats appears once per supervisor.
    pub(super) fn note_once(&self, message: &str) {
        let first = self
            .noted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(message.to_owned());
        if first {
            self.note(message);
        }
    }

    /// Copies a child's stderr verbatim to the log and to the supervisor's
    /// stderr until every writer closes it. The log gets whole lines, so a
    /// concurrent record never lands inside one.
    pub(super) fn relay(
        self: &Arc<Self>,
        mut stderr: impl Read + Send + 'static,
    ) -> io::Result<JoinHandle<()>> {
        let log = Arc::clone(self);
        thread::Builder::new()
            .name("eon-diagnostic-relay".into())
            .spawn(move || {
                let mut buffer = [0; 8192];
                let mut pending = Vec::new();
                loop {
                    match stderr.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            pending.extend_from_slice(&buffer[..count]);
                            // A line longer than the buffer goes out in pieces.
                            let whole = match pending.iter().rposition(|&byte| byte == b'\n') {
                                Some(end) => end + 1,
                                None if pending.len() >= buffer.len() => pending.len(),
                                None => 0,
                            };
                            // Log first, so a blocked stderr cannot hold back a whole line.
                            if whole > 0 {
                                log.append(&pending[..whole], false);
                                pending.drain(..whole);
                            }
                            let _ = io::stderr().write_all(&buffer[..count]);
                        }
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                if !pending.is_empty() {
                    log.append(&pending, false);
                }
            })
    }

    pub(super) fn append_child_output(&self, bytes: &[u8]) {
        self.append(bytes, false);
    }

    fn append(&self, bytes: &[u8], record: bool) -> bool {
        let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(sink) = sink.as_mut() else {
            return false;
        };
        if !record && sink.truncated {
            return false;
        }
        let limit = if record {
            LOG_BYTES
        } else {
            LOG_BYTES - RECORD_RESERVE
        };
        if sink.written + bytes.len() as u64 <= limit {
            if sink.file.write_all(bytes).is_ok() {
                sink.written += bytes.len() as u64;
                return true;
            }
        } else if !record {
            sink.truncated = true;
            let marker = format!(
                "\n{} copied output reached the log bound; later output is dropped\n",
                timestamp()
            );
            if sink.written + marker.len() as u64 <= LOG_BYTES
                && sink.file.write_all(marker.as_bytes()).is_ok()
            {
                sink.written += marker.len() as u64;
            }
        }
        false
    }
}

/// Eon's directory in `$XDG_STATE_HOME`, or in `~/.local/state` without it.
pub(super) fn state_directory() -> Option<PathBuf> {
    nonempty_environment_path("XDG_STATE_HOME")
        .filter(|path| path.is_absolute())
        .or_else(|| {
            nonempty_environment_path("HOME")
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/state"))
        })
        .map(|state| state.join("eon"))
}

fn prepare_directory(directory: &Path) -> Result<(), String> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let metadata = fs::symlink_metadata(directory)
        .map_err(|error| format!("cannot inspect {}: {error}", directory.display()))?;
    if !metadata.file_type().is_dir() || metadata.uid() != effective_uid() {
        return Err(format!(
            "{} must be an owned directory",
            directory.display()
        ));
    }
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("cannot protect {}: {error}", directory.display()))
}

/// The stderr log of one Orbit run in `directory`.
pub(super) fn orbit_log_path(
    directory: &Path,
    component_generation: &str,
    session_id: &str,
    run_id: &str,
) -> PathBuf {
    directory.join(format!("{component_generation}-{session_id}-{run_id}.log"))
}

/// The generation whose Orbit log names `caller`, an `EON_TERMINAL` value, as
/// `orbit_log_path` named it: the generation that ran that terminal, while
/// its log remains.
pub(super) fn orbit_run_generation(caller: &str) -> Option<String> {
    let (session, run) = caller.split_once('.')?;
    let suffix = format!("-{session}-{run}.log");
    let logs = state_directory()?.join("logs").join("orbit");
    fs::read_dir(logs).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let generation = name.strip_suffix(&suffix)?;
        valid_generation(generation).then(|| generation.to_owned())
    })
}

/// The suffix a failure line carries to name an Orbit log that exists.
pub(super) fn orbit_log_suffix(path: Option<&Path>) -> String {
    path.filter(|path| path.exists())
        .map(|path| format!("; Orbit log: {}", path.display()))
        .unwrap_or_default()
}

pub(super) fn open_orbit_log(
    directory: &Path,
    component_generation: &str,
    session_id: &str,
    run_id: &str,
) -> Result<(File, PathBuf), String> {
    prepare_directory(directory)?;
    let path = orbit_log_path(directory, component_generation, session_id, run_id);
    let file = crate::private_file::create(&path)?;
    // Orbit inherits this open file description, so its lock outlives the spawn.
    file.try_lock()
        .map_err(|error| format!("cannot lock {}: {error}", path.display()))?;
    prune_orbit(directory, RETAINED_ORBIT_LOGS);
    Ok((file, path))
}

fn create(directory: &Path, generation: &str) -> Result<Sink, String> {
    let start = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    create_at(directory, generation, start)
}

fn create_at(directory: &Path, generation: &str, start: u64) -> Result<Sink, String> {
    const REOPENS: u32 = 16;
    prepare_directory(directory)?;
    let pid = process::id();
    let start_sequence = fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let (written, seconds, entry_pid, sequence) = log_fields(name.to_str()?)?;
            (written == generation && seconds == start && entry_pid == pid)
                .then(|| sequence.saturating_add(1))
        })
        .max()
        .unwrap_or(0);
    let (file, path) = (0..REOPENS)
        .find_map(|attempt| {
            let sequence = start_sequence.saturating_add(attempt);
            let name = if sequence == 0 {
                format!("{generation}-{start}-{pid}.log")
            } else {
                format!("{generation}-{start}-{pid}.{sequence}.log")
            };
            let path = directory.join(name);
            match crate::private_file::create_io(&path) {
                Ok(file) => Some(Ok((file, path))),
                Err(error)
                    if attempt + 1 < REOPENS && error.kind() == io::ErrorKind::AlreadyExists =>
                {
                    None
                }
                Err(error) => Some(Err(format!("cannot create {}: {error}", path.display()))),
            }
        })
        .expect("at least one attempt")?;
    // The lock marks the log live, so no supervisor's pruning removes it.
    let _ = file.try_lock();
    let launch = generation == UNASSIGNED_LAUNCH;
    let keep = if launch {
        RETAINED_LAUNCH_LOGS
    } else {
        RETAINED_LOGS
    };
    prune(directory, keep, launch);
    Ok(Sink {
        path,
        file,
        written: 0,
        truncated: false,
    })
}

/// Deletes all but the newest `keep` ordered logs, skipping logs a live process holds.
fn prune_by<K: Ord>(
    directory: &Path,
    keep: usize,
    mut order: impl FnMut(&fs::DirEntry) -> Option<K>,
) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut logs = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| Some((order(&entry)?, entry.path())))
        .collect::<Vec<_>>();
    logs.sort_unstable_by(|(left, _), (right, _)| right.cmp(left));
    for (_, path) in logs.into_iter().skip(keep) {
        let finished = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .is_ok_and(|file| file.try_lock().is_ok());
        if finished {
            let _ = fs::remove_file(path);
        }
    }
}

/// Deletes all but the newest `keep` supervisor logs, or with `launch` startup-failure
/// records, skipping logs a live supervisor holds.
fn prune(directory: &Path, keep: usize, launch: bool) {
    prune_by(directory, keep, |entry| {
        let name = entry.file_name();
        let (label, seconds, pid, sequence) = log_fields(name.to_str()?)?;
        ((label == UNASSIGNED_LAUNCH) == launch).then_some((seconds, pid, sequence))
    });
}

/// The generation, start second, PID and same-second reopen sequence that an Eon log's name records.
fn log_fields(name: &str) -> Option<(&str, u64, u32, u32)> {
    let mut fields = name.strip_suffix(".log")?.rsplitn(3, '-');
    let pid_field = fields.next()?;
    let (pid, sequence) = match pid_field.split_once('.') {
        Some((pid, sequence)) => (
            pid.parse().ok()?,
            (!sequence.starts_with('0') && sequence.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| sequence.parse::<u32>().ok())
                .flatten()?,
        ),
        None => (pid_field.parse().ok()?, 0),
    };
    let seconds = fields.next()?.parse().ok()?;
    let generation = fields
        .next()
        .filter(|generation| valid_generation(generation) || *generation == UNASSIGNED_LAUNCH)?;
    Some((generation, seconds, pid, sequence))
}

/// The Eon logs `names` that `generation` wrote, newest first. With `fallback`, a generation
/// that wrote none, or none at all, takes the label that wrote the newest log.
fn generation_logs<'a>(
    names: &[&'a str],
    generation: Option<&str>,
    fallback: bool,
) -> Vec<&'a str> {
    let mut logs: Vec<_> = names
        .iter()
        .filter_map(|name| Some((log_fields(name)?, *name)))
        .collect();
    logs.sort_by_key(|((_, seconds, pid, sequence), _)| {
        std::cmp::Reverse((*seconds, *pid, *sequence))
    });
    let wanted = generation
        .filter(|generation| valid_generation(generation))
        .filter(|generation| logs.iter().any(|((written, ..), _)| written == generation))
        .or_else(|| {
            logs.first()
                .filter(|_| fallback)
                .map(|((written, ..), _)| *written)
        });
    logs.into_iter()
        .filter(|((written, ..), _)| Some(*written) == wanted)
        .map(|(_, name)| name)
        .collect()
}

/// The last `lines` lines of `text`.
fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|line| format!("{line}\n"))
        .collect()
}

/// The newest diagnostic log of `generation`, else with `fallback` the newest of any, its last
/// `lines` lines and the GPU adapter from its generation (the newest supervisor's for a launch
/// failure). It creates and prunes nothing, and reads nothing without a `generation` or `fallback`.
pub(super) fn newest_log(
    generation: Option<&str>,
    fallback: bool,
    lines: usize,
) -> Result<(PathBuf, String, Option<GpuAdapter>), String> {
    if generation.is_none() && !fallback {
        return Err("no calling window".into());
    }
    let directory = DiagnosticLog::directory()?;
    let entries = fs::read_dir(&directory)
        .map_err(|error| format!("cannot list {}: {error}", directory.display()))?;
    let names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut logs = generation_logs(&names, generation, fallback).into_iter();
    let name = logs
        .next()
        .ok_or_else(|| format!("no supervisor log in {}", directory.display()))?;
    let path = directory.join(name);
    let text = read_log(&path)?;
    let gpu = if fallback && name.starts_with(UNASSIGNED_LAUNCH) {
        names.retain(|name| !name.starts_with(UNASSIGNED_LAUNCH));
        logs = generation_logs(&names, None, true).into_iter();
        None
    } else {
        GpuAdapter::last_in(&text)
    };
    // After an in-place update the generation's new log has no record: the new supervisor
    // keeps the running Venus, which records its adapter only when it builds a renderer.
    let gpu = gpu.or_else(|| {
        logs.find_map(|name| GpuAdapter::last_in(&read_log(&directory.join(name)).ok()?))
    });
    Ok((path, tail(&text, lines), gpu))
}

/// The last `LOG_BYTES` of the log at `path`, which no log outgrows.
fn read_log(path: &Path) -> Result<String, String> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let length = file.metadata().map_or(0, |metadata| metadata.len());
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(length.saturating_sub(LOG_BYTES)))
        .and_then(|_| file.take(LOG_BYTES).read_to_end(&mut bytes))
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn prune_orbit(directory: &Path, keep: usize) {
    prune_by(directory, keep, |entry| {
        let name = entry.file_name();
        if !name.to_str()?.ends_with(".log") {
            return None;
        }
        entry.metadata().ok()?.modified().ok()
    });
}

fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs() as libc::time_t;
    crate::platform::LocalTime::from_seconds(seconds)
        .map(|time| time.timestamp(now.subsec_millis()))
        .unwrap_or_else(|| format!("@{seconds}"))
}

/// Opt-in benchmark diagnostics; never waits for a reader or writes the pressured disk.
// The Venus and Orbit copies mirror this format at their own ownership boundaries.
pub(super) fn bench_trace(stage: &str, detail: impl std::fmt::Display) -> bool {
    if !bench_tracing() {
        return false;
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static SOCKET: Mutex<Option<std::os::unix::net::UnixDatagram>> = Mutex::new(None);
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static LOST: AtomicU64 = AtomicU64::new(0);
    let mut slot = SOCKET.lock().unwrap_or_else(PoisonError::into_inner);
    let socket = slot.take().or_else(|| {
        let path = std::env::var_os("EON_BENCH_TRACE")?;
        let socket = std::os::unix::net::UnixDatagram::unbound().ok()?;
        let blocking = LOST.load(Ordering::Relaxed) == 0
            && std::env::var("EON_BENCH_TRACE_BLOCKING").as_deref() == Ok("1");
        socket.set_nonblocking(!blocking).ok()?;
        socket
            .set_write_timeout(blocking.then_some(Duration::from_secs(1)))
            .ok()?;
        socket.connect(path).ok()?;
        Some(socket)
    });
    let sent = socket.as_ref().is_some_and(|socket| {
        let time = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let nanos = time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64;
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let (pid, lost) = (process::id(), LOST.load(Ordering::Relaxed));
        let packet = format!("runtime\t{pid}\t{seq}\t{nanos}\t{lost}\t{stage}\t{detail}");
        packet.len() <= 4096
            && (0..4).find_map(|_| match socket.send(packet.as_bytes()) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => None,
                result => Some(result.is_ok()),
            }) == Some(true)
    });
    if sent {
        *slot = socket;
    } else {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
    sent
}

/// The final event lets the benchmark reject incomplete diagnostics.
pub(super) struct BenchTrace;
impl BenchTrace {
    pub(super) fn start() -> Self {
        bench_trace("start", "");
        Self
    }
}
impl Drop for BenchTrace {
    fn drop(&mut self) {
        bench_trace("end", "");
    }
}

pub(super) fn bench_tracing() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("EON_BENCH_TRACE").is_some())
}

#[cfg(test)]
mod tests {
    use super::{
        DiagnosticLog, GpuAdapter, LOG_BYTES, RETAINED_LAUNCH_LOGS, RETAINED_LOGS,
        UNASSIGNED_LAUNCH, create, create_at, generation_logs, newest_log, prune, tail,
    };
    use std::{
        fs::{self, File},
        io::{self, Read},
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
        sync::Arc,
    };

    const GENERATION: &str = "g1-0123456789abcdef0123456789abcdef";
    const OTHER: &str = "g1-fedcba9876543210fedcba9876543210";
    const GPU: &str = r#"venus: gpu adapter {"name":"Intel","device_type":"IntegratedGpu","backend":"Vulkan","driver":"","driver_info":"","software":false}"#;

    fn newest_log_name<'a>(names: &[&'a str], generation: Option<&str>) -> Option<&'a str> {
        generation_logs(names, generation, true).first().copied()
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn pruning_keeps_the_newest_and_live_logs_only() {
        let root = crate::test_support::TempDir::new();
        let logs = root.join("logs");
        // Unlock, not only drop: a child forked meanwhile by a parallel test shares this open file
        // description until it execs, and the lock would last as long (eon-prune-test-flake-sj0c).
        create(&logs, GENERATION).unwrap().file.unlock().unwrap();
        let own = format!("-{}.log", std::process::id());
        // Fixtures carry another PID, so none can pass for the log create() made.
        let pid = std::process::id() + 1;
        let name = |seconds: u64| format!("{GENERATION}-{seconds}-{pid}.log");
        for seconds in 1..=4 {
            File::create(logs.join(name(seconds))).unwrap();
        }
        let live = File::open(logs.join(name(1))).unwrap();
        live.try_lock().unwrap();
        File::create(root.join("target")).unwrap();
        symlink(root.join("target"), logs.join(name(0))).unwrap();
        let foreign = [
            "notes.log".to_string(),
            format!("g1-abc-2-{pid}.log"),
            format!("grocery-1-{pid}.log"),
            format!("{GENERATION}-x-{pid}.log"),
        ];
        for name in &foreign {
            File::create(logs.join(name)).unwrap();
        }
        let left = || {
            let mut names = fs::read_dir(&logs)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect::<Vec<_>>();
            names.sort();
            names
        };

        prune(&logs, 2, false);

        let mut expected = [name(0), name(1), name(4)]
            .into_iter()
            .chain(foreign.iter().cloned())
            .collect::<Vec<_>>();
        expected.sort();
        let (created, others): (Vec<_>, Vec<_>) = left()
            .into_iter()
            .partition(|name| name.ends_with(&own) && name.starts_with(GENERATION));
        assert_eq!(created.len(), 1);
        assert_eq!(others, expected);
        assert_eq!(mode(&logs), 0o700);
        assert_eq!(mode(&logs.join(&created[0])), 0o600);

        prune(&logs, 0, false);

        assert!(!left().iter().any(|name| name.ends_with(&own)));
        assert!(logs.join(name(1)).exists());
        assert!(!logs.join(name(4)).exists());
        assert!(root.join("target").exists());
        drop(live);
    }

    #[test]
    fn failed_launches_prune_apart_and_never_evict_supervisor_logs() {
        let root = crate::test_support::TempDir::new();
        let logs = root.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let pid = std::process::id() + 1;
        let supervisor = |seconds| logs.join(format!("{GENERATION}-{seconds}-{pid}.log"));
        let launch = |seconds| logs.join(format!("launch-{seconds}-{pid}.log"));
        (1..=RETAINED_LOGS).for_each(|seconds| drop(File::create(supervisor(seconds)).unwrap()));
        (100..100 + RETAINED_LAUNCH_LOGS).for_each(|at| drop(File::create(launch(at)).unwrap()));
        let _launch = create_at(&logs, UNASSIGNED_LAUNCH, 105).unwrap();
        assert!((1..=RETAINED_LOGS).all(|seconds| supervisor(seconds).exists()));
        assert!(!launch(100).exists() && launch(101).exists());
        let _supervisor = create_at(&logs, GENERATION, 21).unwrap();
        assert!(!supervisor(1).exists() && supervisor(2).exists());
        assert!((101..=104).all(|seconds| launch(seconds).exists()));
    }

    #[test]
    fn report_reads_the_newest_log_of_the_generation_else_of_any() {
        let names: [&str; 8] = [
            &format!("{GENERATION}-100-7.log"),
            &format!("{GENERATION}-100-9.log"),
            &format!("{GENERATION}-99-50.log"),
            &format!("{OTHER}-200-1.log"),
            "notes.log",
            &format!("{GENERATION}-300-x.log"),
            "launch-300-1.log",
            "launch-250-1.log",
        ];
        let pick = |generation| newest_log_name(&names, generation);
        let own = ["100-9", "100-7", "99-50"].map(|name| format!("{GENERATION}-{name}.log"));
        let missing = Some("g1-00000000000000000000000000000000");
        assert_eq!(pick(Some(GENERATION)), Some(own[0].as_str()));
        let newest = "launch-300-1.log";
        assert_eq!(pick(missing), Some(newest));
        assert_eq!(pick(None), Some(newest));
        assert_eq!(newest_log_name(&["notes.log"], None), None);
        // Without fallback, as for doctor, only the generation's own logs count, newest first.
        let strict = |generation| generation_logs(&names, generation, false);
        assert_eq!(strict(Some(GENERATION)), own);
        assert!(strict(missing).is_empty());
        assert!(strict(None).is_empty() && strict(Some("launch")).is_empty());

        assert_eq!(tail("a\nb\nc\n", 2), "b\nc\n");
        assert_eq!(tail("a\nb", 5), "a\nb\n");
        assert_eq!(tail("", 5), "");
    }

    #[test]
    fn report_keeps_launch_tail_and_newest_supervisor_gpu() {
        if std::env::var_os("EON_TEST_REPORT_LOGS").is_none() {
            let root = crate::test_support::TempDir::new();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env("XDG_STATE_HOME", &root)
                .env("EON_TEST_REPORT_LOGS", "1")
                .status()
                .unwrap();
            assert!(status.success());
            assert!(root.join("eon/logs").is_dir(), "the child ran no test");
            return;
        }
        let logs = DiagnosticLog::directory().unwrap();
        assert!(!logs.exists());
        fs::create_dir_all(&logs).unwrap();
        let launch = logs.join("launch-4-1.log");
        fs::write(&launch, "startup failed\n").unwrap();
        assert!(newest_log(None, true, 1).unwrap().2.is_none());
        fs::write(logs.join(format!("{GENERATION}-3-1.log")), "updated").unwrap();
        fs::write(logs.join(format!("{OTHER}-2-1.log")), GPU).unwrap();
        assert!(newest_log(None, true, 1).unwrap().2.is_none());
        fs::write(logs.join(format!("{GENERATION}-1-1.log")), GPU).unwrap();
        let (path, tail, gpu) = newest_log(None, true, 1).unwrap();
        assert_eq!((path, tail), (launch, "startup failed\n".into()));
        assert!(gpu.unwrap().summary().starts_with("Intel"));
    }

    #[test]
    fn copied_output_stops_below_the_bound_and_records_still_fit() {
        let root = crate::test_support::TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), GENERATION, "eon");
        let chunk = vec![b'x'; 8192];
        for _ in 0..(LOG_BYTES / 8192 + 2) {
            log.append(&chunk, false);
        }
        log.append(b"late copied output", false);
        log.record("Eon Desktop exited: signal: 6 (SIGABRT)");
        let path = fs::read_dir(root.join("logs"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.lines()
                .next()
                .unwrap()
                .contains(&format!("supervisor started: generation {GENERATION}"))
        );
        assert_eq!(
            text.matches("copied output reached the log bound").count(),
            1
        );
        assert!(!text.contains("late copied output"));
        assert!(
            text.trim_end()
                .ends_with("Eon Desktop exited: signal: 6 (SIGABRT)")
        );

        for _ in 0..1024 {
            log.record(&"y".repeat(1000));
        }
        assert!(fs::metadata(&path).unwrap().len() <= LOG_BYTES);
    }

    #[test]
    fn relayed_lines_stay_whole_when_a_record_arrives_between_reads() {
        /// Reads `fragments` one at a time, and the supervisor records before each read.
        struct Fragments(Arc<DiagnosticLog>, std::vec::IntoIter<&'static [u8]>);
        impl Read for Fragments {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.0.record("supervisor note");
                let fragment = self.1.next().unwrap_or_default();
                buffer[..fragment.len()].copy_from_slice(fragment);
                Ok(fragment.len())
            }
        }
        let root = crate::test_support::TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), GENERATION, "eon");
        let (head, rest) = GPU.as_bytes().split_at(30);
        let fragments = vec![&[b'x'; 8192][..], head, rest, &b"\nvenus: unended"[..]];
        let reader = Fragments(Arc::clone(&log), fragments.into_iter());
        log.relay(reader).unwrap().join().unwrap();
        let path = fs::read_dir(root.join("logs")).unwrap().next().unwrap();
        let text = fs::read_to_string(path.unwrap().path()).unwrap();
        assert!(text.contains(&format!("{GPU}\n")), "{text}");
        let after = text.split(&"x".repeat(8192)).nth(1).unwrap_or_default();
        assert!(after.find(" supervisor note") < after.find("venus"));
        assert!(text.ends_with("supervisor note\nvenus: unended"), "{text}");
        assert!(GpuAdapter::last_in(&text).is_some_and(|gpu| gpu.summary().starts_with("Intel")));
    }

    #[test]
    fn same_pid_reopen_in_same_second_preserves_order_and_retention() {
        let root = crate::test_support::TempDir::new();
        let logs = root.join("logs");
        for _ in 0..2 {
            create_at(&logs, GENERATION, 100)
                .unwrap()
                .file
                .unlock()
                .unwrap();
        }
        let pid = std::process::id();
        let first = format!("{GENERATION}-100-{pid}.log");
        let second = format!("{GENERATION}-100-{pid}.1.log");
        assert!(logs.join(&first).is_file());
        assert!(logs.join(&second).is_file());
        assert!(!logs.join(format!("{GENERATION}-101-{pid}.log")).is_file());

        // Pruning the bare log while retaining .1.log must allocate .2.log above it.
        prune(&logs, 1, false);
        assert!(!logs.join(&first).exists());
        assert!(logs.join(&second).is_file());
        create_at(&logs, GENERATION, 100)
            .unwrap()
            .file
            .unlock()
            .unwrap();
        let third = format!("{GENERATION}-100-{pid}.2.log");
        assert!(!logs.join(&first).exists());
        assert!(logs.join(&third).is_file());
        assert_eq!(
            newest_log_name(&[second.as_str(), third.as_str()], Some(GENERATION)),
            Some(third.as_str())
        );

        // Across supervisors in the same second and next second, a same-second reopen
        // beats its own pre-exec log without beating a later supervisor in second 100
        // or any supervisor in second 101.
        let own_pre = format!("{GENERATION}-100-7.log");
        let own_reopen = format!("{GENERATION}-100-7.1.log");
        let later_same_sec = format!("{OTHER}-100-9.log");
        let next_sec_low_pid = format!("{OTHER}-101-1.log");
        let invalid_zero = format!("{GENERATION}-100-7.0.log");
        assert_eq!(newest_log_name(&[invalid_zero.as_str()], None), None);
        let same_sec_names = [
            own_pre.as_str(),
            own_reopen.as_str(),
            later_same_sec.as_str(),
            invalid_zero.as_str(),
        ];
        assert_eq!(
            newest_log_name(&same_sec_names, Some(GENERATION)),
            Some(own_reopen.as_str())
        );
        assert_eq!(
            newest_log_name(&same_sec_names, None),
            Some(later_same_sec.as_str())
        );
        let with_next_sec = [
            own_pre.as_str(),
            own_reopen.as_str(),
            next_sec_low_pid.as_str(),
        ];
        assert_eq!(
            newest_log_name(&with_next_sec, None),
            Some(next_sec_low_pid.as_str())
        );

        let prune_dir = root.join("prune-same-second");
        fs::create_dir_all(&prune_dir).unwrap();
        for name in [&own_pre, &own_reopen, &later_same_sec, &next_sec_low_pid] {
            File::create(prune_dir.join(name)).unwrap();
        }
        prune(&prune_dir, 3, false);
        assert!(!prune_dir.join(&own_pre).exists());
        assert!(prune_dir.join(&own_reopen).is_file());
        assert!(prune_dir.join(&later_same_sec).is_file());
        assert!(prune_dir.join(&next_sec_low_pid).is_file());
        prune(&prune_dir, 2, false);
        assert!(!prune_dir.join(&own_reopen).exists());
        assert!(prune_dir.join(&later_same_sec).is_file());
        assert!(prune_dir.join(&next_sec_low_pid).is_file());
        prune(&prune_dir, 1, false);
        assert!(!prune_dir.join(&later_same_sec).exists());
        assert!(prune_dir.join(&next_sec_low_pid).is_file());
    }
}
