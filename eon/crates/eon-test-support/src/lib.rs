#![forbid(unsafe_code)]
use std::io::{self, ErrorKind::TimedOut};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use std::{collections::BTreeMap, fmt, thread};
#[cfg(unix)]
use std::{os::unix::net::UnixStream, path::Path};

#[derive(Debug)]
struct State(Duration, bool, BTreeMap<Duration, usize>); // (now, auto, waiters)
/// Thread-safe virtual clock (`auto = false` parks sleepers; `true` advances immediately).
#[derive(Clone, Debug)]
pub struct FakeClock(Arc<(Mutex<State>, Condvar)>);
impl FakeClock {
    pub fn new(auto: bool) -> Self {
        let st = State(Duration::ZERO, auto, BTreeMap::new());
        Self(Arc::new((Mutex::new(st), Condvar::new())))
    }
    pub fn now(&self) -> Duration {
        self.0.0.lock().unwrap().0
    }
    pub fn waiters(&self) -> usize {
        self.0.0.lock().unwrap().2.values().sum()
    }
    fn set(&self, f: impl FnOnce(&State) -> Option<Duration>) -> Option<Duration> {
        let mut s = self.0.0.lock().unwrap();
        let t = f(&s)?;
        s.0 = t;
        s.2.retain(|&k, _| k > t);
        self.0.1.notify_all();
        Some(t)
    }
    pub fn sleep(&self, d: Duration) {
        if d.is_zero() {
            return;
        }
        let mut s = self.0.0.lock().unwrap();
        let target = s.0.saturating_add(d);
        if s.1 {
            s.0 = target;
        } else if s.0 < target {
            *s.2.entry(target).or_default() += 1;
        }
        self.0.1.notify_all();
        while s.0 < target {
            s = self.0.1.wait(s).unwrap();
        }
    }
    pub fn advance(&self, d: Duration) -> Duration {
        self.set(|s| Some(s.0.saturating_add(d))).unwrap()
    }
    /// Advances to `target` and wakes waiters. Drops the lock before panicking if `target < now`.
    pub fn advance_to(&self, target: Duration) -> Duration {
        self.set(|s| (target >= s.0).then_some(target))
            .unwrap_or_else(|| panic!("FakeClock::advance_to({target:?}) < now"))
    }
    pub fn advance_to_next_waiter(&self) -> Option<Duration> {
        self.set(|s| s.2.keys().next().copied())
    }
    pub fn wait_for_waiters(&self, count: usize, bound: Duration) -> io::Result<()> {
        let t0 = Instant::now();
        let mut s = self.0.0.lock().unwrap();
        while s.2.values().sum::<usize>() < count {
            let rem = bound.saturating_sub(t0.elapsed());
            if rem.is_zero() {
                let h: usize = s.2.values().sum();
                let msg = format!("wait_for_waiters: wanted {count}, had {h} after {bound:?}");
                return Err(io::Error::new(TimedOut, msg));
            }
            s = self.0.1.wait_timeout(s, rem).unwrap().0;
        }
        Ok(())
    }
}
fn poll_with_clock<T, D: fmt::Display>(
    clock: Option<&FakeClock>,
    label: &str,
    timeout: Duration,
    mut probe: impl FnMut(Duration) -> Result<T, D>,
) -> io::Result<T> {
    let (v0, w0) = (clock.map(FakeClock::now), Instant::now());
    let elapsed = || clock.map_or_else(|| w0.elapsed(), |c| c.now().saturating_sub(v0.unwrap()));
    let (mut step, mut n) = (Duration::from_millis(1), 0usize);
    loop {
        n += 1;
        let rem = timeout.saturating_sub(elapsed());
        match probe(rem) {
            Ok(v) => return Ok(v),
            Err(last) if rem.is_zero() => {
                let e = elapsed();
                let msg = format!("{label} timed out ({e:?}/{timeout:?}, {n}): {last}");
                return Err(io::Error::new(TimedOut, msg));
            }
            Err(_) => {}
        }
        let wait = step.min(timeout.saturating_sub(elapsed()));
        if !wait.is_zero() {
            clock.map_or_else(|| thread::sleep(wait), |c| c.sleep(wait));
        }
        step = (step * 2).min(Duration::from_millis(25));
    }
}
/// Polls with adaptive backoff (`1..=25 ms`), passing `remaining` and one final `ZERO` probe.
/// Blocking probes MUST recompute remaining time (`deadline.saturating_duration_since(Instant::now())`)
/// before each blocking op and clamp `remaining.max(Duration::from_millis(1))` or skip blocking
/// I/O at zero (`set_read_timeout` rejects zero). Return `Ok(Err(e))` to abort early on fatal errors.
pub fn poll_until<T, D: fmt::Display>(
    label: &str,
    timeout: Duration,
    probe: impl FnMut(Duration) -> Result<T, D>,
) -> io::Result<T> {
    poll_with_clock(None, label, timeout, probe)
}
/// Connects to a Unix socket via `poll_until`, retrying transient errors and failing fast on
/// permanent ones (e.g. `PermissionDenied` or paths longer than the platform's `sun_path`).
#[cfg(unix)]
pub fn wait_unix_connect(path: &Path, timeout: Duration) -> io::Result<UnixStream> {
    use io::ErrorKind::{ConnectionRefused, Interrupted, NotFound, WouldBlock};
    let retry = [NotFound, ConnectionRefused, Interrupted, WouldBlock];
    let label = format!("unix:{}", path.display());
    poll_until(&label, timeout, |_| match UnixStream::connect(path) {
        Ok(s) => Ok(Ok(s)),
        Err(e) if retry.contains(&e.kind()) => Err(e),
        Err(e) => Ok(Err(e)),
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fake_clock_poll_and_unix_connect() {
        let (s, ms, z) = (Duration::from_secs, Duration::from_millis, Duration::ZERO);
        let (clock, log) = (&FakeClock::new(false), &Mutex::new(Vec::new()));
        assert_eq!(clock.advance(s(2)), s(2));
        assert!(std::panic::catch_unwind(|| clock.advance_to(s(1))).is_err());
        clock.sleep(z);
        assert_eq!((clock.now(), clock.waiters()), (s(2), 0));
        let step = |tag, d| (clock.sleep(d), log.lock().unwrap().push(tag));
        thread::scope(|sc| {
            let go = |tag, d| sc.spawn(move || step(tag, d));
            let (t1, t2) = (go("early", s(3)), go("early", s(3)));
            let t3 = sc.spawn(|| (step("late", s(8)), step("next", s(4))));
            clock.wait_for_waiters(3, s(5)).unwrap();
            assert!(clock.advance_to_next_waiter() == Some(s(5)) && clock.waiters() == 1);
            assert!(t1.join().is_ok() && t2.join().is_ok());
            assert_eq!(clock.advance_to_next_waiter(), Some(s(10)));
            clock.wait_for_waiters(1, s(5)).unwrap();
            assert!(clock.advance_to_next_waiter() == Some(s(14)) && clock.waiters() == 0);
            assert!(t3.join().is_ok() && clock.advance_to_next_waiter().is_none());
        });
        assert_eq!(*log.lock().unwrap(), ["early", "early", "late", "next"]);
        let cap = FakeClock::new(false);
        cap.advance(Duration::MAX);
        cap.sleep(s(1));
        assert!(cap.waiters() == 0 && cap.wait_for_waiters(0, Duration::MAX).is_ok());
        let auto = FakeClock::new(true);
        auto.sleep(s(3600));
        assert_eq!((auto.now(), auto.waiters()), (s(3600), 0));
        let mut trace = Vec::new();
        let got = poll_with_clock(Some(&auto), "ok", ms(5), |rem| {
            trace.push(((auto.now() - s(3600)).as_millis(), rem.as_millis()));
            (trace.len() == 4).then_some("done").ok_or("wait")
        });
        assert!(got.unwrap() == "done" && trace == [(0, 5), (1, 4), (3, 2), (5, 0)]);
        let e = poll_with_clock(Some(&auto), "slow", s(60), |_| Err::<(), _>("busy")).unwrap_err();
        let ok = (e.kind(), auto.waiters(), auto.now()) == (TimedOut, 0, s(3660) + ms(5));
        assert!(ok && e.to_string().contains("slow") && e.to_string().contains("busy"));
        assert_eq!(poll_until("ok", z, |_| Ok::<_, &str>(7)).unwrap(), 7);
        let e = poll_until("z", z, |_| Err::<(), _>("no")).unwrap_err();
        assert_eq!(e.kind(), TimedOut);
        #[cfg(unix)]
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            use std::{fs, os::unix::net::UnixListener};
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = std::env::temp_dir();
            let ok = tmp.as_os_str().as_encoded_bytes().len() < 80;
            let dir = if ok { tmp.as_path() } else { Path::new("/tmp") };
            let p = dir.join(format!("ets-{}-{n}.sock", std::process::id()));
            assert!(p.as_os_str().as_encoded_bytes().len() < 104);
            let _ = fs::remove_file(&p);
            let l = UnixListener::bind(&p).unwrap();
            let conn = wait_unix_connect(&p, s(1));
            drop(l);
            fs::remove_file(&p).unwrap();
            conn.unwrap();
            assert_eq!(wait_unix_connect(&p, z).unwrap_err().kind(), TimedOut);
            let long = dir.join(format!("{}.sock", "x".repeat(200)));
            assert_ne!(wait_unix_connect(&long, s(1)).unwrap_err().kind(), TimedOut);
        }
    }
}
