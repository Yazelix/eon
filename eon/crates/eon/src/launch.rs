//! Installed composition association; Runtime receives only validated opaque launch facts.

use eon_runtime::{LAUNCH_FACTS_LIMIT, LAUNCH_FACTS_VARIABLE, LaunchFacts, LaunchInputs};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// Removes the launch-capture variables from the process environment.
///
/// # Safety
///
/// Caller must still be single-threaded, before any other library can start workers.
#[expect(
    unsafe_code,
    reason = "process-wide removal requires the single-threaded caller"
)]
pub(crate) unsafe fn clear_capture() {
    use std::os::unix::ffi::OsStrExt;
    for (name, _) in std::env::vars_os() {
        if name
            .as_bytes()
            .starts_with(eon_runtime::LAUNCH_CAPTURE_PREFIX.as_bytes())
        {
            // SAFETY: process-wide removal has no safe API; the caller guarantees
            // single-threaded startup before any library can start workers.
            unsafe { std::env::remove_var(name) };
        }
    }
}

pub(crate) fn capture() -> Result<LaunchInputs, String> {
    let arguments = std::env::args_os().collect();
    let environment: Vec<_> = std::env::vars_os().collect();
    if !environment
        .iter()
        .any(|(name, _)| name == LAUNCH_FACTS_VARIABLE)
    {
        return Err("no installed launch capture; target is ineligible".into());
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    capture_at(&executable, arguments, environment)
}

fn capture_at(
    executable: &Path,
    arguments: Vec<OsString>,
    environment: Vec<(OsString, OsString)>,
) -> Result<LaunchInputs, String> {
    let (executable, wrapper, locator) = installed_paths(executable)?;
    if environment
        .iter()
        .find(|(name, _)| name == LAUNCH_FACTS_VARIABLE)
        .map(|(_, value)| value.as_os_str())
        != Some(locator.as_os_str())
    {
        return Err("launch facts locator contradicts installed executable".into());
    }
    let facts = LaunchFacts::decode(&read_facts(&locator, false)?, &wrapper, &executable)?;
    LaunchInputs::capture(&facts, arguments, environment)
}

fn installed_paths(executable: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let executable = fs::canonicalize(executable).map_err(|error| error.to_string())?;
    if executable.file_name() != Some(OsStr::new(".eon-wrapped")) {
        return Err("launch capture does not belong to an installed Eon executable".into());
    }
    let bin = executable
        .parent()
        .ok_or("missing installed bin directory")?;
    let wrapper = bin.join("eon");
    let metadata = fs::symlink_metadata(&wrapper).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err("installed launch wrapper is not a regular executable".into());
    }
    let locator = bin
        .parent()
        .ok_or("missing installed root")?
        .join("share/eon/launch-environment");
    Ok((executable, wrapper, locator))
}

/// The caller has checked the wrapper's store membership and permissions.
pub(crate) fn target_facts(wrapper: &Path) -> Result<LaunchFacts, String> {
    let bin = wrapper.parent().ok_or("missing installed bin directory")?;
    if wrapper.file_name() != Some(OsStr::new("eon")) || bin.file_name() != Some(OsStr::new("bin"))
    {
        return Err("the target wrapper must be installed as bin/eon".into());
    }
    let expected_executable = bin.join(".eon-wrapped");
    let (executable, expected_wrapper, locator) = installed_paths(&expected_executable)?;
    let metadata = fs::metadata(&executable).map_err(|error| error.to_string())?;
    let mode = metadata.permissions().mode();
    if executable.as_os_str() != expected_executable.as_os_str()
        || expected_wrapper.as_os_str() != wrapper.as_os_str()
        || !metadata.is_file()
        || mode & 0o111 == 0
        || mode & 0o222 != 0
        || fs::canonicalize(&locator)
            .map_err(|error| error.to_string())?
            .as_os_str()
            != locator.as_os_str()
    {
        return Err(
            "target executable and launch facts must belong to the immutable installation".into(),
        );
    }
    LaunchFacts::decode(&read_facts(&locator, true)?, wrapper, &executable)
}

