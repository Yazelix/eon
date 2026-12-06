//! Native presentation and interaction for one authoritative Orbit session.

/// Maximum OSC 8 target size accepted by Venus link actions.
pub const MAX_LINK_BYTES: usize = 4096;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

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
    launch::launch_arguments(
        std::env::args_os().skip(1),
        std::env::var_os("EON_VENUS_PRESENTATION_CONTROL"),
    )
}

#[cfg(test)]
fn fixture_input_lock() -> eon_workspace_protocol::v51::Shortcut {
    use eon_workspace_protocol::v51::{ALT, SHIFT, Shortcut};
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

#[cfg(test)]
pub(crate) use accessibility::Accessibility;
pub use accessibility::AccessibilityTarget;
pub use input::InputState;
pub use model::{
    ClipboardEffect, ConnectionState, ImageKey, ImageResource, LocalNoticeSource, ModelEffect,
    ModelError, SessionModel, WorkspaceModel, active_popup, attention_only_change,
    focused_terminal, labels_only_change,
};
pub use native_command::{WindowCommand, external_command};
pub use render::{
    CellMetrics, FontSettings, FontSetup, FrameTimings, ImageResync, PaddingColor, Palette,
    PaletteContrast, PaletteMode, PanelHeading, PresentOutcome, RenderError, RenderTimings,
    Renderer, contrast_ratio, read_eon_icon,
};
pub use scene::{
    AttentionFilter, AttentionFilterChip, BarItem, CellText, Color, DialogKind, DialogScene,
    DialogText, DrawCell, DrawCursor, DrawRow, DrawStyle, EonBar, GlyphRun, HeaderText,
    HeadingAction, HintSection, Hyperlink, LocalClock, PaneHeaderAction, QuotaPaceHistory,
    ReleaseStage, Scene, SceneGraphics, ScenePlacement, ScenePreview, SceneRect, ShortcutGroup,
    ShortcutHint, ShortcutHintsScene, ShortcutRow, SidebarRow, SidebarView, WindowMenuAction,
    WorkspaceColumn, WorkspaceFocus, WorkspaceHeaderControl, WorkspaceHit, WorkspacePane,
    WorkspaceScene, WorkspaceTab, attention_inbox_hints, shown_workspace, validate_copy_uri,
    validate_open_uri, window_summary, workspace_column_width, wrapped_lines,
};
pub(crate) use system::Load;
pub use system::{
    BarLoad, CpuReadings, CpuTimes, CpuUse, DEFAULT_LOAD, DiskUse, GpuDevice, GpuStatus, GpuUse,
    RamUse,
};
pub use transport::{
    BenchTrace, Outgoing, SendError, Transport, TransportEvent, WorkspaceEvent, WorkspaceTransport,
    bench_trace, bench_tracing, frame_elapsed, frame_time, read_workspace_response,
};
