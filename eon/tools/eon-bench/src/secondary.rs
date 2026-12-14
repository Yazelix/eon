//! Isolated secondary runtime root lifecycle and real-restart proof verifier.

use crate::{
    installed::{WORST_SOCKET, active_pane, field, live_window_entry, readiness_with, step_until},
    json::{Value, object},
    launcher::{OutputSize, Stat, process_state},
    proof_helper::run_tool,
    suite::interrupt,
};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        process::parent_id,
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const SCRATCH: &str = "/tmp/p";
const OWNER_MARK: &str = ".sec-owned";
const META_FILES: [&str; 5] = ["pid", "eon", "start", "ready", "eon.log"];

pub fn run(sub: &str, args: &[String]) -> Result<i32, String> {
    let (p, sc) = (Path::new::<String>, Path::new(SCRATCH));
    match (sub, args) {
        ("check-restart", [d, w]) => {
            return verify_restart(w, |n| read_regular(&p(d).join(n))).map(|()| 0);
        }
        ("secondary-id", [f]) => {
            println!("{}", created_id_from(p(f))?);
            return Ok(0);
        }
        ("check-restart" | "secondary-id", _) => return Ok(2),
        _ => {}
    }
    if !matches!(
        sub,
        "secondary-init"
            | "secondary-check"
            | "secondary-ready"
            | "secondary-stop"
            | "secondary-wait-exit"
    ) {
        return Ok(2);
    }
    if !cfg!(target_os = "linux") {
        return Err(format!("proof-helper {sub} requires Linux/Sway"));
    }
    interrupt::install()?;
    match (sub, args) {
        ("secondary-init", [name, tok]) => init_root_in(sc, name, tok, true).map(|()| 0),
        ("secondary-check", [r, tok]) => verify_owned_root(sc, p(r), tok).map(|()| 0),
        ("secondary-ready", [r, tok]) => secondary_ready(p(r), tok, false),
        ("secondary-ready", [r, tok, f]) if f == "--configured-shell" => {
            secondary_ready(p(r), tok, true)
        }
        ("secondary-stop", [r, tok, pid, f]) if f == "--best-effort" => {
            secondary_stop(p(r), tok, pid, None)
        }
        ("secondary-stop", [r, tok, pid, s, e]) => {
            secondary_stop(p(r), tok, pid, Some((p(s), p(e))))
        }
        ("secondary-wait-exit", [r, tok, rcpt]) => wait_exit(p(r), tok, p(rcpt)),
        _ => Ok(2),
    }
}

pub(crate) fn read_regular(path: &Path) -> Result<String, String> {
    let err = |e| format!("{}: {e}", path.display());
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(err)?;
    if !f.metadata().map_err(err)?.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    let mut text = String::new();
    f.read_to_string(&mut text).map_err(err)?;
    Ok(text)
}

pub(crate) fn real_dir(path: &Path) -> Result<fs::Metadata, String> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
        .and_then(|f| f.metadata())
        .map_err(|e| format!("not a real dir: {} ({e})", path.display()))
}

fn marker_value(tok: &str, r: &fs::Metadata, rt: &fs::Metadata) -> String {
    format!("{tok} {}:{} {}:{}", r.dev(), r.ino(), rt.dev(), rt.ino())
}

fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    (2..=12).contains(&b.len())
        && b[0] == b's'
        && b[1].is_ascii_digit()
        && b[2..]
            .iter()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
}

fn valid_token(tok: &str) -> bool {
    tok.len() >= 16 && tok.bytes().all(|b| b.is_ascii_graphic())
}

