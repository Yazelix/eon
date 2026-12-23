//! Read-only local checks shared by the standalone command and the bug report.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io,
    io::Write,
    os::unix::fs::FileTypeExt,
    path::Path,
    process::{Command, ExitStatus},
    time::Duration,
};

use eon_runtime::{AgyCheck, CallerBuild, DiagnosticConfiguration, Inputs};
use serde_json::json;

use crate::{
    launch,
    update::{self, Bounded, Build, LocalInstallation, LocalUpdate},
};

pub(crate) const LOCAL_PROBE_LIMIT: Duration = Duration::from_secs(5);

#[derive(PartialEq, Eq)]
enum Status {
    Pass,
    Warn,
    Fail,
}

impl Status {
    fn label(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
        }
    }
}

struct Check {
    id: &'static str,
    status: Status,
    message: String,
    fix: Option<String>,
}

impl Check {
    fn pass(id: &'static str, message: impl Into<String>) -> Self {
        Self {
            id,
            status: Status::Pass,
            message: message.into(),
            fix: None,
        }
    }

    fn warn(id: &'static str, message: impl Into<String>, fix: &str) -> Self {
        Self {
            status: Status::Warn,
            fix: Some(fix.into()),
            ..Self::pass(id, message)
        }
    }

    fn fail(id: &'static str, message: impl Into<String>, fix: &str) -> Self {
        Self {
            status: Status::Fail,
            fix: Some(fix.into()),
            ..Self::pass(id, message)
        }
    }
}

pub(crate) struct Diagnostics {
    checks: [Check; 8],
    pub installation: LocalInstallation,
    pub configuration_warnings: Result<Vec<String>, String>,
    pub facts: eon_runtime::ReportFacts,
    pub compositor: String,
    nvidia_icd: serde_json::Value,
}

impl Diagnostics {
    pub(crate) fn collect(program: &OsStr, invoked: Build, inputs: &Inputs, report: bool) -> Self {
        let window = eon_runtime::diagnostic_window(inputs, report);
        let mut config = eon_runtime::diagnostic_configuration(inputs);
        let (installation, route) =
            update::local_installations(program, invoked.clone(), config.updates.take());
        let programs = launch::diagnostic_programs(inputs.launch.as_ref().ok());
        let display = Display::current();
        let caller = &window.caller_build;
        let install = install_check(&installation, caller, invoked.build.as_deref());
        let terminal = terminal_check(inputs, caller, programs.infocmp.as_deref());
        let facts = eon_runtime::report_facts(inputs, window);
        let nvidia_icd = nvidia_icd(&programs);
        let checks = [
            install,
            config_check(&config),
            terminal,
            display.check(),
            nvidia_gpu_check(gpu_check(facts.gpu.as_ref()), &nvidia_icd),
            editor_check(inputs, config.editor_available, programs.helix.as_deref()),
            update_check(&route),
            quota_check(config.google_quota, || {
                eon_runtime::agy_version_check(LOCAL_PROBE_LIMIT)
            }),
        ];
        Self {
            checks,
            installation,
            configuration_warnings: config.warnings,
            facts,
            compositor: display.description(),
            nvidia_icd,
        }
    }

    pub(crate) fn human(&self) -> String {
        let mut text = String::new();
        for check in &self.checks {
            use std::fmt::Write as _;
            writeln!(
                text,
                "{} {} — {}",
                check.status.label(),
                check.id,
                check.message
            )
            .unwrap();
            if let Some(fix) = &check.fix {
                writeln!(text, "  Fix  {fix}").unwrap();
            }
        }
        text
    }

    fn json(&self) -> String {
        let checks = self
            .checks
            .iter()
            .map(|check| {
                json!({
                    "id": check.id,
                    "status": check.status.label(),
                    "message": check.message,
                    "fix": check.fix,
                })
            })
            .collect::<Vec<_>>();
        format!(
            "{}\n",
            json!({"schema_version": 1, "checks": checks, "nvidia_icd": self.nvidia_icd})
        )
    }

    fn exit_status(&self) -> u8 {
        u8::from(self.checks.iter().any(|check| check.status == Status::Fail))
    }
}

