//! Private Rune host candidate entry. Built only with the non-default `candidate-rune` feature.
//!
//! - `venus-rune-candidate [--host rune|venus]` runs the canonical fixtures with
//!   `EON_VENUS_PRESENTATION_CONTROL` unset. Each stdin line advances one step. Presentations
//!   print `drawn CYCLE STEP NAME`. Exit 0 on window close, 1 on render, GPU, geometry or
//!   admission failure, and 2 on refusal or invalid arguments.
//! - Any other invocation (eon-yp6vg.7.9) takes `eon-venus`'s own launch arguments and
//!   presentation control, and runs Venus's `Application` with Rune as the native host. Exit 1
//!   on a startup, render or admission failure, as `eon-venus`.
#![forbid(unsafe_code)]

use eon_venus::rune_candidate::{Host, run};
use std::process::ExitCode;

fn main() -> ExitCode {
    // Both candidate hosts need a native Wayland display. Refuse before creating an event loop.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        eprintln!(
            "venus-rune-candidate needs a native Wayland display: WAYLAND_DISPLAY is not set \
             (X11 is not supported)"
        );
        return ExitCode::from(2);
    }
    let flags: Vec<_> = std::env::args_os().skip(1).collect();
    let host = match flags.as_slice() {
        [flag, host] if flag == "--host" => host.to_str(),
        [] if std::env::var_os("EON_VENUS_PRESENTATION_CONTROL").is_none() => Some("rune"),
        _ => None,
    };
    let fixture = match host {
        Some("rune") => Some(Host::Rune),
        Some("venus") => Some(Host::Venus),
        _ if matches!(flags.as_slice(), [flag, _] if flag == "--host") => {
            eprintln!("usage: venus-rune-candidate --host rune|venus");
            return ExitCode::from(2);
        }
        _ => None,
    };
    let Some(host) = fixture else {
        return match eon_venus::run_rune_candidate() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("venus-rune-candidate: {error}");
                ExitCode::from(1)
            }
        };
    };
    match run(host) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("venus-rune-candidate: {error}");
            ExitCode::from(1)
        }
    }
}