fn init_root_in(scratch: &Path, name: &str, token: &str, check_socket: bool) -> Result<(), String> {
    if !valid_name(name) || !valid_token(token) {
        return Err(format!("invalid secondary root or token: {name:?}"));
    }
    real_dir(scratch)?;
    let base = scratch.join(name);
    if check_socket && !eon_process::socket::socket_path_fits(&base.join("r").join(WORST_SOCKET)) {
        return Err(format!("path too long: {}", base.display()));
    }
    let mut mkdir = DirBuilder::new();
    mkdir.mode(0o700);
    for sub in ["", "r", "c", "s", "h"] {
        let dir = base.join(sub);
        mkdir
            .create(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let (rm, tm) = (real_dir(&base)?, real_dir(&base.join("r"))?);
    let mark = format!("{}\n", marker_value(token, &rm, &tm));
    fs::write(base.join(OWNER_MARK), mark).map_err(|e| format!("{OWNER_MARK}: {e}"))?;
    if let Ok(text) = read_regular(&scratch.join("config/config.toml")) {
        fs::write(base.join("c/config.toml"), text).map_err(|e| format!("copy config: {e}"))?;
    }
    Ok(())
}

pub(crate) fn verify_owned_root(scratch: &Path, root: &Path, token: &str) -> Result<(), String> {
    let name = root.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !valid_token(token) || root.parent() != Some(scratch) || !valid_name(name) {
        return Err(format!("unowned secondary root: {}", root.display()));
    }
    for anc in scratch.ancestors().filter(|a| a.parent().is_some()) {
        real_dir(anc)?;
    }
    let root_meta = real_dir(root)?;
    let canon_sc = fs::canonicalize(scratch).map_err(|e| e.to_string())?;
    if fs::canonicalize(root).map_err(|e| e.to_string())? != canon_sc.join(name) {
        return Err(format!("root escaped scratch: {}", root.display()));
    }
    let rt_meta = real_dir(&root.join("r"))?;
    for sub in ["c", "s", "h"] {
        real_dir(&root.join(sub))?;
    }
    if let Ok(pri) = fs::symlink_metadata(scratch.join("r"))
        && (rt_meta.dev(), rt_meta.ino()) == (pri.dev(), pri.ino())
    {
        return Err("secondary runtime matches primary".into());
    }
    for file in META_FILES {
        let p = root.join(file);
        if let Ok(m) = fs::symlink_metadata(&p)
            && (!m.is_file() || m.is_symlink())
        {
            return Err(format!("invalid secondary metadata file: {}", p.display()));
        }
    }
    if read_regular(&root.join(OWNER_MARK))?.trim() != marker_value(token, &root_meta, &rt_meta) {
        return Err(format!("ownership marker mismatch: {}", root.display()));
    }
    Ok(())
}

fn owned_pid(scratch: &Path, root: &Path, token: &str) -> Result<u32, String> {
    verify_owned_root(scratch, root, token)?;
    read_regular(&root.join("pid"))?
        .trim()
        .parse()
        .map_err(|_| "invalid secondary pid".into())
}

fn primary_generation(window_env: Option<&str>) -> Result<&str, String> {
    window_env
        .and_then(|w| w.strip_prefix("w-"))
        .filter(|g| !g.is_empty())
        .ok_or_else(|| "missing or invalid EON_BENCH_WINDOW".into())
}

fn owned_env(root: &Path, token: &str) -> Result<(u32, String, u32), String> {
    let pid = owned_pid(Path::new(SCRATCH), root, token)?;
    let want = root.join("r");
    if std::env::var_os("EON_RUNTIME_DIR").as_deref() != Some(want.as_os_str()) {
        return Err(format!("EON_RUNTIME_DIR must equal {}", want.display()));
    }
    let pri_win = std::env::var("EON_BENCH_WINDOW").ok();
    let pri_gen = primary_generation(pri_win.as_deref())?.to_owned();
    Ok((pid, pri_gen, parent_id()))
}

fn is_driver_child(stat: &Stat, driver_pid: u32) -> bool {
    stat.running && stat.parent == driver_pid && stat.pgrp == driver_pid
}

fn same_driver_child(stat: Option<&Stat>, start: &str, driver_pid: u32) -> bool {
    stat.is_some_and(|s| s.start == start && is_driver_child(s, driver_pid))
}

fn stop_target(
    ready_json: &str,
    pid: u32,
    disk: (u32, &str),
    pri_gen: &str,
    stat: Option<&Stat>,
    driver_pid: u32,
) -> Result<(String, String), String> {
    let rv = Value::parse(ready_json).map_err(|e| format!("ready: {e}"))?;
    let (win, gen_id, _, r_pid, r_ps) = ready_id(&rv, "ready")?;
    let start = r_ps.to_string();
    if r_pid != u64::from(pid) || disk.0 != pid || disk.1 != start {
        return Err("secondary pid/start does not match ready receipt".into());
    }
    if gen_id == pri_gen {
        return Err("secondary generation matches primary".into());
    }
    if !same_driver_child(stat, &start, driver_pid) {
        return Err("secondary supervisor is not the expected live driver child".into());
    }
    Ok((win, gen_id))
}

fn secondary_ready(root: &Path, token: &str, configured: bool) -> Result<i32, String> {
    let (pid, pri_gen, driver_pid) = owned_env(root, token)?;
    let eon = PathBuf::from(read_regular(&root.join("eon"))?.trim());
    let stat = process_state(pid)
        .filter(|s| is_driver_child(s, driver_pid))
        .ok_or("secondary supervisor is not a live child in the driver process group")?;
    let proc_start: u64 = stat.start.parse().map_err(|_| "non-numeric start ticks")?;
    fs::write(root.join("start"), format!("{}\n", stat.start)).map_err(|e| e.to_string())?;
    let step = step_until(Instant::now() + Duration::from_secs(30));
    let (w, p, inv) = readiness_with(configured, step, |_, args, end| {
        interrupt::check().map_err(|e| (true, e))?;
        if !same_driver_child(process_state(pid).as_ref(), &stat.start, driver_pid) {
            return Err((true, "secondary Eon exited or left driver pgrp".into()));
        }
        let out = run_tool(&eon, args, end).map_err(|e| (false, e))?;
        let text = String::from_utf8_lossy(&out).into_owned();
        Ok((text.clone(), text.trim().to_owned()))
    })?;
    interrupt::check()?;
    if !same_driver_child(process_state(pid).as_ref(), &stat.start, driver_pid) {
        return Err("secondary supervisor left driver process group".into());
    }
    let win = live_window_entry(&inv).ok_or("missing live secondary window")?;
    let generation = field(win, "generation");
    if generation.is_empty() || generation == pri_gen {
        return Err("secondary generation missing or matches primary".into());
    }
    let t = win
        .get("started_at")
        .and_then(Value::as_u64)
        .ok_or("missing started_at")?;
    let receipt = object([
        ("schema_version", 1u64.into()),
        ("window", w.into()),
        ("pane", p.into()),
        ("generation", generation.into()),
        ("started_at", t.into()),
        ("pid", u64::from(pid).into()),
        ("proc_start", proc_start.into()),
    ])
    .to_pretty();
    fs::write(root.join("ready"), &receipt).map_err(|e| e.to_string())?;
    print!("{receipt}");
    Ok(0)
}

fn exit_state(
    stat: Option<&Stat>,
    proc_exists: bool,
    start: &str,
    driver_pid: u32,
) -> Result<bool, String> {
    match stat {
        Some(s) if s.start == start => Ok(!s.running),
        Some(s) if s.parent == driver_pid => {
            Err("secondary start ticks do not match live child".into())
        }
        None if proc_exists => Err("unreadable /proc stat for live secondary pid".into()),
        _ => Ok(true),
    }
}

fn poll_exit(
    mut check: impl FnMut() -> Result<bool, String>,
    mut step: impl FnMut(bool) -> Option<Instant>,
) -> Result<bool, String> {
    while step(false).is_some() {
        if check()? {
            return Ok(true);
        }
        step(true);
    }
    check()
}

fn wait_for_exit(pid: u32, start: &str, driver_pid: u32, receipt: &Path) -> Result<i32, String> {
    let pd = format!("/proc/{pid}");
    let exited = poll_exit(
        || {
            interrupt::check()?;
            exit_state(
                process_state(pid).as_ref(),
                Path::new(&pd).exists(),
                start,
                driver_pid,
            )
        },
        step_until(Instant::now() + Duration::from_secs(15)),
    )?;
    interrupt::check()?;
    if !exited {
        return Err(format!("secondary supervisor {pid} did not exit"));
    }
    fs::write(receipt, format!("pid={pid}\nproc_start={start}\n"))
        .map_err(|e| format!("{}: {e}", receipt.display()))?;
    Ok(0)
}

fn wait_exit(root: &Path, token: &str, receipt: &Path) -> Result<i32, String> {
    let pid = owned_pid(Path::new(SCRATCH), root, token)?;
    let start = read_regular(&root.join("start"))?.trim().to_owned();
    let _: u64 = start.parse().map_err(|_| "invalid secondary start ticks")?;
    wait_for_exit(pid, &start, parent_id(), receipt)
}

fn secondary_stop(
    root: &Path,
    token: &str,
    pid_arg: &str,
    target: Option<(&Path, &Path)>,
) -> Result<i32, String> {
    let (dp, pg, drv) = owned_env(root, token)?;
    let pid: u32 = pid_arg.parse().map_err(|_| "invalid secondary pid")?;
    let rp = root.join("ready");
    if target.is_none() && fs::symlink_metadata(&rp).is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        return Ok(0);
    }
    let start = read_regular(&root.join("start"))?.trim().to_owned();
    let (rj, st) = (read_regular(&rp)?, process_state(pid));
    let (win, gen_id) = stop_target(&rj, pid, (dp, &start), &pg, st.as_ref(), drv)?;
    real_dir(&root.join("r/generations"))?;
    real_dir(&root.join("r/generations").join(&gen_id))?;
    let eon = PathBuf::from(read_regular(&root.join("eon"))?.trim());
    let lim = Duration::from_secs(if target.is_some() { 10 } else { 1 });
    let args = ["window", "stop", &win, "--generation", &gen_id, "--json"];
    let out = run_tool(&eon, &args, Instant::now() + lim)?;
    if let Some((stop_out, exit_out)) = target {
        fs::write(stop_out, out).map_err(|e| format!("{}: {e}", stop_out.display()))?;
        return wait_for_exit(pid, &start, drv, exit_out);
    }
    Ok(0)
}

fn ready_id(v: &Value, label: &str) -> Result<(String, String, u64, u64, u64), String> {
    let (w, g) = (field(v, "window"), field(v, "generation"));
    let u64f = |k| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    let (t, pid, ps) = (u64f("started_at"), u64f("pid"), u64f("proc_start"));
    if w.is_empty() || g.is_empty() || t == 0 || pid == 0 || ps == 0 {
        return Err(format!("{label}: incomplete supervisor identity"));
    }
    Ok((w.into(), g.into(), t, pid, ps))
}

fn arr<'a>(o: &'a Value, k: &str) -> &'a [Value] {
    o.get(k).and_then(Value::as_array).unwrap_or(&[])
}

