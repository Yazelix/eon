#![forbid(unsafe_code)]
use std::io::{self, ErrorKind::TimedOut};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use std::{collections::BTreeMap, env, ffi::OsString, fmt, thread};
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
        let (t0, mut s) = (Instant::now(), self.0.0.lock().unwrap());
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
    let budget = v0.map_or(timeout, |t| timeout.min(Duration::MAX - t));
    let elapsed = || clock.map_or_else(|| w0.elapsed(), |c| c.now().saturating_sub(v0.unwrap()));
    let (mut step, mut n) = (Duration::from_millis(1), 0usize);
    loop {
        n += 1;
        let rem = budget.saturating_sub(elapsed());
        match probe(rem) {
            Ok(v) => return Ok(v),
            Err(last) if rem.is_zero() => {
                let e = elapsed();
                let msg = format!("{label} timed out ({e:?}/{timeout:?}, {n}): {last}");
                return Err(io::Error::new(TimedOut, msg));
            }
            Err(_) => {}
        }
        let wait = step.min(budget.saturating_sub(elapsed()));
        if !wait.is_zero() {
            clock.map_or_else(|| thread::sleep(wait), |c| c.sleep(wait));
        }
        step = (step * 2).min(Duration::from_millis(25));
    }
}
const LIVE_VARS: [&str; 3] = ["EON_TERMINAL", "EON_WINDOW_RUNTIME_DIR", "EON_TAB"];
fn guard(env: impl Fn(&str) -> Option<OsString>) -> Result<(), &'static str> {
    let set = |k| env(k).is_some_and(|v| !v.is_empty());
    if LIVE_VARS.into_iter().any(set) && env("EON_TEST_SANDBOX").is_none_or(|v| v != "1") {
        return Err("refusing to run tests in a live Eon session; use `nix develop -c eon-test`");
    }
    Ok(())
}
/// Panics when live Eon session variables are set outside the test sandbox (`EON_TEST_SANDBOX=1`).
pub fn require_test_sandbox() {
    guard(|k| env::var_os(k)).unwrap_or_else(|msg| panic!("{msg}"));
}
mod test_probe;
pub use test_probe::probe_guard;
/// Polls with adaptive backoff (`1..=25 ms`), passing `remaining` and one final `ZERO` probe.
/// Blocking probes MUST recompute remaining time (`deadline.saturating_duration_since(Instant::now())`)
/// before each blocking op and clamp `remaining.max(Duration::from_millis(1))` or skip blocking
/// I/O at zero (`set_read_timeout` rejects zero). Return `Ok(Err(e))` to abort early on fatal errors.
pub fn poll_until<T, D: fmt::Display>(
    label: &str,
    timeout: Duration,
    probe: impl FnMut(Duration) -> Result<T, D>,
) -> io::Result<T> {
    require_test_sandbox();
    poll_with_clock(None, label, timeout, probe)
}
/// Connects to a Unix socket via `poll_until`, retrying transient errors and failing fast on
/// permanent ones (`PermissionDenied`, paths longer than `sun_path`). `timeout` bounds retry
/// polling (`NotFound`/`ConnectionRefused`), not a `UnixStream::connect` blocked on a full Linux accept queue.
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
    struct Release<'a>(&'a FakeClock);
    impl Drop for Release<'_> {
        fn drop(&mut self) {
            self.0.advance(Duration::MAX);
        }
    }
    #[test]
    fn fake_clock_poll_and_unix_connect() {
        let (s, ms, z) = (Duration::from_secs, Duration::from_millis, Duration::ZERO);
        let (max, clock) = (Duration::MAX, &FakeClock::new(false));
        clock.sleep(z);
        assert_eq!((clock.advance(s(2)), clock.waiters()), (s(2), 0));
        assert!(std::panic::catch_unwind(|| clock.advance_to(s(1))).is_err());
        assert_eq!(clock.wait_for_waiters(1, z).unwrap_err().kind(), TimedOut);
        let (tx, rx) = std::sync::mpsc::channel();
        let done = || rx.recv_timeout(s(5)).unwrap();
        let next = || clock.advance_to_next_waiter();
        thread::scope(|sc| {
            let _rel = Release(clock);
            let p = |x: &std::sync::mpsc::Sender<_>, t, d| (clock.sleep(d), x.send(t).ok());
            let [t1, t2] = [tx.clone(), tx.clone()].map(|x| sc.spawn(move || p(&x, "early", s(3))));
            let t3 = sc.spawn(move || (p(&tx, "late", s(8)), p(&tx, "next", s(4))));
            clock.wait_for_waiters(3, s(5)).unwrap();
            assert_eq!((next(), clock.waiters()), (Some(s(5)), 1));
            assert_eq!((done(), done()), ("early", "early"));
            assert_eq!((t1.join().is_ok(), t2.join().is_ok()), (true, true));
            assert_eq!((next(), done()), (Some(s(10)), "late"));
            clock.wait_for_waiters(1, s(5)).unwrap();
            assert_eq!((next(), clock.waiters()), (Some(s(14)), 0));
            assert_eq!((done(), t3.join().is_ok(), next()), ("next", true, None));
        });
        clock.sleep(s(1));
        assert_eq!((clock.now(), clock.waiters()), (max, 0));
        assert!(clock.wait_for_waiters(0, max).is_ok());
        let (auto, mut tr) = (FakeClock::new(true), Vec::new());
        auto.sleep(s(3600));
        assert_eq!((auto.now(), auto.waiters()), (s(3600), 0));
        let g = poll_with_clock(Some(&auto), "ok", ms(5), |rem| {
            tr.push(((auto.now() - s(3600)).as_millis(), rem.as_millis()));
            (tr.len() == 4).then_some("done").ok_or("wait")
        });
        let exp = [(0, 5), (1, 4), (3, 2), (5, 0)];
        assert_eq!((g.unwrap(), &tr[..]), ("done", &exp[..]));
        let e = poll_with_clock(Some(&auto), "slow", s(60), |_| Err::<(), _>("busy")).unwrap_err();
        let (m, got) = (e.to_string(), (e.kind(), auto.waiters(), auto.now()));
        assert_eq!(got, (TimedOut, 0, s(3660) + ms(5)));
        assert_eq!((m.contains("slow"), m.contains("busy")), (true, true));
        auto.advance_to(max - ms(2));
        let cap = |rem| (assert_eq!(rem, max - auto.now()), Err::<(), _>("max")).1;
        let e = poll_with_clock(Some(&auto), "cap", s(1), cap).unwrap_err();
        assert_eq!((e.kind(), auto.now()), (TimedOut, max));
        let ok = poll_until("ok", z, |_| Ok::<_, &str>(7)).unwrap();
        let ez = poll_until("z", z, |_| Err::<(), _>("no")).unwrap_err();
        assert_eq!((ok, ez.kind()), (7, TimedOut));
        #[cfg(unix)]
        {
            use std::{fs, os::unix::net::UnixListener};
            let (t, fb) = (std::env::temp_dir(), Path::new("/tmp"));
            let dir = if t.as_os_str().len() < 80 { &*t } else { fb };
            let p = dir.join(format!("ets-{}.sock", std::process::id()));
            assert!(p.as_os_str().len() < 104);
            let _ = fs::remove_file(&p);
            let conn = (UnixListener::bind(&p).unwrap(), wait_unix_connect(&p, s(1))).1;
            fs::remove_file(&p).and(conn).unwrap();
            assert_eq!(wait_unix_connect(&p, z).unwrap_err().kind(), TimedOut);
            let long = dir.join(format!("{}.sock", "x".repeat(200)));
            assert_ne!(wait_unix_connect(&long, s(1)).unwrap_err().kind(), TimedOut);
        }
    }
    #[test]
    fn live_session_guard() {
        let g = |xs: &[(&str, &str)]| guard(|k| xs.iter().find(|x| x.0 == k).map(|x| x.1.into()));
        for k in ["EON_TERMINAL", "EON_WINDOW_RUNTIME_DIR", "EON_TAB"] {
            let m = g(&[(k, "1")]).unwrap_err();
            assert!(!m.contains('\n') && m.contains("nix develop -c eon-test"));
            assert!(g(&[(k, "")]).is_ok() && g(&[(k, "1"), ("EON_TEST_SANDBOX", "1")]).is_ok());
        }
        assert!(g(&[("EON_TERMINAL", "1"), ("EON_TEST_SANDBOX", "0")]).is_err() && g(&[]).is_ok());
    }
    #[test]
    fn soak_live_session_guard() {
        let p = || poll_until("ok", Duration::ZERO, |_| Ok::<_, &str>(7)).unwrap();
        probe_guard("tests::soak_live_session_guard", p);
    }
}
