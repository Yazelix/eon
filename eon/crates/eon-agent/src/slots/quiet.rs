//! Fleet/experimental quiet-slot scheduler (Linux-only; hidden from user help).
use super::{Slots, now_ns, private};
use crate::config::QuietConfig;
use crate::launch::{Failure, atomic_write, io_failure};
use crate::run::random;
use private::Access;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const OPEN_GAP_S: u64 = 1_800;
const WINDOW_S: u64 = 7_200;
const CAP_S: u64 = 3_600;
const MAX_MIN: u64 = 60;
const DRAIN_S: u64 = 900;
const FRESH_S: u64 = 86_400;
type Span = (u64, u64);
const KINDS: &str = "tier2-gate tier2-baseline terminals-timing multiplexer-timing \
    frames-measure frames-control floor-timing orbit-timing response-idle-timing";

pub(super) fn has_root(cwd: Option<&str>, roots: &[PathBuf]) -> bool {
    cwd.is_some_and(|c| roots.iter().any(|r| Path::new(c).starts_with(r)))
}

fn base(w: &str) -> &str {
    Path::new(w)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
}

pub(super) fn is_docs_only_check(argv: &[String]) -> bool {
    let Some((exe, rest)) = argv.split_first() else {
        return false;
    };
    match base(exe) {
        "python3" => {
            let tail = if rest.first().is_some_and(|s| s == "-I") {
                &rest[1..]
            } else {
                rest
            };
            tail.first().is_some_and(|s| {
                !s.starts_with('-') && matches!(base(s), "privacy-guard.py" | "size-report.py")
            })
        }
        "review-tier" => {
            matches!(rest.get(0..2), Some([a, b]) if a == "record" && matches!(b.as_str(), "render" | "check"))
        }
        "nix" if rest.first().is_some_and(|s| s == "build") => {
            let (mut it, mut n) = (rest[1..].iter().map(String::as_str), 0);
            while let Some(a) = it.next() {
                if matches!(a, "--no-link" | "-L" | "--print-build-logs") {
                    continue;
                }
                if matches!(a, "--max-jobs" | "-j") && it.next() == Some("0") {
                    continue;
                }
                let ok = a.strip_prefix(".#checks.").and_then(|r| r.split_once('.'));
                if !ok.is_some_and(|(s, k)| !s.is_empty() && k == "lint") {
                    return false;
                }
                n += 1;
            }
            n > 0
        }
        _ => false,
    }
}

