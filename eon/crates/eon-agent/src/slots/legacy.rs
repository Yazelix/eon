use super::{Policy, SECOND, Ticket, load_repro, now_ns, proc_start};
use crate::config::SlotConfig;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MINUTE: u64 = 60 * SECOND;

fn abs_paths(text: Option<String>) -> Vec<PathBuf> {
    text.map_or_else(Vec::new, |t| {
        t.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .collect()
    })
}

pub(super) fn priority_roots(c: &SlotConfig, dir: Option<&Path>) -> Vec<PathBuf> {
    let f = dir.and_then(|d| fs::read_to_string(d.join("priority-roots")).ok());
    [c.quiet.priority_roots.clone(), abs_paths(f)].concat()
}

pub(super) fn policy<'a>(config: &'a SlotConfig, proc_root: &Path) -> io::Result<Policy<'a>> {
    policy_with(config, || load_repro::read_proc_pressure_from(proc_root))
}

pub(super) fn policy_with(
    config: &SlotConfig,
    read_pressure: impl FnOnce() -> io::Result<load_repro::Pressure>,
) -> io::Result<Policy<'_>> {
    let dir = config.legacy_dir.as_deref();
    let fleet = config.quiet.fleet_state_dir.as_deref().or(dir);
    let read = |d: Option<&Path>, name| d.and_then(|d| fs::read_to_string(d.join(name)).ok());
    let number = |name| read(dir, name).and_then(|text| text.trim().parse::<u64>().ok());
    let guard = match (dir, fleet) {
        (Some(d), _) => load_repro::read_policy(d)?,
        (None, Some(d)) => load_repro::PolicyState {
            quiet_until: load_repro::read_epoch(&d.join("quiet-until"))?,
            ..Default::default()
        },
        (None, None) => load_repro::PolicyState::default(),
    };
    let pressure = dir.map(|_| read_pressure()).transpose()?;
    let priority_roots = priority_roots(config, fleet);
    Ok(Policy {
        config,
        extra_until: number("extra-slot-until").unwrap_or_default(),
        one_until: number("one-slot-until").unwrap_or_default(),
        guard,
        pressure,
        stalled: dir.is_some_and(|dir| dir.join("slot2-stalled").exists()),
        yield_roots: abs_paths(read(dir, "yield-roots")),
        yield_ns: read(dir, "yield-max-minutes")
            .map_or(30, |text| {
                let text = text.trim();
                if text.is_empty() {
                    30
                } else {
                    text.parse::<u64>().unwrap_or_default()
                }
            })
            .saturating_mul(MINUTE),
        priority_roots,
        current_land_wt: abs_paths(read(fleet, "current-land-wt")).into_iter().next(),
    })
}

fn boot_time() -> io::Result<(u64, u64)> {
    // /proc/PID/stat expresses start time in clock ticks since boot.
    let now = now_ns();
    let uptime = rustix::time::clock_gettime_dynamic(rustix::time::DynamicClockId::Boottime)?;
    let ticks = rustix::param::clock_ticks_per_second() as i64;
    if ticks <= 0 {
        return Err(io::Error::last_os_error());
    }
    let uptime_ns = (uptime.tv_sec as u64)
        .saturating_mul(SECOND)
        .saturating_add(uptime.tv_nsec as u64);
    Ok((now.saturating_sub(uptime_ns), ticks as u64))
}

pub(super) fn tickets(dir: Option<&Path>) -> Vec<Ticket> {
    let Some(queue_dir) = dir.map(|dir| dir.join("queue")) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&queue_dir) else {
        return Vec::new();
    };
    let Ok((boot, ticks)) = boot_time() else {
        return Vec::new();
    };
    let mut tickets = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let mut fields = name.split('.');
        let (Some(Ok(queued_ns)), Some(Ok(pid)), Some(class @ ("run" | "nix")), None) = (
            fields.next().map(str::parse::<u64>),
            fields.next().map(str::parse::<u32>),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        let Ok(Some(start)) = proc_start(pid) else {
            continue;
        };
        let start_ns = (u128::from(start) * u128::from(SECOND) / u128::from(ticks))
            .try_into()
            .unwrap_or(u64::MAX);
        let recorded_start = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok());
        if recorded_start.is_some_and(|recorded| recorded != start)
            || (recorded_start.is_none() && boot.saturating_add(start_ns) > queued_ns)
        {
            continue;
        }
        tickets.push(Ticket {
            queued_ns,
            pid,
            class: class.into(),
            cwd: fs::read_link(format!("/proc/{pid}/cwd"))
                .ok()
                .map(|cwd| cwd.to_string_lossy().into_owned()),
            argv: Vec::new(),
            front: false,
            quiet_exempt: false,
            remote: false,
            fallback_reason: None,
            legacy: true,
            malformed: false,
            deferred: queue_dir.join(format!("{name}.tb")).exists(),
            kind: None,
        });
    }
    tickets
}
