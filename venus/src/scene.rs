use crate::contour::{
    CardFill, band_cap_space, bar_card_margin, bar_edge, bar_pill_band, chrome_title_metrics,
    first_band_clearance, header_height, header_heights, painted_bottom, pill_row, stack_band,
    tab_gap, tab_inset, tab_max_width, tab_row, title_rule_y, title_tab_return, title_tab_rise,
};
use crate::{
    CpuUse, DiskUse, GpuUse, Load, MAX_LINK_BYTES, RamUse,
    model::{active_popup, focused_terminal, presented_panes},
    render::CellMetrics,
};
#[cfg(test)]
use eon_workspace_protocol::v53::{ALT, SHIFT};
use eon_workspace_protocol::v53::{
    Attention, AttentionKind, AttentionState, BusyTerminals, ClaudeQuotaState, CloseEnd,
    CloseScope, CodexQuotaState, GoogleQuotaState, MAX_COLUMNS, MAX_QUOTA_WINDOWS, PopupEntry,
    QuotaWindow, Sidebar, Snapshot, Tab, TargetId,
};
use orbit_protocol::{
    Cell, CellStyle, CellWidth, CursorShape, Frame, PlacementState, Rgb, Row, Screen, SourceRect,
    StyleColor, Underline, session::VerticalDirection,
};
use std::{
    borrow::Cow,
    cell::RefCell,
    ffi::OsStr,
    fmt::Write,
    ops::{Range, RangeInclusive},
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{Arc, Mutex},
};
use winit::dpi::PhysicalSize;

pub(crate) mod tokens;

use tokens::{
    WRAPPED_LINE_ROWS, attention_app_size, attention_row_gap, attention_status_size,
    attention_symbol_gap, badge_size, card_gap, dialog_padding, hint_hover_reach, icon_gap,
    inner_inset, popup_label_font_size, popup_title_gutter, sidebar_heading_gap, stack_inset,
};

/// Physical rectangle shared by workspace drawing, hit testing, and accessibility.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneRect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// The whole-pixel edge of the pixels whose centres lie past `edge`.
pub(crate) fn pixel_edge(edge: f32) -> f32 {
    (edge - 0.5).ceil()
}

impl SceneRect {
    /// Rounded native dimensions used by Orbit resize admission.
    #[must_use]
    pub fn screen_size(self) -> PhysicalSize<u32> {
        PhysicalSize::new(
            self.width.max(0.0).round() as u32,
            self.height.max(0.0).round() as u32,
        )
    }

    #[must_use]
    pub fn right(self) -> f32 {
        self.left + self.width
    }

    #[must_use]
    pub fn bottom(self) -> f32 {
        self.top + self.height
    }

    #[must_use]
    pub fn edges(self) -> [f32; 4] {
        [self.left, self.top, self.right(), self.bottom()]
    }

    #[must_use]
    pub fn from_edges([left, top, right, bottom]: [f32; 4]) -> Self {
        Self {
            left,
            top,
            width: right - left,
            height: bottom - top,
        }
    }

    /// This rect with its edges on whole pixels.
    #[must_use]
    pub fn snapped(self) -> Self {
        Self::from_edges(self.edges().map(f32::round))
    }

    /// This rect on the whole pixels whose centres it covers, as the GPU fills it: an edge on a
    /// half pixel takes that pixel.
    #[must_use]
    pub(crate) fn covered(self) -> Self {
        Self::from_edges(self.edges().map(pixel_edge))
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        (self.left..self.right()).contains(&x) && (self.top..self.bottom()).contains(&y)
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (left < right && top < bottom).then_some(Self {
            left,
            top,
            width: right - left,
            height: bottom - top,
        })
    }
}

/// One Eon-authored tab projected into native geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTab {
    pub id: String,
    pub selected: bool,
    pub rect: SceneRect,
    label: String,
    accessible_label: String,
    /// The tab's attention badge while the agent sidebar is not visible.
    pub(crate) badge: Option<TabBadge>,
}

/// An EON-C31 attention badge on a tab pill's corner, on a scroll edge for hidden tabs, or as
/// a sidebar row's state glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TabBadge {
    /// Needs input, error, finished, working or background; sidebar rows also show idle and
    /// unavailable.
    pub(crate) state: AttentionState,
    /// Every terminal in the tab's rollup state is stale, or the row's record is.
    pub(crate) dimmed: bool,
    pub(crate) rect: SceneRect,
}

impl TabBadge {
    /// The tab's badge state, the word naming it and whether it is dimmed; idle and unavailable
    /// show no badge.
    fn of(tab: &Tab) -> Option<(AttentionState, &'static str, bool)> {
        let state = tab.attention_rollup?;
        let word = match state {
            AttentionState::NeedsInput => "needs input",
            AttentionState::Error => "error",
            AttentionState::Finished => "finished",
            AttentionState::Working => "working",
            AttentionState::Background => "waiting on background work",
            AttentionState::Idle | AttentionState::Unavailable => return None,
        };
        let dimmed = tab
            .columns
            .iter()
            .flat_map(|column| &column.panes)
            .map(|pane| &pane.attention)
            .chain(tab.popups.iter().map(|popup| &popup.attention))
            .flatten()
            .filter(|attention| attention.state == state)
            .all(|attention| attention.record.as_ref().is_some_and(|record| record.stale));
        Some((state, word, dimmed))
    }

    /// The badge's square: as wide as the label padding at most, so it never meets the label,
    /// overhanging the pill's top-right corner into the gap after it and the inset above it.
    /// Typography too small for a six-pixel badge shows no glyph, so it gets none; the tab's
    /// accessible name still carries its state.
    fn corner(pill: SceneRect, metrics: CellMetrics, gap: f32) -> Option<SceneRect> {
        let size = metrics.padding.min(badge_size(metrics)).round();
        let overhang = (size / 4.0).min(gap / 2.0).floor();
        (size >= 6.0).then_some(SceneRect {
            left: pill.right() - size + overhang,
            top: (pill.top - overhang).max(0.0),
            width: size,
            height: size,
        })
    }
}

/// What the agent sidebar's rows need besides the snapshot (VEN-C30).
#[derive(Clone, Copy, Default)]
pub struct SidebarView<'a> {
    /// Retained vertical offset in physical pixels; Scene clamps it to the current content.
    pub scroll: f32,
    /// The wall-clock Unix milliseconds that row ages count to.
    pub now: u64,
    /// The keyboard-focused row's target while the sidebar holds focus.
    pub focused: Option<&'a str>,
}

/// A tab's heading in the agent sidebar, such as `3  site`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SidebarHeading {
    pub(crate) tab: String,
    pub(crate) label: String,
    pub(crate) rect: SceneRect,
}

/// One terminal with attention in the agent sidebar (VEN-C30).
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarRow {
    pub tab: String,
    /// The exact pane id or popup instance that `FocusAttention` names.
    pub target: String,
    pub(crate) rect: SceneRect,
    /// The state glyph, dimmed while the record is stale.
    pub(crate) glyph: TabBadge,
    /// The reporting program's icon, separate from its account's quota mark.
    pub(crate) icon: Option<(AppIcon, SceneRect)>,
    /// Where the row's text lines start, after the glyph and reserved icon slot.
    pub(crate) text_left: f32,
    /// Where every text line stops, clear of the popup marker.
    pub(crate) text_right: f32,
    /// The pane's pinned name, else Claude's session name, the record title or app name.
    pub(crate) title: String,
    /// The age, the source terminal, "+N" for other records, "status stale" and the pane's tag.
    pub(crate) detail: String,
    /// The popup outline marker at the padded right edge, centered across the row.
    pub(crate) popup_marker: Option<SceneRect>,
    /// A needs-input row's message line.
    pub(crate) message: Option<String>,
    pub(crate) focused: bool,
    /// The row's source terminal is the one the active tab focuses, so it takes the focus outline.
    pub(crate) current: bool,
    /// Milliseconds since the record changed; unavailable rows have no age.
    age: Option<u64>,
    pub(crate) accessible_label: String,
}

impl SidebarRow {
    fn reveal_scroll(&self, viewport: SceneRect, scroll: f32, limit: f32) -> f32 {
        if self.rect.height > viewport.height && self.rect.intersection(viewport).is_some() {
            return scroll;
        }
        let top = self.rect.top - viewport.top;
        let delta = if top < 0.0 {
            top
        } else {
            (self.rect.bottom() - viewport.bottom()).min(top).max(0.0)
        };
        (scroll + delta).clamp(0.0, limit)
    }

    fn shift(&mut self, delta: f32) {
        self.rect.top += delta;
        self.glyph.rect.top =
            (self.rect.top + (self.rect.height - self.glyph.rect.height) / 2.0).floor();
        if let Some(rect) = &mut self.popup_marker {
            rect.top += delta;
        }
        if let Some((_, rect)) = &mut self.icon {
            rect.top = (self.rect.top + (self.rect.height - rect.height) / 2.0).floor();
        }
    }
}

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;
const DAY_MS: u64 = 24 * HOUR_MS;

/// The unit an age `elapsed` long counts in: its length, shown suffix and word.
fn age_unit(elapsed: u64) -> (u64, &'static str, &'static str) {
    if elapsed < HOUR_MS {
        (MINUTE_MS, "m", "minute")
    } else if elapsed < DAY_MS {
        (HOUR_MS, "h", "hour")
    } else {
        (DAY_MS, "d", "day")
    }
}

/// A row's age as shown, such as "4m", and as spoken, such as "4 minutes ago".
fn age_labels(elapsed: u64) -> (String, String) {
    if elapsed < MINUTE_MS {
        return ("now".into(), "just now".into());
    }
    let (step, short, unit) = age_unit(elapsed);
    let count = elapsed / step;
    let plural = if count == 1 { "" } else { "s" };
    (
        format!("{count}{short}"),
        format!("{count} {unit}{plural} ago"),
    )
}

/// Milliseconds until an age `elapsed` long next changes its label.
fn age_wait(elapsed: u64) -> u64 {
    let (step, _, _) = age_unit(elapsed);
    step - elapsed % step
}

impl WorkspaceTab {
    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    pub(crate) fn accessible_label(&self) -> &str {
        &self.accessible_label
    }
}

/// One Eon-authored pane header projected into native accordion geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspacePane {
    pub id: String,
    pub live: bool,
    pub selected: bool,
    pub rect: SceneRect,
    /// Full button targets, ordered Zoom then Close; omitted together when clipped or too narrow.
    pub actions: Option<[SceneRect; 2]>,
    show_actions: bool,
    pub zoom_enabled: bool,
    label: String,
}

/// Actions on one pane header, shared by drawing, input and accessibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneHeaderAction {
    Zoom,
    Close,
}

impl PaneHeaderAction {
    pub const ALL: [Self; 2] = [Self::Zoom, Self::Close];

    #[must_use]
    pub fn label(self, pane: &str, zoomed: bool) -> String {
        match self {
            Self::Zoom if zoomed => "Restore columns".into(),
            Self::Zoom => format!("Zoom pane {pane}"),
            Self::Close => format!("Close pane {pane}"),
        }
    }

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Zoom => 0,
            Self::Close => 1,
        }
    }
}

/// Actions on enclosure headings, shared by drawing, input and accessibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeadingAction {
    HidePopup,
    HideSidebar,
    /// A Stack tab's Close, by its column's position among the tab's columns, left to right.
    CloseStack(usize),
}

/// A column other than the selected one: its accordion headers and terminal area.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceColumn {
    /// Position among the tab's columns, left to right.
    pub index: usize,
    pub panes: Vec<WorkspacePane>,
    pub terminal: SceneRect,
    pub(crate) chrome: SceneRect,
    /// The label of its Stack tab, while its Stack band shows.
    pub(crate) stack_label: Option<String>,
    /// The Close button in its Stack tab's title row, while it fits.
    pub(crate) stack_close: Option<SceneRect>,
}

impl WorkspacePane {
    /// Paint and pointer targets; hidden buttons still reserve their semantic bounds.
    pub(crate) fn visible_actions(&self) -> Option<[SceneRect; 2]> {
        self.actions.filter(|_| self.show_actions)
    }

    /// Title and scrollback stop before the action notch's return curve.
    pub(crate) fn header_content(&self, metrics: CellMetrics) -> SceneRect {
        let right = self.actions.map_or(self.rect.right(), |actions| {
            actions[0].left - metrics.padding - title_tab_return(title_tab_rise(metrics))
        });
        SceneRect {
            width: (right - self.rect.left).max(0.0),
            ..self.rect
        }
    }

    /// Painted bounds before viewport clipping; input continues to use `rect`.
    pub(crate) fn frame(&self, terminal: SceneRect) -> SceneRect {
        let top = title_rule_y(self.rect.top, self.rect.height);
        SceneRect {
            top,
            height: if self.selected {
                (terminal.bottom() - top).max(0.0)
            } else {
                // The base curve size is independent of the adjacent card's join.
                self.rect.height
            },
            ..self.rect
        }
    }

    pub(crate) fn label(&self) -> &str {
        &self.label
    }
}

fn clean_label(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// The last component of a tab's launch directory, or `/`.
fn directory_leaf(directory: &[u8]) -> String {
    let path = Path::new(OsStr::from_bytes(directory));
    if path == Path::new("/") {
        "/".into()
    } else {
        clean_label(
            &path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy(),
        )
    }
}

fn stopped_label(reason: eon_workspace_protocol::v53::StoppedReason) -> &'static str {
    use eon_workspace_protocol::v53::StoppedReason;
    match reason {
        StoppedReason::Ended => "Stopped: ended",
        StoppedReason::StartUnconfirmed => "Stopped: start unconfirmed",
    }
}

fn tab_labels(index: usize, tab_count: usize, directory: &[u8]) -> (String, String) {
    let position = index + 1;
    let full_path = clean_label(&OsStr::from_bytes(directory).to_string_lossy());
    (
        format!("{position}  {}", directory_leaf(directory)),
        format!("Tab {position} of {tab_count}  {full_path}"),
    )
}

/// One action in the native Eon workspace header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceHeaderControl {
    WindowMenu,
    NewTab,
    Shortcuts,
    CloseTab,
}

impl WorkspaceHeaderControl {
    /// The tooltip and accessible name, which drop the chord when a configured popup takes
    /// this control's key (VEN-C20). Eon reserves Alt+/.
    fn label(self, entries: &[PopupEntry], input_locked: bool) -> String {
        use eon_workspace_protocol::shortcuts::{Action, Platform, PopupPolicy, shortcut};
        let (label, action) = match self {
            Self::WindowMenu => return "Window menu".into(),
            Self::NewTab => ("New tab", Action::CreateTab),
            Self::Shortcuts => ("Keyboard shortcuts", Action::ToggleViewer),
            Self::CloseTab => ("Close tab", Action::CloseTab),
        };
        let descriptor = shortcut(action);
        let chord = descriptor.trigger.primary_chord(Platform::CURRENT);
        let taken = descriptor.popup_policy() == PopupPolicy::Overridable
            && entries.iter().any(|entry| {
                entry
                    .shortcut
                    .bound()
                    .is_some_and(|key| key.modifiers == chord.modifiers && key.key == chord.key)
            });
        if input_locked || taken {
            label.into()
        } else {
            format!("{label} — {}", chord.display(Platform::CURRENT))
        }
    }

    pub(crate) fn glyph(self) -> &'static str {
        match self {
            Self::WindowMenu => "",
            Self::NewTab => "+",
            Self::Shortcuts => "?",
            Self::CloseTab => "×",
        }
    }
}

/// Geometry for one fixed Eon workspace-header action.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceControl {
    pub(crate) kind: WorkspaceHeaderControl,
    pub(crate) rect: SceneRect,
    /// The horizontal centre of the control's glyph and painted button.
    pub(crate) centre: f32,
    pub(crate) label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppMark {
    Codex,
    ClaudeCode,
    OpenCode,
    Antigravity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppIcon {
    Mark(AppMark),
    Monogram(char),
    Generic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuotaProvider {
    Codex,
    Claude,
    Google,
}

impl QuotaProvider {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Google => "Google",
        }
    }
}

/// One read-only provider fact projected into the Eon Bar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceQuota {
    pub(crate) provider: QuotaProvider,
    item: BarItem,
    /// The chip's one window identity, or none for blocked or unknown observations.
    pub(crate) window: Option<QuotaWindowIdentity>,
    pub(crate) rect: SceneRect,
    pub(crate) logo: SceneRect,
    pub(crate) label: String,
    /// The displayed remaining share; exhausted fresh windows keep a warning outline.
    pub(crate) remaining_percent: Option<u8>,
    /// The fresh window's linear pace. None means that there is nothing to judge.
    pub(crate) pace: Option<QuotaPace>,
    pub(crate) accessible_label: String,
    /// The hover list: one fact per line, without what the chip shows.
    pub(crate) tooltip: String,
    /// The accessible description: every fact, including what the chip shows.
    pub(crate) description: String,
    resets_at: Option<jiff::Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QuotaWindowIdentity {
    Codex {
        duration: u32,
        /// Zero-based occurrence among equal durations in EONW order, before hiding.
        occurrence: u8,
    },
    Claude(u32),
    /// Zero-based position among Claude's scoped windows in EONW order, before hiding.
    ClaudeScoped(u8),
    /// EONW index before presentation filtering; source removal/reordering can change it.
    Google(u8),
}

pub(crate) const INPUT_LOCK_LABEL: &str = "LOCKED";

/// One read-only informational label in the workspace header.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceLabel {
    pub(crate) rect: SceneRect,
    pub(crate) label: String,
    /// The hover list: one fact per line, without what the label shows.
    pub(crate) tooltip: String,
    /// The accessible value: every fact, including what the label shows.
    pub(crate) description: String,
    /// The machine load a CPU, RAM or disk label shows; other labels stay normal.
    pub(crate) load: Load,
}

/// The Eon Bar's leading workspace label (VEN-C21).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceNameLabel {
    pub(crate) rect: SceneRect,
    pub(crate) label: String,
    pub(crate) accessible_label: String,
    /// The enabled `sessions` popup entry's label and any available chord, shown on hover.
    pub(crate) tooltip: Option<String>,
    /// The needs-input badge while another workspace needs input.
    pub(crate) badge: Option<TabBadge>,
}

/// The shown workspace's name, or its `sN` when unnamed, with its 1-based position in window
/// order and the window's workspace count.
#[must_use]
pub fn shown_workspace(snapshot: &Snapshot) -> Option<(&str, usize, usize)> {
    let position = snapshot
        .workspaces
        .iter()
        .position(|workspace| workspace.id == snapshot.workspace)?;
    let workspace = &snapshot.workspaces[position];
    Some((
        workspace.name.as_deref().unwrap_or(&workspace.id),
        position + 1,
        snapshot.workspaces.len(),
    ))
}

/// What the Eon Bar's workspace label shows: the shown workspace, while the window holds two or
/// more workspaces or its one workspace has a name (VEN-C21).
pub(crate) fn bar_workspace(snapshot: &Snapshot) -> Option<(&str, usize, usize)> {
    shown_workspace(snapshot).filter(|&(_, _, count)| {
        count >= 2
            || snapshot
                .workspaces
                .iter()
                .any(|workspace| workspace.name.is_some())
    })
}

/// Whether a workspace other than the shown one needs input (EON-C33), which the bar label's
/// badge shows.
pub(crate) fn hidden_needs_input(snapshot: &Snapshot) -> bool {
    snapshot.workspaces.iter().any(|workspace| {
        workspace.id != snapshot.workspace
            && workspace.attention == Some(AttentionState::NeedsInput)
    })
}

/// What one header text measurement is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeaderText<'a> {
    /// The label of the tab with this ID, fitted to a tab.
    Tab(&'a str),
    /// An exact Eon Bar fact.
    Fact,
    /// The widest percentage through 100%, cached for the renderer typography and scale.
    Reading,
    /// Text fitted to at most this many pixels, shortened only after its first this many bytes.
    After(usize, f32),
}

/// One item Eon may place in the Eon Bar between the drag region and Shortcuts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarItem {
    CodexQuota5h,
    CodexQuota7d,
    ClaudeQuota5h,
    ClaudeQuota7d,
    ClaudeQuotaScoped,
    GoogleQuota {
        scope: String,
        duration_minutes: u32,
    },
    Cpu,
    Ram,
    Disk,
    Gpu,
    Clock,
    Version,
}

impl BarItem {
    fn selects(&self, scope: Option<&str>, minutes: u32) -> bool {
        match self {
            Self::CodexQuota5h | Self::ClaudeQuota5h => scope.is_none() && minutes == 300,
            Self::CodexQuota7d | Self::ClaudeQuota7d => scope.is_none() && minutes == 10080,
            Self::ClaudeQuotaScoped => scope.is_some(),
            Self::GoogleQuota {
                scope: selected,
                duration_minutes,
            } => scope == Some(selected.as_str()) && minutes == *duration_minutes,
            _ => false,
        }
    }

    /// Every item, in the order Venus shows them when Eon names none.
    pub const DEFAULT: [Self; 10] = [
        Self::CodexQuota5h,
        Self::CodexQuota7d,
        Self::ClaudeQuota5h,
        Self::ClaudeQuota7d,
        Self::ClaudeQuotaScoped,
        Self::Cpu,
        Self::Ram,
        Self::Disk,
        Self::Clock,
        Self::Version,
    ];
}

/// The supervising product's explicit build stage, independent of its version string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReleaseStage {
    Alpha,
    Beta,
    #[default]
    Stable,
}

impl ReleaseStage {
    pub fn version_label(self, version: &str) -> String {
        let symbol = match self {
            Self::Alpha => "α",
            Self::Beta => "β",
            Self::Stable => "",
        };
        format!("EON {symbol}{version}")
    }

    pub fn version_name(self, version: &str) -> String {
        let stage = match self {
            Self::Alpha => " alpha",
            Self::Beta => " beta",
            Self::Stable => "",
        };
        format!("Eon{stage} {version}")
    }
}

/// The Eon Bar items in order, and the values Venus has for them.
#[derive(Clone, Copy)]
pub struct EonBar<'a> {
    pub items: &'a [BarItem],
    pub version: Option<&'a str>,
    pub release_stage: ReleaseStage,
    /// Whether Eon supplied a readable icon to lead the bar.
    pub icon: bool,
    pub cpu: Option<&'a CpuUse>,
    pub ram: Option<&'a RamUse>,
    pub disk: Option<&'a DiskUse>,
    pub gpu: Option<&'a GpuUse>,
    pub clock: Option<&'a LocalClock>,
    /// The local wall-clock time the scene is built at, which places quota resets in local
    /// time; none when the local time zone is unknown.
    pub now: Option<&'a jiff::Zoned>,
    /// Per-window quota reset history used to drop carried usage after mid-window reset moves.
    pub quota_pace: Option<&'a QuotaPaceHistory>,
    /// Hover text for the read-only session label when the `sessions` popup is enabled.
    pub workspace_picker: Option<&'a str>,
}

impl Default for EonBar<'_> {
    fn default() -> Self {
        Self {
            items: &BarItem::DEFAULT,
            version: None,
            release_stage: ReleaseStage::Stable,
            icon: false,
            cpu: None,
            ram: None,
            disk: None,
            gpu: None,
            clock: None,
            now: None,
            quota_pace: None,
            workspace_picker: None,
        }
    }
}

/// One local wall-clock minute shown at the bottom bar's left end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalClock {
    label: String,
    tooltip: String,
    description: String,
}

impl LocalClock {
    #[must_use]
    pub fn new(now: &jiff::Zoned) -> Self {
        let label = format!("{:02}:{:02}", now.hour(), now.minute());
        let offset = now.offset().seconds();
        let sign = if offset < 0 { '\u{2212}' } else { '+' };
        let minutes = offset.unsigned_abs() / 60;
        let date = now.strftime("%A %-d %B %Y");
        let offset = format!("UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60);
        Self {
            tooltip: format!("{date}\n{offset}"),
            description: format!("Local time {label}, {date}, {offset}"),
            label,
        }
    }
}

/// Native workspace target at one physical point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceHit<'a> {
    Tab(&'a str),
    WorkspaceLabel,
    Quota(usize),
    Version,
    Cpu,
    Ram,
    Disk,
    Gpu,
    Clock,
    Control(WorkspaceHeaderControl),
    Drag,
    /// A shortcut hints keycap, by its group's index.
    HintGroup(usize),
    /// An agent sidebar row, named by its target.
    SidebarRow(&'a str),
    Pane(&'a str),
    PaneAction(&'a str, PaneHeaderAction),
    /// A popup, Agents or Stack heading's button.
    HeadingAction(HeadingAction),
    /// Another column's terminal area, named by that column's expanded pane.
    ColumnTerminal(&'a str),
    Terminal,
}

/// Native focus region inside the one-window workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceFocus {
    #[default]
    Terminal,
    Tabs,
    Header(WorkspaceHeaderControl),
    Panes,
    PaneAction(PaneHeaderAction),
    /// The agent sidebar's rows; the application keeps which one.
    Sidebar,
    HeadingAction(HeadingAction),
}

/// One native dialog row; window-menu rows carry a semantic action.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutRow {
    pub shortcut: String,
    pub action: String,
    pub rect: SceneRect,
    pub menu_action: Option<WindowMenuAction>,
    pub focused: bool,
    /// The width of the label column this row sits in; its description starts after it.
    pub(crate) label_width: f32,
}

/// A window-menu target keeps its identity across summary refreshes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WindowMenuAction {
    Detach,
    Quit,
    Updates,
    QuitOther { id: String, generation: String },
}

impl WindowMenuAction {
    #[must_use]
    pub fn peer(window: &eon_workspace_protocol::v53::WindowEntry) -> Self {
        Self::QuitOther {
            id: window.id(),
            generation: window.generation.clone(),
        }
    }
}

fn window_display_id(window: &eon_workspace_protocol::v53::WindowEntry) -> String {
    window.window.clone().unwrap_or_else(|| {
        format!(
            "w-{}",
            window.generation.get(..11).unwrap_or(&window.generation)
        )
    })
}

#[must_use]
pub fn window_summary(window: &eon_workspace_protocol::v53::WindowEntry) -> String {
    use eon_workspace_protocol::v53::WindowState;
    let id = window_display_id(window);
    let name = window.name.as_deref().unwrap_or(&id);
    let count = window.live_terminals.map_or_else(
        || "terminal count unknown".into(),
        |n| format!("{n} terminal{}", if n == 1 { "" } else { "s" }),
    );
    let state = match window.state {
        WindowState::Live => "",
        WindowState::Incompatible => " · another Eon build",
        WindowState::Unreachable => " · not answering",
    };
    format!("{name} ({id}) · {count}{state}")
}

/// One binding-derived footer hint, before native width fitting.
#[derive(Clone, Debug)]
pub struct ShortcutHint {
    /// The short modifier legend, such as `AS`; empty for a key without modifiers.
    pub modifiers: String,
    /// The same modifiers by their full names, such as `Alt+Shift`.
    pub modifier_names: String,
    pub key: String,
    pub label: String,
    /// What the keys do in a word or two, as the keycap's popup lists them.
    pub short: String,
    /// What the keys do, as full help says it.
    pub description: String,
    pub section: HintSection,
    pub accessible_label: String,
    pub priority: u8,
}

/// The section of a keycap's popup that lists a hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintSection {
    Actions,
    Popups,
}

impl HintSection {
    pub const ALL: [Self; 2] = [Self::Actions, Self::Popups];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Actions => "Actions",
            Self::Popups => "Popups",
        }
    }
}