fn vis(r: &Value, b: bool) -> bool {
    r.get("shown") == Some(&Value::Bool(b))
}

fn check_stop(v: &Value, window: &str, generation: &str) -> Result<(), String> {
    let ok = arr(v, "windows").iter().any(|entry| {
        let (w, rs) = (field(entry, "window"), arr(entry, "results"));
        (w == window || w == "w-default")
            && !rs.is_empty()
            && rs.iter().all(|r| r.get("error").is_none())
            && rs.iter().any(|r| {
                r.get("stopped")
                    .is_some_and(|s| field(s, "generation") == generation)
            })
    });
    ok.then_some(())
        .ok_or_else(|| format!("stop did not confirm {window}/{generation}"))
}

fn check_exit(text: &str, pid: u64, proc_start: u64) -> Result<(), String> {
    let want = format!("pid={pid}\nproc_start={proc_start}\nwait_status=0\n");
    text.lines()
        .eq(want.lines())
        .then_some(())
        .ok_or_else(|| format!("invalid exit receipt: {:?}", text.trim()))
}

pub(crate) fn valid_ps_id(id: &str) -> bool {
    id.strip_prefix("ps-").is_some_and(|hex| {
        hex.len() == 48 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn created_id_from(path: &Path) -> Result<String, String> {
    let v = Value::parse(&read_regular(path)?)?;
    let id = field(&v, "created_persistent_id");
    valid_ps_id(id)
        .then(|| id.to_owned())
        .ok_or_else(|| format!("{}: invalid created_persistent_id", path.display()))
}

fn check_new(v: &Value, l: &str, g: &str, s: &str, p: Option<&str>) -> Result<String, String> {
    if v.get("registration_error") != Some(&Value::Null) {
        return Err(format!("{l}: unexpected registration_error"));
    }
    let id = field(v, "created_persistent_id");
    let got = ["generation", "created", "session", "persistent_id"].map(|k| field(v, k));
    if got != [g, s, "s2", p.unwrap_or(id)] || !valid_ps_id(id) {
        return Err(format!("{l}: invalid session creation reply"));
    }
    Ok(id.into())
}

type Row<'a> = (&'a str, &'a str, &'a str, bool);

fn check_live(v: &Value, l: &str, g: &str, u: Option<&str>, exp: &[Row]) -> Result<(), String> {
    let rows = arr(v, "sessions");
    if let Some(n) = u
        && rows.iter().filter(|r| field(r, "name") == n).count() != 1
    {
        return Err(format!("{l}: expected 1 live {n}"));
    }
    let has = |&(id, p, n, b): &Row| {
        rows.iter().any(|r| {
            [field(r, "id"), field(r, "persistent_id"), field(r, "name")] == [id, p, n] && vis(r, b)
        })
    };
    if field(v, "generation") != g
        || field(v, "session") != "s2"
        || rows.iter().filter(|r| vis(r, true)).count() != 1
        || !exp.iter().all(has)
    {
        return Err(format!("{l}: live sessions mismatch"));
    }
    Ok(())
}

fn verify_restart(
    primary_window: &str,
    get: impl Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    let json = |n: &str| Value::parse(&get(n)?).map_err(|e| format!("{n}: {e}"));
    let v1 = |n: &str| {
        let v = json(n)?;
        (v.get("schema_version").and_then(Value::as_u64) == Some(1))
            .then_some(v)
            .ok_or_else(|| format!("{n}: expected schema_version 1"))
    };
    OutputSize::DEFAULT.check_outputs(&json("outputs.json")?)?;
    let (pb_v, pa_v) = (v1("primary-before.json")?, v1("primary-after.json")?);
    let pri_gen = field(&pb_v, "generation");
    if pri_gen.is_empty()
        || field(&pb_v, "window") != primary_window
        || field(&pa_v, "window") != primary_window
        || field(&pa_v, "generation") != pri_gen
        || active_pane(&pb_v).is_none()
        || active_pane(&pa_v).is_none()
    {
        return Err(format!(
            "primary window {primary_window} changed or not live"
        ));
    }
    let pls = |n: &str| -> Result<_, String> {
        let v = v1(n)?;
        let (s, rows) = (field(&v, "session"), arr(&v, "sessions"));
        if (field(&v, "window"), field(&v, "generation")) != (primary_window, pri_gen)
            || s.is_empty()
            || rows.iter().filter(|r| vis(r, true)).count() != 1
            || !rows.iter().any(|r| field(r, "id") == s && vis(r, true))
        {
            return Err(format!("{n}: invalid primary session listing"));
        }
        let k = ["id", "persistent_id", "name", "shown"];
        let out: Vec<_> = rows.iter().map(|r| k.map(|f| r.get(f).cloned())).collect();
        Ok((s.to_owned(), out))
    };
    if pls("primary-ls-before.json")? != pls("primary-ls-after.json")? {
        return Err("primary sessions changed".into());
    }
    let (w1, g1, t1, p1, ps1) = ready_id(&v1("s1-ready-1.json")?, "s1-ready-1.json")?;
    let (w2, g2, t2, p2, ps2) = ready_id(&v1("s1-ready-2.json")?, "s1-ready-2.json")?;
    if g1 == pri_gen || g2 == pri_gen || g2 == g1 || t2 <= t1 || ps2 <= ps1 {
        return Err("secondary supervisor identity did not advance across restart".into());
    }
    check_stop(&v1("s1-stop-1.json")?, &w1, &g1)?;
    check_exit(&get("s1-exit-1.txt")?, p1, ps1)?;
    check_stop(&v1("s1-stop-2.json")?, &w2, &g2)?;
    check_exit(&get("s1-exit-2.txt")?, p2, ps2)?;
    if v1("s1-win-offline.json")?
        .get("windows")
        .and_then(Value::as_array)
        != Some(&[])
    {
        return Err("s1-win-offline.json still reports a window".into());
    }
    let pa = check_new(&v1("s1-new-a.json")?, "s1-new-a.json", &g1, "s2", None)?;
    let pb = check_new(&v1("s1-new-b.json")?, "s1-new-b.json", &g1, "s3", Some(&pa))?;
    let pc = check_new(&v1("s1-new-c.json")?, "s1-new-c.json", &g1, "s4", Some(&pa))?;
    if pa == pb || pa == pc || pb == pc {
        return Err("duplicate created_persistent_id".into());
    }
    let r3 = ("s3", pb.as_str(), "dup", false);
    let r4 = ("s4", pc.as_str(), "dup", false);
    let (ro_nm, rp_nm) = ("renamed-one", "renamed-persist");
    for (i, ids, prev, next, dups) in [
        (1, ["s2", "s3"], None, ro_nm, &[r3][..]),
        (2, ["s3", "s4"], Some(ro_nm), rp_nm, &[r3, r4]),
    ] {
        let rf = format!("s1-dup-refusal-{i}");
        let (rc, rv) = (get(&format!("{rf}.rc"))?, v1(&format!("{rf}.json"))?);
        if rc.trim() != "1" {
            return Err(format!("{rf}: expected exit 1, got {}", rc.trim()));
        }
        let e = rv.get("error");
        if e.map(|e| field(e, "code")) != Some("ambiguous-session") {
            return Err(format!("{rf}: expected ambiguous-session error"));
        }
        let mut got: Vec<_> = e
            .and_then(|e| field(e, "detail").strip_prefix("session dup matches "))
            .map_or(vec![], |s| s.split(", ").collect());
        got.sort_unstable();
        if got != ids {
            return Err(format!("{rf}: expected matching ids {ids:?}"));
        }
        let mut exp = vec![("s2", pa.as_str(), prev.unwrap_or("dup"), true)];
        exp.extend_from_slice(dups);
        let lr = format!("s1-ls-refusal-{i}.json");
        check_live(&v1(&lr)?, &lr, &g1, prev, &exp)?;
        let rn = format!("s1-rename-{i}.json");
        let rnv = v1(&rn)?;
        let ok_rn = rnv.get("error").is_none()
            && rnv.get("registration_error") == Some(&Value::Null)
            && (field(&rnv, "generation"), field(&rnv, "session")) == (g1.as_str(), "s2")
            && field(&rnv, "persistent_id") == pa;
        if !ok_rn {
            return Err(format!("{rn}: invalid session rename reply"));
        }
        exp[0].2 = next;
        let ls = format!("s1-ls-{i}.json");
        check_live(&v1(&ls)?, &ls, &g1, Some(next), &exp)?;
    }
    for name in ["s1-reg-offline.json", "s1-reg-after.json"] {
        let v = v1(name)?;
        let rows = arr(&v, "registrations");
        if rows.iter().filter(|r| field(r, "name") == rp_nm).count() != 1 {
            return Err(format!("{name}: expected 1 {rp_nm}"));
        }
        for (p, l) in [(pa.as_str(), rp_nm), (&pb, "dup"), (&pc, "dup")] {
            if !rows
                .iter()
                .any(|r| field(r, "persistent_id") == p && field(r, "name") == l)
            {
                return Err(format!("{name}: missing ({p}, {l})"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proof_helper::PrivateTemp;
    use std::collections::BTreeMap;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn secondary_init_and_owned_root_reject_primary_paths_and_existing_dirs() {
        let tmp = PrivateTemp::create(&std::env::temp_dir()).unwrap();
        let sc = fs::canonicalize(&tmp.0).unwrap();
        let tok = "run-token-0123456789abcdef";
        fs::create_dir(sc.join("config")).unwrap();
        fs::write(sc.join("config/config.toml"), b"[shell]\n").unwrap();
        let worst = Path::new(SCRATCH).join("s1/r").join(WORST_SOCKET);
        assert!(eon_process::socket::socket_path_fits(&worst));
        for bad in [
            "", ".", "..", "/tmp/p", "/abs", "s1/r", "s1/../r", "state", "r", "config",
        ] {
            assert!(init_root_in(&sc, bad, tok, false).is_err());
        }
        assert!(init_root_in(&sc, "s1", "short", false).is_err());
        let deep = sc.join("x".repeat(60));
        fs::create_dir(&deep).unwrap();
        assert!(init_root_in(&deep, "s1", tok, true).is_err());
        init_root_in(&sc, "s1", tok, false).unwrap();
        let s1 = sc.join("s1");
        for sub in ["", "r", "c", "s", "h"] {
            let m = fs::metadata(s1.join(sub)).unwrap().permissions().mode() & 0o777;
            assert_eq!(m, 0o700);
        }
        assert_eq!(fs::read(s1.join("c/config.toml")).unwrap(), b"[shell]\n");
        fs::create_dir(sc.join("s2")).unwrap();
        for existing in ["s1", "s2"] {
            assert!(init_root_in(&sc, existing, tok, false).is_err());
        }
        fs::write(s1.join("pid"), b"42\n").unwrap();
        assert_eq!(owned_pid(&sc, &s1, tok).unwrap(), 42);
        let check = |p: &Path| verify_owned_root(&sc, p, tok);
        assert!(verify_owned_root(&sc, &s1, "wrong-token-0123456789").is_err());
        assert!(check(&sc.join("s2")).is_err() && check(&sc).is_err());
        assert!(verify_owned_root(&deep, &s1, tok).is_err());
        symlink(&sc, sc.join("s3")).unwrap();
        init_root_in(&sc, "s4", tok, false).unwrap();
        fs::remove_dir(sc.join("s4/r")).unwrap();
        symlink(s1.join("r"), sc.join("s4/r")).unwrap();
        init_root_in(&sc, "s5", tok, false).unwrap();
        fs::remove_file(sc.join("s5").join(OWNER_MARK)).unwrap();
        symlink(s1.join(OWNER_MARK), sc.join("s5").join(OWNER_MARK)).unwrap();
        for bad in ["s3", "s4", "s5"] {
            assert!(check(&sc.join(bad)).is_err());
        }
        for bad_meta in ["pid", "eon.log", "ready"] {
            let name = format!("s6_{}", &bad_meta[..1]);
            init_root_in(&sc, &name, tok, false).unwrap();
            symlink(s1.join("pid"), sc.join(&name).join(bad_meta)).unwrap();
            assert!(check(&sc.join(&name)).is_err());
        }
        let s7 = sc.join("s7");
        for sub in ["", "r", "c", "s", "h"] {
            fs::create_dir(s7.join(sub)).unwrap();
        }
        fs::copy(s1.join(OWNER_MARK), s7.join(OWNER_MARK)).unwrap();
        assert!(check(&s7).unwrap_err().contains("ownership marker"));
        let (anc, real_anc) = (sc.join("anc"), sc.join("real_anc"));
        let anc_p = anc.join("p");
        fs::create_dir_all(&anc_p).unwrap();
        init_root_in(&anc_p, "s1", tok, false).unwrap();
        fs::rename(&anc, &real_anc).unwrap();
        symlink(&real_anc, &anc).unwrap();
        let e = verify_owned_root(&anc_p, &anc_p.join("s1"), tok).unwrap_err();
        assert!(e.contains("real dir"));
        let (pa, pb, nf) = (
            format!("ps-{:048x}", 1u8),
            format!("ps-{:048x}", 2u8),
            sc.join("nf.json"),
        );
        let put = |b: String| fs::write(&nf, format!(r#"{{"persistent_id":"{pa}"{b}}}"#)).unwrap();
        put(format!(r#","created_persistent_id":"{pb}""#));
        assert_eq!(created_id_from(&nf).unwrap(), pb);
        symlink(&nf, sc.join("nf-link.json")).unwrap();
        assert!(created_id_from(&sc.join("nf-link.json")).is_err());
        for bad in [r#","created_persistent_id":"ps-bad""#, ""] {
            put(bad.into());
            assert!(created_id_from(&nf).is_err());
        }
        assert_eq!(run("secondary-id", &[]), Ok(2));
    }

    #[test]
    fn driver_child_stop_identity_and_poll_exit_are_bounded_and_scoped() {
        let mk = |running, parent, pgrp| Stat {
            start: "100".into(),
            running,
            exiting: false,
            parent,
            pgrp,
        };
        let (live, dead) = (mk(true, 50, 50), mk(false, 50, 50));
        assert!(is_driver_child(&live, 50) && !is_driver_child(&dead, 50));
        assert!(!is_driver_child(&mk(true, 99, 50), 50) && !is_driver_child(&mk(true, 50, 77), 50));
        assert!(same_driver_child(Some(&live), "100", 50));
        assert!(!same_driver_child(Some(&mk(true, 50, 77)), "100", 50));
        assert!(!same_driver_child(Some(&live), "200", 50) && !same_driver_child(None, "100", 50));
        assert_eq!(primary_generation(Some("w-gp")).unwrap(), "gp");
        assert!(primary_generation(None).is_err() && primary_generation(Some("bad")).is_err());
        let rj = r#"{"window":"w-g1","generation":"g1","started_at":1,"pid":42,"proc_start":100}"#;
        let stop_ok = |p, dp, ds, pg, st| stop_target(rj, p, (dp, ds), pg, st, 50);
        assert!(stop_ok(42, 42, "100", "gp", Some(&live)).is_ok());
        assert!(stop_target("{}", 42, (42, "100"), "gp", Some(&live), 50).is_err());
        for (p, dp, ds, pg, st) in [
            (99, 42, "100", "gp", Some(&live)),
            (42, 99, "100", "gp", Some(&live)),
            (42, 42, "200", "gp", Some(&live)),
            (42, 42, "100", "g1", Some(&live)),
            (42, 42, "100", "gp", None),
        ] {
            assert!(stop_ok(p, dp, ds, pg, st).is_err());
        }
        assert_eq!(exit_state(Some(&live), true, "100", 50), Ok(false));
        assert_eq!(exit_state(Some(&dead), true, "100", 50), Ok(true));
        assert!(exit_state(Some(&live), true, "999", 50).is_err());
        assert!(exit_state(None, true, "100", 50).is_err());
        assert_eq!(exit_state(None, false, "100", 50), Ok(true));
        let end = Instant::now();
        let step = |mut n: u8| {
            move |w| {
                n = n.saturating_sub(u8::from(w));
                (n > 0).then_some(end)
            }
        };
        let mut st = [false, false, true].into_iter();
        assert_eq!(
            poll_exit(|| Ok(st.next().unwrap_or(true)), step(8)),
            Ok(true)
        );
        assert_eq!(poll_exit(|| Ok(false), step(3)), Ok(false));
    }

    #[test]
    fn verify_restart_proves_real_restart_and_isolation() {
        let (pb_k, pa_k) = ("primary-before.json", "primary-after.json");
        let (plb, pla) = ("primary-ls-before.json", "primary-ls-after.json");
        let (r1, r2) = ("s1-ready-1.json", "s1-ready-2.json");
        let (s1, s2) = ("s1-stop-1.json", "s1-stop-2.json");
        let (e1, e2) = ("s1-exit-1.txt", "s1-exit-2.txt");
        let (na, nb, nc) = ("s1-new-a.json", "s1-new-b.json", "s1-new-c.json");
        let (dr1, dj1) = ("s1-dup-refusal-1.rc", "s1-dup-refusal-1.json");
        let (dr2, dj2) = ("s1-dup-refusal-2.rc", "s1-dup-refusal-2.json");
        let (lr1, lr2) = ("s1-ls-refusal-1.json", "s1-ls-refusal-2.json");
        let (rn1, rn2) = ("s1-rename-1.json", "s1-rename-2.json");
        let (l1, l2) = ("s1-ls-1.json", "s1-ls-2.json");
        let (ro, ra) = ("s1-reg-offline.json", "s1-reg-after.json");
        let id = |n: u8| format!("ps-{n:048x}");
        let (p0, pa, pb, pc, pd) = (id(0), id(1), id(2), id(3), id(4));
        let v1 = |b: String| format!(r#"{{"schema_version":1,{b}}}"#);
        let pri = |w: &str, g: &str, l: bool| {
            v1(format!(
                r#""window":"{w}","generation":"{g}","active_tab":"t1","tabs":[{{"id":"t1","pending":false,"panes":[{{"id":"p1","live":{l}}}]}}]"#
            ))
        };
        let r = |s: &str, p: &str, n: &str, sh: &str| {
            format!(r#"{{"id":"{s}","persistent_id":"{p}","name":{n}{sh}}}"#)
        };
        let (t, f) = (r#","shown":true"#, r#","shown":false"#);
        let ls = |g: &str, c: &str, rs: &[&str]| {
            v1(format!(
                r#""generation":"{g}","session":"{c}","sessions":[{}]"#,
                rs.join(",")
            ))
        };
        let pls = |g: &str, c: &str, n: &str, a, b| {
            let rs = [r("s1", &p0, n, a), r("s2", &pd, "null", b)].join(",");
            v1(format!(
                r#""window":"wp","generation":"{g}","session":"{c}","sessions":[{rs}]"#
            ))
        };
        let rdy = |w: &str, g: &str, tm: u64, p: u64, ps: u64| {
            v1(format!(
                r#""window":"{w}","pane":"p1","generation":"{g}","started_at":{tm},"pid":{p},"proc_start":{ps}"#
            ))
        };
        let stop = |g: &str, x: &str| {
            v1(format!(
                r#""windows":[{{"window":"w-default","results":[{{"stopped":{{"generation":"{g}","terminals":["t1"]}}{x}}}]}}]"#
            ))
        };
        let ex = |p: u64, ps: u64, rc: i32| format!("pid={p}\nproc_start={ps}\nwait_status={rc}\n");
        let mk = |g: &str, s: &str, id: &str, sel: &str, sp: &str, e: &str| {
            v1(format!(
                r#""generation":"{g}","created":"{s}","created_persistent_id":"{id}","session":"{sel}","persistent_id":"{sp}"{e}"#
            ))
        };
        let ref_j = |c: &str, d: &str| {
            v1(format!(
                r#""error":{{"code":"{c}","detail":"session dup matches {d}"}}"#
            ))
        };
        let ren = |g: &str, s: &str, p: &str, x: &str| {
            v1(format!(
                r#""generation":"{g}","session":"{s}","persistent_id":"{p}"{x}"#
            ))
        };
        let reg = |rs: &[(&str, &str)]| {
            let s: Vec<_> = rs
                .iter()
                .map(|(p, n)| format!(r#"{{"persistent_id":"{p}","name":"{n}"}}"#))
                .collect();
            v1(format!(r#""registrations":[{}]"#, s.join(",")))
        };
        let (dup, r_one, r_per) = (r#""dup""#, r#""renamed-one""#, r#""renamed-persist""#);
        let (amb, rp) = ("ambiguous-session", "renamed-persist");
        let rn_ok = r#","registration_error":null"#;
        let (s1f, s1t) = (r("s1", &p0, "null", f), r("s1", &p0, "null", t));
        let (r2d, r2o) = (r("s2", &pa, dup, t), r("s2", &pa, r_one, t));
        let (r2p, r3, r4) = (
            r("s2", &pa, r_per, t),
            r("s3", &pb, dup, f),
            r("s4", &pc, dup, f),
        );
        let reg_ok = |a: &str, b: &str, c: &str| reg(&[(a, rp), (b, "dup"), (c, "dup")]);
        let m1 = |a: &str, b: &str| ls("g1", "s2", &[a, b, &r3]);
        let m2 = |a: &str, b: &str, d: &str| ls("g1", "s2", &[a, b, &r3, d]);
        let out_ok = r#"[{"active":true,"current_mode":{"width":1280,"height":800},"scale":1}]"#;
        let ok = BTreeMap::from([
            ("outputs.json", out_ok.into()),
            (pb_k, pri("wp", "gp", true)),
            (pa_k, pri("wp", "gp", true)),
            (plb, pls("gp", "s1", "null", t, f)),
            (pla, pls("gp", "s1", "null", t, f)),
            (r1, rdy("w-g1", "g1", 1000, 10, 500)),
            (r2, rdy("w-g2", "g2", 2000, 11, 900)),
            (s1, stop("g1", "")),
            (s2, stop("g2", "")),
            (e1, ex(10, 500, 0)),
            (e2, ex(11, 900, 0)),
            ("s1-win-offline.json", v1(r#""windows":[]"#.into())),
            (na, mk("g1", "s2", &pa, "s2", &pa, rn_ok)),
            (nb, mk("g1", "s3", &pb, "s2", &pa, rn_ok)),
            (nc, mk("g1", "s4", &pc, "s2", &pa, rn_ok)),
            (dr1, "1\n".into()),
            (dj1, ref_j(amb, "s2, s3")),
            (lr1, m1(&s1f, &r2d)),
            (rn1, ren("g1", "s2", &pa, rn_ok)),
            (l1, m1(&s1f, &r2o)),
            (dr2, "1\n".into()),
            (dj2, ref_j(amb, "s4, s3")),
            (lr2, m2(&s1f, &r2o, &r4)),
            (rn2, ren("g1", "s2", &pa, rn_ok)),
            (l2, m2(&s1f, &r2p, &r4)),
            (ro, reg_ok(&pa, &pb, &pc)),
            (ra, reg_ok(&pa, &pb, &pc)),
        ]);
        let run_map = |m: &BTreeMap<&str, String>, w: &str| {
            verify_restart(w, |k| {
                m.get(k).cloned().ok_or_else(|| format!("missing {k}"))
            })
        };
        assert!(run_map(&ok, "wp").is_ok());
        assert!(
            run_map(&ok, "other")
                .unwrap_err()
                .contains("primary window")
        );
        let mut no_ex = ok.clone();
        no_ex.remove(e1);
        assert!(run_map(&no_ex, "wp").unwrap_err().contains("missing"));
        let red = |edits: &[(&str, String)], want: &str| {
            let mut m = ok.clone();
            for (k, v) in edits {
                m.insert(k, v.clone());
            }
            let e = run_map(&m, "wp").unwrap_err();
            assert!(e.contains(want), "got {e:?}, want {want:?}");
        };
        let chk = |k: &str, v: String, w: &str| red(&[(k, v)], &format!("{k}: {w}"));
        let bad_scale = r#"[{"active":true,"current_mode":{"width":1280,"height":800},"scale":2}]"#;
        let live_win = v1(r#""windows":[{"state":"live","current":true,"id":"w-default"}]"#.into());
        let (io_err, p_chg) = (r#","registration_error":"io""#, "primary sessions changed");
        for (k, v, want) in [
            ("outputs.json", bad_scale.into(), "scale"),
            (pb_k, pri("other", "gp", true), "primary window"),
            (pb_k, pri("wp", "gp", false), "primary window"),
            (pa_k, pri("other", "gp", true), "primary window"),
            (pa_k, pri("wp", "gp2", true), "primary window"),
            (pa_k, pri("wp", "gp", false), "primary window"),
            (pla, pls("gp", "s1", r_per, t, f), p_chg),
            (pla, pls("gp", "s2", "null", f, t), p_chg),
            (r1, rdy("", "g1", 1000, 10, 500), "incomplete"),
            (r1, rdy("w-g1", "", 1000, 10, 500), "incomplete"),
            (r1, rdy("w-g1", "g1", 0, 10, 500), "incomplete"),
            (r1, rdy("w-g1", "g1", 1000, 0, 500), "incomplete"),
            (r1, rdy("w-g1", "g1", 1000, 10, 0), "incomplete"),
            (r2, rdy("w-g2", "g2", 1000, 11, 900), "did not advance"),
            (s1, v1(r#""windows":[]"#.into()), "stop did not confirm"),
            (s1, stop("g9", ""), "stop did not confirm"),
            (s1, stop("g1", r#","error":"boom""#), "stop did not confirm"),
            (s2, v1(r#""windows":[]"#.into()), "stop did not confirm"),
            (s2, stop("g9", ""), "stop did not confirm"),
            (e1, ex(10, 500, 1), "invalid exit"),
            (e1, ex(99, 500, 0), "invalid exit"),
            (e1, ex(10, 999, 0), "invalid exit"),
            (e2, "pid=11\nproc_start=900\n".into(), "invalid exit"),
            ("s1-win-offline.json", live_win, "still reports"),
            (dr1, "0\n".into(), "s1-dup-refusal-1: expected exit 1"),
            (dr2, "2\n".into(), "s1-dup-refusal-2: expected exit 1"),
        ] {
            red(&[(k, v)], want);
        }
        let (mm, inv, unx) = ("live sessions mismatch", "invalid", "unexpected");
        chk(na, mk("g2", "s2", &pa, "s2", &pa, rn_ok), inv);
        chk(na, mk("g1", "s9", &pa, "s2", &pa, rn_ok), inv);
        chk(na, mk("g1", "s2", &pa, "s2", &pa, io_err), unx);
        chk(na, mk("g1", "s2", &pa, "s2", &pa, ""), unx);
        chk(nb, mk("g2", "s3", &pb, "s2", &pa, rn_ok), inv);
        chk(nb, mk("g1", "s9", &pb, "s2", &pa, rn_ok), inv);
        chk(nb, mk("g1", "s3", &pb, "s3", &pa, rn_ok), inv);
        chk(nb, mk("g1", "s3", &pb, "s2", &pb, rn_ok), inv);
        chk(nb, mk("g1", "s3", &pb, "s2", &pa, io_err), unx);
        chk(nc, mk("g1", "s9", &pc, "s2", &pa, rn_ok), inv);
        chk(nc, mk("g1", "s4", &pc, "s4", &pa, rn_ok), inv);
        chk(nc, mk("g1", "s4", &pc, "s2", &pc, rn_ok), inv);
        chk(nc, mk("g1", "s4", &pc, "s2", &pa, io_err), unx);
        let e1m = "expected 1 live renamed-one";
        let (e2m, erp) = (
            "expected 1 live renamed-persist",
            "expected 1 renamed-persist",
        );
        let rf = |k: &str, c, d, w| red(&[(k, ref_j(c, d))], &format!("{}: {w}", &k[..16]));
        chk(pla, pls("g9", "s1", "null", t, f), inv);
        rf(dj1, "unknown-session", "s2, s3", "expected ambiguous");
        rf(dj1, amb, "s2, s3, s4", "expected matching ids");
        rf(dj2, "registry-busy", "s3, s4", "expected ambiguous");
        rf(dj2, amb, "s3, s40", "expected matching ids");
        let (s3t, s2df) = (r("s3", &pb, dup, t), r("s2", &pa, dup, f));
        let s2of = r("s2", &pa, r_one, f);
        chk(lr1, ls("g1", "s3", &[&s1f, &s2df, &s3t]), mm);
        chk(lr2, ls("g1", "s3", &[&s1f, &s2of, &s3t, &r4]), mm);
        let rn_io = r#","registration_error":"io""#;
        let rn_e = r#","registration_error":null,"error":{}"#;
        chk(rn1, ren("g1", "s3", &pa, rn_ok), inv);
        chk(rn1, ren("g1", "s2", &pb, rn_ok), inv);
        chk(rn1, ren("g2", "s2", &pa, rn_ok), inv);
        chk(rn1, ren("g1", "s2", &pa, rn_io), inv);
        chk(rn1, ren("g1", "s2", &pa, ""), inv);
        chk(rn2, ren("g1", "s3", &pa, rn_ok), inv);
        chk(rn2, ren("g1", "s2", &pb, rn_ok), inv);
        chk(rn2, ren("g1", "s2", &pa, rn_e), inv);
        chk(l1, m1(&r("s1", &p0, r_one, f), &r2o), e1m);
        chk(l2, m2(&r("s1", &p0, r_per, f), &r2p, &r4), e2m);
        chk(l1, m1(&s1f, &r2d), e1m);
        chk(l2, m2(&s1f, &r2o, &r4), e2m);
        chk(l1, ls("g2", "s2", &[&s1f, &r2o, &r3]), mm);
        chk(l1, ls("g1", "s3", &[&s1f, &r2o, &r3]), mm);
        chk(l1, m1(&s1t, &s2of), mm);
        chk(l1, m1(&s1t, &r2o), mm);
        chk(l2, m2(&s1f, &r("s9", &pa, r_per, t), &r4), mm);
        chk(l2, m2(&s1f, &r("s2", &pd, r_per, t), &r4), mm);
        chk(l2, m2(&s1f, &r2p, &r("s4", &pd, dup, f)), mm);
        chk(l2, m2(&s1f, &r2p, &r("s4", &pc, r#""x""#, f)), mm);
        chk(l2, m2(&s1f, &r2p, &r("s4", &pc, dup, "")), mm);
        let d3 = [(&*pa, "dup"), (&pb, "dup"), (&pc, "dup")];
        let reg4 = |x: &str, y: &str| reg(&[(&pa, x), (&pd, y), (&pb, "dup"), (&pc, "dup")]);
        chk(ro, reg(&d3), erp);
        chk(ra, reg(&d3), erp);
        chk(ra, reg4(rp, rp), erp);
        chk(ra, reg4("dup", rp), "missing");
        chk(ra, reg_ok(&pa, &pb, &pd), "missing");
        red(&[(ro, ok[ro].replacen('1', "2", 1))], "schema_version 1");
        let (p_e, adv) = (pri("wp", "", true), "did not advance");
        red(&[(pb_k, p_e.clone()), (pa_k, p_e)], "primary window");
        red(
            &[(r2, rdy("w-g1", "g1", 2000, 11, 900)), (s2, stop("g1", ""))],
            adv,
        );
        red(
            &[(r2, rdy("w-g2", "g2", 2000, 11, 500)), (e2, ex(11, 500, 0))],
            adv,
        );
        for cg in ["g1", "g2"] {
            let (p, x) = (pri("wp", cg, true), pls(cg, "s1", "null", t, f));
            red(
                &[(pb_k, p.clone()), (pa_k, p), (plb, x.clone()), (pla, x)],
                adv,
            );
        }
        let sub_all = |from: &str, to: &str, want: &str| {
            let m: BTreeMap<_, _> = ok.iter().map(|(&k, v)| (k, v.replace(from, to))).collect();
            let e = run_map(&m, "wp").unwrap_err();
            assert!(e.contains(want), "got {e:?}, want {want:?}");
        };
        sub_all(&pb, &pa, "duplicate created_persistent_id");
        sub_all(&pc, &pa, "duplicate created_persistent_id");
        sub_all(&pc, &pb, "duplicate created_persistent_id");
        sub_all(&pa, "ps-bad", "s1-new-a.json: invalid");
        sub_all(&pb, "ps-bad", "s1-new-b.json: invalid");
        sub_all(&pc, "ps-bad", "s1-new-c.json: invalid");
    }
}