fn nvidia_icd(programs: &launch::DiagnosticPrograms) -> serde_json::Value {
    let driver = || {
        if cfg!(target_os = "linux") {
            fs::read_to_string("/sys/module/nvidia/version")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        } else {
            None
        }
    };
    let result = |state, reason| {
        json!({
            "state": state, "driver_version": driver(), "fallback_reason": reason
        })
    };
    if cfg!(target_os = "macos") {
        return result("native", None::<&str>);
    }
    if programs.bundle {
        return result("bundle-host", None);
    }
    let Some(venus) = &programs.venus else {
        return result("not-applicable", Some("unmanaged_launch"));
    };
    let mut command = Command::new(venus);
    command.arg("--eon-nvidia-diagnose");
    if let Ok(output) = update::bounded(command, LOCAL_PROBE_LIMIT)
        && output.status.success()
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&output.stdout)
        && matches!(
            value["state"].as_str(),
            Some("staged" | "not-applicable" | "fallback")
        )
        && (value["driver_version"].is_null()
            || value["driver_version"].as_str().is_some_and(|v| {
                !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            }))
        && (value["fallback_reason"].is_null()
            || value["fallback_reason"].as_str().is_some_and(|v| {
                !v.is_empty() && v.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            }))
    {
        return json!({
            "state": value["state"],
            "driver_version": value["driver_version"],
            "fallback_reason": value["fallback_reason"],
        });
    }
    result("fallback", Some("stager_unavailable"))
}

pub(crate) fn run(arguments: &[OsString], invoked: Build, inputs: &Inputs) -> u8 {
    let json = match &arguments[2..] {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => return invalid_arguments("doctor", &arguments[2..], "doctor"),
    };
    let diagnostics = Diagnostics::collect(&arguments[0], invoked, inputs, false);
    let output = if json {
        diagnostics.json()
    } else {
        diagnostics.human()
    };
    write_stdout(&output, diagnostics.exit_status())
}

/// Invalid `eon COMMAND ARGUMENTS`: EON-C10's JSON error once the command recognizes
/// `--json`, else usage on stderr.
pub(crate) fn invalid_arguments(command: &str, arguments: &[OsString], what: &str) -> u8 {
    let detail = format!("invalid {what} arguments");
    if eon_runtime::wants_json(command, arguments) {
        return write_stdout(&eon_runtime::error_json("invalid-arguments", &detail), 2);
    }
    eprintln!("eon: {detail}\nRun eon --help for help.");
    2
}

pub(crate) fn write_stdout(output: &str, status: u8) -> u8 {
    let mut out = io::stdout().lock();
    match out.write_all(output.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => status,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => status,
        Err(error) => {
            eprintln!("eon: cannot write stdout: {error}");
            1
        }
    }
}

/// The adapter Venus last recorded for the calling window. Doctor names no log path (EON-C1).
fn gpu_check(gpu: Option<&eon_runtime::GpuAdapter>) -> Check {
    match gpu {
        Some(gpu) if gpu.software => Check::warn(
            "gpu",
            format!("Eon draws in software on {}.", gpu.summary()),
            "Install or enable the hardware GPU driver for Eon. Software rendering is slower.",
        ),
        Some(gpu) => Check::pass("gpu", format!("Eon draws on {}.", gpu.summary())),
        None => Check::warn(
            "gpu",
            "The GPU adapter is unknown.",
            "Run eon doctor from a terminal in the affected window, or include the GPU and driver when reporting rendering trouble.",
        ),
    }
}

