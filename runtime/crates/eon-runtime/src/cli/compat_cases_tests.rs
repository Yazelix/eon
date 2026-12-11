//! Valid command lines for the commands and flags `testdata/compat/v0.2.0.toml` pins
//! (EON-C37). The three parse smoke tests include this file and split its rows by route.
use std::collections::BTreeMap;

/// `key=words` entries: the words a valid line needs after a command path or a flag, and
/// after `FLAG excludes` the baseline words it replaces. The full window ID names no window.
const NEEDS: &str = "run=-- true;edit=-- /d;files reveal=/d;tab directory=t1 -- /d;\
    tab create=--dir /d;tab close=t1;tab switch=t1;tab move=left;pane move=left;focus=left;\
    pane close=p1;pane read=p1;pane history=p1;column close=p1;pane rename=p1 name;\
    pane send=p1 --enter;--key excludes= --enter;\
    popup show=files;popup hide=u1;session switch=s1;session close=s1;session rename=name;\
    window attach=w-g1-0123456789abcdef0123456789abcdef;window reload=w-g1-0123456789abcdef0123456789abcdef;\
    window stop=w-g1-0123456789abcdef0123456789abcdef;config schema=--json;update=--install;\
    --dir=/d;--prefix=/d;--tab=t1;--session=s1;--target=p1;--name=name;--tag=name;--key=left;\
    --kind=pane;--state=idle;--after=stream:9;--window=w-default;--profile=/d --entry name;\
    --entry=name --profile /d;session=ps-0123456789abcdef0123456789abcdef0123456789abcdef;\
    --clear excludes= name;--check excludes= --install";

fn needs(key: &str) -> &'static str {
    let mut rows = NEEDS.split(';').filter_map(|row| row.split_once('='));
    rows.find(|row| row.0 == key).map_or("", |row| row.1)
}

/// The smoke test that takes `path`: by default the built `eon`, so no new row is skipped.
fn route(path: &str) -> &'static str {
    match path.split(' ').next() {
        Some("update") => "update",
        Some(
            "eon" | "run" | "quit" | "events" | "session" | "tab" | "pane" | "column" | "popup"
            | "sidebar" | "edit" | "files" | "focus" | "keys" | "lock" | "unlock",
        ) if !path.starts_with("session registry") => "runtime",
        _ if path == "window new" => "runtime",
        _ => "binary",
    }
}

/// Each `route` row's valid line, and one more per pinned or shared flag the line lacks.
pub(crate) fn cases(route: &str) -> Vec<String> {
    let fixture: toml::Table =
        toml::from_str(include_str!("../../testdata/compat/v0.2.0.toml")).unwrap();
    let section =
        |name: &str| -> BTreeMap<String, Vec<String>> { fixture[name].clone().try_into().unwrap() };
    let mut cases = Vec::new();
    for (path, mut flags) in section("commands") {
        // `--window` reaches events and control commands only (EON-C23).
        if route == "runtime" && !matches!(&*path, "eon" | "run" | "window new" | "quit") {
            flags.extend(section("shared-flags").remove("flags").unwrap());
        }
        // A row may list spellings, and bare `eon` has no command word.
        for spelling in path.split(", ").filter(|_| self::route(&path) == route) {
            let base = format!("{} {}", spelling.trim_start_matches("eon"), needs(&path));
            for flag in flags.iter().filter(|flag| !base.contains(flag.as_str())) {
                // Options end at `--`. With no exclusion, replacing "" changes nothing.
                let at = base.find(" -- ").unwrap_or(base.len());
                let line = format!("{} {flag} {}{}", &base[..at], needs(flag), &base[at..]);
                cases.push(line.replace(needs(&format!("{flag} excludes")), ""));
            }
            cases.push(base);
        }
    }
    assert!(!cases.is_empty(), "the fixture has no {route} rows");
    cases
}
