//! Registry fixtures for the installed proof (7.1.2-RC and I2). Every verb runs
//! only inside the `eon-bench installed` harness, and touches a store only under
//! a secondary root that `secondary-init` created with this run's token.

use crate::json::Value;
use crate::secondary::{read_regular, real_dir, verify_owned_root};
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const SCRATCH: &str = "/tmp/p";
const FAULT_CODES: [&str; 2] = ["registry-busy", "registry-uncertain"];
// Copied from eon/crates/eon/tests/workspace_control.rs:10527-10541 (serde_json key order).
const SEED: [(&str, &str); 4] = [
    ("registry.lock", ""),
    (
        "allocator.json",
        r#"{"format":1,"namespace":"0123456789abcdef0123456789abcdef","sequence":2}"#,
    ),
    (
        "0123456789abcdef0123456789abcdef0000000000000001.json",
        r#"{"format":1,"id":"0123456789abcdef0123456789abcdef0000000000000001","name":"a\"b"}"#,
    ),
    (
        "0123456789abcdef0123456789abcdef0000000000000002.json",
        r#"{"format":1,"id":"0123456789abcdef0123456789abcdef0000000000000002"}"#,
    ),
];
// The projections asserted at eon/crates/eon/tests/workspace_control.rs:10552-10567.
const RC_LIST: &str = r#"{"schema_version":1,"registrations":[{"persistent_id":"ps-0123456789abcdef0123456789abcdef0000000000000001","name":"a\"b"},{"persistent_id":"ps-0123456789abcdef0123456789abcdef0000000000000002","name":null}]}"#;
const RC_ONE: &str = r#"{"schema_version":1,"persistent_id":"ps-0123456789abcdef0123456789abcdef0000000000000001","name":"a\"b"}"#;

pub(super) fn run(sub: &str, args: &[String]) -> Result<i32, String> {
    // Arity first: a malformed call must not create `out`.
    let arity = (sub, args.len());
    if !matches!(
        arity,
        ("fx-harness", 0) | ("registry-seed", 2) | ("check-registry", 1 | 3)
    ) {
        return Ok(2);
    }
    if !cfg!(target_os = "linux") {
        return Err(format!(
            "proof-helper {sub} requires the Linux installed harness"
        ));
    }
    let scratch = Path::new(SCRATCH);
    let comm = fs::read_to_string("/proc/1/comm").map_err(|e| format!("/proc/1/comm: {e}"))?;
    let out = harness(&comm, scratch, sub == "fx-harness")?;
    let row = match (sub, args) {
        ("fx-harness", []) => return Ok(0),
        ("registry-seed", [name, tok]) => return seed(&owned(scratch, name, tok)?).map(|()| 0),
        ("check-registry", [row, name, tok]) if row == "rc" => {
            check_rc(&out, &owned(scratch, name, tok)?).map(|()| row)?
        }
        ("check-registry", [row]) if row == "i2" => check_i2(&out).map(|()| row)?,
        _ => return Ok(2),
    };
    write_new(&out.join(format!("check-{row}.txt")), &format!("{row}\n")).map(|()| 0)
}