/// One hint as a keycap's popup lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HintRow {
    pub key: String,
    pub short: String,
    pub description: String,
    pub section: HintSection,
}

/// One modifier group collapsed into a keycap; hovering it lists the group's hints.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShortcutHintGroup {
    /// The full modifier names, which the popup title and accessible name use.
    pub name: String,
    /// What the keycap shows: the full names, or the short legend in a narrow window.
    pub legend: String,
    pub rect: SceneRect,
    /// The keycap widened to the footer band and half a gap on each side.
    pub hover: SceneRect,
    /// Each hint, in bar order.
    pub rows: Vec<HintRow>,
    /// Each section's title, then each of its hints' chords and full-help text.
    pub accessible_label: String,
}

/// A hint without modifiers, shown expanded after the keycaps.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShortcutHintPiece {
    pub key: String,
    pub label: String,
    pub accessible_label: String,
    pub rect: SceneRect,
    pub label_offset: f32,
}

/// The bottom bar: the local clock at its left end, one centred cluster of modifier keycaps
/// and expanded hints, then the version label at its right end.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutHintsScene {
    pub rect: SceneRect,
    pub complete: bool,
    /// The local clock's text rect, while it shows.
    pub(crate) clock: Option<SceneRect>,
    pub(crate) groups: Vec<ShortcutHintGroup>,
    pub(crate) pieces: Vec<ShortcutHintPiece>,
    /// The version label's text rect, while it shows.
    pub(crate) version: Option<SceneRect>,
}

impl ShortcutHintsScene {
    #[must_use]
    pub fn height(metrics: CellMetrics) -> f32 {
        (metrics.height * 1.5).round().max(metrics.padding)
    }

    #[must_use]
    fn reserved_height(metrics: CellMetrics) -> f32 {
        Self::height(metrics) + stack_inset(metrics) + pane_inset(metrics) / 2.0
    }

    /// Lay the hints out in a window `size` wide, after the clock `clock` pixels wide and
    /// before the version label `version` pixels wide, each when it is requested. Narrow
    /// windows give way in this order: the cluster leaves the centre to clear the clock and
    /// the version, the version hides, the clock hides, expanded hints drop whole by
    /// priority, and the keycaps switch to their short legends. Keycaps never drop.
    #[must_use]
    pub fn new(
        hints: Vec<ShortcutHint>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        version: Option<f32>,
        clock: Option<f32>,
        mut measure: impl FnMut(&str) -> f32,
    ) -> Self {
        let chrome = pane_chrome_rect(
            SceneRect {
                width: size.width as f32,
                height: (size.height as f32 - stack_inset(metrics)).max(0.0),
                ..SceneRect::default()
            },
            metrics,
        );
        let bottom = chrome.bottom().min(size.height as f32);
        let height = Self::height(metrics).min((bottom - pill_row(metrics)).max(0.0));
        let rect = SceneRect {
            top: bottom - height,
            height,
            ..chrome
        };
        // The frame reaches the window's bottom edge, keeping the reserved height; hints center in it.
        let frame = SceneRect {
            height: (size.height as f32 - rect.top).max(0.0),
            ..rect
        };
        let row = SceneRect {
            top: frame.top + (frame.height - metrics.height).max(0.0) / 2.0,
            height: metrics.height.min(height),
            ..SceneRect::default()
        };
        let padding = metrics.padding;
        let mut groups: Vec<ShortcutHintGroup> = Vec::new();
        let mut shorts = Vec::new();
        let mut pieces = Vec::new();
        for hint in hints {
            if hint.modifiers.is_empty() {
                pieces.push(hint);
                continue;
            }
            let index = groups
                .iter()
                .position(|group| group.name == hint.modifier_names)
                .unwrap_or_else(|| {
                    shorts.push(hint.modifiers.clone());
                    groups.push(ShortcutHintGroup {
                        name: hint.modifier_names.clone(),
                        legend: String::new(),
                        rect: row,
                        hover: SceneRect::default(),
                        rows: Vec::new(),
                        accessible_label: String::new(),
                    });
                    groups.len() - 1
                });
            let group = &mut groups[index];
            if group.rows.last().map(|row| row.section) != Some(hint.section) {
                if !group.accessible_label.is_empty() {
                    group.accessible_label.push_str("; ");
                }
                group.accessible_label.push_str(hint.section.title());
                group.accessible_label.push_str(": ");
            } else {
                group.accessible_label.push_str("; ");
            }
            group.accessible_label.push_str(&hint.accessible_label);
            group.rows.push(HintRow {
                key: hint.key,
                short: hint.short,
                description: hint.description,
                section: hint.section,
            });
        }
        let total = groups.iter().map(|group| group.rows.len()).sum::<usize>() + pieces.len();
        let count = pieces.len();
        let mut widths = std::collections::HashMap::new();
        let mut width = |text: &str| {
            *widths
                .entry(text.to_owned())
                .or_insert_with(|| measure(text))
        };
        let full = groups
            .iter()
            .map(|group| width(&group.name) + padding)
            .collect::<Vec<_>>();
        let short = shorts
            .iter()
            .map(|legend| width(legend) + padding)
            .collect::<Vec<_>>();
        let space = width(" ");
        let mut pieces = pieces
            .into_iter()
            .map(|hint| {
                let label_offset = width(&hint.key) + space;
                let piece = ShortcutHintPiece {
                    rect: SceneRect {
                        width: label_offset + width(&hint.label),
                        ..row
                    },
                    key: hint.key,
                    label: hint.label,
                    accessible_label: hint.accessible_label,
                    label_offset,
                };
                (hint.priority, piece)
            })
            .collect::<Vec<_>>();
        // One padding separates the cluster's items, and keeps the version clear of it.
        let cluster = |keycaps: &[f32], pieces: &[(u8, ShortcutHintPiece)]| {
            let widths = keycaps
                .iter()
                .copied()
                .chain(pieces.iter().map(|(_, piece)| piece.rect.width));
            widths.clone().sum::<f32>() + padding * widths.count().saturating_sub(1) as f32
        };
        let centre = size.width as f32 / 2.0;
        let start = rect.left + padding;
        let end = rect.right() - padding;
        let version = version.filter(|width| width.is_finite() && *width > 0.0);
        let clock = clock.filter(|width| width.is_finite() && *width > 0.0);
        let fits = height >= metrics.height;
        let mut version_shown = fits && version.is_some();
        let mut clock_shown = fits && clock.is_some();
        let mut legends = false;
        let mut left = start;
        if fits {
            // The cluster centres between the clock and the version, one padding clear of each.
            left = loop {
                let low = start
                    + clock
                        .filter(|_| clock_shown)
                        .map_or(0.0, |clock| clock + padding);
                let high = end
                    - version
                        .filter(|_| version_shown)
                        .map_or(0.0, |version| version + padding);
                let width = cluster(if legends { &short } else { &full }, &pieces);
                if width <= high - low {
                    break (centre - width / 2.0).clamp(low, high - width);
                }
                if version_shown {
                    version_shown = false;
                } else if clock_shown {
                    clock_shown = false;
                } else if let Some(index) =
                    (0..pieces.len()).max_by_key(|&index| (pieces[index].0, index))
                {
                    pieces.remove(index);
                } else if !legends {
                    legends = true;
                } else {
                    break (centre - width / 2.0).max(start);
                }
            };
        } else {
            groups.clear();
            pieces.clear();
        }
        for ((group, width), legend) in groups
            .iter_mut()
            .zip(if legends { &short } else { &full })
            .zip(shorts)
        {
            group.legend = if legends { legend } else { group.name.clone() };
            group.rect.left = left;
            group.rect.width = *width;
            group.hover = SceneRect {
                left: left - hint_hover_reach(metrics),
                top: frame.top,
                width: width + padding,
                height: frame.height,
            };
            left += width + padding;
        }
        let pieces = pieces
            .into_iter()
            .map(|(_, mut piece)| {
                piece.rect.left = left;
                left += piece.rect.width + padding;
                piece
            })
            .collect::<Vec<_>>();
        Self {
            rect: frame,
            complete: total > 0
                && fits
                && pieces.len() == count
                && !legends
                && version_shown == version.is_some()
                && clock_shown == clock.is_some(),
            clock: clock.filter(|_| clock_shown).map(|width| SceneRect {
                left: start,
                width,
                ..row
            }),
            groups,
            pieces,
            version: version.filter(|_| version_shown).map(|width| SceneRect {
                left: end - width,
                width,
                ..row
            }),
        }
    }
}

impl ShortcutRow {
    #[must_use]
    pub fn new(shortcut: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            shortcut: shortcut.into(),
            action: action.into(),
            rect: SceneRect::default(),
            menu_action: None,
            focused: false,
            label_width: 0.0,
        }
    }
}

/// Related shortcuts presented under one native heading.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutGroup {
    pub title: String,
    pub rows: Vec<ShortcutRow>,
    pub heading: SceneRect,
}

impl ShortcutGroup {
    #[must_use]
    pub fn new(title: impl Into<String>, rows: Vec<ShortcutRow>) -> Self {
        Self {
            title: title.into(),
            rows,
            heading: SceneRect::default(),
        }
    }
}

/// The inbox's four views of Runtime's queue; order and classes stay Runtime-owned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttentionFilter {
    #[default]
    All,
    NeedsInput,
    Error,
    Finished,
}

impl AttentionFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::NeedsInput, Self::Error, Self::Finished];

    #[must_use]
    pub fn matches(self, state: AttentionState) -> bool {
        match self {
            Self::All => true,
            Self::NeedsInput => state == AttentionState::NeedsInput,
            Self::Error => state == AttentionState::Error,
            Self::Finished => state == AttentionState::Finished,
        }
    }

    #[must_use]
    pub fn step(self, backwards: bool) -> Self {
        let index = Self::ALL.iter().position(|filter| *filter == self).unwrap();
        Self::ALL[(index + if backwards { 3 } else { 1 }) % 4]
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::NeedsInput => "Needs input",
            Self::Error => "Error",
            Self::Finished => "Finished",
        }
    }

    fn empty(self) -> &'static str {
        match self {
            Self::All => "No agent needs attention",
            Self::NeedsInput => "No agent in needs input",
            Self::Error => "No agent in error",
            Self::Finished => "No agent in finished",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttentionFilterChip {
    pub filter: AttentionFilter,
    pub count: usize,
    pub selected: bool,
    pub rect: SceneRect,
}

#[must_use]
pub fn attention_inbox_hints() -> Vec<ShortcutHint> {
    [
        ("←→", "filter"),
        ("↑↓", "agents"),
        ("Enter", "jump"),
        ("Esc", "close"),
    ]
    .into_iter()
    .map(|(key, label)| ShortcutHint {
        modifiers: String::new(),
        modifier_names: String::new(),
        key: key.into(),
        label: label.into(),
        short: label.into(),
        description: label.into(),
        section: crate::HintSection::Actions,
        accessible_label: format!("{key} {label}"),
        priority: 0,
    })
    .collect()
}

/// How the Shortcuts viewer closes, its whole footer while every row shows.
fn shortcuts_close(locked: bool) -> String {
    if locked {
        return "Esc to close".into();
    }
    use eon_workspace_protocol::shortcuts::{Action, Platform, shortcut};
    format!(
        "Esc or {} to close",
        shortcut(Action::ToggleViewer)
            .trigger
            .display_label_for(Platform::CURRENT)
    )
}

pub(crate) fn shortcuts_description(locked: bool) -> String {
    if locked {
        "Input locked. Shortcuts resume after unlock. Use arrows or Page Up and Page Down to scroll. Press Escape to close.".into()
    } else {
        use eon_workspace_protocol::shortcuts::{Action, Platform, shortcut};
        let toggle = shortcut(Action::ToggleViewer)
            .trigger
            .display_label_for(Platform::CURRENT);
        format!(
            "Native Eon surface shortcuts. Use arrows or Page Up and Page Down to scroll; press Escape or {toggle} to close."
        )
    }
}

/// What the one native dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Shortcuts {
        locked: bool,
    },
    AttentionInbox,
    WindowMenu,
    QuitOtherWindow {
        name: String,
    },
    /// The final-close prompt: how many terminals the close stops, the detach chord unless a
    /// popup takes it, and the shown workspace's name or `sN` while other workspaces remain.
    CloseLastTab {
        terminals: usize,
        detach: Option<String>,
        workspace: Option<String>,
    },
    /// Closing the last pane may leave a popup running.
    CloseLastPane {
        detach: Option<String>,
        workspace: Option<String>,
    },
    /// The quit prompt (EON-C8): the window's live terminals when known, how many of them are
    /// still running something, and the detach chord unless a popup takes it.
    QuitWindow {
        terminals: Option<u16>,
        running: usize,
        detach: Option<String>,
    },
    /// The Stack close prompt, worded from Runtime's answer alone (EON-C8): the Stack's
    /// one-based number unless its tab has one column, how many terminals the close stops and
    /// how many of them count as running, how far the close reaches, the session a final close
    /// removes, the detach chord of a final close, and whether this answer replaces one that
    /// Enter already consented to.
    CloseStack {
        stack: Option<usize>,
        terminals: usize,
        running: usize,
        end: CloseEnd,
        session: String,
        detach: Option<String>,
        changed: bool,
    },
}

impl DialogKind {
    #[must_use]
    pub(crate) fn title(&self) -> Cow<'static, str> {
        match self {
            Self::Shortcuts { .. } => "Shortcuts".into(),
            Self::AttentionInbox => "Attention inbox".into(),
            Self::WindowMenu => WorkspaceHeaderControl::WindowMenu.label(&[], false).into(),
            Self::QuitOtherWindow { .. } => "Quit this other window?".into(),
            Self::CloseLastTab { .. } => "Close the last tab?".into(),
            Self::CloseLastPane { .. } => "Close the last pane?".into(),
            Self::QuitWindow { .. } => "Quit this window?".into(),
            Self::CloseStack {
                end: CloseEnd::Column,
                stack: Some(stack),
                ..
            } => format!("Close Stack {stack}?").into(),
            Self::CloseStack {
                end: CloseEnd::Column,
                stack: None,
                ..
            } => "Close Stack?".into(),
            Self::CloseStack { .. } => "Close the last tab?".into(),
        }
    }

    #[must_use]
    pub(crate) fn subtitle(&self) -> Cow<'static, str> {
        match self {
            Self::Shortcuts { locked: false } => "Eon surface · physical keys".into(),
            Self::Shortcuts { locked: true } => {
                "Input locked · shortcuts resume after unlock".into()
            }
            Self::AttentionInbox => "Agents needing your attention".into(),
            Self::WindowMenu => "Running Eon windows".into(),
            Self::QuitOtherWindow { name } => name.clone().into(),
            Self::CloseLastTab {
                terminals,
                workspace,
                ..
            } => format!(
                "This {} and stops {terminals} terminal{}.",
                workspace.as_ref().map_or_else(
                    || "quits the window".into(),
                    |workspace| format!("closes session {workspace}")
                ),
                if *terminals == 1 { "" } else { "s" }
            )
            .into(),
            Self::CloseLastPane {
                workspace: Some(workspace),
                ..
            } => format!("This may close session {workspace} if no popup stays open.").into(),
            Self::CloseLastPane { .. } => "This may quit the window if no popup stays open.".into(),
            Self::QuitWindow {
                terminals: None, ..
            } => "This stops every terminal of this window.".into(),
            Self::QuitWindow {
                terminals: Some(terminals),
                running,
                ..
            } => format!(
                "This stops {terminals} terminal{}{}.",
                if *terminals == 1 { "" } else { "s" },
                if *running == 0 {
                    String::new()
                } else {
                    format!("; {running} still running")
                }
            )
            .into(),
            Self::CloseStack {
                terminals: 0,
                end,
                session,
                changed,
                ..
            } => format!(
                "{}{}",
                if *changed { "This Stack changed. " } else { "" },
                match end {
                    CloseEnd::Column => "This removes the stopped Stack.".into(),
                    CloseEnd::Session => format!("This closes session {session}."),
                    CloseEnd::Window => "This quits the window.".into(),
                }
            )
            .into(),
            Self::CloseStack {
                terminals,
                running,
                end,
                session,
                changed,
                ..
            } => format!(
                "{}This {} {terminals} terminal{}{}.",
                if *changed { "This Stack changed. " } else { "" },
                match end {
                    CloseEnd::Column => "stops".into(),
                    CloseEnd::Session => format!("closes session {session} and stops"),
                    CloseEnd::Window => "quits the window and stops".into(),
                },
                if *terminals == 1 { "" } else { "s" },
                if *running == 0 {
                    String::new()
                } else {
                    format!("; {running} still running")
                }
            )
            .into(),
        }
    }

    pub(crate) fn enter_closes(&self) -> bool {
        matches!(
            self,
            Self::CloseLastPane { .. }
                | Self::CloseLastTab {
                    workspace: Some(_),
                    ..
                }
                | Self::CloseStack {
                    end: CloseEnd::Column | CloseEnd::Session,
                    ..
                }
        )
    }

    #[must_use]
    pub(crate) fn footer(&self) -> Vec<String> {
        match self {
            Self::Shortcuts { locked } => {
                vec![format!(
                    "Wheel or ↑↓ to scroll · {}",
                    shortcuts_close(*locked)
                )]
            }
            Self::WindowMenu => {
                vec!["↑↓ or Tab to choose · Enter to activate · Esc to close".into()]
            }
            Self::QuitOtherWindow { .. } => vec!["Enter Quit · Esc Cancel".into()],
            Self::AttentionInbox => vec![
                attention_inbox_hints()
                    .iter()
                    .map(|hint| format!("{} {}", hint.key, hint.label))
                    .collect::<Vec<_>>()
                    .join(" · "),
            ],
            Self::CloseLastTab { detach, .. }
            | Self::CloseLastPane { detach, .. }
            | Self::QuitWindow { detach, .. }
            | Self::CloseStack { detach, .. } => std::iter::once(
                if self.enter_closes() {
                    "Enter Close · Esc Cancel"
                } else {
                    "Enter Quit · Esc Cancel"
                }
                .into(),
            )
            .chain(
                detach
                    .iter()
                    .map(|chord| format!("{chord} keeps it running instead")),
            )
            .collect(),
        }
    }
}

/// Dialog text measured in the rows' typography.
pub trait DialogText {
    /// The width of `text` on one line.
    fn width(&self, text: &str) -> f32;
    /// A sound upper bound on `width(text)` for printable ASCII, when available.
    fn max_ascii_width(&self, _text: &str) -> Option<f32> {
        None
    }
    /// The lines `text` takes wrapped to `width`, as a row draws it.
    fn lines(&self, text: &str, width: f32) -> usize;
}

#[cfg(test)]
thread_local! {
    pub(crate) static EXHAUSTIVE_DIALOG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(crate) static DIALOG_PLACEMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Dialog text estimated from the terminal cell width, for texts the renderer has not measured.
#[derive(Clone, Copy, Debug)]
pub struct CellText(pub CellMetrics);

impl DialogText for CellText {
    fn width(&self, text: &str) -> f32 {
        text.chars().count() as f32 * self.0.width
    }

    fn lines(&self, text: &str, width: f32) -> usize {
        wrapped_lines(text, width, |text| self.width(text))
    }
}

/// Lines `text` takes wrapped to `width` with `measure` giving widths: word by word, a word
/// wider than a line breaking between characters.
pub fn wrapped_lines(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> usize {
    let space = (measure("x x") - measure("xx")).max(0.0);
    let (mut lines, mut used) = (1, 0.0f32);
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let word_width = measure(word);
        if used > 0.0 && used + space + word_width <= width {
            used += space + word_width;
            continue;
        }
        if used > 0.0 {
            lines += 1;
            used = 0.0;
        }
        if word_width <= width {
            used = word_width;
            continue;
        }
        for glyph in word.chars() {
            let glyph = measure(glyph.encode_utf8(&mut [0; 4]));
            if used > 0.0 && used + glyph > width {
                lines += 1;
                used = 0.0;
            }
            used += glyph;
        }
    }
    lines
}

/// Bounded geometry shared by native viewers, the Window menu and close prompts.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogScene {
    pub(crate) kind: DialogKind,
    pub bounds: SceneRect,
    pub(crate) title: SceneRect,
    pub(crate) subtitle: SceneRect,
    pub content: SceneRect,
    pub groups: Vec<ShortcutGroup>,
    pub filters: Vec<AttentionFilterChip>,
    pub attention_rows: Vec<SidebarRow>,
    pub(crate) empty: Option<&'static str>,
    pub scroll: f32,
    pub max_scroll: f32,
    /// The space between a row's label column and its description.
    pub(crate) label_gap: f32,
    /// Whether column labels were shrunk below their measured width to fit.
    pub(crate) labels_squeezed: bool,
    /// A heading repeated where its group continues at the top of another column.
    pub(crate) continued: Vec<(usize, SceneRect)>,
}

pub(crate) struct DialogAccessibility<'a> {
    pub alert: bool,
    pub label: Cow<'a, str>,
    pub description: String,
}

