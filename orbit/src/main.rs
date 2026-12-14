#![forbid(unsafe_code)]

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

/// Cargo builds lack a package, so they use the built worker when present.
/// Keep the package path when both workers are absent so a spawn error names it.
fn worker(host: &Path, built: &Path) -> PathBuf {
    host.parent()
        .and_then(Path::parent)
        .map(|prefix| prefix.join("libexec/eon-orbit/eon-orbit-worker"))
        .filter(|packaged| packaged.exists() || !built.exists())
        .unwrap_or_else(|| built.to_path_buf())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.split_first() {
        Some((first, rest)) if first == "--job-parent" => eon_orbit::run_job_parent(rest),
        _ => env::current_exe().and_then(|host| {
            let built = Path::new(env!("ORBIT_BUILT_WORKER"));
            eon_orbit::host::run(&worker(&host, built), &args)
        }),
    };
    match result {
        Ok(status) => ExitCode::from(status as u8),
        Err(error) => {
            eprintln!("orbit: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/temp_dir.rs"]
mod test_temp_dir;

#[cfg(test)]
#[test]
fn missing_worker_names_package_path() {
    use std::fs;

    eon_test_support::require_test_sandbox();
    let root = test_temp_dir::TempDir::create("orbit-worker").unwrap();
    let host = root.join("bin/eon-orbit");
    let built = root.join("built-worker");
    let packaged = root.join("libexec/eon-orbit/eon-orbit-worker");
    let socket = root.join("o.sock").into_os_string();
    let child = root.join("absent-child").into_os_string();
    let args = ["serve".into(), socket, "--".into(), child];

    let error = eon_orbit::host::run(&worker(&host, &built), &args).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    let text = error.to_string();
    assert!(text.contains(packaged.to_string_lossy().as_ref()), "{text}");

    fs::write(&built, []).unwrap();
    assert_eq!(worker(&host, &built), built);
    fs::create_dir_all(packaged.parent().unwrap()).unwrap();
    fs::write(&packaged, []).unwrap();
    assert_eq!(worker(&host, &built), packaged);
}