fn read_facts(locator: &Path, immutable: bool) -> Result<Vec<u8>, String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(locator)
        .map_err(|error| format!("cannot open installed launch facts: {error}"))?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("installed launch facts are not a regular file".into());
    }
    if immutable && metadata.permissions().mode() & 0o222 != 0 {
        return Err("installed target launch facts are writable".into());
    }
    let mut bytes = Vec::new();
    file.take((LAUNCH_FACTS_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

#[derive(Default)]
pub(crate) struct DiagnosticPrograms {
    pub infocmp: Option<PathBuf>,
    pub helix: Option<PathBuf>,
    pub venus: Option<PathBuf>,
    pub bundle: bool,
}

pub(crate) fn diagnostic_programs(launch: Option<&LaunchInputs>) -> DiagnosticPrograms {
    if let Some(launch) = launch {
        return DiagnosticPrograms {
            infocmp: launch.facts().program("EON_INFOCMP").map(Path::to_path_buf),
            helix: launch.facts().program("EON_HX").map(Path::to_path_buf),
            venus: launch.facts().program("EON_VENUS").map(Path::to_path_buf),
            bundle: false,
        };
    }
    std::env::current_exe()
        .ok()
        .and_then(|path| bundle_programs(&path))
        .unwrap_or_default()
}

/// The relinker installs probe locators beside the wrapped executable's other
/// resources. They are relative links so moving the bundle preserves them.
fn bundle_programs(executable: &Path) -> Option<DiagnosticPrograms> {
    let (executable, wrapper, locator) = installed_paths(executable).ok()?;
    let probes = locator.parent()?.join("doctor-probes");
    if !fs::symlink_metadata(&probes).ok()?.is_dir() || fs::canonicalize(&probes).ok()? != probes {
        return None;
    }
    let probe = |name| {
        let path = probes.join(name);
        if fs::read_link(&path).ok()?.is_absolute() {
            return None;
        }
        match fs::canonicalize(&path) {
            Ok(target) if target != executable && target != wrapper => Some(target),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(path),
            Err(_) => None,
            Ok(_) => None,
        }
    };
    Some(DiagnosticPrograms {
        infocmp: probe("infocmp"),
        helix: probe("hx"),
        venus: None,
        bundle: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_capture_refuses_a_foreign_locator_and_symlinked_facts() {
        use std::os::unix::{ffi::OsStrExt, fs::symlink};

        // Force an ancestor alias on every platform, as macOS has for temporary paths.
        let parent = tempfile::tempdir().unwrap();
        let alias = parent.path().join("alias");
        symlink(parent.path(), &alias).unwrap();
        let root = tempfile::tempdir_in(&alias).unwrap();
        let directory = root.path().canonicalize().unwrap();
        fs::create_dir_all(directory.join("bin")).unwrap();
        fs::create_dir_all(directory.join("share/eon")).unwrap();
        let executable = directory.join("bin/.eon-wrapped");
        fs::write(&executable, "raw").unwrap();
        let wrapper = directory.join("bin/eon");
        fs::write(&wrapper, "wrapper").unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        let locator = directory.join("share/eon/launch-environment");
        let arguments = || vec!["eon".into()];
        let env = |path: &Path| vec![(LAUNCH_FACTS_VARIABLE.into(), path.into())];
        assert!(capture_at(&executable, arguments(), env(Path::new("/foreign"))).is_err());
        assert!(capture_at(&executable, arguments(), env(&locator)).is_err());
        let mut table = b"EON-LAUNCH-1\0".to_vec();
        for path in [&wrapper, &executable] {
            table.extend_from_slice(path.as_os_str().as_bytes());
            table.push(0);
        }
        fs::write(directory.join("table"), &table).unwrap();
        symlink(directory.join("table"), &locator).unwrap();
        assert!(capture_at(&executable, arguments(), env(&locator)).is_err());
        fs::remove_file(&locator).unwrap();
        fs::write(&locator, table).unwrap();
        capture_at(&executable, arguments(), env(&locator)).unwrap();
    }

    #[test]
    fn update_facts_require_immutable_siblings_in_the_same_installation() {
        use std::os::unix::{ffi::OsStrExt, fs::symlink};

        let root = tempfile::tempdir().unwrap();
        let root_path = fs::canonicalize(root.path()).unwrap();
        fs::create_dir_all(root_path.join("bin")).unwrap();
        fs::create_dir_all(root_path.join("share/eon")).unwrap();
        let wrapper = root_path.join("bin/eon");
        let executable = root_path.join("bin/.eon-wrapped");
        let locator = root_path.join("share/eon/launch-environment");
        for path in [&wrapper, &executable] {
            fs::write(path, b"fixture").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
        }
        let bytes = [
            b"EON-LAUNCH-1\0".as_slice(),
            wrapper.as_os_str().as_bytes(),
            b"\0",
            executable.as_os_str().as_bytes(),
            b"\0",
        ]
        .concat();
        fs::write(&locator, &bytes).unwrap();
        assert!(target_facts(&wrapper).is_err());
        fs::set_permissions(&locator, fs::Permissions::from_mode(0o444)).unwrap();
        assert!(target_facts(&wrapper).is_ok());

        let outside = root_path.join("alias");
        fs::rename(&locator, &outside).unwrap();
        symlink(&outside, &locator).unwrap();
        assert!(target_facts(&wrapper).is_err());
        fs::remove_file(&locator).unwrap();
        fs::rename(&outside, &locator).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(target_facts(&wrapper).is_err());
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o555)).unwrap();
        fs::rename(&executable, &outside).unwrap();
        symlink(&outside, &executable).unwrap();
        assert!(target_facts(&wrapper).is_err());
    }
}