impl DialogScene {
    pub(crate) fn accessibility(&self) -> DialogAccessibility<'_> {
        use DialogKind::*;
        let (alert, detach, enter) = match &self.kind {
            Shortcuts { locked } => {
                return DialogAccessibility {
                    alert: false,
                    label: "Eon shortcuts".into(),
                    description: shortcuts_description(*locked),
                };
            }
            AttentionInbox | WindowMenu => (false, None, ""),
            QuitOtherWindow { .. } => (true, None, "quit"),
            CloseLastTab { detach, .. }
            | CloseLastPane { detach, .. }
            | QuitWindow { detach, .. }
            | CloseStack { detach, .. } => (
                true,
                detach.as_deref(),
                if self.kind.enter_closes() {
                    "close it"
                } else {
                    "quit"
                },
            ),
        };
        let subtitle = self.kind.subtitle();
        let description = match (alert, detach) {
            (false, _) => self.footer().join(" · "),
            (true, Some(chord)) => format!(
                "{subtitle} Press Enter to {enter}, Escape to cancel, or {chord} to keep it running instead."
            ),
            (true, None) => format!("{subtitle} Press Enter to {enter} or Escape to cancel."),
        };
        DialogAccessibility {
            alert,
            label: self.kind.title(),
            description,
        }
    }

    pub(crate) fn row_accessible_value(&self, row: &ShortcutRow) -> String {
        let sep = match self.kind {
            DialogKind::Shortcuts { .. } | DialogKind::AttentionInbox | DialogKind::WindowMenu => {
                " — "
            }
            _ => " ",
        };
        format!("{}{sep}{}", row.shortcut, row.action)
    }

    pub(crate) fn set_menu_focus(&mut self, action: &WindowMenuAction) {
        for row in self.groups.iter_mut().flat_map(|group| &mut group.rows) {
            row.focused = row.menu_action.as_ref() == Some(action);
        }
    }

    #[must_use]
    pub fn quit_other_window(
        window: &eon_workspace_protocol::v53::WindowEntry,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let id = window_display_id(window);
        let count = window
            .live_terminals
            .map_or_else(|| "unknown".into(), |count| count.to_string());
        let groups = vec![ShortcutGroup::new(
            "",
            vec![
                ShortcutRow::new("ID", id.as_str()),
                ShortcutRow::new("Terminals", count),
            ],
        )];
        Self::new(
            DialogKind::QuitOtherWindow {
                name: window.name.clone().unwrap_or(id),
            },
            groups,
            size,
            metrics,
            scroll,
            measure,
        )
    }
    #[must_use]
    pub fn window_menu(
        running: &eon_workspace_protocol::v53::RunningWindows,
        entries: &[PopupEntry],
        highlighted: Option<&WindowMenuAction>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let row = |label: &str, description: String, action: WindowMenuAction| {
            let mut row = ShortcutRow::new(label, description);
            row.focused = highlighted == Some(&action);
            row.menu_action = Some(action);
            row
        };
        let mut groups = vec![ShortcutGroup::new(
            format!("This window · {}", window_summary(&running.this)),
            vec![
                row(
                    "Detach",
                    "Keep terminals running".into(),
                    WindowMenuAction::Detach,
                ),
                row("Quit", "Close this window".into(), WindowMenuAction::Quit),
            ],
        )];
        if let Some(commands) = entries.iter().find(|entry| entry.id == "commands") {
            groups[0].rows.push(row(
                "Updates",
                format!("Search update in {}", commands.label),
                WindowMenuAction::Updates,
            ));
        }
        let mut others = match &running.others {
            None => vec![ShortcutRow::new("", "Loading other windows…")],
            Some(windows) if windows.is_empty() => vec![ShortcutRow::new("", "No other windows")],
            Some(windows) => windows
                .iter()
                .map(|window| {
                    row(
                        "Quit",
                        window_summary(window),
                        WindowMenuAction::peer(window),
                    )
                })
                .collect(),
        };
        if running.omitted > 0 {
            others.push(ShortcutRow::new(
                "…",
                format!("{} more windows · eon window ls", running.omitted),
            ));
        }
        groups.push(ShortcutGroup::new("Other windows", others));
        Self::new(
            DialogKind::WindowMenu,
            groups,
            size,
            metrics,
            scroll,
            measure,
        )
    }

    /// What this dialog shows.
    #[must_use]
    pub fn kind(&self) -> &DialogKind {
        &self.kind
    }

    /// The footer's hint lines; Shortcuts mention scrolling only while their rows overflow.
    #[must_use]
    pub(crate) fn footer(&self) -> Vec<String> {
        if let DialogKind::Shortcuts { locked } = self.kind
            && self.max_scroll == 0.0
        {
            vec![shortcuts_close(locked)]
        } else {
            self.kind.footer()
        }
    }

    pub fn menu_rows(&self) -> impl Iterator<Item = &ShortcutRow> {
        self.groups
            .iter()
            .flat_map(|group| &group.rows)
            .filter(|row| row.menu_action.is_some())
    }

    #[must_use]
    pub fn menu_target_at(&self, x: f32, y: f32) -> Option<&WindowMenuAction> {
        self.menu_rows()
            .find(|row| {
                row.rect
                    .intersection(self.content)
                    .is_some_and(|rect| rect.contains(x, y))
            })?
            .menu_action
            .as_ref()
    }

    #[must_use]
    pub fn menu_action_scroll(&self, action: &WindowMenuAction) -> f32 {
        let Some(row) = self
            .menu_rows()
            .find(|row| row.menu_action.as_ref() == Some(action))
        else {
            return self.scroll;
        };
        let delta = if row.rect.top < self.content.top {
            row.rect.top - self.content.top
        } else {
            (row.rect.bottom() - self.content.bottom()).max(0.0)
        };
        (self.scroll + delta).clamp(0.0, self.max_scroll)
    }

    /// Lays out a list dialog sized to its content and kept between the Eon Bar and the hints
    /// bar while the window allows: each column's labels measured, dense rows whose
    /// descriptions wrap in place, and for Shortcuts the fewest balanced columns, up to three,
    /// that show every row without scrolling. The attention inbox keeps that whole height for
    /// its own rows. A group without a title has no heading. `measure` gives a text's width and
    /// wrapped lines in the rows' typography.
    #[must_use]
    pub fn new(
        kind: DialogKind,
        mut groups: Vec<ShortcutGroup>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let width = size.width as f32;
        let height = size.height as f32;
        let line = metrics.height;
        let edge = (header_heights(metrics).0 + card_gap(metrics)).min(height / 12.0);
        let side = metrics.padding.min(width / 12.0);
        let available = (height - edge * 2.0).max(0.0);
        let footer_height = line * (kind.footer().len() as f32 + 0.75);
        let padding = dialog_padding(metrics, width - side * 2.0);
        let chrome_height = padding + line * 3.0 + footer_height;
        let heading_height = line * 1.4;
        let shortcuts = matches!(kind, DialogKind::Shortcuts { .. });
        // The shortcuts grid uses the same compact line advance as its renderer.
        let (row_height, wrapped_line) = if shortcuts {
            (chrome_title_metrics(metrics).text_height.ceil(), line)
        } else {
            ((line * 1.3).round(), line * WRAPPED_LINE_ROWS)
        };
        let group_gap = line * 0.5;
        let label_gap = metrics.padding * 1.5;
        let column_gap = metrics.padding * 2.5;
        // Headings, the subtitle and the footer use the smaller popup-label face.
        let label_ratio = popup_label_font_size(metrics) / chrome_title_metrics(metrics).font_size;
        let heading_for = |group: &ShortcutGroup| {
            if group.title.is_empty() {
                0.0
            } else {
                heading_height
            }
        };
        let usable = (width - side * 2.0 - padding * 2.0).max(0.0);
        let fixed = |labels: &[f32]| {
            labels.iter().sum::<f32>()
                + label_gap * labels.len() as f32
                + column_gap * (labels.len() as f32 - 1.0)
        };
        #[cfg(test)]
        let prune = !EXHAUSTIVE_DIALOG.get();
        #[cfg(not(test))]
        let prune = true;
        let rows_flat: Vec<&ShortcutRow> = groups.iter().flat_map(|g| &g.rows).collect();
        let bound = |s: &str| measure.max_ascii_width(s).map(|w| w.ceil() + 1.0);
        let measure_w = |s: &str| measure.width(s).ceil() + 1.0;
        let mut label_widths = vec![0.0f32; rows_flat.len()];
        let (mut widest_label, mut natural) = (0.0f32, 0.0f32);
        let (seed_label, seed_action, one_col) = if prune && !rows_flat.is_empty() {
            let sl = rows_flat
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.shortcut.is_empty())
                .map(|(i, r)| (i, bound(&r.shortcut).unwrap_or(0.0), r.shortcut.len()))
                .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)))
                .map(|(i, _, _)| i);
            let sa = rows_flat
                .iter()
                .enumerate()
                .max_by_key(|(_, r)| r.action.len())
                .map(|(i, _)| i);
            if let Some(i) = sl {
                widest_label = measure_w(&rows_flat[i].shortcut);
                label_widths[i] = widest_label;
            }
            natural = sa.map_or(0.0, |i| measure_w(&rows_flat[i].action));
            let min_fixed_2 = widest_label + label_gap * 2.0 + column_gap;
            (
                sl,
                sa,
                !shortcuts || (usable - min_fixed_2) / 2.0 < natural.min(metrics.font_size * 11.0),
            )
        } else {
            (None, None, false)
        };
        for (i, row) in rows_flat.iter().enumerate() {
            if Some(i) == seed_label
                || row.shortcut.is_empty()
                || (one_col && bound(&row.shortcut).is_some_and(|ub| ub <= widest_label))
            {
                continue;
            }
            let w = measure_w(&row.shortcut);
            label_widths[i] = w;
            widest_label = widest_label.max(w);
        }
        let natural_cap = (usable - fixed(&[widest_label])).max(metrics.font_size * 11.0);
        for (i, row) in rows_flat.iter().enumerate() {
            if one_col && natural >= natural_cap {
                break;
            }
            if Some(i) == seed_action
                || (one_col && bound(&row.action).is_some_and(|ub| ub <= natural))
            {
                continue;
            }
            natural = natural.max(measure_w(&row.action));
        }
        drop(rows_flat);
        let mut extents = std::collections::HashMap::new();
        let mut row_extent = |flat: usize, row: &ShortcutRow, width: f32| {
            *extents.entry((flat, width.to_bits())).or_insert_with(|| {
                let lines = measure.lines(&row.action, width).max(1) as f32;
                row_height + ((lines - 1.0) * wrapped_line).ceil()
            })
        };
        // Places rows into one column per entry of `descs`, each column's descriptions as wide
        // as its entry, starting a column once the current one passes an even share of the
        // total, or where `assigned` puts each row: (group, row, column, top, extent) per row,
        // (group, column, top) per heading, each column's label width, and the tallest column.
        type Placement = (
            Vec<(usize, usize, usize, f32, f32)>,
            Vec<(usize, usize, f32)>,
            Vec<f32>,
            f32,
        );
        let mut place = |descs: &[f32], assigned: Option<&[usize]>| -> Placement {
            #[cfg(test)]
            DIALOG_PLACEMENTS.set(DIALOG_PLACEMENTS.get() + 1);
            let columns = descs.len();
            let mut share = 0.0;
            if assigned.is_none() && columns > 1 {
                let mut flat = 0;
                for group in &groups {
                    let mut rows_sum = 0.0;
                    for row in &group.rows {
                        rows_sum += row_extent(flat, row, descs[0]);
                        flat += 1;
                    }
                    share += heading_for(group) + rows_sum + group_gap;
                }
                share /= columns as f32;
            }
            let (mut rows, mut headings) = (Vec::new(), Vec::new());
            let mut labels = vec![0.0f32; columns];
            let (mut column, mut top, mut tallest) = (0, 0.0f32, 0.0f32);
            for (group_index, group) in groups.iter().enumerate() {
                headings.push((group_index, column, top));
                top += heading_for(group);
                for (row_index, row) in group.rows.iter().enumerate() {
                    let flat = rows.len();
                    let next = match assigned {
                        Some(assigned) => assigned[flat] != column,
                        None => {
                            column + 1 < columns
                                && top + row_extent(flat, row, descs[column])
                                    > share + row_height * 0.6
                        }
                    };
                    if next {
                        // A section moving whole leaves the column where its previous one
                        // ended, which the tallest column already counts.
                        if row_index == 0 {
                            headings.pop();
                        } else {
                            tallest = tallest.max(top);
                        }
                        column += 1;
                        top = 0.0;
                        headings.push((group_index, column, top));
                        top += heading_for(group);
                    }
                    let extent = row_extent(flat, row, descs[column]);
                    labels[column] = labels[column].max(label_widths[flat]);
                    rows.push((group_index, row_index, column, top, extent));
                    top += extent;
                }
                top += group_gap;
                tallest = tallest.max(top - group_gap);
            }
            (rows, headings, labels, tallest)
        };
        let room = available - chrome_height;
        let mut desc = natural.min(usable - fixed(&[widest_label])).max(1.0);
        let mut chosen = place(&[desc], None);
        let min_desc = natural.min(metrics.font_size * 11.0);
        for columns in 2..=if shortcuts { 3 } else { 1 } {
            let min_fixed =
                widest_label + label_gap * columns as f32 + column_gap * (columns as f32 - 1.0);
            if chosen.3 <= room || ((usable - min_fixed) / columns as f32).min(natural) < min_desc {
                break;
            }
            let mut wider = natural;
            let mut candidate = place(&vec![wider; columns], None);
            for _ in 0..2 {
                let next = ((usable - fixed(&candidate.2)) / columns as f32).min(natural);
                if next.to_bits() == wider.to_bits() {
                    break;
                }
                wider = next;
                candidate = place(&vec![wider; columns], None);
            }
            if wider < min_desc {
                break;
            }
            (desc, chosen) = (wider, candidate);
        }
        // Bound the columns to the visible width: descriptions narrow first, then labels, and a
        // heading widens its column only into width left over, clipped beyond it.
        let chosen_desc = desc;
        let mut labels = std::mem::take(&mut chosen.2);
        let columns = labels.len() as f32;
        let spare = usable - column_gap * (columns - 1.0) - label_gap * columns;
        let label_total = labels.iter().sum::<f32>();
        let labels_squeezed = label_total > spare.max(0.0);
        if labels_squeezed {
            let fit = spare.max(0.0) / label_total;
            labels.iter_mut().for_each(|label| *label *= fit);
        }
        let desc = desc
            .min((spare - labels.iter().sum::<f32>()) / columns)
            .max(0.0);
        let mut widths = labels
            .iter()
            .map(|label| label + label_gap + desc)
            .collect::<Vec<_>>();
        let mut leftover = usable - widths.iter().sum::<f32>() - column_gap * (columns - 1.0);
        if !prune || leftover > 0.0 {
            for &(group, column, _) in &chosen.1 {
                let heading = measure.width(&groups[group].title) * label_ratio;
                let wider = (heading - widths[column]).clamp(0.0, leftover.max(0.0));
                widths[column] += wider;
                leftover -= wider;
                if prune && leftover <= 0.0 {
                    break;
                }
            }
        }
        // Descriptions wrap in the columns' final width, so rows take the height they draw.
        let descs = widths
            .iter()
            .zip(&labels)
            .map(|(width, label)| width - label - label_gap)
            .collect::<Vec<_>>();
        let (rows, headings, _, content_height) =
            if descs.iter().all(|d| d.to_bits() == chosen_desc.to_bits()) {
                chosen
            } else {
                let assigned = chosen.0.iter().map(|row| row.2).collect::<Vec<_>>();
                place(&descs, Some(&assigned))
            };
        let content_width = widths.iter().sum::<f32>() + column_gap * (widths.len() as f32 - 1.0);
        let max_dialog = width - side * 2.0;
        let dialog_width = match kind {
            DialogKind::AttentionInbox => metrics.font_size * 54.0,
            _ if prune && content_width + padding * 2.0 >= max_dialog => max_dialog,
            _ => {
                [
                    content_width,
                    measure.width(&kind.title()) + padding * 2.0,
                    measure.width(&kind.subtitle()) * label_ratio,
                ]
                .into_iter()
                .chain(
                    kind.footer()
                        .iter()
                        .map(|footer| measure.width(footer) * label_ratio),
                )
                .fold(0.0, f32::max)
                    + padding * 2.0
            }
        }
        .min(max_dialog)
        .max(0.0);
        let dialog_height = match kind {
            DialogKind::AttentionInbox => available,
            // Whole pixels leave the rows' float sums room to fit.
            _ => (chrome_height + content_height).ceil().min(available),
        };
        let bounds = SceneRect {
            left: ((width - dialog_width) / 2.0).max(0.0).floor(),
            top: (edge + (available - dialog_height) / 2.0).max(0.0).floor(),
            width: dialog_width,
            height: dialog_height,
        };
        let padding = dialog_padding(metrics, bounds.width);
        let title = SceneRect {
            left: bounds.left + padding,
            top: bounds.top + padding,
            width: bounds.width - padding * 2.0,
            height: line * 1.5,
        };
        let subtitle = SceneRect {
            top: title.bottom(),
            height: line,
            ..title
        };
        let footer_height = footer_height.min(bounds.height / 3.0);
        let content_top = (subtitle.bottom() + line * 0.5).min(bounds.bottom() - footer_height);
        let content = SceneRect {
            top: content_top,
            height: bounds.bottom() - footer_height - content_top,
            ..title
        };
        // A layout that fits exactly may still differ by rounding.
        let overflow = content_height - content.height;
        let max_scroll = if overflow > 0.5 { overflow } else { 0.0 };
        let scroll = scroll.clamp(0.0, max_scroll);
        let mut lefts = Vec::with_capacity(widths.len());
        let mut left = content.left;
        for width in &widths {
            lefts.push(left);
            left += width + column_gap;
        }
        let mut continued = Vec::new();
        let mut headed = vec![false; groups.len()];
        for (group, column, top) in headings {
            let heading = SceneRect {
                left: lefts[column],
                top: content.top + top - scroll,
                width: widths[column],
                height: heading_for(&groups[group]),
            };
            if !headed[group] {
                headed[group] = true;
                groups[group].heading = heading;
            } else if !groups[group].title.is_empty() {
                continued.push((group, heading));
            }
        }
        for (group, row, column, top, extent) in rows {
            let row = &mut groups[group].rows[row];
            row.rect = SceneRect {
                left: lefts[column],
                top: content.top + top - scroll,
                width: widths[column],
                height: extent,
            };
            row.label_width = labels[column];
        }
        Self {
            kind,
            bounds,
            title,
            subtitle,
            content,
            groups,
            filters: Vec::new(),
            attention_rows: Vec::new(),
            empty: None,
            scroll,
            max_scroll,
            label_gap,
            labels_squeezed,
            continued,
        }
    }

    /// Project the queue in received order using exactly the sidebar's row presentation.
    #[must_use]
    pub fn attention_inbox(
        snapshot: &Snapshot,
        filter: AttentionFilter,
        highlighted: Option<(&str, &str)>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        now: u64,
    ) -> Self {
        // The inbox keeps a fixed width; the cell estimate serves its frame.
        let mut dialog = Self::new(
            DialogKind::AttentionInbox,
            Vec::new(),
            size,
            metrics,
            scroll,
            &CellText(metrics),
        );
        let filter_height = (metrics.height * 2.0).min(dialog.content.height);
        dialog.filters = AttentionFilter::ALL
            .into_iter()
            .enumerate()
            .map(|(index, item)| AttentionFilterChip {
                filter: item,
                count: snapshot
                    .attention_queue
                    .iter()
                    .filter(|entry| item.matches(entry.attention.state))
                    .count(),
                selected: item == filter,
                rect: SceneRect {
                    left: dialog.content.left + dialog.content.width * index as f32 / 4.0,
                    top: dialog.content.top,
                    width: dialog.content.width / 4.0,
                    height: filter_height,
                },
            })
            .collect();
        dialog.content.top += filter_height;
        dialog.content.height -= filter_height;
        let mut top = dialog.content.top;
        for entry in snapshot
            .attention_queue
            .iter()
            .filter(|entry| filter.matches(entry.attention.state))
        {
            let local = entry.workspace == snapshot.workspace;
            let tab = local
                .then(|| {
                    snapshot
                        .tabs
                        .iter()
                        .enumerate()
                        .find(|(_, tab)| tab.id == entry.tab)
                })
                .flatten();
            let (source, popup, location, heading) = if let Some((index, tab)) = tab {
                let popup = tab.popups.iter().find(|popup| popup.id == entry.target);
                let source = popup
                    .and_then(|popup| snapshot.entries.iter().find(|item| item.id == popup.entry))
                    .map_or(entry.target.as_str(), |item| item.label.as_str());
                (
                    source,
                    popup.is_some(),
                    Some(format!(
                        "tab {}, {}",
                        index + 1,
                        directory_leaf(&tab.directory)
                    )),
                    Some(tab_labels(index, snapshot.tabs.len(), &tab.directory).0),
                )
            } else {
                let name = snapshot
                    .workspaces
                    .iter()
                    .find(|item| item.id == entry.workspace)
                    .and_then(|item| item.name.as_deref())
                    .unwrap_or(&entry.workspace);
                (name, false, None, None)
            };
            let current = local && focused_terminal(snapshot) == Some(entry.target.as_str());
            let pinned_name = tab
                .and_then(|(_, tab)| tab.panes().find(|pane| pane.id == entry.target))
                .and_then(|pane| pane.pinned_name.as_deref());
            let mut row = attention_row(
                &entry.attention,
                pinned_name,
                None,
                &entry.tab,
                &entry.target,
                source,
                popup,
                location.as_deref(),
                heading.as_deref(),
                current,
                highlighted == Some((entry.tab.as_str(), entry.target.as_str())),
                now,
                metrics,
                SceneRect {
                    top,
                    ..dialog.content
                },
            );
            if !local {
                let _ = write!(row.accessible_label, ", in session {source}");
            }
            top = row.rect.bottom();
            dialog.attention_rows.push(row);
        }
        dialog.empty = dialog.attention_rows.is_empty().then_some(filter.empty());
        dialog.max_scroll = (top - dialog.content.bottom()).max(0.0);
        dialog.scroll = scroll.clamp(0.0, dialog.max_scroll);
        for row in &mut dialog.attention_rows {
            row.shift(-dialog.scroll);
        }
        dialog
    }

    #[must_use]
    pub fn attention_filter_at(&self, x: f32, y: f32) -> Option<AttentionFilter> {
        self.filters
            .iter()
            .find(|chip| chip.rect.contains(x, y))
            .map(|chip| chip.filter)
    }

    #[must_use]
    pub fn attention_target_at(&self, x: f32, y: f32) -> Option<(&str, &str)> {
        self.content
            .contains(x, y)
            .then(|| {
                self.attention_rows
                    .iter()
                    .find(|row| row.rect.contains(x, y))
            })
            .flatten()
            .map(|row| (row.tab.as_str(), row.target.as_str()))
    }

    /// Scroll just far enough to reveal the highlighted row, keeping its top on tiny surfaces.
    #[must_use]
    pub fn attention_highlight_scroll(&self) -> f32 {
        self.attention_rows
            .iter()
            .find(|row| row.focused)
            .map_or(self.scroll, |row| {
                row.reveal_scroll(self.content, self.scroll, self.max_scroll)
            })
    }

    pub(crate) fn reveal_attention(&mut self) {
        let scroll = self.attention_highlight_scroll();
        shift_sidebar(&mut [], &mut self.attention_rows, self.scroll - scroll);
        self.scroll = scroll;
    }

    /// Scrolling keeps the highlight on the nearest visible entry.
    #[must_use]
    pub fn attention_scrolled_target(&self, scroll: f32) -> Option<(&str, &str)> {
        let current = self.attention_rows.iter().find(|row| row.focused)?;
        let delta = self.scroll - scroll;
        let visible = |row: &&SidebarRow| {
            row.rect.top + delta >= self.content.top
                && row.rect.bottom() + delta <= self.content.bottom()
        };
        let row = if current.rect.top + delta < self.content.top {
            self.attention_rows.iter().find(visible)
        } else if current.rect.bottom() + delta > self.content.bottom() {
            self.attention_rows.iter().rev().find(visible)
        } else {
            Some(current)
        }
        .or_else(|| {
            self.attention_rows.iter().find(|row| {
                SceneRect {
                    top: row.rect.top + delta,
                    ..row.rect
                }
                .intersection(self.content)
                .is_some()
            })
        })?;
        Some((&row.tab, &row.target))
    }

    #[must_use]
    pub fn attention_age_wait(&self) -> Option<u64> {
        self.attention_rows
            .iter()
            .filter_map(|row| row.age)
            .map(age_wait)
            .min()
    }

    /// The final-close prompt for a tab or its last pane. A named pane with
    /// popups has a conditional consequence and lists only that pane.
    #[must_use]
    #[expect(clippy::too_many_arguments, reason = "scope effects to closing tab")]
    pub fn close_last_tab(
        tab: &Tab,
        pane: Option<&str>,
        entries: &[PopupEntry],
        detach: Option<String>,
        workspace: Option<String>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let (kind, rows) = if let Some(pane) = pane
            .filter(|_| !tab.popups.is_empty())
            .and_then(|id| tab.panes().find(|pane| pane.id == id))
        {
            (
                DialogKind::CloseLastPane { detach, workspace },
                vec![ShortcutRow::new("Pane", pane.label.clone())],
            )
        } else {
            let rows = tab
                .panes()
                .map(|pane| ShortcutRow::new("Pane", pane.label.clone()))
                .chain(
                    tab.popups
                        .iter()
                        .map(|popup| ShortcutRow::new("Popup", popup.display_label(entries))),
                )
                .collect::<Vec<_>>();
            (
                DialogKind::CloseLastTab {
                    terminals: rows.len(),
                    detach,
                    workspace,
                },
                rows,
            )
        };
        Self::new(
            kind,
            vec![ShortcutGroup::new("", rows)],
            size,
            metrics,
            scroll,
            measure,
        )
    }

    /// The quit prompt: the busy terminals in window order, as `Pane` or `Popup` with the name
    /// the person sees, then how many more are busy. `terminals` is the window's live count.
    #[must_use]
    pub fn quit_window(
        terminals: Option<u16>,
        busy: Option<&BusyTerminals>,
        detach: Option<String>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let rows = busy
            .into_iter()
            .flat_map(|busy| {
                busy.terminals
                    .iter()
                    .map(|terminal| {
                        ShortcutRow::new(
                            match terminal.target.id {
                                TargetId::Pane(_) => "Pane",
                                TargetId::Popup(_) => "Popup",
                            },
                            terminal.name.as_str(),
                        )
                    })
                    .chain(
                        (busy.omitted > 0)
                            .then(|| ShortcutRow::new("…", format!("{} more", busy.omitted))),
                    )
            })
            .collect::<Vec<_>>();
        // Without a busy list every live terminal counts as running (EON-C11).
        let running = busy.map_or(usize::from(terminals.unwrap_or(0)), |busy| {
            busy.terminals.len() + usize::from(busy.omitted)
        });
        Self::new(
            DialogKind::QuitWindow {
                terminals,
                running,
                detach,
            },
            vec![ShortcutGroup::new("", rows)],
            size,
            metrics,
            scroll,
            measure,
        )
    }

    /// The Stack close prompt, from Runtime's answer alone: every terminal the close stops in
    /// the answer's order, as `Pane` or `Popup` with its name and ` · running` when marked
    /// busy, then each run no tab tracks as `Terminal` with its terminal ID. `stack` is the
    /// Stack's one-based number unless its tab has one column; `changed` says this answer
    /// replaces one that Enter consented to.
    #[must_use]
    #[expect(clippy::too_many_arguments, reason = "scope effects to closed panes")]
    pub fn close_stack(
        scope: &CloseScope,
        stack: Option<usize>,
        detach: Option<String>,
        changed: bool,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        scroll: f32,
        measure: &dyn DialogText,
    ) -> Self {
        let rows =
            scope
                .terminals
                .iter()
                .map(|terminal| {
                    ShortcutRow::new(
                        match terminal.target.id {
                            TargetId::Pane(_) => "Pane",
                            TargetId::Popup(_) => "Popup",
                        },
                        if terminal.busy {
                            format!("{} · running", terminal.name)
                        } else {
                            terminal.name.clone()
                        },
                    )
                })
                .chain(scope.untracked.iter().map(|run| {
                    ShortcutRow::new("Terminal", format!("{} · in no tab", run.terminal))
                }))
                .collect::<Vec<_>>();
        Self::new(
            DialogKind::CloseStack {
                stack,
                terminals: rows.len(),
                // A run no tab tracks counts as running: nothing says it is idle.
                running: scope
                    .terminals
                    .iter()
                    .filter(|terminal| terminal.busy)
                    .count()
                    + scope.untracked.len(),
                end: scope.end,
                session: scope.session.clone(),
                detach,
                changed,
            },
            vec![ShortcutGroup::new("", rows)],
            size,
            metrics,
            scroll,
            measure,
        )
    }
}