fn nvidia_gpu_check(mut check: Check, icd: &serde_json::Value) -> Check {
    let state = icd["state"].as_str().unwrap_or("fallback");
    let driver = icd["driver_version"].as_str().unwrap_or("none");
    let reason = icd["fallback_reason"].as_str().unwrap_or("none");
    if reason == "unmanaged_launch" || (driver == "none" && state != "fallback") {
        return check;
    }
    check.message.push_str(&format!(
        " NVIDIA ICD {state}, driver {driver}, fallback {reason}."
    ));
    if state == "fallback" {
        check.status = Status::Warn;
        let fix = match reason {
            "driver_version_mismatch" | "driver_changed" => {
                "Reboot after the NVIDIA driver update or restore matching host driver libraries."
            }
            "unsafe_cache_dir" => {
                "Verify cache directory ownership and symlinks, then use chmod 700 on ${XDG_CACHE_HOME:-$HOME/.cache}/eon and its nvidia-icd directory. The cache base must be owned by you and must not be world-writable."
            }
            "invalid_cache" => "Restart the window to recover its damaged NVIDIA cache generation.",
            "glibc_private_needed" | "glibc_version_above_nix" => {
                "Use a host NVIDIA driver compatible with Eon's pinned Nix glibc."
            }
            "cache_not_staged" => "Open a new Eon window to stage the compatible NVIDIA driver.",
            "patchelf_failed" => {
                "Check the host NVIDIA driver, then remove the failure-* marker for this driver under ${XDG_CACHE_HOME:-$HOME/.cache}/eon/nvidia-icd/ and retry Eon."
            }
            _ => "Check the host NVIDIA driver and cache, then retry Eon.",
        };
        check.fix = Some(fix.into());
    }
    check
}

fn broken_provenance(installation: &LocalInstallation) -> bool {
    installation.variant_mismatch
        || installation.reason == Some("provenance-invalid")
        || (installation.reason == Some("pinned-install")
            && installation.kind == "nix-profile"
            && !installation.proved)
}

fn install_check(
    installation: &LocalInstallation,
    caller: &CallerBuild,
    invoked: Option<&str>,
) -> Check {
    let id = "install";
    let build = match (caller, invoked) {
        (CallerBuild::Known(active), Some(invoked)) if active != invoked => {
            return Check::fail(
                id,
                "This CLI and the calling window use different Eon builds.",
                "Use the window's own launcher for its work or open a separate window with the intended build.",
            );
        }
        (CallerBuild::Known(_), Some(_)) => "The CLI and calling window use the same build.",
        (CallerBuild::Outside, _) => "No calling window outside Eon.",
        _ => "Could not verify the calling window's active build.",
    };
    let route = match installation.kind {
        "nix-profile" => "Nix profile",
        "eon-install" => "Eon installer",
        "externally-managed" => "Declarative installation (provenance managed externally)",
        "unmanaged" => "Unmanaged installation",
        _ => "Unknown install route",
    };
    if broken_provenance(installation) {
        if let Some(fix) = &installation.next_step {
            return Check::fail(id, format!("Cannot update this installation. {build}"), fix);
        }
        return Check::fail(
            id,
            format!("{route} has invalid provenance. {build}"),
            "Verify or reinstall the package through the original installation route.",
        );
    }
    if !installation.proved && installation.kind != "externally-managed" {
        return Check::warn(
            id,
            format!("{route}. Could not verify installation provenance. {build}"),
            "Check through your external installed Eon launcher or verify the artifact with your package manager.",
        );
    }
    if !matches!(caller, CallerBuild::Outside)
        && (invoked.is_none() || matches!(caller, CallerBuild::Unknown))
    {
        return Check::warn(
            id,
            format!("{route}. {build}"),
            "Run eon doctor from a terminal in the affected window using that window's launcher.",
        );
    }
    Check::pass(id, format!("{route}. {build}"))
}

fn config_check(config: &DiagnosticConfiguration) -> Check {
    if !config.valid {
        Check::fail(
            "config",
            "Eon configuration is unreadable or invalid.",
            "Run eon config check to see the configuration error.",
        )
    } else if config
        .warnings
        .as_ref()
        .is_ok_and(|warnings| !warnings.is_empty())
    {
        Check::warn(
            "config",
            "Eon accepted the configuration with warnings.",
            "Review Configuration warnings in eon report and remove or replace the named settings.",
        )
    } else {
        Check::pass("config", "Eon configuration is valid.")
    }
}