pub(super) fn is_landing_job(cwd: Option<&str>, argv: &[String], wt: Option<&Path>) -> bool {
    let in_wt = cwd.is_some_and(|c| {
        wt.is_some_and(|w| Path::new(c).starts_with(w))
            || c.split('/').any(|k| k.starts_with("eon-overseer-land-"))
    });
    let rt = argv.iter().any(|w| base(w) == "review-tier")
        && argv
            .windows(2)
            .any(|w| w[0] == "record" && matches!(w[1].as_str(), "render" | "check"));
    in_wt || rt
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SlotRow {
    start: u64,
    minutes: u64,
    agent: String,
    pane: String,
    state: String,
    priority: String,
    kind: String,
}

impl SlotRow {
    fn parse(line: &str) -> Option<Self> {
        let p: Vec<&str> = line.split_ascii_whitespace().collect();
        if p.len() < 5 {
            return None;
        }
        let is_p = |x: &str| matches!(x, "P0" | "P1" | "P2");
        Some(Self {
            start: p[0].parse().ok()?,
            minutes: p[1].parse().ok()?,
            agent: p[2].into(),
            pane: p[3].into(),
            state: p[4].into(),
            priority: p[5..]
                .iter()
                .copied()
                .find(|&x| is_p(x))
                .unwrap_or("P1")
                .into(),
            kind: p[5..]
                .iter()
                .copied()
                .find(|&x| !is_p(x))
                .unwrap_or("")
                .into(),
        })
    }

    fn format(&self) -> String {
        let (st, m, a, pn, s) = (
            self.start,
            self.minutes,
            &self.agent,
            &self.pane,
            &self.state,
        );
        let mut out = format!("{st} {m} {a} {pn} {s}");
        if matches!(s.as_str(), "queued" | "pending" | "booked") {
            out += &format!(" {}", self.priority);
        }
        if !self.kind.is_empty() {
            out += &format!(" {}", self.kind);
        }
        out
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct HoldRecord {
    schema: u8,
    before: u64,
    until: u64,
    owner: String,
    token: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct GrantRecord {
    schema: u8,
    phase: String,
    id: String,
    agent: String,
    start: u64,
    end: u64,
    pane: String,
    hold: Option<HoldRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notice: Option<String>,
    hold_start: Option<u64>,
    hold_end: Option<u64>,
    ended_at: Option<u64>,
}

fn kind_ok(k: &str) -> bool {
    !k.is_empty() && KINDS.split(' ').any(|x| x == k)
}

fn merge_spans(spans: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut s: Vec<_> = spans.iter().copied().filter(|(a, b)| b > a).collect();
    s.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(s.len());
    for (a, b) in s {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

fn overlap(m: &[(u64, u64)], start: u64, end: u64) -> u64 {
    m.iter()
        .map(|&(s, e)| e.min(end).saturating_sub(s.max(start)))
        .sum()
}

fn open_gap_until(spans: &[(u64, u64)]) -> u64 {
    merge_spans(spans)
        .into_iter()
        .map(|(s, e)| e + (e - s).max(OPEN_GAP_S))
        .max()
        .unwrap_or(0)
}

fn check_policy(
    spans: &[(u64, u64)],
    extra_cap: Option<Span>,
    active: Option<u64>,
    land: bool,
    (start, mins): (u64, u64),
    kind: &str,
    now: u64,
) -> Result<(), (&'static str, Option<u64>)> {
    let (gap, end) = (open_gap_until(spans), start + mins * 60);
    if mins == 0 || mins > MAX_MIN {
        return Err(("duration-exceeds-cap", None));
    }
    if !kind_ok(kind) {
        return Err(("disallowed-work-kind", None));
    }
    if active.is_some_and(|e| e > now) {
        return Err(("active-grant", active));
    }
    if land {
        return Err(("landing-waiting", None));
    }
    if now < gap {
        return Err(("open-gap", Some(gap)));
    }
    let mut all = spans.to_vec();
    all.extend(extra_cap);
    all.push((start, end));
    let m = merge_spans(&all);
    let bad = |t: u64| {
        t > start && t <= end + WINDOW_S && overlap(&m, t.saturating_sub(WINDOW_S), t) > CAP_S
    };
    if m.iter().any(|&(s, e)| bad(e) || bad(s + WINDOW_S)) {
        return Err(("rolling-2h-cap", None));
    }
    Ok(())
}

fn choose(
    rows: &[SlotRow],
    spans: &[(u64, u64)],
    active: Option<u64>,
    land: bool,
    now: u64,
) -> Option<(usize, u64)> {
    if active.is_some_and(|e| e > now) || land || now < open_gap_until(spans) {
        return None;
    }
    let now_min = now - (now % 60);
    let mut ord: Vec<_> = (0..rows.len())
        .filter(|&i| {
            rows[i].state == "queued" || (rows[i].state == "booked" && rows[i].start <= now)
        })
        .collect();
    ord.sort_by_key(|&i| {
        let r = &rows[i];
        (
            r.state != "booked",
            r.start * u64::from(r.state == "booked"),
            &r.priority,
            i,
        )
    });
    for i in ord {
        let r = &rows[i];
        let st = now_min.max(r.start);
        let (end, fl) = (
            st + r.minutes * 60,
            if r.state == "booked" { r.start } else { now },
        );
        let blk = rows
            .iter()
            .any(|o| o.state == "booked" && o.start > fl && end > o.start);
        if !blk && check_policy(spans, None, None, false, (st, r.minutes), &r.kind, now).is_ok() {
            return Some((i, st));
        }
    }
    None
}

fn grant_key(s: u64, m: u64, a: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{s}:{m}:{a}").as_bytes()))
}

fn utc_stamp(ts: u64) -> String {
    let d = OffsetDateTime::from_unix_timestamp(ts as i64).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let (y, m, da) = (d.year(), u8::from(d.month()), d.day());
    let (h, mi, s) = (d.hour(), d.minute(), d.second());
    format!("{y:04}-{m:02}-{da:02}T{h:02}:{mi:02}:{s:02}Z")
}

fn valid_id(a: &str, p: &str) -> bool {
    let a_ok = !a.is_empty()
        && a.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let p_ok = p == "none"
        || p.strip_prefix('p')
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
    a_ok && p_ok
}

fn read_json<T: DeserializeOwned>(p: &Path) -> Result<Option<T>, String> {
    private::read(p, "quiet")
}

fn save_json<T: Serialize>(p: &Path, val: &T) -> Result<(), String> {
    let b = serde_json::to_vec(val).map_err(|e| e.to_string())?;
    atomic_write(p, &b).map_err(|e| e.to_string())
}

fn flock(p: &Path, acc: Access, loose: bool) -> Result<File, String> {
    let l = private::lockfile(p, acc, loose)
        .map_err(|e| e.to_string())?
        .ok_or("lock-unavailable")?;
    l.lock().map_err(|e| e.to_string())?;
    Ok(l)
}

fn jres(c: u8, st: &str, id: &str, end: u64, rsn: &str) -> (u8, Value) {
    (
        c,
        json!({"status": st, "id": id, "end": end, "reason": rsn}),
    )
}

fn jiss(id: &str, end: u64, new: bool) -> (u8, Value) {
    (
        0,
        json!({"status": "issued", "id": id, "end": end, "new": new}),
    )
}

fn read_rows(book: &Path) -> Result<Vec<SlotRow>, String> {
    match fs::read_to_string(book) {
        Ok(t) => Ok(t.lines().filter_map(SlotRow::parse).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_rows(book: &Path, rows: &[SlotRow]) -> Result<(), String> {
    let body: String = rows.iter().map(|r| format!("{}\n", r.format())).collect();
    atomic_write(book, body.as_bytes()).map_err(|e| e.to_string())
}

struct Ctx<'a> {
    root: &'a Path,
    cfg: &'a QuietConfig,
    now: u64,
}

impl Ctx<'_> {
    fn lock(&self) -> Result<File, String> {
        for rel in ["boat-state", "boat-state/slots", "boat-state/slots/queue"] {
            private::check(&self.root.join(rel), "admission")?;
        }
        flock(
            &self.root.join("boat-state/slots/queue/.lock"),
            Access::Read,
            false,
        )
    }

    fn state_dir(&self) -> Result<PathBuf, String> {
        let q = self.root.join("heavy-read-state/quiet");
        for d in [
            self.root.join("heavy-read-state"),
            q.clone(),
            q.join("grants"),
        ] {
            private::directory(&d, "quiet")?;
        }
        Ok(q)
    }

    fn expired(&self, r: &GrantRecord) -> bool {
        self.now >= r.hold_start.unwrap_or(r.start) + DRAIN_S || self.now >= r.end
    }

    fn read_until(&self) -> Result<u64, String> {
        let p = self.root.join("quiet-until");
        let Some(f) =
            private::lockfile(&p, Access::Read, true).map_err(|_| "unsafe-quiet-policy")?
        else {
            return Ok(0);
        };
        let mut s = String::new();
        f.take(65)
            .read_to_string(&mut s)
            .map_err(|e| e.to_string())?;
        let t = s.trim();
        if s.len() <= 64 && !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
            return t.parse().map_err(|_| "invalid-quiet-policy".into());
        }
        Err(if s.len() > 64 {
            "unsafe-quiet-policy"
        } else {
            "invalid-quiet-policy"
        }
        .into())
    }

    fn write_hold(&self, hp: &Path, rec: &HoldRecord) -> Result<(), String> {
        save_json(hp, rec)?;
        let txt = format!("{}\n", rec.until);
        atomic_write(&self.root.join("quiet-until"), txt.as_bytes()).map_err(|e| e.to_string())
    }

    fn extend_hold(&self, until: u64, owner: &str) -> Result<HoldRecord, String> {
        if owner.is_empty() {
            return Err("invalid-quiet-hold".into());
        }
        let (cur, hp) = (self.read_until()?, self.state_dir()?.join("hold.json"));
        let prev: Option<HoldRecord> = read_json(&hp)?;
        if until <= cur {
            if let Some(mut p) = prev.filter(|p| p.owner != "released" && p.until == cur) {
                if until > p.before {
                    p.before = until;
                    save_json(&hp, &p)?;
                }
                return Ok(HoldRecord {
                    token: String::new(),
                    ..p
                });
            }
            return Ok(HoldRecord {
                schema: 1,
                before: cur,
                until: cur,
                owner: "preserved".into(),
                token: String::new(),
            });
        }
        let before = prev
            .filter(|p| p.owner == "released" && p.until == cur)
            .map_or(cur, |p| p.before);
        let rec = HoldRecord {
            schema: 1,
            before,
            until,
            owner: owner.into(),
            token: random().map_err(|e| e.1)?,
        };
        self.write_hold(&hp, &rec)?;
        Ok(rec)
    }

    fn restore_hold(&self, owned: &HoldRecord) -> Result<(), String> {
        let hp = self.state_dir()?.join("hold.json");
        let Some(mut cur): Option<HoldRecord> = read_json(&hp)? else {
            return Ok(());
        };
        let ok = cur.token == owned.token && cur.owner == owned.owner && cur.until == owned.until;
        if ok && self.read_until()? == owned.until {
            let back = cur.before.max(owned.before);
            (cur.before, cur.until, cur.owner, cur.token) =
                (back, back, "released".into(), random().map_err(|e| e.1)?);
            self.write_hold(&hp, &cur)?;
        }
        Ok(())
    }

    fn open_inbox(&self, agent: &str) -> Result<File, String> {
        let p = self
            .root
            .parent()
            .unwrap_or(self.root)
            .join(format!("{agent}-work/INBOX.md"));
        let mut o = OpenOptions::new();
        o.read(true)
            .append(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let f = o.open(&p).map_err(|e| format!("inbox-open: {e}"))?;
        let m = f.metadata().map_err(|e| e.to_string())?;
        if !m.is_file() || m.uid() != rustix::process::geteuid().as_raw() {
            return Err("unsafe-notice-file".into());
        }
        Ok(f)
    }

    fn recover_active(&self, st: &Path) -> Result<(), String> {
        let ap = st.join("active.json");
        let Some(act): Option<GrantRecord> = read_json(&ap)? else {
            return Ok(());
        };
        let p = st.join("grants").join(&act.id);
        let mut rec: GrantRecord = read_json(&p)?.unwrap_or_else(|| act.clone());
        if rec.phase == "publishing" || act.phase == "publishing" {
            let mut text = String::new();
            let has = rec.phase == "issued" || {
                self.open_inbox(&rec.agent)?
                    .read_to_string(&mut text)
                    .map_err(|e| format!("inbox-read: {e}"))?;
                text.contains(&format!("[quiet-grant:{}]", rec.id))
            };
            if has {
                rec.phase = "issued".into();
                save_json(&p, &rec)?;
                save_json(&ap, &rec)?;
            } else {
                self.finish_grant(&p, &mut rec, "expired")?;
            }
        } else if rec.phase == "waiting" && self.expired(&rec) {
            self.finish_grant(&p, &mut rec, "expired")?;
        }
        Ok(())
    }

    fn find_grant(&self, st: &Path, r: &SlotRow) -> Result<Option<(PathBuf, GrantRecord)>, String> {
        let gdir = st.join("grants");
        let p = gdir.join(grant_key(r.start, r.minutes, &r.agent));
        if let Some(rec) = read_json::<GrantRecord>(&p)? {
            return Ok(Some((p, rec)));
        }
        let end = r.start + r.minutes * 60;
        for e in fs::read_dir(&gdir).map_err(|e| e.to_string())?.flatten() {
            if e.file_type().is_ok_and(|t| t.is_file())
                && let Ok(Some(g)) = read_json::<GrantRecord>(&e.path())
                && g.start == r.start
                && g.end == end
                && g.agent == r.agent
            {
                return Ok(Some((e.path(), g)));
            }
        }
        Ok(None)
    }

    fn finish_grant(&self, path: &Path, rec: &mut GrantRecord, phase: &str) -> Result<(), String> {
        if let Some(h) = &rec.hold {
            self.restore_hold(h)?;
        }
        (rec.phase, rec.hold_end) = (phase.into(), Some(self.now));
        if phase == "ended" {
            rec.ended_at = Some(self.now);
        }
        save_json(path, rec)?;
        let ap = self.state_dir()?.join("active.json");
        if read_json::<GrantRecord>(&ap)?.is_some_and(|a| a.id == rec.id) {
            let mut a = rec.clone();
            if phase == "ended" {
                a.end = self.now.min(rec.end);
            }
            save_json(&ap, &a)?;
        }
        Ok(())
    }

    fn spans_and_active(
        &self,
        skip: Option<&str>,
    ) -> Result<(Vec<Span>, Option<GrantRecord>), String> {
        let st = self.state_dir()?;
        let active: Option<GrantRecord> = read_json(&st.join("active.json"))?;
        let (mut seen, mut out) = (HashSet::new(), Vec::new());
        for e in fs::read_dir(st.join("grants"))
            .map_err(|e| e.to_string())?
            .flatten()
        {
            if !e.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(Some(g)) = read_json::<GrantRecord>(&e.path()) else {
                continue;
            };
            let skip_w = g.phase == "waiting"
                && active.as_ref().is_some_and(|a| a.id == g.id)
                && skip.is_some();
            if skip != Some(g.id.as_str()) && !skip_w {
                let s0 = g.hold_start.unwrap_or(g.start);
                let sp = match g.phase.as_str() {
                    "waiting" => Some((s0, g.end.min(s0 + DRAIN_S).max(self.now.min(g.end)))),
                    "issued" | "publishing" => Some((s0.min(g.start), g.end)),
                    "ended" => Some((
                        s0.min(g.start),
                        g.ended_at.or(g.hold_end).unwrap_or(g.end).min(g.end),
                    )),
                    "expired" | "refused" | "abandoned" => g.hold_start.zip(g.hold_end),
                    _ => None,
                };
                out.extend(sp.filter(|(s, e)| e > s));
            }
            seen.insert((g.start, g.end, g.agent));
        }
        for r in read_rows(&self.root.join("quiet-slots.txt")).unwrap_or_default() {
            let end = r.start + r.minutes * 60;
            if r.state == "granted" && !seen.contains(&(r.start, end, r.agent)) {
                out.push((r.start, end));
            }
        }
        Ok((out, active))
    }

    /// Single authoritative landing-detector source: `landing-timing.tsv`.
    fn landing_waiting(&self) -> bool {
        let tsv = fs::read_to_string(self.root.join("landing-timing.tsv")).unwrap_or_default();
        let ts = |s: &str| {
            let n = if s.len() == 17 && s.ends_with('Z') {
                format!("{}:00Z", &s[..16])
            } else {
                s.into()
            };
            u64::try_from(OffsetDateTime::parse(&n, &Rfc3339).ok()?.unix_timestamp()).ok()
        };
        tsv.lines().skip(1).any(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            c.len() >= 7
                && c[4].trim().is_empty()
                && c[5].trim().is_empty()
                && c.get(7).is_none_or(|s| s.trim().is_empty())
                && [c[2].trim(), c[3].trim()]
                    .into_iter()
                    .filter_map(ts)
                    .max()
                    .is_some_and(|t| self.now.saturating_sub(t) < FRESH_S)
        })
    }

    fn wake(&self, pane: &str) {
        if let Some([cmd, args @ ..]) = self.cfg.wake_command.as_deref()
            && pane != "none"
        {
            let a: Vec<_> = args.iter().map(|w| w.replace("{pane}", pane)).collect();
            let _ = Command::new(cmd)
                .args(a)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    fn execute_grant(
        &self,
        minutes: u64,
        agent: &str,
        pane: &str,
        kind: &str,
        booked: Option<u64>,
        drain_fn: impl FnOnce() -> Result<Option<String>, String>,
    ) -> Result<(u8, Value), String> {
        if !valid_id(agent, pane) {
            return Err("invalid-quiet-grant".into());
        }
        let st = self.state_dir()?;
        let (ap, gpath) = (st.join("active.json"), |id: &str| {
            st.join("grants").join(id)
        });
        let (key, path, end, fence) = {
            let (_g, land) = (self.lock()?, self.landing_waiting());
            self.recover_active(&st)?;
            let active: Option<GrantRecord> = read_json(&ap)?;
            let retry_s = active
                .as_ref()
                .filter(|a| a.agent == agent && a.end > self.now && a.phase == "waiting")
                .map(|a| a.start);
            let start = booked.or(retry_s).unwrap_or(self.now);
            let (end, key) = (start + minutes * 60, grant_key(start, minutes, agent));
            let path = gpath(&key);
            let cur: Option<GrantRecord> = read_json(&path)?;
            if let Some(r) = cur.as_ref() {
                if r.phase == "issued" {
                    return Ok(jiss(&r.id, r.end, false));
                }
                if r.phase != "waiting" {
                    let c = if r.phase == "refused" { 4 } else { 3 };
                    return Ok(jres(c, &r.phase, &r.id, r.end, "terminal"));
                }
            }
            let (spans, _) = self.spans_and_active(Some(&key))?;
            let act_end = active
                .as_ref()
                .filter(|a| a.id != key && a.phase == "issued" && a.end > self.now)
                .map(|a| a.end);
            let prev_drain = active
                .as_ref()
                .filter(|a| a.id != key && a.phase == "waiting")
                .map(|a| (a.hold_start.unwrap_or(a.start), self.now))
                .filter(|(s, e)| e > s);
            if cur.as_ref().is_none_or(|r| r.phase != "waiting")
                && let Err((r, ra)) = check_policy(
                    &spans,
                    prev_drain,
                    act_end,
                    land,
                    (start, minutes),
                    kind,
                    self.now,
                )
            {
                return Ok((
                    4,
                    json!({"status": "refused", "reason": r, "retry_after": ra}),
                ));
            }
            if let Some(a) = active
                .as_ref()
                .filter(|a| a.id != key && a.phase == "waiting")
            {
                let p = gpath(&a.id);
                if let Some(mut ar) = read_json::<GrantRecord>(&p)? {
                    self.finish_grant(&p, &mut ar, "expired")?;
                }
            }
            if let Some(mut r) = cur.filter(|r| r.phase == "waiting") {
                if land || self.expired(&r) {
                    self.finish_grant(&path, &mut r, "expired")?;
                    return Ok(if land {
                        jres(4, "refused", &key, end, "landing-waiting")
                    } else {
                        jres(3, "expired", &key, end, "drain-expired")
                    });
                }
            } else {
                let hold = Some(self.extend_hold(end, &key)?);
                let r = GrantRecord {
                    schema: 1,
                    phase: "waiting".into(),
                    id: key.clone(),
                    agent: agent.into(),
                    start,
                    end,
                    pane: pane.into(),
                    hold,
                    hold_start: Some(self.now),
                    ..Default::default()
                };
                save_json(&path, &r)?;
                save_json(&ap, &r)?;
            }
            let fence = self.read_until()?;
            if fence < end {
                return Ok(jres(2, "unknown", &key, end, "quiet-fence-changed"));
            }
            (key, path, end, fence)
        };
        match drain_fn() {
            Ok(None) => {}
            Ok(Some(r)) => return Ok(jres(1, "busy", &key, end, &r)),
            Err(r) => return Ok(jres(2, "unknown", &key, end, &r)),
        }
        let out = {
            let (_g, land) = (self.lock()?, self.landing_waiting());
            self.recover_active(&st)?;
            let Some(mut rec): Option<GrantRecord> = read_json(&path)? else {
                return Ok(jres(3, "expired", &key, end, "missing"));
            };
            if rec.phase == "issued" {
                return Ok(jiss(&key, end, false));
            }
            if rec.phase != "waiting" {
                let c = if rec.phase == "refused" { 4 } else { 3 };
                return Ok(jres(c, &rec.phase, &key, end, "terminal"));
            }
            let (active, cur_f): (Option<GrantRecord>, u64) = (read_json(&ap)?, self.read_until()?);
            let stale = active.as_ref().is_none_or(|a| a.id != key)
                || self.expired(&rec)
                || self.now >= cur_f.min(end);
            let fail = if land {
                Some((4, "refused", "landing-waiting"))
            } else if cur_f < fence {
                Some((2, "unknown", "quiet-fence-changed"))
            } else if stale {
                Some((3, "expired", "drain-expired"))
            } else {
                None
            };
            if let Some((c, s, r)) = fail {
                self.finish_grant(&path, &mut rec, "expired")?;
                return Ok(jres(c, s, &key, end, r));
            }
            let (st_s, until, rd) = (utc_stamp(self.now), utc_stamp(end), self.root.display());
            let tag = format!("[quiet-grant:{key}]");
            let notice = format!(
                "{st_s} eon-lead: Quiet window granted: start={st_s} expiry={until}. Queue timed runs with HEAVY_QUIET_EXEMPT=1 bash {rd}/heavy.sh; write QUIET DONE to STATUS.md. {tag}"
            );
            let mut inbox = match self.open_inbox(agent) {
                Ok(f) => f,
                Err(err) => {
                    self.finish_grant(&path, &mut rec, "refused")?;
                    return Ok(jres(4, "refused", &key, end, &err));
                }
            };
            let mut text = String::new();
            if let Err(e) = inbox.read_to_string(&mut text) {
                self.finish_grant(&path, &mut rec, "refused")?;
                return Ok(jres(4, "refused", &key, end, &format!("inbox-read: {e}")));
            }
            let already = text.contains(&tag);
            rec.notice = Some(notice.clone());
            if !already {
                rec.phase = "publishing".into();
                save_json(&path, &rec)?;
                save_json(&ap, &rec)?;
                if let Err(e) = writeln!(inbox, "{notice}") {
                    self.finish_grant(&path, &mut rec, "refused")?;
                    return Ok(jres(4, "refused", &key, end, &format!("inbox-write: {e}")));
                }
            }
            rec.phase = "issued".into();
            save_json(&path, &rec)?;
            save_json(&ap, &rec)?;
            jiss(&key, end, !already)
        };
        if out.0 == 0 && out.1["new"] == true {
            self.wake(pane);
        }
        Ok(out)
    }

    fn end_grant(&self, agent: &str, pane: Option<&str>) -> Result<bool, String> {
        let ended = {
            let (_g, st) = (self.lock()?, self.state_dir()?);
            self.recover_active(&st)?;
            let act = read_json::<GrantRecord>(&st.join("active.json"))?
                .filter(|a| a.agent == agent)
                .ok_or("quiet-grant-owner-mismatch")?;
            let path = st.join("grants").join(&act.id);
            let mut rec: GrantRecord = read_json(&path)?.ok_or("missing-quiet-grant-record")?;
            if matches!(
                rec.phase.as_str(),
                "ended" | "expired" | "refused" | "abandoned"
            ) {
                return Ok(false);
            }
            let issued = rec.phase == "issued";
            self.finish_grant(&path, &mut rec, "ended")?;
            if issued && let Ok(mut f) = self.open_inbox(agent) {
                let (tag, mut text) = (format!("[quiet-ended:{}]", rec.id), String::new());
                let _ = f.read_to_string(&mut text);
                if !text.contains(&tag) {
                    let _ = writeln!(
                        f,
                        "Quiet window ended; heavy.sh respects remaining holds. {tag}"
                    );
                }
            }
            issued.then(|| pane.unwrap_or(&rec.pane).to_string())
        };
        if let Some(p) = &ended {
            self.wake(p);
        }
        Ok(ended.is_some())
    }

    /// Exposes the duty-cycle breach numbers required by Acceptance #3 (meta watcher).
    fn duty_state(&self) -> Result<Value, String> {
        let (spans, active) = self.spans_and_active(None)?;
        let (gap, land) = (open_gap_until(&spans), self.landing_waiting());
        let roll = overlap(
            &merge_spans(&spans),
            self.now.saturating_sub(WINDOW_S),
            self.now,
        );
        let act = active.is_some_and(|a| {
            matches!(a.phase.as_str(), "issued" | "publishing") && a.end > self.now
        });
        let blocked = if act {
            Some("active-grant")
        } else if land {
            Some("landing-waiting")
        } else if self.now < gap {
            Some("open-gap")
        } else if roll >= CAP_S {
            Some("rolling-2h-cap")
        } else {
            None
        };
        let val = json!({
            "schema": 1, "fleet_root": self.root.to_string_lossy(), "now": self.now,
            "rolling_2h_quiet_s": roll, "rolling_2h_share": roll as f64 / WINDOW_S as f64, "cap_share": 0.5,
            "open_gap_until": gap, "in_open_gap": self.now < gap, "landing_waiting": land, "blocked_reason": blocked,
        });
        let _ = save_json(&self.state_dir()?.join("duty-state.json"), &val);
        Ok(val)
    }

    fn tick(
        &self,
        drain_fn: impl FnOnce() -> Result<Option<String>, String>,
    ) -> Result<(), String> {
        let _bl = flock(&self.root.join("quiet-slots.lock"), Access::Create, true)?;
        let book = self.root.join("quiet-slots.txt");
        let mut rows = read_rows(&book)?;
        let dirty = {
            let (_g, st) = (self.lock()?, self.state_dir()?);
            self.recover_active(&st)?;
            let active: Option<GrantRecord> = read_json(&st.join("active.json"))?;
            let mut dirty = false;
            for r in rows.iter_mut().filter(|r| r.state == "pending") {
                let next = if let Some((p, mut rec)) = self.find_grant(&st, r)? {
                    let sup = active
                        .as_ref()
                        .is_some_and(|a| a.id != rec.id && a.end > self.now);
                    match rec.phase.as_str() {
                        "waiting" if self.expired(&rec) || sup => {
                            self.finish_grant(&p, &mut rec, "expired")?;
                            Some("expired")
                        }
                        "issued" | "ended" => Some("granted"),
                        "refused" => Some("refused"),
                        "expired" | "abandoned" => Some("expired"),
                        _ => None,
                    }
                } else {
                    (self.now >= r.start + DRAIN_S).then_some("expired")
                };
                if let Some(s) = next {
                    (r.state, dirty) = (s.into(), true);
                }
            }
            dirty
        };
        if dirty {
            save_rows(&book, &rows)?;
        }
        let (spans, active) = self.spans_and_active(None)?;
        let act_end = active
            .filter(|a| a.phase == "issued" && a.end > self.now)
            .map(|a| a.end);
        let picked = rows
            .iter()
            .position(|r| r.state == "pending")
            .map(|i| (i, rows[i].start))
            .or_else(|| choose(&rows, &spans, act_end, self.landing_waiting(), self.now));
        if let Some((i, start)) = picked {
            if rows[i].state != "pending" {
                (rows[i].start, rows[i].state) = (start, "pending".into());
                save_rows(&book, &rows)?;
            }
            let r = &rows[i];
            let (code, _) =
                self.execute_grant(r.minutes, &r.agent, &r.pane, &r.kind, Some(start), drain_fn)?;
            let next = match code {
                0 => "granted",
                3 => "expired",
                4 => "refused",
                _ => "",
            };
            if !next.is_empty() {
                rows[i].state = next.into();
                save_rows(&book, &rows)?;
            }
        }
        let _ = self.duty_state()?;
        Ok(())
    }
}

pub(super) fn run(slots: &Slots<'_>, args: &[String]) -> Result<u8, Failure> {
    let (sub, rest) = args
        .split_first()
        .ok_or_else(|| (2, "usage: slot quiet <subcommand>".into()))?;
    let (mut pos, mut kind, mut prio, mut booked, mut once) = (Vec::new(), None, "P1", None, false);
    let mut it = rest.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "--kind" => kind = it.next(),
            "--priority" => prio = it.next().unwrap_or("P1"),
            "--booked-start" => booked = it.next().and_then(|s| s.parse().ok()),
            "--once" => once = true,
            "--json" => {}
            _ => pos.push(a),
        }
    }
    let sc = slots.config;
    let root = sc
        .quiet
        .fleet_state_dir
        .as_ref()
        .or(sc.legacy_dir.as_ref())
        .ok_or_else(|| (2, "set fleet_state_dir or legacy_dir".into()))?;
    let mut ctx = Ctx {
        root,
        cfg: &sc.quiet,
        now: now_ns() / super::SECOND,
    };
    let err = |e: String| (2, e);
    let num = |s: &str| s.parse::<u64>().map_err(|_| (2, "invalid number".into()));
    match (sub.as_str(), pos.as_slice(), kind) {
        ("book", [a, p, m], Some(k)) => {
            let mins = num(m)?;
            let ok = valid_id(a, p)
                && (1..=MAX_MIN).contains(&mins)
                && matches!(prio, "P0" | "P1" | "P2")
                && kind_ok(k);
            if !ok {
                return Err((2, "invalid booking or disallowed work kind".into()));
            }
            let _l = flock(&root.join("quiet-slots.lock"), Access::Create, true).map_err(err)?;
            let book = root.join("quiet-slots.txt");
            let mut rows = read_rows(&book).map_err(err)?;
            rows.push(SlotRow {
                start: ctx.now,
                minutes: mins,
                agent: (*a).into(),
                pane: (*p).into(),
                state: "queued".into(),
                priority: prio.into(),
                kind: k.into(),
            });
            save_rows(&book, &rows).map_err(err)?;
            println!("queued {a} ({p}) {prio} {k} {mins}m");
            Ok(0)
        }
        ("list", [], None) => {
            for r in read_rows(&root.join("quiet-slots.txt")).map_err(err)? {
                println!(
                    "{} {:>3}m {} ({}) {} {}",
                    utc_stamp(r.start),
                    r.minutes,
                    r.agent,
                    r.pane,
                    r.state,
                    r.kind
                );
            }
            Ok(0)
        }
        ("run", [], None) => loop {
            ctx.now = now_ns() / super::SECOND;
            ctx.tick(|| slots.observe_drain()).map_err(err)?;
            if once {
                return Ok(0);
            }
            std::thread::sleep(Duration::from_secs(30));
        },
        ("grant", [m, a, p], Some(k)) => {
            let (c, v) = ctx
                .execute_grant(num(m)?, a, p, k, booked, || slots.observe_drain())
                .map_err(err)?;
            println!("{v}");
            Ok(c)
        }
        ("end", [a, rest @ ..], None) => {
            ctx.end_grant(a, rest.first().copied()).map_err(err)?;
            Ok(0)
        }
        ("hold", [u, o], None) => {
            let _g = ctx.lock().map_err(err)?;
            let h = ctx.extend_hold(num(u)?, o).map_err(err)?;
            println!("{}", serde_json::to_string(&h).map_err(io_failure)?);
            Ok(0)
        }
        ("status", [], None) => {
            println!("{}", ctx.duty_state().map_err(err)?);
            Ok(0)
        }
        _ => Err((2, format!("invalid slot quiet arguments: {sub}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let td = tempfile::tempdir().unwrap();
        let (root, q) = (
            td.path().join("eon-overseer"),
            td.path().join("eon-overseer/boat-state/slots/queue"),
        );
        fs::create_dir_all(&q).unwrap();
        for d in [
            &root,
            &root.join("boat-state"),
            &root.join("boat-state/slots"),
            &q,
        ] {
            fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(q.join(".lock"), b"").unwrap();
        fs::set_permissions(q.join(".lock"), fs::Permissions::from_mode(0o600)).unwrap();
        for a in ["agent-a", "agent-b"] {
            let w = td.path().join(format!("{a}-work"));
            fs::create_dir_all(&w).unwrap();
            fs::write(w.join("INBOX.md"), "").unwrap();
        }
        (td, root)
    }

    fn row(start: u64, minutes: u64, agent: &str) -> SlotRow {
        SlotRow {
            start,
            minutes,
            agent: agent.into(),
            pane: "p1".into(),
            state: "queued".into(),
            priority: "P1".into(),
            kind: "tier2-gate".into(),
        }
    }

    fn ws(s: &str) -> Vec<String> {
        s.split_whitespace().map(Into::into).collect()
    }

    fn cx<'a>(root: &'a Path, cfg: &'a QuietConfig, now: u64) -> Ctx<'a> {
        Ctx { root, cfg, now }
    }

    fn mk_ticket(q: u64, class: &str, cwd: &str, cmd: &str) -> super::super::Ticket {
        let mut t = super::super::tests::ticket(q, class, cwd);
        t.argv = ws(cmd);
        t
    }

    fn read_act(root: &Path) -> GrantRecord {
        read_json(&root.join("heavy-read-state/quiet/active.json"))
            .unwrap()
            .unwrap()
    }

    fn set_phase(root: &Path, id: &str, phase: &str) {
        let gp = root.join("heavy-read-state/quiet/grants").join(id);
        let mut rec: GrantRecord = read_json(&gp).unwrap().unwrap();
        rec.phase = phase.into();
        save_json(&gp, &rec).unwrap();
        save_json(&root.join("heavy-read-state/quiet/active.json"), &rec).unwrap();
    }

    fn mk_grant(id: &str, phase: &str, agent: &str, start: u64, end: u64) -> GrantRecord {
        GrantRecord {
            schema: 1,
            phase: phase.into(),
            id: id.into(),
            agent: agent.into(),
            start,
            end,
            pane: "p1".into(),
            ..Default::default()
        }
    }

    fn add_land(root: &Path, bead: &str, ts: u64) {
        fs::write(
            root.join("landing-timing.tsv"),
            format!(
                "b\tt\tr\tp\tg\tu\tf\tk\tn\n{bead}\thigh\t{}\t\t\t\t\t\t\n",
                utc_stamp(ts)
            ),
        )
        .unwrap();
    }

    fn rows_of(root: &Path) -> Vec<SlotRow> {
        read_rows(&root.join("quiet-slots.txt")).unwrap()
    }

    impl Ctx<'_> {
        fn ok(&self, m: u64, a: &str, bs: u64) -> (u8, Value) {
            self.execute_grant(m, a, "p1", "tier2-gate", Some(bs), || Ok(None))
                .unwrap()
        }
        fn busy(&self, m: u64, a: &str, bs: u64) -> (u8, Value) {
            self.execute_grant(m, a, "p1", "tier2-gate", Some(bs), || Ok(Some("h".into())))
                .unwrap()
        }
        fn tk(&self) {
            self.tick(|| Ok(None)).unwrap();
        }
        fn ru(&self) -> u64 {
            self.read_until().unwrap()
        }
    }

    #[test]
    fn rules_1_2_3_open_gap_landing_first_and_rolling_2h_cap() {
        let t0 = 1_796_360_040;
        let (q, q30) = (vec![row(t0, 20, "b")], vec![row(t0, 30, "b")]);
        let (s40, s15, s45) = ([(t0, t0 + 2400)], [(t0, t0 + 900)], [(t0, t0 + 2700)]);
        for (rows, sp, land, t, want) in [
            (&q, &s40[..], false, t0 + 2400, None),
            (&q, &s40[..], false, t0 + 4799, None),
            (&q, &s40[..], false, t0 + 4800, Some((0, t0 + 4800))),
            (&q, &s15[..], false, t0 + 2640, None),
            (&q, &s15[..], false, t0 + 2700, Some((0, t0 + 2700))),
            (&q, &s40[..], true, t0 + 7200, None),
            (&q30, &s45[..], false, t0 + 5400, None),
            (&q30, &s45[..], false, t0 + 6300, Some((0, t0 + 6300))),
        ] {
            assert_eq!(choose(rows, sp, None, land, t), want);
        }
    }

    #[test]
    fn rule_4_docs_only_allowlist_and_landing_priority() {
        for ok in [
            "python3 -I /o/privacy-guard.py a",
            "python3 /o/size-report.py diff",
            "/bin/review-tier record check",
            "nix build --no-link .#checks.x86_64-linux.lint",
            "nix build -L --max-jobs 0 .#checks.aarch64-darwin.lint",
        ] {
            assert!(is_docs_only_check(&ws(ok)), "{ok}");
        }
        for bad in [
            "nix build --no-link .#checks.x86_64-linux.unsafe-policy",
            "nix build --no-link .#checks.x86_64-linux.orbit-governance",
            "nix develop -c cargo run -- review-tier record check",
            "cargo test",
            "nix build .#default",
            "bash -c true",
            "python3 -c 1",
        ] {
            assert!(!is_docs_only_check(&ws(bad)), "{bad}");
        }
        assert!(is_landing_job(
            Some("/tmp/x"),
            &ws("cargo run -p review-tier -- record check"),
            None
        ));
    }

    #[test]
    fn rule_5_booking_guard_and_zero_bypass_direct_grant() {
        let (_td, root) = setup();
        let (cfg, now) = (QuietConfig::default(), 1_796_370_000);
        let mut sc = crate::config::SlotConfig::default();
        sc.quiet.fleet_state_dir = Some(root.clone());
        let slots = Slots {
            config: &sc,
            config_file: None,
            program: "rota",
            reinvoke: &[],
            route: None,
            root: PathBuf::new(),
            queue: PathBuf::new(),
            warned: HashSet::new(),
        };
        assert!(run(&slots, &ws("book agent-a p1 30 --kind tier2-gate")).is_ok());
        for bad in [
            "book agent-a p1 30 --kind loaded-repro",
            "book agent-a p1 30 --kind memory-check",
            "book agent-a p1 61 --kind tier2-gate",
        ] {
            assert!(run(&slots, &ws(bad)).is_err());
        }
        let c = |t| cx(&root, &cfg, t);
        let bad_k = c(now)
            .execute_grant(30, "agent-a", "p1", "loaded-repro", Some(now), || Ok(None))
            .unwrap();
        assert_eq!((bad_k.0, c(now).ok(45, "agent-a", now).0), (4, 0));
        c(now + 2700).end_grant("agent-a", Some("p1")).unwrap();
        assert_eq!(
            c(now + 3600).ok(20, "agent-b", now + 3600).1["reason"],
            "open-gap"
        );
        assert_eq!(
            c(now + 5400).ok(30, "agent-b", now + 5400).1["reason"],
            "rolling-2h-cap"
        );
        add_land(&root, "eon-test1", now + 10_740);
        assert_eq!(
            c(now + 10_800).ok(20, "agent-b", now + 10_800).1["reason"],
            "landing-waiting"
        );
        assert_eq!(c(now).ru(), 0);
    }

    #[test]
    fn rule_6_leftover_hold_supersession_drain_accounting_and_phase2_abort() {
        let (_td, root) = setup();
        let (cfg, t0) = (QuietConfig::default(), 1_796_390_000);
        let c = |t| cx(&root, &cfg, t);
        assert_eq!(c(t0).busy(55, "agent-a", t0).0, 1);
        assert_eq!(c(t0 + 240).ok(40, "agent-b", t0 + 240).0, 0);
        c(t0 + 1800).end_grant("agent-b", Some("p1")).unwrap();
        assert_eq!(c(t0 + 1800).ru(), 0);
        let (_td2, r2) = setup();
        let c2 = |t| cx(&r2, &cfg, t);
        assert_eq!(
            (
                c2(t0).busy(30, "agent-a", t0).0,
                c2(t0 + 900).ok(30, "agent-a", t0).0
            ),
            (1, 3)
        );
        let ds = c2(t0 + 900).duty_state().unwrap();
        assert_eq!(
            (&ds["rolling_2h_quiet_s"], &ds["open_gap_until"]),
            (&json!(900), &json!(t0 + 2700))
        );
        let (_td3, r3) = setup();
        let c3 = cx(&r3, &cfg, t0);
        let (ca, va) = c3
            .execute_grant(30, "agent-a", "p1", "tier2-gate", Some(t0), || {
                add_land(&r3, "eon-race", t0);
                Ok(None)
            })
            .unwrap();
        assert_eq!(
            (ca, va["reason"].as_str(), c3.ru()),
            (4, Some("landing-waiting"), 0)
        );
    }

    #[test]
    fn quarry_busy_slot_not_overlapped_or_rebooked_by_mistake() {
        let (_td, root) = setup();
        let (cfg, now) = (QuietConfig::default(), 1_796_380_000);
        let c = |t| cx(&root, &cfg, t);
        save_rows(&root.join("quiet-slots.txt"), &[row(now, 20, "agent-a")]).unwrap();
        c(now).tick(|| Ok(Some("held-slot-1".into()))).unwrap();
        assert_eq!(rows_of(&root)[0].state, "pending");
        let inbox =
            fs::read_to_string(root.parent().unwrap().join("agent-a-work/INBOX.md")).unwrap();
        assert!(!inbox.contains("granted"));
        c(now + 60).tk();
        let rows = rows_of(&root);
        assert_eq!((rows.len(), rows[0].state.as_str()), (1, "granted"));
        c(now + 600).tk();
        assert_eq!(rows_of(&root).len(), 1);
    }

    #[test]
    fn dec_4_multi_log_replay_holds_duty_cycle_and_never_delays_eon_wta9f() {
        let (_td, root) = setup();
        let (cfg, ws_t, we_t) = (QuietConfig::default(), 1_796_374_800u64, 1_796_394_600u64);
        let mut sc = crate::config::SlotConfig::default();
        sc.quiet.fleet_state_dir = Some(root.clone());
        let reqs = [
            (1_796_376_600, 35, "agent-a"),
            (1_796_379_000, 45, "agent-b"),
            (1_796_384_160, 25, "agent-a"),
            (1_796_385_660, 40, "agent-b"),
            (1_796_388_720, 35, "agent-a"),
            (1_796_390_820, 55, "agent-b"),
            (1_796_394_120, 40, "agent-a"),
            (1_796_394_840, 35, "agent-b"),
        ];
        let lands = [
            ("eon-zujqn", 1_796_375_940, 1_796_376_180),
            ("eon-4zh96", 1_796_381_220, 1_796_381_460),
        ];
        let (mut open_admits, mut quiet_docs_ok) = (0usize, 0usize);
        let builder = mk_ticket(1, "run", "/work/eon-builder", "cargo test");
        let docs = mk_ticket(
            2,
            "nix",
            "/work/eon-overseer-land-1",
            "nix build --no-link .#checks.x86_64-linux.lint",
        );
        let has_slot = |rk: &[super::super::Ranked<'_>], q| {
            !rk.iter()
                .find(|r| r.ticket.queued_ns == q)
                .unwrap()
                .slots
                .is_empty()
        };
        for t in (ws_t..=we_t).step_by(60) {
            let mut rows = rows_of(&root);
            for &(s, m, a) in &reqs {
                if s >= t.saturating_sub(59) && s <= t {
                    rows.push(row(s, m, a));
                }
            }
            save_rows(&root.join("quiet-slots.txt"), &rows).unwrap();
            let mut tsv = String::from("b\tt\tr\tp\tg\tu\tf\tk\tn\n");
            for &(b, s, g) in &lands {
                if t >= s {
                    let gs = if t >= g { utc_stamp(g) } else { String::new() };
                    tsv.push_str(&format!("{b}\thigh\t{}\t\t{gs}\t\t\t\t\n", utc_stamp(s)));
                }
            }
            fs::write(root.join("landing-timing.tsv"), &tsv).unwrap();
            cx(&root, &cfg, t).tk();
            let pol = super::super::legacy::policy(&sc).unwrap();
            let rk = super::super::rank([&builder, &docs], &pol, t * super::super::SECOND);
            assert!(has_slot(&rk, 2));
            if pol.guard.quiet_until > t {
                quiet_docs_ok += 1;
                assert!(!has_slot(&rk, 1));
            } else {
                open_admits += usize::from(has_slot(&rk, 1));
            }
        }
        let m = merge_spans(&cx(&root, &cfg, we_t).spans_and_active(None).unwrap().0);
        assert!(m.len() >= 3 && open_admits > 0 && quiet_docs_ok > 0);
        assert!(overlap(&m, ws_t, we_t) * 2 <= we_t - ws_t);
        for p in m.windows(2) {
            assert!(p[1].0 >= p[0].1 + (p[0].1 - p[0].0).max(1800));
        }
        for t in (ws_t..=we_t).step_by(60) {
            assert!(overlap(&m, t - 7200, t) <= 3600);
        }
        add_land(&root, "eon-wta9f", 1_796_374_500);
        let gcount = || {
            rows_of(&root)
                .iter()
                .filter(|r| r.state == "granted")
                .count()
        };
        let (mut rows, g_before) = (rows_of(&root), gcount());
        rows.push(row(1_796_399_580, 30, "agent-a"));
        save_rows(&root.join("quiet-slots.txt"), &rows).unwrap();
        let wta = mk_ticket(10, "run", "/work/eon-overseer-land-wta9f", "cargo test");
        for t in (1_796_399_580..1_796_402_580).step_by(60) {
            cx(&root, &cfg, t).tk();
            let pol = super::super::legacy::policy(&sc).unwrap();
            let rk = super::super::rank([&builder, &wta], &pol, t * super::super::SECOND);
            assert!(
                pol.guard.quiet_until <= t
                    && rk[0].ticket.queued_ns == 10
                    && !rk[0].slots.is_empty()
            );
        }
        assert_eq!(gcount(), g_before);
        let gtsv = format!(
            "b\tt\tr\tp\tg\tu\tf\tk\tn\neon-wta9f\thigh\t{}\t{}\t{}\t\t\t\t\n",
            utc_stamp(1_796_374_500),
            utc_stamp(1_796_399_760),
            utc_stamp(1_796_402_580)
        );
        fs::write(root.join("landing-timing.tsv"), gtsv).unwrap();
        cx(&root, &cfg, 1_796_402_580).tk();
        assert_eq!(gcount(), g_before + 1);
    }

    #[test]
    fn goal1_replacement_counts_superseded_waiting_drain_in_rolling_cap() {
        let (_td, root) = setup();
        let (cfg, t0) = (QuietConfig::default(), 1_796_410_000);
        let c = |t| cx(&root, &cfg, t);
        assert_eq!(c(t0).busy(55, "agent-a", t0).0, 1);
        let (code, val) = c(t0 + 600).ok(60, "agent-b", t0 + 600);
        assert_eq!((code, val["reason"].as_str()), (4, Some("rolling-2h-cap")));
        assert_eq!(c(t0 + 600).ok(50, "agent-b", t0 + 600).0, 0);
    }

    #[test]
    fn goal2_direct_busy_grant_expires_at_drain_timeout_without_booking_row() {
        let (_td, root) = setup();
        let (cfg, t0) = (QuietConfig::default(), 1_796_420_000);
        let c = |t| cx(&root, &cfg, t);
        assert_eq!(c(t0).busy(45, "agent-a", t0).0, 1);
        c(t0 + 899).tk();
        assert_eq!(c(t0 + 899).ru(), t0 + 2700);
        c(t0 + 900).tk();
        assert_eq!(
            (c(t0 + 900).ru(), read_act(&root).phase.as_str()),
            (0, "expired")
        );
        assert!(!c(t0 + 960).end_grant("agent-a", None).unwrap());
        assert_eq!(read_act(&root).phase, "expired");
    }

    #[test]
    fn goal3_publishing_crash_recovery_and_inbox_write_failure_release_hold() {
        let (td, root) = setup();
        let (cfg, t0) = (QuietConfig::default(), 1_796_430_000);
        let c = |t| cx(&root, &cfg, t);
        let (rc, v) = c(t0).busy(30, "agent-a", t0);
        let id = v["id"].as_str().unwrap();
        assert_eq!(rc, 1);
        set_phase(&root, id, "publishing");
        let inbox = td.path().join("agent-a-work/INBOX.md");
        fs::write(&inbox, format!("sent [quiet-grant:{id}]\n")).unwrap();
        c(t0 + 950).tk();
        assert_eq!(
            (c(t0 + 950).ru(), read_act(&root).phase.as_str()),
            (t0 + 1800, "issued")
        );
        assert_eq!(c(t0 + 960).ok(30, "agent-a", t0).1["new"], false);
        assert_eq!(fs::read_to_string(&inbox).unwrap().matches(id).count(), 1);
        let (_td2, r2) = setup();
        let c2 = |t| cx(&r2, &cfg, t);
        let (_, v2) = c2(t0).busy(30, "agent-a", t0);
        set_phase(&r2, v2["id"].as_str().unwrap(), "publishing");
        c2(t0 + 60).tk();
        assert_eq!(
            (c2(t0 + 60).ru(), read_act(&r2).phase.as_str()),
            (0, "expired")
        );
        let (td3, r3) = setup();
        let mode = fs::Permissions::from_mode(0o400);
        fs::set_permissions(td3.path().join("agent-a-work/INBOX.md"), mode).unwrap();
        let c3 = cx(&r3, &cfg, t0);
        assert_eq!((c3.ok(30, "agent-a", t0).0, c3.ru()), (4, 0));
        let (td4, r4) = setup();
        let (c4, in4) = (cx(&r4, &cfg, t0), td4.path().join("agent-a-work/INBOX.md"));
        let (r4c, r4v) = c4
            .execute_grant(30, "agent-a", "p1", "tier2-gate", Some(t0), || {
                let id4 = read_act(&r4).id;
                set_phase(&r4, &id4, "publishing");
                fs::write(&in4, format!("sent [quiet-grant:{id4}]\n")).unwrap();
                Ok(None)
            })
            .unwrap();
        let act4 = read_act(&r4);
        assert_eq!(
            (r4c, r4v["new"].as_bool(), c4.ru(), act4.phase.as_str()),
            (0, Some(false), t0 + 1800, "issued")
        );
        assert_eq!(
            fs::read_to_string(&in4).unwrap().matches(&act4.id).count(),
            1
        );
    }

    #[test]
    fn goal7_robustness_tsv_load_hold_double_end_and_legacy_10char_ids() {
        let (_td, root) = setup();
        let (cfg, t0) = (QuietConfig::default(), 1_796_440_000);
        let c = |t| cx(&root, &cfg, t);
        fs::write(
            root.join("landing-timing.tsv"),
            "b\tt\tr\tp\tg\tu\tf\tk\tn\n\n# c\nshort\trow\n",
        )
        .unwrap();
        assert!(!c(t0).landing_waiting());
        assert_eq!(c(t0).ok(30, "agent-a", t0).0, 0);
        c(t0 + 60).extend_hold(t0 + 120, "load-hold").unwrap();
        assert!(c(t0 + 600).end_grant("agent-a", Some("p1")).unwrap());
        assert_eq!(c(t0 + 600).ru(), t0 + 120);
        assert!(!c(t0 + 1200).end_grant("agent-a", Some("p1")).unwrap());
        assert_eq!(read_act(&root).ended_at, Some(t0 + 600));
        let (_td2, r2) = setup();
        let c2 = |t| cx(&r2, &cfg, t);
        let mut leg_w = mk_grant("a800771fcb", "waiting", "agent-a", t0, t0 + 3300);
        let h = c2(t0).extend_hold(t0 + 3300, "a800771fcb").unwrap();
        (leg_w.hold, leg_w.hold_start) = (Some(h), Some(t0));
        let leg_i = mk_grant("c715b6edc8", "issued", "agent-b", t0 + 60, t0 + 2460);
        let mut leg_e = mk_grant("317ce32529", "ended", "agent-b", t0 - 7200, t0 - 4800);
        leg_e.ended_at = Some(t0 - 6600);
        let gdir = r2.join("heavy-read-state/quiet/grants");
        for g in [&leg_w, &leg_i, &leg_e] {
            save_json(&gdir.join(&g.id), g).unwrap();
        }
        save_json(&r2.join("heavy-read-state/quiet/active.json"), &leg_i).unwrap();
        let (mut r_e, mut r_w, mut r_i) = (
            row(t0 - 7200, 40, "agent-b"),
            row(t0, 55, "agent-a"),
            row(t0 + 60, 40, "agent-b"),
        );
        (r_e.state, r_w.state, r_i.state) = ("granted".into(), "pending".into(), "pending".into());
        save_rows(&r2.join("quiet-slots.txt"), &[r_e, r_w, r_i]).unwrap();
        c2(t0 + 60).tk();
        let rs = rows_of(&r2);
        assert_eq!(
            (c2(t0 + 60).ru(), rs[1].state.as_str(), rs[2].state.as_str()),
            (0, "expired", "granted")
        );
        let (spans, _) = c2(t0 + 60).spans_and_active(None).unwrap();
        assert!(
            spans.contains(&(t0 - 7200, t0 - 6600)) && !spans.contains(&(t0 - 7200, t0 - 4800))
        );
    }
}