/// Deterministic native projection of one complete accepted Eon snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceScene {
    pub tabs: Vec<WorkspaceTab>,
    /// The most urgent badge of the tabs scrolled out past each tab-viewport edge.
    pub(crate) edge_badges: Vec<TabBadge>,
    /// The tab viewport less the columns its edge badges take, so no label is drawn over them.
    pub(crate) tab_label_clip: SceneRect,
    pub(crate) header: SceneRect,
    /// The Eon icon at the bar's leading edge, before the workspace label and tabs,
    /// while it shows.
    pub(crate) eon_icon: Option<SceneRect>,
    pub(crate) window_menu: Option<WorkspaceControl>,
    /// The shown workspace's label before the tabs, while it shows.
    pub(crate) workspace_label: Option<WorkspaceNameLabel>,
    pub(crate) drag_region: SceneRect,
    pub(crate) quotas: Vec<WorkspaceQuota>,
    pub(crate) version: Option<WorkspaceLabel>,
    pub(crate) cpu: Option<WorkspaceLabel>,
    pub(crate) ram: Option<WorkspaceLabel>,
    pub(crate) disk: Option<WorkspaceLabel>,
    pub(crate) gpu: Option<WorkspaceLabel>,
    pub(crate) clock: Option<WorkspaceLabel>,
    /// The input-lock status bounds and the native label of the unlock chord.
    pub(crate) input_lock: Option<(SceneRect, String)>,
    pub(crate) controls: [WorkspaceControl; 3],
    pub hints: Option<ShortcutHintsScene>,
    /// The selected column's headers and terminal; `other_columns` holds the rest.
    pub panes: Vec<WorkspacePane>,
    pub terminal: SceneRect,
    pub selected_column: usize,
    /// The selected column's Stack tab label, while its Stack band shows.
    pub(crate) stack_label: Option<String>,
    /// The Close button in the selected column's Stack tab, while it fits; `other_columns`
    /// hold their own.
    stack_close: Option<SceneRect>,
    pub other_columns: Vec<WorkspaceColumn>,
    /// Paint input for live pane colors when their terminal scenes are absent.
    pub(crate) column_backgrounds: RefCell<Vec<Option<Color>>>,
    pub tab_viewport: SceneRect,
    /// The area every card shares: the columns', the popup's and the agent sidebar's.
    pub pane_viewport: SceneRect,
    /// The part of `pane_viewport` that pane headers and terminals scroll within: below the
    /// column cards' Stack band.
    pub header_viewport: SceneRect,
    /// Current paint only: retained rows beyond the newly requested grid.
    displayed_grid_bottoms: Vec<(SceneRect, f32)>,
    /// The selected column's card, or the popup's; `other_columns` hold their own.
    pub(crate) chrome: SceneRect,
    /// The agent sidebar's card, while it is visible.
    sidebar: Option<SceneRect>,
    /// The visible sidebar's tab headings and rows, and the list area that clips them; with no
    /// rows it shows its empty state.
    pub(crate) sidebar_headings: Vec<SidebarHeading>,
    sidebar_rows: Vec<SidebarRow>,
    pub(crate) sidebar_list: SceneRect,
    sidebar_scroll: f32,
    sidebar_max_scroll: f32,
    card_radius: f32,
    tab_scroll: f32,
    pane_scroll: f32,
    tab_scroll_limit: f32,
    pane_scroll_limit: f32,
    popup_label: Option<String>,
    /// The popup's title row, decided once on the unsnapped scene.
    popup_title: Option<SceneRect>,
    /// The Hide buttons in the popup and Agents headings' title rows, while each fits.
    popup_hide: Option<SceneRect>,
    sidebar_hide: Option<SceneRect>,
    /// Only the selected pane is laid out while zoom is visible.
    zoomed: bool,
}

/// Width of each of `count` equal column cards in a window `width` wide, after the card gap
/// beside and between them; the last column also takes the remainder, so this is the narrowest.
pub fn workspace_column_width(width: f32, count: usize, metrics: CellMetrics) -> f32 {
    ((width - side_gap(width, count, metrics) * (count + 1) as f32).max(0.0) / count as f32).floor()
}

/// The horizontal allocation is shared by visible cards and the strips behind a popup.
pub(crate) fn column_rects(
    area: SceneRect,
    width: f32,
    count: usize,
    metrics: CellMetrics,
) -> impl Iterator<Item = SceneRect> {
    let gap = side_gap(width, count, metrics);
    let column_width = workspace_column_width(width, count, metrics);
    (0..count).map(move |slot| {
        let left = area.left + slot as f32 * (column_width + gap);
        let width = if slot + 1 == count {
            (area.right() - left).max(0.0)
        } else {
            column_width
        };
        SceneRect {
            left,
            width,
            ..area
        }
    })
}

/// The label of a column's Stack tab: numbered from 1, left to right, unless it is the only one.
fn stack_label(index: usize, count: usize) -> String {
    if count == 1 {
        "Stack".into()
    } else {
        format!("Stack {}", index + 1)
    }
}

/// The width or height a terminal needs for one padded cell.
fn minimum_terminal(metrics: CellMetrics, cell: f32) -> f32 {
    metrics.padding * 2.0 + cell
}

/// The card gap beside and between `count` columns, which yields before any column loses its last
/// padded terminal cell.
fn side_gap(width: f32, count: usize, metrics: CellMetrics) -> f32 {
    let spare = width - minimum_terminal(metrics, metrics.width) * count as f32;
    card_gap(metrics).min((spare / (count + 1) as f32).max(0.0))
}

/// The agent sidebar's width (VEN-C30).
const SIDEBAR_CELLS: f32 = 28.0;
/// The fewest cells the content area keeps beside a visible sidebar; any narrower and it hides.
const SIDEBAR_MIN_CONTENT_CELLS: f32 = 80.0;
pub(crate) const SIDEBAR_TITLE: &str = "Agents";
pub(crate) const SIDEBAR_EMPTY: &str =
    "No agent needs attention. Agents that report their status show here while they work.";

/// The Eon icon's square: two logical pixels shorter than the tab pills' `band`, its centre as
/// far from the window's left as the band's from its top, in whole pixels.
pub(crate) fn eon_icon_rect(band: Range<f32>, scale: f32) -> Option<SceneRect> {
    let side = (band.end - band.start - 2.0 * scale).round().max(1.0);
    let inset = ((band.start + band.end - side) / 2.0).round().max(0.0);
    (side.is_finite() && inset.is_finite()).then_some(SceneRect {
        left: inset,
        top: inset,
        width: side,
        height: side,
    })
}

pub(crate) fn popup_card_rect(allocated: SceneRect, metrics: CellMetrics) -> SceneRect {
    let title_height = chrome_title_metrics(metrics)
        .text_height
        .min(allocated.height);
    // Keep one padded cell when the window cannot also fit the shared top edge.
    let top = title_rule_y(allocated.top, title_height).min(
        (allocated.bottom() - minimum_terminal(metrics, metrics.height))
            .max(allocated.top)
            .floor(),
    );
    SceneRect {
        top,
        height: (allocated.bottom() - top).max(0.0),
        ..allocated
    }
}

/// The agent sidebar's card, one card gap from the window's left edge and as tall as `cards`,
/// while `sidebar` is open and the content area to its right keeps enough cells.
fn sidebar_rect(
    sidebar: Sidebar,
    width: f32,
    cards: SceneRect,
    metrics: CellMetrics,
) -> Option<SceneRect> {
    let rect = SceneRect {
        left: card_gap(metrics),
        width: SIDEBAR_CELLS * metrics.width,
        ..cards
    };
    (sidebar == Sidebar::Open && width - rect.right() >= SIDEBAR_MIN_CONTENT_CELLS * metrics.width)
        .then(|| {
            let top = title_rule_y(
                rect.top,
                chrome_title_metrics(metrics).text_height.min(rect.height),
            );
            SceneRect {
                top,
                height: (rect.bottom() - top).max(0.0),
                ..rect
            }
        })
}

/// The shared sidebar and inbox presentation of one Runtime attention record.
#[expect(clippy::too_many_arguments, reason = "sidebar and inbox inputs")]
fn attention_row(
    attention: &Attention,
    pinned_name: Option<&str>,
    tag: Option<&str>,
    tab: &str,
    target: &str,
    source: &str,
    popup: bool,
    location: Option<&str>,
    heading: Option<&str>,
    current: bool,
    focused: bool,
    now: u64,
    metrics: CellMetrics,
    rect: SceneRect,
) -> SidebarRow {
    let line = metrics.height;
    let row_gap = attention_row_gap(metrics);
    let status_size = attention_status_size(metrics);
    let app_size = attention_app_size(metrics);
    let spacing = attention_symbol_gap(metrics);
    let content_left = rect.left + inner_inset(metrics);
    let top = rect.top;
    let pinned_name = pinned_name.filter(|name| !name.is_empty());
    let record = attention.record.as_ref();
    let (icon, app) = match record.map(|record| record.app.as_str()) {
        Some("claude-code") => (Some(AppIcon::Mark(AppMark::ClaudeCode)), "Claude"),
        Some("codex") => (Some(AppIcon::Mark(AppMark::Codex)), "Codex"),
        Some("opencode") => (Some(AppIcon::Mark(AppMark::OpenCode)), "OpenCode"),
        Some("antigravity") => (Some(AppIcon::Mark(AppMark::Antigravity)), "Antigravity"),
        Some(app) => {
            let icon = match app.bytes().find(u8::is_ascii_alphanumeric) {
                Some(byte) => AppIcon::Monogram(char::from(byte).to_ascii_uppercase()),
                None => AppIcon::Generic,
            };
            (Some(icon), app)
        }
        None => (None, ""),
    };
    let reported_title = record
        .map(|record| record.title.as_str())
        .filter(|title| !title.is_empty());
    // Only Claude Code's terminal title names its session; other programs'
    // titles are status lines, such as Codex's spinner, or shell command lines.
    let name = record
        .filter(|record| record.app == "claude-code")
        .map_or("", |record| record.name.as_str());
    let title = pinned_name
        .unwrap_or_else(|| match record {
            None => "status unavailable",
            Some(_) => [name, reported_title.unwrap_or_default(), app]
                .into_iter()
                .find(|text| !text.is_empty())
                .unwrap_or("agent"),
        })
        .to_owned();
    let age = record.map(|record| now.saturating_sub(record.changed_at));
    let ages = age.map(age_labels);
    let others = record.map_or(0, |record| record.others);
    let stale = record.is_some_and(|record| record.stale);
    let mut detail = ages
        .as_ref()
        .map_or_else(String::new, |(age, _)| format!("{age} · "));
    if let Some(heading) = heading {
        let _ = write!(detail, "{heading} · ");
    }
    detail.push_str(source);
    if popup {
        // Keep following metadata left-to-right after an RTL catalog label.
        detail.push('\u{200e}');
    }
    if others > 0 {
        let _ = write!(detail, " · +{others}");
    }
    if stale {
        detail.push_str(" · status stale");
    }
    if let Some(tag) = tag {
        let _ = write!(detail, " · {tag}");
    }
    let message = record
        .filter(|_| attention.state == AttentionState::NeedsInput)
        .map(|record| record.message.clone())
        .filter(|message| !message.is_empty());
    let word = match (attention.state, record.and_then(|record| record.kind)) {
        (AttentionState::NeedsInput, Some(AttentionKind::Permission)) => "Needs input (permission)",
        (AttentionState::NeedsInput, Some(AttentionKind::Question)) => "Needs input (question)",
        (AttentionState::NeedsInput, Some(AttentionKind::Auth)) => "Needs input (sign-in)",
        (AttentionState::NeedsInput, None) => "Needs input",
        (AttentionState::Error, _) => "Error",
        (AttentionState::Finished, _) => "Finished",
        (AttentionState::Working, _) => "Working",
        (AttentionState::Background, _) => "Waiting on background work",
        (AttentionState::Idle, _) => "Idle",
        (AttentionState::Unavailable, _) => "Status unavailable",
    };
    let mut accessible_label = format!(
        "{word}: {}{}{name}",
        if app.is_empty() { "agent" } else { app },
        if name.is_empty() { "" } else { " " },
    );
    if let Some(pin) = pinned_name {
        let _ = write!(accessible_label, ", {pin}");
    }
    if let Some(location) = location {
        let _ = write!(accessible_label, " in {location}, {source}");
    }
    if let Some(tag) = tag {
        let _ = write!(accessible_label, ", tag {tag}");
    }
    if popup {
        accessible_label.push_str(", popup");
    }
    if current {
        accessible_label.push_str(", current");
    }
    if let Some(title) = reported_title {
        let _ = write!(accessible_label, ", {title}");
    }
    if let Some((_, spoken)) = &ages {
        let _ = write!(accessible_label, ", changed {spoken}");
    }
    if others > 0 {
        let plural = if others == 1 { "" } else { "s" };
        let _ = write!(accessible_label, ", {others} more record{plural}");
    }
    if stale {
        accessible_label.push_str(", status stale");
    }
    if let Some(message) = &message {
        let _ = write!(accessible_label, ": {message}");
    }
    let lines = if message.is_some() { 3.0 } else { 2.0 };
    let rect = SceneRect {
        height: line * lines + row_gap,
        ..rect
    };
    let glyph = SceneRect {
        left: content_left,
        top: (top + (rect.height - status_size) / 2.0).floor(),
        width: status_size,
        height: status_size,
    };
    let icon_slot = SceneRect {
        left: glyph.right() + spacing,
        top: (top + (rect.height - app_size) / 2.0).floor(),
        width: app_size,
        height: app_size,
    };
    let icon = icon.map(|icon| (icon, icon_slot));
    let right = (rect.right() - inner_inset(metrics)).max(rect.left);
    let popup_marker = popup.then(|| {
        let size = (metrics.font_size * 1.25)
            .round()
            .max(1.0)
            .min(right - rect.left);
        SceneRect {
            left: right - size,
            top: rect.top + (rect.height - size) / 2.0,
            width: size,
            height: size,
        }
    });
    SidebarRow {
        tab: tab.to_owned(),
        target: target.to_owned(),
        rect,
        glyph: TabBadge {
            state: attention.state,
            dimmed: stale,
            rect: glyph,
        },
        text_left: icon_slot.right() + spacing,
        text_right: popup_marker.map_or(right, |marker| marker.left - spacing),
        icon,
        title,
        detail,
        popup_marker,
        message,
        focused,
        current,
        age,
        accessible_label,
    }
}