fn terminal_check(inputs: &Inputs, caller: &CallerBuild, infocmp: Option<&Path>) -> Check {
    let inside = !matches!(caller, CallerBuild::Outside);
    let status = infocmp.map(|program| {
        let mut command = Command::new(program);
        command.args(["-x", "eon"]);
        if inside && let Ok(launch) = &inputs.launch {
            match launch.caller_terminfo_dirs() {
                Some(dirs) => {
                    command.env("TERMINFO_DIRS", dirs);
                }
                None => {
                    command.env_remove("TERMINFO_DIRS");
                }
            }
        }
        update::bounded_status(command, LOCAL_PROBE_LIMIT)
    });
    match status {
        Some(Ok(status)) if status.success() => {
            if inside && env::var_os("TERM").as_deref() != Some(OsStr::new("eon")) {
                Check::warn(
                    "terminal",
                    "The Eon terminfo entry resolves but this terminal does not use TERM=eon.",
                    "Retry from a plain Eon pane and remove any shell override of TERM.",
                )
            } else {
                Check::pass("terminal", "The Eon terminfo entry resolves.")
            }
        }
        Some(Ok(status)) if status.code().is_some() => Check::fail(
            "terminal",
            "The Eon terminfo entry did not resolve.",
            "Check the package's terminfo and the shell settings for TERMINFO and TERMINFO_DIRS.",
        ),
        _ => Check::warn(
            "terminal",
            "Could not check the Eon terminfo entry with the packaged infocmp.",
            "Run doctor through the installed Eon launcher and verify the package if the check remains unavailable.",
        ),
    }
}

struct Display {
    macos: bool,
    desktop: Option<String>,
    session: Option<String>,
    wayland_display: Option<OsString>,
    wayland_socket: bool,
    runtime: Option<OsString>,
}

impl Display {
    fn current() -> Self {
        Self {
            macos: cfg!(target_os = "macos"),
            desktop: env::var("XDG_CURRENT_DESKTOP")
                .ok()
                .filter(|name| !name.trim().is_empty()),
            session: env::var("XDG_SESSION_TYPE").ok(),
            wayland_display: env::var_os("WAYLAND_DISPLAY").filter(|value| !value.is_empty()),
            wayland_socket: env::var_os("WAYLAND_SOCKET").is_some_and(|value| !value.is_empty()),
            runtime: env::var_os("XDG_RUNTIME_DIR"),
        }
    }

    fn description(&self) -> String {
        compositor(self.macos, self.desktop.as_deref(), self.session.as_deref())
    }

    fn check(&self) -> Check {
        let id = "display";
        let fix =
            "Run Eon from the affected native Wayland desktop with its inherited environment.";
        if self.macos {
            return Check::warn(
                id,
                "The macOS desktop is in preview.",
                "Include the macOS version and display setup if filing a report.",
            );
        }
        if self.wayland_socket {
            return Check::warn(
                id,
                "Could not verify the inherited Wayland display descriptor.",
                fix,
            );
        }
        let socket = self.wayland_display.as_deref().and_then(|name| {
            let path = Path::new(name);
            if path.is_absolute() {
                return Some(path.to_path_buf());
            }
            self.runtime
                .as_deref()
                .map(Path::new)
                .filter(|root| root.is_absolute())
                .map(|root| root.join(path))
        });
        match socket {
            Some(socket) => match fs::metadata(socket) {
                Ok(metadata) if metadata.file_type().is_socket() => {
                    match self.desktop.as_deref().filter(|desktop| {
                        desktop.split(':').all(|name| {
                            !name.is_empty()
                                && name.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric() || b"-_".contains(&byte)
                                })
                        })
                    }) {
                        Some(desktop) => {
                            Check::pass(id, format!("Wayland socket present for {desktop}."))
                        }
                        None => Check::warn(
                            id,
                            "Wayland socket present. The compositor name is unknown.",
                            "Include the compositor name if filing a report.",
                        ),
                    }
                }
                Ok(_) => Check::fail(id, "The advertised Wayland path is not a socket.", fix),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Check::fail(id, "The advertised Wayland socket is missing.", fix)
                }
                Err(_) => Check::warn(id, "Could not inspect the advertised Wayland socket.", fix),
            },
            None if self.wayland_display.is_none() && self.session.as_deref() == Some("x11") => {
                Check::fail(
                    id,
                    "This environment identifies an X11 session with no Wayland display.",
                    fix,
                )
            }
            None => Check::warn(
                id,
                "Could not identify a Wayland socket in this environment.",
                fix,
            ),
        }
    }
}

