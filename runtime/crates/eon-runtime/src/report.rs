//! The runtime facts `eon report` prints (EON-C1). Each is read without starting a process or
//! creating, changing or removing configuration or runtime state; the product assembles and
//! redacts the report.

use super::{
    cli::{Inputs, calling_terminal, versions},
    diagnostics::{newest_log, orbit_run_generation},
    generation::Namespace,
    supervisor::{base_runtime_directory, window_runtime_directory},
    windows::listed_window,
};
use serde::Deserialize;
use std::path::PathBuf;

/// How many lines of the supervisor log the report shows. It stays fixed so that maintainers
/// see the same view from everyone; the report names the log for anyone who needs more.
const LOG_LINES: usize = 40;

/// What `eon report` prints of this runtime: each fact, or why it is unknown.
pub struct ReportFacts {
    /// Output of `eon versions`, including only shipped components.
    pub versions: Result<String, String>,
    /// The caller's window, `default` outside Eon, as one `eon window ls --json` object without
    /// its labels (window name, busy terminals' names): the caller's generation, else the
    /// window's one running generation; none when none is running.
    pub window: Result<Option<String>, String>,
    /// The newest supervisor log of the caller's window generation, else for the report the
    /// newest of any, with its last lines. Doctor reads only the caller's generation.
    pub log: Result<(PathBuf, String), String>,
    /// The adapter Venus last recorded in that generation's logs, or in the newest supervisor
    /// generation's when `log` is a launch failure.
    pub gpu: Option<GpuAdapter>,
}

/// The adapter Venus draws on, as its `venus: gpu adapter` supervisor-log line records it.
#[derive(Debug, Deserialize)]
pub struct GpuAdapter {
    name: String,
    device_type: String,
    backend: String,
    driver: String,
    driver_info: String,
    pub software: bool,
}

impl GpuAdapter {
    /// The last record in `log` that parses, without the control characters and line breaks
    /// a driver may put in its strings, so it prints as one line (EON-C1).
    pub(super) fn last_in(log: &str) -> Option<Self> {
        let mut gpu: Self = log.lines().rev().find_map(|line| {
            serde_json::from_str(line.strip_prefix("venus: gpu adapter ")?).ok()
        })?;
        for field in [
            &mut gpu.name,
            &mut gpu.device_type,
            &mut gpu.backend,
            &mut gpu.driver,
            &mut gpu.driver_info,
        ] {
            field.retain(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'));
        }
        Some(gpu)
    }

    /// The adapter on one line, leaving out the driver fields it leaves empty, as Metal does.
    pub fn summary(&self) -> String {
        let mut details = format!("{}, {}", self.device_type, self.backend);
        for (label, value) in [("driver", &self.driver), ("driver info", &self.driver_info)] {
            if !value.is_empty() {
                details += &format!(", {label} {value}");
            }
        }
        format!("{} ({details})", self.name)
    }
}

pub(super) struct ListedWindow {
    pub generation: String,
    pub caller_build: Option<String>,
    pub json: String,
}

pub enum CallerBuild {
    Outside,
    Unknown,
    Known(String),
}

pub struct DiagnosticWindow {
    pub caller_build: CallerBuild,
    caller_generation: Option<String>,
    listed: Result<Option<ListedWindow>, String>,
    /// The report's facts may come from a window other than the caller's.
    fallback: bool,
}

/// Identify the report's window from local records. Wire-level caller validation
/// reconciles terminals and can change runtime state.
pub fn diagnostic_window(inputs: &Inputs, include_default: bool) -> DiagnosticWindow {
    let (caller_build, caller_generation, listed) = match calling_terminal() {
        Ok(None) if !include_default => (CallerBuild::Outside, None, Ok(None)),
        Ok(caller) => {
            let base = base_runtime_directory("eon");
            let root = if caller.is_some() {
                window_runtime_directory(&base)
            } else {
                base.clone()
            };
            let generation = caller.as_deref().and_then(orbit_run_generation);
            let listed = if include_default || generation.is_some() {
                listed_window(
                    inputs,
                    Namespace {
                        base: &base,
                        root: &root,
                    },
                    generation.as_deref(),
                    caller.as_deref(),
                )
            } else {
                Ok(None)
            };
            let caller_build = if caller.is_none() {
                CallerBuild::Outside
            } else {
                listed
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .filter(|window| Some(&window.generation) == generation.as_ref())
                    .and_then(|window| window.caller_build.clone())
                    .map_or(CallerBuild::Unknown, CallerBuild::Known)
            };
            (caller_build, generation, listed)
        }
        Err(failure) => (CallerBuild::Unknown, None, Err(failure.detail)),
    };
    DiagnosticWindow {
        caller_build,
        caller_generation,
        listed,
        fallback: include_default,
    }
}

pub fn report_facts(inputs: &Inputs, window: DiagnosticWindow) -> ReportFacts {
    let log = newest_log(
        window.caller_generation.as_deref().or_else(|| {
            window
                .listed
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .map(|window| window.generation.as_str())
        }),
        window.fallback,
        LOG_LINES,
    );
    let (log, gpu) = match log {
        Ok((path, tail, gpu)) => (Ok((path, tail)), gpu),
        Err(reason) => (Err(reason), None),
    };
    ReportFacts {
        versions: versions(inputs),
        window: window.listed.map(|window| window.map(|window| window.json)),
        log,
        gpu,
    }
}

#[cfg(test)]
mod tests {
    use super::GpuAdapter;

    #[test]
    fn the_last_adapter_record_that_parses_wins_and_prints_as_one_line() {
        let record = |name: &str, device_type: &str, driver: &str, software: bool| {
            let record = serde_json::json!({"name": name, "device_type": device_type,
                "backend": "Vulkan", "driver": driver, "driver_info": "Mesa 25.1",
                "software": software});
            format!("venus: gpu adapter {record}\n")
        };
        let hardware = record("Intel(R) Graphics", "IntegratedGpu", "Intel", false);
        let software = record("llvmpipe (LLVM 19)", "Cpu", "llvmpipe", true);
        assert!(GpuAdapter::last_in("12:00 supervisor started\nvenus: lost\n").is_none());
        let gpu = GpuAdapter::last_in(&hardware).unwrap();
        let summary =
            "Intel(R) Graphics (IntegratedGpu, Vulkan, driver Intel, driver info Mesa 25.1)";
        assert!(!gpu.software && gpu.summary() == summary, "{gpu:?}");
        // Recovery's later record wins. A cut or malformed line after it does not replace it.
        let cut = "venus: gpu adapter {\"name\":\"cut\nvenus: gpu adapter []\n";
        let log = format!("{hardware}12:01 supervisor note\n{software}{cut}");
        let gpu = GpuAdapter::last_in(&log).unwrap();
        assert!(gpu.software && gpu.name.starts_with("llvmpipe"), "{gpu:?}");
        // Driver strings lose control characters and line breaks. Metal's empty fields drop out.
        let metal = r#"venus: gpu adapter {"name":"Apple\u001b M2\nPASS\u2028","device_type":"IntegratedGpu","backend":"Metal","driver":"","driver_info":"\r","software":false}"#;
        let gpu = GpuAdapter::last_in(metal).unwrap();
        assert_eq!(gpu.summary(), "Apple M2PASS (IntegratedGpu, Metal)");
    }
}