/// The agent sidebar's tab headings and rows inside its `card`, in tab and terminal order, and
/// the list area that clips them. Only tabs with an attention rollup are listed, and only their
/// terminals with attention. The retained view offset is clamped to the content.
fn sidebar_contents(
    snapshot: &Snapshot,
    card: SceneRect,
    metrics: CellMetrics,
    view: SidebarView<'_>,
    header_text: &mut impl FnMut(HeaderText<'_>, &str) -> (String, f32),
) -> (Vec<SidebarHeading>, Vec<SidebarRow>, SceneRect, f32, f32) {
    let line = metrics.height;
    let padding = metrics.padding;
    // The list starts where the empty state does, below the title.
    let list_top = card.top + padding + line * 1.5;
    let list = SceneRect {
        left: card.left + inner_inset(metrics),
        top: list_top,
        width: (card.width - padding).max(0.0),
        height: (card.bottom() - padding - list_top).max(0.0),
    };
    let content_left = card.left + padding;
    let content_width = (card.right() - padding - content_left).max(0.0);
    let mut headings = Vec::new();
    let mut rows = Vec::new();
    let mut top = list.top;
    let focused_terminal = focused_terminal(snapshot);
    for (index, tab) in snapshot.tabs.iter().enumerate() {
        if tab.attention_rollup.is_none() {
            continue;
        }
        if !headings.is_empty() {
            top += line / 2.0;
        }
        let label = tab_labels(index, snapshot.tabs.len(), &tab.directory).0;
        headings.push(SidebarHeading {
            tab: tab.id.clone(),
            label,
            rect: SceneRect {
                left: content_left,
                top,
                width: content_width,
                height: line,
            },
        });
        // A small gap sets the heading apart from its first row.
        top += line + sidebar_heading_gap(metrics);
        let leaf = directory_leaf(&tab.directory);
        // Popup rows come first, then pane rows in pane order.
        let terminals = tab
            .popups
            .iter()
            .map(|popup| {
                let label = popup.display_label(&snapshot.entries);
                (&popup.id, &popup.attention, label, true, None, None)
            })
            .chain(tab.panes().map(|pane| {
                (
                    &pane.id,
                    &pane.attention,
                    pane.id.as_str(),
                    false,
                    pane.pinned_name.as_deref(),
                    pane.tag.as_deref(),
                )
            }));
        for (target, attention, source, popup, pinned_name, tag) in terminals {
            let Some(attention) = attention else {
                continue;
            };
            let mut row = attention_row(
                attention,
                pinned_name,
                tag,
                &tab.id,
                target,
                source,
                popup,
                Some(&format!("tab {}, {leaf}", index + 1)),
                None,
                focused_terminal == Some(target.as_str()),
                view.focused == Some(target.as_str()),
                view.now,
                metrics,
                SceneRect { top, ..list },
            );
            // Only the tag, last on the line, shortens; without room for "…" it is left out.
            if let Some(tag) = tag {
                let prefix = row.detail.len() - tag.len();
                let width = row.text_right - row.text_left;
                let fitted = header_text(HeaderText::After(prefix, width), &row.detail).0;
                if fitted.len() > prefix {
                    row.detail = fitted;
                } else {
                    row.detail.truncate(prefix - " · ".len());
                }
            }
            top = row.rect.bottom();
            rows.push(row);
        }
    }
    let max_scroll = (top - list.bottom()).max(0.0);
    let scroll = if view.scroll.is_finite() {
        view.scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    shift_sidebar(&mut headings, &mut rows, -scroll);
    (headings, rows, list, scroll, max_scroll)
}

fn shift_sidebar(headings: &mut [SidebarHeading], rows: &mut [SidebarRow], delta: f32) {
    for heading in headings {
        heading.rect.top += delta;
    }
    for row in rows {
        row.shift(delta);
    }
}

/// The area `count` cards share: inset from the content area's sides by the card gap, starting
/// below the bar and ending one gap above the window's bottom, or at the footer,
/// whose band is the bottom margin when hints show. Gaps yield before a card loses the
/// `minimum_height` its last padded terminal row needs. The content area starts at `left` and is
/// `width` wide.
#[expect(clippy::too_many_arguments, reason = "fit hints and terminal")]
fn card_area(
    left: f32,
    width: f32,
    count: usize,
    tab_height: f32,
    content_height: f32,
    hints: bool,
    minimum_height: f32,
    metrics: CellMetrics,
) -> SceneRect {
    let gap = card_gap(metrics);
    let side = side_gap(width, count, metrics);
    let mut spare = (content_height - tab_height - minimum_height).max(0.0);
    let below = if hints { 0.0 } else { gap.min(spare) };
    spare -= below;
    let inset = (gap - tab_inset(metrics, tab_height)).max(0.0).min(spare);
    spare -= inset;
    let top = (tab_height + inset + bar_card_margin(metrics).min(spare)).min(content_height);
    SceneRect {
        left: left + side,
        top,
        width: (width - side * 2.0).max(0.0),
        height: (content_height - below - top).max(0.0),
    }
}

/// The header's regions. A requested lead before the tab viewport, the workspace label and the
/// gap after it, is kept while the tabs keep their minimum after it, and quota chips show only
/// once it is kept; the tab viewport starts after it.
#[expect(clippy::too_many_arguments, reason = "tabs and status share bounds")]
fn workspace_header_geometry(
    size: PhysicalSize<u32>,
    tab_height: f32,
    metrics: CellMetrics,
    requested_lead: f32,
    requested_status_width: Option<f32>,
    edge: f32,
    entries: &[PopupEntry],
    input_locked: bool,
) -> (
    SceneRect,
    SceneRect,
    SceneRect,
    Option<SceneRect>,
    [WorkspaceControl; 3],
) {
    let width = size.width as f32;
    // One identity pill after its full-height left inset, plus the gap that follows it.
    let identity_width = metrics.width
        + metrics.padding * 2.0
        + card_gap(metrics)
        + tab_gap(metrics, tab_height)
        + 1.0;
    let minimum_tabs = (width * 0.4)
        .min(metrics.font_size * 4.0)
        .max(identity_width.min((width - metrics.width * 3.0).max(0.0)));
    let control_count = 3.0;
    let control_width =
        tab_row(metrics, tab_height).min(((width - minimum_tabs) / control_count).max(0.0));
    // Close reaches the window's edge, its glyph `edge` from it, while the tabs keep their minimum.
    let close_extra = (edge - control_width / 2.0)
        .min(width - minimum_tabs - control_width * control_count)
        .max(0.0);
    let controls_width = control_width * control_count + close_extra;
    let drag_width =
        (metrics.font_size * 4.0).min((width - controls_width - minimum_tabs).max(0.0));
    // The room past the tabs' minimum, which the lead takes before any quota chip.
    let spare = (width - controls_width - drag_width - minimum_tabs).max(0.0);
    let lead_fits = requested_lead.is_finite() && requested_lead <= spare;
    let lead = if lead_fits { requested_lead } else { 0.0 };
    let quota_width = requested_status_width
        .filter(|quota| lead_fits && quota.is_finite() && *quota <= spare - lead)
        .unwrap_or(0.0);
    let tab_width = (width - controls_width - drag_width - lead - quota_width).max(0.0);
    let header = SceneRect {
        width,
        height: tab_height,
        ..SceneRect::default()
    };
    let tab_viewport = SceneRect {
        left: lead,
        width: tab_width,
        height: tab_height,
        ..SceneRect::default()
    };
    let drag_region = SceneRect {
        left: tab_viewport.right(),
        width: drag_width,
        height: tab_height,
        ..SceneRect::default()
    };
    let quota = (quota_width > 0.0).then_some(SceneRect {
        left: drag_region.right(),
        width: quota_width,
        height: tab_height,
        ..SceneRect::default()
    });
    let control_kinds = [
        WorkspaceHeaderControl::NewTab,
        WorkspaceHeaderControl::Shortcuts,
        WorkspaceHeaderControl::CloseTab,
    ];
    let mut left = drag_region.right() + quota_width;
    let controls = control_kinds.map(|kind| {
        let width = match kind {
            WorkspaceHeaderControl::CloseTab => control_width + close_extra,
            _ => control_width,
        };
        let control = WorkspaceControl {
            kind,
            rect: SceneRect {
                left,
                width,
                height: tab_height,
                ..SceneRect::default()
            },
            centre: left + width.min(control_width) / 2.0,
            label: kind.label(entries, input_locked),
        };
        left += width;
        control
    });
    (header, tab_viewport, drag_region, quota, controls)
}

/// For each tab-viewport edge that badges are scrolled past, the most urgent of them, moved just
/// inside that edge: by state, then undimmed before dimmed. Also the viewport less the columns
/// those badges take, which clips tab labels.
fn edge_badges(tabs: &[WorkspaceTab], viewport: SceneRect, gap: f32) -> (Vec<TabBadge>, SceneRect) {
    let inset = (gap / 2.0).floor();
    let hidden = |past: &dyn Fn(SceneRect) -> bool| {
        tabs.iter()
            .filter_map(|tab| tab.badge)
            .filter(|badge| past(badge.rect))
            .min_by_key(|badge| (badge.state, badge.dimmed))
    };
    let left = hidden(&|rect| rect.left < viewport.left).map(|mut badge| {
        badge.rect.left = viewport.left + inset;
        badge
    });
    let right = hidden(&|rect| rect.right() > viewport.right()).map(|mut badge| {
        badge.rect.left = viewport.right() - inset - badge.rect.width;
        badge
    });
    let label_left = left.map_or(viewport.left, |badge| badge.rect.right());
    let label_right = right.map_or(viewport.right(), |badge| badge.rect.left);
    (
        left.into_iter().chain(right).collect(),
        SceneRect {
            left: label_left,
            width: (label_right - label_left).max(0.0),
            ..viewport
        },
    )
}

fn quota_duration(minutes: u32) -> String {
    if minutes.is_multiple_of(24 * 60) {
        format!("{}d", minutes / (24 * 60))
    } else if minutes.is_multiple_of(60) {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    }
}

/// Formats `minutes` at the precision of a `window_minutes` window: days and hours for
/// day-long windows, hours and minutes for hour-long ones.
fn quota_minutes(minutes: u64, window_minutes: u32) -> String {
    if window_minutes >= 24 * 60 {
        let days = minutes / (24 * 60);
        let hours = minutes % (24 * 60) / 60;
        match (days, hours) {
            (0, hours) => format!("{hours}h"),
            (days, 0) => format!("{days}d"),
            (days, hours) => format!("{days}d{hours}h"),
        }
    } else if window_minutes >= 60 {
        let hours = minutes / 60;
        let minutes = minutes % 60;
        match (hours, minutes) {
            (0, minutes) => format!("{minutes}m"),
            (hours, 0) => format!("{hours}h"),
            (hours, minutes) => format!("{hours}h{minutes}m"),
        }
    } else {
        format!("{minutes}m")
    }
}

/// Seconds elapsed into the window at the observation, when the window has a reset.
fn quota_elapsed_seconds(window: &QuotaWindow, observed_at: u64) -> Option<u64> {
    let total_seconds = u64::from(window.duration_minutes) * 60;
    let remaining_seconds = window
        .resets_at?
        .saturating_sub(observed_at)
        .min(total_seconds);
    Some(total_seconds - remaining_seconds)
}

fn quota_window_position(window: &QuotaWindow, observed_at: u64) -> Option<String> {
    quota_elapsed_seconds(window, observed_at)
        .map(|elapsed| quota_minutes(elapsed / 60, window.duration_minutes))
}

/// Minimum elapsed share denominator (`duration / 10`, capped at 4 hours): 30m for 5h, 4h for 7d.
const QUOTA_MIN_ELAPSED_DIVISOR: u64 = 10;
const QUOTA_MAX_MIN_ELAPSED_SECONDS: u64 = 4 * 3600;
/// Minimum reported quota usage (percentage points) before projecting pace early on.
/// Providers report floored integer percentages, so 1–3% carries 33–100% quantization error;
/// 5% bounds integer-floor error to at most 25%. `quota_pace` judges less use later on, where
/// that bound does not hold.
const QUOTA_MIN_USED_PERCENT: u8 = 5;
/// The unused share that turns the dot blue, for windows of a day or longer: an unused shorter
/// window comes back within hours.
const QUOTA_MOSTLY_UNUSED_PERCENT: u8 = 25;
/// Maximum reset-time jitter treated as the same window (`min(duration / 20, 5m)`).
const QUOTA_RESET_MOVE_TOLERANCE_DIVISOR: u64 = 20;
const QUOTA_MAX_RESET_MOVE_TOLERANCE_SECONDS: u64 = 5 * 60;
/// Hard per-provider cap on retained quota pace tracks (2 × `MAX_QUOTA_WINDOWS` = 12,
/// bounding total history to at most 36 tracks across Codex, Claude, and Google).
const MAX_QUOTA_TRACKS_PER_PROVIDER: usize = 2 * MAX_QUOTA_WINDOWS;

fn quota_min_elapsed_seconds(total_seconds: u64) -> u64 {
    (total_seconds / QUOTA_MIN_ELAPSED_DIVISOR).min(QUOTA_MAX_MIN_ELAPSED_SECONDS)
}

fn quota_reset_move_tolerance_seconds(total_seconds: u64) -> u64 {
    (total_seconds / QUOTA_RESET_MOVE_TOLERANCE_DIVISOR).min(QUOTA_MAX_RESET_MOVE_TOLERANCE_SECONDS)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuotaWindowKey {
    provider: QuotaProvider,
    duration_minutes: u32,
    scope: Option<String>,
    occurrence: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QuotaRebaseAnchor {
    observed_at: u64,
    remaining_percent: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QuotaWindowTrack {
    key: QuotaWindowKey,
    anchor_resets_at: u64,
    last_observed_at: u64,
    rebase: Option<QuotaRebaseAnchor>,
}

struct OrderedQuotaWindow<'a> {
    window: &'a QuotaWindow,
    occurrence: u8,
    identity: QuotaWindowIdentity,
}

impl OrderedQuotaWindow<'_> {
    fn key(&self, provider: QuotaProvider) -> QuotaWindowKey {
        QuotaWindowKey {
            provider,
            duration_minutes: self.window.duration_minutes,
            scope: self.window.scope.clone(),
            occurrence: self.occurrence,
        }
    }
}

fn quota_window_occurrence(windows: &[&QuotaWindow], index: usize) -> u8 {
    let target = windows[index];
    windows[..index]
        .iter()
        .filter(|prior| {
            prior.duration_minutes == target.duration_minutes && prior.scope == target.scope
        })
        .count()
        .min(usize::from(u8::MAX)) as u8
}

/// Returns a provider's quota windows in canonical Eon Bar order, together with their
/// normalized state, observation time, per-key occurrence, and chip identity.
fn ordered_quota_windows(
    snapshot: &Snapshot,
    provider: QuotaProvider,
) -> Option<(CodexQuotaState, u64, Vec<OrderedQuotaWindow<'_>>)> {
    match provider {
        QuotaProvider::Codex => snapshot.codex_quota.as_ref().map(|quota| {
            let ordered = if matches!(quota.state, CodexQuotaState::Fresh | CodexQuotaState::Stale)
            {
                let mut windows = quota.windows.iter().collect::<Vec<_>>();
                windows.sort_by_key(|window| window.duration_minutes);
                (0..windows.len())
                    .map(|index| {
                        let window = windows[index];
                        let occurrence = quota_window_occurrence(&windows, index);
                        OrderedQuotaWindow {
                            window,
                            occurrence,
                            identity: QuotaWindowIdentity::Codex {
                                duration: window.duration_minutes,
                                occurrence,
                            },
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            (quota.state, quota.observed_at, ordered)
        }),
        QuotaProvider::Claude => snapshot.claude_quota.as_ref().map(|quota| {
            let state = match quota.state {
                ClaudeQuotaState::Fresh => CodexQuotaState::Fresh,
                ClaudeQuotaState::Stale => CodexQuotaState::Stale,
            };
            let mut windows = quota.windows.iter().collect::<Vec<_>>();
            windows.sort_by_key(|window| window.scope.is_some());
            let unscoped = quota.windows.iter().filter(|w| w.scope.is_none()).count();
            windows[..unscoped].sort_by_key(|window| window.duration_minutes);
            let mut scoped = 0u8;
            let ordered = (0..windows.len())
                .map(|index| {
                    let window = windows[index];
                    let occurrence = quota_window_occurrence(&windows, index);
                    let identity = if window.scope.is_some() {
                        let id = QuotaWindowIdentity::ClaudeScoped(scoped);
                        scoped = scoped.saturating_add(1);
                        id
                    } else {
                        QuotaWindowIdentity::Claude(window.duration_minutes)
                    };
                    OrderedQuotaWindow {
                        window,
                        occurrence,
                        identity,
                    }
                })
                .collect();
            (state, quota.observed_at, ordered)
        }),
        QuotaProvider::Google => snapshot.google_quota.as_ref().map(|quota| {
            let state = match quota.state {
                GoogleQuotaState::Fresh => CodexQuotaState::Fresh,
                GoogleQuotaState::Stale => CodexQuotaState::Stale,
            };
            let windows = quota.windows.iter().collect::<Vec<_>>();
            let ordered = (0..windows.len())
                .map(|index| {
                    let window = windows[index];
                    let occurrence = quota_window_occurrence(&windows, index);
                    OrderedQuotaWindow {
                        window,
                        occurrence,
                        identity: QuotaWindowIdentity::Google(index as u8),
                    }
                })
                .collect();
            (state, quota.observed_at, ordered)
        }),
    }
}

/// Tracks per-window quota reset anchors in memory per running Venus window so mid-window
/// reset-time moves drop prior usage instead of extrapolating it over the shifted window.
#[derive(Clone, Debug, Default)]
pub struct QuotaPaceHistory {
    tracks: Vec<QuotaWindowTrack>,
    rendered: Arc<Mutex<Vec<(QuotaTextKey, QuotaText)>>>,
}

impl PartialEq for QuotaPaceHistory {
    fn eq(&self, other: &Self) -> bool {
        self.tracks == other.tracks
    }
}

impl Eq for QuotaPaceHistory {}

impl QuotaPaceHistory {
    pub(crate) fn time_changed(&self, now: Option<&jiff::Zoned>) -> bool {
        crate::lock(&self.rendered)
            .iter()
            .any(|((provider, _, _, window, _, before), _)| {
                *before != quota_time(*provider, window.as_ref(), now)
            })
    }

    /// Update tracked window anchors from `snapshot`, keeping unexpired tracks across transient
    /// reading blips and bounding retained tracks per provider.
    pub fn observe(&mut self, snapshot: &Snapshot) {
        for provider in [
            QuotaProvider::Codex,
            QuotaProvider::Claude,
            QuotaProvider::Google,
        ] {
            let Some((_, observed_at, windows)) = ordered_quota_windows(snapshot, provider) else {
                continue;
            };
            for entry in windows {
                let Some(reset) = entry.window.resets_at else {
                    continue;
                };
                self.observe_window(entry.key(provider), observed_at, entry.window, reset);
            }
            self.tracks.retain(|track| {
                track.key.provider != provider
                    || track.last_observed_at >= observed_at
                    || observed_at
                        < track
                            .anchor_resets_at
                            .saturating_add(quota_reset_move_tolerance_seconds(
                                u64::from(track.key.duration_minutes) * 60,
                            ))
            });
            let mut provider_tracks = self
                .tracks
                .iter()
                .filter(|track| track.key.provider == provider)
                .count();
            while provider_tracks > MAX_QUOTA_TRACKS_PER_PROVIDER {
                let Some((index, _)) = self
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, track)| track.key.provider == provider)
                    .min_by_key(|(_, track)| track.last_observed_at)
                else {
                    break;
                };
                self.tracks.remove(index);
                provider_tracks -= 1;
            }
        }
    }

    fn observe_window(
        &mut self,
        key: QuotaWindowKey,
        observed_at: u64,
        window: &QuotaWindow,
        reset: u64,
    ) {
        let Some(track) = self.tracks.iter_mut().find(|track| track.key == key) else {
            self.tracks.push(QuotaWindowTrack {
                key,
                anchor_resets_at: reset,
                last_observed_at: observed_at,
                rebase: None,
            });
            return;
        };
        if observed_at <= track.last_observed_at {
            return;
        }
        let tolerance = quota_reset_move_tolerance_seconds(u64::from(window.duration_minutes) * 60);
        if reset.abs_diff(track.anchor_resets_at) <= tolerance {
            track.last_observed_at = observed_at;
            if let Some(anchor) = &mut track.rebase
                && window.remaining_percent > anchor.remaining_percent
            {
                *anchor = QuotaRebaseAnchor {
                    observed_at,
                    remaining_percent: window.remaining_percent,
                };
            }
            return;
        }
        if observed_at >= track.anchor_resets_at && reset > track.anchor_resets_at {
            // Prior window actually expired and rolled over to a later reset:
            // drop any rebase anchor so natural window timing resumes (still gated by minimum history).
            track.anchor_resets_at = reset;
            track.last_observed_at = observed_at;
            track.rebase = None;
        } else {
            // Reset moved materially before expiry (or backwards): drop prior usage and
            // re-anchor pace tracking at this observation.
            track.anchor_resets_at = reset;
            track.last_observed_at = observed_at;
            track.rebase = Some(QuotaRebaseAnchor {
                observed_at,
                remaining_percent: window.remaining_percent,
            });
        }
    }

    fn rebase_for(
        &self,
        key: &QuotaWindowKey,
        window: &QuotaWindow,
        observed_at: u64,
    ) -> Option<QuotaRebaseAnchor> {
        let reset = window.resets_at?;
        let tolerance = quota_reset_move_tolerance_seconds(u64::from(window.duration_minutes) * 60);
        let track = self.tracks.iter().find(|track| track.key == *key)?;
        let anchor = track.rebase?;
        (reset.abs_diff(track.anchor_resets_at) <= tolerance && anchor.observed_at <= observed_at)
            .then_some(anchor)
    }
}

/// Where the pace so far leads by the reset if it continues linearly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum QuotaPace {
    /// Quota remains, and there is not enough elapsed time (`min(duration / 10, 4h)`) or, before
    /// a fifth of the window has passed, usage (`5%`) yet, measured since a mid-window reset
    /// move when re-anchored.
    TooEarly,
    Judged {
        /// How early quota runs out, as a share of the window; negative is spare time, not
        /// spare quota, down to -1.
        shortfall: f32,
        /// The percentage of the quota left over at reset, rounded as shown.
        unused: u8,
        mostly_unused: bool,
    },
}

/// `None` has no reset to judge against.
fn quota_pace(
    window: &QuotaWindow,
    observed_at: u64,
    rebase: Option<QuotaRebaseAnchor>,
) -> Option<QuotaPace> {
    // EONW v49 rejects zero-duration windows and remaining_percent > 100.
    let reset = window.resets_at?;
    let total_seconds = u64::from(window.duration_minutes) * 60;
    let remaining_seconds = reset.saturating_sub(observed_at).min(total_seconds);
    if window.remaining_percent == 0 {
        return Some(QuotaPace::Judged {
            shortfall: (remaining_seconds as f64 / total_seconds as f64) as f32,
            unused: 0,
            mostly_unused: false,
        });
    }
    let (elapsed_seconds, used_percent) = match rebase {
        Some(anchor) => (
            observed_at.saturating_sub(anchor.observed_at),
            anchor
                .remaining_percent
                .saturating_sub(window.remaining_percent),
        ),
        None => (
            total_seconds - remaining_seconds,
            100 - window.remaining_percent,
        ),
    };
    // Less than 5% used is judged once a fifth of the time to reset has passed. In a whole
    // window most of it then goes unused. After a moved reset use counts from the anchor and can
    // be off by about one point each way, and with little quota left the verdict can be that it
    // runs out.
    if elapsed_seconds < quota_min_elapsed_seconds(total_seconds)
        || (used_percent < QUOTA_MIN_USED_PERCENT
            && remaining_seconds > elapsed_seconds.saturating_mul(4))
    {
        return Some(QuotaPace::TooEarly);
    }
    let time_to_empty =
        f64::from(window.remaining_percent) * (elapsed_seconds as f64) / f64::from(used_percent);
    let shortfall = (remaining_seconds as f64 - time_to_empty) / (total_seconds as f64);
    let unused = f64::from(window.remaining_percent)
        - f64::from(used_percent) * remaining_seconds as f64 / elapsed_seconds as f64;
    // Readings are whole percentages, so the projection errs by up to this many points; round to
    // the multiple of 5 that covers it.
    let step = remaining_seconds
        .saturating_add(elapsed_seconds)
        .div_ceil(elapsed_seconds.saturating_mul(5))
        * 5;
    let unused = ((unused.max(0.0) / step as f64).round() * step as f64) as u8;
    Some(QuotaPace::Judged {
        shortfall: shortfall.max(-1.0) as f32,
        unused,
        mostly_unused: unused >= QUOTA_MOSTLY_UNUSED_PERCENT && window.duration_minutes >= 24 * 60,
    })
}

/// The window's position, duration and remaining share, as every chip shows them.
fn quota_window_text(window: &QuotaWindow, observed_at: u64) -> String {
    let duration = quota_duration(window.duration_minutes);
    let label = match quota_window_position(window, observed_at) {
        Some(position) => format!("{position}/{duration}"),
        None => duration,
    };
    format!("{label} {}%", window.remaining_percent)
}

/// The Google model group whose chip carries the bare mark.
const GOOGLE_PRIMARY_SCOPE: &str = "Gemini Models";

/// Each selected Google group's chip marker, in the bar's order: none for the primary group,
/// else the group's initial, numbered by order among the selected groups that share it, so
/// that every selected group's chips stay apart (`C`, `G1`, `G2`).
fn google_scope_markers(items: &[BarItem]) -> Vec<(&str, String)> {
    let mut scopes = Vec::new();
    for item in items {
        if let BarItem::GoogleQuota { scope, .. } = item
            && scope != GOOGLE_PRIMARY_SCOPE
            && !scopes.contains(&scope.as_str())
        {
            scopes.push(scope.as_str());
        }
    }
    let initial = |scope: &str| -> String {
        scope
            .chars()
            .find(|c| c.is_alphanumeric())
            .map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
    };
    scopes
        .iter()
        .map(|&scope| {
            let mark = initial(scope);
            let sharing: Vec<_> = scopes
                .iter()
                .filter(|other| initial(other) == mark)
                .collect();
            let marker = if sharing.len() > 1 {
                let order = sharing
                    .iter()
                    .position(|other| **other == scope)
                    .unwrap_or(0)
                    + 1;
                format!("{mark}{order}")
            } else {
                mark
            };
            (scope, marker)
        })
        .collect()
}

type QuotaTime = (jiff::tz::TimeZone, Option<&'static str>);
type QuotaTextKey = (
    QuotaProvider,
    CodexQuotaState,
    u64,
    Option<QuotaWindow>,
    Option<QuotaRebaseAnchor>,
    Option<QuotaTime>,
);

/// One provider chip's label with its pace, its hover list, and its accessible text.
#[derive(Clone, Debug)]
struct QuotaText {
    label: String,
    /// The chip's name for assistive technology: the provider, the full scope and the label.
    accessible_label: String,
    remaining_percent: Option<u8>,
    pace: Option<QuotaPace>,
    tooltip: String,
    description: String,
}

fn quota_timestamp(seconds: u64) -> Option<jiff::Timestamp> {
    jiff::Timestamp::from_second(i64::try_from(seconds).ok()?).ok()
}

fn quota_time(
    provider: QuotaProvider,
    window: Option<&QuotaWindow>,
    now: Option<&jiff::Zoned>,
) -> Option<QuotaTime> {
    let resets_at = window.and_then(|window| window.resets_at);
    let now = now.filter(|_| resets_at.is_some() || provider == QuotaProvider::Google)?;
    let zone = now.time_zone().clone();
    let band = resets_at
        .and_then(quota_timestamp)
        .and_then(|at| quota_reset_format(&at.to_zoned(zone.clone()), now));
    Some((zone, band))
}

fn quota_reset_format(reset: &jiff::Zoned, now: &jiff::Zoned) -> Option<&'static str> {
    if reset.timestamp() <= now.timestamp() {
        None
    } else if reset.date() == now.date() {
        Some("at %H:%M")
    } else if reset.date() <= now.date().saturating_add(jiff::Span::new().days(6)) {
        Some("%a %H:%M")
    } else {
        Some("%-d %b %H:%M")
    }
}

/// When a window resets, in the current local date band. Expired resets omit the time.
fn quota_reset(resets_at: u64, now: &jiff::Zoned) -> Option<String> {
    let Some(reset) = quota_timestamp(resets_at) else {
        return Some("Reset time unavailable".into());
    };
    let reset = reset.to_zoned(now.time_zone().clone());
    quota_reset_format(&reset, now).map(|format| format!("Resets {}", reset.strftime(format)))
}

#[cfg(test)]
thread_local! {
    static QUOTA_FORMATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn quota_text(
    provider: QuotaProvider,
    state: CodexQuotaState,
    observed_at: u64,
    window: Option<&QuotaWindow>,
    rebase: Option<QuotaRebaseAnchor>,
    now: Option<&jiff::Zoned>,
) -> QuotaText {
    #[cfg(test)]
    QUOTA_FORMATS.with(|calls| calls.set(calls.get() + 1));
    let (mut text, remaining_percent) = match state {
        CodexQuotaState::Fresh | CodexQuotaState::Stale => {
            let window = window.expect("EONW requires a quota window for fresh and stale states");
            (
                quota_window_text(window, observed_at),
                Some(window.remaining_percent),
            )
        }
        CodexQuotaState::Blocked => ("blocked".into(), None),
        CodexQuotaState::Unknown => ("unknown".into(), None),
    };
    if state == CodexQuotaState::Stale {
        text.push_str(" old");
    }
    let scope = window.and_then(|window| window.scope.as_deref());
    // A Google group is marked by the bar, which knows every selected group.
    let label = match scope.filter(|_| provider != QuotaProvider::Google) {
        Some(scope) => format!("{scope} {text}"),
        None => text.clone(),
    };
    let accessible_label = match scope {
        Some(scope) => format!("{} {scope} {text}", provider.name()),
        None => format!("{} {text}", provider.name()),
    };
    // Only fresh facts are judged; stale, blocked and unknown keep the neutral color.
    let pace = if state == CodexQuotaState::Fresh {
        window.and_then(|window| quota_pace(window, observed_at, rebase))
    } else {
        None
    };
    let name = provider.name();
    let mut description = format!(
        "{name} quota {}",
        match state {
            CodexQuotaState::Fresh => "state: fresh.",
            CodexQuotaState::Stale => "state: stale.",
            CodexQuotaState::Blocked => "permission: blocked.",
            CodexQuotaState::Unknown => "permission: unknown.",
        }
    );
    // Hover omits the chip's time position; Google repeats remaining share for its model-group readout.
    let mut tooltip = format!("{name} quota");
    if let Some(window) = window {
        let duration = quota_duration(window.duration_minutes);
        let scope = window.scope.as_ref().map_or_else(String::new, |scope| {
            if provider == QuotaProvider::Google {
                format!(" model group {scope}")
            } else {
                format!(" {scope}-only")
            }
        });
        let _ = write!(
            description,
            "{scope} {duration} window: {}% remaining; ",
            window.remaining_percent
        );
        tooltip = format!("{name}{scope} {duration} window");
        if provider == QuotaProvider::Google {
            let _ = write!(tooltip, "\n{}% remaining", window.remaining_percent);
        }
        if let Some(position) = quota_window_position(window, observed_at) {
            let _ = write!(description, "observed {position} into {duration}.");
        } else {
            description.push_str(if provider == QuotaProvider::Google {
                "Reset time unavailable."
            } else {
                "reset time unavailable."
            });
        }
        // Once the reset has passed, hover drops the pace, which looks ahead to it.
        let mut passed = false;
        match (window.resets_at, now) {
            (Some(reset), Some(now)) => match quota_reset(reset, now) {
                Some(line) => {
                    let _ = write!(tooltip, "\n{line}");
                    if provider == QuotaProvider::Google {
                        let _ = write!(description, " {line}.");
                    }
                }
                None => {
                    passed = true;
                    tooltip.push_str("\nHas reset since this reading");
                    if provider == QuotaProvider::Google {
                        description.push_str(" Has reset since this reading.");
                    }
                }
            },
            // Without a local time zone hover leaves the reset out, as the bar leaves out the
            // clock, rather than state it in UTC.
            (Some(_), None) => {
                if provider == QuotaProvider::Google {
                    tooltip.push_str("\nReset available; local time unavailable");
                    description.push_str(" Reset available; local time unavailable.");
                }
            }
            (None, _) => {
                tooltip.push_str("\nReset time unavailable");
            }
        }
        if let Some(pace) = pace {
            let line = match pace {
                QuotaPace::TooEarly => {
                    description.push_str(" Too early to judge pace.");
                    "Too early to judge pace".to_owned()
                }
                QuotaPace::Judged { .. } if window.remaining_percent == 0 => {
                    description.push_str(" Used up until reset.");
                    "Used up until reset".to_owned()
                }
                QuotaPace::Judged {
                    unused: unused @ 1..,
                    ..
                } => {
                    let _ = write!(description, " At this pace about {unused}% will go unused.");
                    format!("About {unused}% will go unused at this pace")
                }
                QuotaPace::Judged { shortfall, .. } if shortfall <= 0.0 => {
                    description.push_str(" At this pace it lasts until reset.");
                    "Lasts until reset at this pace".to_owned()
                }
                QuotaPace::Judged { shortfall, .. } => {
                    // State the shortfall to the nearest unit the window counts in (hours for
                    // day-long windows), and at least one.
                    let unit = if window.duration_minutes >= 24 * 60 {
                        60
                    } else {
                        1
                    };
                    let early = ((shortfall * window.duration_minutes as f32 / unit as f32).round()
                        as u64)
                        .max(1)
                        * unit;
                    let early = quota_minutes(early, window.duration_minutes);
                    let _ = write!(
                        description,
                        " At this pace it runs out about {early} before reset."
                    );
                    format!("Runs out about {early} before reset")
                }
            };
            if !passed {
                let _ = write!(tooltip, "\n{line}");
            }
        }
    }
    if provider == QuotaProvider::Google {
        let read = now
            .and_then(|now| {
                quota_timestamp(observed_at).map(|at| at.to_zoned(now.time_zone().clone()))
            })
            .map_or_else(
                || "Read time unavailable".into(),
                |read| format!("Read at {}", read.strftime("%Y-%m-%d %H:%M %:z")),
            );
        let _ = write!(tooltip, "\n{read}");
        let _ = write!(description, " {read}.");
        if state == CodexQuotaState::Fresh {
            tooltip.push_str("\nData is fresh");
        }
    }
    tooltip.push_str(match state {
        CodexQuotaState::Fresh => "",
        CodexQuotaState::Stale => "\nData is stale",
        CodexQuotaState::Blocked => "\nPermission blocked",
        CodexQuotaState::Unknown => "\nPermission unknown",
    });
    QuotaText {
        label,
        accessible_label,
        remaining_percent,
        pace,
        tooltip,
        description,
    }
}

fn pane_inset(metrics: CellMetrics) -> f32 {
    stack_inset(metrics).min(metrics.height / 4.0)
}

/// Insets chrome vertically only, keeping a frameless header fill off its neighbours.
pub(crate) fn pane_chrome_rect(rect: SceneRect, metrics: CellMetrics) -> SceneRect {
    let inset = pane_inset(metrics);
    SceneRect {
        top: rect.top + inset / 2.0,
        height: (rect.height - inset).max(0.0),
        ..rect
    }
}

impl WorkspaceScene {
    /// Apply the bar's painted band without changing a slot's horizontal fitting.
    pub(crate) fn bar_pill_rect(&self, rect: SceneRect, metrics: CellMetrics) -> SceneRect {
        let band = bar_pill_band(metrics, self.header.height, self.pane_viewport.top);
        SceneRect {
            top: band.start,
            height: band.end - band.start,
            ..rect
        }
    }

    /// The square that centres a header glyph's ink on the pills' band, in whole pixels,
    /// never wider than the button.
    pub(crate) fn control_glyph_rect(
        &self,
        control: &WorkspaceControl,
        metrics: CellMetrics,
    ) -> SceneRect {
        let band = self.bar_pill_rect(control.rect, metrics);
        let half = (control.centre - control.rect.left).min(control.rect.right() - control.centre);
        let side = band.height.round().min(half * 2.0).max(0.0);
        SceneRect {
            left: (control.centre - side / 2.0).round(),
            top: (band.top + (band.height - side) / 2.0).round(),
            width: side,
            height: side,
        }
    }

    /// Centre existing content and control shapes on the band without resizing them.
    pub(crate) fn bar_item_rect(&self, rect: SceneRect, metrics: CellMetrics) -> SceneRect {
        let band = self.bar_pill_rect(rect, metrics);
        SceneRect {
            top: band.top + (band.height - rect.height) / 2.0,
            ..rect
        }
    }

    /// Maximum shaped label width inside this surface's tab viewport.
    #[must_use]
    pub(crate) fn tab_text_width(size: PhysicalSize<u32>, metrics: CellMetrics) -> f32 {
        // Header widths depend only on the pill row, never on the header's extra inset.
        let tab_height = header_heights(metrics).0.min(size.height as f32);
        let edge = bar_edge(metrics, tab_height, tab_height);
        let (_, tab_viewport, _, _, _) =
            workspace_header_geometry(size, tab_height, metrics, 0.0, None, edge, &[], false);
        (tab_max_width(metrics, tab_viewport.width) - metrics.padding * 2.0)
            .max(0.0)
            .floor()
    }

    pub(crate) fn startup_split(snapshot: &Snapshot) -> Option<(usize, usize)> {
        let tab = snapshot.tabs.iter().find(|t| t.id == snapshot.active_tab)?;
        let count = tab.columns.len();
        if count < 2 || tab.selected_popup.is_some() {
            return None;
        }
        let selected = tab.selected_pane.as_ref()?;
        let slot = tab.columns.iter().position(|c| &c.expanded == selected)?;
        Some((count, slot))
    }

    pub(crate) fn startup_column_width(
        width: f32,
        sidebar: Sidebar,
        (count, slot): (usize, usize),
        metrics: CellMetrics,
    ) -> u32 {
        let left = sidebar_rect(sidebar, width, SceneRect::default(), metrics)
            .map_or(0.0, SceneRect::right);
        let content = width - left;
        let area = card_area(left, content, count, 0.0, 0.0, false, 0.0, metrics);
        let card = column_rects(area, content, count, metrics)
            .nth(slot)
            .unwrap();
        card.screen_size().width
    }

    /// Extra pixels around an initially requested terminal grid.
    #[must_use]
    pub fn initial_overhead(snapshot: &Snapshot, metrics: CellMetrics) -> (f32, f32) {
        let (tab_height, pane_height) = header_heights(metrics);
        // Cards sit inside the side gaps below the bar; the footer is their
        // bottom margin.
        let gap = card_gap(metrics);
        let sides = gap * 2.0;
        let above = ShortcutHintsScene::reserved_height(metrics)
            + tab_height
            + (gap - tab_inset(metrics, tab_height)).max(0.0)
            + bar_card_margin(metrics);
        if active_popup(snapshot).is_some() {
            (
                snapshot.geometry.side_margin * metrics.scale * 2.0 + sides,
                above
                    + snapshot.geometry.vertical_margin * metrics.scale * 2.0
                    + (title_rule_y(tab_height, pane_height) - tab_height)
                    + popup_title_gutter(metrics),
            )
        } else {
            let tab = snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == snapshot.active_tab)
                .expect("EONW validates the active tab");
            let panes = presented_panes(tab).len();
            let stack = if panes == 0 { 0.0 } else { stack_band(metrics) };
            (
                sides,
                above + stack + pane_height * panes as f32 + band_cap_space(metrics, panes),
            )
        }
    }
    #[must_use]
    pub fn from_snapshot(
        snapshot: &Snapshot,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        tab_scroll: impl Into<Option<f32>>,
        pane_scroll: impl Into<Option<f32>>,
        header_text: impl FnMut(HeaderText<'_>, &str) -> (String, f32),
    ) -> Self {
        Self::from_snapshot_with_bar(
            snapshot,
            EonBar::default(),
            size,
            metrics,
            tab_scroll,
            pane_scroll,
            header_text,
            None,
        )
    }

    #[must_use]
    #[expect(clippy::too_many_arguments, reason = "bar and viewport share scene")]
    pub fn from_snapshot_with_bar(
        snapshot: &Snapshot,
        bar: EonBar<'_>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        tab_scroll: impl Into<Option<f32>>,
        pane_scroll: impl Into<Option<f32>>,
        header_text: impl FnMut(HeaderText<'_>, &str) -> (String, f32),
        hints: Option<ShortcutHintsScene>,
    ) -> Self {
        Self::from_snapshot_with_zoom(
            snapshot,
            bar,
            size,
            metrics,
            tab_scroll,
            pane_scroll,
            header_text,
            hints,
            false,
            SidebarView::default(),
        )
    }

    /// Whether zoom is visible rather than refused or covered by a popup.
    #[must_use]
    pub fn zoom_visible(snapshot: &Snapshot, requested: bool) -> bool {
        requested
            && active_popup(snapshot).is_none()
            && snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == snapshot.active_tab)
                .is_some_and(|tab| tab.panes().nth(1).is_some())
    }

    /// The scene with `zoom` laying out only the selected pane, across every card, when the
    /// active tab has more than one pane and no popup covers it.
    #[must_use]
    #[expect(clippy::too_many_arguments, reason = "zoom shares layout geometry")]
    pub fn from_snapshot_with_zoom(
        snapshot: &Snapshot,
        bar: EonBar<'_>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        tab_scroll: impl Into<Option<f32>>,
        pane_scroll: impl Into<Option<f32>>,
        mut header_text: impl FnMut(HeaderText<'_>, &str) -> (String, f32),
        hints: Option<ShortcutHintsScene>,
        zoom: bool,
        sidebar_view: SidebarView<'_>,
    ) -> Self {
        let pane_scroll = pane_scroll.into();
        let width = size.width as f32;
        let height = size.height as f32;
        let pane_height = header_heights(metrics).1;
        let content_height = hints.as_ref().map_or(height, |hints| hints.rect.top);
        let active = &snapshot.tabs[snapshot
            .tabs
            .iter()
            .position(|tab| tab.id == snapshot.active_tab)
            .expect("EONW validates the active tab")];
        // Each column needs one padded cell below its first header.
        let minimum_height = minimum_terminal(metrics, metrics.height)
            + if active.columns.is_empty() {
                0.0
            } else {
                pane_height
            };
        let tab_height = header_height(metrics, height, content_height, minimum_height);
        let gap = tab_gap(metrics, tab_height);
        let inset = tab_inset(metrics, tab_height);
        // Every card shares this area; a popup uses all of it as one card. The area
        // follows the tab's columns whether or not a popup covers them, so toggling a popup
        // keeps the outer card edges: each column needs one padded cell below its first header.
        // A visible sidebar narrows it to the content area at its right.
        let cards = |left: f32| {
            card_area(
                left,
                width - left,
                active.columns.len().max(1),
                tab_height,
                content_height,
                hints.is_some(),
                minimum_height,
                metrics,
            )
        };
        let sidebar = sidebar_rect(snapshot.sidebar, width, cards(0.0), metrics);
        let pane_viewport = cards(sidebar.map_or(0.0, SceneRect::right));
        let pill_band = bar_pill_band(metrics, tab_height, pane_viewport.top);
        let edge = bar_edge(metrics, tab_height, pane_viewport.top);
        // The Eon icon is just shorter than the tab pills and its centre `edge` from the window's left
        // and top, as the close glyph's is from its right and top. What follows it starts as far
        // after it as it is from the window's left edge.
        let mut eon_icon = bar
            .icon
            .then(|| eon_icon_rect(pill_band.clone(), metrics.scale))
            .flatten();
        let start = eon_icon.map_or(inset, |icon| icon.right() + icon.left);
        // The workspace label fits its name to a tab's widest text and keeps its position whole.
        let mut workspace_label = bar_workspace(snapshot).map(|(name, position, count)| {
            let (suffix, suffix_width) = if count >= 2 {
                header_text(HeaderText::Fact, &format!(" {position}/{count}"))
            } else {
                (String::new(), 0.0)
            };
            let fit = (Self::tab_text_width(size, metrics) - suffix_width).max(0.0);
            let (fitted, name_width) = header_text(HeaderText::After(0, fit), name);
            WorkspaceNameLabel {
                rect: SceneRect {
                    left: start,
                    top: inset,
                    width: (name_width + suffix_width).ceil() + metrics.padding * 2.0,
                    height: (tab_height - inset * 2.0).max(0.0),
                },
                label: fitted + &suffix,
                accessible_label: format!("Session {name}, {position} of {count}"),
                tooltip: bar.workspace_picker.map(str::to_owned),
                badge: None,
            }
        });
        let mut lead = workspace_label.as_ref().map_or_else(
            || eon_icon.map_or(0.0, |_| start),
            |label| label.rect.right() + gap,
        );
        let google_markers = google_scope_markers(bar.items);
        let google_markers = &google_markers;
        let quota_cache = bar.quota_pace.map(|history| crate::lock(&history.rendered));
        let mut rendered = Vec::new();
        let mut text = |provider, state, observed_at, window: Option<&QuotaWindow>, rebase| {
            let build = || quota_text(provider, state, observed_at, window, rebase, bar.now);
            let Some(previous) = &quota_cache else {
                return build();
            };
            let observed = window.map_or(0, |_| observed_at);
            let key = (
                provider,
                state,
                observed,
                window.cloned(),
                rebase,
                quota_time(provider, window, bar.now),
            );
            if let Some((_, text)) = rendered.iter().find(|(cached, _)| *cached == key) {
                return QuotaText::clone(text);
            }
            let text = previous
                .iter()
                .find(|(cached, _)| *cached == key)
                .map(|(_, text)| text.clone())
                .unwrap_or_else(build);
            rendered.push((key, text.clone()));
            text
        };
        let quota_texts = bar
            .items
            .iter()
            .flat_map(|item| {
                let provider = match item {
                    BarItem::CodexQuota5h | BarItem::CodexQuota7d => QuotaProvider::Codex,
                    BarItem::ClaudeQuota5h
                    | BarItem::ClaudeQuota7d
                    | BarItem::ClaudeQuotaScoped => QuotaProvider::Claude,
                    BarItem::GoogleQuota { .. } => QuotaProvider::Google,
                    _ => return Vec::new(),
                };
                let Some((state, observed_at, windows)) = ordered_quota_windows(snapshot, provider)
                else {
                    return Vec::new();
                };
                if matches!(state, CodexQuotaState::Blocked | CodexQuotaState::Unknown) {
                    return if *item == BarItem::CodexQuota5h {
                        vec![(
                            item.clone(),
                            provider,
                            None,
                            text(provider, state, observed_at, None, None),
                            None,
                        )]
                    } else {
                        Vec::new()
                    };
                }
                windows
                    .into_iter()
                    .filter(|entry| {
                        item.selects(entry.window.scope.as_deref(), entry.window.duration_minutes)
                    })
                    .map(|entry| {
                        let rebase = bar.quota_pace.and_then(|history| {
                            history.rebase_for(&entry.key(provider), entry.window, observed_at)
                        });
                        let mut text =
                            text(provider, state, observed_at, Some(entry.window), rebase);
                        if provider == QuotaProvider::Google
                            && let Some((_, marker)) = google_markers
                                .iter()
                                .find(|(scope, _)| entry.window.scope.as_deref() == Some(*scope))
                        {
                            text.label = format!("{marker} {}", text.label);
                        }
                        (
                            item.clone(),
                            provider,
                            Some(entry.identity),
                            text,
                            entry.window.resets_at.and_then(quota_timestamp),
                        )
                    })
                    .collect()
            })
            .collect::<Vec<_>>();
        if let Some(mut cache) = quota_cache {
            *cache = rendered;
        }
        let mut quotas = quota_texts
            .into_iter()
            .map(|(item, provider, window, text, resets_at)| {
                let (label, width) = header_text(HeaderText::Fact, &text.label);
                let quota_padding = metrics.padding * 2.0
                    + tokens::chip_dot_reserve(metrics)
                    + metrics.font_size
                    + icon_gap(metrics);
                WorkspaceQuota {
                    item,
                    provider,
                    window,
                    rect: SceneRect {
                        width: width + quota_padding,
                        ..SceneRect::default()
                    },
                    logo: SceneRect::default(),
                    accessible_label: text.accessible_label,
                    label,
                    remaining_percent: text.remaining_percent,
                    pace: text.pace,
                    tooltip: text.tooltip,
                    description: text.description,
                    resets_at,
                }
            })
            .collect::<Vec<_>>();
        let quota_count = quotas.len();
        // A chip or reading before Shortcuts keeps the chips' own spacing from its glyph:
        // each capsule sits `chip_inset` inside its slot, and the glyph square inside its own.
        let chip_inset = tokens::chip_inset(metrics).min(tab_height / 4.0);
        let button = tab_row(metrics, tab_height);
        let circle = (pill_band.end - pill_band.start).round().min(button);
        let before_shortcuts = (chip_inset - (button - circle) / 2.0).max(0.0);
        let mut lock_width = if snapshot.input_locked {
            header_text(HeaderText::Fact, INPUT_LOCK_LABEL).1.ceil() + metrics.padding * 2.0
        } else {
            0.0
        };
        let geometry = loop {
            let requested = (!quotas.is_empty() || lock_width > 0.0).then(|| {
                quotas.iter().map(|quota| quota.rect.width).sum::<f32>()
                    + lock_width
                    + before_shortcuts
            });
            let geometry = workspace_header_geometry(
                size,
                tab_height,
                metrics,
                lead,
                requested,
                edge,
                &snapshot.entries,
                snapshot.input_locked,
            );
            if geometry.3.is_none() && !quotas.is_empty() {
                // The chip closest to the tabs yields first.
                quotas.remove(0);
                continue;
            }
            if (geometry.1.left == 0.0 || lock_width > 0.0 && geometry.3.is_none())
                && workspace_label.take().is_some()
            {
                lead = eon_icon.map_or(0.0, |_| start);
                continue;
            }
            if lock_width > 0.0 && geometry.3.is_none() {
                lock_width = 0.0;
                continue;
            }
            break geometry;
        };
        let (header, mut tab_viewport, mut drag_region, quota_rect, mut controls) = geometry;
        let mut spaced = !quotas.is_empty() || lock_width > 0.0;
        // Without room for the tabs' minimum after them, the label and the icon are dropped.
        let crowded = tab_viewport.left == 0.0;
        if crowded {
            workspace_label = None;
            eon_icon = None;
        }
        let window_menu =
            eon_icon
                .filter(|_| snapshot.running.is_some())
                .map(|icon| WorkspaceControl {
                    kind: WorkspaceHeaderControl::WindowMenu,
                    centre: icon.left + icon.width / 2.0,
                    label: WorkspaceHeaderControl::WindowMenu
                        .label(&snapshot.entries, snapshot.input_locked),
                    rect: SceneRect {
                        top: 0.0,
                        height: header.height,
                        ..icon
                    },
                });
        let mut left = quota_rect.map_or(0.0, |rect| rect.left + controls[0].rect.width);
        for quota in &mut quotas {
            quota.rect.left = left;
            quota.rect.height = tab_height;
            quota.logo = SceneRect {
                left: left + metrics.padding,
                top: (tab_height - metrics.font_size) / 2.0,
                width: metrics.font_size,
                height: metrics.font_size,
            };
            left = quota.rect.right();
        }
        let max_tab_width = tab_max_width(metrics, tab_viewport.width);
        let active_tab = snapshot
            .tabs
            .iter()
            .position(|tab| tab.id == snapshot.active_tab)
            .expect("EONW validates the active tab");
        let zoomed = Self::zoom_visible(snapshot, zoom);
        // Unlike tab badges, it shows with the sidebar, which lists only the shown workspace.
        if let Some(label) = &mut workspace_label
            && hidden_needs_input(snapshot)
        {
            label
                .accessible_label
                .push_str(", another session needs input");
            let pill = SceneRect {
                top: pill_band.start,
                height: pill_band.end - pill_band.start,
                ..label.rect
            };
            label.badge = TabBadge::corner(pill, metrics, gap).map(|rect| TabBadge {
                state: AttentionState::NeedsInput,
                dimmed: false,
                rect,
            });
        }
        for quota in &mut quotas {
            quota.logo.top =
                pill_band.start + (pill_band.end - pill_band.start - quota.logo.height) / 2.0;
        }
        let (sidebar_headings, sidebar_rows, sidebar_list, sidebar_scroll, sidebar_max_scroll) =
            sidebar.map_or_else(
                || (Vec::new(), Vec::new(), SceneRect::default(), 0.0, 0.0),
                |card| sidebar_contents(snapshot, card, metrics, sidebar_view, &mut header_text),
            );
        // Tabs follow the label's or the icon's gap, or else the bar's left inset.
        let mut tab_end = if workspace_label.is_some() || eon_icon.is_some() {
            tab_viewport.left
        } else {
            inset
        };
        let mut tabs: Vec<_> = snapshot
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let (mut label, mut accessible_label) =
                    tab_labels(index, snapshot.tabs.len(), &tab.directory);
                if tab.inert {
                    label.insert_str(0, "Saved · ");
                    accessible_label.push_str(", saved without a live terminal");
                }
                if zoomed && index == active_tab {
                    label.push(' ');
                    label.push_str(tokens::RESTORE_GLYPH);
                    accessible_label.push_str(", zoomed");
                }
                let (label, text_width) = header_text(HeaderText::Tab(&tab.id), &label);
                let tab_width = (text_width.ceil() + metrics.padding * 2.0)
                    .clamp((metrics.font_size * 4.0).min(max_tab_width), max_tab_width);
                let left = tab_end;
                tab_end = left + tab_width + gap;
                let rect = SceneRect {
                    left,
                    top: inset,
                    width: tab_width,
                    height: (tab_height - inset * 2.0).max(0.0),
                };
                // VEN-C21 badges show while the agent sidebar is not visible.
                let badge = TabBadge::of(tab).filter(|_| sidebar.is_none()).and_then(
                    |(state, word, dimmed)| {
                        accessible_label.push_str(", ");
                        accessible_label.push_str(word);
                        if dimmed {
                            accessible_label.push_str(", status stale");
                        }
                        Some(TabBadge {
                            state,
                            dimmed,
                            rect: TabBadge::corner(
                                SceneRect {
                                    top: pill_band.start,
                                    height: pill_band.end - pill_band.start,
                                    ..rect
                                },
                                metrics,
                                gap,
                            )?,
                        })
                    },
                );
                WorkspaceTab {
                    id: tab.id.clone(),
                    selected: index == active_tab,
                    rect,
                    label,
                    accessible_label,
                    badge,
                }
            })
            .collect();
        tab_viewport.width = tab_viewport.width.min(tab_end - tab_viewport.left);
        controls[0].centre += tab_viewport.right() - controls[0].rect.left;
        controls[0].rect.left = tab_viewport.right();
        drag_region.left = controls[0].rect.right();
        drag_region.width = (quotas.first().map_or_else(
            || {
                controls[1].rect.left
                    - if lock_width > 0.0 {
                        lock_width + before_shortcuts
                    } else {
                        0.0
                    }
            },
            |quota| quota.rect.left,
        ) - drag_region.left)
            .max(0.0);
        // Read-only labels take spare header space without shortening tabs, in this order, and
        // stop at the first that does not fit: GPU yields first, then disk, RAM and CPU use. The
        // readings also need every quota chip shown.
        let shown = |item| bar.items.contains(&item);
        let reading = |item| quotas.len() == quota_count && shown(item);
        let value_width = header_text(HeaderText::Reading, "100%").1;
        let mut labels = [
            bar.cpu.filter(|_| reading(BarItem::Cpu)).map(|cpu| {
                (
                    cpu.label.clone(),
                    cpu.tooltip.clone(),
                    cpu.description.clone(),
                    cpu.load,
                )
            }),
            bar.ram.filter(|_| reading(BarItem::Ram)).map(|ram| {
                (
                    ram.label.clone(),
                    ram.tooltip.clone(),
                    ram.description.clone(),
                    ram.load,
                )
            }),
            bar.disk.filter(|_| reading(BarItem::Disk)).map(|disk| {
                (
                    disk.label.clone(),
                    disk.tooltip.clone(),
                    disk.description.clone(),
                    disk.load,
                )
            }),
            bar.gpu.filter(|_| reading(BarItem::Gpu)).map(|gpu| {
                (
                    gpu.label.clone(),
                    gpu.tooltip.clone(),
                    gpu.description.clone(),
                    Load::Normal,
                )
            }),
        ]
        .map(|label| {
            label.map(|(label, tooltip, description, load)| WorkspaceLabel {
                rect: SceneRect {
                    width: metrics.font_size
                        + icon_gap(metrics)
                        + value_width
                        + metrics.padding * 2.0
                        + tokens::chip_dot_reserve(metrics),
                    height: tab_height,
                    ..SceneRect::default()
                },
                label,
                tooltip,
                description,
                load,
            })
        });
        // The first reading to show before Shortcuts also takes the space before its button,
        // unless a quota chip already took it.
        let mut fits = true;
        for label in &mut labels {
            let Some(width) = label.as_ref().map(|label| label.rect.width) else {
                continue;
            };
            let space = if spaced { 0.0 } else { before_shortcuts };
            fits &= width.is_finite()
                && width > 0.0
                && width + space + metrics.font_size * 4.0 <= drag_region.width;
            if fits {
                drag_region.width -= width + space;
                spaced = true;
            } else {
                *label = None;
            }
        }
        // Quota chips and labels sit in Eon's order between the drag region and Shortcuts; the
        // clock and the version label sit at the ends of the shortcut hints instead.
        let [cpu, ram, disk, gpu] = labels;
        let mut labels = [
            (BarItem::Cpu, cpu),
            (BarItem::Ram, ram),
            (BarItem::Disk, disk),
            (BarItem::Gpu, gpu),
        ];
        let mut left = drag_region.right();
        for item in bar.items {
            if let Some(label) = labels
                .iter_mut()
                .find_map(|(kind, label)| label.as_mut().filter(|_| kind == item))
            {
                label.rect.left = left;
                left = label.rect.right();
            } else {
                for quota in quotas.iter_mut().filter(|quota| quota.item == *item) {
                    quota.rect.left = left;
                    quota.logo.left = left + metrics.padding;
                    left = quota.rect.right();
                }
            }
        }
        let [(_, cpu), (_, ram), (_, disk), (_, gpu)] = labels;
        let input_lock = (lock_width > 0.0).then(|| {
            let bounds = SceneRect {
                left,
                width: lock_width,
                height: tab_height,
                ..SceneRect::default()
            };
            left = bounds.right();
            let chord = &snapshot.input_lock;
            (
                bounds,
                eon_workspace_protocol::shortcuts::display_chord(
                    eon_workspace_protocol::shortcuts::Platform::CURRENT,
                    chord.modifiers,
                    &chord.key,
                ),
            )
        });
        // Shortcuts' target reaches back over the gap, stopping at the last status item.
        let grow = if spaced { before_shortcuts } else { 0.0 };
        controls[1].centre += left + grow - controls[1].rect.left;
        controls[1].rect.left = left;
        controls[1].rect.width += grow;
        let (clock, version) = Self::hint_labels(hints.as_ref(), &bar);
        let tab_scroll_limit = (tab_end - tab_viewport.right()).max(0.0);
        let active = tabs[active_tab].rect;
        // Revealing the first tab never scrolls.
        let active_tab_scroll = if active_tab == 0 {
            0.0
        } else {
            (active.left - tab_viewport.left - (tab_viewport.width - active.width).max(0.0) / 2.0)
                .clamp(0.0, tab_scroll_limit)
        };
        let tab_scroll = tab_scroll.into().map_or(active_tab_scroll, |scroll| {
            if scroll.is_finite() {
                scroll.clamp(0.0, tab_scroll_limit)
            } else {
                0.0
            }
        });
        for tab in &mut tabs {
            tab.rect.left -= tab_scroll;
            if let Some(badge) = &mut tab.badge {
                badge.rect.left -= tab_scroll;
            }
        }
        let (edge_badges, tab_label_clip) = edge_badges(&tabs, tab_viewport, gap);
        let active = &snapshot.tabs[active_tab];
        let popup = active_popup(snapshot);
        let card_radius = tokens::card_radius(metrics);
        if popup.is_some() || active.columns.is_empty() {
            let horizontal_inset = (snapshot.geometry.side_margin * metrics.scale).min(
                (pane_viewport.width - minimum_terminal(metrics, metrics.width)).max(0.0) / 2.0,
            );
            let edge = if popup.is_some() {
                (popup_card_rect(pane_viewport, metrics).top - pane_viewport.top).max(0.0)
            } else {
                0.0
            };
            let vertical_inset = (snapshot.geometry.vertical_margin * metrics.scale).min(
                (pane_viewport.height - edge - minimum_terminal(metrics, metrics.height)).max(0.0)
                    / 2.0,
            );
            let title_gutter = if popup.is_some() {
                // Reserve the painted edge before the optional label gutter and margins.
                edge + popup_title_gutter(metrics).min(
                    (pane_viewport.height
                        - edge
                        - vertical_inset * 2.0
                        - metrics.padding * 2.0
                        - metrics.height)
                        .max(0.0),
                )
            } else {
                0.0
            };
            return Self {
                tabs,
                edge_badges,
                tab_label_clip,
                header,
                eon_icon,
                window_menu,
                workspace_label,
                drag_region,
                quotas,
                version,
                cpu,
                ram,
                disk,
                gpu,
                clock,
                input_lock,
                controls,
                hints,
                panes: Vec::new(),
                selected_column: 0,
                other_columns: Vec::new(),
                column_backgrounds: RefCell::default(),
                terminal: SceneRect {
                    left: pane_viewport.left + horizontal_inset,
                    top: pane_viewport.top + vertical_inset + title_gutter,
                    width: if popup.is_some() {
                        (pane_viewport.width - horizontal_inset * 2.0).max(0.0)
                    } else {
                        0.0
                    },
                    height: if popup.is_some() {
                        (pane_viewport.height - vertical_inset * 2.0 - title_gutter).max(0.0)
                    } else {
                        0.0
                    },
                },
                tab_viewport,
                pane_viewport,
                header_viewport: pane_viewport,
                stack_label: None,
                stack_close: None,
                chrome: pane_viewport,
                displayed_grid_bottoms: Vec::new(),
                sidebar,
                sidebar_headings,
                sidebar_rows,
                sidebar_list,
                sidebar_scroll,
                sidebar_max_scroll,
                card_radius,
                tab_scroll,
                pane_scroll: 0.0,
                tab_scroll_limit,
                pane_scroll_limit: 0.0,
                popup_label: popup.map(|popup| {
                    let label = popup.display_label(&snapshot.entries);
                    if let Some(reason) = popup.stopped_reason {
                        format!("{} · {label}", stopped_label(reason))
                    } else if popup.catalog_missing {
                        format!("Missing from catalog · {label}")
                    } else {
                        label.to_owned()
                    }
                }),
                popup_title: None,
                popup_hide: None,
                sidebar_hide: None,
                zoomed: false,
            }
            .with_heading_actions(metrics);
        }

        let active = &snapshot.tabs[active_tab];
        // Each column card's Stack tab takes the band at its top; headers scroll below it. On a
        // short window the band yields, whole, before the bar's inset and gaps do.
        let stack = Some(stack_band(metrics)).filter(|stack| {
            stack + pane_height + minimum_terminal(metrics, metrics.height) <= pane_viewport.height
        });
        let label = |index| stack.map(|_| stack_label(index, active.columns.len()));
        let stack = stack.unwrap_or(0.0);
        let header_viewport = SceneRect {
            top: pane_viewport.top + stack,
            height: pane_viewport.height - stack,
            ..pane_viewport
        };
        let pane_height = pane_height.min(header_viewport.height);
        let selected = active
            .selected_pane
            .as_ref()
            .expect("EONW validates the selected pane");
        let selected_column = active
            .columns
            .iter()
            .position(|column| column.expanded == *selected)
            .expect("EONW validates the selected pane");
        let count = active.columns.len();
        let content_width = width - sidebar.map_or(0.0, SceneRect::right);
        let maximum_terminal_height = (header_viewport.height - pane_height).max(0.0);
        let minimum_terminal_height =
            minimum_terminal(metrics, metrics.height).min(maximum_terminal_height);
        let mut selected_layout = None;
        let mut other_columns = Vec::with_capacity(count - 1);
        // Zoom gives the selected pane every card's width and only one title band.
        let slots = if zoomed { 1 } else { count };
        for ((index, column), chrome) in active
            .columns
            .iter()
            .enumerate()
            .skip(if zoomed { selected_column } else { 0 })
            .zip(column_rects(pane_viewport, content_width, slots, metrics))
        {
            let left = chrome.left;
            let column_width = chrome.width;
            let expanded = if zoomed {
                0
            } else {
                column
                    .panes
                    .iter()
                    .position(|pane| pane.id == column.expanded)
                    .expect("EONW validates the expanded pane")
            };
            // Reserve the same space for every expanded position to keep one terminal height.
            // A first pane uses the Stack band's rise and leaves the rest after its terminal.
            // The space yields before the last padded terminal row.
            let visible_panes = if zoomed { 1 } else { column.panes.len() };
            let title_rows = visible_panes as f32 * pane_height;
            let cap = band_cap_space(metrics, visible_panes)
                .min((header_viewport.height - title_rows - minimum_terminal_height).max(0.0));
            let cap_above = if expanded == 0 {
                first_band_clearance(metrics).min(cap)
            } else {
                cap
            };
            let cap_below = cap - cap_above;
            let pane_headers_height = title_rows + cap;
            let terminal_height = (header_viewport.height - pane_headers_height)
                .clamp(minimum_terminal_height, maximum_terminal_height);
            let pane_scroll_limit =
                (pane_headers_height + terminal_height - header_viewport.height).max(0.0);
            let expanded_scroll = (expanded as f32 * pane_height).clamp(0.0, pane_scroll_limit);
            // Only the selected column follows the user's header scroll; others reveal
            // their expanded pane.
            let column_scroll = if index == selected_column {
                pane_scroll.map_or(expanded_scroll, |scroll| {
                    if scroll.is_finite() {
                        scroll.clamp(0.0, pane_scroll_limit)
                    } else {
                        0.0
                    }
                })
            } else {
                expanded_scroll
            };
            let panes = column
                .panes
                .iter()
                .filter(|pane| !zoomed || pane.id == *selected)
                .enumerate()
                .map(|(position, pane)| {
                    let label = pane.stopped_reason.map_or_else(
                        || pane.label.clone(),
                        |reason| format!("{} · {}", stopped_label(reason), pane.label),
                    );
                    let rect = SceneRect {
                        left,
                        top: header_viewport.top
                            + position as f32 * pane_height
                            + if position >= expanded { cap_above } else { 0.0 }
                            + if position > expanded {
                                terminal_height + cap_below
                            } else {
                                0.0
                            }
                            - column_scroll,
                        width: column_width,
                        height: pane_height,
                    };
                    let button = pane_height;
                    let actions = (rect.width >= button * 2.0 + metrics.padding * 4.0
                        && rect.left >= header_viewport.left
                        && rect.right() <= header_viewport.right()
                        && rect.top >= header_viewport.top
                        && rect.bottom() <= header_viewport.bottom())
                    .then(|| {
                        let left = rect.right() - inner_inset(metrics) - button * 2.0;
                        std::array::from_fn(|index| SceneRect {
                            left: left + button * index as f32,
                            top: rect.top,
                            width: button,
                            height: button,
                        })
                    });
                    WorkspacePane {
                        id: pane.id.clone(),
                        live: pane.live,
                        selected: position == expanded,
                        rect,
                        actions,
                        show_actions: pane.id == *selected || column.panes.len() == 1,
                        zoom_enabled: active.panes().nth(1).is_some(),
                        label,
                    }
                })
                .collect::<Vec<_>>();
            let terminal = SceneRect {
                left,
                top: header_viewport.top + (expanded + 1) as f32 * pane_height + cap_above
                    - column_scroll,
                width: column_width,
                height: terminal_height,
            };
            if index == selected_column {
                selected_layout = Some((panes, terminal, chrome, column_scroll, pane_scroll_limit));
            } else {
                other_columns.push(WorkspaceColumn {
                    index,
                    panes,
                    terminal,
                    chrome,
                    stack_label: label(index),
                    stack_close: None,
                });
            }
        }
        let (panes, terminal, chrome, pane_scroll, pane_scroll_limit) =
            selected_layout.expect("the selected column is laid out");
        let stack_label = label(selected_column);

        Self {
            tabs,
            edge_badges,
            tab_label_clip,
            header,
            eon_icon,
            window_menu,
            workspace_label,
            drag_region,
            quotas,
            version,
            cpu,
            ram,
            disk,
            gpu,
            clock,
            input_lock,
            controls,
            hints,
            panes,
            terminal,
            selected_column,
            stack_label,
            stack_close: None,
            other_columns,
            column_backgrounds: RefCell::default(),
            tab_viewport,
            pane_viewport,
            header_viewport,
            chrome,
            displayed_grid_bottoms: Vec::new(),
            sidebar,
            sidebar_headings,
            sidebar_rows,
            sidebar_list,
            sidebar_scroll,
            sidebar_max_scroll,
            card_radius,
            tab_scroll,
            pane_scroll,
            tab_scroll_limit,
            pane_scroll_limit,
            popup_label: None,
            popup_title: None,
            popup_hide: None,
            sidebar_hide: None,
            zoomed,
        }
        .with_heading_actions(metrics)
    }

    /// Places each heading's button at the right of its title row, as a pane's buttons sit.
    fn with_heading_actions(mut self, metrics: CellMetrics) -> Self {
        let button = chrome_title_metrics(metrics).text_height;
        let target = |row: SceneRect| {
            (row.width >= button + metrics.padding * 4.0).then(|| SceneRect {
                left: row.right() - inner_inset(metrics) - button,
                top: row.top,
                width: button,
                height: button,
            })
        };
        self.popup_title = self.fit_popup_title_row(metrics);
        self.popup_hide = self.popup_title.and_then(target);
        self.sidebar_hide = self.sidebar_title_row(metrics).and_then(target);
        // A Stack's Close shows with its label while every column is laid out, on a card whose
        // top edge runs through the title row.
        let stack = |scene: &Self, chrome: SceneRect, labelled: bool| {
            let row = SceneRect {
                height: button,
                ..chrome
            };
            (labelled
                && !scene.zoomed
                && scene.card_rect(chrome, metrics, 0.0).top == title_rule_y(row.top, row.height))
            .then(|| target(row))
            .flatten()
        };
        self.stack_close = stack(&self, self.chrome, self.stack_label.is_some());
        let others = self
            .other_columns
            .iter()
            .map(|column| stack(&self, column.chrome, column.stack_label.is_some()))
            .collect::<Vec<_>>();
        for (column, close) in self.other_columns.iter_mut().zip(others) {
            column.stack_close = close;
        }
        self
    }

    /// The popup's title row, while its card's top edge runs through it and its terminal
    /// leaves it clear.
    pub(crate) fn popup_title_row(&self) -> Option<SceneRect> {
        self.popup_title
    }

    fn fit_popup_title_row(&self, metrics: CellMetrics) -> Option<SceneRect> {
        self.popup_label.as_ref()?;
        let terminal = self.visible_terminal()?;
        let row = SceneRect {
            height: chrome_title_metrics(metrics).text_height,
            ..self.chrome
        };
        if terminal.top + metrics.padding < row.bottom()
            || terminal.height < metrics.padding * 2.0 + metrics.height
            || terminal.width < metrics.padding * 2.0 + metrics.width * 4.0
            || popup_card_rect(self.chrome, metrics).top != title_rule_y(row.top, row.height)
        {
            return None;
        }
        Some(row)
    }

    /// Rounds, by edges, every rect both a hosted build's outlines and Rune's heading controls
    /// read, after the scene decided what shows (eon-yp6vg.12 G1, G2).
    pub(crate) fn snap_heading_geometry(&mut self, snap: impl Fn(SceneRect) -> SceneRect) {
        let panes = |panes: &mut Vec<WorkspacePane>| {
            for pane in panes {
                pane.rect = snap(pane.rect);
                pane.actions = pane.actions.map(|actions| actions.map(&snap));
            }
        };
        panes(&mut self.panes);
        for column in &mut self.other_columns {
            panes(&mut column.panes);
            column.chrome = snap(column.chrome);
            column.stack_close = column.stack_close.map(&snap);
        }
        self.chrome = snap(self.chrome);
        for rect in [
            &mut self.stack_close,
            &mut self.popup_title,
            &mut self.popup_hide,
            &mut self.sidebar_hide,
        ] {
            *rect = rect.map(&snap);
        }
    }

    /// The Agents heading's title row, while the sidebar's card's top edge runs through it.
    fn sidebar_title_row(&self, metrics: CellMetrics) -> Option<SceneRect> {
        let area = self.sidebar_area()?;
        let row = SceneRect {
            height: chrome_title_metrics(metrics).text_height,
            ..area
        };
        // A card's top edge does not depend on its stroke.
        (self.card_rect(area, metrics, 0.0).top == title_rule_y(row.top, row.height)).then_some(row)
    }

    /// A heading's button, while it shows.
    #[must_use]
    pub fn heading_action(&self, action: HeadingAction) -> Option<SceneRect> {
        match action {
            HeadingAction::HidePopup => self.popup_hide,
            HeadingAction::HideSidebar => self.sidebar_hide,
            HeadingAction::CloseStack(index) if index == self.selected_column => self.stack_close,
            HeadingAction::CloseStack(index) => self
                .other_columns
                .iter()
                .find(|column| column.index == index)
                .and_then(|column| column.stack_close),
        }
    }

    /// Every heading button that shows: the popup's, the sidebar's, then each Stack's from
    /// left to right.
    pub fn heading_actions(&self) -> impl Iterator<Item = HeadingAction> + '_ {
        [HeadingAction::HidePopup, HeadingAction::HideSidebar]
            .into_iter()
            .chain((0..MAX_COLUMNS).map(HeadingAction::CloseStack))
            .filter(|action| self.heading_action(*action).is_some())
    }

    /// The hover and accessible label of a heading's button.
    #[must_use]
    pub fn heading_action_label(&self, action: HeadingAction) -> String {
        match action {
            HeadingAction::HidePopup => {
                format!(
                    "Hide popup {}",
                    self.popup_label.as_deref().unwrap_or_default()
                )
            }
            HeadingAction::HideSidebar => "Hide agent sidebar".into(),
            HeadingAction::CloseStack(index) => format!(
                "Close {}",
                if index == self.selected_column {
                    self.stack_label.as_deref()
                } else {
                    self.other_columns
                        .iter()
                        .find(|column| column.index == index)
                        .and_then(|column| column.stack_label.as_deref())
                }
                .unwrap_or("Stack")
            ),
        }
    }

    /// The agent sidebar's card while it is visible: `snapshot.sidebar` is `Open` and the window
    /// is wide enough.
    #[must_use]
    pub fn sidebar(&self) -> Option<SceneRect> {
        self.sidebar
    }

    #[must_use]
    pub fn sidebar_scroll(&self) -> f32 {
        self.sidebar_scroll
    }

    #[must_use]
    pub fn sidebar_max_scroll(&self) -> f32 {
        self.sidebar_max_scroll
    }

    /// Reveal only on a navigation request; focus styling alone never moves the viewport.
    #[must_use]
    pub fn sidebar_reveal_scroll(&self, target: &str) -> f32 {
        self.sidebar_row(target).map_or(self.sidebar_scroll, |row| {
            row.reveal_scroll(
                self.sidebar_list,
                self.sidebar_scroll,
                self.sidebar_max_scroll,
            )
        })
    }

    /// Keep the first surviving visible row at its old displacement, then nearby survivors.
    #[must_use]
    pub fn sidebar_preserved_scroll(&self, previous: &Self) -> f32 {
        if previous.sidebar_scroll == 0.0 {
            return 0.0;
        }
        let first = previous
            .sidebar_rows
            .iter()
            .position(|row| row.rect.bottom() > previous.sidebar_list.top)
            .unwrap_or(previous.sidebar_rows.len());
        previous.sidebar_rows[first..]
            .iter()
            .chain(previous.sidebar_rows[..first].iter().rev())
            .find_map(|old| {
                self.sidebar_row(&old.target).map(|row| {
                    let delta = (row.rect.top - self.sidebar_list.top)
                        - (old.rect.top - previous.sidebar_list.top);
                    (self.sidebar_scroll + delta).clamp(0.0, self.sidebar_max_scroll)
                })
            })
            .unwrap_or(self.sidebar_scroll)
    }

    pub(crate) fn set_sidebar_scroll(&mut self, scroll: f32) {
        shift_sidebar(
            &mut self.sidebar_headings,
            &mut self.sidebar_rows,
            self.sidebar_scroll - scroll,
        );
        self.sidebar_scroll = scroll;
    }

    /// A gutter outside row fills/outlines, between the list's edge and the card border.
    pub(crate) fn sidebar_scroll_track(
        &self,
        metrics: CellMetrics,
        stroke: f32,
    ) -> Option<SceneRect> {
        let card = self.sidebar?;
        if self.sidebar_max_scroll <= 0.0 || self.sidebar_list.height <= 0.0 {
            return None;
        }
        let left = self.sidebar_list.right() + 1.0;
        let right = card.right() - stroke;
        let width = (metrics.scale * 2.0).min((right - left) / 2.0);
        if width <= 0.0 {
            return None;
        }
        Some(SceneRect {
            left: left + (right - left - width) / 2.0,
            top: self.sidebar_list.top,
            width,
            height: self.sidebar_list.height,
        })
    }

    /// The sidebar's title layout and clipping include the area above its painted top edge.
    pub(crate) fn sidebar_area(&self) -> Option<SceneRect> {
        self.sidebar.map(|sidebar| SceneRect {
            left: sidebar.left,
            width: sidebar.width,
            ..self.pane_viewport
        })
    }

    /// Whether a visible sidebar shows its empty state: no tab has attention.
    pub(crate) fn sidebar_empty(&self) -> bool {
        self.sidebar.is_some() && self.sidebar_rows.is_empty()
    }

    /// The visible sidebar's rows in tab and terminal order.
    #[must_use]
    pub fn sidebar_rows(&self) -> &[SidebarRow] {
        &self.sidebar_rows
    }

    /// The row whose target is `target`.
    #[must_use]
    pub fn sidebar_row(&self, target: &str) -> Option<&SidebarRow> {
        self.sidebar_rows.iter().find(|row| row.target == target)
    }

    pub(crate) fn set_hints(&mut self, hints: Option<ShortcutHintsScene>, bar: &EonBar<'_>) {
        (self.clock, self.version) = Self::hint_labels(hints.as_ref(), bar);
        self.hints = hints;
    }

    fn hint_labels(
        hints: Option<&ShortcutHintsScene>,
        bar: &EonBar<'_>,
    ) -> (Option<WorkspaceLabel>, Option<WorkspaceLabel>) {
        let clock = hints
            .and_then(|hints| hints.clock)
            .zip(bar.clock)
            .map(|(rect, clock)| WorkspaceLabel {
                rect,
                label: clock.label.clone(),
                tooltip: clock.tooltip.clone(),
                description: clock.description.clone(),
                load: Load::Normal,
            });
        let version =
            hints
                .and_then(|hints| hints.version)
                .zip(bar.version)
                .map(|(rect, version)| WorkspaceLabel {
                    rect,
                    label: bar.release_stage.version_label(version),
                    tooltip: bar.release_stage.version_name(version),
                    description: String::new(),
                    load: Load::Normal,
                });
        (clock, version)
    }

    pub(crate) fn quota_reset_wait(&self, now: &jiff::Zoned) -> Option<std::time::Duration> {
        let current = now.timestamp();
        self.quotas
            .iter()
            .filter_map(|quota| quota.resets_at)
            .filter(|reset| *reset > current)
            .map(|reset| {
                let date = reset.to_zoned(now.time_zone().clone()).date();
                let first = date.saturating_sub(jiff::Span::new().days(6));
                let boundary = if now.date() < first { first } else { date };
                boundary
                    .to_zoned(now.time_zone().clone())
                    .ok()
                    .map(|time| time.timestamp())
                    .filter(|at| *at > current)
                    .map_or(reset, |at| reset.min(at))
            })
            .min()?
            .duration_since(current)
            .try_into()
            .ok()
    }

    /// Milliseconds until a row's age next changes its label.
    #[must_use]
    pub fn sidebar_age_wait(&self) -> Option<u64> {
        self.sidebar_rows
            .iter()
            .filter_map(|row| row.age)
            .map(age_wait)
            .min()
    }

    /// The width the cards share: the window right of a visible sidebar.
    #[must_use]
    pub fn content_width(&self, window: f32) -> f32 {
        window - self.sidebar.map_or(0.0, SceneRect::right)
    }

    /// Corner radius of every pane and popup card.
    pub(crate) fn card_radius(&self) -> f32 {
        self.card_radius
    }

    /// A laid-out header's semantic action and whether it can be activated.
    #[must_use]
    pub fn pane_action(&self, id: &str, action: PaneHeaderAction) -> Option<(SceneRect, bool)> {
        if self.popup_label.is_some() {
            return None;
        }
        let pane = self
            .column_panes()
            .flat_map(|(panes, _)| panes)
            .find(|pane| pane.id == id)?;
        let rect = pane.actions?[action.index()];
        Some((rect, action != PaneHeaderAction::Zoom || pane.zoom_enabled))
    }

    /// The sole pane while window-local zoom is visible.
    #[must_use]
    pub fn zoomed_pane(&self) -> Option<&WorkspacePane> {
        self.panes.first().filter(|_| self.zoomed)
    }

    /// Each column card's allocated area, Stack label while its band shows, headers, and
    /// position among the tab's columns from the left: the selected column's first, then the
    /// others in order, as card backdrops and title tabs list them. A card's place in this
    /// list is therefore not its column's position. Without columns the selected slot is empty.
    pub(crate) fn column_cards(
        &self,
    ) -> impl Iterator<Item = (SceneRect, Option<&str>, &[WorkspacePane], usize)> + '_ {
        std::iter::once((
            self.chrome,
            self.stack_label.as_deref(),
            self.panes.as_slice(),
            self.selected_column,
        ))
        .chain(self.other_columns.iter().map(|column| {
            (
                column.chrome,
                column.stack_label.as_deref(),
                column.panes.as_slice(),
                column.index,
            )
        }))
    }

    /// Every laid-out column's headers left to right, each flagged when it is the selected
    /// column.
    pub fn column_panes(&self) -> impl Iterator<Item = (&[WorkspacePane], bool)> {
        let selected = (!self.panes.is_empty()).then(|| {
            self.other_columns
                .iter()
                .filter(|column| column.index < self.selected_column)
                .count()
        });
        let mut others = self.other_columns.iter();
        (0..self.other_columns.len() + usize::from(selected.is_some())).map(move |index| {
            if Some(index) == selected {
                (self.panes.as_slice(), true)
            } else {
                (
                    others
                        .next()
                        .expect("other columns fill every remaining position")
                        .panes
                        .as_slice(),
                    false,
                )
            }
        })
    }

    #[must_use]
    pub fn hit_test(&self, x: f32, y: f32) -> Option<WorkspaceHit<'_>> {
        if let Some(chrome) = self.chrome_hit(x, y) {
            return Some(chrome);
        }
        for column in &self.other_columns {
            if column
                .terminal
                .intersection(self.header_viewport)
                .is_some_and(|rect| rect.contains(x, y))
                && let Some(pane) = column.panes.iter().find(|pane| pane.selected)
            {
                return Some(WorkspaceHit::ColumnTerminal(&pane.id));
            }
        }
        self.visible_terminal()
            .filter(|rect| rect.contains(x, y))
            .map(|_| WorkspaceHit::Terminal)
    }

    pub(crate) fn chrome_hit(&self, x: f32, y: f32) -> Option<WorkspaceHit<'_>> {
        if let Some(control) = &self.window_menu
            && control.rect.contains(x, y)
        {
            return Some(WorkspaceHit::Control(control.kind));
        }
        for tab in &self.tabs {
            if tab
                .rect
                .intersection(self.tab_viewport)
                .is_some_and(|rect| rect.contains(x, y))
            {
                return Some(WorkspaceHit::Tab(&tab.id));
            }
        }
        if self
            .workspace_label
            .as_ref()
            .is_some_and(|label| label.tooltip.is_some() && label.rect.contains(x, y))
        {
            return Some(WorkspaceHit::WorkspaceLabel);
        }
        for control in &self.controls {
            if control.rect.contains(x, y) {
                return Some(WorkspaceHit::Control(control.kind));
            }
        }
        if let Some(index) = self
            .quotas
            .iter()
            .position(|quota| quota.rect.contains(x, y))
        {
            return Some(WorkspaceHit::Quota(index));
        }
        if self
            .version
            .as_ref()
            .is_some_and(|version| version.rect.contains(x, y))
        {
            return Some(WorkspaceHit::Version);
        }
        if self.cpu.as_ref().is_some_and(|cpu| cpu.rect.contains(x, y)) {
            return Some(WorkspaceHit::Cpu);
        }
        if self.gpu.as_ref().is_some_and(|gpu| gpu.rect.contains(x, y)) {
            return Some(WorkspaceHit::Gpu);
        }
        if self.ram.as_ref().is_some_and(|ram| ram.rect.contains(x, y)) {
            return Some(WorkspaceHit::Ram);
        }
        if self
            .disk
            .as_ref()
            .is_some_and(|disk| disk.rect.contains(x, y))
        {
            return Some(WorkspaceHit::Disk);
        }
        if self
            .clock
            .as_ref()
            .is_some_and(|clock| clock.rect.contains(x, y))
        {
            return Some(WorkspaceHit::Clock);
        }
        if self.drag_region.contains(x, y) {
            return Some(WorkspaceHit::Drag);
        }
        if let Some(index) = self.hints.as_ref().and_then(|hints| {
            hints
                .groups
                .iter()
                .position(|group| group.hover.contains(x, y))
        }) {
            return Some(WorkspaceHit::HintGroup(index));
        }
        for action in self.heading_actions() {
            if self
                .heading_action(action)
                .is_some_and(|target| target.contains(x, y))
            {
                return Some(WorkspaceHit::HeadingAction(action));
            }
        }
        if let Some(row) = self.sidebar_rows.iter().find(|row| {
            row.rect
                .intersection(self.sidebar_list)
                .is_some_and(|rect| rect.contains(x, y))
        }) {
            return Some(WorkspaceHit::SidebarRow(&row.target));
        }
        for (panes, _) in self.column_panes() {
            for pane in panes {
                if pane
                    .rect
                    .intersection(self.header_viewport)
                    .is_some_and(|rect| rect.contains(x, y))
                {
                    if let Some(actions) = pane.visible_actions() {
                        for action in PaneHeaderAction::ALL {
                            if actions[action.index()].contains(x, y) {
                                return Some(WorkspaceHit::PaneAction(&pane.id, action));
                            }
                        }
                    }
                    return Some(WorkspaceHit::Pane(&pane.id));
                }
            }
        }
        None
    }

    /// Whether `kind` shows and takes input.
    #[must_use]
    pub fn has_control(&self, kind: WorkspaceHeaderControl) -> bool {
        if kind == WorkspaceHeaderControl::WindowMenu {
            return self.window_menu.is_some();
        }
        self.controls
            .iter()
            .any(|control| control.kind == kind && control.rect.width > 0.0)
    }

    pub(crate) fn header_controls(&self) -> impl Iterator<Item = &WorkspaceControl> + '_ {
        self.window_menu.iter().chain(self.controls.iter())
    }

    pub(crate) fn with_displayed_grids(
        &self,
        metrics: CellMetrics,
        grids: impl Iterator<Item = (SceneRect, SceneRect)>,
    ) -> Cow<'_, Self> {
        let displayed_grid_bottoms = grids
            .filter_map(|(terminal, grid)| {
                // Layout clipping bounds visible retained cells; card clipping must not hide a collision.
                let grid = grid
                    .intersection(terminal)?
                    .intersection(self.header_viewport)?;
                self.grid_bottom(terminal, metrics)
                    .is_none_or(|requested| grid.bottom() > requested)
                    .then_some((terminal, grid.bottom()))
            })
            .collect::<Vec<_>>();
        if displayed_grid_bottoms.is_empty() {
            Cow::Borrowed(self)
        } else {
            let mut paint = self.clone();
            paint.displayed_grid_bottoms = displayed_grid_bottoms;
            Cow::Owned(paint)
        }
    }

    pub(crate) fn grid_bottom(&self, terminal: SceneRect, metrics: CellMetrics) -> Option<f32> {
        metrics
            .surface_size(terminal.screen_size())
            .map(|size| metrics.grid_rect(terminal, size.cols, size.rows).bottom())
            .into_iter()
            .chain(
                self.displayed_grid_bottoms
                    .iter()
                    .filter(|(area, _)| *area == terminal)
                    .map(|(_, bottom)| *bottom),
            )
            .reduce(f32::max)
    }

    /// Column and sidebar paint share one bottom, clear of every visible column's grid.
    pub(crate) fn card_rect(
        &self,
        allocated: SceneRect,
        metrics: CellMetrics,
        stroke_width: f32,
    ) -> SceneRect {
        let title_height = chrome_title_metrics(metrics)
            .text_height
            .min(allocated.height);
        let top = title_rule_y(allocated.top, title_height)
            .max(allocated.top)
            .min(allocated.bottom());
        let grid_bottom = std::iter::once(self.terminal)
            .chain(self.other_columns.iter().map(|column| column.terminal))
            .filter(|terminal| terminal.intersection(self.header_viewport).is_some())
            .filter_map(|terminal| self.grid_bottom(terminal, metrics))
            .reduce(f32::max);
        let bottom = painted_bottom(allocated.bottom(), metrics, stroke_width, grid_bottom)
            .min(allocated.bottom());
        SceneRect {
            top,
            height: (bottom - top).max(0.0),
            ..allocated
        }
    }

    /// Paint geometry is separate from terminal layout, input and accessibility bounds.
    pub(crate) fn card_fill(
        &self,
        allocated: SceneRect,
        metrics: CellMetrics,
        stroke_width: f32,
    ) -> CardFill {
        let bounds = if self.popup_label.is_some() {
            // The popup keeps its own top edge but ends where column and sidebar cards end.
            let card = popup_card_rect(allocated, metrics);
            let bottom = self
                .card_rect(allocated, metrics, stroke_width)
                .bottom()
                .max(card.top);
            SceneRect {
                height: bottom - card.top,
                ..card
            }
        } else {
            self.card_rect(allocated, metrics, stroke_width)
        };
        CardFill {
            bounds,
            radius: self.card_radius,
        }
    }

    /// The selected terminal's on-screen part: terminals scroll below the columns' Stack band.
    #[must_use]
    pub fn visible_terminal(&self) -> Option<SceneRect> {
        self.terminal.intersection(self.header_viewport)
    }

    #[must_use]
    pub fn popup_label(&self) -> Option<&str> {
        self.popup_label.as_deref()
    }

    #[must_use]
    pub fn tab_scroll_limit(&self) -> f32 {
        self.tab_scroll_limit
    }

    #[must_use]
    pub fn pane_scroll_limit(&self) -> f32 {
        self.pane_scroll_limit
    }

    #[must_use]
    pub fn tab_scroll(&self) -> f32 {
        self.tab_scroll
    }

    #[must_use]
    pub fn pane_scroll(&self) -> f32 {
        self.pane_scroll
    }
}

