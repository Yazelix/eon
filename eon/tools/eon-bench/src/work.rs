//! Deterministic OS instruction work counters and shared process-tree helpers.
use std::collections::BTreeSet;
#[cfg(target_os = "linux")]
use std::{fs, io::Read, os::fd::OwnedFd};

type Pmu = (u32, Vec<u64>);

pub(crate) fn descendant_pids(edges: &[(u32, u32)], root: u32) -> BTreeSet<u32> {
    let mut pids = BTreeSet::from([root]);
    while edges.iter().fold(false, |g, &(c, p)| {
        g | (pids.contains(&p) && pids.insert(c))
    }) {}
    pids
}
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "PMU counter sampling is Linux-only")
)]
pub(crate) fn tree_excluding_from(edges: &[(u32, u32)], root: u32, ex: u32) -> Option<Vec<u32>> {
    let ok = root != ex && edges.iter().any(|&(p, _)| p == root);
    let tree = ok.then(|| descendant_pids(edges, root))?;
    let drop = tree.contains(&ex).then(|| descendant_pids(edges, ex))?;
    Some(tree.difference(&drop).copied().collect())
}
#[cfg(target_os = "linux")]
pub(crate) fn tree_excluding(root: u32, ex: u32) -> Option<Vec<u32>> {
    let edges: Vec<_> = fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter_map(|e| {
            let pid = e.file_name().to_str()?.parse().ok()?;
            Some((pid, crate::launcher::process_state(pid)?.parent))
        })
        .collect();
    tree_excluding_from(&edges, root, ex)
}
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "PMU counter sampling is Linux-only")
)]
pub(crate) fn check_pinned_pmu(pinned: &[u64], hybrid: &[Pmu]) -> Result<Option<u32>, String> {
    if hybrid.is_empty() {
        return Ok(None);
    }
    if !pinned.is_empty() {
        for (ty, cs) in hybrid {
            if pinned.iter().all(|c| cs.contains(c)) {
                return Ok(Some(*ty));
            }
        }
    }
    let hits = hybrid
        .iter()
        .filter(|(_, cs)| pinned.iter().any(|c| cs.contains(c)))
        .count();
    let why = match (pinned.is_empty(), hits > 1) {
        (true, _) => "hybrid host requires --cpus",
        (_, true) => "pinned CPUs span multiple hybrid PMUs (cpu_core and cpu_atom)",
        _ => "pinned CPUs are not contained within one hybrid PMU's CPU list",
    };
    Err(format!(
        "{why}; pin to one core class such as --cpus 2,4,6,8"
    ))
}
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "PMU counter sampling is Linux-only")
)]
pub(crate) fn select_pmu(allowed: Option<&[u64]>, hybrid: &[Pmu]) -> Option<Option<u32>> {
    check_pinned_pmu(allowed.unwrap_or(&[]), hybrid).ok()
}
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "PMU counter sampling is Linux-only")
)]
pub(crate) fn scale_counter(v: u64, e: u64, r: u64) -> Option<u64> {
    match (e, r) {
        (0, _) => Some(0),
        (_, r) if r >= e => Some(v),
        (_, 0) => None,
        _ if u128::from(r) * 10 < u128::from(e) * 9 => None,
        _ => u64::try_from(u128::from(v) * u128::from(e) / u128::from(r)).ok(),
    }
}
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "process rusage deltas are Darwin-only")
)]
pub(crate) fn sum_deltas(before: &[(u32, u64)], after: impl Fn(u32) -> Option<u64>) -> Option<u64> {
    let init = (!before.is_empty()).then_some(0u64)?;
    let sum = before.iter().try_fold(init, |a, &(p, s)| {
        a.checked_add(after(p)?.saturating_sub(s))
    })?;
    (sum > 0).then_some(sum)
}
#[cfg(target_os = "linux")]
fn hybrid_pmus() -> Vec<Pmu> {
    ["cpu_core", "cpu_atom"]
        .into_iter()
        .filter_map(|name| {
            let f =
                |s| fs::read_to_string(format!("/sys/bus/event_source/devices/{name}/{s}")).ok();
            let ty = f("type")?.trim().parse().ok()?;
            let cpus = crate::environment::parse_cpus(f("cpus")?.trim()).ok()?;
            (!cpus.is_empty()).then_some((ty, cpus))
        })
        .collect()
}
#[cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "PMU counter sampling is Linux-only")
)]
pub(crate) fn aggregate_counters(raw: &[(u64, u64, u64)]) -> Option<u64> {
    let (mut total, mut enabled, mut unmeasured) = (0u64, 0u128, 0u128);
    for &(v, e, r) in raw {
        enabled = enabled.checked_add(u128::from(e))?;
        if v == 0 && e > 0 && r == 0 {
            unmeasured = unmeasured.checked_add(u128::from(e))?;
        } else {
            total = total.checked_add(scale_counter(v, e, r)?)?;
        }
    }
    (total > 0 && unmeasured.checked_mul(100).is_some_and(|u| u <= enabled)).then_some(total)
}
#[cfg(target_os = "linux")]
fn read_counter(fd: OwnedFd) -> Option<(u64, u64, u64)> {
    let mut b = [0u8; 24];
    fs::File::from(fd).read_exact(&mut b).ok()?;
    let w = |i| u64::from_ne_bytes(b[i..i + 8].try_into().unwrap());
    Some((w(0), w(8), w(16)))
}
#[cfg(target_os = "linux")]
pub(crate) fn probe_self(pinned_cpus: &[u64]) -> Result<(), String> {
    let pmu = check_pinned_pmu(pinned_cpus, &hybrid_pmus())?;
    let fd = crate::sys::open_user_instructions(0, pmu).map_err(|e| match e.raw_os_error() {
        Some(libc::EACCES | libc::EPERM) => "perf_event_open denied (EACCES/EPERM); set kernel.perf_event_paranoid <= 2 or grant CAP_PERFMON".into(),
        _ => format!("perf_event_open failed: {e}"),
    })?;
    std::hint::black_box((0..10_000u64).fold(0u64, |a, i| std::hint::black_box(a.wrapping_add(i))));
    let sample = read_counter(fd).ok_or("perf_event_open self-probe read failed")?;
    aggregate_counters(&[sample])
        .ok_or("perf_event_open self-probe returned zero or multiplexed count")?;
    Ok(())
}
#[cfg(target_os = "macos")]
pub(crate) fn macos_worker_pids(host: u32, child: u32) -> Option<[u32; 2]> {
    crate::sys::child_pids(host)
        .into_iter()
        .find(|&p| p != child)
        .map(|w| [host, w])
}
pub(crate) struct WorkCounter {
    #[cfg(target_os = "linux")]
    fds: Vec<OwnedFd>,
    #[cfg(target_os = "macos")]
    start: Vec<(u32, u64)>,
}
impl WorkCounter {
    pub(crate) fn start(pids: &[u32]) -> Option<Self> {
        if pids.is_empty() {
            return None;
        }
        #[cfg(target_os = "linux")]
        {
            let allowed = crate::environment::cpus_allowed();
            let pmu = select_pmu(allowed.as_deref(), &hybrid_pmus())?;
            let mut fds = Vec::new();
            for &pid in pids {
                let tasks = match fs::read_dir(format!("/proc/{pid}/task")) {
                    Ok(t) => t,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(_) => return None,
                };
                for tid in tasks
                    .flatten()
                    .filter_map(|e| e.file_name().to_str()?.parse().ok())
                {
                    match crate::sys::open_user_instructions(tid, pmu) {
                        Ok(fd) => fds.push(fd),
                        Err(e) if e.raw_os_error() == Some(libc::ESRCH) => continue,
                        Err(_) => return None,
                    }
                }
            }
            (!fds.is_empty()).then_some(Self { fds })
        }
        #[cfg(target_os = "macos")]
        {
            let get = |&p| Some((p, crate::sys::process_instructions(p).ok()??));
            Some(Self {
                start: pids.iter().map(get).collect::<Option<_>>()?,
            })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        None
    }
    pub(crate) fn finish(self) -> Option<u64> {
        #[cfg(target_os = "linux")]
        {
            let raw: Option<Vec<_>> = self.fds.into_iter().map(read_counter).collect();
            aggregate_counters(&raw?)
        }
        #[cfg(target_os = "macos")]
        {
            sum_deltas(&self.start, |p| {
                crate::sys::process_instructions(p).ok().flatten()
            })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pmu_scaling_tree_exclusion_and_deltas() {
        let hybrid = vec![(4, vec![0, 2, 4, 6, 8]), (10, vec![12, 13, 14, 15])];
        assert_eq!(
            (check_pinned_pmu(&[0, 1], &[]), select_pmu(None, &[])),
            (Ok(None), Some(None))
        );
        assert_eq!(check_pinned_pmu(&[2, 4, 6, 8], &hybrid), Ok(Some(4)));
        assert_eq!(check_pinned_pmu(&[12, 14], &hybrid), Ok(Some(10)));
        assert_eq!(select_pmu(Some(&[2, 4]), &hybrid), Some(Some(4)));
        assert!(check_pinned_pmu(&[], &hybrid).is_err());
        for (bad, msg) in [
            (&[2, 12][..], "multiple hybrid PMUs"),
            (&[2, 99], "not contained"),
            (&[99], "not contained"),
        ] {
            assert!(check_pinned_pmu(bad, &hybrid).unwrap_err().contains(msg));
        }
        for a in [None, Some(&[2, 12][..]), Some(&[2, 99][..])] {
            assert_eq!(select_pmu(a, &hybrid), None);
        }
        for (v, e, r, want) in [
            (0, 0, 0, Some(0)),
            (500, 100, 0, None),
            (1_000, 100, 100, Some(1_000)),
            (1_000, 100, 110, Some(1_000)),
            (900, 100, 90, Some(1_000)),
            (890, 100, 89, None),
        ] {
            assert_eq!(scale_counter(v, e, r), want);
        }
        let ok = (100_000, 1_000_000, 1_000_000);
        for (samples, want) in [
            (&[(100_000, 100, 100), (900, 100, 90)][..], Some(101_000)),
            (&[(90_000, 100, 90), (1_000, 100, 100)], Some(101_000)),
            (&[ok, (0, 10_000, 0)], Some(100_000)),
            (&[ok, (0, 20_000, 0)], None),
            (&[ok, (890, 100, 89)], None),
            (&[ok, (500, 10_000, 0)], None),
            (&[], None),
        ] {
            assert_eq!(aggregate_counters(samples), want);
        }
        let edges = [(1, 0), (3, 1), (4, 3), (5, 4), (6, 3), (7, 6), (8, 1)];
        assert_eq!(tree_excluding_from(&edges, 3, 4), Some(vec![3, 6, 7]));
        for (r, ex) in [(3, 3), (99, 4), (3, 8), (3, 99)] {
            assert_eq!(tree_excluding_from(&edges, r, ex), None);
        }
        assert_eq!(sum_deltas(&[], |_| Some(10)), None);
        assert_eq!(
            sum_deltas(&[(1, 100), (2, 200)], |p| Some(u64::from(p) * 150 + 100)),
            Some(350)
        );
        assert_eq!(
            sum_deltas(&[(1, 100), (2, 200)], |p| (p == 1).then_some(250)),
            None
        );
        for end in [100, 50] {
            assert_eq!(sum_deltas(&[(1, 100)], |_| Some(end)), None);
        }
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn probe_self_counts_instructions_on_allowed_pmu_cpu() {
        let allowed = crate::environment::cpus_allowed().expect("cpus_allowed");
        struct Restore(Vec<u64>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = crate::environment::pin(&self.0);
            }
        }
        let _restore = Restore(allowed.clone());
        let cpu = hybrid_pmus()
            .iter()
            .find_map(|(_, cs)| allowed.iter().copied().find(|c| cs.contains(c)))
            .unwrap_or(allowed[0]);
        crate::environment::pin(&[cpu]).unwrap();
        let me = std::process::id();
        match probe_self(&[cpu]) {
            Ok(()) => {
                let c = WorkCounter::start(&[me]).expect("WorkCounter::start");
                let n = std::hint::black_box(10_000u64);
                std::hint::black_box((0..n).fold(0u64, |a, i| std::hint::black_box(a + i)));
                assert!(c.finish().unwrap() > 0);
            }
            Err(e) if e.contains("perf_event_paranoid <= 2") => {
                assert!(WorkCounter::start(&[me]).is_none());
            }
            Err(e) => panic!("unexpected probe_self error: {e}"),
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_worker_discovery_and_instruction_counter() {
        use std::process::{Child, Command, Stdio};
        struct Reap(Vec<Child>);
        impl Drop for Reap {
            fn drop(&mut self) {
                for c in &mut self.0 {
                    let _ = (c.kill(), c.wait());
                }
            }
        }
        let spawn = || {
            Command::new("sleep")
                .arg("30")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        };
        let children = Reap(vec![spawn(), spawn()]);
        let (me, term, worker) = (std::process::id(), children.0[0].id(), children.0[1].id());
        let kids = crate::sys::child_pids(me);
        assert!(kids.contains(&term) && kids.contains(&worker), "{kids:?}");
        let pair = macos_worker_pids(me, term).expect("worker pair");
        assert!(pair[0] == me && pair[1] != term && kids.contains(&pair[1]));
        drop(children);
        if crate::sys::process_instructions(me)
            .expect("rusage")
            .is_some()
        {
            let c = WorkCounter::start(&[me]).expect("WorkCounter::start");
            let n = std::hint::black_box(50_000u64);
            std::hint::black_box((0..n).fold(0u64, |a, i| std::hint::black_box(a + i)));
            assert!(c.finish().unwrap() > 0);
        } else {
            assert!(WorkCounter::start(&[me]).is_none());
        }
    }
}
