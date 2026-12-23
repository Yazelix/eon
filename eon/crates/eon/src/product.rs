use eon_runtime::{
    BarLoad, Defaults, Inputs, ManagedPrograms, PaddingColor, PopupCatalog, PopupCommand,
    PopupDefinition, ReleaseStage, ShellConfig, SlotClass, SlotPolicy, StartupAnimation,
    TerminalAccess, TerminalConfig,
};
use eon_workspace_protocol::v52::{ALT, PopupGeometry, PopupKey, SHIFT, Shortcut};

pub(crate) const RELEASE_STAGE: ReleaseStage = ReleaseStage::Beta;
/// `VERSION FINGERPRINT` of a local composition's own Atuin; empty in the published product.
const LOCAL_ATUIN: &str = env!("EON_LOCAL_ATUIN");

pub(crate) fn inputs(launch: Result<eon_runtime::LaunchInputs, String>) -> Inputs {
    const MANIFEST: &str = include_str!("../../../../components/eon-v5.json");
    // The composition supplies its Helix here; without it, this build has none.
    let helix = nonempty_environment_path("EON_HX");
    let omitted: &[&str] = if helix.is_some() { &[] } else { &["helix"] };
    let session_bin = nonempty_environment_path("EON_SESSION_BIN");
    let (component_report, composed_components) =
        match eon_manifest::version_reports(MANIFEST, omitted) {
            Ok((whole, composed)) => (
                Ok(composed_atuin(&whole, LOCAL_ATUIN)),
                Ok(composed_atuin(&composed, LOCAL_ATUIN)),
            ),
            Err(error) => (Err(error.to_string()), Err(error.to_string())),
        };
    Inputs {
        launch,
        target_launch_facts: crate::launch::target_facts,
        version: env!("CARGO_PKG_VERSION"),
        release_stage: RELEASE_STAGE,
        skill: include_str!("../../../skills/eon/SKILL.md"),
        component_report,
        presentation_protocols: eon_manifest::presentation_protocols(MANIFEST)
            .map_err(|error| error.to_string()),
        composed_components,
        assembly: concat!(env!("EON_WORKSPACE_DIGEST"), env!("EON_LOCAL_ATUIN")).as_bytes(),
        slot_policy: SlotPolicy {
            count: 2,
            default_class: SlotClass::Heavy,
            nix_max_running: 1,
            priority_burst: 1,
            nice: 19,
            cargo_jobs: 6,
            test_threads: 2,
            wait_timeout_seconds: 0,
            poll_seconds: 5,
            status_interval_seconds: 60,
            wait_alert_seconds: 2700,
            max_load_per_cpu: 0.75,
            min_available_memory_percent: 20.0,
            min_available_memory_mib: 4096,
            max_memory_pressure_percent: 10.0,
            max_io_pressure_percent: 50.0,
            guard_clear_seconds: 20,
            quiet_max_seconds: 5400,
        },
        defaults: Defaults {
            bar_widgets: &[
                "codex_quota_5h",
                "codex_quota_7d",
                "claude_quota_5h",
                "claude_quota_7d",
                "claude_quota_scoped",
                "cpu",
                "ram",
                "disk",
                "clock",
                "version",
            ],
            bar_load: BarLoad {
                ram: [60, 75, 90],
                cpu: [60, 75, 90],
                disk: [60, 75, 90],
                cpu_average_seconds: 30,
                cpu_temperature_celsius: [85, 95],
            },
            bar_gpu_interval_seconds: 30,
            bar_disk_path: "~",
            shell: ShellConfig {
                command: vec!["eon-nu".into()],
                starship: true,
                zoxide: true,
                atuin: true,
                carapace: true,
                mise: true,
            },
            terminal: TerminalConfig {
                background_opacity: 0.8,
                background_blur: true,
                padding_color: PaddingColor::Extend,
                pane_frames: true,
                panel_heading: eon_runtime::PanelHeading::Connected,
                detect_local_hosts: true,
                focus_color: None,
                border_width: None,
                focus_border_width: None,
                cursor_trail_color: None,
                cursor_trail_duration: Some(1.5),
                font_family: None,
                font_fallbacks: vec![
                    "Symbols Nerd Font Mono".into(),
                    "Accelerando Terminal".into(),
                ],
                ui_font_family: "Open Sans".into(),
                font_size: None,
                line_height: None,
                columns: None,
                rows: None,
            },
            anima: StartupAnimation {
                enabled: true,
                style: "random".into(),
                duration_seconds: 3,
            },
            warning_close_last_tab: true,
            animate_working_badge: true,
            number_keys: true,
            sidebar_enabled: true,
            attention: eon_runtime::AttentionNotifications {
                notify: true,
                notify_names: true,
            },
            terminal_access: TerminalAccess::Window,
            send_enter_delay_ms: 300,
            send_typing_quiet_ms: 2000,
            popups: PopupCatalog {
                released_shortcuts: Default::default(),
                input_lock: Shortcut {
                    modifiers: ALT | SHIFT,
                    key: "KeyI".into(),
                },
                geometry: PopupGeometry {
                    side_margin: 8.0,
                    vertical_margin: 4.0,
                },
                entries: [
                    // Project has no command of its own: it shows the tab's Files pair
                    // on quick search (EON-C18).
                    (
                        "project",
                        "Quick search",
                        "KeyZ",
                        ALT,
                        PopupCommand::Argv(Vec::new()),
                        false,
                    ),
                    (
                        "git",
                        "Git",
                        "KeyJ",
                        ALT | SHIFT,
                        PopupCommand::Argv(vec!["eon-lazygit".into()]),
                        true,
                    ),
                    (
                        "agent",
                        "Agent",
                        "KeyL",
                        ALT | SHIFT,
                        PopupCommand::AgentAuto,
                        true,
                    ),
                    (
                        "editor",
                        "Editor",
                        "KeyO",
                        ALT | SHIFT,
                        PopupCommand::Editor,
                        true,
                    ),
                    (
                        "files",
                        "Files",
                        "KeyY",
                        ALT | SHIFT,
                        PopupCommand::Argv(vec!["eon-files".into()]),
                        true,
                    ),
                    (
                        "anima",
                        "Anima",
                        "KeyA",
                        ALT | SHIFT,
                        PopupCommand::Argv(vec!["anima".into()]),
                        false,
                    ),
                    (
                        "commands",
                        "Commands",
                        "KeyM",
                        ALT | SHIFT,
                        PopupCommand::Argv(vec!["eon-commands".into()]),
                        false,
                    ),
                    (
                        "sessions",
                        "Sessions",
                        "KeyS",
                        ALT | SHIFT,
                        PopupCommand::Argv(vec!["eon-sessions".into()]),
                        false,
                    ),
                    // Scrollback's command is built for each press (EON-C10).
                    (
                        "scrollback",
                        "Scrollback",
                        "KeyE",
                        ALT | SHIFT,
                        PopupCommand::Scrollback,
                        false,
                    ),
                ]
                .into_iter()
                .map(
                    |(id, label, key, modifiers, command, keep_alive)| PopupDefinition {
                        id: id.into(),
                        label: label.into(),
                        shortcut: PopupKey::Bound(Shortcut {
                            modifiers,
                            key: key.into(),
                        }),
                        command,
                        keep_alive,
                    },
                )
                .collect(),
            },
            ansi_palette: "000000,cd0000,00cd00,cdcd00,1093f5,cd00cd,00cdcd,faebd7,404040,ff0000,00ff00,ffff00,11b5f6,ff00ff,00ffff,ffffff",
            terminal_default_colors: [[0xff; 3], [0; 3]],
            custom_popup_keep_alive: true,
            // The packaged Helix on Eon's terminal PATH; none in a build without Helix.
            editor: helix.as_ref().map(|_| &["hx"][..]),
            editor_kind: eon_runtime::EditorKind::Auto,
            editor_open_in: eon_runtime::EditorOpenIn::Popup,
            agent_commands: &[
                &["claude", "--resume"],
                // Codex's shared daemon would run this terminal's eon commands as another terminal.
                &["codex", "resume", "--no-daemon"],
                &["agy", "--continue"],
                &["opencode", "--continue"],
                &["grok"],
                &["pi"],
            ],
            agent_launch: agent_popup_launch,
        },
        orbit: configured_program("EON_ORBIT", "eon-orbit"),
        venus: configured_program("EON_VENUS", "eon-venus"),
        codexbar: configured_program("EON_CODEXBAR", "codexbar"),
        anima: configured_program("EON_ANIMA", "anima"),
        icon: eon_icon(std::env::var_os("EON_ICON")),
        managed: ManagedPrograms {
            nu: configured_program("EON_NU", "nu"),
            bash: configured_program("EON_BASH", "bash"),
            helix,
            yazi: configured_program("EON_YAZI", "yazi"),
            ya: configured_program("EON_YA", "ya"),
            lazygit: configured_program("EON_LAZYGIT", "lazygit"),
            nu_vendor_autoload: nonempty_environment_path("EON_NU_VENDOR_AUTOLOAD"),
            bash_rc: nonempty_environment_path("EON_BASH_RC"),
            atuin_fallback_bin: session_bin.as_deref().and_then(atuin_fallback),
            shell_bin: session_bin,
        },
    }
}

