#![forbid(unsafe_code)]

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

/// The worker in the host's package, `libexec/eon-orbit` beside the
/// host's `bin`, or else the one this build made, since a cargo build has no
/// package.
fn worker(host: &Path) -> PathBuf {
    host.parent()
        .and_then(Path::parent)
        .map(|prefix| prefix.join("libexec/eon-orbit/eon-orbit-worker"))
        .filter(|packaged| packaged.exists())
        .unwrap_or_else(|| PathBuf::from(env!("ORBIT_BUILT_WORKER")))
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.split_first() {
        Some((first, rest)) if first == "--job-parent" => eon_orbit::run_job_parent(rest),
        _ => env::current_exe().and_then(|host| eon_orbit::host::run(&worker(&host), &args)),
    };
    match result {
        Ok(status) => ExitCode::from(status as u8),
        Err(error) => {
            eprintln!("orbit: {error}");
            ExitCode::FAILURE
        }
    }
}