/// The desktop and session type as the report names them.
pub(crate) fn compositor(macos: bool, desktop: Option<&str>, session: Option<&str>) -> String {
    if macos {
        return "macOS".into();
    }
    match (desktop.filter(|desktop| !desktop.is_empty()), session) {
        (Some(desktop), Some(session)) if !session.is_empty() => format!("{desktop} ({session})"),
        (Some(desktop), _) => desktop.into(),
        (None, _) => "unknown (XDG_CURRENT_DESKTOP is unset)".into(),
    }
}

fn editor_check(inputs: &Inputs, available: Option<bool>, helix: Option<&Path>) -> Check {
    let id = "editor";
    if available == Some(false) {
        return Check::fail(
            id,
            "No executable editor is selected.",
            "Install the selected editor or set [editor] command to an executable in config.toml.",
        );
    }

    if inputs.managed.helix.is_some() {
        let Some(helix) = helix else {
            return Check::warn(
                id,
                "Could not verify the packaged Helix executable.",
                "Run eon doctor through the installed Eon launcher.",
            );
        };
        let mut command = Command::new(helix);
        command.args(["--config", "/dev/null", "--log", "/dev/null", "--version"]);
        if let Some(check) =
            helix_version_finding(update::bounded_status(command, LOCAL_PROBE_LIMIT))
        {
            return check;
        }
    }

    if available.is_none() {
        return Check::warn(
            id,
            "Could not determine whether the effective editor resolves.",
            "Check eon config check and the editor setting in the calling environment.",
        );
    }
    Check::pass(
        id,
        if inputs.managed.helix.is_some() {
            "The selected editor resolves and packaged Helix runs."
        } else {
            "The selected editor resolves."
        },
    )
}

fn helix_version_finding(result: Result<ExitStatus, Bounded>) -> Option<Check> {
    match result {
        Ok(status) if status.success() => None,
        Ok(_) | Err(Bounded::Spawn(_)) => Some(Check::fail(
            "editor",
            "The packaged Helix version command failed.",
            "Verify or reinstall the full Eon package through its installation route.",
        )),
        Err(_) => Some(Check::warn(
            "editor",
            "Could not verify that the packaged Helix version command runs.",
            "Retry eon doctor and check the package if the probe remains unavailable.",
        )),
    }
}

/// Names the version `agy --version` reports, run only when a Google selector is listed
/// (EON-C1, EON-C27). It reads agy from this terminal's PATH, not the window's.
fn quota_check(google_quota: Option<bool>, agy: impl FnOnce() -> AgyCheck) -> Check {
    const ID: &str = "quota";
    match google_quota {
        None => {
            return Check::warn(
                ID,
                "Could not read whether Google quota is selected.",
                "Run eon config check and correct the configuration error.",
            );
        }
        Some(false) => return Check::pass(ID, "Google quota is not selected in [bar] widgets."),
        Some(true) => {}
    }
    const ANY: &str = "Google quota reads any agy version whose /usage report passes Eon's checks.";
    match agy() {
        AgyCheck::Found(Some(version)) => Check::pass(
            ID,
            format!("agy {version} on this terminal's PATH runs; {ANY}"),
        ),
        AgyCheck::Found(None) => Check::pass(
            ID,
            format!("agy on this terminal's PATH runs but reports no plain version; {ANY}"),
        ),
        AgyCheck::Unavailable(why) => Check::warn(
            ID,
            format!("Could not check agy for Google quota: {why}."),
            "Install agy on PATH, or remove the google_quota widgets.",
        ),
    }
}