/// Renderer-ready color with no protocol-relative palette reference left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<Rgb> for Color {
    fn from(value: Rgb) -> Self {
        Self {
            r: value.r,
            g: value.g,
            b: value.b,
        }
    }
}

/// Resolved draw style for one canonical Orbit cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawStyle {
    pub foreground: Color,
    pub background: Color,
    pub underline_color: Color,
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub blink: bool,
    pub invisible: bool,
    pub strikethrough: bool,
    pub overline: bool,
    pub selected: bool,
    pub background_is_default: bool,
    pub protected: bool,
    pub underline: Underline,
}

impl DrawStyle {
    pub(crate) fn foreground_visible(self, blink_visible: bool) -> bool {
        !self.invisible && (blink_visible || !self.blink)
    }

    pub(crate) fn foreground_alpha(self) -> u8 {
        if self.faint { 150 } else { 255 }
    }
}

/// One exact grid cell after palette and inverse-color resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawCell {
    pub width: CellWidth,
    pub text: String,
    pub hyperlink: String,
    pub style: DrawStyle,
}

/// One deterministic row of draw cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawRow {
    pub wrapped: bool,
    pub wrap_continuation: bool,
    pub cells: Vec<DrawCell>,
}

/// A contiguous visible row span, borrowing Orbit's exact target or owning a
/// target detected in plain text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink<'a> {
    pub row: u16,
    pub column: u16,
    pub columns: u16,
    pub uri: Cow<'a, str>,
}