/// Refuses anything but the harness: PID 1 is its `bwrap`, and both `/tmp/p`
/// and `/tmp/p/out` are real euid-owned 0700 directories. `create` makes `out`.
fn harness(comm: &str, scratch: &Path, create: bool) -> Result<PathBuf, String> {
    if comm != "bwrap\n" {
        return Err("not inside the eon-bench installed harness".into());
    }
    let out = scratch.join("out");
    for (dir, make) in [(scratch, false), (out.as_path(), create)] {
        if make {
            DirBuilder::new()
                .mode(0o700)
                .create(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let meta = fs::symlink_metadata(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let euid = rustix::process::geteuid().as_raw();
        if !meta.is_dir() || meta.uid() != euid || meta.mode() & 0o777 != 0o700 {
            return Err(format!("not a private directory: {}", dir.display()));
        }
    }
    Ok(out)
}

fn owned(scratch: &Path, name: &str, token: &str) -> Result<PathBuf, String> {
    let root = scratch.join(name);
    verify_owned_root(scratch, &root, token).map(|()| root)
}

fn write_new(path: &Path, text: &str) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Seeds a raw format-1 store (no `ps-` on disk); nothing may exist yet.
fn seed(root: &Path) -> Result<(), String> {
    let dir = root.join("s/eon/sessions");
    for d in [root.join("s/eon"), dir.clone()] {
        DirBuilder::new()
            .mode(0o700)
            .create(&d)
            .map_err(|e| format!("{}: {e}", d.display()))?;
    }
    SEED.iter()
        .try_for_each(|(name, text)| write_new(&dir.join(name), text))
}

fn count(dir: &Path) -> Result<usize, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(entries.count())
}

/// `s/eon` holds only `sessions`, which holds exactly the `SEED` regular files.
fn store_intact(root: &Path) -> Result<(), String> {
    let eon = root.join("s/eon");
    let dir = eon.join("sessions");
    real_dir(&eon)?;
    real_dir(&dir)?;
    if count(&eon)? != 1 || count(&dir)? != SEED.len() {
        return Err(format!("store gained or lost entries: {}", eon.display()));
    }
    for (name, text) in SEED {
        if read_regular(&dir.join(name))? != text {
            return Err(format!("store bytes changed: {name}"));
        }
    }
    Ok(())
}

/// A recorded command: its exit status (`NAME.rc`) and parsed stdout.
fn reply(out: &Path, name: &str) -> Result<(i32, Value), String> {
    let rc = read_regular(&out.join(format!("{name}.rc")))?;
    let rc = rc
        .trim()
        .parse()
        .map_err(|_| format!("{name}.rc: bad status"))?;
    let value = Value::parse(&read_regular(&out.join(format!("{name}.json")))?)
        .map_err(|e| format!("{name}.json: {e}"))?;
    if value.get("schema_version").and_then(Value::as_u64) != Some(1) {
        return Err(format!("{name}.json: schema_version is not 1"));
    }
    Ok((rc, value))
}

/// Exact JSON equality with `want`: each of its fields once, in any order.
fn same(got: &Value, want: &Value) -> bool {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            g.len() == w.len()
                && w.iter()
                    .all(|(k, v)| got.get(k).is_some_and(|x| same(x, v)))
        }
        (Value::Array(g), Value::Array(w)) => {
            g.len() == w.len() && g.iter().zip(w).all(|(x, v)| same(x, v))
        }
        _ => got == want,
    }
}

/// Both queries answer with the seed's exact projection and leave its bytes alone.
fn check_rc(out: &Path, root: &Path) -> Result<(), String> {
    for (name, want) in [("rc-list", RC_LIST), ("rc-one", RC_ONE)] {
        let (rc, value) = reply(out, name)?;
        if rc != 0 || !same(&value, &Value::parse(want)?) {
            return Err(format!(
                "{name}: exit {rc}, projection differs from the format-1 seed"
            ));
        }
    }
    store_intact(root)
}