/// `report` with a local composition's Atuin in place of the manifest's pinned one (EON-C2).
fn composed_atuin(report: &str, local: &str) -> String {
    let pinned = report.lines().find(|line| line.starts_with("atuin "));
    let (Some((version, fingerprint)), Some(pinned)) = (local.split_once(' '), pinned) else {
        return report.into();
    };
    let target = pinned.rsplit(' ').next().unwrap_or_default();
    let composed = format!("atuin {version} local-override-{fingerprint} {target}");
    report.replacen(pinned, &composed, 1)
}

/// The directory beside the session bin that holds only the bundled Atuin (EON-C3).
fn atuin_fallback(session_bin: &std::path::Path) -> Option<std::path::PathBuf> {
    session_bin
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.join("atuin-fallback"))
}

fn agent_popup_launch(
    config: &std::path::Path,
    directory: &std::path::Path,
) -> Result<Option<Vec<std::ffi::OsString>>, String> {
    #[cfg(target_os = "linux")]
    if rota::cli::config_source(Some(&config.join("agent.toml")), directory)?.is_some() {
        let executable = std::env::current_exe()
            .map_err(|error| format!("cannot find the running Eon executable: {error}"))?;
        return Ok(Some(vec![
            executable.into_os_string(),
            "agent".into(),
            "launch".into(),
            "--popup".into(),
        ]));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (config, directory);
    Ok(None)
}

fn configured_program(variable: &str, fallback: &str) -> std::path::PathBuf {
    std::env::var_os(variable).map_or_else(|| fallback.into(), std::path::PathBuf::from)
}

/// The Eon icon's image from `EON_ICON`. Venus refuses a relative `--eon-icon`, so a relative
/// path counts as no icon rather than stopping every workspace window from launching.
fn eon_icon(value: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    value
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn nonempty_environment_path(name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::{atuin_fallback, composed_atuin, eon_icon, inputs};

    #[test]
    fn a_local_composition_reports_its_own_atuin() {
        let (whole, composed) = eon_manifest::version_reports(
            include_str!("../../../../components/eon-v5.json"),
            &["helix"],
        )
        .unwrap();
        let pinned = whole.lines().find(|line| line.starts_with("atuin "));
        let pinned = pinned.unwrap();
        let target = pinned.rsplit(' ').next().unwrap();
        let local = format!("atuin 99.1.0-beta.2 local-override-abc123 {target}");
        for report in [whole.as_str(), composed.as_str()] {
            assert_eq!(composed_atuin(report, ""), report);
            assert_eq!(
                composed_atuin(report, "99.1.0-beta.2 abc123"),
                report.replace(pinned, &local)
            );
        }
    }

    #[test]
    fn the_atuin_fallback_needs_a_session_bin_with_a_parent() {
        for (session_bin, fallback) in [
            ("/e/libexec/eon/bin", Some("/e/libexec/eon/atuin-fallback")),
            ("/bin", Some("/atuin-fallback")),
            ("/", None),
            ("bin", None),
            ("", None),
        ] {
            assert_eq!(
                atuin_fallback(session_bin.as_ref()),
                fallback.map(Into::into),
                "{session_bin}"
            );
        }
    }

    #[test]
    fn packaged_font_defaults_include_accelerando() {
        let fonts = inputs(Err("unwrapped test".into()))
            .defaults
            .terminal
            .font_fallbacks;
        assert_eq!(fonts, ["Symbols Nerd Font Mono", "Accelerando Terminal"]);
    }

    #[test]
    fn agent_popup_defaults_use_resume_order() {
        let expected: &[&[&str]] = &[
            &["claude", "--resume"],
            &["codex", "resume", "--no-daemon"],
            &["agy", "--continue"],
            &["opencode", "--continue"],
            &["grok"],
            &["pi"],
        ];
        let defaults = inputs(Err("unwrapped test".into())).defaults;
        assert_eq!(defaults.agent_commands, expected);
    }

    #[test]
    fn eon_icon_takes_only_an_absolute_path() {
        assert_eq!(
            eon_icon(Some("/nix/store/x-eon/share/eon/eon-icon-256.rgba".into())),
            Some("/nix/store/x-eon/share/eon/eon-icon-256.rgba".into())
        );
        for value in [
            None,
            Some(""),
            Some("eon-icon.rgba"),
            Some("./share/eon-icon.rgba"),
        ] {
            assert_eq!(eon_icon(value.map(Into::into)), None, "{value:?}");
        }
    }

    #[test]
    fn default_popup_catalog_matches_venus_fixture() {
        use eon_workspace_protocol::shortcuts::{Platform, modifier_names};
        use std::fmt::Write as _;

        let mut actual =
            String::from("# Default popup catalog synced with eon/crates/eon/src/product.rs.\n");
        for entry in inputs(Err("unwrapped test".into())).defaults.popups.entries {
            let (id, label) = (&entry.id, &entry.label);
            assert!(!id.contains(['\t', '\n', '\r']) && !label.contains(['\t', '\n', '\r']));
            match entry.shortcut {
                super::PopupKey::Bound(shortcut) => {
                    shortcut.validate().unwrap();
                    let mods = modifier_names(Platform::Linux, shortcut.modifiers);
                    writeln!(actual, "{id}\t{label}\t{mods}\t{}", shortcut.key).unwrap();
                }
                super::PopupKey::Unbound => writeln!(actual, "{id}\t{label}\t-\t-").unwrap(),
                super::PopupKey::Overridden { .. } => panic!("default popup {id} overridden"),
            }
        }
        assert_eq!(
            actual,
            include_str!("../../../../venus/tests/fixtures/default-popups.tsv"),
            "venus/tests/fixtures/default-popups.tsv drifted from eon/crates/eon/src/product.rs"
        );
    }
}