impl Hyperlink<'_> {
    #[must_use]
    pub fn rect(&self, origin: SceneRect, metrics: CellMetrics) -> SceneRect {
        SceneRect {
            left: origin.left + metrics.padding + f32::from(self.column) * metrics.width,
            top: origin.top + metrics.padding + f32::from(self.row) * metrics.height,
            width: f32::from(self.columns) * metrics.width,
            height: metrics.height,
        }
    }

    #[must_use]
    pub fn contains(&self, row: u16, column: u16) -> bool {
        self.row == row && (self.column..self.column + self.columns).contains(&column)
    }
}

fn is_uri_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte)
}

/// Accept any bounded link target without control characters for copying.
pub fn validate_copy_uri(uri: &str) -> std::result::Result<(), &'static str> {
    if uri.is_empty() || uri.len() > MAX_LINK_BYTES {
        Err("Link target must contain 1–4096 bytes.")
    } else if uri.chars().any(char::is_control) {
        Err("Link target contains control characters.")
    } else {
        Ok(())
    }
}

/// Accept only an ASCII HTTP/HTTPS URI with a host and no credentials for opening.
pub fn validate_open_uri(uri: &str) -> std::result::Result<(), &'static str> {
    validate_copy_uri(uri)?;
    let malformed =
        "Cannot open this link: expected an ASCII HTTP/HTTPS URI with a host and no credentials.";
    let (scheme, rest) = uri.split_once(':').ok_or(malformed)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err("Only HTTP and HTTPS links can be opened. Copy other targets explicitly.");
    }
    let rest = rest.strip_prefix("//").ok_or(malformed)?;
    // A deliberately narrow serialized-URI policy, not URL discovery or normalization.
    let bytes = uri.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        if !is_uri_byte(byte) {
            return Err(malformed);
        }
        if byte == b'%'
            && !bytes
                .get(i + 1..i + 3)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        {
            return Err("Link target contains an invalid percent escape.");
        }
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = if let Some(ipv6) = authority.strip_prefix('[') {
        let (host, suffix) = ipv6.split_once(']').ok_or(malformed)?;
        host.parse::<std::net::Ipv6Addr>().map_err(|_| malformed)?;
        (host, suffix)
    } else {
        let (host, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        if !host
            .strip_suffix('.')
            .unwrap_or(host)
            .split('.')
            .all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            || host.len() > 253
        {
            return Err(malformed);
        }
        (host, port)
    };
    if host.is_empty()
        || (!port.is_empty()
            && !port.strip_prefix(':').is_some_and(|port| {
                !port.is_empty()
                    && port.bytes().all(|c| c.is_ascii_digit())
                    && port.parse::<u16>().is_ok()
            }))
    {
        return Err(malformed);
    }
    Ok(())
}

