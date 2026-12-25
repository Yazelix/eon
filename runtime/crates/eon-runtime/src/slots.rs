//! EON-C43 host policy, admission core, and private locked queue persistence.
#![cfg_attr(
    not(test),
    expect(dead_code, reason = "EON-C43 execution and CLI follow in .21.8-.21.9")
)]

use crate::{
    control::socket_identity_from,
    private_file::{self, Access, PrivateLock},
    supervisor::{prepare_runtime, validate_private_directory},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    ops::Bound,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod host;
#[cfg(test)]
mod sim;

// A host policy has eighteen values; bound parsing cost even for malformed input.
const MAX_POLICY_BYTES: u64 = 64 * 1024;
const STATE_VERSION: u32 = 1;
const MAX_STATE_BYTES: usize = 256 * 1024;
// Max JSON growth: Queued->Held (+33), Held->Unknown (+3); 40/4 stays monotonic.
const QUEUED_HEADROOM: usize = 40;
const MAX_RECLAIM_BATCH: usize = 32;
// Fixed internal bound (EON-C43): admission.lock is never held across waits or commands.
const ADMISSION_LOCK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SlotClass {
    Heavy,
    Nix,
    Priority,
}

/// Product-supplied defaults, also the resolved host policy. Runtime supplies no defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotPolicy {
    pub count: u16,
    pub default_class: SlotClass,
    pub nix_max_running: u16,
    pub priority_burst: u64,
    pub nice: u8,
    pub cargo_jobs: u16,
    pub test_threads: u16,
    pub wait_timeout_seconds: u64,
    pub poll_seconds: u64,
    pub status_interval_seconds: u64,
    pub wait_alert_seconds: u64,
    pub max_load_per_cpu: f64,
    pub min_available_memory_percent: f64,
    pub min_available_memory_mib: u64,
    pub max_memory_pressure_percent: f64,
    pub max_io_pressure_percent: f64,
    pub guard_clear_seconds: u64,
    pub quiet_max_seconds: u64,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Configuration {
    slots: Settings,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    count: Option<u16>,
    default_class: Option<SlotClass>,
    nix_max_running: Option<u16>,
    priority_burst: Option<u64>,
    nice: Option<u8>,
    cargo_jobs: Option<u16>,
    test_threads: Option<u16>,
    wait_timeout_seconds: Option<u64>,
    poll_seconds: Option<u64>,
    status_interval_seconds: Option<u64>,
    wait_alert_seconds: Option<u64>,
    max_load_per_cpu: Option<f64>,
    min_available_memory_percent: Option<f64>,
    min_available_memory_mib: Option<u64>,
    max_memory_pressure_percent: Option<f64>,
    max_io_pressure_percent: Option<f64>,
    guard_clear_seconds: Option<u64>,
    quiet: QuietSettings,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct QuietSettings {
    max_seconds: Option<u64>,
}

impl SlotPolicy {
    fn parse(
        source: &str,
        path: &Path,
        defaults: &Self,
        mem_total_mib: Option<u64>,
    ) -> Result<Self, String> {
        let invalid = |detail: String| format!("invalid slot policy {}: {detail}", path.display());
        let settings = toml::from_str::<Configuration>(source)
            .map_err(|error| invalid(error.to_string()))?
            .slots;
        let policy = Self {
            count: settings.count.unwrap_or(defaults.count),
            default_class: settings.default_class.unwrap_or(defaults.default_class),
            nix_max_running: settings.nix_max_running.unwrap_or(defaults.nix_max_running),
            priority_burst: settings.priority_burst.unwrap_or(defaults.priority_burst),
            nice: settings.nice.unwrap_or(defaults.nice),
            cargo_jobs: settings.cargo_jobs.unwrap_or(defaults.cargo_jobs),
            test_threads: settings.test_threads.unwrap_or(defaults.test_threads),
            wait_timeout_seconds: settings
                .wait_timeout_seconds
                .unwrap_or(defaults.wait_timeout_seconds),
            poll_seconds: settings.poll_seconds.unwrap_or(defaults.poll_seconds),
            status_interval_seconds: settings
                .status_interval_seconds
                .unwrap_or(defaults.status_interval_seconds),
            wait_alert_seconds: settings
                .wait_alert_seconds
                .unwrap_or(defaults.wait_alert_seconds),
            max_load_per_cpu: settings
                .max_load_per_cpu
                .unwrap_or(defaults.max_load_per_cpu),
            min_available_memory_percent: settings
                .min_available_memory_percent
                .unwrap_or(defaults.min_available_memory_percent),
            min_available_memory_mib: settings
                .min_available_memory_mib
                .unwrap_or(defaults.min_available_memory_mib),
            max_memory_pressure_percent: settings
                .max_memory_pressure_percent
                .unwrap_or(defaults.max_memory_pressure_percent),
            max_io_pressure_percent: settings
                .max_io_pressure_percent
                .unwrap_or(defaults.max_io_pressure_percent),
            guard_clear_seconds: settings
                .guard_clear_seconds
                .unwrap_or(defaults.guard_clear_seconds),
            quiet_max_seconds: settings
                .quiet
                .max_seconds
                .unwrap_or(defaults.quiet_max_seconds),
        };
        for (key, valid, range) in [
            ("count", policy.count > 0, "1..65535"),
            ("cargo_jobs", policy.cargo_jobs > 0, "1..65535"),
            ("test_threads", policy.test_threads > 0, "1..65535"),
            (
                "nix_max_running",
                policy.nix_max_running > 0 && policy.nix_max_running <= policy.count,
                "1..slots.count",
            ),
            ("nice", policy.nice <= 19, "0..19"),
            (
                "priority_burst",
                policy.priority_burst > 0,
                "a positive integer",
            ),
            (
                "poll_seconds",
                policy.poll_seconds > 0,
                "a positive integer",
            ),
            (
                "status_interval_seconds",
                policy.status_interval_seconds > 0,
                "a positive integer",
            ),
            (
                "quiet.max_seconds",
                policy.quiet_max_seconds > 0,
                "a positive integer",
            ),
            (
                "max_load_per_cpu",
                policy.max_load_per_cpu.is_finite() && policy.max_load_per_cpu > 0.0,
                "finite and positive",
            ),
        ] {
            if !valid {
                return Err(invalid(format!("slots.{key} must be {range}")));
            }
        }
        for (key, value) in [
            (
                "min_available_memory_percent",
                policy.min_available_memory_percent,
            ),
            (
                "max_memory_pressure_percent",
                policy.max_memory_pressure_percent,
            ),
            ("max_io_pressure_percent", policy.max_io_pressure_percent),
        ] {
            if !value.is_finite() || value <= 0.0 || value > 100.0 {
                return Err(invalid(format!(
                    "slots.{key} must be finite, greater than 0 and at most 100"
                )));
            }
        }
        let total = mem_total_mib.filter(|total| *total > 0).ok_or_else(|| {
            invalid("slots.min_available_memory_mib requires known positive host MemTotal".into())
        })?;
        if policy.min_available_memory_mib == 0 || policy.min_available_memory_mib > total {
            return Err(invalid(format!(
                "slots.min_available_memory_mib must be positive and at most host MemTotal ({total} MiB)"
            )));
        }
        Ok(policy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Clear,
    Held,
    Unknown,
}

struct Observations<'a> {
    /// Opaque caller-supplied timestamps; ordering uses registration sequence only.
    now: u64,
    /// Ok contains a validated policy; errors hold grants without losing tickets.
    policy: Result<&'a SlotPolicy, &'a str>,
    guard: Gate,
    quiet: Gate,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Phase {
    Queued,
    Held { granted_at: u64 },
    Unknown { granted_at: u64 },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct TicketMeta {
    project: String,
    slot: Option<u16>,
    boot_id: String,
    pid: u32,
    start: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Ticket {
    class: SlotClass,
    queued_at: u64,
    phase: Phase,
    meta: TicketMeta,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Queue {
    last_sequence: u64,
    #[serde(deserialize_with = "de_tickets")]
    tickets: BTreeMap<u64, Ticket>,
}

fn de_tickets<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<u64, Ticket>, D::Error> {
    use serde::de::{Error, MapAccess, Visitor};
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = BTreeMap<u64, Ticket>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("ticket map")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some(seq) = m.next_key::<u64>()? {
                if out.insert(seq, m.next_value()?).is_some() {
                    return Err(A::Error::custom(format!("duplicate ticket {seq}")));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(V)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Enqueue(SlotClass),
    Cancel(u64),
    TryGrant,
    WrapperLost(u64),
    /// The adapter has proved work ended and the slot lock is free.
    ProvenEnded(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum HoldReason {
    InvalidPolicy(String),
    GuardHeld,
    GuardUnknown,
    QuietHeld,
    QuietUnknown,
    Capacity,
    NixCapacity,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    UnsupportedClass(SlotClass),
    SequenceExhausted,
    MissingTicket(u64),
    AlreadyGranted(u64),
    NotGranted(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Effect {
    Enqueued(u64),
    Granted(u64),
    Cancelled(u64),
    Unknown(u64),
    Released(u64),
    Held(HoldReason),
    Refused(Refusal),
}

impl Queue {
    /// Changes only this value; `HostPaths` persists it before a caller acts on the effect.
    fn apply(&mut self, input: Input, observations: Observations<'_>) -> Effect {
        match input {
            Input::Enqueue(class) => {
                if class == SlotClass::Priority {
                    return Effect::Refused(Refusal::UnsupportedClass(class));
                }
                let Some(sequence) = self.last_sequence.checked_add(1) else {
                    return Effect::Refused(Refusal::SequenceExhausted);
                };
                self.last_sequence = sequence;
                self.tickets.insert(
                    sequence,
                    Ticket {
                        class,
                        queued_at: observations.now,
                        phase: Phase::Queued,
                        meta: TicketMeta::default(),
                    },
                );
                Effect::Enqueued(sequence)
            }
            Input::TryGrant => self.try_grant(observations),
            Input::Cancel(sequence) => match self.tickets.get(&sequence) {
                None => Effect::Refused(Refusal::MissingTicket(sequence)),
                Some(ticket) if ticket.phase != Phase::Queued => {
                    Effect::Refused(Refusal::AlreadyGranted(sequence))
                }
                Some(_) => {
                    self.tickets.remove(&sequence);
                    Effect::Cancelled(sequence)
                }
            },
            Input::WrapperLost(sequence) | Input::ProvenEnded(sequence) => {
                let Some(ticket) = self.tickets.get_mut(&sequence) else {
                    return Effect::Refused(Refusal::MissingTicket(sequence));
                };
                let (Phase::Held { granted_at } | Phase::Unknown { granted_at }) = ticket.phase
                else {
                    return Effect::Refused(Refusal::NotGranted(sequence));
                };
                if matches!(input, Input::WrapperLost(_)) {
                    ticket.phase = Phase::Unknown { granted_at };
                    Effect::Unknown(sequence)
                } else {
                    self.tickets.remove(&sequence);
                    Effect::Released(sequence)
                }
            }
        }
    }

    fn try_grant(&mut self, observations: Observations<'_>) -> Effect {
        let policy = match observations.policy {
            Ok(policy) => policy,
            Err(detail) => return Effect::Held(HoldReason::InvalidPolicy(detail.into())),
        };
        match observations.guard {
            Gate::Held => return Effect::Held(HoldReason::GuardHeld),
            Gate::Unknown => return Effect::Held(HoldReason::GuardUnknown),
            Gate::Clear => {}
        }
        match observations.quiet {
            Gate::Held => return Effect::Held(HoldReason::QuietHeld),
            Gate::Unknown => return Effect::Held(HoldReason::QuietUnknown),
            Gate::Clear => {}
        }
        let mut holders = 0;
        let mut nix = 0;
        for ticket in self
            .tickets
            .values()
            .filter(|ticket| ticket.phase != Phase::Queued)
        {
            holders += 1;
            nix += usize::from(ticket.class == SlotClass::Nix);
        }
        if holders >= usize::from(policy.count) {
            return Effect::Held(HoldReason::Capacity);
        }
        let next = self.tickets.iter().find_map(|(&sequence, ticket)| {
            let eligible = match ticket.class {
                SlotClass::Heavy => true,
                SlotClass::Nix => nix < usize::from(policy.nix_max_running),
                SlotClass::Priority => false,
            };
            (ticket.phase == Phase::Queued && eligible).then_some(sequence)
        });
        match next {
            Some(sequence) => {
                self.tickets.get_mut(&sequence).unwrap().phase = Phase::Held {
                    granted_at: observations.now,
                };
                Effect::Granted(sequence)
            }
            None => Effect::Held(
                if self
                    .tickets
                    .values()
                    .any(|ticket| ticket.phase == Phase::Queued)
                {
                    HoldReason::NixCapacity
                } else {
                    HoldReason::Empty
                },
            ),
        }
    }
}

pub(super) struct HostPaths {
    pub(super) configuration: PathBuf,
    pub(super) state: PathBuf,
}

impl HostPaths {
    pub(super) fn for_current_user() -> io::Result<Self> {
        Ok(Self::from_account_home(account_home()?))
    }

    fn from_account_home(home: PathBuf) -> Self {
        Self {
            configuration: home.join(".config/eon/slots.toml"),
            state: home.join(".local/state/eon/slots"),
        }
    }

    #[cfg(test)]
    fn in_test_home(home: PathBuf) -> Self {
        Self::from_account_home(home)
    }

    pub(super) fn read_policy(
        &self,
        defaults: &SlotPolicy,
        mem_total_mib: Option<u64>,
    ) -> Result<SlotPolicy, String> {
        let read = || -> io::Result<String> {
            let file = match File::open(&self.configuration) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
                Err(error) => return Err(error),
            };
            let mut source = String::new();
            file.take(MAX_POLICY_BYTES + 1)
                .read_to_string(&mut source)?;
            if source.len() as u64 > MAX_POLICY_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "slot policy exceeds 64 KiB",
                ));
            }
            Ok(source)
        };
        let source = read().map_err(|error| {
            format!(
                "cannot read slot policy {}: {error}",
                self.configuration.display()
            )
        })?;
        SlotPolicy::parse(&source, &self.configuration, defaults, mem_total_mib)
    }
}

fn account_home() -> io::Result<PathBuf> {
    validated_home(&crate::platform::account_home_bytes()?)
}

fn validated_home(bytes: &[u8]) -> io::Result<PathBuf> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let home = PathBuf::from(OsStr::from_bytes(bytes));
    if !home.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "OS account home must be absolute",
        ));
    }
    Ok(home)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PersistedState {
    version: u32,
    queue: Queue,
    /// Absent while the host is not known to be clear, and in state from before the guard.
    #[serde(skip_serializing_if = "Option::is_none")]
    clear: Option<host::ClearSpan>,
}

struct TicketHandle(u64, PrivateLock);
type Slots = BTreeMap<u16, bool>;
/// `private_file::publish_outcome`, or a failure that a test injects.
type Publish = fn(&Path, &[u8]) -> Result<Result<(), String>, String>;

enum Grant {
    Granted(u16, PrivateLock),
    /// A lease on disk whose directory sync failed. EON-C43 starts no command before its state is
    /// written, so the caller releases it.
    Unsynced(u16, PrivateLock, String),
    Held(HoldReason),
    Ahead(u64),
}

const NO_OBS: Observations<'static> = Observations {
    now: 0,
    policy: Err(""),
    guard: Gate::Clear,
    quiet: Gate::Clear,
};

impl HostPaths {
    fn lock_path(&self, kind: &str, id: impl std::fmt::Display) -> PathBuf {
        self.state.join(format!("{kind}-{id}.lock"))
    }

    /// The warning is a failed directory sync or initialized marker: the ticket is on disk and the
    /// caller holds it. Dropping the handle while this process lives blocks the queue.
    fn enqueue(
        &self,
        class: SlotClass,
        project: &str,
        now: u64,
        publish: Publish,
    ) -> Result<(TicketHandle, Option<String>), String> {
        if class == SlotClass::Priority {
            return Err("unsupported slot class priority".into());
        }
        let (adm, mut st, _) = self.lock_state(true)?;
        let boot = crate::platform::boot_id().map_err(|e| e.to_string())?;
        let (pid, prev) = (std::process::id(), st.queue.last_sequence);
        let start = crate::platform::process(pid)?.ok_or("missing pid")?.start;
        let obs = Observations { now, ..NO_OBS };
        let Effect::Enqueued(seq) = st.queue.apply(Input::Enqueue(class), obs) else {
            return Err("cannot enqueue ticket".into());
        };
        let m = &mut st.queue.tickets.get_mut(&seq).unwrap().meta;
        (m.project, m.boot_id, m.pid, m.start) = (project.into(), boot.clone(), pid, start);
        let bytes = match encode_state(&st, true) {
            Ok(b) => b,
            Err(_) => {
                let ticket = st.queue.tickets.remove(&seq).unwrap();
                st.queue.last_sequence = prev;
                self.reclaim_dead(&mut st, &boot, None, &mut false, |_| {})?;
                (st.queue.last_sequence, _) = (seq, st.queue.tickets.insert(seq, ticket));
                encode_state(&st, true)?
            }
        };
        let path = self.lock_path("ticket", seq);
        let held = private_file::create_io(&path)
            .and_then(|f| PrivateLock::hold(f, false, Instant::now()));
        let lock = check_lock(&path, held)?.ok_or("ticket busy")?;
        let publication = publish(&self.state.join("queue.json"), &bytes);
        if publication.is_err() {
            let _ = remove_locked(&path, &lock);
        }
        let marked =
            publication?.and_then(|()| mark_initialized(&self.state.join("admission.lock"), &adm));
        Ok((TicketHandle(seq, lock), marked.err()))
    }

    /// `sample` reads the host under the admission lock and replaces `obs.guard`; its caller keeps
    /// the facts or the error to show. Waits happen between attempts, without the lock.
    fn try_grant(
        &self,
        t: &TicketHandle,
        obs: Observations<'_>,
        sample: impl FnOnce() -> Result<host::Sample, String>,
        on: impl FnMut(usize),
        publish: Publish,
    ) -> Result<Grant, String> {
        let (_adm, mut st, slots) = self.lock_state(false)?;
        revalidate_lock(&self.lock_path("ticket", t.0), &t.1)?;
        if st.queue.tickets.get(&t.0).map(|r| r.phase) != Some(Phase::Queued) {
            return Err("ticket is not queued".into());
        }
        let boot = crate::platform::boot_id().map_err(|e| e.to_string())?;
        let (mut used, mut lost) = (BTreeSet::new(), Vec::new());
        for (&seq, rec) in &st.queue.tickets {
            if let Some(slot) = rec.meta.slot {
                used.insert(slot);
                if !*slots.get(&slot).ok_or("missing slot lock")?
                    && matches!(rec.phase, Phase::Held { .. })
                {
                    lost.push(seq);
                }
            }
        }
        if slots.iter().any(|(s, &held)| held && !used.contains(s)) {
            return Err("unaccounted held slot lock".into());
        }
        let mut dirty = !lost.is_empty();
        for s in lost {
            st.queue.apply(Input::WrapperLost(s), NO_OBS);
        }
        self.reclaim_dead(&mut st, &boot, Some(t.0), &mut dirty, on)?;
        let (path, mut guard) = (self.state.join("queue.json"), Gate::Unknown);
        if let Ok(policy) = obs.policy {
            if st.clear.is_some() {
                // A load drops the span of a file that ends in a newline, so an attempt lost before
                // its publication ends the span, for one byte per poll. EON-C43's atomic writes hold:
                // the byte is there or not, the JSON is the same, new content comes by rename.
                let file = lock_file(&path, Access::Write, Instant::now())?.ok_or("queue busy")?;
                let end = file.metadata().map_err(|e| err(&path, e))?.len();
                file.write_all_at(b"\n", end).map_err(|e| err(&path, e))?;
            }
            let last = st.clear.take();
            (guard, st.clear) = host::judge(sample().ok().as_ref(), policy, &boot, last.as_ref());
            dirty |= last.is_some() || st.clear.is_some();
        }
        let obs = Observations { guard, ..obs };
        let (cap, mut next) = (obs.policy.map(|p| p.count), st.queue.clone());
        let grant = match next.apply(Input::TryGrant, obs) {
            Effect::Granted(seq) if seq == t.0 => {
                let cap = cap.map_err(str::to_owned)?;
                let slot = (0..cap).find(|s| !used.contains(s)).ok_or("no free slot")?;
                let sp = self.lock_path("slot", slot);
                let lock = lock_file(&sp, Access::Create, Instant::now())?.ok_or("slot busy")?;
                st.queue = next;
                st.queue.tickets.get_mut(&seq).unwrap().meta.slot = Some(slot);
                dirty = true;
                Grant::Granted(slot, lock)
            }
            Effect::Granted(head) => Grant::Ahead(head),
            Effect::Held(reason) => Grant::Held(reason),
            _ => return Err("unexpected grant effect".into()),
        };
        if dirty && let Err(e) = publish(&path, &encode_state(&st, false)?)? {
            return match grant {
                Grant::Granted(slot, lock) => Ok(Grant::Unsynced(slot, lock, e)),
                _ => Err(e),
            };
        }
        Ok(grant)
    }

    fn reclaim_dead(
        &self,
        st: &mut PersistedState,
        boot: &str,
        skip: Option<u64>,
        dirty: &mut bool,
        mut on: impl FnMut(usize),
    ) -> Result<(), String> {
        let (mut dead, mut cursor) = (Vec::new(), 0);
        loop {
            let range = (Bound::Excluded(cursor), Bound::Unbounded);
            for (&seq, rec) in st.queue.tickets.range(range) {
                cursor = seq;
                if rec.meta.slot.is_none()
                    && skip != Some(seq)
                    && let Some(lock) =
                        lock_file(&self.lock_path("ticket", seq), Access::Read, Instant::now())?
                {
                    if rec.meta.boot_id.eq_ignore_ascii_case(boot)
                        && crate::platform::process(rec.meta.pid)?
                            .is_some_and(|p| !p.ended && p.start == rec.meta.start)
                    {
                        return Err("queued ticket lock free while waiter is live".into());
                    }
                    dead.push((seq, lock));
                    if dead.len() == MAX_RECLAIM_BATCH {
                        break;
                    }
                }
            }
            let full = dead.len() == MAX_RECLAIM_BATCH;
            if !dead.is_empty() {
                on(dead.len());
                for (s, _) in &dead {
                    st.queue.apply(Input::Cancel(*s), NO_OBS);
                }
                self.publish_state(st)?;
                for (seq, lock) in dead.drain(..) {
                    remove_locked(&self.lock_path("ticket", seq), &lock)?;
                }
                *dirty = false;
            }
            if !full {
                return Ok(());
            }
        }
    }

    fn cancel(&self, ticket: &mut Option<TicketHandle>) -> Result<(), String> {
        self.finish(ticket, None, private_file::publish_outcome, || {})
    }

    fn release(
        &self,
        ticket: &mut Option<TicketHandle>,
        slot: &mut Option<(u16, PrivateLock)>,
    ) -> Result<(), String> {
        self.finish(ticket, Some(slot), private_file::publish_outcome, || {})
    }

    fn finish(
        &self,
        ticket: &mut Option<TicketHandle>,
        slot: Option<&mut Option<(u16, PrivateLock)>>,
        publish: Publish,
        before_unlock: impl FnOnce(),
    ) -> Result<(), String> {
        let t = ticket.as_ref().ok_or("missing ticket handle")?;
        let s = slot
            .as_ref()
            .map(|o| o.as_ref().ok_or("missing slot handle"))
            .transpose()?;
        let (adm, mut st, _) = self.lock_state(false)?;
        revalidate_lock(&self.lock_path("ticket", t.0), &t.1)?;
        if let Some((num, slock)) = s {
            revalidate_lock(&self.lock_path("slot", *num), slock)?;
            if st.queue.tickets.get(&t.0).and_then(|r| r.meta.slot) != Some(*num) {
                return Err("ticket does not hold recorded slot".into());
            }
        }
        let op = [Input::Cancel, Input::ProvenEnded][usize::from(s.is_some())];
        match st.queue.apply(op(t.0), NO_OBS) {
            Effect::Cancelled(_) | Effect::Released(_) => {
                let synced = publish(&self.state.join("queue.json"), &encode_state(&st, false)?)?;
                let TicketHandle(seq, tlock) = ticket.take().unwrap();
                let rm = remove_locked(&self.lock_path("ticket", seq), &tlock);
                drop(tlock);
                if let Some(s) = slot {
                    s.take();
                }
                before_unlock();
                drop(adm);
                synced.and(rm)
            }
            other => Err(format!("slot transition refused: {other:?}")),
        }
    }

    fn lock_state(&self, create: bool) -> Result<(PrivateLock, PersistedState, Slots), String> {
        let adm = self.acquire_admission(create, || {})?;
        let (st, slots) = self.load_state(!create, true)?;
        if st.queue.last_sequence > 0 {
            mark_initialized(&self.state.join("admission.lock"), &adm)?;
        }
        Ok((adm, st, slots))
    }

    fn acquire_admission(
        &self,
        create: bool,
        before_scan: impl FnOnce(),
    ) -> Result<PrivateLock, String> {
        let s = &self.state;
        [validate_private_directory, prepare_runtime][usize::from(create)](s)?;
        let path = s.join("admission.lock");
        let until = Instant::now() + ADMISSION_LOCK_TIMEOUT;
        let open = || lock_file(&path, Access::Write, until);
        let adm = if create && private_file::object(&path)?.is_none() {
            before_scan();
            let mut has_state = false;
            for e in fs::read_dir(s).map_err(|e| err(s, e))? {
                let n = e.map_err(|e| err(s, e))?.file_name();
                let f = n.to_string_lossy();
                if matches!(f.as_ref(), "queue.json" | ".queue.json.tmp")
                    || f.starts_with("slot-")
                    || f.starts_with("ticket-")
                {
                    has_state = true;
                    break;
                }
            }
            if has_state {
                match PrivateLock::acquire(&path, Access::Write, false, until) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        return Err(err(&path, "missing admission lock for initialized state"));
                    }
                    res => check_lock(&path, res)?,
                }
            } else {
                match private_file::create_io(&path) {
                    Ok(f) => check_lock(&path, PrivateLock::hold(f, false, until))?,
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => open()?,
                    Err(e) => return Err(err(&path, e)),
                }
            }
        } else {
            open()?
        };
        adm.ok_or_else(|| "admission lock busy".into())
    }

    fn load_state(&self, required: bool, reclaim: bool) -> Result<(PersistedState, Slots), String> {
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let s = &self.state;
        let empty = PersistedState {
            version: STATE_VERSION,
            queue: Queue::default(),
            clear: None,
        };
        let (st, missing) = match private_file::read(&s.join("queue.json"), MAX_STATE_BYTES)? {
            None if required => return Err("slot queue state missing".into()),
            None if private_file::object(s)?.is_none() => return Ok((empty, Slots::new())),
            None => (empty, true),
            Some((bytes, _)) => {
                let bad = |e| format!("invalid slot state: {e}");
                let hdr: Version = serde_json::from_slice(&bytes).map_err(bad)?;
                if hdr.version != STATE_VERSION {
                    return Err(format!("unsupported slot state version {}", hdr.version));
                }
                let mut st: PersistedState = serde_json::from_slice(&bytes).map_err(bad)?;
                // The mark of `try_grant`: that attempt never wrote what it saw of the host.
                st.clear = st.clear.filter(|_| !bytes.ends_with(b"\n"));
                let mut used = BTreeSet::new();
                if st.queue.last_sequence == 0
                    || !st.queue.tickets.iter().all(|(&seq, t)| {
                        seq > 0
                            && seq <= st.queue.last_sequence
                            && t.class != SlotClass::Priority
                            && libc::pid_t::try_from(t.meta.pid).is_ok_and(|p| p > 0)
                            && crate::platform::valid_boot_id(&t.meta.boot_id)
                            && (t.phase == Phase::Queued) == t.meta.slot.is_none()
                            && t.meta.slot.is_none_or(|n| used.insert(n))
                    })
                {
                    return Err("inconsistent state".into());
                }
                (st, false)
            }
        };
        let adm_init = missing
            && private_file::read(&s.join("admission.lock"), 1)?
                .is_some_and(|(b, _)| !b.is_empty());
        if adm_init {
            return Err("lock files present without slot state".into());
        }
        for &seq in st.queue.tickets.keys() {
            let path = self.lock_path("ticket", seq);
            private_file::read(&path, 0)?.ok_or_else(|| err(&path, "missing ticket lock"))?;
        }
        let max = st.queue.last_sequence.saturating_add(1);
        let (mut slots, mut orphans) = (Slots::new(), BTreeSet::new());
        for entry in fs::read_dir(s).map_err(|e| err(s, e))? {
            let path = entry.map_err(|e| err(s, e))?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let id = |p: &str| {
                let n: u64 = name.strip_prefix(p)?.strip_suffix(".lock")?.parse().ok()?;
                (format!("{p}{n}.lock") == name).then_some(n)
            };
            if name.starts_with("ticket-") {
                let seq = id("ticket-")
                    .filter(|&n| n > 0)
                    .ok_or_else(|| err(&path, "invalid"))?;
                if st.queue.tickets.contains_key(&seq) {
                    continue;
                }
                if seq > max || orphans.len() >= MAX_RECLAIM_BATCH * 2 {
                    return Err(err(&path, "unaccounted or non-empty ticket lock"));
                }
                orphan_lock(&path)?;
                orphans.insert(seq);
            } else if name.starts_with("slot-") {
                let slot = id("slot-")
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|_| slots.len() < 4096)
                    .ok_or_else(|| err(&path, "invalid"))?;
                let held = lock_file(&path, Access::Read, Instant::now())?.is_none();
                slots.insert(slot, held);
            }
        }
        if missing && !slots.is_empty() {
            return Err("lock files present without slot state".into());
        }
        for seq in orphans.into_iter().filter(|_| reclaim) {
            let path = self.lock_path("ticket", seq);
            remove_locked(&path, &orphan_lock(&path)?)?;
        }
        Ok((st, slots))
    }

    fn publish_state(&self, st: &PersistedState) -> Result<(), String> {
        private_file::publish(&self.state.join("queue.json"), &encode_state(st, false)?)
    }
}

fn encode_state(st: &PersistedState, reserve: bool) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(st).map_err(|e| format!("slot state: {e}"))?;
    // Every file leaves room for the one byte that `try_grant` appends.
    let mut need = bytes.len() + [1, host::CLEAR_SPAN_HEADROOM][usize::from(reserve)];
    for t in st.queue.tickets.values().filter(|_| reserve) {
        need = need.saturating_add(match t.phase {
            Phase::Queued => QUEUED_HEADROOM,
            Phase::Held { .. } => 4,
            Phase::Unknown { .. } => 0,
        });
    }
    let ok = (need <= MAX_STATE_BYTES).then_some(bytes);
    ok.ok_or_else(|| "slot state exceeds limit".into())
}

fn err(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn check_lock(path: &Path, res: io::Result<PrivateLock>) -> Result<Option<PrivateLock>, String> {
    match res {
        Ok(lock) => revalidate_lock(path, &lock).map(|()| Some(lock)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(err(path, e)),
    }
}

fn lock_file(path: &Path, access: Access, until: Instant) -> Result<Option<PrivateLock>, String> {
    check_lock(path, PrivateLock::acquire(path, access, false, until))
}

fn revalidate_lock(path: &Path, lock: &PrivateLock) -> Result<(), String> {
    let meta = lock.metadata().map_err(|e| err(path, e))?;
    if !private_file::owned(&meta, private_file::Kind::File) {
        return Err(err(path, "must be owned mode-0600"));
    }
    private_file::revalidate(path, Some(socket_identity_from(&meta)))
}

fn remove_locked(path: &Path, lock: &PrivateLock) -> Result<(), String> {
    revalidate_lock(path, lock)?;
    fs::remove_file(path).map_err(|e| err(path, e))
}

fn mark_initialized(path: &Path, adm: &PrivateLock) -> Result<(), String> {
    use std::io::Write;
    if adm.metadata().map_err(|e| err(path, e))?.len() == 0 {
        revalidate_lock(path, adm)?;
        (&**adm)
            .write_all(b"1")
            .and_then(|()| adm.sync_all())
            .map_err(|e| err(path, e))?;
    }
    Ok(())
}

fn orphan_lock(path: &Path) -> Result<PrivateLock, String> {
    let lock = lock_file(path, Access::Read, Instant::now())?
        .ok_or_else(|| err(path, "unaccounted held ticket lock"))?;
    if lock.metadata().map_err(|e| err(path, e))?.len() != 0 {
        return Err(err(path, "unaccounted or non-empty ticket lock"));
    }
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::{
        host::{Sample, tests::calm},
        *,
    };
    use crate::test_support::TempDir;
    use std::{fs, os::unix::ffi::OsStrExt};

    fn parse(source: &str) -> Result<SlotPolicy, String> {
        SlotPolicy::parse(
            source,
            Path::new("fixture/slots.toml"),
            &crate::fixtures::inputs().slot_policy,
            Some(65536),
        )
    }

    #[test]
    fn partial_and_complete_policy_resolve_supplied_defaults() {
        let defaults = crate::fixtures::inputs().slot_policy;
        assert_eq!(parse("").unwrap(), defaults);
        let mut expected = defaults.clone();
        expected.count = 3;
        assert_eq!(parse("[slots]\ncount = 3").unwrap(), expected);
        let source = "[slots]
count = 4
default_class = 'priority'
nix_max_running = 3
priority_burst = 2
nice = 10
cargo_jobs = 8
test_threads = 3
wait_timeout_seconds = 100
poll_seconds = 2
status_interval_seconds = 30
wait_alert_seconds = 900
max_load_per_cpu = 0.5
min_available_memory_percent = 25.5
min_available_memory_mib = 8192
max_memory_pressure_percent = 5
max_io_pressure_percent = 30
guard_clear_seconds = 10
[slots.quiet]
max_seconds = 1000";
        assert_eq!(
            parse(source).unwrap(),
            SlotPolicy {
                count: 4,
                default_class: SlotClass::Priority,
                nix_max_running: 3,
                priority_burst: 2,
                nice: 10,
                cargo_jobs: 8,
                test_threads: 3,
                wait_timeout_seconds: 100,
                poll_seconds: 2,
                status_interval_seconds: 30,
                wait_alert_seconds: 900,
                max_load_per_cpu: 0.5,
                min_available_memory_percent: 25.5,
                min_available_memory_mib: 8192,
                max_memory_pressure_percent: 5.0,
                max_io_pressure_percent: 30.0,
                guard_clear_seconds: 10,
                quiet_max_seconds: 1000,
            }
        );
        assert_eq!(
            parse("[slots]\ndefault_class = 'nix'")
                .unwrap()
                .default_class,
            SlotClass::Nix
        );
    }

    #[test]
    fn policy_rejects_malformed_unknown_and_wrongly_typed_values() {
        for source in [
            "[slots",
            "other = 1",
            "[slots]\ncout = 1",
            "[slots.quiet]\nother = 1",
            "[slots]\ncount = 1\ncount = 2",
            "[slots]\ncount = true",
            "[slots]\ncount = 1.5",
            "[slots]\nquiet = 1",
            "[slots]\ndefault_class = 'other'",
            "[slots]\ndefault_class = 'Heavy'",
        ] {
            let error = parse(source).unwrap_err();
            assert!(error.contains("fixture/slots.toml"), "{error}");
        }
    }

    #[test]
    fn policy_checks_every_numeric_range_and_boundary() {
        for key in ["count", "cargo_jobs", "test_threads"] {
            for value in ["0", "-1", "65536", "18446744073709551616"] {
                assert!(
                    parse(&format!("[slots]\n{key} = {value}")).is_err(),
                    "{key}={value}"
                );
            }
            for value in ["1", "65535"] {
                parse(&format!("[slots]\n{key} = {value}")).unwrap();
            }
        }
        for (key, invalid, valid) in [
            ("nix_max_running", &["0", "-1", "3"][..], &["1", "2"][..]),
            ("nice", &["-1", "20", "256"], &["0", "19"]),
            (
                "priority_burst",
                &["-1", "0"],
                &["1", "9223372036854775807"],
            ),
            ("poll_seconds", &["-1", "0"], &["1", "9223372036854775807"]),
            (
                "status_interval_seconds",
                &["-1", "0"],
                &["1", "9223372036854775807"],
            ),
            (
                "quiet.max_seconds",
                &["-1", "0"],
                &["1", "9223372036854775807"],
            ),
            (
                "wait_timeout_seconds",
                &["-1"],
                &["0", "9223372036854775807"],
            ),
            ("wait_alert_seconds", &["-1"], &["0", "9223372036854775807"]),
            (
                "guard_clear_seconds",
                &["-1"],
                &["0", "9223372036854775807"],
            ),
            (
                "min_available_memory_mib",
                &["-1", "0", "65537"],
                &["1", "65536"],
            ),
            (
                "max_load_per_cpu",
                &["0", "-0.1", "nan", "inf", "-inf"],
                &["0.1", "1e308"],
            ),
        ] {
            for value in invalid {
                let error = parse(&format!("[slots]\n{key} = {value}")).unwrap_err();
                assert!(error.contains("slots.toml"), "{key}={value}: {error}");
            }
            for value in valid {
                parse(&format!("[slots]\n{key} = {value}"))
                    .unwrap_or_else(|error| panic!("{key}={value}: {error}"));
            }
        }
        for key in [
            "min_available_memory_percent",
            "max_memory_pressure_percent",
            "max_io_pressure_percent",
        ] {
            for value in ["0", "-0.1", "100.1", "nan", "inf", "-inf"] {
                assert!(
                    parse(&format!("[slots]\n{key} = {value}")).is_err(),
                    "{key}={value}"
                );
            }
            for value in ["0.1", "100"] {
                parse(&format!("[slots]\n{key} = {value}")).unwrap();
            }
        }
    }

    #[test]
    fn memory_floor_requires_a_known_sufficient_host_total() {
        let defaults = crate::fixtures::inputs().slot_policy;
        for total in [None, Some(0), Some(4095)] {
            assert!(SlotPolicy::parse("", Path::new("slots.toml"), &defaults, total).is_err());
        }
        SlotPolicy::parse("", Path::new("slots.toml"), &defaults, Some(4096)).unwrap();
    }

    #[test]
    fn injected_home_reads_only_its_bounded_policy_without_creating_state() {
        let root = TempDir::new();
        let byte_paths =
            HostPaths::in_test_home(root.join(std::ffi::OsStr::from_bytes(b"home-\xff")));
        let defaults = crate::fixtures::inputs().slot_policy;
        assert_eq!(
            byte_paths.configuration,
            root.join(std::ffi::OsStr::from_bytes(
                b"home-\xff/.config/eon/slots.toml"
            ))
        );
        assert_eq!(
            byte_paths.state,
            root.join(std::ffi::OsStr::from_bytes(
                b"home-\xff/.local/state/eon/slots"
            ))
        );
        // APFS rejects non-UTF-8 filenames; only the path assertions need those bytes.
        let paths = HostPaths::in_test_home(root.join("home"));
        assert_eq!(paths.read_policy(&defaults, Some(65536)).unwrap(), defaults);
        assert!(!paths.configuration.parent().unwrap().exists());
        fs::create_dir_all(paths.configuration.parent().unwrap()).unwrap();
        fs::write(&paths.configuration, "[slots]\ncount = 3").unwrap();
        assert_eq!(paths.read_policy(&defaults, Some(65536)).unwrap().count, 3);
        for source in [vec![0xff], vec![b' '; (MAX_POLICY_BYTES + 1) as usize]] {
            fs::write(&paths.configuration, source).unwrap();
            assert!(
                paths
                    .read_policy(&defaults, Some(65536))
                    .unwrap_err()
                    .contains("slots.toml")
            );
        }
        fs::remove_file(&paths.configuration).unwrap();
        fs::create_dir(&paths.configuration).unwrap();
        assert!(paths.read_policy(&defaults, Some(65536)).is_err());
        assert!(!paths.state.exists());
    }

    #[test]
    fn account_home_validation_preserves_bytes_and_refuses_missing_or_relative_home() {
        for bytes in [b"".as_slice(), b"relative", b"~/home"] {
            assert_eq!(
                validated_home(bytes).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        assert_eq!(
            validated_home(b"/home/\xff")
                .unwrap()
                .as_os_str()
                .as_bytes(),
            b"/home/\xff"
        );
        #[cfg(not(target_os = "linux"))]
        assert!(
            matches!(HostPaths::for_current_user(), Err(error) if error.kind() == io::ErrorKind::Unsupported)
        );
    }

    #[cfg(target_os = "linux")]
    fn isolated_account() -> bool {
        // This gate reads only OS identity/mount fixtures, never host policy/state.
        account_home().is_ok_and(|home| home == Path::new("/tmp/eon-slot-account"))
            && fs::read_to_string("/etc/passwd").is_ok_and(|text| {
                text.contains(":Eon isolated test account:/tmp/eon-slot-account:")
            })
            && fs::read_to_string("/etc/nsswitch.conf")
                .is_ok_and(|text| text == "passwd: files\ngroup: files\n")
            && fs::read_to_string("/proc/self/mountinfo")
                .is_ok_and(|text| text.lines().any(|line| line.contains(" /etc/passwd ")))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn canonical_home_ignores_session_and_test_root_overrides() {
        if !isolated_account() {
            eprintln!(
                "SKIP canonical slot policy access: requires eon-test's private OS account and mounts (not direct Cargo or package-build harnesses)"
            );
            return;
        }
        let root = TempDir::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "slots::tests::canonical_child",
                "--nocapture",
                "--",
                "--slot-root",
            ])
            .arg(&root)
            .env("EON_SLOT_CHECK_CANONICAL_CHILD", "1")
            .env("HOME", &root)
            .env("USER", "another-account")
            .env("LOGNAME", "another-account")
            .env("XDG_CONFIG_HOME", &root)
            .env("XDG_STATE_HOME", &root)
            .env("XDG_RUNTIME_DIR", &root)
            .env("EON_CONFIG_HOME", &root)
            .env("EON_RUNTIME_DIR", &root)
            .env("EON_WINDOW_RUNTIME_DIR", &root)
            .env("EON_SLOT_TEST_ROOT", &root)
            .env("EON_SLOTS_TEST_ROOT", &root)
            .current_dir(&root)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("canonical slot policy checked"),
            "{output:?}"
        );
        assert!(fs::read_dir(&root).unwrap().next().is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn canonical_child() {
        if std::env::var_os("EON_SLOT_CHECK_CANONICAL_CHILD").is_none() {
            return;
        }
        assert!(
            isolated_account(),
            "canonical policy access needs isolated OS account mounts"
        );
        let paths = HostPaths::for_current_user().unwrap();
        assert_eq!(
            paths.configuration,
            Path::new("/tmp/eon-slot-account/.config/eon/slots.toml")
        );
        assert_eq!(
            paths.state,
            Path::new("/tmp/eon-slot-account/.local/state/eon/slots")
        );
        let defaults = crate::fixtures::inputs().slot_policy;
        assert_eq!(paths.read_policy(&defaults, Some(65536)).unwrap(), defaults);
        assert!(!paths.configuration.exists());
        assert!(!paths.state.exists());
        println!("canonical slot policy checked");
    }

    type R<T> = Result<T, String>;

    fn chmod(path: &Path, m: u32) {
        fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
    }

    fn load(p: &HostPaths, req: bool) -> R<PersistedState> {
        p.load_state(req, false).map(|(s, _)| s)
    }

    fn phase(p: &HostPaths, seq: u64) -> Phase {
        load(p, true).unwrap().queue.tickets[&seq].phase
    }

    /// A publication whose directory sync fails after the rename.
    fn unsynced(path: &Path, bytes: &[u8]) -> R<R<()>> {
        private_file::publish_outcome_with(path, bytes, |stage| {
            if stage == private_file::Stage::DirectorySync {
                Err(private_file::PublishError::Failed("sync".into()))
            } else {
                Ok(())
            }
        })
    }

    fn g_with(
        p: &HostPaths,
        t: &TicketHandle,
        (now, cap): (u64, u16),
        f: impl FnMut(usize),
        publish: Publish,
    ) -> R<Grant> {
        let mut pol = crate::fixtures::inputs().slot_policy;
        (pol.count, pol.guard_clear_seconds) = (cap, 0);
        let obs = Observations {
            now,
            policy: Ok(&pol),
            ..NO_OBS
        };
        p.try_grant(t, obs, || Ok(calm(1)), f, publish)
    }

    /// One attempt of a waiter under the default policy with one slot.
    fn guarded_by(
        p: &HostPaths,
        t: &TicketHandle,
        sample: impl FnOnce() -> R<Sample>,
        publish: Publish,
    ) -> R<Grant> {
        let mut pol = crate::fixtures::inputs().slot_policy;
        pol.count = 1;
        let obs = Observations {
            now: u64::MAX,
            policy: Ok(&pol),
            ..NO_OBS
        };
        p.try_grant(t, obs, sample, |_| {}, publish)
    }

    fn guarded(p: &HostPaths, t: &TicketHandle, sample: R<Sample>) -> R<Grant> {
        let sample = || {
            assert!(locked(&p.state.join("admission.lock")));
            sample
        };
        guarded_by(p, t, sample, private_file::publish_outcome)
    }

    fn held(p: &HostPaths, t: &TicketHandle, sample: R<Sample>) -> Option<HoldReason> {
        match guarded(p, t, sample) {
            Ok(Grant::Held(reason)) => Some(reason),
            _ => None,
        }
    }

    fn g_on(p: &HostPaths, t: &TicketHandle, now: u64, cap: u16, f: impl FnMut(usize)) -> R<Grant> {
        g_with(p, t, (now, cap), f, private_file::publish_outcome)
    }

    fn g(p: &HostPaths, t: &TicketHandle, now: u64, cap: u16) -> R<Grant> {
        g_on(p, t, now, cap, |_| {})
    }

    fn seed_dead(p: &HostPaths, st: &mut PersistedState, n: usize, project: &str) {
        for _ in 0..n {
            st.queue.apply(Input::Enqueue(SlotClass::Heavy), NO_OBS);
            let seq = st.queue.last_sequence;
            let m = &mut st.queue.tickets.get_mut(&seq).unwrap().meta;
            (m.project, m.boot_id, m.pid, m.start) = (project.into(), PRIOR_BOOT.into(), 1, 1);
            private_file::create_io(&p.lock_path("ticket", seq)).unwrap();
        }
    }

    fn try_enq(p: &HostPaths, name: &str, now: u64) -> R<TicketHandle> {
        let publish = private_file::publish_outcome;
        let (ticket, warning) = p.enqueue(SlotClass::Heavy, name, now, publish)?;
        assert_eq!(warning, None);
        Ok(ticket)
    }

    fn enq(p: &HostPaths, name: &str, now: u64) -> TicketHandle {
        try_enq(p, name, now).ok().unwrap()
    }

    fn grant(p: &HostPaths, t: &TicketHandle, now: u64, cap: u16) -> (u16, PrivateLock) {
        let Ok(Grant::Granted(s, l)) = g(p, t, now, cap) else {
            panic!("expected grant")
        };
        (s, l)
    }

    fn can(p: &HostPaths, t: TicketHandle) -> R<()> {
        p.cancel(&mut Some(t))
    }

    fn rel(p: &HostPaths, t: TicketHandle, s: u16, l: PrivateLock) -> R<()> {
        p.release(&mut Some(t), &mut Some((s, l)))
    }

    fn take(p: &HostPaths, t: TicketHandle, now: u64) {
        let (s, l) = grant(p, &t, now, 1);
        rel(p, t, s, l).unwrap();
    }

    fn cap_held(p: &HostPaths, t: &TicketHandle, now: u64) -> bool {
        matches!(g(p, t, now, 1), Ok(Grant::Held(HoldReason::Capacity)))
    }

    fn locked(p: &Path) -> bool {
        lock_file(p, Access::Read, Instant::now())
            .unwrap()
            .is_none()
    }

    const PRIOR_BOOT: &str = "00000000-0000-0000-0000-000000000001";

    #[test]
    fn persisted_fifo_private_modes_and_dead_waiter_fencing() {
        use std::os::unix::fs::MetadataExt;
        let root = TempDir::new();
        let p1 = HostPaths::in_test_home(root.join("home"));
        let p2 = HostPaths::in_test_home(root.join("home"));
        let mode = |p: &Path| fs::symlink_metadata(p).unwrap().mode() & 0o7777;
        let patch = |seq, f: fn(&mut TicketMeta)| {
            let mut st = load(&p1, true).unwrap();
            f(&mut st.queue.tickets.get_mut(&seq).unwrap().meta);
            p1.publish_state(&st).unwrap();
        };
        assert!(load(&p1, false).unwrap().queue.tickets.is_empty() && !p1.state.exists());
        let publish = private_file::publish_outcome;
        let priority = p1.enqueue(SlotClass::Priority, "p", 1, publish);
        assert!(priority.is_err() && !p1.state.exists());
        let (t1, t2) = (enq(&p1, "alpha", 10), enq(&p2, "beta", 20));
        let t3 = enq(&p1, "gamma", 30);
        assert_eq!((t1.0, t2.0, t3.0, mode(&p1.state)), (1, 2, 3, 0o700));
        for f in ["admission.lock", "queue.json", "ticket-1.lock"] {
            assert_eq!(mode(&p1.state.join(f)), 0o600);
        }
        let st = load(&p2, true).unwrap();
        let m1 = &st.queue.tickets[&1].meta;
        assert_eq!((st.version, m1.project.as_str()), (STATE_VERSION, "alpha"));
        assert_eq!(m1.boot_id, crate::platform::boot_id().unwrap());
        assert!(matches!(g(&p2, &t2, 40, 1), Ok(Grant::Ahead(1))));
        let (s1, l1) = grant(&p1, &t1, 41, 1);
        let (sp, adm) = (p1.lock_path("slot", 0), p1.state.join("admission.lock"));
        let m0 = private_file::object(&sp).unwrap();
        assert!(!locked(&adm) && cap_held(&p2, &t2, 42));
        can(&p1, t3).unwrap();
        let t4 = enq(&p1, "delta", 43);
        rel(&p1, t1, s1, l1).unwrap();
        assert!(t4.0 == 4 && matches!(g(&p1, &t4, 44, 1), Ok(Grant::Ahead(2))));
        let (s2, l2) = grant(&p2, &t2, 45, 1);
        assert_eq!((s2, private_file::object(&sp).unwrap()), (0, m0));
        rel(&p2, t2, s2, l2).unwrap();
        let t5 = enq(&p1, "eps", 46);
        drop(t4);
        assert!(g(&p1, &t5, 47, 1).err().unwrap().contains("live"));
        patch(4, |m| m.start ^= 1);
        take(&p1, t5, 48);
        assert!(!p1.lock_path("ticket", 4).exists());
        let (t6, t7) = (enq(&p1, "old-boot", 49), enq(&p1, "new-boot", 50));
        drop(t6);
        patch(6, |m| m.boot_id = PRIOR_BOOT.into());
        drop(grant(&p1, &t7, 51, 1).1);
        let t8 = enq(&p1, "after-crash", 52);
        assert!(cap_held(&p1, &t8, 53) && matches!(phase(&p1, 7), Phase::Unknown { .. }));
        can(&p1, t8).unwrap();
    }

    #[test]
    fn corrupt_unknown_version_and_permission_errors_fail_closed_and_preserve_state() {
        use std::os::unix::fs::symlink;
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let t1 = enq(&p, "alpha", 1);
        let (qp, tp) = (p.state.join("queue.json"), p.lock_path("ticket", 1));
        let saved = fs::read(&qp).unwrap();
        let dup = r#"{"version":1,"queue":{"last_sequence":1,"tickets":{"1":{"class":"heavy","queued_at":1,"phase":{"state":"unknown","granted_at":1},"meta":{"project":"a","slot":0,"boot_id":"b","pid":1,"start":1}},"1":{"class":"heavy","queued_at":1,"phase":{"state":"queued"},"meta":{"project":"b","slot":null,"boot_id":"b","pid":1,"start":1}}}}}"#;
        let mut oversized = saved.clone();
        oversized.resize(MAX_STATE_BYTES + 1, b' ');
        assert!(serde_json::from_slice::<PersistedState>(&oversized).is_ok());
        let cap_err = format!("exceeds {MAX_STATE_BYTES} bytes");
        for (raw, needle) in [
            (br#"{"version":99,"future":true}"#.as_slice(), "version 99"),
            (b"{corrupt", "invalid slot state"),
            (dup.as_bytes(), "duplicate ticket 1"),
            (oversized.as_slice(), cap_err.as_str()),
        ] {
            private_file::publish(&qp, raw).unwrap();
            let e = try_enq(&p, "x", 2).err().unwrap();
            assert!(load(&p, false).unwrap_err().contains(needle) && e.contains(needle));
            let ge = g(&p, &t1, 3, 1).err().unwrap();
            assert!(ge.contains(needle) && fs::read(&qp).unwrap() == raw);
        }
        private_file::publish(&qp, &saved).unwrap();
        let (s, adm) = (&p.state, p.state.join("admission.lock"));
        for (path, bad, good) in [(&qp, 0o644, 0o600), (&tp, 0o644, 0o600), (s, 0o755, 0o700)] {
            chmod(path, bad);
            assert!(g(&p, &t1, 4, 1).is_err());
            chmod(path, good);
        }
        let bad_slot = p.lock_path("slot", 9);
        symlink(&qp, &bad_slot).unwrap();
        assert!(g(&p, &t1, 5, 1).is_err());
        fs::remove_file(&bad_slot).unwrap();
        fs::remove_file(&adm).unwrap();
        assert!(try_enq(&p, "x", 6).is_err() && g(&p, &t1, 7, 1).is_err() && !adm.exists());
        private_file::create_io(&adm).unwrap();
        let t2 = enq(&p, "beta", 8);
        drop(t1);
        let mut st = load(&p, true).unwrap();
        let (b, hi) = (PRIOR_BOOT, libc::pid_t::MAX as u32 + 1);
        for (boot, pid) in [("prior-boot", 1), (b, 0), (b, hi), (b, u32::MAX)] {
            let m = &mut st.queue.tickets.get_mut(&1).unwrap().meta;
            (m.boot_id, m.pid) = (boot.into(), pid);
            p.publish_state(&st).unwrap();
            let raw = fs::read(&qp).unwrap();
            assert!(load(&p, true).is_err() && try_enq(&p, "x", 9).is_err());
            assert!(g(&p, &t2, 10, 1).is_err() && fs::read(&qp).unwrap() == raw && tp.exists());
        }
        use crate::platform::valid_boot_id as ok_boot;
        assert!(!ok_boot("prior-boot") && ok_boot("AC11D349-9EF8-41D4-B5BA-68C23A6FE100"));
        fs::remove_file(&qp).unwrap();
        assert!(load(&p, false).is_err() && g(&p, &t2, 11, 1).is_err());
        let lost = HostPaths::in_test_home(root.join("lost"));
        can(&lost, enq(&lost, "once", 1)).unwrap();
        let (lqp, ltp) = (lost.state.join("queue.json"), lost.lock_path("ticket", 1));
        assert!(!lost.lock_path("slot", 0).exists() && !ltp.exists());
        fs::remove_file(&lqp).unwrap();
        assert!(load(&lost, false).is_err() && load(&lost, true).is_err());
        assert!(try_enq(&lost, "a", 2).is_err() && !lqp.exists() && !ltp.exists());
        let z = HostPaths::in_test_home(root.join("zero-seq"));
        let zt = enq(&z, "h", 1);
        drop((grant(&z, &zt, 2, 1), zt));
        let (zqp, ztp) = (z.state.join("queue.json"), z.lock_path("ticket", 1));
        let zino = private_file::object(&ztp).unwrap();
        let zraw = br#"{"version":1,"queue":{"last_sequence":0,"tickets":{}}}"#;
        private_file::publish(&zqp, zraw).unwrap();
        assert!(load(&z, true).is_err() && load(&z, false).is_err());
        assert!(try_enq(&z, "r", 3).is_err() && fs::read(&zqp).unwrap() == zraw);
        assert_eq!(private_file::object(&ztp).unwrap(), zino);
    }

    #[test]
    fn concurrent_init_and_release_preserve_admission_invariants() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let ip = &HostPaths::in_test_home(root.join("init"));
        let mut peer = None;
        let adm = p.acquire_admission(true, || peer = Some(enq(&p, "p", 1)));
        drop(adm.unwrap());
        let b6 = &std::sync::Barrier::new(6);
        let seqs: BTreeSet<_> = std::thread::scope(|sc| {
            let mut hs = Vec::new();
            for i in 1..=6 {
                hs.push(sc.spawn(move || {
                    b6.wait();
                    for _ in 0..8 {
                        match try_enq(ip, "i", i) {
                            Ok(t) => return t.0,
                            Err(e) => assert!(e.contains("busy"), "{e}"),
                        }
                    }
                    panic!("busy")
                }));
            }
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(seqs, (1..=6).collect());
        let mut cur = peer;
        let mut lease = Some(grant(&p, cur.as_ref().unwrap(), 2, 1));
        let (s0, adm) = (p.lock_path("slot", 0), p.state.join("admission.lock"));
        let (af, sf) = (File::open(&adm).unwrap(), File::open(&s0).unwrap());
        let next = enq(&p, "n", 3);
        let mut checked = false;
        let publish = private_file::publish_outcome;
        let ok = p.finish(&mut cur, Some(&mut lease), publish, || {
            assert!(af.try_lock().is_err() && sf.try_lock().is_ok());
            sf.unlock().unwrap();
            assert!(!p.lock_path("ticket", 1).exists());
            checked = true;
        });
        assert!(ok.is_ok() && checked && cur.is_none() && lease.is_none());
        let mut t2 = Some(next);
        let mut l2 = Some(grant(&p, t2.as_ref().unwrap(), 4, 1));
        let mut t3 = Some(enq(&p, "w", 5));
        let tk2 = p.lock_path("ticket", 2);
        let held = lock_file(&adm, Access::Write, Instant::now()).unwrap();
        assert!(held.is_some());
        let e1 = p.release(&mut t2, &mut l2).unwrap_err();
        assert!(e1.contains("busy") && t2.is_some() && l2.is_some() && locked(&s0) && locked(&tk2));
        assert!(p.cancel(&mut t3).unwrap_err().contains("busy") && t3.is_some());
        assert!(locked(&p.lock_path("ticket", 3)));
        drop(held);
        assert!(cap_held(&p, t3.as_ref().unwrap(), 6));
        assert!(matches!(phase(&p, 2), Phase::Held { .. }));
        let pre = p.finish(&mut t2, Some(&mut l2), |_, _| Err("pre".into()), || {});
        assert!(pre.unwrap_err().contains("pre") && t2.is_some() && l2.is_some());
        assert!(locked(&s0) && locked(&tk2));
        let unc = p.finish(&mut t2, Some(&mut l2), unsynced, || {});
        let unc = unc.unwrap_err();
        assert!(unc.contains("uncertain after rename") && t2.is_none() && l2.is_none());
        assert!(!tk2.exists() && !locked(&s0));
        take(&p, t3.take().unwrap(), 7);
    }

    #[test]
    fn overload_missing_data_and_a_short_dip_take_no_slot_and_recovery_grants_once() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let (t1, t2) = (enq(&p, "a", 1), enq(&p, "b", 1));
        let queue = load(&p, true).unwrap().queue;
        // Without a span the file has the layout from before the guard.
        let raw = fs::read_to_string(p.state.join("queue.json")).unwrap();
        assert!(!raw.contains("clear"), "{raw}");
        let busy = |at_ms| Sample {
            io_pressure: 77.0,
            ..calm(at_ms)
        };
        let (wait, unknown) = (Some(HoldReason::GuardHeld), Some(HoldReason::GuardUnknown));
        for (ticket, sample, expected, spanned) in [
            (&t1, Ok(busy(1_000)), &wait, false),
            (&t1, Ok(calm(2_000)), &wait, true),
            (&t1, Ok(calm(12_000)), &wait, true),
            // An equal span is written again too, or its file would stay marked as not valid.
            (&t1, Ok(calm(12_000)), &wait, true),
            (&t1, Err("no PSI".into()), &unknown, false),
            (&t1, Ok(calm(22_000)), &wait, true),
            (&t1, Ok(busy(32_000)), &wait, false),
            (&t1, Ok(calm(42_000)), &wait, true),
            // The second waiter alone keeps the span, and changes neither order nor ticket.
            (&t2, Ok(calm(52_000)), &wait, true),
            (&t2, Ok(calm(61_999)), &wait, true),
        ] {
            assert_eq!(&held(&p, ticket, sample), expected);
            let state = load(&p, true).unwrap();
            assert_eq!(
                (state.queue, state.clear.is_some()),
                (queue.clone(), spanned)
            );
        }
        let second = guarded(&p, &t2, Ok(calm(62_000)));
        assert!(matches!(second, Ok(Grant::Ahead(1))));
        assert!(!p.lock_path("slot", 0).exists());
        let Ok(Grant::Granted(slot, lock)) = guarded(&p, &t1, Ok(calm(62_000))) else {
            panic!("expected one grant after recovery");
        };
        let next = held(&p, &t2, Ok(calm(63_000)));
        assert_eq!(next, Some(HoldReason::Capacity));
        rel(&p, t1, slot, lock).unwrap();
        can(&p, t2).unwrap();
    }

    #[test]
    fn an_overload_that_could_not_be_written_still_ends_the_interval() {
        let (root, write) = (TempDir::new(), private_file::publish_outcome as Publish);
        let lost: Publish = |_, _| std::panic::resume_unwind(Box::new("process lost"));
        for (fault, publish) in [("lost", lost), ("disk", write), ("FIFO", write)] {
            let p = HostPaths::in_test_home(root.join(fault));
            let [queue, temporary, admission, aside] =
                ["queue.json", ".queue.json.tmp", "admission.lock", "old"].map(|f| p.state.join(f));
            let (t1, t2) = (enq(&p, "a", 1), enq(&p, "b", 1));
            for at_ms in [1_000, 11_000] {
                assert!(held(&p, &t1, Ok(calm(at_ms))).is_some());
            }
            // Without the mark there is no sample, so nothing can be lost.
            let lock = lock_file(&queue, Access::Write, Instant::now()).unwrap();
            assert!(guarded_by(&p, &t1, || panic!("sampled"), write).is_err());
            drop(lock);
            let mut busy = calm(16_000);
            busy.load = 12.0;
            let sample = || {
                if fault == "disk" {
                    fs::create_dir(&temporary).unwrap();
                } else if fault == "FIFO" {
                    fs::rename(&queue, &aside).unwrap();
                    crate::fixtures::make_fifo(&queue);
                }
                Ok(busy)
            };
            let attempt = std::panic::AssertUnwindSafe(|| guarded_by(&p, &t1, sample, publish));
            let written = matches!(std::panic::catch_unwind(attempt), Ok(Ok(_)));
            assert!(!written && !locked(&admission), "{fault}");
            let _ = (fs::remove_dir(&temporary), fs::rename(&aside, &queue));
            // Another write in between must not make the old span good again.
            can(&p, enq(&p, "c", 1)).unwrap();
            let next = held(&p, &t2, Ok(calm(21_000)));
            assert_eq!(next, Some(HoldReason::GuardHeld), "{fault}");
        }
    }

    #[test]
    fn an_enqueue_without_directory_sync_or_marker_keeps_its_ticket_and_the_queue_moving() {
        let root = TempDir::new();
        let unmarked: Publish = |path, bytes| {
            let published = private_file::publish_outcome(path, bytes);
            chmod(&path.with_file_name("admission.lock"), 0o644);
            published
        };
        for (home, publish, needle) in [
            ("sync", unsynced as Publish, "uncertain after rename"),
            ("marker", unmarked, "admission.lock"),
        ] {
            let p = HostPaths::in_test_home(root.join(home));
            let first = p.enqueue(SlotClass::Heavy, "a", 1, publish);
            chmod(&p.state.join("admission.lock"), 0o600);
            let t2 = enq(&p, "b", 2);
            assert!(matches!(g(&p, &t2, 3, 1).unwrap(), Grant::Ahead(1)));
            let (t1, warning) = first.unwrap();
            assert!(warning.expect(needle).contains(needle));
            take(&p, t1, 4);
            take(&p, t2, 5);
        }
    }

    #[test]
    fn a_queue_lost_after_the_first_enqueue_is_refused_not_started_anew() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        drop(enq(&p, "a", 1));
        fs::remove_file(p.state.join("queue.json")).unwrap();
        let error = try_enq(&p, "b", 2).err().expect("sequence started anew");
        assert!(error.contains("without slot state"), "{error}");
        assert!(p.lock_path("ticket", 1).exists());
    }

    #[test]
    fn a_grant_without_directory_sync_keeps_its_slot_until_the_caller_releases_it() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let (t1, t2) = (enq(&p, "a", 1), enq(&p, "b", 2));
        let first = g_with(&p, &t1, (3, 1), |_| {}, unsynced);
        assert!(cap_held(&p, &t2, 4));
        assert_eq!(phase(&p, 1), Phase::Held { granted_at: 3 });
        let Ok(Grant::Unsynced(s, l, warning)) = first else {
            panic!("expected an unsynced lease");
        };
        assert!(warning.contains("uncertain after rename"));
        rel(&p, t1, s, l).unwrap();
        take(&p, t2, 5);
    }

    #[test]
    fn a_lost_holder_without_directory_sync_is_an_error_that_keeps_the_ticket() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let (t1, t2) = (enq(&p, "a", 1), enq(&p, "b", 2));
        drop(grant(&p, &t1, 3, 1));
        let error = g_with(&p, &t2, (4, 1), |_| {}, unsynced).err().unwrap();
        assert!(error.contains("uncertain after rename"), "{error}");
        assert_eq!(phase(&p, 1), Phase::Unknown { granted_at: 3 });
        assert!(cap_held(&p, &t2, 5));
        can(&p, t2).unwrap();
    }

    /// One queued ticket, then a publication that fails before its rename, in a home whose path
    /// holds the words of the error after the rename.
    fn misleading_home(root: &TempDir) -> (HostPaths, TicketHandle) {
        let p = HostPaths::in_test_home(root.join("uncertain after rename"));
        let ticket = enq(&p, "a", 1);
        fs::create_dir(p.state.join(".queue.json.tmp")).unwrap();
        (p, ticket)
    }

    #[test]
    fn an_enqueue_that_was_not_published_removes_its_ticket_lock_whatever_the_path() {
        let root = TempDir::new();
        let (p, _ticket) = misleading_home(&root);
        let error = try_enq(&p, "b", 2).err().unwrap();
        assert!(error.contains(".queue.json.tmp"), "{error}");
        assert!(!p.lock_path("ticket", 2).exists());
    }

    #[test]
    fn a_grant_that_was_not_published_frees_its_slot_and_keeps_its_ticket() {
        let root = TempDir::new();
        let (p, ticket) = misleading_home(&root);
        let error = g(&p, &ticket, 2, 1).err().unwrap();
        assert!(error.contains(".queue.json.tmp"), "{error}");
        assert!(!locked(&p.lock_path("slot", 0)));
        assert_eq!(phase(&p, 1), Phase::Queued);
        fs::remove_dir(p.state.join(".queue.json.tmp")).unwrap();
        take(&p, ticket, 3);
    }

    #[test]
    fn a_cancel_that_was_not_published_keeps_its_ticket_whatever_the_path() {
        let root = TempDir::new();
        let (p, ticket) = misleading_home(&root);
        let mut ticket = Some(ticket);
        let error = p.cancel(&mut ticket).unwrap_err();
        assert!(error.contains(".queue.json.tmp"), "{error}");
        assert!(ticket.is_some() && locked(&p.lock_path("ticket", 1)));
    }

    #[test]
    fn real_process_flock_contention_blocks_extra_grants_and_releases_cleanly() {
        use crate::test_support::ChildGuard;
        use std::{io::*, process::*};
        let root = TempDir::new();
        let home = root.join("home");
        let p = HostPaths::in_test_home(home.clone());
        let spawn = |mode: &str, expect: &str| {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "slots::tests::slot_lease_child", "--nocapture"])
                .env("EON_SLOT_CHILD_HOME", &home)
                .env("EON_SLOT_CHILD_MODE", mode)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let mut c = ChildGuard::new(cmd.spawn().unwrap());
            let mut out = BufReader::new(c.stdout.take().unwrap());
            let mut lines = out.by_ref().lines().map(Result::unwrap);
            let r = lines.find_map(|l| l.strip_prefix("READY ").map(str::to_owned));
            assert_eq!(r.expect("child exited early").trim(), expect);
            (c, out)
        };
        let (mut holder, _o1) = spawn("lease", "held 1 0");
        let t2 = enq(&p, "parent", 20);
        assert!(locked(&p.lock_path("slot", 0)) && cap_held(&p, &t2, 21));
        writeln!(holder.stdin.take().unwrap(), "go").unwrap();
        assert!(holder.wait().unwrap().success());
        take(&p, t2, 22);
        let (raw, _o2) = spawn("raw-slot", "raw-slot");
        let t3 = enq(&p, "after-raw", 30);
        assert!(g(&p, &t3, 31, 1).err().unwrap().contains("unaccounted"));
        raw.finish();
        take(&p, t3, 32);
        let (adm, _o3) = spawn("adm", "adm");
        assert!(try_enq(&p, "b", 40).err().unwrap().contains("busy"));
        adm.finish();
        can(&p, enq(&p, "after-adm", 41)).unwrap();
        let (waiter, _o4) = spawn("wait", "wait 5");
        let t_w = enq(&p, "after-waiter", 51);
        assert!(matches!(g(&p, &t_w, 52, 1), Ok(Grant::Ahead(5))));
        waiter.finish();
        take(&p, t_w, 53);
        let (crashed, _o5) = spawn("lease", "held 7 0");
        crashed.finish();
        let t_c = enq(&p, "after-crash", 60);
        assert!(!p.lock_path("ticket", 5).exists() && cap_held(&p, &t_c, 61));
        assert!(p.lock_path("ticket", 7).exists() && matches!(phase(&p, 7), Phase::Unknown { .. }));
        can(&p, t_c).unwrap();
        let (guard, _o6) = spawn("guard", "guard 9");
        let t_g = enq(&p, "after-guard", 70);
        let wait = Some(HoldReason::GuardHeld);
        assert_eq!(held(&p, &t_g, Ok(calm(11_000))), wait);
        // Only the child's sample at 1 s completes the interval; then the lost holder counts.
        let shared = held(&p, &t_g, Ok(calm(21_000)));
        assert_eq!(shared, Some(HoldReason::Capacity));
        guard.finish();
        can(&p, t_g).unwrap();
    }

    #[test]
    fn ticket_lock_audit_covers_orphans_and_accounted_holders() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        prepare_runtime(&p.state).unwrap();
        let adm = p.state.join("admission.lock");
        private_file::create_io(&adm).unwrap();
        let tamper = |tp: &Path, check: &mut dyn FnMut(bool)| {
            chmod(tp, 0o644);
            check(true);
            chmod(tp, 0o600);
            fs::write(tp, b"x").unwrap();
            check(true);
            fs::remove_file(tp).unwrap();
            check(false);
            std::os::unix::fs::symlink(&adm, tp).unwrap();
            check(true);
            fs::remove_file(tp).unwrap();
            private_file::create_io(tp).unwrap();
        };
        let mut live = Vec::new();
        for seq in [1_u64, 2] {
            let tp = p.lock_path("ticket", seq);
            let f = private_file::create_io(&tp).unwrap();
            let held = PrivateLock::hold(f, false, Instant::now()).unwrap();
            assert!(try_enq(&p, "x", seq).is_err() && tp.exists());
            for t in &live {
                assert!(g(&p, t, seq, 1).err().unwrap().contains("unaccounted"));
            }
            assert!(live.is_empty() || load(&p, true).is_err());
            drop(held);
            tamper(&tp, &mut |on| {
                assert!(!on || try_enq(&p, "x", seq).is_err());
                assert!(!on || live.first().is_none_or(|t| g(&p, t, seq, 1).is_err()));
            });
            live.push(enq(&p, "recovered", seq));
            assert_eq!(live.last().unwrap().0, seq);
        }
        private_file::create_io(&p.lock_path("ticket", 3)).unwrap();
        let (t2, t1) = (live.pop().unwrap(), live.pop().unwrap());
        let (_, l1) = grant(&p, &t1, 3, 2);
        assert!(!p.lock_path("ticket", 3).exists());
        let tp1 = p.lock_path("ticket", 1);
        tamper(&tp1, &mut |_| assert!(g(&p, &t2, 4, 2).is_err()));
        drop(l1);
        assert!(cap_held(&p, &t2, 5));
        tamper(&tp1, &mut |_| assert!(g(&p, &t2, 6, 2).is_err()));
        let (s2, l2) = grant(&p, &t2, 7, 2);
        assert!(s2 == 1 && rel(&p, t2, s2, l2).is_ok());
        let cap = HostPaths::in_test_home(root.join("orphan-cap"));
        let n = (MAX_RECLAIM_BATCH * 2 + 1) as u64;
        let q = format!(r#"{{"version":1,"queue":{{"last_sequence":{n},"tickets":{{}}}}}}"#);
        prepare_runtime(&cap.state).unwrap();
        private_file::create_io(&cap.state.join("admission.lock")).unwrap();
        private_file::publish(&cap.state.join("queue.json"), q.as_bytes()).unwrap();
        (1..=n).for_each(|s| drop(private_file::create_io(&cap.lock_path("ticket", s)).unwrap()));
        assert!(load(&cap, true).is_err() && try_enq(&cap, "x", 1).is_err());
        assert!((1..=n).all(|s| cap.lock_path("ticket", s).exists()));
    }

    #[test]
    fn grant_headroom_and_bounded_reclaim_preserve_progress() {
        let root = TempDir::new();
        let p = HostPaths::in_test_home(root.join("home"));
        let has = |s: &u64| p.lock_path("ticket", s).exists();
        let qp = p.state.join("queue.json");
        let probe = enq(&p, "", 1);
        let max_len = MAX_STATE_BYTES - fs::read(&qp).unwrap().len();
        let max_len = max_len - QUEUED_HEADROOM - host::CLEAR_SPAN_HEADROOM;
        can(&p, probe).unwrap();
        let big_name = "a".repeat(max_len + 1);
        let err = try_enq(&p, &big_name, 2).err().unwrap();
        assert!(err.contains("exceeds limit") && !has(&2));
        let big = enq(&p, &big_name[..max_len], 2);
        assert!(held(&p, &big, Ok(calm(1))).is_some());
        assert!(held(&p, &big, Ok(calm(10_001))).is_some());
        let Ok(Grant::Granted(s, l)) = guarded(&p, &big, Ok(calm(20_001))) else {
            panic!("expected a grant that keeps the span");
        };
        let (granted_at, state) = (u64::MAX, load(&p, true).unwrap());
        assert!(state.clear.is_some() && phase(&p, 2) == Phase::Held { granted_at });
        assert!(fs::read(&qp).unwrap().len() <= MAX_STATE_BYTES);
        rel(&p, big, s, l).unwrap();
        let mut st = load(&p, true).unwrap();
        let first = st.queue.last_sequence + 1;
        seed_dead(&p, &mut st, MAX_RECLAIM_BATCH + 2, "");
        p.publish_state(&st).unwrap();
        let live = enq(&p, "after-batch", 99);
        let mut batches = Vec::new();
        let Ok(Grant::Granted(s, l)) = g_on(&p, &live, 100, 1, |n| {
            assert!(batches.is_empty() || !has(&first));
            batches.push(n);
        }) else {
            panic!("expected grant");
        };
        assert!(batches == [MAX_RECLAIM_BATCH, 2] && !st.queue.tickets.keys().any(has));
        rel(&p, live, s, l).unwrap();
        let mut sat = load(&p, true).unwrap();
        seed_dead(&p, &mut sat, MAX_RECLAIM_BATCH + 8, &"a".repeat(6100));
        let fill = MAX_STATE_BYTES - serde_json::to_vec(&sat).unwrap().len() - 200;
        seed_dead(&p, &mut sat, 1, &"b".repeat(fill));
        p.publish_state(&sat).unwrap();
        let rec = enq(&p, "recovered-saturated", 200);
        assert!(!sat.queue.tickets.keys().any(has));
        take(&p, rec, 201);
        // The largest file that can be written takes one mark, however many attempts are lost.
        let t = enq(&p, "", 202);
        assert!(held(&p, &t, Ok(calm(1))).is_some());
        let mut full = load(&p, true).unwrap();
        let room = MAX_STATE_BYTES - fs::read(&qp).unwrap().len();
        for (size, fits) in [(room, false), (room - 1, true)] {
            full.queue.tickets.get_mut(&t.0).unwrap().meta.project = "a".repeat(size);
            assert_eq!(p.publish_state(&full).is_ok(), fits);
        }
        for _ in 0..2 {
            assert!(guarded_by(&p, &t, || Ok(calm(2)), |_, _| Err("lost".into())).is_err());
            assert_eq!(fs::read(&qp).unwrap().len(), MAX_STATE_BYTES);
            assert!(load(&p, true).unwrap().clear.is_none());
        }
        let cf = HostPaths::in_test_home(root.join("cleanup-fail"));
        drop(enq(&cf, "dead", 1));
        let mut dst = load(&cf, true).unwrap();
        dst.queue.tickets.get_mut(&1).unwrap().meta.boot_id = PRIOR_BOOT.into();
        cf.publish_state(&dst).unwrap();
        let (live2, tp1) = (enq(&cf, "live", 2), cf.lock_path("ticket", 1));
        assert!(g_on(&cf, &live2, 3, 1, |_| chmod(&tp1, 0o644)).is_err());
        assert!(!cf.lock_path("slot", 0).exists() && load(&cf, true).is_err());
        assert!(g(&cf, &live2, 4, 1).is_err());
        chmod(&tp1, 0o600);
        assert_eq!(phase(&cf, 2), Phase::Queued);
        take(&cf, live2, 5);
        assert!(!tp1.exists());
    }

    #[test]
    fn slot_lease_child() {
        use std::io::{BufRead, Write};
        let Ok(home) = std::env::var("EON_SLOT_CHILD_HOME") else {
            return;
        };
        let p = HostPaths::in_test_home(PathBuf::from(home));
        let signal = |msg: &str| {
            println!("READY {msg}");
            std::io::stdout().flush().unwrap();
            let _ = std::io::stdin().lock().read_line(&mut String::new());
        };
        match std::env::var("EON_SLOT_CHILD_MODE").unwrap().as_str() {
            "lease" => {
                let t = enq(&p, "child", 10);
                let (s, l) = grant(&p, &t, 11, 1);
                signal(&format!("held {} {s}", t.0));
                rel(&p, t, s, l).unwrap();
            }
            "wait" => {
                let _t = enq(&p, "waiter", 50);
                signal(&format!("wait {}", _t.0));
            }
            "guard" => {
                let t = enq(&p, "guard", 60);
                assert_eq!(held(&p, &t, Ok(calm(1_000))), Some(HoldReason::GuardHeld));
                signal(&format!("guard {}", t.0));
            }
            mode => {
                let f = ["slot-0.lock", "admission.lock"][usize::from(mode == "adm")];
                let _l = lock_file(&p.state.join(f), Access::Create, Instant::now()).unwrap();
                assert!(_l.is_some());
                signal(mode);
            }
        }
    }
}
