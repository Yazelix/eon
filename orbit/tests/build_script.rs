#![forbid(unsafe_code)]
#[path = "support/temp_dir.rs"]
mod temp_dir;
use std::{env, fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn bend_bun_is_required_and_triggers_rerun() {
    let d = temp_dir::TempDir::create("orbit-build").unwrap();
    let (log, tgt, cc) = (d.join("log"), d.join("t"), d.join("c"));
    fs::create_dir(d.join("src")).unwrap();
    let toml = "[package]\nname=\"p\"\nversion=\"0.1.0\"\nedition=\"2024\"\n";
    fs::write(d.join("Cargo.toml"), toml).unwrap();
    fs::write(d.join("src/lib.rs"), "").unwrap();
    fs::write(d.join("build.rs"), include_str!("../build.rs")).unwrap();
    let stub = format!("#!/bin/sh\necho \"${{0##*/}}\" >> \"{}\"\n", log.display());
    for r in ["bun", "a", "b", "c"] {
        fs::write(d.join(r), &stub).unwrap();
        fs::set_permissions(d.join(r), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", d.display(), env::var("PATH").unwrap_or_default());
    let run = |bun: Option<&str>| {
        let mut c = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        c.args(["check", "--offline"]).env_remove("BEND_BUN");
        c.env("PATH", &path).env("CARGO_TARGET_DIR", &tgt);
        c.env("BEND_SOURCE_DIR", &*d).env("BEND_CLANG", &cc);
        c.envs(bun.map(|b| ("BEND_BUN", d.join(b))));
        c.current_dir(&*d).output().unwrap()
    };
    let miss = run(None);
    assert!(!miss.status.success() && !log.exists());
    assert!(String::from_utf8_lossy(&miss.stderr).contains("BEND_BUN must name bun"));
    assert!(run(Some("a")).status.success() && run(Some("a")).status.success());
    assert!(run(Some("b")).status.success());
    assert_eq!(fs::read_to_string(&log).unwrap(), "a\nc\nb\nc\n");
}