/// Whether an `http://` or `https://` that does not continue a word starts at `i`.
fn uri_starts_at(text: &[u8], i: usize) -> bool {
    (i == 0 || !text[i - 1].is_ascii_alphanumeric())
        && [&b"http://"[..], b"https://"].iter().any(|scheme| {
            text.get(i..i + scheme.len())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(scheme))
        })
}

/// The length of a bare loopback host and port starting at `i`: `localhost` in any case,
/// `127.0.0.1` or `[::1]`, then `:` and a port from 1 to 65535 without a leading zero, neither
/// continuing a word, host, address or URL nor running on into one.
fn local_host_len(text: &[u8], i: usize) -> Option<usize> {
    if i > 0 && (text[i - 1].is_ascii_alphanumeric() || b".-_@:/".contains(&text[i - 1])) {
        return None;
    }
    let host = [&b"localhost"[..], b"127.0.0.1", b"[::1]"]
        .into_iter()
        .find(|host| {
            text.get(i..i + host.len())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(host))
        })?;
    let port = i + host.len() + 1;
    if text.get(port - 1) != Some(&b':') {
        return None;
    }
    let digits = text[port..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if !(1..=5).contains(&digits) || text[port] == b'0' {
        return None;
    }
    let end = port + digits;
    let value = text[port..end]
        .iter()
        .fold(0_u32, |value, byte| value * 10 + u32::from(byte - b'0'));
    // A sentence-final `.` may follow the port; `.` and a letter or digit continue it.
    let continues = |at: usize| text.get(at).is_some_and(u8::is_ascii_alphanumeric);
    (value <= u32::from(u16::MAX)
        && !continues(end)
        && !(text.get(end) == Some(&b'.') && continues(end + 1)))
    .then_some(end - i)
}

/// Drop trailing sentence punctuation and closing brackets that the URI does not open.
fn trim_uri_end(mut uri: &[u8]) -> &[u8] {
    let count = |byte| uri.iter().filter(|&&b| b == byte).count() as isize;
    let mut unopened_parens = count(b')') - count(b'(');
    let mut unopened_brackets = count(b']') - count(b'[');
    while let Some((&last, rest)) = uri.split_last() {
        match last {
            b'.' | b',' | b':' | b';' | b'!' | b'?' | b'\'' => {}
            b')' if unopened_parens > 0 => unopened_parens -= 1,
            b']' if unopened_brackets > 0 => unopened_brackets -= 1,
            _ => break,
        }
        uri = rest;
    }
    uri
}

impl DrawRow {
    fn hyperlinks(&self, row: u16) -> impl Iterator<Item = Hyperlink<'_>> {
        let mut column = 0;
        let visible_uri = |cell: &DrawCell| {
            matches!(cell.width, CellWidth::Narrow | CellWidth::Wide)
                && !cell.style.invisible
                && !cell.hyperlink.is_empty()
        };
        std::iter::from_fn(move || {
            while column < self.cells.len() {
                let cell = &self.cells[column];
                if !visible_uri(cell) {
                    column += 1;
                    continue;
                }
                let start = column;
                let uri = cell.hyperlink.as_str();
                while let Some(cell) = self.cells.get(column) {
                    if !visible_uri(cell) || cell.hyperlink != uri {
                        break;
                    }
                    column += if cell.width == CellWidth::Wide { 2 } else { 1 };
                }
                return Some(Hyperlink {
                    row,
                    column: start as u16,
                    columns: (column - start) as u16,
                    uri: Cow::Borrowed(uri),
                });
            }
            None
        })
    }

    pub(crate) fn from_protocol(row: &Row, frame: &Frame) -> Self {
        Self {
            wrapped: row.wrapped,
            wrap_continuation: row.wrap_continuation,
            cells: row
                .cells
                .iter()
                .map(|cell| DrawCell::from_protocol(cell, frame))
                .collect(),
        }
    }

    /// Emitted glyph runs borrowed from the row, skipping spacers, invisible and blank cells.
    pub(crate) fn glyph_runs(&self) -> impl Iterator<Item = (&DrawCell, u16, u16)> + '_ {
        let mut column = 0_u16;
        std::iter::from_fn(move || {
            while usize::from(column) < self.cells.len() {
                let cell = &self.cells[usize::from(column)];
                let span = match cell.width {
                    CellWidth::Narrow => 1,
                    CellWidth::Wide => 2,
                    CellWidth::SpacerHead | CellWidth::SpacerTail => {
                        column += 1;
                        continue;
                    }
                };
                let start = column;
                column = column.saturating_add(span);
                if cell.style.foreground_visible(true) && !cell.text.trim_matches(' ').is_empty() {
                    return Some((cell, start, span));
                }
            }
            None
        })
    }

    pub(crate) fn append_glyph_runs(&self, row: u16, runs: &mut Vec<GlyphRun>) {
        for (cell, column, columns) in self.glyph_runs() {
            runs.push(GlyphRun {
                column,
                row,
                columns,
                text: cell.text.clone(),
                style: cell.style,
            });
        }
    }
}

/// One Orbit vertical-preview result for an exact accepted scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScenePreview {
    TerminalOwned {
        frame_revision: u64,
        direction: VerticalDirection,
    },
    Viewport {
        frame_revision: u64,
        direction: VerticalDirection,
        edge_reached: bool,
        rows: Vec<DrawRow>,
    },
}

/// Renderer-ready cursor state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawCursor {
    pub visible: bool,
    pub blinking: bool,
    pub password_input: bool,
    pub shape: CursorShape,
    pub column: u16,
    pub row: u16,
    pub at_wide_tail: bool,
    pub color: Color,
    pub explicit_color: bool,
}

impl DrawCursor {
    /// Leading visual column occupied by the cursor.
    #[must_use]
    pub fn leading_column(self) -> u16 {
        self.column.saturating_sub(u16::from(self.at_wide_tail))
    }
}

/// One complete authoritative cell positioned on the terminal grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphRun {
    pub column: u16,
    pub row: u16,
    pub columns: u16,
    pub text: String,
    pub style: DrawStyle,
}

/// One immutable, revision-tagged Venus draw scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub revision: u64,
    pub columns: u16,
    pub rows: u16,
    pub screen: Screen,
    pub title: String,
    pub working_directory: String,
    pub background: Color,
    pub foreground: Color,
    pub cursor: Option<DrawCursor>,
    pub content: Vec<DrawRow>,
    pub graphics: SceneGraphics,
}

/// A frame's image placements and the attachment whose resources they reference (VEN-C31).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneGraphics {
    pub attachment: u64,
    /// The frame's placement entries, in drawing order.
    pub placements: Vec<ScenePlacement>,
    /// Whether Orbit omitted placements past the frame's caps.
    pub placements_omitted: bool,
}

/// One image placement entry of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScenePlacement {
    /// Orbit's identity for the resource in this attachment.
    pub resource: u64,
    pub state: PlacementState,
    /// The drawn part of the resource in its pixels, not yet clipped to its bounds.
    pub source: SourceRect,
    /// Where the entry lands, in cells from the grid's top-left corner, measured with the frame's
    /// cell size so the current cell size places and scales it.
    pub target: SceneRect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AccessibleText {
    pub rows: Vec<AccessibleRow>,
    pub selection: Option<AccessibleSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AccessibleRow {
    pub value: String,
    pub character_lengths: Vec<u8>,
    pub column_spans: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AccessibleSelection {
    pub anchor: AccessiblePosition,
    pub focus: AccessiblePosition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AccessiblePosition {
    pub row: usize,
    pub character_index: usize,
}

impl AccessibleText {
    pub fn plain_text(&self) -> String {
        self.rows.iter().map(|row| row.value.as_str()).collect()
    }
}

impl Scene {
    /// Explicit and detected link segments in row-major order; `local_hosts` also detects bare
    /// loopback hosts and ports.
    pub fn hyperlinks(&self, local_hosts: bool) -> impl Iterator<Item = Hyperlink<'_>> {
        let mut links = Vec::new();
        let mut row = 0;
        while row < self.content.len() {
            let line = self.logical_line(row);
            row = line.end() + 1;
            for row in line.clone() {
                links.extend(self.content[row].hyperlinks(row as u16));
            }
            links.extend(self.detected_links(line, local_hosts));
        }
        links.sort_by_key(|link| (link.row, link.column));
        links.into_iter()
    }

    #[must_use]
    pub fn hyperlink_at(&self, row: u16, column: u16, local_hosts: bool) -> Option<Hyperlink<'_>> {
        self.content
            .get(usize::from(row))?
            .hyperlinks(row)
            .find(|link| link.contains(row, column))
            .or_else(|| {
                self.detected_links(self.logical_line(usize::from(row)), local_hosts)
                    .into_iter()
                    .find(|link| link.contains(row, column))
            })
    }

    /// The visible rows of the soft-wrapped line containing `row`.
    fn logical_line(&self, row: usize) -> RangeInclusive<usize> {
        let rows = &self.content;
        let mut first = row;
        while first > 0 && rows[first].wrap_continuation && rows[first - 1].wrapped {
            first -= 1;
        }
        let mut last = row;
        while rows[last].wrapped
            && rows
                .get(last + 1)
                .is_some_and(|next| next.wrap_continuation)
        {
            last += 1;
        }
        first..=last
    }

    /// Plain-text HTTP/HTTPS targets on one logical line, one segment per row; with
    /// `local_hosts`, a bare loopback host and port too, targeted as `http://` and its text.
    /// Only targets the opener accepts are detected, and an explicit link on
    /// any of a target's cells wins over the whole target.
    fn detected_links(&self, line: RangeInclusive<usize>, local_hosts: bool) -> Vec<Hyperlink<'_>> {
        // One byte per narrow cell; a cell no URI can contain becomes a space.
        let mut text = Vec::new();
        let mut cells = Vec::new();
        for row in line {
            for (column, cell) in self.content[row].cells.iter().enumerate() {
                if cell.width == CellWidth::SpacerTail {
                    continue;
                }
                text.push(match cell.text.as_bytes() {
                    &[byte]
                        if cell.width == CellWidth::Narrow
                            && !cell.style.invisible
                            && is_uri_byte(byte) =>
                    {
                        byte
                    }
                    _ => b' ',
                });
                cells.push((row as u16, column as u16, !cell.hyperlink.is_empty()));
            }
        }
        let mut links = Vec::new();
        let mut next = 0;
        while let Some((start, host)) = (next..text.len()).find_map(|i| {
            if uri_starts_at(&text, i) {
                Some((i, None))
            } else if local_hosts {
                local_host_len(&text, i).map(|len| (i, Some(len)))
            } else {
                None
            }
        }) {
            // A loopback host and port extends only over a path that starts with `/`.
            let end = match host {
                Some(len) if text.get(start + len) != Some(&b'/') => start + len,
                _ => (start..text.len())
                    .find(|&i| !is_uri_byte(text[i]))
                    .unwrap_or(text.len()),
            };
            next = end;
            let span = start..start + trim_uri_end(&text[start..end]).len();
            let scheme = if host.is_some() { "http://" } else { "" };
            let uri: String = scheme
                .chars()
                .chain(text[span.clone()].iter().copied().map(char::from))
                .collect();
            let cells = &cells[span];
            if validate_open_uri(&uri).is_err() || cells.iter().any(|&(_, _, explicit)| explicit) {
                continue;
            }
            for segment in cells.chunk_by(|a, b| a.0 == b.0) {
                let (row, column, _) = segment[0];
                links.push(Hyperlink {
                    row,
                    column,
                    columns: segment.len() as u16,
                    uri: Cow::Owned(uri.clone()),
                });
            }
        }
        links
    }

    /// Materialize a validated Orbit frame of one attachment without retaining a second wire
    /// schema.
    #[must_use]
    pub fn from_frame(frame: &Frame, attachment: u64) -> Self {
        let background = Color::from(frame.colors.background);
        let foreground = Color::from(frame.colors.foreground);
        let content = frame
            .rows
            .iter()
            .map(|row| DrawRow::from_protocol(row, frame))
            .collect();
        let cursor = frame.cursor.viewport.map(|cursor| DrawCursor {
            visible: frame.cursor.visible,
            blinking: frame.cursor.blinking,
            password_input: frame.cursor.password_input,
            shape: frame.cursor.shape,
            column: cursor.x,
            row: cursor.y,
            at_wide_tail: cursor.at_wide_tail,
            color: Color::from(frame.colors.cursor.unwrap_or(frame.colors.foreground)),
            explicit_color: frame.colors.cursor.is_some(),
        });
        let mut graphics = SceneGraphics {
            attachment,
            ..SceneGraphics::default()
        };
        if let Some(frame_graphics) = &frame.graphics {
            let cell_width = frame_graphics.cell_width as f32;
            let cell_height = frame_graphics.cell_height as f32;
            graphics.placements_omitted = frame_graphics.placements_omitted;
            graphics.placements = frame_graphics
                .placements
                .iter()
                .map(|placement| ScenePlacement {
                    resource: placement.resource,
                    state: placement.state,
                    source: placement.source,
                    target: SceneRect {
                        left: placement.col as f32 + placement.offset_x as f32 / cell_width,
                        top: placement.row as f32 + placement.offset_y as f32 / cell_height,
                        width: placement.width as f32 / cell_width,
                        height: placement.height as f32 / cell_height,
                    },
                })
                .collect();
        }

        Self {
            revision: frame.revision,
            columns: frame.dimensions.cols,
            rows: frame.dimensions.rows,
            screen: frame.screen,
            title: frame.title.clone(),
            working_directory: frame.working_directory.clone(),
            background,
            foreground,
            cursor,
            content,
            graphics,
        }
    }

    /// Build positioned text runs without changing grapheme strings.
    #[must_use]
    pub fn glyph_runs(&self) -> Vec<GlyphRun> {
        let mut runs = Vec::new();
        for (index, row) in self.content.iter().enumerate() {
            row.append_glyph_runs(
                u16::try_from(index).expect("frame row count fits u16"),
                &mut runs,
            );
        }
        runs
    }

    /// Whether native presentation needs a bounded blink wakeup.
    #[must_use]
    pub fn has_blinking_content(&self) -> bool {
        self.cursor
            .is_some_and(|cursor| cursor.visible && cursor.blinking)
            || self
                .content
                .iter()
                .flat_map(|row| &row.cells)
                .any(|cell| cell.style.blink && cell.style.foreground_visible(true))
    }

    /// Whether the authoritative frame contains selected presentation.
    #[must_use]
    pub fn has_selected_content(&self) -> bool {
        self.content
            .iter()
            .flat_map(|row| &row.cells)
            .any(|cell| cell.style.selected)
    }

    /// Text exposed to native accessibility, derived directly from this scene.
    #[must_use]
    pub fn accessible_text(&self) -> String {
        self.accessible_content().plain_text()
    }

    pub(crate) fn accessible_content(&self) -> AccessibleText {
        let mut rows = Vec::with_capacity(self.content.len());
        let mut anchor = None;
        let mut focus = None;
        for (row_index, row) in self.content.iter().enumerate() {
            let mut units = Vec::with_capacity(row.cells.len());
            let mut column = 0_usize;
            while column < row.cells.len() {
                let cell = &row.cells[column];
                let wide = cell.width == CellWidth::Wide;
                match cell.width {
                    CellWidth::Narrow | CellWidth::Wide => {
                        if cell.style.invisible || cell.text.is_empty() {
                            units.extend((0..if wide { 2 } else { 1 }).map(|offset| {
                                (
                                    " ",
                                    1,
                                    cell.style.selected,
                                    column + offset..column + offset + 1,
                                )
                            }));
                        } else {
                            let (text, length) = u8::try_from(cell.text.len())
                                .map_or(("\u{fffd}", 3), |length| (cell.text.as_str(), length));
                            units.push((
                                text,
                                length,
                                cell.style.selected,
                                column..column + usize::from(wide) + 1,
                            ));
                        }
                    }
                    CellWidth::SpacerHead => {
                        units.push((" ", 1, cell.style.selected, column..column + 1));
                    }
                    CellWidth::SpacerTail => {}
                }
                column += usize::from(wide) + 1;
            }
            while units
                .last()
                .is_some_and(|(text, _, selected, _)| *text == " " && !selected)
            {
                units.pop();
            }

            let mut value = String::new();
            let mut character_lengths = Vec::with_capacity(units.len() + 1);
            let mut column_spans = Vec::with_capacity(units.len() + 1);
            for (character_index, (text, length, selected, span)) in units.into_iter().enumerate() {
                if selected {
                    anchor.get_or_insert(AccessiblePosition {
                        row: row_index,
                        character_index,
                    });
                    focus = Some(AccessiblePosition {
                        row: row_index,
                        character_index: character_index + 1,
                    });
                }
                value.push_str(text);
                character_lengths.push(length);
                column_spans.push(span);
            }
            if row_index + 1 < self.content.len() {
                value.push('\n');
                character_lengths.push(1);
                let end = column_spans.last().map_or(0, |span| span.end);
                column_spans.push(end..end);
            }
            rows.push(AccessibleRow {
                value,
                character_lengths,
                column_spans,
            });
        }
        let selection = anchor
            .zip(focus)
            .map(|(anchor, focus)| AccessibleSelection { anchor, focus })
            .or_else(|| {
                let cursor = self.cursor?;
                let row = usize::from(cursor.row);
                let content = rows.get(row)?;
                let column = usize::from(cursor.leading_column());
                let character_index = content
                    .column_spans
                    .partition_point(|span| !span.is_empty() && span.end <= column);
                let caret = AccessiblePosition {
                    row,
                    character_index,
                };
                Some(AccessibleSelection {
                    anchor: caret,
                    focus: caret,
                })
            });
        AccessibleText { rows, selection }
    }

    /// Stable human-readable state used by focused contract checks.
    #[must_use]
    pub fn snapshot(&self) -> String {
        let mut output = format!(
            "revision={} screen={:?} size={}x{} title={:?} cwd={:?}\n",
            self.revision, self.screen, self.columns, self.rows, self.title, self.working_directory
        );
        for run in self.glyph_runs() {
            let _ = writeln!(
                output,
                "run {},{}+{} {:?} fg={:02x}{:02x}{:02x} bg={:02x}{:02x}{:02x}",
                run.column,
                run.row,
                run.columns,
                run.text,
                run.style.foreground.r,
                run.style.foreground.g,
                run.style.foreground.b,
                run.style.background.r,
                run.style.background.g,
                run.style.background.b
            );
        }
        if let Some(cursor) = self.cursor {
            let _ = writeln!(
                output,
                "cursor {},{} {:?} visible={} tail={}",
                cursor.column, cursor.row, cursor.shape, cursor.visible, cursor.at_wide_tail
            );
        }
        output
    }
}

impl DrawCell {
    fn from_protocol(cell: &Cell, frame: &Frame) -> Self {
        let mut foreground = resolve_color(
            cell.style.foreground,
            frame.colors.foreground,
            &frame.colors.palette,
        );
        let mut background = resolve_color(
            cell.style.background,
            frame.colors.background,
            &frame.colors.palette,
        );
        if cell.style.inverse ^ cell.style.selected {
            std::mem::swap(&mut foreground, &mut background);
        }
        let underline_color = match cell.style.underline_color {
            StyleColor::None => foreground,
            color => resolve_color(color, frame.colors.foreground, &frame.colors.palette),
        };
        Self {
            width: cell.width,
            text: cell.text.clone(),
            hyperlink: cell.hyperlink.clone(),
            style: resolved_style(cell.style, foreground, background, underline_color),
        }
    }
}

fn is_default_background(style: CellStyle) -> bool {
    matches!(style.background, StyleColor::None) && !style.inverse && !style.selected
}

fn resolved_style(
    style: CellStyle,
    foreground: Color,
    background: Color,
    underline_color: Color,
) -> DrawStyle {
    DrawStyle {
        foreground,
        background,
        underline_color,
        bold: style.bold,
        italic: style.italic,
        faint: style.faint,
        blink: style.blink,
        invisible: style.invisible,
        strikethrough: style.strikethrough,
        overline: style.overline,
        selected: style.selected,
        background_is_default: is_default_background(style),
        protected: style.protected,
        underline: style.underline,
    }
}

fn resolve_color(color: StyleColor, default: Rgb, palette: &[Rgb; 256]) -> Color {
    Color::from(match color {
        StyleColor::None => default,
        StyleColor::Palette(index) => palette[usize::from(index)],
        StyleColor::Rgb(color) => color,
    })
}

#[cfg(test)]
pub(crate) mod tests;
