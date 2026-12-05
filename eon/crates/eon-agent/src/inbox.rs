//! Fleet/experimental structured request inbox (`<state_dir>/inbox/requests.jsonl`, `watched.jsonl`).

use crate::{child, command::fill, config::Config, launch, run::now, session, slots, wait};
use launch::{Failure, atomic_write, io_failure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use slots::private::{Access, lock, lockfile};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const SCHEMA: u32 = 1;
const DEFAULT_ALARM_SECONDS: u64 = 900;
const HELP: &str = "Fleet/experimental (hidden from user help).\n\
Usage: {p} inbox ask --bead ID --agent NAME --kind REQUEST|BLOCKED|HANDOFF|READY|PLAN_READY [--pane NAME] [--inbox FILE] [--rec TEXT] [--created RFC3339] [--json] -- TEXT\n\
       {p} inbox ls [--all] [--alarm [DURATION]] [--json]  (JSON output)\n\
       {p} inbox answer ID [--inbox FILE] [--pane NAME] [--json] -- ANSWER\n\
       {p} inbox watch --bead ID --agent NAME --pane NAME --inbox FILE [--cwd DIR] [--json]\n\
       {p} inbox watched [--json]  (JSON output)";

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InboxConfig {
    pub alarm_seconds: u64,
    pub nudge_command: Vec<String>,
}
impl Default for InboxConfig {
    fn default() -> Self {
        Self {
            alarm_seconds: DEFAULT_ALARM_SECONDS,
            nudge_command: Vec::new(),
        }
    }
}
impl InboxConfig {
    pub fn validate(&self) -> Result<(), String> {
        let c = &self.nudge_command;
        let ph = ["{pane}", "{bead}", "{agent}", "{id}", "{inbox}"];
        ok(self.alarm_seconds > 0, "inbox.alarm_seconds must be > 0")?;
        let bad = !c.is_empty()
            && (c[0].is_empty()
                || c.iter().any(|a| a.contains('\0'))
                || ph.iter().any(|p| c[0].contains(p)));
        ok(!bad, "invalid inbox.nudge_command")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Kind {
    Request,
    Blocked,
    Handoff,
    Ready,
    PlanReady,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEntry {
    pub bead: String,
    pub agent: String,
    pub pane: String,
    pub inbox: PathBuf,
    pub cwd: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WatchRecord {
    pub schema: u32,
    pub bead: String,
    pub agent: String,
    pub pane: String,
    pub inbox: PathBuf,
    pub cwd: PathBuf,
    pub launched: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AskRecord {
    schema: u32,
    id: String,
    bead: String,
    agent: String,
    pane: String,
    kind: Kind,
    text: String,
    recommendation: Option<String>,
    created: String,
    answered: Option<String>,
    answer: Option<String>,
    inbox: PathBuf,
}

fn ok(cond: bool, msg: &str) -> Result<(), String> {
    cond.then_some(()).ok_or_else(|| msg.into())
}
fn usage(cond: bool, msg: &str) -> Result<(), Failure> {
    ok(cond, msg).map_err(|e| (2, e))
}
fn utc(secs: u64) -> String {
    let d = OffsetDateTime::from_unix_timestamp(secs.min(i64::MAX as u64) as i64)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let (y, mo, dy) = (d.year(), d.month() as u8, d.day());
    let (h, mi, s) = (d.hour(), d.minute(), d.second());
    format!("{y:04}-{mo:02}-{dy:02}T{h:02}:{mi:02}:{s:02}Z")
}
fn rfc3339(s: &str) -> Result<u64, String> {
    let dt = OffsetDateTime::parse(s, &Rfc3339).map_err(|_| format!("invalid RFC3339 {s:?}"))?;
    u64::try_from(dt.unix_timestamp()).map_err(|_| format!("pre-epoch timestamp {s:?}"))
}
fn lbl(s: &str) -> bool {
    !s.is_empty() && s == s.trim() && !s.chars().any(char::is_control)
}
fn txt(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}
fn abs(p: &Path) -> bool {
    p.is_absolute() && p.to_str().is_some_and(|s| !s.contains('\0'))
}
fn pane_ok(p: &str) -> bool {
    let bare = p
        .strip_prefix('p')
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
    lbl(p) && !bare
}
fn parse_id(id: &str) -> Result<u64, String> {
    let valid = !id.is_empty() && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit());
    ok(valid, "invalid ask id")?;
    id.parse().map_err(|_| "invalid ask id".into())
}
fn check_common(s: u32, bead: &str, agent: &str, pane: &str, inbox: &Path) -> Result<(), String> {
    ok(s == SCHEMA, "unsupported schema")?;
    ok(lbl(bead) && lbl(agent), "invalid bead or agent")?;
    ok(pane_ok(pane), "pane must be name or role, not bare ID")?;
    ok(abs(inbox), "inbox must be absolute UTF-8 without NUL")
}
fn validate_watch(r: &WatchRecord) -> Result<(), String> {
    check_common(r.schema, &r.bead, &r.agent, &r.pane, &r.inbox)?;
    ok(abs(&r.cwd), "cwd must be absolute UTF-8 without NUL")?;
    rfc3339(&r.launched).map(|_| ())
}
fn validate_ask(r: &AskRecord, ids: &mut BTreeSet<u64>) -> Result<(), String> {
    check_common(r.schema, &r.bead, &r.agent, &r.pane, &r.inbox)?;
    ok(ids.insert(parse_id(&r.id)?), "duplicate ask id")?;
    let rec_ok = r.recommendation.as_deref().is_none_or(txt);
    ok(txt(&r.text) && rec_ok, "invalid text/rec")?;
    let created = rfc3339(&r.created)?;
    match (&r.answered, &r.answer) {
        (None, None) => Ok(()),
        (None, Some(ans)) => ok(txt(ans), "invalid answer"),
        (Some(at), Some(ans)) => {
            ok(txt(ans), "invalid answer")?;
            ok(rfc3339(at)? >= created, "answered precedes created")
        }
        (Some(_), None) => Err("answered requires answer".into()),
    }
}

fn store(sf: &Path, name: &str) -> PathBuf {
    session::state_dir(sf).join("inbox").join(name)
}
fn acquire_lock(sf: &Path, name: &str, wait: Option<Duration>) -> Result<File, Failure> {
    let f = lockfile(&store(sf, name), Access::Create, false)
        .map_err(io_failure)?
        .ok_or_else(|| (1, format!("cannot create {name}")))?;
    lock(&f, wait)
        .map_err(io_failure)?
        .then_some(f)
        .ok_or_else(|| (1, "inbox lock busy".into()))
}
fn read_jsonl<T: DeserializeOwned>(
    path: &Path,
    mut check: impl FnMut(&T) -> Result<(), String>,
) -> Result<Vec<T>, Failure> {
    let Some(mut f) = lockfile(path, Access::Read, true).map_err(io_failure)? else {
        return Ok(Vec::new());
    };
    let mut text = String::new();
    f.read_to_string(&mut text).map_err(io_failure)?;
    let (mut rows, loc) = (Vec::new(), path.display());
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let ln = i + 1;
        let rec: T = serde_json::from_str(line)
            .map_err(|e| (1, format!("{loc}:{ln}: malformed inbox record: {e}")))?;
        check(&rec).map_err(|e| (1, format!("{loc}:{ln}: malformed inbox record: {e}")))?;
        rows.push(rec);
    }
    Ok(rows)
}
fn write_jsonl<T: Serialize>(path: &Path, rows: &[T]) -> Result<(), Failure> {
    let mut buf = Vec::new();
    for r in rows {
        serde_json::to_writer(&mut buf, r).map_err(io_failure)?;
        buf.push(b'\n');
    }
    atomic_write(path, &buf).map_err(io_failure)
}
fn read_asks(sf: &Path) -> Result<Vec<AskRecord>, Failure> {
    let mut ids = BTreeSet::new();
    read_jsonl(&store(sf, "requests.jsonl"), |r| validate_ask(r, &mut ids))
}

/// Upserts a watched builder into `<state_dir>/inbox/watched.jsonl` under bounded lock.
pub fn register_watch(state_file: &Path, entry: WatchEntry) -> Result<WatchRecord, Failure> {
    let rec = WatchRecord {
        schema: SCHEMA,
        bead: entry.bead,
        agent: entry.agent,
        pane: entry.pane,
        inbox: entry.inbox,
        cwd: entry.cwd,
        launched: utc(now()),
    };
    validate_watch(&rec).map_err(|e| (2, e))?;
    let _lock = acquire_lock(state_file, ".lock", Some(session::LOCK_WAIT))?;
    let path = store(state_file, "watched.jsonl");
    let mut rows = read_jsonl(&path, validate_watch)?;
    rows.retain(|r| !(r.bead == rec.bead && r.agent == rec.agent));
    rows.push(rec.clone());
    write_jsonl(&path, &rows)?;
    Ok(rec)
}

fn file_ask(
    sf: &Path,
    vals: &BTreeMap<&str, String>,
    kind: Kind,
    text: &str,
    now_s: u64,
) -> Result<AskRecord, Failure> {
    let (bead, agent) = (&vals["--bead"], &vals["--agent"]);
    let ts = match vals.get("--created") {
        Some(s) => rfc3339(s).map_err(|e| (2, e))?,
        None => now_s,
    };
    let _lock = acquire_lock(sf, ".lock", Some(session::LOCK_WAIT))?;
    let mut asks = read_asks(sf)?;
    let w = if !vals.contains_key("--pane") || !vals.contains_key("--inbox") {
        let rows = read_jsonl(&store(sf, "watched.jsonl"), validate_watch)?;
        rows.iter()
            .rev()
            .find(|x| x.bead == *bead && x.agent == *agent)
            .cloned()
    } else {
        None
    };
    let miss = |f| (2, format!("missing {f} (pass {f} or register with watch)"));
    let (wp, wi) = w.map_or((None, None), |x| (Some(x.pane), Some(x.inbox)));
    let pane = vals
        .get("--pane")
        .cloned()
        .or(wp)
        .ok_or_else(|| miss("--pane"))?;
    let inbox = vals
        .get("--inbox")
        .map(PathBuf::from)
        .or(wi)
        .ok_or_else(|| miss("--inbox"))?;
    let max = asks
        .iter()
        .filter_map(|r| parse_id(&r.id).ok())
        .max()
        .unwrap_or(0);
    let next = max
        .checked_add(1)
        .ok_or_else(|| (1, "ask id overflow".into()))?;
    let rec = AskRecord {
        schema: SCHEMA,
        id: next.to_string(),
        bead: bead.clone(),
        agent: agent.clone(),
        pane,
        kind,
        text: text.to_owned(),
        recommendation: vals.get("--rec").cloned(),
        created: utc(ts),
        answered: None,
        answer: None,
        inbox,
    };
    validate_ask(&rec, &mut BTreeSet::new()).map_err(|e| (2, e))?;
    asks.push(rec.clone());
    write_jsonl(&store(sf, "requests.jsonl"), &asks)?;
    Ok(rec)
}

fn list_asks(
    sf: &Path,
    now_s: u64,
    th: u64,
    all: bool,
    alarm: bool,
) -> Result<Vec<(AskRecord, u64, bool)>, Failure> {
    let mut asks = read_asks(sf)?;
    asks.sort_by_key(|r| {
        (
            rfc3339(&r.created).unwrap_or(0),
            parse_id(&r.id).unwrap_or(0),
        )
    });
    Ok(asks
        .into_iter()
        .filter_map(|r| {
            let s = now_s.saturating_sub(rfc3339(&r.created).unwrap_or(0));
            let over = r.answered.is_none() && s >= th;
            ((alarm && over) || (!alarm && (all || r.answered.is_none()))).then_some((r, s, over))
        })
        .collect())
}

fn open_inbox(path: &Path) -> Result<File, Failure> {
    lockfile(path, Access::Append, true)
        .map_err(io_failure)?
        .ok_or_else(|| (1, "cannot open inbox file".into()))
}
fn append_inbox_at(
    mut f: File,
    id: &str,
    answer: &str,
    ts: &str,
    before_write: impl FnOnce(),
) -> Result<(), Failure> {
    let mut text = String::new();
    f.read_to_string(&mut text).map_err(io_failure)?;
    let body = answer.replace(['\r', '\n'], " ");
    if !text.contains(&format!(" lead [ask:{id}]: {body}\n")) {
        before_write();
        let sep = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        let buf = format!("{sep}- {ts} lead [ask:{id}]: {body}\n");
        f.write_all(buf.as_bytes()).map_err(io_failure)?;
        f.sync_data().map_err(io_failure)?;
    }
    Ok(())
}

fn run_nudge(argv: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    match child::run(&mut cmd, Duration::from_secs(30), true, child::kill_group) {
        Ok((s, _)) if s.success() => Ok(()),
        Ok((s, err)) => {
            let t = String::from_utf8_lossy(&err);
            let line = t.lines().map(str::trim).find(|l| !l.is_empty());
            Err(line.map_or_else(|| format!("exited {s}"), |l| format!("exited {s}: {l}")))
        }
        Err((why, gone)) => Err(child::report(
            gone,
            &match why {
                child::Why::Spawn(e) => format!("cannot start {}: {e}", argv[0]),
                child::Why::Timeout => "timed out after 30s".into(),
                child::Why::TooLarge => "stderr exceeded 1 MiB".into(),
                child::Why::Io(e) => e.to_string(),
            },
            "; ",
        )),
    }
}

fn open_ask<'a>(asks: &'a mut [AskRecord], id: &str) -> Result<&'a mut AskRecord, Failure> {
    let ask = asks.iter_mut().find(|r| r.id == id);
    let ask = ask.ok_or_else(|| (2, format!("ask {id} not found")))?;
    usage(ask.answered.is_none(), "ask is already answered")?;
    Ok(ask)
}

#[allow(clippy::too_many_arguments)]
fn answer_ask(
    sf: &Path,
    cfg: &InboxConfig,
    id: &str,
    answer: &str,
    vals: &BTreeMap<&str, String>,
    clock: impl Fn() -> u64,
    wait: Option<Duration>,
    mut nudge: impl FnMut(&[String]) -> Result<(), String>,
) -> Result<AskRecord, Failure> {
    let io = vals.get("--inbox").map(Path::new);
    let po = vals.get("--pane").map(String::as_str);
    parse_id(id).map_err(|e| (2, e))?;
    usage(txt(answer), "invalid answer")?;
    usage(io.is_none_or(abs), "inbox must be absolute UTF-8")?;
    usage(po.is_none_or(pane_ok), "pane must be name or role")?;
    usage(!cfg.nudge_command.is_empty(), "answer needs nudge_command")?;
    let _deliver = acquire_lock(sf, ".deliver.lock", wait)?;
    let (bead, agent, pane, inbox, file) = {
        let _lock = acquire_lock(sf, ".lock", wait)?;
        let mut asks = read_asks(sf)?;
        let ask = open_ask(&mut asks, id)?;
        let pane = po.unwrap_or(&ask.pane).to_owned();
        let inbox = io.unwrap_or(&ask.inbox).to_path_buf();
        if let Some(prev) = ask.answer.as_deref() {
            let same = prev == answer && ask.pane == pane && ask.inbox == inbox;
            usage(same, "ask has conflicting pending answer or target")?;
        }
        let file = open_inbox(&inbox)?;
        let (bead, agent) = (ask.bead.clone(), ask.agent.clone());
        if ask.answer.is_none() {
            ask.answer = Some(answer.to_owned());
            (ask.pane, ask.inbox) = (pane.clone(), inbox.clone());
            write_jsonl(&store(sf, "requests.jsonl"), &asks)?;
        }
        (bead, agent, pane, inbox, file)
    };
    append_inbox_at(file, id, answer, &utc(clock()), || ())?;
    let f = [
        ("{pane}", pane.as_str()),
        ("{bead}", &bead),
        ("{agent}", &agent),
        ("{id}", id),
        ("{inbox}", inbox.to_str().unwrap()),
    ];
    let argv: Vec<_> = cfg.nudge_command.iter().map(|a| fill(a, &f)).collect();
    nudge(&argv).map_err(|e| (1, format!("nudge failed (ask {id} stays open): {e}")))?;
    let _lock = acquire_lock(sf, ".lock", wait)?;
    let mut asks = read_asks(sf)?;
    let ask = open_ask(&mut asks, id)?;
    let same = ask.answer.as_deref() == Some(answer) && ask.pane == pane && ask.inbox == inbox;
    usage(same, "ask pending answer changed")?;
    let created = rfc3339(&ask.created).unwrap_or(0);
    ask.answered = Some(utc(clock().max(created)));
    let updated = ask.clone();
    write_jsonl(&store(sf, "requests.jsonl"), &asks)?;
    Ok(updated)
}

pub fn cli(
    args: &[String],
    program: &str,
    load: &dyn Fn() -> Result<Config, Failure>,
) -> Result<u8, Failure> {
    let pre = args.split(|a| a == "--").next().unwrap_or(args);
    if pre.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}", HELP.replace("{p}", program));
        return Ok(0);
    }
    const ASK_F: &str = "--bead --agent --kind --pane --inbox --rec --created";
    let (sub, val_s, req_n) = match args.first().map(String::as_str) {
        Some("ask") => ("ask", ASK_F, 3),
        Some("ls") => ("ls", "", 0),
        Some("answer") => ("answer", "--inbox --pane", 0),
        Some("watch") => ("watch", "--bead --agent --pane --inbox --cwd", 4),
        Some("watched") => ("watched", "", 0),
        _ => return Err((2, "inbox needs ask, ls, answer, watch or watched".into())),
    };
    let val_f: Vec<&str> = val_s.split_whitespace().collect();
    let (mut vals, mut all, mut json, mut alarm, mut id, mut i) =
        (BTreeMap::new(), false, false, None, None, 1);
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            a if val_f.contains(&a) => {
                i += 1;
                let k = *val_f.iter().find(|&&f| f == a).unwrap();
                let v = args.get(i).ok_or_else(|| (2, format!("{k} needs value")))?;
                vals.insert(k, v.clone());
            }
            "--json" => json = true,
            "--all" if sub == "ls" => all = true,
            "--alarm" if sub == "ls" => {
                let dur = args.get(i + 1).filter(|n| !n.starts_with('-'));
                let parsed = dur
                    .map(|n| {
                        i += 1;
                        wait::parse_duration(n, 30 * 86_400)
                            .ok_or_else(|| (2, "bad --alarm".into()))
                    })
                    .transpose()?;
                alarm = Some(parsed);
            }
            "--" if matches!(sub, "ask" | "answer") => {
                i += 1;
                break;
            }
            a if sub == "answer" && id.is_none() && !a.starts_with('-') => id = Some(a.to_owned()),
            a if matches!(sub, "ask" | "answer") && !a.starts_with('-') => break,
            a => return Err((2, format!("unknown inbox {sub} option {a}"))),
        }
        i += 1;
    }
    for &k in &val_f[..req_n] {
        usage(vals.contains_key(k), &format!("inbox {sub} needs {k}"))?;
    }
    let kind = vals
        .get("--kind")
        .map(|r| serde_json::from_value(r.clone().into()).map_err(|_| (2, "bad --kind".into())))
        .transpose()?;
    let text = args[i..].join(" ");
    let need_t = matches!(sub, "ask" | "answer");
    usage(!(all && alarm.is_some()), "inbox ls takes --all or --alarm")?;
    usage(sub != "answer" || id.is_some(), "inbox answer needs ask ID")?;
    usage(!need_t || !text.trim().is_empty(), "missing text")?;
    let cfg = load()?;
    let emit =
        |v: serde_json::Value, p: String| println!("{}", if json { v.to_string() } else { p });
    match sub {
        "ask" => {
            let r = file_ask(&cfg.state_file, &vals, kind.unwrap(), &text, now())?;
            emit(serde_json::to_value(&r).unwrap(), r.id);
        }
        "ls" => {
            let th = alarm.flatten().unwrap_or(cfg.inbox.alarm_seconds);
            let rows = list_asks(&cfg.state_file, now(), th, all, alarm.is_some())?;
            let out: Vec<_> = rows
                .iter()
                .map(|(r, s, o)| {
                    let mut v = serde_json::to_value(r).unwrap();
                    (v["age_seconds"], v["overdue"]) = ((*s).into(), (*o).into());
                    v
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&out).unwrap());
            if alarm.is_some() && !rows.is_empty() {
                return Ok(3);
            }
        }
        "answer" => {
            let (sf, ic, id) = (&cfg.state_file, &cfg.inbox, id.as_deref().unwrap());
            let w = Some(session::LOCK_WAIT);
            let r = answer_ask(sf, ic, id, &text, &vals, now, w, run_nudge)?;
            let s = format!("answered {} ({} -> {})", r.id, r.bead, r.pane);
            emit(serde_json::to_value(&r).unwrap(), s);
        }
        "watch" => {
            let cwd = match vals.get("--cwd") {
                Some(d) => PathBuf::from(d),
                None => std::env::current_dir().map_err(io_failure)?,
            };
            let entry = WatchEntry {
                bead: vals["--bead"].clone(),
                agent: vals["--agent"].clone(),
                pane: vals["--pane"].clone(),
                inbox: PathBuf::from(&vals["--inbox"]),
                cwd,
            };
            let r = register_watch(&cfg.state_file, entry)?;
            let s = format!("watched {} ({}) pane={}", r.bead, r.agent, r.pane);
            emit(serde_json::to_value(&r).unwrap(), s);
        }
        _ => {
            let mut rows = read_jsonl(&store(&cfg.state_file, "watched.jsonl"), validate_watch)?;
            rows.sort_by_key(|r| rfc3339(&r.launched).unwrap_or(0));
            println!("{}", serde_json::to_string_pretty(&rows).unwrap());
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs, os::unix::fs::symlink};

    fn ok(_: &[String]) -> Result<(), String> {
        Ok(())
    }
    fn rd(p: &Path) -> String {
        fs::read_to_string(p).unwrap()
    }
    fn cfg(nudge: &[&str]) -> InboxConfig {
        InboxConfig {
            alarm_seconds: DEFAULT_ALARM_SECONDS,
            nudge_command: nudge.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
    fn map(pairs: &[(&'static str, &str)]) -> BTreeMap<&'static str, String> {
        pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
    }
    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }
    fn watch(b: &str, a: &str, p: &str, i: &Path, c: &Path) -> WatchEntry {
        let (bead, agent, pane) = (b.into(), a.into(), p.into());
        WatchEntry {
            bead,
            agent,
            pane,
            inbox: i.into(),
            cwd: c.into(),
        }
    }
    fn ask(
        sf: &Path,
        b: &str,
        a: &str,
        inb: Option<&Path>,
        k: Kind,
        t: u64,
    ) -> Result<AskRecord, Failure> {
        let mut m = map(&[("--bead", b), ("--agent", a)]);
        if let Some(p) = inb {
            m.insert("--pane", b.into());
            m.insert("--inbox", p.to_str().unwrap().into());
        }
        file_ask(sf, &m, k, "msg", t)
    }
    fn ans(
        sf: &Path,
        nudge: &[&str],
        text: &str,
        ov: &[(&'static str, &str)],
        t: u64,
        f: impl FnMut(&[String]) -> Result<(), String>,
    ) -> Result<AskRecord, Failure> {
        let w = Some(Duration::from_millis(20));
        answer_ask(sf, &cfg(nudge), "1", text, &map(ov), || t, w, f)
    }

    #[test]
    fn config_defaults_and_validation() {
        let base = include_str!("../config.example.toml");
        let c = Config::parse(base, "rota").unwrap().inbox;
        assert_eq!((c.alarm_seconds, c.nudge_command.is_empty()), (900, true));
        let good =
            format!("{base}\n[inbox]\nalarm_seconds = 60\nnudge_command = ['true', '{{pane}}']\n");
        let parsed = Config::parse(&good, "rota").unwrap().inbox;
        assert_eq!(parsed.alarm_seconds, 60);
        for bad in [
            "[inbox]\nalarm_seconds = 0\n",
            "[inbox]\nnudge_command = ['']\n",
            "[inbox]\nnudge_command = ['{pane}']\n",
            "[inbox]\nnudge_command = ['cmd', \"a\\u0000b\"]\n",
            "[inbox]\ntypo = 1\n",
        ] {
            let text = format!("{base}\n{bad}");
            assert!(Config::parse(&text, "rota").is_err(), "{bad}");
        }
    }

    #[test]
    fn register_watch_upserts_validates_and_autofills_ask() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let (sf, i1, i2, i3) = (p.join("s/a"), p.join("w1"), p.join("w2"), p.join("w3"));
        for (b, a, pn) in [
            ("b1", "a1", "p42"),
            ("b1", "a1", " p42 "),
            ("b1", "a1", " pane-1"),
            (" b1 ", "a1", "pane-1"),
        ] {
            let e = register_watch(&sf, watch(b, a, pn, &i1, p)).unwrap_err();
            assert_eq!(e.0, 2);
        }
        register_watch(&sf, watch("b1", "a1", "pane-1", &i1, p)).unwrap();
        register_watch(&sf, watch("b1", "a1", "pane-2", &i2, p)).unwrap();
        register_watch(&sf, watch("b1", "a2", "pane-rev", &i3, p)).unwrap();
        let rows = read_jsonl(&store(&sf, "watched.jsonl"), validate_watch).unwrap();
        assert_eq!(rows.len(), 2);

        let r1 = ask(&sf, "b1", "a1", None, Kind::Request, 1_700_000_000).unwrap();
        assert_eq!((r1.pane.as_str(), &r1.inbox), ("pane-2", &i2));
        let r2 = ask(&sf, "b1", "a2", None, Kind::Handoff, 1_700_000_010).unwrap();
        assert_eq!(
            (r2.id.as_str(), r2.pane.as_str(), &r2.inbox),
            ("2", "pane-rev", &i3)
        );
        for (b, a) in [("b1", "other"), ("other", "a1"), ("no", "no")] {
            let e = ask(&sf, b, a, None, Kind::Ready, 1_700_000_020).unwrap_err();
            assert_eq!(e.0, 2);
        }
    }

    #[test]
    fn alarm_boundary_and_answered_exclusion() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let (sf, inb, t0) = (p.join("s/a"), p.join("I.md"), 1_700_000_000u64);
        ask(&sf, "b1", "a1", Some(&inb), Kind::Request, t0).unwrap();
        let n = |dt, th, all, al| list_asks(&sf, t0 + dt, th, all, al).unwrap();
        let l = |dt, th, all, al| n(dt, th, all, al).len();
        assert_eq!(l(899, 900, false, true), 0);
        let over = n(900, 900, false, true);
        assert_eq!((over.len(), over[0].1, over[0].2), (1, 900, true));
        assert_eq!((l(59, 60, false, true), l(60, 60, false, true)), (0, 1));
        ans(&sf, &["nudge", "{pane}"], "Approved", &[], t0 + 100, ok).unwrap();
        assert_eq!(
            (l(3600, 900, false, true), l(3600, 900, true, false)),
            (0, 1)
        );
    }

    #[test]
    fn recoverable_answer_delivery_locks_and_symlink_safety() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let (sf, inb0, inb) = (p.join("s/a"), p.join("w/I0.md"), p.join("w/I.md"));
        let (inb0_s, inb_s) = (inb0.to_str().unwrap(), inb.to_str().unwrap());
        let t0 = 1_700_000_000u64;
        ask(&sf, "b1", "a1", Some(&inb0), Kind::Blocked, t0).unwrap();

        // Missing nudge_command exits 2 without modifying files.
        let e0 = ans(&sf, &[], "Approved", &[], t0 + 10, ok).unwrap_err();
        assert_eq!((e0.0, inb0.exists()), (2, false));

        // Symlink INBOX.md refused via O_NOFOLLOW; ask stays open and unreserved.
        let (real, link) = (p.join("real.md"), p.join("link.md"));
        fs::write(&real, "").unwrap();
        symlink(&real, &link).unwrap();
        let ov = [("--inbox", link.to_str().unwrap())];
        let e1 = ans(&sf, &["nudge"], "Approved", &ov, t0 + 10, ok).unwrap_err();
        let r0 = &read_asks(&sf).unwrap()[0];
        assert_eq!(
            (e1.0, r0.answered.is_none(), r0.answer.is_none()),
            (1, true, true)
        );

        // Phase 2: persist answer+targets BEFORE INBOX.md append; drop .lock; block same-text rival.
        let lp = store(&sf, ".lock");
        let (mut saw, pre_n, rival_n) = (Vec::new(), Cell::new(0usize), Cell::new(0usize));
        let c = cfg(&["nudge", "{pane}", "{id}", "{bead}", "{agent}", "{inbox}"]);
        let ov1 = map(&[("--pane", "p-new"), ("--inbox", inb_s)]);
        let w = Some(Duration::from_millis(20));
        let count = || rd(&inb).matches("[ask:1]: Approved").count();
        let clk = || {
            assert_eq!(rd(&inb), "");
            let s = &read_asks(&sf).unwrap()[0];
            assert_eq!(
                (s.answer.as_deref(), s.pane.as_str(), &s.inbox),
                (Some("Approved"), "p-new", &inb)
            );
            assert!(s.answered.is_none());
            pre_n.set(pre_n.get() + 1);
            t0 + 20
        };
        let ndg = |a: &[String]| {
            saw = a.to_vec();
            File::open(&lp).unwrap().try_lock().expect("lock dropped");
            let r = ans(&sf, &["nudge"], "Approved", &[], t0 + 21, |_| {
                rival_n.set(rival_n.get() + 1);
                Ok(())
            });
            assert_eq!(r.unwrap_err(), (1, "inbox lock busy".into()));
            assert_eq!(count(), 1);
            Err("pane busy".into())
        };
        let err = answer_ask(&sf, &c, "1", "Approved", &ov1, clk, w, ndg).unwrap_err();
        let exp = ["nudge", "p-new", "1", "b1", "a1", inb_s].map(str::to_owned);
        assert_eq!(
            (err.0, pre_n.get(), saw, rival_n.get()),
            (1, 1, exp.to_vec(), 0)
        );
        assert!(read_asks(&sf).unwrap()[0].answered.is_none());
        assert_eq!((count(), inb0.exists()), (1, false));

        // Retry with different text or target is rejected (exit 2) without nudging.
        let no_n = |_: &[String]| -> Result<(), String> { panic!("must not nudge") };
        let (po, io) = ([("--pane", "other")], [("--inbox", inb0_s)]);
        let e_txt = ans(&sf, &["nudge"], "Denied", &[], t0 + 25, no_n).unwrap_err();
        let e_pn = ans(&sf, &["nudge"], "Approved", &po, t0 + 26, no_n).unwrap_err();
        let e_in = ans(&sf, &["nudge"], "Approved", &io, t0 + 27, no_n).unwrap_err();
        assert_eq!((e_txt.0, e_pn.0, e_in.0), (2, 2, 2));

        // Phase 3 commit failure (lock held in Phase 3) leaves ask open; bounded wait fails.
        let mut held: Option<File> = None;
        let err3 = ans(&sf, &["nudge", "{pane}"], "Approved", &[], t0 + 30, |_| {
            let f = File::open(&lp).unwrap();
            f.try_lock().unwrap();
            held = Some(f);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err3, (1, "inbox lock busy".into()));
        drop(held);
        assert!(read_asks(&sf).unwrap()[0].answered.is_none());

        // Retry succeeds without duplicating INBOX.md; subsequent answer exits 2.
        let calls = Cell::new(0usize);
        let done = ans(&sf, &["nudge", "{pane}"], "Approved", &[], t0 + 40, |_| {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .unwrap();
        let dup = ans(&sf, &["nudge"], "Approved", &[], t0 + 50, ok).unwrap_err();
        let got = (calls.get(), done.answer.as_deref(), count(), dup.0);
        assert_eq!(got, (1, Some("Approved"), 1, 2));

        // Concurrent O_APPEND writer interleaving between read and write never overwrites.
        let conc = p.join("conc.md");
        fs::write(&conc, "seed\n").unwrap();
        let ext = || {
            let mut w = fs::OpenOptions::new().append(true).open(&conc).unwrap();
            w.write_all(b"external\n").unwrap();
        };
        append_inbox_at(
            open_inbox(&conc).unwrap(),
            "9",
            "ok",
            "2026-01-01T00:00:00Z",
            ext,
        )
        .unwrap();
        let want = "seed\nexternal\n- 2026-01-01T00:00:00Z lead [ask:9]: ok\n";
        assert_eq!(rd(&conc), want);
    }

    #[test]
    fn rejects_malformed_records_and_leaves_files_untouched() {
        let d = tempfile::tempdir().unwrap();
        let sf = d.path().join("s/a");
        let req = store(&sf, "requests.jsonl");
        launch::ensure_parent(&req).unwrap();
        let good = r#"{"schema":1,"id":"1","bead":"b","agent":"a","pane":"p-name","kind":"REQUEST","text":"q","recommendation":null,"created":"2026-12-04T00:00:00Z","answered":null,"answer":null,"inbox":"/tmp/INBOX.md"}"#;
        for body in [
            "{bad json".into(),
            good.replace("\"inbox\":", "\"extra\":1,\"inbox\":"),
            good.replace("\"schema\":1", "\"schema\":2"),
            good.replace("\"REQUEST\"", "\"BOGUS\""),
            good.replace("\"bead\":\"b\"", "\"bead\":\"\""),
            good.replace("\"pane\":\"p-name\"", "\"pane\":\"p42\""),
            good.replace("\"pane\":\"p-name\"", "\"pane\":\" p42 \""),
            good.replace("\"bead\":\"b\"", "\"bead\":\" b \""),
            good.replace("\"2026-12-04T00:00:00Z\"", "\"not-a-date\""),
            good.replace("\"answered\":null", "\"answered\":\"2026-12-04T00:01:00Z\""),
            good.replace(
                "\"answered\":null,\"answer\":null",
                "\"answered\":\"2026-12-03T23:59:00Z\",\"answer\":\"ok\"",
            ),
            good.replace("\"/tmp/INBOX.md\"", "\"rel/INBOX.md\""),
            format!("{good}\n{good}"),
        ] {
            let raw = format!("{body}\n");
            fs::write(&req, &raw).unwrap();
            let err = read_asks(&sf).unwrap_err();
            assert_eq!(
                (err.0, err.1.contains("malformed inbox record:")),
                (1, true),
                "{body}"
            );
            assert_eq!(rd(&req), raw);
        }
        // Malformed watched.jsonl and symlink requests.jsonl both fail closed without overwrite.
        let wp = store(&sf, "watched.jsonl");
        fs::write(&wp, "{bad\n").unwrap();
        assert_eq!(
            (read_jsonl(&wp, validate_watch).unwrap_err().0, rd(&wp)),
            (1, "{bad\n".into())
        );
        fs::remove_file(&req).unwrap();
        let target = d.path().join("target.jsonl");
        fs::write(&target, format!("{good}\n")).unwrap();
        symlink(&target, &req).unwrap();
        assert_eq!(read_asks(&sf).unwrap_err().0, 1);
    }

    #[test]
    fn cli_parses_flags_and_rejects_bad_usage_before_loading_config() {
        let no_load = || -> Result<Config, Failure> { panic!("config must not be loaded") };
        assert_eq!(cli(&args("--help"), "rota", &no_load), Ok(0));
        assert_eq!(cli(&args("ls --help"), "rota", &no_load), Ok(0));
        for bad in [
            "",
            "bogus",
            "ask --bead b --agent a --kind REQUEST",
            "ask --bead b --agent a --kind NOPE -- hi",
            "ls --all --alarm",
            "ls --alarm bogus",
            "ls --unknown",
            "answer -- ok",
            "answer 1",
            "watch --bead b",
            "watched --extra",
        ] {
            assert_eq!(cli(&args(bad), "rota", &no_load).unwrap_err().0, 2, "{bad}");
        }
    }
}
