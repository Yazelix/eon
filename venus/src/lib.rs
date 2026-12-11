//! Native presentation and interaction for one authoritative Orbit session.

/// Maximum OSC 8 target size accepted by Venus link actions.
pub const MAX_LINK_BYTES: usize = 4096;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Locks `mutex`, keeping its data when another thread panicked while holding it.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs the native Venus client with Rune.
#[doc(hidden)]
pub fn run_venus() -> Result {
    #[cfg(target_os = "linux")]
    if ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .into_iter()
        .all(|name| std::env::var_os(name).is_none_or(|value| value.is_empty()))
    {
        return Err("eon-venus needs a native Wayland display (X11 is not supported)".into());
    }
    application::rune_host::run(launch_arguments_from_env()?)
}

fn launch_arguments_from_env() -> Result<launch::LaunchArguments> {
    let mut args = launch::launch_arguments(
        std::env::args_os().skip(1),
        std::env::var_os("EON_VENUS_PRESENTATION_CONTROL"),
    )?;
    launch::apply_ui_font_env(
        &mut args.fonts,
        std::env::var_os("EON_VENUS_UI_FONT_DEFAULT"),
        std::env::var_os("EON_VENUS_UI_FONT_FAMILY"),
    )?;
    Ok(args)
}

#[cfg(test)]
fn fixture_input_lock() -> eon_workspace_protocol::v52::Shortcut {
    use eon_workspace_protocol::v52::{ALT, SHIFT, Shortcut};
    Shortcut {
        modifiers: ALT | SHIFT,
        key: "KeyI".into(),
    }
}

#[cfg(test)]
pub(crate) fn plain_cell_style() -> orbit_protocol::CellStyle {
    orbit_protocol::CellStyle {
        foreground: orbit_protocol::StyleColor::None,
        background: orbit_protocol::StyleColor::None,
        underline_color: orbit_protocol::StyleColor::None,
        underline: orbit_protocol::Underline::None,
        bold: false,
        italic: false,
        faint: false,
        blink: false,
        inverse: false,
        invisible: false,
        strikethrough: false,
        overline: false,
        selected: false,
        protected: false,
    }
}

mod accessibility;
mod application;
mod contour;
mod input;
mod launch;
mod model;
mod native_command;
mod render;
mod rune_candidate;
mod scene;
mod system;
mod transport;

// The library serves the `eon-venus` binary and its integration tests: they use the `pub` items.
#[cfg(test)]
pub(crate) use accessibility::Accessibility;
pub(crate) use accessibility::AccessibilityTarget;
pub(crate) use input::InputState;
pub use model::{
    ClipboardEffect, ConnectionState, ImageKey, ImageResource, LocalNoticeSource, ModelEffect,
    ModelError, SessionModel, WorkspaceModel,
};
pub(crate) use model::{active_popup, attention_only_change, focused_terminal, labels_only_change};
pub(crate) use native_command::{WindowCommand, external_command};
// `FontSetup`, `PaletteContrast` and `Renderer` stay `pub` until eon-m9s59.4 settles their
// test-only entry points.
pub use render::{
    CellMetrics, FontSetup, Palette, PaletteContrast, PaletteMode, Renderer, contrast_ratio,
};
pub(crate) use render::{
    FontSettings, FrameTimings, ImageResync, PaddingColor, PanelHeading, PresentOutcome,
    read_eon_icon,
};
#[cfg(test)]
pub(crate) use scene::SceneGraphics;
pub(crate) use scene::{
    AttentionFilter, BarItem, CellText, DialogKind, DialogScene, DialogText, DrawCell, DrawCursor,
    DrawRow, DrawStyle, GlyphRun, HeaderText, HeadingAction, HintSection, Hyperlink, LocalClock,
    PaneHeaderAction, ReleaseStage, ShortcutGroup, ShortcutHint, ShortcutHintsScene, ShortcutRow,
    SidebarRow, WindowMenuAction, WorkspaceFocus, WorkspaceHeaderControl, WorkspacePane,
    attention_inbox_hints, shown_workspace, validate_copy_uri, validate_open_uri,
    workspace_column_width, wrapped_lines,
};
pub use scene::{
    Color, EonBar, Scene, ScenePlacement, ScenePreview, SceneRect, SidebarView, WorkspaceHit,
    WorkspaceScene,
};
pub(crate) use system::Load;
pub use system::{
    BarLoad, CpuReadings, CpuTimes, CpuUse, DEFAULT_LOAD, DiskUse, GpuDevice, GpuStatus, GpuUse,
    RamUse,
};
pub use transport::bench_trace;
pub(crate) use transport::{
    BenchTrace, Outgoing, SendError, Transport, TransportEvent, WorkspaceEvent, WorkspaceTransport,
    bench_tracing, frame_elapsed, frame_time, read_workspace_response,
};