fn update_check(route: &LocalUpdate) -> Check {
    let id = "update";
    let target_fix =
        "Check the [updates] target in config.toml and verify that installation through its owner.";
    match route {
        LocalUpdate::ExternalLauncher => Check::pass(
            id,
            "Package maintenance finds its external Eon launcher on PATH.",
        ),
        LocalUpdate::NoExternalLauncher => Check::warn(
            id,
            "Could not select an external Eon launcher for maintenance.",
            "Put the installed Eon launcher on PATH or configure the [updates] target in config.toml.",
        ),
        LocalUpdate::ConfigurationUnknown => Check::warn(
            id,
            "Could not read the configured update route.",
            "Run eon config check and correct the configuration error.",
        ),
        LocalUpdate::InvalidConfiguration => {
            Check::fail(id, "The configured update target is invalid.", target_fix)
        }
        LocalUpdate::Target {
            installation,
            configured,
        } => {
            if *configured && (installation.error.is_some() || broken_provenance(installation)) {
                if let Some(fix) = &installation.next_step {
                    return Check::fail(id, "Eon cannot update the configured target.", fix);
                }
                return Check::fail(
                    id,
                    "The configured update target is unreadable or has invalid provenance.",
                    target_fix,
                );
            }
            match (installation.kind, installation.reason) {
                ("nix-profile" | "eon-install", None | Some("pinned-install"))
                    if installation.proved =>
                {
                    Check::pass(id, "The update route is readable locally.")
                }
                ("externally-managed" | "unmanaged", _) => Check::warn(
                    id,
                    "This route uses manual package maintenance.",
                    "Update through the package manager or installation method you used to install Eon.",
                ),
                (_, Some("trust-unconfigured")) => Check::warn(
                    id,
                    "The installer route is readable, but its signer is not configured.",
                    "Provision an independent allowed-signers file and set updates.allowed_signers.",
                ),
                _ => Check::warn(
                    id,
                    "Could not verify an update route ready for package maintenance.",
                    installation.next_step.as_deref().unwrap_or(target_fix),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn invalid_and_prerelease_archives_fail_provenance_before_discovery() {
        update::check_receipts(|installation, expected| {
            let install = install_check(&installation, &CallerBuild::Outside, None);
            let update = |configured| {
                update_check(&LocalUpdate::Target {
                    installation: installation.clone(),
                    configured,
                })
            };
            for check in [install, update(true)] {
                assert_eq!(check.fix.as_deref(), Some(expected));
                assert_eq!(check.status.label(), "FAIL");
                assert!(!check.message.contains("invalid provenance"));
            }
            let implicit = update(false);
            assert_eq!(implicit.status.label(), "WARN");
            assert_eq!(implicit.fix.as_deref(), Some(expected));
        });
    }

    #[test]
    fn nix_provenance_failures_keep_their_fixes() {
        for reason in ["source-unverified", "pinned-install", "provenance-invalid"] {
            let installation = LocalInstallation {
                kind: "nix-profile",
                variant_mismatch: reason == "source-unverified",
                reason: Some(reason),
                proved: false,
                next_step: None,
                error: None,
            };
            let install = install_check(&installation, &CallerBuild::Outside, None);
            let update = update_check(&LocalUpdate::Target {
                installation,
                configured: true,
            });
            let verify = "Verify or reinstall the package through the original installation route.";
            let target = "Check the [updates] target in config.toml and verify that installation through its owner.";
            let message = "Nix profile has invalid provenance. No calling window outside Eon.";
            let failure = "The configured update target is unreadable or has invalid provenance.";
            assert_eq!(install.message, message);
            assert_eq!(update.message, failure);
            assert_eq!(install.fix.as_deref(), Some(verify));
            assert_eq!(update.fix.as_deref(), Some(target));
        }
    }

    #[test]
    fn cached_patchelf_refusal_names_marker_to_clear() {
        let check = nvidia_gpu_check(
            gpu_check(None),
            &json!({"state":"fallback", "driver_version":"123.4", "fallback_reason":"patchelf_failed"}),
        );
        assert_eq!(check.status.label(), "WARN");
        let fix = check.fix.unwrap();
        assert!(fix.contains("failure-*"));
        assert!(fix.contains("${XDG_CACHE_HOME:-$HOME/.cache}/eon/nvidia-icd/"));
    }

    #[test]
    fn helix_distinguishes_failed_versions_from_inconclusive_waits() {
        assert!(helix_version_finding(Ok(ExitStatus::from_raw(0))).is_none());
        for result in [
            Ok(ExitStatus::from_raw(1 << 8)),
            Err(Bounded::Spawn(io::ErrorKind::NotFound.into())),
        ] {
            assert_eq!(
                helix_version_finding(result).unwrap().status.label(),
                "FAIL"
            );
        }
        for result in [
            Err(Bounded::TimedOut(LOCAL_PROBE_LIMIT)),
            Err(Bounded::Wait(io::Error::other("test wait failure"))),
            Err(Bounded::Interrupted),
        ] {
            assert_eq!(
                helix_version_finding(result).unwrap().status.label(),
                "WARN"
            );
        }
    }
}
