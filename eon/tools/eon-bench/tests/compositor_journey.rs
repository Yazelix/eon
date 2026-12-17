#![cfg(target_os = "linux")]

use std::{env, path::PathBuf, process::Command};

#[test]
fn compositor_close_stops_the_window() -> Result<(), Box<dyn std::error::Error>> {
    let required = |key| env::var_os(key).unwrap_or_else(|| panic!("missing {key}"));
    let out = PathBuf::from(required("EON_BENCH_CLOSE_OUT"));
    let revision = Command::new("git")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["rev-parse", "--verify", "HEAD"])
        .output()?;
    assert!(revision.status.success(), "{revision:?}");
    let status = Command::new(required("EON_BENCH_CLOSE_BENCH"))
        .args(["journey", "--case", "compositor-close", "--eon"])
        .arg(required("EON_BENCH_CLOSE_EON"))
        .arg("--out")
        .arg(&out)
        .status()?;
    let revision = std::str::from_utf8(&revision.stdout)?.trim();
    eon_bench::journey::check_journey_revision(&out, revision)?;
    assert!(status.success(), "{status}, see {out:?}/result.json");
    Ok(())
}