fn valid_id(id: &str) -> bool {
    id.strip_prefix("ps-").is_some_and(|hex| {
        hex.len() == 48
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// A successful registry listing as `persistent_id` to `name` (`None` for null).
fn ids(out: &Path, name: &str) -> Result<BTreeMap<String, Option<String>>, String> {
    let (rc, value) = reply(out, name)?;
    if rc != 0 {
        return Err(format!("{name}: exit {rc}"));
    }
    let regs = value.get("registrations").and_then(Value::as_array);
    let mut ids = BTreeMap::new();
    for reg in regs.ok_or(format!("{name}: no registrations"))? {
        let id = reg.get("persistent_id").and_then(Value::as_str);
        let label = reg.get("name").and_then(Value::as_str).map(str::to_owned);
        if !id.is_some_and(|id| valid_id(id) && ids.insert(id.to_owned(), label).is_none()) {
            return Err(format!("{name}: bad or duplicate id {id:?}"));
        }
    }
    Ok(ids)
}

/// Concurrent `session new`: `after` keeps every `before` registration, and the
/// rest is exactly the acknowledged IDs, each named by the `conc-N` call that
/// created it; every refusal is exit 1 with a registry fault code.
fn check_i2(out: &Path) -> Result<(), String> {
    let before = ids(out, "i2-before")?;
    let mut added = ids(out, "i2-after")?;
    let mut acked = BTreeMap::new();
    for i in 1..=8 {
        let call = format!("conc-{i}");
        let (rc, value) = reply(out, &call)?;
        let id = value.get("created_persistent_id");
        let error = value.get("error");
        let code = error.and_then(|e| e.get("code")).and_then(Value::as_str);
        match (rc, id, error) {
            (0, Some(Value::String(id)), None)
                if valid_id(id) && acked.insert(id.clone(), Some(call)).is_none() => {}
            (1, None, Some(Value::Object(_))) if code.is_some_and(|c| FAULT_CODES.contains(&c)) => {
            }
            _ => return Err(format!("conc-{i}: exit {rc} id {id:?} error {error:?}")),
        }
    }
    let kept = before
        .iter()
        .all(|(id, name)| added.remove(id).as_ref() == Some(name));
    if acked.is_empty() || !kept || added != acked {
        return Err(format!("delta {added:?} is not the acknowledged {acked:?}"));
    }
    let exit = read_regular(&out.join("s1-exit-1.txt"))?;
    read_regular(&out.join("s1-stop-1.json"))?;
    if !exit.lines().any(|l| l == "wait_status=0") {
        return Err("final s1 Stop unconfirmed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proof_helper::PrivateTemp;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const A: &str = "ps-0123456789abcdef0123456789abcdef0000000000000001";
    const B: &str = "ps-0123456789abcdef0123456789abcdef0000000000000002";
    const C: &str = "ps-0123456789abcdef0123456789abcdef0000000000000003";

    fn temp() -> PrivateTemp {
        PrivateTemp::create(&std::env::temp_dir()).unwrap()
    }

    fn put(out: &Path, name: &str, rc: i32, json: &str) {
        fs::write(out.join(format!("{name}.rc")), format!("{rc}\n")).unwrap();
        fs::write(out.join(format!("{name}.json")), json).unwrap();
    }

    fn list(regs: &[(&str, &str)]) -> String {
        let reg = |(i, n): &(&str, &str)| format!(r#"{{"name":{n},"persistent_id":"{i}"}}"#);
        let regs = regs.iter().map(reg).collect::<Vec<_>>().join(",");
        format!(r#"{{"registrations":[{regs}],"schema_version":1}}"#)
    }

    #[test]
    fn harness_admits_only_the_private_bwrap_scratch() {
        let t = temp();
        let open = fs::Permissions::from_mode(0o755);
        assert_eq!(run("fx-harness", &["x".into()]), Ok(2), "arity before out");
        assert!(harness("systemd\n", &t.0, true).is_err());
        assert!(harness("bwrap\n", &t.0, true).is_ok());
        assert!(harness("bwrap\n", &t.0, false).is_ok());
        assert!(harness("bwrap\n", &t.0, true).is_err(), "stale out");
        fs::set_permissions(&t.0, open.clone()).unwrap();
        assert!(harness("bwrap\n", &t.0, false).is_err(), "0755 scratch");
        fs::set_permissions(&t.0, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(t.0.join("out"), open).unwrap();
        assert!(harness("bwrap\n", &t.0, false).is_err(), "0755 out");
        fs::remove_dir(t.0.join("out")).unwrap();
        symlink(&t.0, t.0.join("out")).unwrap();
        assert!(harness("bwrap\n", &t.0, false).is_err(), "symlinked out");
    }

    #[test]
    fn seeded_store_is_checked_name_by_name_and_byte_by_byte() {
        let t = temp();
        assert!(check_rc(&t.0, &t.0).is_err(), "missing receipts");
        fs::create_dir(t.0.join("s")).unwrap();
        seed(&t.0).unwrap();
        assert!(seed(&t.0).is_err(), "reseed");
        store_intact(&t.0).unwrap();
        let dir = t.0.join("s/eon/sessions");
        let lock = dir.join("registry.lock");
        fs::write(dir.join("x.json"), "").unwrap();
        assert!(store_intact(&t.0).is_err(), "extra file");
        fs::rename(dir.join("x.json"), t.0.join("s/eon/x.json")).unwrap();
        assert!(store_intact(&t.0).is_err(), "extra s/eon entry");
        fs::remove_file(t.0.join("s/eon/x.json")).unwrap();
        fs::write(&lock, "x").unwrap();
        assert!(store_intact(&t.0).is_err(), "changed byte");
        fs::remove_file(&lock).unwrap();
        symlink("allocator.json", &lock).unwrap();
        assert!(store_intact(&t.0).is_err(), "symlink");
        fs::remove_file(&lock).unwrap();
        fs::create_dir(&lock).unwrap();
        assert!(store_intact(&t.0).is_err(), "subdirectory");
    }

    #[test]
    fn rc_requires_the_exact_projection_in_any_field_order() {
        let one = format!(r#"{{"name":"a\"b","persistent_id":"{A}","schema_version":1}}"#);
        let good = list(&[(A, r#""a\"b""#), (B, "null")]);
        let dup = good.replace("]", r#"],"registrations":[]"#);
        for (list_json, rc, seeded, ok) in [
            (good.as_str(), 0, true, true),
            (&dup, 0, true, false),
            (&good.replace("ps-", ""), 0, true, false),
            (&good.replace("}]", r#","extra":1}]"#), 0, true, false),
            (&good, 1, true, false),
            (&good, 0, false, false),
        ] {
            let t = temp();
            fs::create_dir(t.0.join("s")).unwrap();
            assert!(!seeded || seed(&t.0).is_ok());
            put(&t.0, "rc-list", rc, list_json);
            put(&t.0, "rc-one", 0, &one);
            assert_eq!(check_rc(&t.0, &t.0).is_ok(), ok, "{list_json} {seeded}");
        }
    }

    #[test]
    fn i2_delta_equals_the_acknowledged_creations() {
        let ok = |id: &str| format!(r#"{{"schema_version":1,"created_persistent_id":"{id}"}}"#);
        let busy = r#"{"schema_version":1,"error":{"code":"registry-busy"}}"#;
        let b = (0, ok(B));
        let gone = (1, busy.replace("busy", "gone"));
        let erred = (0, ok(B).replace('}', r#","error":{}}"#));
        let numeric = (1, busy.replacen('{', r#"{"created_persistent_id":123,"#, 1));
        let a = (A, "null");
        let b1 = (B, r#""conc-1""#);
        let abc = vec![a, b1, (C, "null")];
        let cases = [
            (vec![a], vec![], "0", false),
            (vec![a, b1], vec![b.clone()], "0", true),
            (vec![a, (B, r#""conc-2""#)], vec![b.clone()], "0", false),
            (abc.clone(), vec![b.clone()], "0", false),
            (abc, vec![b.clone(), (0, ok(C)), (0, ok(C))], "0", false),
            (vec![b1], vec![b.clone()], "0", false),
            (vec![a, b1], vec![erred], "0", false),
            (vec![a, b1], vec![b.clone(), numeric], "0", false),
            (vec![a, b1], vec![b.clone(), (2, busy.into())], "0", false),
            (vec![a, b1], vec![b.clone(), gone], "0", false),
            (vec![a, b1], vec![b], "1", false),
        ];
        for (after, mut replies, wait, pass) in cases {
            let t = temp();
            put(&t.0, "i2-before", 0, &list(&[a]));
            put(&t.0, "i2-after", 0, &list(&after));
            replies.resize(8, (1, busy.into()));
            for (i, (rc, json)) in replies.iter().enumerate() {
                put(&t.0, &format!("conc-{}", i + 1), *rc, json);
            }
            fs::write(t.0.join("s1-stop-1.json"), "{}").unwrap();
            fs::write(t.0.join("s1-exit-1.txt"), format!("wait_status={wait}\n")).unwrap();
            assert_eq!(check_i2(&t.0).is_ok(), pass, "{after:?} {replies:?}");
        }
    }
}
