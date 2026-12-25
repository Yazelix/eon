//! Eon workspace chrome drawing: tabs, pane headers, Eon Bar controls and quota chips, the
//! header tooltip and the native dialog, plus the pointer state that highlights them.
use crate::contour::{
    CardFill, FrameTitle, FrameTitleTab, PaneTitleTab, bottom_title_row, buffer_ink,
    chrome_title_metrics, fit_compact_popup_title, fit_header_text, heading_button_gap,
    pane_rule_gaps, physical_outline_width, rounded_outline_rects, status_glyph_ink,
    title_tab_bands,
};

use super::cells::NERD_FONT_FAMILY;
use super::headings::{Control, ControlState, HeadingTarget, Run, Surface, plain};
use super::{
    CellFont, CellMetrics, CursorPoint, DrawStyleKind, PlacedText, RectangleBatch, Renderer,
    SceneColor,
    palette::{
        self, Backing, blend_to_contrast, contrast_extreme, contrast_ratio, grey,
        relative_luminance,
    },
    shape_styled_text, shaping, wgpu,
};
use crate::{
    DialogScene, Load, SceneRect, WorkspaceFocus, WorkspaceHeaderControl, WorkspaceScene,
    scene::{
        AppIcon, AppMark, HintSection, QuotaPace, QuotaProvider, SIDEBAR_EMPTY, SIDEBAR_TITLE,
        ShortcutHintGroup, ShortcutHintsScene, TabBadge, WorkspaceControl, tokens,
    },
};
use eon_workspace_protocol::v53::AttentionState;
use glyphon::{
    Attrs, Buffer, Color, ContentType, CustomGlyph, Family, FontSystem, Metrics,
    RasterizeCustomGlyphRequest, RasterizedCustomGlyph, SwashCache, TextBounds, Weight, Wrap,
};
use winit::dpi::PhysicalSize;

const OPENAI_BLOSSOM_ID: u16 = 1;
const CLAUDE_SPARK_ID: u16 = 2;
const EON_ICON_ID: u16 = 3;
const CLAUDE_CODE_ID: u16 = 4;
const CODEX_SYMBOL_ID: u16 = 5;
const GEMINI_MARK_ID: u16 = 6;
const OPENCODE_DARK_ID: u16 = 7;
const OPENCODE_LIGHT_ID: u16 = 8;
const ANTIGRAVITY_MARK_ID: u16 = 9;
const GENERIC_AGENT_ID: u16 = 10;
const GENERIC_AGENT_OUTLINE_ID: u16 = 11;
const MARK_OUTLINE_OFFSET: u16 = 16;
const ALPHA_MASK_SIZE: usize = 104;
/// The sides an Eon icon image may have, in pixels.
const EON_ICON_SIDES: std::ops::RangeInclusive<usize> = 16..=512;
/// The last row of a keycap popup that cannot show every column: the Shortcuts viewer lists them.
static HINT_POPUP_MORE: std::sync::LazyLock<(String, &str)> = std::sync::LazyLock::new(|| {
    use eon_workspace_protocol::shortcuts::{Action, Platform, shortcut};
    (
        shortcut(Action::ToggleViewer)
            .trigger
            .display_label_for(Platform::CURRENT),
        "lists all",
    )
});

/// The edge of the bar a tooltip opens from: below the header at this top, or above the
/// shortcut hints with this bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TooltipEdge {
    Below(f32),
    Above(f32),
}

/// Where the tooltip of the bar item at `anchor` opens: above the hints for the version label,
/// which sits in them, and below the header for the rest.
fn tooltip_edge(
    workspace: &WorkspaceScene,
    anchor: SceneRect,
    metrics: CellMetrics,
) -> TooltipEdge {
    match &workspace.hints {
        Some(hints) if anchor.top >= hints.rect.top => {
            TooltipEdge::Above(hints.rect.top - tokens::tooltip_gap(metrics))
        }
        _ => TooltipEdge::Below(workspace.header.bottom() + tokens::tooltip_gap(metrics)),
    }
}

/// The widest and tallest a tooltip opening at `edge` in a window `size` may be: 40 ems at
/// most, and never past the window's padding, the header or the hints.
fn tooltip_room(
    size: PhysicalSize<u32>,
    metrics: CellMetrics,
    workspace: &WorkspaceScene,
    edge: TooltipEdge,
) -> (f32, f32) {
    let padding = metrics.padding;
    let width = (size.width as f32 - padding * 2.0).min(metrics.font_size * 40.0);
    let height = match edge {
        TooltipEdge::Below(top) => size.height as f32 - top - padding,
        TooltipEdge::Above(bottom) => {
            bottom - workspace.header.bottom() - tokens::tooltip_gap(metrics)
        }
    };
    (width, height)
}

/// A tooltip `width` by `height` at `anchor`'s left, kept inside a window `window` wide, on the
/// `edge` it names.
fn tooltip_rect(
    window: f32,
    padding: f32,
    anchor: f32,
    width: f32,
    height: f32,
    edge: TooltipEdge,
) -> SceneRect {
    SceneRect {
        left: anchor.clamp(padding, (window - width - padding).max(padding)),
        top: match edge {
            TooltipEdge::Below(top) => top,
            TooltipEdge::Above(bottom) => bottom - height,
        },
        width,
        height,
    }
}

/// One line of a keycap popup's column.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HintPopupLine<'a> {
    /// A section's title, or none above the rest of a section's rows.
    Title(Option<&'a str>),
    /// Keys and their short label, with the index of the group row they list; none for the
    /// pointer at full help.
    Row(&'a str, &'a str, Option<usize>),
}

/// One column of a keycap popup: its lines, the width of their keys, and its whole width.
#[derive(Clone, Debug, PartialEq)]
struct HintPopupColumn<'a> {
    lines: Vec<HintPopupLine<'a>>,
    keys: f32,
    width: f32,
}

/// A keycap popup's columns with room for `lines` lines: each section starts a column with its
/// title, and rows past the room continue in the next column under an empty title. None without
/// room for a title and a row.
fn hint_popup_columns(
    group: &ShortcutHintGroup,
    lines: f32,
) -> Option<Vec<Vec<HintPopupLine<'_>>>> {
    if !lines.is_finite() || lines < 2.0 {
        return None;
    }
    let lines = lines as usize;
    let mut columns: Vec<Vec<HintPopupLine<'_>>> = Vec::new();
    for section in HintSection::ALL {
        let mut title = Some(section.title());
        for (index, row) in group.rows.iter().enumerate() {
            if row.section != section {
                continue;
            }
            if let Some(title) = title.take() {
                columns.push(vec![HintPopupLine::Title(Some(title))]);
            } else if columns.last().is_some_and(|column| column.len() == lines) {
                columns.push(vec![HintPopupLine::Title(None)]);
            }
            if let Some(column) = columns.last_mut() {
                column.push(HintPopupLine::Row(&row.key, &row.short, Some(index)));
            }
        }
    }
    Some(columns)
}

/// A keycap popup laid out with room for `lines` lines and `room` pixels across, columns one
/// padding apart inside one padding of margin. Columns past the room give way to a last row
/// that points at full help. None without room for a title and a row.
fn hint_popup_layout<'a>(
    group: &'a ShortcutHintGroup,
    lines: f32,
    room: f32,
    padding: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Option<Vec<HintPopupColumn<'a>>> {
    let mut column = |lines: Vec<HintPopupLine<'a>>| {
        let (mut keys, mut labels, mut titles) = (0.0_f32, 0.0_f32, 0.0_f32);
        for line in &lines {
            match *line {
                HintPopupLine::Title(title) => titles = titles.max(title.map_or(0.0, &mut measure)),
                HintPopupLine::Row(key, label, _) => {
                    keys = keys.max(measure(key));
                    labels = labels.max(measure(label));
                }
            }
        }
        HintPopupColumn {
            width: titles.max(keys + padding + labels),
            lines,
            keys,
        }
    };
    let most = lines as usize;
    let all = hint_popup_columns(group, lines)?
        .into_iter()
        .map(&mut column)
        .collect::<Vec<_>>();
    let across = |columns: &[HintPopupColumn<'_>]| {
        columns
            .iter()
            .map(|column| column.width + padding)
            .sum::<f32>()
            + padding
    };
    if all.len() < 2 || across(&all) <= room {
        return Some(all);
    }
    // The most columns that fit with the pointer ending the last, and at least the first.
    let mut count = all.len() - 1;
    loop {
        let mut lines = all[count - 1].lines.clone();
        if lines.len() == most {
            // The pointer takes the last row's place; above only a title, the title's.
            let last = lines.len() - 1;
            let title = matches!(lines[last - 1], HintPopupLine::Title(_));
            lines.remove(if title { last - 1 } else { last });
        }
        lines.push(HintPopupLine::Row(
            HINT_POPUP_MORE.0.as_str(),
            HINT_POPUP_MORE.1,
            None,
        ));
        let mut kept = all[..count - 1].to_vec();
        kept.push(column(lines));
        if count == 1 || across(&kept) <= room {
            return Some(kept);
        }
        count -= 1;
    }
}

pub(crate) fn scroll_thumb(
    track: SceneRect,
    viewport: f32,
    scroll: f32,
    max_scroll: f32,
) -> SceneRect {
    let height = (track.height * viewport / (viewport + max_scroll))
        .max(track.width * 2.0)
        .min(track.height);
    SceneRect {
        top: track.top + (track.height - height) * scroll / max_scroll,
        height,
        ..track
    }
}

type PaletteRole = fn(&palette::Palette) -> SceneColor;

/// Resolve a palette text role on `backing` across both desktop extremes, falling back to nominal.
fn resolved_text_ink(backing: Backing, role: PaletteRole) -> SceneColor {
    let seed = role(backing.palette());
    adapt_outside(seed, backing, 4.5)
        .unwrap_or_else(|| blend_to_contrast(seed, backing.nominal(), 4.5))
}

/// Resolve a palette text role on `backing` (light roles across both desktop extremes on light cards).
fn card_text_ink(backing: Backing, role: PaletteRole) -> SceneColor {
    if contrast_extreme(backing.nominal()) == grey(0) {
        resolved_text_ink(backing, role)
    } else {
        blend_to_contrast(role(backing.palette()), backing.nominal(), 4.5)
    }
}

/// Card heading ink (`Agents`, popup) and whether it needs an opaque bar backing.
fn card_heading_ink(backing: Backing, crosses_frame: bool) -> (SceneColor, bool) {
    let primary = palette::DARK.primary_text;
    let adapted = if !crosses_frame && contrast_extreme(backing.nominal()) == grey(0) {
        adapt_outside(backing.palette().primary_text, backing, 4.5)
    } else {
        backing.title_ink(primary, 4.5, crosses_frame)
    };
    (adapted.unwrap_or(primary), adapted.is_none())
}

/// A pane title's ink and pill fill, hovered or not.
fn pane_title_ink(
    role: PaletteRole,
    hovered: bool,
    bottom_edge: bool,
    backing: Backing,
) -> (SceneColor, Option<SceneColor>) {
    let dark = role(&palette::DARK);
    if hovered {
        let fill = palette::DARK.chrome_highlight;
        return (blend_to_contrast(dark, fill, 4.5), Some(fill));
    }
    if !bottom_edge && contrast_extreme(backing.nominal()) == grey(0) {
        return (card_text_ink(backing, role), None);
    }
    if let Some(ink) = backing.title_ink(dark, 4.5, bottom_edge) {
        (ink, None)
    } else if bottom_edge {
        // The bottom title spans the card and the opaque frame.
        let bar = palette::DARK.bar_background;
        (blend_to_contrast(dark, bar, 4.5), Some(bar))
    } else {
        (blend_to_contrast(dark, backing.nominal(), 4.5), None)
    }
}

fn pane_id_color(
    name: SceneColor,
    selected: bool,
    live: bool,
    surfaces: [SceneColor; 2],
) -> SceneColor {
    if !live {
        return name;
    }
    let light = contrast_extreme(surfaces[0]) == grey(0);
    let roles = Backing::Surface(surfaces[0]).palette();
    let dim = if selected {
        roles.secondary_text
    } else {
        roles.pane_id
    };
    let ok = surfaces.into_iter().all(|f| contrast_ratio(dim, f) >= 4.5)
        && (light || contrast_ratio(dim, palette::DARK.bar_background) >= 4.5);
    if ok { dim } else { name }
}

fn color_label_identity(buffer: &mut Buffer, fonts: &mut FontSystem, id: &str, color: SceneColor) {
    let label = buffer
        .lines
        .iter()
        .map(|line| line.text())
        .collect::<String>();
    if !label.starts_with(id) {
        return;
    }
    let attrs = Attrs::new().family(Family::SansSerif);
    buffer.set_rich_text(
        [
            (
                &label[..id.len()],
                attrs.clone().color(Color::rgb(color.r, color.g, color.b)),
            ),
            (&label[id.len()..], attrs.clone()),
        ],
        &attrs,
        shaping(&label),
        None,
    );
    buffer.shape_until_scroll(fonts, false);
}

fn load_color(load: Load) -> SceneColor {
    match load {
        Load::Normal => palette::DARK.secondary_text,
        Load::Notice => palette::DARK.load_notice,
        Load::High => palette::DARK.load_high,
        Load::Critical => palette::DARK.load_critical,
    }
}

fn quota_pace_color(shortfall: f32) -> SceneColor {
    let gradient = palette::DARK.quota_pace();
    if shortfall <= gradient[0].0 {
        return gradient[0].1;
    }
    gradient
        .windows(2)
        .find(|pair| shortfall <= pair[1].0)
        .map_or(gradient[gradient.len() - 1].1, |pair| {
            let ((from, start), (to, end)) = (pair[0], pair[1]);
            let share = (shortfall - from) / (to - from);
            palette::interpolate(start, end, share)
        })
}

const OPENAI_BLOSSOM_ALPHA: &[u8; ALPHA_MASK_SIZE * ALPHA_MASK_SIZE] =
    include_bytes!("../../assets/openai-blossom-104.alpha");
const GENERIC_AGENT_ALPHA: &[u8; ALPHA_MASK_SIZE * ALPHA_MASK_SIZE] =
    include_bytes!("../../assets/generic-agent-104.alpha");
const CLAUDE_SPARK_RGBA_16: &[u8; 16 * 16 * 4] =
    include_bytes!("../../assets/claude-spark-clay-16.rgba");
const CLAUDE_SPARK_RGBA_20: &[u8; 20 * 20 * 4] =
    include_bytes!("../../assets/claude-spark-clay-20.rgba");
const CLAUDE_SPARK_RGBA_24: &[u8; 24 * 24 * 4] =
    include_bytes!("../../assets/claude-spark-clay-24.rgba");
const CLAUDE_SPARK_RGBA_32: &[u8; 32 * 32 * 4] =
    include_bytes!("../../assets/claude-spark-clay-32.rgba");
const CLAUDE_SPARK_RGBA_104: &[u8; 104 * 104 * 4] =
    include_bytes!("../../assets/claude-spark-clay-104.rgba");
const CLAUDE_CODE_RGBA_22: &[u8; 22 * 22 * 4] =
    include_bytes!("../../assets/claude-code-clawd-22.rgba");
const CLAUDE_CODE_RGBA_33: &[u8; 33 * 33 * 4] =
    include_bytes!("../../assets/claude-code-clawd-33.rgba");
const CLAUDE_CODE_RGBA_44: &[u8; 44 * 44 * 4] =
    include_bytes!("../../assets/claude-code-clawd-44.rgba");
const CLAUDE_CODE_RGBA_256: &[u8; 256 * 256 * 4] =
    include_bytes!("../../assets/claude-code-clawd-256.rgba");
const CODEX_SYMBOL_RGBA_22: &[u8; 22 * 22 * 4] =
    include_bytes!("../../assets/codex-app-icon-22.rgba");
const CODEX_SYMBOL_RGBA_33: &[u8; 33 * 33 * 4] =
    include_bytes!("../../assets/codex-app-icon-33.rgba");
const CODEX_SYMBOL_RGBA_44: &[u8; 44 * 44 * 4] =
    include_bytes!("../../assets/codex-app-icon-44.rgba");
const CODEX_SYMBOL_RGBA_104: &[u8; 104 * 104 * 4] =
    include_bytes!("../../assets/codex-app-icon-104.rgba");
const GEMINI_SYMBOL_RGBA_16: &[u8; 16 * 16 * 4] =
    include_bytes!("../../assets/gemini-symbol-16.rgba");
const GEMINI_SYMBOL_RGBA_20: &[u8; 20 * 20 * 4] =
    include_bytes!("../../assets/gemini-symbol-20.rgba");
const GEMINI_SYMBOL_RGBA_24: &[u8; 24 * 24 * 4] =
    include_bytes!("../../assets/gemini-symbol-24.rgba");
const GEMINI_SYMBOL_RGBA_32: &[u8; 32 * 32 * 4] =
    include_bytes!("../../assets/gemini-symbol-32.rgba");
const GEMINI_SYMBOL_RGBA_104: &[u8; 104 * 104 * 4] =
    include_bytes!("../../assets/gemini-symbol-104.rgba");

const OPENCODE_DARK_RGBA_22: &[u8; 22 * 22 * 4] =
    include_bytes!("../../assets/opencode-mark-dark-22.rgba");
const OPENCODE_DARK_RGBA_33: &[u8; 33 * 33 * 4] =
    include_bytes!("../../assets/opencode-mark-dark-33.rgba");
const OPENCODE_DARK_RGBA_44: &[u8; 44 * 44 * 4] =
    include_bytes!("../../assets/opencode-mark-dark-44.rgba");
const OPENCODE_DARK_RGBA_256: &[u8; 256 * 256 * 4] =
    include_bytes!("../../assets/opencode-mark-dark-256.rgba");
const OPENCODE_LIGHT_RGBA_22: &[u8; 22 * 22 * 4] =
    include_bytes!("../../assets/opencode-mark-light-22.rgba");
const OPENCODE_LIGHT_RGBA_33: &[u8; 33 * 33 * 4] =
    include_bytes!("../../assets/opencode-mark-light-33.rgba");
const OPENCODE_LIGHT_RGBA_44: &[u8; 44 * 44 * 4] =
    include_bytes!("../../assets/opencode-mark-light-44.rgba");
const OPENCODE_LIGHT_RGBA_256: &[u8; 256 * 256 * 4] =
    include_bytes!("../../assets/opencode-mark-light-256.rgba");

const ANTIGRAVITY_RGBA_22: &[u8; 22 * 22 * 4] =
    include_bytes!("../../assets/antigravity-icon-full-color-22.rgba");
const ANTIGRAVITY_RGBA_33: &[u8; 33 * 33 * 4] =
    include_bytes!("../../assets/antigravity-icon-full-color-33.rgba");
const ANTIGRAVITY_RGBA_44: &[u8; 44 * 44 * 4] =
    include_bytes!("../../assets/antigravity-icon-full-color-44.rgba");
const ANTIGRAVITY_RGBA_256: &[u8; 256 * 256 * 4] =
    include_bytes!("../../assets/antigravity-icon-full-color-256.rgba");

/// Pointer hover and press state for the workspace chrome, part of the content cache key.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HeaderInteraction {
    hovered_header: Option<(WorkspaceFocus, String)>,
    quota_hovered: Option<usize>,
    workspace_label_hovered: bool,
    version_hovered: bool,
    hint_group_hovered: Option<usize>,
    hint_popup: bool,
    /// The row of the hovered keycap's popup under the pointer.
    hint_row_hovered: Option<usize>,
    cpu_hovered: bool,
    ram_hovered: bool,
    disk_hovered: bool,
    gpu_hovered: bool,
    clock_hovered: bool,
    pressed_header: Option<WorkspaceHeaderControl>,
    pub(super) pressed_pane: Option<(String, crate::PaneHeaderAction)>,
    pressed_heading: Option<crate::HeadingAction>,
}

/// One header button's interaction state.
#[derive(Clone, Copy)]
struct HeaderButtonState {
    hovered: bool,
    pressed: bool,
    focused: bool,
    enabled: bool,
}

impl HeaderInteraction {
    fn hovers(&self, focus: WorkspaceFocus, id: &str) -> bool {
        self.hovered_header
            .as_ref()
            .is_some_and(|(region, target)| *region == focus && target == id)
    }
}

/// The drawn keycap popup, for the pointer: its group, its box down to the bar, and each listed
/// row's line.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct HintPopupHit {
    group: usize,
    rect: SceneRect,
    rows: Vec<(SceneRect, usize)>,
}

impl HintPopupHit {
    /// Group `group`'s popup drawn at `popup` above a bar whose top is `bar`, with each row's
    /// line laid out from the popup's corner. The pointer keeps the popup from the bar up, across
    /// the gap below it.
    fn new(group: usize, popup: SceneRect, bar: f32, rows: Vec<(SceneRect, usize)>) -> Self {
        Self {
            group,
            rect: SceneRect {
                height: bar.max(popup.bottom()) - popup.top,
                ..popup
            },
            rows: rows
                .into_iter()
                .map(|(rect, row)| {
                    (
                        SceneRect {
                            left: rect.left + popup.left,
                            top: rect.top + popup.top,
                            ..rect
                        },
                        row,
                    )
                })
                .collect(),
        }
    }

    /// The popup's group and the row at `x`, `y`, when the pointer there is over the popup.
    fn at(&self, x: f32, y: f32) -> Option<(usize, Option<usize>)> {
        self.rect.contains(x, y).then(|| {
            (
                self.group,
                self.rows
                    .iter()
                    .find(|(rect, _)| rect.contains(x, y))
                    .map(|(_, row)| *row),
            )
        })
    }
}

/// The height of every line `text` wraps to in word-wrapped status typography `width` pixels
/// wide.
fn wrapped_text_height(
    font_system: &mut FontSystem,
    metrics: CellMetrics,
    cell_font: super::cells::CellFont,
    text: &str,
    width: f32,
) -> f32 {
    super::shape_styled_text(
        font_system,
        metrics,
        cell_font,
        text,
        width,
        f32::MAX,
        DrawStyleKind::Status(Wrap::Word),
    )
    .layout_runs()
    .map(|run| run.line_top + run.line_height)
    .fold(0.0, f32::max)
}

/// The box above a keycap popup at `popup` that holds a row's full-help text `text_height`
/// high: the popup's width, a third of a padding above it. None when it would reach within a
/// third of a padding of the header, whose bottom is `top`.
fn hint_detail_rect(
    popup: SceneRect,
    text_height: f32,
    metrics: CellMetrics,
    top: f32,
) -> Option<SceneRect> {
    let height = text_height.ceil() + metrics.padding * 2.0;
    let rect = SceneRect {
        top: popup.top - tokens::tooltip_gap(metrics) - height,
        height,
        ..popup
    };
    (text_height > 0.0 && rect.top >= top + tokens::tooltip_gap(metrics)).then_some(rect)
}

fn text_bounds(rect: SceneRect) -> TextBounds {
    TextBounds {
        left: rect.left.floor() as i32,
        top: rect.top.floor() as i32,
        right: rect.right().ceil() as i32,
        bottom: rect.bottom().ceil() as i32,
    }
}

/// Reads the Eon icon Eon names with `--eon-icon`: a square image, four bytes per pixel (red,
/// green, blue and premultiplied alpha) row by row, 16 to 512 pixels a side.
///
/// # Errors
///
/// Names the file when it cannot be read or is not such an image.
pub fn read_eon_icon(path: &std::path::Path) -> Result<std::sync::Arc<[u8]>, String> {
    use std::io::Read;
    let limit = EON_ICON_SIDES.end() * EON_ICON_SIDES.end() * 4;
    let mut image = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut image))
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let side = (image.len() / 4).isqrt();
    if side * side * 4 != image.len() || !EON_ICON_SIDES.contains(&side) {
        return Err(format!(
            "{} is not a square RGBA image of 16 to 512 pixels a side",
            path.display()
        ));
    }
    Ok(image.into())
}

/// Shapes `glyph` in the status font and returns it with the origin that puts its ink's centre on
/// `centre`, in whole physical pixels. A glyph's side bearings and baseline leave its ink off the
/// middle of its layout box, so the ink box comes from the rasterized glyphs, placed as glyphon
/// places them; a whole-pixel origin moves that ink by exactly the origin.
/// The whole pixels a header button's glyph draws in: inside `target` across, `clip` down.
fn button_glyph_bounds(target: SceneRect, clip: SceneRect) -> SceneRect {
    let (left, top) = (target.left.ceil(), clip.top.ceil());
    SceneRect {
        left,
        top,
        width: (target.right().floor() - left).max(0.0),
        height: (clip.bottom().floor() - top).max(0.0),
    }
}

pub(super) fn ink_centred_glyph(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    metrics: CellMetrics,
    glyph: &str,
    centre: (f32, f32),
) -> (Buffer, f32, f32) {
    let (buffer, (left, top, right, bottom)) =
        status_glyph_ink(font_system, swash_cache, metrics, glyph);
    let origin_left = (centre.0 - (left + right) as f32 / 2.0).round();
    let origin_top = (centre.1 - (top + bottom) as f32 / 2.0).round();
    (buffer, origin_left, origin_top)
}

/// Shapes `glyph` like [`ink_centred_glyph`] and returns the origin that centres its ink
/// vertically on `centre_y` and leaves as many whole pixels between its ink and `target`'s right
/// edge as between its ink and the window's top. When that would put ink outside `target`, as in
/// a narrow window, the ink centres on `centre_x` instead, pulled inside `target` where it fits.
pub(super) fn ink_cornered_glyph(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    metrics: CellMetrics,
    glyph: &str,
    centre: (f32, f32),
    target: SceneRect,
) -> (Buffer, f32, f32) {
    let (buffer, (left, top, right, bottom)) =
        status_glyph_ink(font_system, swash_cache, metrics, glyph);
    let inset = (centre.1 - (bottom - top) as f32 / 2.0).round();
    let pixels = super::text_clip_bounds(target);
    let mut origin_left = target.right().round() - inset - right as f32;
    if origin_left as i32 + left < pixels.left || origin_left as i32 + right > pixels.right {
        origin_left = (centre.0 - (left + right) as f32 / 2.0)
            .round()
            .min((pixels.right - right) as f32)
            .max((pixels.left - left) as f32);
    }
    (buffer, origin_left, inset - top as f32)
}

/// The glyph of a header control whose ink Venus places itself, with its origin: Shortcuts' `?`
/// centred in its slot, and Close's `×` at the window's corner. None for the others, which
/// draw their layout box.
pub(super) fn placed_control_glyph(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    metrics: CellMetrics,
    workspace: &WorkspaceScene,
    control: &WorkspaceControl,
) -> Option<(Buffer, f32, f32)> {
    let square = workspace.control_glyph_rect(control, metrics);
    let centre = (
        square.left + square.width / 2.0,
        square.top + square.height / 2.0,
    );
    let glyph = control.kind.glyph();
    match control.kind {
        WorkspaceHeaderControl::Shortcuts => Some(ink_centred_glyph(
            font_system,
            swash_cache,
            metrics,
            glyph,
            centre,
        )),
        WorkspaceHeaderControl::CloseTab => Some(ink_cornered_glyph(
            font_system,
            swash_cache,
            metrics,
            glyph,
            (control.centre, centre.1),
            control.rect,
        )),
        _ => None,
    }
}

/// The label box of a tab or workspace chip in `slot`: inside its padding, as tall as its pill.
fn chip_label_box(workspace: &WorkspaceScene, slot: SceneRect, metrics: CellMetrics) -> SceneRect {
    SceneRect {
        left: slot.left + metrics.padding,
        width: (slot.width - metrics.padding * 2.0).max(1.0),
        ..workspace.bar_pill_rect(slot, metrics)
    }
}

/// The label box of hint text from `left`, `width` wide, on `row`: as tall as the hints bar and
/// centred on the text's terminal-height line at the row's top, so the text keeps its place and
/// clips at the bar, not at that line.
fn hint_label_box(
    hints: &ShortcutHintsScene,
    row: SceneRect,
    left: f32,
    width: f32,
    metrics: CellMetrics,
) -> SceneRect {
    let line = chrome_title_metrics(metrics).line_height;
    let height = hints.rect.height.max(line);
    SceneRect {
        left,
        top: row.top + (line - height) / 2.0,
        width,
        height,
    }
}

/// The pixels a chip label in `label` may draw: the chip's height, not its line's, within `clip`.
fn chip_label_bounds(label: SceneRect, clip: SceneRect) -> Option<TextBounds> {
    SceneRect {
        width: label.width.max(1.0),
        ..label
    }
    .intersection(clip)
    .map(super::text_clip_bounds)
}

/// The top at which `buffer`, one header line shaped `line_height` tall, draws in `chip`:
/// centred there. Only when the face's descent would pass the chip's bottom, as a face taller
/// than the chip at a large font size can, it moves by whole pixels to centre the label's own ink
/// in the chip instead, or to keep the descenders inside when that ink is taller than the chip.
fn chip_label_top(
    font_system: &mut FontSystem,
    swash_cache: &mut SwashCache,
    buffer: &mut Buffer,
    chip: SceneRect,
    line_height: f32,
) -> f32 {
    let top = chip.top + (chip.height - line_height) / 2.0;
    let line_y = buffer.layout_runs().next().map(|run| run.line_y);
    let descent = buffer
        .line_layout(font_system, 0)
        .and_then(|lines| lines.first())
        .map(|line| line.max_descent);
    let (Some(line_y), Some(descent)) = (line_y, descent) else {
        return top;
    };
    // Glyphon puts the baseline at the truncated top plus the rounded line offset.
    let baseline = top.trunc() + line_y.round();
    if baseline + descent <= chip.bottom() {
        return top;
    }
    // The label's ink rows from its baseline.
    let mut ink: Option<(i32, i32)> = None;
    for glyph in buffer.layout_runs().flat_map(|run| run.glyphs) {
        let physical = glyph.physical((0.0, 0.0), 1.0);
        let Some(image) = swash_cache.get_image(font_system, physical.cache_key) else {
            continue;
        };
        if image.placement.height == 0 {
            continue;
        }
        let glyph_top = physical.y - image.placement.top;
        let glyph_bottom = glyph_top + image.placement.height as i32;
        ink = Some(ink.map_or((glyph_top, glyph_bottom), |(top, bottom)| {
            (top.min(glyph_top), bottom.max(glyph_bottom))
        }));
    }
    let Some((ink_top, ink_bottom)) = ink else {
        return top;
    };
    let rows = super::text_clip_bounds(chip);
    let centred = (rows.top + rows.bottom - ink_top - ink_bottom).div_euclid(2);
    top + (centred.min(rows.bottom - ink_bottom) as f32 - baseline)
}

/// Direct row- and chip-size rasters preserve artwork edges, and other sizes use each mark's fallback source.
fn product_mark_raster(id: u16, width: u16, height: u16) -> Option<&'static [u8]> {
    if matches!(id, CLAUDE_SPARK_ID | GEMINI_MARK_ID) {
        let sources: [&[u8]; 5] = if id == CLAUDE_SPARK_ID {
            [
                CLAUDE_SPARK_RGBA_16,
                CLAUDE_SPARK_RGBA_20,
                CLAUDE_SPARK_RGBA_24,
                CLAUDE_SPARK_RGBA_32,
                CLAUDE_SPARK_RGBA_104,
            ]
        } else {
            [
                GEMINI_SYMBOL_RGBA_16,
                GEMINI_SYMBOL_RGBA_20,
                GEMINI_SYMBOL_RGBA_24,
                GEMINI_SYMBOL_RGBA_32,
                GEMINI_SYMBOL_RGBA_104,
            ]
        };
        return Some(
            sources[match (width, height) {
                (16, 16) => 0,
                (20, 20) => 1,
                (24, 24) => 2,
                (32, 32) => 3,
                _ => 4,
            }],
        );
    }
    let sources: [&[u8]; 4] = match id {
        CLAUDE_CODE_ID => [
            CLAUDE_CODE_RGBA_22,
            CLAUDE_CODE_RGBA_33,
            CLAUDE_CODE_RGBA_44,
            CLAUDE_CODE_RGBA_256,
        ],
        CODEX_SYMBOL_ID => [
            CODEX_SYMBOL_RGBA_22,
            CODEX_SYMBOL_RGBA_33,
            CODEX_SYMBOL_RGBA_44,
            CODEX_SYMBOL_RGBA_104,
        ],
        OPENCODE_DARK_ID => [
            OPENCODE_DARK_RGBA_22,
            OPENCODE_DARK_RGBA_33,
            OPENCODE_DARK_RGBA_44,
            OPENCODE_DARK_RGBA_256,
        ],
        OPENCODE_LIGHT_ID => [
            OPENCODE_LIGHT_RGBA_22,
            OPENCODE_LIGHT_RGBA_33,
            OPENCODE_LIGHT_RGBA_44,
            OPENCODE_LIGHT_RGBA_256,
        ],
        ANTIGRAVITY_MARK_ID => [
            ANTIGRAVITY_RGBA_22,
            ANTIGRAVITY_RGBA_33,
            ANTIGRAVITY_RGBA_44,
            ANTIGRAVITY_RGBA_256,
        ],
        _ => return None,
    };
    Some(
        sources[match (width, height) {
            (22, 22) => 0,
            (33, 33) => 1,
            (44, 44) => 2,
            _ => 3,
        }],
    )
}

/// Area-averages a provider or app mark, or the Eon icon when Eon supplied one, to the
/// requested physical pixels. Colour sources use premultiplied RGBA.
pub(super) fn rasterize_bar_icon(
    request: RasterizeCustomGlyphRequest,
    eon_icon: Option<&[u8]>,
) -> Option<RasterizedCustomGlyph> {
    if let Some(id) = request.id.checked_sub(MARK_OUTLINE_OFFSET) {
        product_mark_raster(id, 22, 22)?;
        let pad = usize::from(request.width.min(request.height).saturating_sub(2) / 32 + 1);
        let (w, h) = (usize::from(request.width), usize::from(request.height));
        let (iw, ih) = (w.checked_sub(pad * 2)?, h.checked_sub(pad * 2)?);
        let mut req = request;
        (req.id, req.width, req.height) = (id, iw as u16, ih as u16);
        let inner = rasterize_bar_icon(req, None)?;
        let mut data = vec![0; w * h];
        for (i, out) in data.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            for sy in y.saturating_sub(pad * 2)..=y.min(ih - 1) {
                for sx in x.saturating_sub(pad * 2)..=x.min(iw - 1) {
                    let d = (x as f32 - (sx + pad) as f32).hypot(y as f32 - (sy + pad) as f32);
                    let a = f32::from(inner.data[(sy * iw + sx) * 4 + 3]);
                    *out = (*out).max((a * (pad as f32 + 1.0 - d).clamp(0.0, 1.0)).round() as u8);
                }
            }
        }
        return Some(RasterizedCustomGlyph {
            data,
            content_type: ContentType::Mask,
        });
    }
    let (source, channels, content_type): (&[u8], usize, _) = match request.id {
        OPENAI_BLOSSOM_ID => (OPENAI_BLOSSOM_ALPHA, 1, ContentType::Mask),
        GENERIC_AGENT_ID | GENERIC_AGENT_OUTLINE_ID => (GENERIC_AGENT_ALPHA, 1, ContentType::Mask),
        // Premultiplied, so averaging never bleeds a clear pixel's colour into the mark.
        EON_ICON_ID => (eon_icon?, 4, ContentType::Color),
        id => (
            product_mark_raster(id, request.width, request.height)?,
            4,
            ContentType::Color,
        ),
    };
    let size = (source.len() / channels).isqrt();
    let width = usize::from(request.width);
    let height = usize::from(request.height);
    if width == 0 || height == 0 {
        return None;
    }
    let mut data = vec![0; width * height * channels];
    for y in 0..height {
        let top = y * size / height;
        let bottom = ((y + 1) * size).div_ceil(height).max(top + 1).min(size);
        for x in 0..width {
            let left = x * size / width;
            let right = ((x + 1) * size).div_ceil(width).max(left + 1).min(size);
            let mut sums = [0_u64; 4];
            let count = ((right - left) * (bottom - top)) as u64;
            for source_y in top..bottom {
                for source_x in left..right {
                    let pixel = (source_y * size + source_x) * channels;
                    for (sum, value) in sums.iter_mut().zip(&source[pixel..pixel + channels]) {
                        *sum += u64::from(*value);
                    }
                }
            }
            let pixel = &mut data[(y * width + x) * channels..][..channels];
            if let [red, green, blue, alpha] = pixel {
                // Glyphon blends colour glyphs with straight alpha.
                let coverage = sums[3];
                for (channel, sum) in [red, green, blue].into_iter().zip(sums) {
                    *channel = (sum * 255 + coverage / 2)
                        .checked_div(coverage)
                        .map_or(0, |value| value.min(255) as u8);
                }
                *alpha = (coverage / count) as u8;
            } else {
                pixel[0] = (sums[0] / count) as u8;
            }
        }
    }
    if matches!(request.id, GENERIC_AGENT_ID | GENERIC_AGENT_OUTLINE_ID) {
        if let Some(peak @ 1..=254) = data.iter().copied().max() {
            for a in &mut data {
                *a = ((u16::from(*a) * 255 + u16::from(peak) / 2) / u16::from(peak)) as u8;
            }
        }
        if request.id == GENERIC_AGENT_OUTLINE_ID {
            let base = data.clone();
            for (i, a) in data.iter_mut().enumerate() {
                let (x, y) = (i % width, i / width);
                let at = |ok: bool, idx: usize| if ok { base[idx] } else { 0 };
                *a = (*a)
                    .max(at(x > 0, i.wrapping_sub(1)))
                    .max(at(x + 1 < width, i + 1))
                    .max(at(y > 0, i.wrapping_sub(width)))
                    .max(at(y + 1 < height, i + width))
                    .saturating_mul(2);
            }
        }
    }
    Some(RasterizedCustomGlyph { data, content_type })
}

/// A working badge's phases, Nova's braille frames ⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏, each as its offset from
/// U+2800: dot n, numbered down the left column (1–3) and then the right (4–6), is bit n − 1.
const SPINNER_FRAMES: [u8; 10] = [0x0B, 0x19, 0x39, 0x38, 0x3C, 0x34, 0x26, 0x27, 0x07, 0x0F];

/// An animated badge within the static rectangle vertices: a tick rewrites only these
/// bytes, which keep their length in every phase. The badge lies wholly inside its clip, so the
/// rewrite needs none.
struct SpinnerSlot {
    offset: usize,
    length: usize,
    badge: TabBadge,
    color: SceneColor,
    outline: Option<SceneColor>,
    row: bool,
}

/// The animated badges in the current static vertices and the phase they are drawn at. On a
/// software adapter, where every turn re-rasterizes the whole frame, or when Eon turns the
/// animation off, there is no phase: Working and Background badges are drawn still and never tick (VEN-C21).
/// Working and background badges take the window's focus color.
pub(super) struct Spinners {
    slots: Vec<SpinnerSlot>,
    phase: Option<usize>,
    focus: SceneColor,
}

/// Whether Working and Background badges animate: only on a hardware adapter, and only while
/// `--animate-working-badge` is true (VEN-C21).
pub(super) fn spinners_turn(device: wgpu::DeviceType, animate: bool) -> bool {
    animate && device != wgpu::DeviceType::Cpu
}

impl Spinners {
    pub(super) fn new(turning: bool, focus_color: SceneColor) -> Self {
        Self {
            slots: Vec::new(),
            phase: turning.then_some(0),
            focus: focus_color,
        }
    }

    pub(super) fn clear(&mut self) {
        self.slots.clear();
    }

    /// Resolve contrast before pulse opacity and stale dimming; spinner ticks retain the same colour and contour.
    fn push_badge(&mut self, badge: TabBadge, backing: Backing, rectangles: &mut RectangleBatch) {
        if !badge_inside(badge, rectangles.clip) {
            return;
        }
        let row = !matches!(backing, Backing::BarPill(_));
        let base = match badge.state {
            AttentionState::NeedsInput => palette::DARK.attention_needs_input,
            AttentionState::Error => palette::DARK.attention_error,
            AttentionState::Finished => palette::DARK.attention_finished,
            AttentionState::Working | AttentionState::Background => self.focus,
            AttentionState::Idle | AttentionState::Unavailable => palette::DARK.attention_idle,
        };
        let (color, outline) = match backing.ink(base, 3.0) {
            Some(color) => (color, None),
            None => (base, Some(contrast_extreme(base))),
        };
        let offset = rectangles.bytes.len();
        push_badge_glyph(rectangles, badge, self.phase, color, outline, row);
        let length = rectangles.bytes.len() - offset;
        if matches!(
            badge.state,
            AttentionState::Working | AttentionState::Background
        ) && self.phase.is_some()
            && length > 0
        {
            self.slots.push(SpinnerSlot {
                offset,
                length,
                badge,
                color,
                outline,
                row,
            });
        }
    }

    fn push_edge_badge(
        &mut self,
        badge: TabBadge,
        pills: impl IntoIterator<Item = (SceneRect, SceneColor)>,
        rectangles: &mut RectangleBatch,
    ) {
        let fill = pills
            .into_iter()
            .filter(|(pill, _)| {
                CardFill {
                    bounds: *pill,
                    radius: tokens::capsule_radius(pill.height),
                }
                .bands()
                .any(|band| band.intersection(badge.rect).is_some())
            })
            .map(|(_, fill)| fill)
            .max_by(|left, right| {
                contrast_ratio(*left, palette::DARK.bar_background)
                    .total_cmp(&contrast_ratio(*right, palette::DARK.bar_background))
            })
            .unwrap_or(palette::DARK.bar_background);
        self.push_badge(badge, Backing::BarPill(fill), rectangles);
    }
}

/// Whether a badge lies wholly inside `clip`. One that crosses an edge of the tab viewport is
/// hidden past it, and that edge's badge stands for it; it is not drawn, so no clipped spinner
/// keeps ticking.
fn badge_inside(badge: TabBadge, clip: Option<SceneRect>) -> bool {
    clip.is_none_or(|clip| {
        badge.rect.left >= clip.left
            && badge.rect.right() <= clip.right()
            && badge.rect.top >= clip.top
            && badge.rect.bottom() <= clip.bottom()
    })
}

/// Stacked hollow windows distinguish popup agents from checkboxes and round attention glyphs.
fn push_popup_marker(
    rectangles: &mut RectangleBatch,
    rect: SceneRect,
    stroke: f32,
    color: SceneColor,
) {
    let size = rect.width.min(rect.height).floor();
    if size <= 0.0 {
        return;
    }
    let side = (size * 2.0 / 3.0).round();
    let offset = size - side;
    let front = SceneRect {
        left: rect.left.round() + offset,
        top: rect.top.round(),
        width: side,
        height: side,
    };
    let back = SceneRect {
        left: rect.left.round(),
        top: front.top + offset,
        ..front
    };
    let radius = tokens::rounded_square_radius(side);
    // Keep tiny squares hollow when the configured card stroke would fill them.
    let stroke = stroke.min(((side - 1.0) / 2.0).floor().max(1.0));
    let mask = CardFill {
        bounds: front,
        radius,
    }
    .bands()
    .collect::<Vec<_>>();
    for (rect, alpha) in rounded_outline_rects(back, radius, stroke) {
        for rect in super::uncovered(rect, &mask) {
            rectangles.push(rect.left, rect.top, rect.width, rect.height, color, alpha);
        }
    }
    rectangles.push_rounded_outline_width(front, radius, stroke, color);
}

/// Paint the row and badge together, returning text colours and their resolved backing.
fn push_attention_row_surface(
    row: &crate::SidebarRow,
    hovered: bool,
    radius: f32,
    surface: Backing,
    spinners: &mut Spinners,
    rectangles: &mut RectangleBatch,
) -> (SceneColor, SceneColor, Backing) {
    let background = surface.nominal();
    let fill = if row.focused || hovered {
        let hover = palette::DARK.chrome_highlight;
        Some(if contrast_ratio(hover, background) >= 1.5 {
            hover
        } else {
            blend_to_contrast(background, background, 1.5)
        })
    } else {
        None
    };
    if let Some(fill) = fill {
        rectangles.push_rounded(row.rect, radius, fill);
    }
    // Snap inward so fractional list clipping cannot soften the one-pixel strokes.
    let mut outline = SceneRect {
        left: row.rect.left.ceil(),
        top: row.rect.top.ceil(),
        width: row.rect.right().floor() - row.rect.left.ceil(),
        height: row.rect.bottom().floor() - row.rect.top.ceil(),
    };
    let mut outline_radius = radius.round();
    if row.current {
        let current = blend_to_contrast(spinners.focus, background, 3.0);
        rectangles.push_rounded_outline(outline, outline_radius, current);
        outline.left += 1.0;
        outline.top += 1.0;
        outline.width -= 2.0;
        outline.height -= 2.0;
        outline_radius = (outline_radius - 1.0).max(0.0);
    }
    if row.focused {
        let focus = blend_to_contrast(palette::DARK.accent, fill.unwrap_or(background), 3.0);
        rectangles.push_rounded_outline(outline, outline_radius, focus);
    }
    let backing = fill.map_or(surface, Backing::Surface);
    spinners.push_badge(row.glyph, backing, rectangles);
    let (title, detail): (PaletteRole, PaletteRole) = if row.current {
        (|p| p.primary_text, |p| p.primary_text)
    } else if row.glyph.dimmed {
        (|p| p.secondary_text, |p| p.tertiary_text)
    } else {
        (|p| p.primary_text, |p| p.secondary_text)
    };
    let ink = |r| resolved_text_ink(backing, r);
    (ink(title), ink(detail), backing)
}

/// Draws one attention badge's glyph in its resolved `color`: ◆ needs input, ✕ error, ✓ finished, the
/// braille frame at `phase` for working, or the first frame without one, three pulsing round dots for
/// background, and, in sidebar rows, ○ idle and · unavailable. Quads keep the
/// glyphs independent of fonts.
fn push_badge_glyph(
    rectangles: &mut RectangleBatch,
    badge: TabBadge,
    phase: Option<usize>,
    color: SceneColor,
    outline: Option<SceneColor>,
    row: bool,
) {
    let ring = (badge.rect.width / 12.0).floor();
    // Leave room for the contour inside the clip, even on small badges.
    let ring = if outline.is_some() {
        ring.max(1.0).min(badge.rect.width / 4.0)
    } else {
        ring
    };
    let glyph = SceneRect {
        left: badge.rect.left + ring,
        top: badge.rect.top + ring,
        width: badge.rect.width - ring * 2.0,
        height: badge.rect.height - ring * 2.0,
    };
    let alpha = if badge.dimmed { 0.45 } else { 1.0 };
    if badge.state == AttentionState::Background {
        let size = badge.rect.width.min(badge.rect.height);
        let gap = (size / 16.0).round().max(1.0).min(size / 6.0);
        let side = (size / 4.0)
            .round()
            .max(gap * 2.0)
            .min((size - 2.0 * gap) / 3.0);
        let contour = if outline.is_some() {
            ((side - gap.min(1.0)) / 2.0).min(1.0)
        } else {
            0.0
        };
        let left = badge.rect.left + ((badge.rect.width - 3.0 * side - 2.0 * gap) / 2.0).floor();
        let top = badge.rect.top + ((badge.rect.height - side) / 2.0).floor();
        let dots = std::array::from_fn::<_, 3, _>(|dot| {
            let opacity = phase.map_or(1.0, |phase| {
                let frames = tokens::BACKGROUND_PULSE_FRAMES;
                let offset = (phase % frames + frames - dot * (frames / 3)) % frames;
                let wave =
                    (1.0 + (std::f32::consts::TAU * offset as f32 / frames as f32).cos()) / 2.0;
                tokens::BACKGROUND_PULSE_MIN_ALPHA
                    + (1.0 - tokens::BACKGROUND_PULSE_MIN_ALPHA) * wave
            });
            RoundGlyph {
                line: [CursorPoint {
                    x: left + dot as f32 * (side + gap) + side / 2.0,
                    y: top + side / 2.0,
                }; 2],
                outer: side / 2.0 - contour,
                inner: 0.0,
                opacity,
            }
        });
        push_round_glyph(
            rectangles, badge.rect, &dots, color, outline, contour, alpha,
        );
        return;
    }
    if badge.state == AttentionState::Working {
        let lit = SPINNER_FRAMES[phase.unwrap_or(0) % SPINNER_FRAMES.len()];
        if row || outline.is_some() {
            push_fitted_dots(rectangles, badge.rect, (2, 3), lit, color, outline, alpha);
        } else {
            push_dots(rectangles, glyph, (2, 3), lit, color, alpha);
        }
        return;
    }
    let at = |x: f32, y: f32| CursorPoint {
        x: glyph.left + glyph.width * x,
        y: glyph.top + glyph.height * y,
    };
    let stroke = (glyph.width / 4.0).max(1.0);
    let contour = if outline.is_some() {
        (badge.rect.width / 12.0).min(1.0)
    } else {
        0.0
    };
    let round = |line, outer, inner| RoundGlyph {
        line,
        outer,
        inner,
        opacity: 1.0,
    };
    // Keep each round end and its contour inside the badge, so no edge is cut flat.
    let reach = (stroke / 2.0 + contour).min(badge.rect.width / 2.0);
    let inside = |value: f32, low: f32, high: f32| value.max(low + reach).min(high - reach);
    let stroke_between = |start: (f32, f32), end: (f32, f32)| {
        let line = [start, end].map(|(x, y)| {
            let point = at(x, y);
            CursorPoint {
                x: inside(point.x, badge.rect.left, badge.rect.right()),
                y: inside(point.y, badge.rect.top, badge.rect.bottom()),
            }
        });
        round(line, stroke / 2.0, 0.0)
    };
    let shapes = match badge.state {
        AttentionState::NeedsInput => {
            let diamond = [at(0.5, 0.0), at(1.0, 0.5), at(0.5, 1.0), at(0.0, 0.5)];
            if let Some(outline) = outline {
                push_glyph_contour(rectangles, badge.rect, diamond, color, outline, alpha);
            } else {
                rectangles.push_quad(diamond, color, alpha);
            }
            return;
        }
        AttentionState::Error => vec![
            stroke_between((0.135, 0.135), (0.865, 0.865)),
            stroke_between((0.865, 0.135), (0.135, 0.865)),
        ],
        AttentionState::Finished => vec![
            stroke_between((0.085, 0.585), (0.4, 0.88)),
            stroke_between((0.4, 0.88), (0.92, 0.19)),
        ],
        AttentionState::Idle => vec![round([at(0.5, 0.5); 2], badge.rect.width * 0.175, 0.0)],
        AttentionState::Unavailable => {
            let outer = glyph.width / 2.0;
            let inner = (outer - stroke / 2.0).max(0.0);
            vec![round([at(0.5, 0.5); 2], outer, inner)]
        }
        AttentionState::Working | AttentionState::Background => unreachable!(),
    };
    push_round_glyph(
        rectangles, badge.rect, &shapes, color, outline, contour, alpha,
    );
}

/// The distance from `point` to the segment from `a` to `b`, or to `a` where they meet.
fn segment_distance(point: CursorPoint, [a, b]: [CursorPoint; 2]) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let t = (((point.x - a.x) * dx + (point.y - a.y) * dy) / (dx * dx + dy * dy).max(f32::EPSILON))
        .clamp(0.0, 1.0);
    (point.x - a.x - t * dx).hypot(point.y - a.y - t * dy)
}

/// Everything within `outer` of `line`: a round-ended stroke, or a circle or hollow ring where its
/// ends meet. Coverage and run grouping stay independent of pulse opacity.
struct RoundGlyph {
    line: [CursorPoint; 2],
    outer: f32,
    inner: f32,
    opacity: f32,
}

/// Emit one premixed core/contour union per pixel, so soft edges never double stale opacity.
fn push_round_glyph(
    rectangles: &mut RectangleBatch,
    bounds: SceneRect,
    shapes: &[RoundGlyph],
    color: SceneColor,
    outline: Option<SceneColor>,
    contour: f32,
    alpha: f32,
) {
    const STEPS: f32 = 32.0;
    let left = bounds.left.floor() as i32;
    let right = bounds.right().ceil() as i32;
    for y in bounds.top.floor() as i32..bounds.bottom().ceil() as i32 {
        let mut start = left;
        let mut previous = None;
        for x in left..=right {
            let next = if x == right {
                None
            } else {
                let (owner, distance) = shapes
                    .iter()
                    .enumerate()
                    .map(|(i, shape)| {
                        let pixel = CursorPoint {
                            x: x as f32 + 0.5,
                            y: y as f32 + 0.5,
                        };
                        let radius = segment_distance(pixel, shape.line);
                        let distance = radius - shape.outer;
                        (
                            i,
                            if shape.inner > 0.0 {
                                distance.max(shape.inner - radius)
                            } else {
                                distance
                            },
                        )
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                let core = ((0.5 - distance).clamp(0.0, 1.0) * STEPS).round() as u8;
                let union = ((0.5 + contour - distance).clamp(0.0, 1.0) * STEPS).round() as u8;
                (union > 0).then_some((core, union, owner))
            };
            if next != previous {
                if let Some((core, union, owner)) = previous {
                    let outline = outline.unwrap_or(color);
                    let mix = |core_channel: u8, outline_channel: u8| {
                        ((f32::from(core_channel) * f32::from(core)
                            + f32::from(outline_channel) * f32::from(union - core))
                            / f32::from(union))
                        .round() as u8
                    };
                    let color = SceneColor {
                        r: mix(color.r, outline.r),
                        g: mix(color.g, outline.g),
                        b: mix(color.b, outline.b),
                    };
                    let x0 = (start as f32).max(bounds.left);
                    let x1 = (x as f32).min(bounds.right());
                    let y0 = (y as f32).max(bounds.top);
                    let y1 = (y as f32 + 1.0).min(bounds.bottom());
                    rectangles.push(
                        x0,
                        y0,
                        x1 - x0,
                        y1 - y0,
                        color,
                        f32::from(union) / STEPS * shapes[owner].opacity * alpha,
                    );
                }
                start = x;
                previous = next;
            }
        }
    }
}

/// Rasterize a convex quad and its contour once, so they never overlap.
fn push_glyph_contour(
    rectangles: &mut RectangleBatch,
    bounds: SceneRect,
    quad: [CursorPoint; 4],
    color: SceneColor,
    outline: SceneColor,
    alpha: f32,
) {
    let step = (bounds.width / 12.0).min(1.0);
    if step <= 0.0 {
        return;
    }
    let distance = |point: CursorPoint| {
        let mut positive = false;
        let mut negative = false;
        let mut distance = f32::INFINITY;
        for i in 0..4 {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            let cross = (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x);
            positive |= cross > 0.0001;
            negative |= cross < -0.0001;
            distance = distance.min(segment_distance(point, [a, b]));
        }
        if positive && negative { distance } else { 0.0 }
    };
    let (columns, rows) = (
        (bounds.width / step).ceil() as u32,
        (bounds.height / step).ceil() as u32,
    );
    let (width, height) = (bounds.width / columns as f32, bounds.height / rows as f32);
    for row in 0..rows {
        let mut start = 0;
        let mut previous = None;
        for column in 0..=columns {
            let next = if column == columns {
                None
            } else {
                let d = distance(CursorPoint {
                    x: bounds.left + (column as f32 + 0.5) * width,
                    y: bounds.top + (row as f32 + 0.5) * height,
                });
                if d == 0.0 {
                    Some(color)
                } else if d <= step {
                    Some(outline)
                } else {
                    None
                }
            };
            if next != previous {
                if let Some(color) = previous {
                    rectangles.push(
                        bounds.left + start as f32 * width,
                        bounds.top + row as f32 * height,
                        (column - start) as f32 * width,
                        height,
                        color,
                        alpha,
                    );
                }
                start = column;
                previous = next;
            }
        }
    }
}

/// Fit core, contour and a clear gap together, rather than filling the dot grid's gaps.
fn push_fitted_dots(
    rectangles: &mut RectangleBatch,
    bounds: SceneRect,
    (columns, rows): (u8, u8),
    lit: u8,
    color: SceneColor,
    outline: Option<SceneColor>,
    alpha: f32,
) {
    let count = f32::from(columns.max(rows));
    let size = bounds.width.min(bounds.height);
    let gap = (size / 16.0).round().max(1.0).min(size / 6.0);
    let side = (size / 4.0)
        .round()
        .max(gap * 2.0)
        .min((size - (count - 1.0) * gap) / count);
    let contour = ((side - gap.min(1.0)) / 2.0).min(1.0);
    let dot = side - contour * 2.0;
    let span = |n| f32::from(n) * side + (f32::from(n) - 1.0) * gap;
    let left = bounds.left + ((bounds.width - span(columns)) / 2.0).floor().max(0.0);
    let top = bounds.top + ((bounds.height - span(rows)) / 2.0).floor().max(0.0);
    for bit in 0..columns * rows {
        let x = left + f32::from(bit / rows) * (side + gap);
        let y = top + f32::from(bit % rows) * (side + gap);
        let alpha = if (lit >> bit) & 1 == 1 { alpha } else { 0.0 };
        let Some(outline) = outline else {
            rectangles.push(x, y, side, side, color, alpha);
            continue;
        };
        for (x, y, w, h) in [
            (x, y, side, contour),
            (x, y + contour + dot, side, contour),
            (x, y + contour, contour, dot),
            (x + contour + dot, y + contour, contour, dot),
        ] {
            rectangles.push(x, y, w, h, outline, alpha);
        }
        rectangles.push(x + contour, y + contour, dot, dot, color, alpha);
    }
}

/// Draws a `columns` by `rows` grid of square dots centred on the whole pixels inside `glyph`,
/// lighting the dots whose bit is set in `lit`, numbered down each column and then across, as a
/// braille cell numbers them: a Working badge's 2x3 braille frame in `color`.
/// Dots are twice as wide as the gaps between them, two pixels
/// and one at the default badge, scaled by whole pixels with the glyph. Every dot is pushed, unlit
/// ones at zero alpha, so each spinner phase writes the same vertices and only alpha changes. A
/// glyph too small for the grid keeps the dots that fit; none leave `glyph`, so the badge's clip
/// check covers them.
fn push_dots(
    rectangles: &mut RectangleBatch,
    glyph: SceneRect,
    (columns, rows): (u8, u8),
    lit: u8,
    color: SceneColor,
    alpha: f32,
) {
    let left = glyph.left.ceil();
    let top = glyph.top.ceil();
    let area = SceneRect {
        left,
        top,
        width: (glyph.right().floor() - left).max(0.0),
        height: (glyph.bottom().floor() - top).max(0.0),
    };
    // A grid of n dots spans 3n - 1 units: n dots of two and n - 1 gaps of one.
    let (width, height) = (f32::from(columns), f32::from(rows));
    let unit = (area.height / (height * 3.0 - 1.0))
        .min(area.width / (width * 3.0 - 1.0))
        .floor();
    let (dot, gap) = if unit >= 1.0 {
        (unit * 2.0, unit)
    } else if area.height >= height * 2.0 - 1.0 && area.width >= width * 2.0 - 1.0 {
        (1.0, 1.0)
    } else {
        (1.0, 0.0)
    };
    let span = |count: f32| dot * count + gap * (count - 1.0);
    let x = left + ((area.width - span(width)) / 2.0).floor().max(0.0);
    let y = top + ((area.height - span(height)) / 2.0).floor().max(0.0);
    for bit in 0..columns * rows {
        let rect = SceneRect {
            left: x + f32::from(bit / rows) * (dot + gap),
            top: y + f32::from(bit % rows) * (dot + gap),
            width: dot,
            height: dot,
        };
        if let Some(rect) = rect.intersection(area) {
            rectangles.push(
                rect.left,
                rect.top,
                rect.width,
                rect.height,
                color,
                if (lit >> bit) & 1 == 1 { alpha } else { 0.0 },
            );
        }
    }
}

impl Renderer {
    pub(super) fn workspace_pane_tabs(
        &mut self,
        workspace: &WorkspaceScene,
    ) -> Vec<Vec<Option<PaneTitleTab>>> {
        if !self.pane_frames {
            return Vec::new();
        }
        let widths = (
            physical_outline_width(self.border_width, self.metrics.scale),
            physical_outline_width(self.focus_border_width, self.metrics.scale),
        );
        if let Some(cache) = &self.pane_titles
            && cache.matches(
                workspace,
                self.metrics,
                widths,
                &self.terminal.scrollback_label,
            )
        {
            return cache.tabs.clone();
        }
        let right = workspace
            .panes
            .iter()
            .find(|pane| pane.selected)
            .and_then(|pane| {
                self.scrollback_geometry(
                    SceneRect {
                        left: pane.rect.left + self.metrics.width * 4.0,
                        width: (pane.header_content(self.metrics).width - self.metrics.width * 4.0)
                            .max(0.0),
                        ..pane.rect
                    },
                    workspace.header_viewport,
                    true,
                    None,
                )
                .map(|(rect, _)| rect.left)
            });
        let tabs = PaneTitleTab::workspace(
            &mut self.fonts.font_system,
            &mut self.swash_cache,
            self.metrics,
            workspace,
            widths,
            right,
        );
        self.pane_titles = Some(super::PaneTitleCache {
            workspace: workspace.clone(),
            metrics: self.metrics,
            widths,
            scrollback: self.terminal.scrollback_label.clone(),
            tabs: tabs.clone(),
        });
        tabs
    }

    pub(super) fn workspace_title_tabs(
        &mut self,
        workspace: &WorkspaceScene,
    ) -> Vec<Option<FrameTitleTab>> {
        FrameTitleTab::workspace(
            &mut self.fonts.font_system,
            self.metrics,
            workspace,
            self.pane_frames,
            (
                physical_outline_width(self.border_width, self.metrics.scale),
                physical_outline_width(self.focus_border_width, self.metrics.scale),
            ),
        )
        .into_iter()
        .map(|tab| tab.map(|tab| tab.with_heading(self.panel_heading)))
        .collect()
    }

    /// Steps every drawn animated badge one frame by rewriting only its own uploaded vertices,
    /// so the scene, text and terminal layers stay cached.
    pub fn turn_spinners(&mut self) {
        let Some(phase) = &mut self.spinners.phase else {
            return;
        };
        *phase = (*phase + 1) % tokens::BACKGROUND_PULSE_FRAMES;
        for slot in &self.spinners.slots {
            let mut batch = RectangleBatch::new(self.config.width, self.config.height);
            push_badge_glyph(
                &mut batch,
                slot.badge,
                self.spinners.phase,
                slot.color,
                slot.outline,
                slot.row,
            );
            debug_assert_eq!(
                batch.bytes.len(),
                slot.length,
                "badge ticks must keep their byte range"
            );
            self.queue
                .write_buffer(&self.vertices, slot.offset as u64, &batch.bytes);
        }
    }

    /// Whether the current frame draws an animated badge.
    #[must_use]
    pub fn spinning(&self) -> bool {
        !self.spinners.slots.is_empty()
    }
}

fn header_item_visual(rect: SceneRect, metrics: CellMetrics) -> SceneRect {
    let inset = tokens::chip_inset(metrics)
        .min(rect.width / 4.0)
        .min(rect.height / 4.0);
    SceneRect {
        left: rect.left + inset,
        top: rect.top + inset,
        width: (rect.width - inset * 2.0).max(0.0),
        height: (rect.height - inset * 2.0).max(0.0),
    }
}

fn push_bar_widget(rectangles: &mut RectangleBatch, visual: SceneRect) {
    rectangles.push_rounded(
        visual,
        tokens::capsule_radius(visual.height),
        palette::DARK.tab_idle,
    );
}

/// A status stroke uses the existing palette; mint remains exclusive to keyboard focus.
fn push_chip_outline(
    rectangles: &mut RectangleBatch,
    visual: SceneRect,
    color: SceneColor,
    metrics: CellMetrics,
) {
    let visual = SceneRect {
        left: visual.left.round(),
        top: visual.top.round(),
        width: visual.right().round() - visual.left.round(),
        height: visual.bottom().round() - visual.top.round(),
    };
    rectangles.push_rounded_outline_width(
        visual,
        tokens::capsule_radius(visual.height),
        physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, metrics.scale),
        color,
    );
}

fn quota_dot_color(remaining: Option<u8>, pace: Option<QuotaPace>) -> Option<SceneColor> {
    let shortfall = match pace? {
        QuotaPace::TooEarly => return Some(palette::DARK.secondary_text),
        QuotaPace::Judged {
            mostly_unused: true,
            ..
        } => return Some(palette::DARK.quota_pace_unused),
        QuotaPace::Judged { shortfall, .. } => shortfall,
    };
    let floor = if remaining == Some(0) {
        palette::DARK.quota_pace()[2].0
    } else {
        f32::NEG_INFINITY
    };
    Some(quota_pace_color(shortfall.max(floor)))
}

fn chip_outline_color(critical: bool) -> SceneColor {
    if critical {
        palette::DARK.load_critical
    } else {
        palette::DARK.card_outline
    }
}

fn tab_fill(selected: bool, hovered: bool) -> SceneColor {
    if selected {
        palette::DARK.tab_selected
    } else if hovered {
        palette::DARK.tab_hover
    } else {
        palette::DARK.tab_idle
    }
}

fn push_bar_control_surface(
    rectangles: &mut RectangleBatch,
    visual: SceneRect,
    state: HeaderButtonState,
) {
    let fill = if state.pressed {
        palette::DARK.chrome_highlight
    } else if state.hovered {
        palette::DARK.control_hover
    } else {
        palette::DARK.bar_background
    };
    let radius = tokens::capsule_radius(visual.height);
    rectangles.push_rounded(visual, radius, fill);
    if state.focused {
        rectangles.push_rounded_outline(visual, radius, palette::DARK.accent);
    }
}

pub(super) fn measure_reading_width(fonts: &mut FontSystem, metrics: CellMetrics) -> f32 {
    (0..=100)
        .map(|percent| fit_header_text(fonts, metrics, &format!("{percent}%"), f32::INFINITY).1)
        .fold(0.0, f32::max)
}

fn measure_monospace_text(
    fonts: &mut FontSystem,
    metrics: CellMetrics,
    cell_font: CellFont,
    text: &str,
) -> f32 {
    let buffer = shape_styled_text(
        fonts,
        metrics,
        cell_font,
        text,
        f32::INFINITY,
        metrics.height,
        DrawStyleKind::Monospace,
    );
    buffer
        .layout_runs()
        .map(|run| {
            run.glyphs
                .iter()
                .fold(run.line_w, |right, glyph| right.max(glyph.x + glyph.w))
        })
        .fold(0.0, f32::max)
        .ceil()
}

impl Renderer {
    pub fn set_hovered_header(&mut self, header: Option<(WorkspaceFocus, String)>) {
        self.header.hovered_header = header;
    }

    pub fn set_version_hovered(&mut self, hovered: bool) {
        self.header.version_hovered = hovered;
    }

    pub fn set_workspace_label_hovered(&mut self, hovered: bool) {
        self.header.workspace_label_hovered = hovered;
    }

    /// The shortcut hints keycap under the pointer, or whose popup it is over; whether that
    /// popup listing the group's hints shows (Escape or a press hides it until the pointer leaves
    /// them); and the popup row under the pointer.
    pub fn set_hint_group_hovered(
        &mut self,
        group: Option<usize>,
        popup: bool,
        row: Option<usize>,
    ) {
        self.header.hint_group_hovered = group;
        self.header.hint_popup = popup;
        self.header.hint_row_hovered = row;
    }

    /// The keycap popup drawn under the pointer at `x`, `y`: its group, and the row there.
    #[must_use]
    pub fn hint_popup_at(&self, x: f32, y: f32) -> Option<(usize, Option<usize>)> {
        self.hint_popup_hit.as_ref()?.at(x, y)
    }

    pub fn set_cpu_hovered(&mut self, hovered: bool) {
        self.header.cpu_hovered = hovered;
    }

    pub fn set_ram_hovered(&mut self, hovered: bool) {
        self.header.ram_hovered = hovered;
    }

    pub fn set_gpu_hovered(&mut self, hovered: bool) {
        self.header.gpu_hovered = hovered;
    }

    pub fn set_disk_hovered(&mut self, hovered: bool) {
        self.header.disk_hovered = hovered;
    }

    pub fn set_clock_hovered(&mut self, hovered: bool) {
        self.header.clock_hovered = hovered;
    }

    pub fn set_quota_hovered(&mut self, hovered: Option<usize>) {
        self.header.quota_hovered = hovered;
    }

    pub fn set_pressed_pane_action(&mut self, action: Option<(String, crate::PaneHeaderAction)>) {
        self.header.pressed_pane = action;
    }

    pub fn set_pressed_heading(&mut self, action: Option<crate::HeadingAction>) {
        self.header.pressed_heading = action;
    }

    pub fn set_pressed_header(&mut self, control: Option<WorkspaceHeaderControl>) {
        self.header.pressed_header = control;
    }

    /// Fit the scene's canonical label using the same typography as its header.
    pub fn fit_tab_text(&mut self, label: &str) -> (String, f32) {
        let width = WorkspaceScene::tab_text_width(self.size(), self.metrics);
        fit_header_text(&mut self.fonts.font_system, self.metrics, label, width)
    }

    fn card_backing(&self, fill: SceneColor) -> Backing {
        Backing::card(fill, self.background_opacity, self.config.format.is_srgb())
    }

    /// Draws one sidebar or inbox row over `surface`, what its badge sits on unless the row is
    /// highlighted.
    fn push_attention_row(
        &mut self,
        row: &crate::SidebarRow,
        list: SceneRect,
        hovered: bool,
        surface: Backing,
        rectangles: &mut RectangleBatch,
    ) {
        let line = self.metrics.height;
        if row.rect.intersection(list).is_none() {
            return;
        }
        let (title, detail, backing) = push_attention_row_surface(
            row,
            hovered,
            tokens::inner_radius(self.metrics),
            surface,
            &mut self.spinners,
            rectangles,
        );
        self.push_row_icon(row, list, backing, rectangles);
        if let Some(marker) = row.popup_marker {
            push_popup_marker(
                rectangles,
                marker,
                physical_outline_width(self.border_width, self.metrics.scale),
                title,
            );
        }
        let text_width = (row.text_right - row.text_left).max(0.0);
        let text_top = row.rect.top + tokens::attention_row_gap(self.metrics) / 2.0;
        for (index, (text, color)) in [
            (Some(row.title.as_str()), title),
            (Some(row.detail.as_str()), detail),
            (row.message.as_deref(), title),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(text) = text else { continue };
            self.push_sidebar_line(
                text,
                row.text_left,
                text_top + line * index as f32,
                text_width,
                color,
                list,
            );
        }
    }

    /// One header line in `label`, whose height is its chip's, as `chip_label_top` places it.
    /// It clips at the chip and `clip`, not at its terminal-height line, which can be shorter
    /// than the face's ascent and descent.
    fn push_chip_label(
        &mut self,
        text: &str,
        label: SceneRect,
        color: SceneColor,
        clip: SceneRect,
    ) {
        let Some(bounds) = chip_label_bounds(label, clip) else {
            return;
        };
        let width = label.width.max(1.0);
        let line_height = chrome_title_metrics(self.metrics).line_height;
        let pushed = self.text.len();
        self.push_text(
            text,
            label.left,
            label.top,
            width,
            line_height,
            color,
            DrawStyleKind::Status(Wrap::None),
        );
        for placed in &mut self.text[pushed..] {
            placed.top = chip_label_top(
                &mut self.fonts.font_system,
                &mut self.swash_cache,
                placed.buffer.mutable(),
                label,
                line_height,
            );
            placed.bound_left = bounds.left;
            placed.bound_top = bounds.top;
            placed.right = bounds.right;
            placed.bottom = bounds.bottom;
        }
    }

    /// Scene widths reserve the dot and gap; chip label placement keeps its ink clear.
    fn push_chip_dot(
        &mut self,
        rectangles: &mut RectangleBatch,
        slot: SceneRect,
        visual: SceneRect,
        text_index: usize,
        color: Option<SceneColor>,
        ring: bool,
    ) {
        let Some(color) = color else { return };
        let Some(text) = self.text.get(text_index) else {
            return;
        };
        let Some(ink) = buffer_ink(
            &mut self.fonts.font_system,
            &mut self.swash_cache,
            &text.buffer,
        ) else {
            return;
        };
        let size = tokens::chip_dot_size(self.metrics);
        let dot = SceneRect {
            left: (slot.right() - self.metrics.padding - size).round(),
            top: (text.top.trunc() + (ink.1 + ink.3) as f32 / 2.0 - size / 2.0).round(),
            width: size,
            height: size,
        };
        debug_assert!(dot.left >= visual.left && dot.right() <= visual.right());
        debug_assert!(dot.top >= visual.top && dot.bottom() <= visual.bottom());
        debug_assert!(text.left + ink.2 as f32 <= dot.left);
        let radius = tokens::capsule_radius(size);
        if ring {
            let stroke = physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, self.metrics.scale);
            rectangles.push_rounded_outline_width(dot, radius, stroke, color);
        } else {
            rectangles.push_rounded(dot, radius, color);
        }
    }

    /// One line of agent sidebar text within the scene's reserved text area.
    fn push_sidebar_line(
        &mut self,
        text: &str,
        left: f32,
        top: f32,
        width: f32,
        color: SceneColor,
        clip: SceneRect,
    ) {
        if width <= 0.0 {
            return;
        }
        let height = chrome_title_metrics(self.metrics).text_height;
        self.push_text_clipped(
            text,
            left,
            top,
            width,
            width,
            height,
            color,
            DrawStyleKind::Status(Wrap::None),
            clip,
        );
    }

    /// The widest bar percentage through 100% for this renderer's current fonts, metrics and scale.
    pub fn reading_width(&self) -> f32 {
        self.reading_width
    }

    /// Measure an exact, non-truncated Eon Bar fact label with header typography.
    pub fn measure_header_text(&mut self, label: &str) -> (String, f32) {
        self.fit_header_text(label, f32::INFINITY)
    }

    /// Measure the complete label in the same monospace typography used to draw it.
    pub fn measure_monospace_text(&mut self, text: &str) -> f32 {
        measure_monospace_text(
            &mut self.fonts.font_system,
            self.metrics,
            self.cell_font,
            text,
        )
    }

    /// Fit header text to `width` pixels with header typography, as tab labels are.
    pub fn fit_header_text(&mut self, label: &str, width: f32) -> (String, f32) {
        fit_header_text(&mut self.fonts.font_system, self.metrics, label, width)
    }

    /// Fit header text to `width` pixels, eliding only after its first `prefix` bytes.
    pub fn fit_header_text_after(
        &mut self,
        label: &str,
        prefix: usize,
        width: f32,
    ) -> (String, f32) {
        let fonts = &mut self.fonts.font_system;
        crate::contour::fit_header_text_after(fonts, self.metrics, label, prefix, width)
    }

    /// The tooltip of the hovered bar item, or the popup of the hovered shortcut hints keycap.
    pub(super) fn build_header_tooltip(
        &mut self,
        workspace: &WorkspaceScene,
        rectangles: &mut RectangleBatch,
    ) {
        let padding = self.metrics.padding;
        if let Some(hints) = &workspace.hints
            && self.header.hint_popup
            && let Some((index, group)) = self
                .header
                .hint_group_hovered
                .and_then(|index| Some((index, hints.groups.get(index)?)))
        {
            self.build_hint_popup(
                workspace,
                hints.rect.top - tokens::tooltip_gap(self.metrics),
                index,
                group,
                rectangles,
            );
            return;
        }
        let hovered_tab = workspace
            .tabs
            .iter()
            .find(|tab| self.header.hovers(WorkspaceFocus::Tabs, &tab.id));
        let hovered_pane = self.header.hovered_header.as_ref().and_then(|(focus, id)| {
            let WorkspaceFocus::PaneAction(action) = focus else {
                return None;
            };
            let (rect, enabled) = workspace.pane_action(id, *action)?;
            let pane = workspace
                .column_panes()
                .flat_map(|(panes, _)| panes)
                .find(|pane| pane.id == *id)?;
            pane.visible_actions()?;
            let mut label = action.label(pane.label(), workspace.zoomed_pane().is_some());
            if !enabled {
                label.push_str(" — unavailable in a one-pane tab");
            }
            Some((label, rect))
        });
        let hovered_pane = hovered_pane.or_else(|| {
            let (WorkspaceFocus::HeadingAction(action), _) = self.header.hovered_header.as_ref()?
            else {
                return None;
            };
            Some((
                workspace.heading_action_label(*action),
                workspace.heading_action(*action)?,
            ))
        });
        let (label, anchor) = if let Some((label, rect)) = &hovered_pane {
            (label.as_str(), *rect)
        } else if let Some(quota) = self
            .header
            .quota_hovered
            .and_then(|index| workspace.quotas.get(index))
        {
            (quota.tooltip.as_str(), quota.rect)
        } else if self.header.version_hovered
            && let Some(version) = &workspace.version
        {
            (version.tooltip.as_str(), version.rect)
        } else if self.header.cpu_hovered
            && let Some(cpu) = &workspace.cpu
        {
            (cpu.tooltip.as_str(), cpu.rect)
        } else if self.header.ram_hovered
            && let Some(ram) = &workspace.ram
        {
            (ram.tooltip.as_str(), ram.rect)
        } else if self.header.gpu_hovered
            && let Some(gpu) = &workspace.gpu
        {
            (gpu.tooltip.as_str(), gpu.rect)
        } else if self.header.disk_hovered
            && let Some(disk) = &workspace.disk
        {
            (disk.tooltip.as_str(), disk.rect)
        } else if self.header.clock_hovered
            && let Some(clock) = &workspace.clock
        {
            (clock.tooltip.as_str(), clock.rect)
        } else if let Some(tab) = hovered_tab {
            (tab.accessible_label(), tab.rect)
        } else if let Some((label, tooltip)) = workspace
            .workspace_label
            .as_ref()
            .and_then(|label| Some((label, label.tooltip.as_deref()?)))
            .filter(|_| self.header.workspace_label_hovered)
        {
            (tooltip, label.rect)
        } else if let Some(control) = workspace
            .header_controls()
            .find(|control| self.header.hovers(WorkspaceFocus::Header(control.kind), ""))
        {
            (control.label.as_str(), control.rect)
        } else {
            return;
        };
        let edge = if hovered_pane.is_some() {
            if anchor.top > self.config.height as f32 / 2.0 {
                TooltipEdge::Above(anchor.top - tokens::tooltip_gap(self.metrics))
            } else {
                TooltipEdge::Below(anchor.bottom() + tokens::tooltip_gap(self.metrics))
            }
        } else {
            tooltip_edge(workspace, anchor, self.metrics)
        };
        let (width, height) = self.tooltip_room(workspace, edge);
        if width <= padding * 2.0 || height <= padding * 2.0 {
            return;
        }
        let first = self.text.len();
        self.push_text(
            label,
            padding,
            padding,
            width - padding * 2.0,
            height - padding * 2.0,
            palette::DARK.primary_text,
            DrawStyleKind::Status(Wrap::WordOrGlyph),
        );
        let Some(text) = self.text.get(first) else {
            return;
        };
        let mut text_width = 0.0_f32;
        let mut text_height = 0.0_f32;
        for run in text.buffer.layout_runs() {
            text_width = text_width.max(run.line_w);
            text_height = text_height.max(run.line_top + run.line_height);
        }
        self.place_tooltip(
            first,
            (text_width.ceil() + padding * 2.0).min(width),
            (text_height.ceil() + padding * 2.0).min(height),
            anchor.left,
            edge,
            rectangles,
        );
    }

    fn tooltip_room(&self, workspace: &WorkspaceScene, edge: TooltipEdge) -> (f32, f32) {
        tooltip_room(
            PhysicalSize::new(self.config.width, self.config.height),
            self.metrics,
            workspace,
            edge,
        )
    }

    /// Lists a hovered keycap's hints above it in sections side by side, each key with its
    /// short label; columns that do not fit give way to a pointer at full help. The row under the
    /// pointer shows what it does as full help says it in a box just above, when that says more.
    fn build_hint_popup(
        &mut self,
        workspace: &WorkspaceScene,
        bottom: f32,
        index: usize,
        group: &ShortcutHintGroup,
        rectangles: &mut RectangleBatch,
    ) {
        let padding = self.metrics.padding;
        let line = chrome_title_metrics(self.metrics).line_height;
        let edge = TooltipEdge::Above(bottom);
        let (room, height) = self.tooltip_room(workspace, edge);
        if room <= padding * 2.0 {
            return;
        }
        let Some(columns) = hint_popup_layout(
            group,
            (height - padding * 2.0) / line,
            room,
            padding,
            |text| self.measure_header_text(text).1.ceil(),
        ) else {
            return;
        };
        let width = (columns
            .iter()
            .map(|column| column.width + padding)
            .sum::<f32>()
            + padding)
            .min(room);
        let lines = columns
            .iter()
            .map(|column| column.lines.len())
            .max()
            .unwrap_or_default();
        let first = self.text.len();
        let mut rows = Vec::new();
        let mut left = padding;
        for column in &columns {
            for (number, entry) in column.lines.iter().enumerate() {
                let top = padding + line * number as f32;
                match *entry {
                    HintPopupLine::Title(None) => {}
                    HintPopupLine::Title(Some(title)) => {
                        self.push_text(
                            title,
                            left,
                            top,
                            column.width.max(1.0),
                            line,
                            palette::DARK.hint_popup_text,
                            DrawStyleKind::PopupLabel,
                        );
                    }
                    HintPopupLine::Row(key, label, row) => {
                        self.push_text(
                            key,
                            left,
                            top,
                            column.keys.max(1.0),
                            line,
                            palette::DARK.hint_popup_text,
                            DrawStyleKind::Status(Wrap::None),
                        );
                        self.push_text(
                            label,
                            left + column.keys + padding,
                            top,
                            (column.width - column.keys - padding).max(1.0),
                            line,
                            palette::DARK.primary_text,
                            DrawStyleKind::Status(Wrap::None),
                        );
                        if let Some(row) = row {
                            rows.push((
                                SceneRect {
                                    left,
                                    top,
                                    width: column.width,
                                    height: line,
                                },
                                row,
                            ));
                        }
                    }
                }
            }
            left += column.width + padding;
        }
        let popup = self.place_tooltip(
            first,
            width,
            line * lines as f32 + padding * 2.0,
            group.rect.left,
            edge,
            rectangles,
        );
        let bar = workspace
            .hints
            .as_ref()
            .map_or(popup.bottom(), |hints| hints.rect.top);
        self.hint_popup_hit = Some(HintPopupHit::new(index, popup, bar, rows));
        let Some(row) = self
            .header
            .hint_row_hovered
            .and_then(|row| group.rows.get(row))
            .filter(|row| row.description != row.short)
        else {
            return;
        };
        let top = workspace.header.bottom();
        let inner = (width - padding * 2.0).max(1.0);
        // The whole wrapped text decides whether the box fits; none of it is cut.
        let text_height = wrapped_text_height(
            &mut self.fonts.font_system,
            self.metrics,
            self.cell_font,
            &row.description,
            inner,
        );
        let Some(rect) = hint_detail_rect(popup, text_height, self.metrics, top) else {
            return;
        };
        let detail = self.text.len();
        self.push_text(
            &row.description,
            padding,
            padding,
            inner,
            text_height.ceil().max(1.0),
            palette::DARK.primary_text,
            DrawStyleKind::Status(Wrap::Word),
        );
        self.place_box(detail, rect, rectangles);
        // One cover over both boxes, which share their left edge and width.
        self.text_overlay = Some((
            first,
            vec![text_bounds(SceneRect {
                height: popup.bottom() - rect.top,
                ..rect
            })],
        ));
    }

    /// Box the texts pushed since `first`, laid out from the origin, as a tooltip `width` by
    /// `height` at `anchor`'s left, kept inside the window, on the `edge` it names. It covers the
    /// text beneath it and the scrollback pill yields to it.
    fn place_tooltip(
        &mut self,
        first: usize,
        width: f32,
        height: f32,
        anchor: f32,
        edge: TooltipEdge,
        rectangles: &mut RectangleBatch,
    ) -> SceneRect {
        let tooltip = tooltip_rect(
            self.config.width as f32,
            self.metrics.padding,
            anchor,
            width,
            height,
            edge,
        );
        self.place_box(first, tooltip, rectangles);
        self.text_overlay = Some((first, vec![text_bounds(tooltip)]));
        tooltip
    }

    /// Box the texts pushed since `first`, laid out from the origin, at `rect`; the scrollback
    /// pill yields to it.
    fn place_box(&mut self, first: usize, rect: SceneRect, rectangles: &mut RectangleBatch) {
        let padding = self.metrics.padding;
        let SceneRect {
            left,
            top,
            width,
            height,
        } = rect;
        if self
            .terminal
            .scrollback_rect
            .is_some_and(|pill| pill.intersection(rect).is_some())
        {
            self.terminal.scrollback_rect = None;
        }
        for text in &mut self.text[first..] {
            text.left += left;
            text.top += top;
            text.bound_left = (left + padding).floor() as i32;
            text.right = (left + width - padding).ceil() as i32;
            text.bound_top = (top + padding).floor() as i32;
            text.bottom = (top + height - padding).ceil() as i32;
        }
        rectangles.push_rounded(
            rect,
            tokens::inner_radius(self.metrics),
            palette::DARK.tooltip_background,
        );
    }

    pub(super) fn build_dialog(&mut self, viewer: &DialogScene, rectangles: &mut RectangleBatch) {
        let first = self.text.len();
        let padding = tokens::dialog_padding(self.metrics, viewer.bounds.width);
        rectangles.clip = None;
        let stroke = physical_outline_width(self.border_width, self.metrics.scale);
        let tab = FrameTitleTab::dialog(&mut self.fonts.font_system, self.metrics, viewer, stroke)
            .map(|(card, tab)| (card, tab.with_heading(self.panel_heading)));
        let occlusion = rectangles.push_dialog_frame(viewer.bounds, padding, tab.as_ref(), stroke);
        self.text_overlay = Some((first, occlusion));

        if let Some((_, tab)) = &tab {
            self.build_frame_title(
                &tab.title,
                tab.row,
                viewer.bounds,
                palette::DARK.primary_text,
                stroke,
            );
        } else {
            self.build_border_title(
                &viewer.kind.title(),
                SceneRect {
                    left: viewer.bounds.left,
                    width: viewer.bounds.width,
                    ..viewer.title
                },
                viewer.bounds,
                (viewer.bounds.width - self.metrics.padding * 2.0).max(0.0),
                palette::DARK.primary_text,
            );
        }
        self.push_text_clipped(
            &viewer.kind.subtitle(),
            viewer.subtitle.left,
            viewer.subtitle.top,
            viewer.subtitle.width,
            viewer.subtitle.width,
            viewer.subtitle.height,
            palette::DARK.secondary_text,
            DrawStyleKind::PopupLabel,
            viewer.bounds,
        );

        rectangles.clip = Some(viewer.bounds);
        for chip in &viewer.filters {
            if chip.selected {
                let radius = tokens::dialog_radius(padding);
                rectangles.push_rounded(chip.rect, radius, palette::DARK.chrome_highlight);
                rectangles.push_rounded_outline(chip.rect, radius, palette::DARK.accent);
            }
            self.push_text_clipped(
                &format!("{} {}", chip.filter.label(), chip.count),
                chip.rect.left + tokens::dialog_chip_label_inset(padding),
                chip.rect.top + (chip.rect.height - self.metrics.height) / 2.0,
                (chip.rect.width - tokens::dialog_chip_label_margins(padding)).max(0.0),
                chip.rect.width,
                chrome_title_metrics(self.metrics).text_height,
                if chip.selected {
                    palette::DARK.primary_text
                } else {
                    palette::DARK.secondary_text
                },
                DrawStyleKind::Status(Wrap::None),
                chip.rect,
            );
        }
        rectangles.clip = Some(viewer.content);
        if let Some(empty) = viewer.empty {
            self.push_text_clipped(
                empty,
                viewer.content.left,
                viewer.content.top,
                viewer.content.width,
                viewer.content.width,
                viewer.content.height,
                palette::DARK.secondary_text,
                DrawStyleKind::Status(Wrap::WordOrGlyph),
                viewer.content,
            );
        }
        for row in &viewer.attention_rows {
            self.push_attention_row(
                row,
                viewer.content,
                false,
                Backing::Surface(palette::DARK.dialog_background),
                rectangles,
            );
        }
        if viewer.max_scroll > 0.0 {
            let track = SceneRect {
                left: viewer.content.right() - self.metrics.scale * 3.0,
                top: viewer.content.top,
                width: self.metrics.scale * 2.0,
                height: viewer.content.height,
            };
            rectangles.push_rounded(
                track,
                tokens::capsule_radius(track.width),
                palette::DARK.scrollbar_track,
            );
            rectangles.push_rounded(
                scroll_thumb(
                    track,
                    viewer.content.height,
                    viewer.scroll,
                    viewer.max_scroll,
                ),
                tokens::capsule_radius(track.width),
                palette::DARK.dialog_scroll_thumb,
            );
        }
        rectangles.clip = None;
        for (index, line) in viewer.footer().iter().enumerate() {
            self.push_text_clipped(
                line,
                viewer.content.left,
                viewer.content.bottom() + self.metrics.height * (0.35 + index as f32),
                viewer.content.width,
                viewer.content.width,
                self.metrics.height,
                palette::DARK.secondary_text,
                DrawStyleKind::PopupLabel,
                viewer.bounds,
            );
        }
    }

    pub(super) fn build_workspace(
        &mut self,
        workspace: &WorkspaceScene,
        focus: WorkspaceFocus,
        rectangles: &mut RectangleBatch,
        backgrounds: &[SceneColor],
        title_tabs: &[Option<FrameTitleTab>],
        pane_tabs: &[Vec<Option<PaneTitleTab>>],
    ) {
        rectangles.push(
            workspace.header.left,
            workspace.header.top,
            workspace.header.width,
            workspace.header.height,
            palette::DARK.bar_background,
            1.0,
        );
        if let Some(sidebar) = workspace.sidebar() {
            // The card's translucent background and outline are drawn with the pane cards'.
            let background = super::backdrop(backgrounds.last().copied());
            let backing = self.card_backing(background);
            let primary = palette::DARK.primary_text;
            let padding = self.metrics.padding;
            let text_height = chrome_title_metrics(self.metrics).text_height;
            let width = (sidebar.width - padding * 2.0).max(0.0);
            let area = workspace.sidebar_area().unwrap();
            let row = SceneRect {
                height: text_height,
                ..area
            };
            let stroke = physical_outline_width(self.border_width, self.metrics.scale);
            let tab = title_tabs.last().and_then(Option::as_ref);
            let hide = workspace.heading_action(crate::HeadingAction::HideSidebar);
            // A compact framed title crosses from the opaque frame into the card.
            let (title_color, pill) = card_heading_ink(backing, self.pane_frames && tab.is_none());
            let gap = if let Some(tab) = tab {
                self.build_frame_title(&tab.title, row, area, title_color, stroke)
            } else {
                // A compact title stops before the button.
                let width = hide.map_or(width, |hide| {
                    (hide.left - row.left - padding * 2.0).max(0.0)
                });
                self.build_border_title(SIDEBAR_TITLE, row, area, width, title_color)
            };
            self.push_heading_pill(rectangles, gap, pill);
            // Without its notch the button sits in a gap in the top edge.
            let button_gap = hide
                .filter(|_| tab.is_none_or(|tab| tab.action.is_none()))
                .map(|hide| heading_button_gap(hide, self.metrics));
            if self.pane_frames {
                let card = CardFill {
                    bounds: workspace.card_rect(area, self.metrics, self.card_stroke_width()),
                    radius: workspace.card_radius(),
                };
                let mut clip = area;
                if let Some(tab) = tab {
                    rectangles.push_title_tab_outline(
                        card,
                        tab,
                        stroke,
                        palette::DARK.card_outline,
                    );
                    clip.top = card.bounds.top + super::rounded_radius(card.bounds, card.radius);
                    clip.height = (area.bottom() - clip.top).max(0.0);
                }
                rectangles.clip = Some(clip);
                rectangles.push_card_outline(
                    card.bounds,
                    card.radius,
                    &[Some(gap), button_gap]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>(),
                    stroke,
                    palette::DARK.card_outline,
                );
                rectangles.clip = None;
            }
            self.push_heading_button(
                workspace,
                focus,
                rectangles,
                crate::HeadingAction::HideSidebar,
                "–",
                primary,
                area,
                background,
            );
            let list = workspace.sidebar_list;
            if workspace.sidebar_empty() {
                self.push_text_clipped(
                    SIDEBAR_EMPTY,
                    sidebar.left + padding,
                    list.top,
                    width,
                    width,
                    list.height,
                    card_text_ink(backing, |p| p.secondary_text),
                    DrawStyleKind::Status(Wrap::WordOrGlyph),
                    sidebar,
                );
            }
            rectangles.clip = Some(list);
            let heading_name = card_text_ink(backing, |p| p.primary_text);
            let heading_number = card_text_ink(backing, |p| p.pane_id);
            for heading in &workspace.sidebar_headings {
                let first = self.text.len();
                self.push_sidebar_line(
                    &heading.label,
                    heading.rect.left,
                    heading.rect.top,
                    heading.rect.width,
                    heading_name,
                    list,
                );
                if let Some(index) = workspace.tabs.iter().position(|tab| tab.id == heading.tab)
                    && let Some(text) = self.text.get_mut(first)
                {
                    color_label_identity(
                        text.buffer.mutable(),
                        &mut self.fonts.font_system,
                        &(index + 1).to_string(),
                        heading_number,
                    );
                }
            }
            for row in workspace.sidebar_rows() {
                let hovered = self.header.hovers(WorkspaceFocus::Sidebar, &row.target);
                self.push_attention_row(row, list, hovered, backing, rectangles);
            }
            rectangles.clip = None;
            if let Some(track) = workspace.sidebar_scroll_track(self.metrics, stroke) {
                rectangles.push_rounded(
                    scroll_thumb(
                        track,
                        list.height,
                        workspace.sidebar_scroll(),
                        workspace.sidebar_max_scroll(),
                    ),
                    tokens::capsule_radius(track.width),
                    blend_to_contrast(palette::DARK.dialog_scroll_thumb, background, 3.0),
                );
            }
        }
        if let Some(hints) = &workspace.hints {
            // The hints sit bare in the margin below the cards; only keycaps have a fill.
            let padding = self.metrics.padding;
            for (index, group) in hints.groups.iter().enumerate() {
                rectangles.push_rounded(
                    group.rect,
                    tokens::inner_radius(self.metrics),
                    if self.header.hint_group_hovered == Some(index) {
                        palette::DARK.chrome_highlight
                    } else {
                        palette::DARK.hint_keycap
                    },
                );
                let width = (group.rect.width - padding).max(0.0);
                self.push_text_clipped(
                    &group.legend,
                    group.rect.left + tokens::inner_inset(self.metrics),
                    group.rect.top,
                    width,
                    width,
                    group.rect.height,
                    palette::DARK.hint_modifier_text,
                    DrawStyleKind::Status(Wrap::None),
                    group.rect,
                );
            }
            for hint in &hints.pieces {
                for (text, left, width, color) in [
                    (
                        hint.key.as_str(),
                        hint.rect.left,
                        hint.label_offset,
                        palette::DARK.tab_text,
                    ),
                    (
                        hint.label.as_str(),
                        hint.rect.left + hint.label_offset,
                        hint.rect.width - hint.label_offset,
                        palette::DARK.secondary_text,
                    ),
                ] {
                    let label = hint_label_box(hints, hint.rect, left, width, self.metrics);
                    self.push_chip_label(
                        text,
                        label,
                        color,
                        SceneRect {
                            top: label.top,
                            height: label.height,
                            ..hint.rect
                        },
                    );
                }
            }
            // The clock and the version label are plain text in one colour at the hints' two
            // ends, each one padding from the window edge.
            for label in [&workspace.clock, &workspace.version].into_iter().flatten() {
                self.push_text_clipped(
                    &label.label,
                    label.rect.left,
                    label.rect.top,
                    label.rect.width,
                    label.rect.width,
                    label.rect.height,
                    palette::DARK.version_text,
                    DrawStyleKind::Monospace,
                    SceneRect {
                        left: label.rect.left,
                        width: label.rect.width,
                        ..hints.rect
                    },
                );
            }
        }
        rectangles.clip = Some(workspace.tab_viewport);
        for (index, tab) in workspace.tabs.iter().enumerate() {
            if tab.rect.intersection(workspace.tab_viewport).is_none() {
                continue;
            }
            let visual = workspace.bar_pill_rect(tab.rect, self.metrics);
            let radius = tokens::capsule_radius(visual.height);
            // Each tab state steps up from the last so that the pills stand out from the bar.
            let fill = tab_fill(
                tab.selected,
                self.header.hovers(WorkspaceFocus::Tabs, &tab.id),
            );
            rectangles.push_rounded(visual, radius, fill);
            if tab.selected && focus == WorkspaceFocus::Tabs {
                rectangles.push_rounded_outline(visual, radius, palette::DARK.accent);
            }
            let first = self.text.len();
            self.push_chip_label(
                tab.label(),
                chip_label_box(workspace, tab.rect, self.metrics),
                if tab.selected {
                    palette::DARK.primary_text
                } else {
                    palette::DARK.tab_text
                },
                workspace.tab_label_clip,
            );
            if !tab.selected
                && let Some(text) = self.text.get_mut(first)
            {
                color_label_identity(
                    text.buffer.mutable(),
                    &mut self.fonts.font_system,
                    &(index + 1).to_string(),
                    blend_to_contrast(palette::DARK.pane_id, fill, 4.5),
                );
            }
            if let Some(badge) = tab.badge {
                self.spinners
                    .push_badge(badge, Backing::BarPill(fill), rectangles);
            }
        }
        for badge in &workspace.edge_badges {
            let pills = workspace.tabs.iter().map(|tab| {
                (
                    workspace.bar_pill_rect(tab.rect, self.metrics),
                    tab_fill(
                        tab.selected,
                        self.header.hovers(WorkspaceFocus::Tabs, &tab.id),
                    ),
                )
            });
            self.spinners.push_edge_badge(*badge, pills, rectangles);
        }
        rectangles.clip = None;
        if let Some(icon) = workspace.eon_icon {
            let control = WorkspaceHeaderControl::WindowMenu;
            if workspace.has_control(control) {
                let visual = workspace.bar_pill_rect(icon, self.metrics);
                let radius = tokens::capsule_radius(visual.height);
                if self.header.pressed_header == Some(control) {
                    rectangles.push_rounded(visual, radius, palette::DARK.chrome_highlight);
                } else if self.header.hovers(WorkspaceFocus::Header(control), "") {
                    rectangles.push_rounded(visual, radius, palette::DARK.control_hover);
                }
                if focus == WorkspaceFocus::Header(control) {
                    rectangles.push_rounded_outline(visual, radius, palette::DARK.accent);
                }
            }
            self.text.extend(bar_icon(
                EON_ICON_ID,
                palette::DARK.version_text,
                icon,
                None,
            ));
        }
        if let Some(label) = &workspace.workspace_label {
            let visual = workspace.bar_pill_rect(label.rect, self.metrics);
            push_bar_widget(rectangles, visual);
            self.push_chip_label(
                &label.label,
                chip_label_box(workspace, label.rect, self.metrics),
                palette::DARK.primary_text,
                SceneRect {
                    top: workspace.header.top,
                    height: workspace.header.height,
                    ..label.rect
                },
            );
            if let Some(badge) = label.badge {
                self.spinners.push_badge(
                    badge,
                    Backing::BarPill(palette::DARK.tab_idle),
                    rectangles,
                );
            }
        }
        // Quota chips and readings share the tabs' band.
        for quota in &workspace.quotas {
            let visual =
                workspace.bar_pill_rect(header_item_visual(quota.rect, self.metrics), self.metrics);
            push_bar_widget(rectangles, visual);
            push_chip_outline(
                rectangles,
                visual,
                chip_outline_color(matches!(
                    quota.pace,
                    Some(QuotaPace::Judged { shortfall, .. })
                        if shortfall >= palette::DARK.quota_pace()[4].0
                )),
                self.metrics,
            );
            self.push_quota_icon(quota.provider, quota.logo);
            let label_left = quota.logo.right() + tokens::icon_gap(self.metrics);
            let label_width = (quota.rect.right()
                - self.metrics.padding
                - tokens::chip_dot_reserve(self.metrics)
                - label_left)
                .max(0.0);
            let first_text = self.text.len();
            self.push_chip_label(
                &quota.label,
                SceneRect {
                    left: label_left,
                    width: label_width,
                    ..visual
                },
                palette::DARK.secondary_text,
                quota.rect,
            );
            self.push_chip_dot(
                rectangles,
                quota.rect,
                visual,
                first_text,
                quota_dot_color(quota.remaining_percent, quota.pace),
                quota.pace == Some(QuotaPace::TooEarly),
            );
        }
        for label in [
            &workspace.cpu,
            &workspace.ram,
            &workspace.disk,
            &workspace.gpu,
        ] {
            let Some(label) = label else {
                continue;
            };
            let visual =
                workspace.bar_pill_rect(header_item_visual(label.rect, self.metrics), self.metrics);
            push_bar_widget(rectangles, visual);
            push_chip_outline(
                rectangles,
                visual,
                chip_outline_color(label.load == Load::Critical),
                self.metrics,
            );
            let icon = label.label.chars().next().map_or(0, char::len_utf8);
            let (icon, value) = label.label.split_at(icon);
            let size = self.metrics.font_size;
            let icon_box = SceneRect {
                left: label.rect.left + self.metrics.padding,
                top: visual.top + (visual.height - size) / 2.0,
                width: size,
                height: size,
            };
            let mut buf = Buffer::new(
                &mut self.fonts.font_system,
                Metrics::new(size, self.metrics.height),
            );
            let attrs = Attrs::new().family(Family::Name(NERD_FONT_FAMILY));
            buf.set_text(icon, &attrs, shaping(icon), None);
            buf.shape_until_scroll(&mut self.fonts.font_system, false);
            self.push_centered_icon(buf, icon_box, label.rect, palette::DARK.secondary_text);
            let value_left = icon_box.right() + tokens::icon_gap(self.metrics);
            let value_right =
                label.rect.right() - self.metrics.padding - tokens::chip_dot_reserve(self.metrics);
            let first_text = self.text.len();
            self.push_chip_label(
                value.trim_start(),
                SceneRect {
                    left: value_left,
                    width: (value_right - value_left).max(0.0),
                    ..visual
                },
                palette::DARK.secondary_text,
                label.rect,
            );
            self.push_chip_dot(
                rectangles,
                label.rect,
                visual,
                first_text,
                Some(load_color(label.load)),
                false,
            );
        }
        if let Some((bounds, _)) = workspace.input_lock.as_ref() {
            let visual =
                workspace.bar_pill_rect(header_item_visual(*bounds, self.metrics), self.metrics);
            push_bar_widget(rectangles, visual);
            self.push_chip_label(
                crate::scene::INPUT_LOCK_LABEL,
                SceneRect {
                    left: bounds.left + self.metrics.padding,
                    width: bounds.width - self.metrics.padding * 2.0,
                    ..visual
                },
                palette::DARK.primary_text,
                *bounds,
            );
        }
        for control in &workspace.controls {
            if control.rect.width <= 0.0 {
                continue;
            }
            // The button centres on the glyph, which Close keeps one bar edge from the window's.
            let half =
                (control.centre - control.rect.left).min(control.rect.right() - control.centre);
            let button = SceneRect {
                left: control.centre - half,
                width: half * 2.0,
                ..control.rect
            };
            let content = workspace.bar_item_rect(button, self.metrics);
            let visual = header_item_visual(content, self.metrics);
            let hovered = self.header.hovers(WorkspaceFocus::Header(control.kind), "");
            let pressed = self.header.pressed_header == Some(control.kind);
            let focused = focus == WorkspaceFocus::Header(control.kind);
            push_bar_control_surface(
                rectangles,
                visual,
                HeaderButtonState {
                    hovered,
                    pressed,
                    focused,
                    enabled: true,
                },
            );
            // Shortcuts centres its glyph's ink; Close keeps equal corner insets.
            let placed = placed_control_glyph(
                &mut self.fonts.font_system,
                &mut self.swash_cache,
                self.metrics,
                workspace,
                control,
            );
            if let Some((buffer, left, top)) = placed {
                let bounds = super::text_clip_bounds(control.rect);
                let color = if pressed || focused {
                    palette::DARK.primary_text
                } else {
                    palette::DARK.secondary_text
                };
                self.text.push(PlacedText {
                    buffer: buffer.into(),
                    custom_glyph: None,
                    left,
                    top,
                    right: bounds.right,
                    bottom: bounds.bottom,
                    bound_left: bounds.left,
                    bound_top: bounds.top,
                    color: Color::rgba(color.r, color.g, color.b, 255),
                });
                continue;
            }
            let glyph_width = self.metrics.width.min(button.width);
            self.push_text_clipped(
                control.kind.glyph(),
                control.centre - glyph_width / 2.0,
                content.top + (content.height - self.metrics.height).max(0.0) / 2.0,
                glyph_width,
                glyph_width,
                self.metrics.height.min(control.rect.height),
                if pressed || focused {
                    palette::DARK.primary_text
                } else {
                    palette::DARK.secondary_text
                },
                DrawStyleKind::Status(Wrap::None),
                control.rect,
            );
        }
        if let Some(label) = workspace.popup_label()
            && workspace.visible_terminal().is_some()
        {
            let stroke = physical_outline_width(self.border_width, self.metrics.scale);
            let card =
                workspace.card_fill(workspace.chrome, self.metrics, self.card_stroke_width());
            let primary = palette::DARK.primary_text;
            let background = super::backdrop(backgrounds.first().copied());
            let mut clip = workspace.chrome;
            let mut gaps = Vec::new();
            if let Some(row) = workspace.popup_title_row() {
                let hide = workspace.heading_action(crate::HeadingAction::HidePopup);
                let tab = FrameTitleTab::popup(
                    &mut self.fonts.font_system,
                    self.metrics,
                    workspace,
                    stroke,
                )
                .map(|tab| tab.with_heading(self.panel_heading));
                let backing = self.card_backing(background);
                // Like the Agents heading, a compact framed title also crosses the opaque frame.
                let (title_color, pill) =
                    card_heading_ink(backing, self.pane_frames && tab.is_none());
                let title = if let Some(tab) = tab {
                    rectangles.push_title_tab_outline(
                        card,
                        &tab,
                        stroke,
                        palette::DARK.card_outline,
                    );
                    let cut = card.bounds.top + super::rounded_radius(card.bounds, card.radius);
                    clip.top = cut;
                    clip.height = (workspace.chrome.bottom() - cut).max(0.0);
                    tab.title
                } else {
                    // A compact title stops before the button, which sits in its own gap.
                    let title = fit_compact_popup_title(
                        &mut self.fonts.font_system,
                        self.metrics,
                        label,
                        row,
                        hide,
                    );
                    gaps.push(title.border_gap(row, self.metrics));
                    gaps.extend(hide.map(|hide| heading_button_gap(hide, self.metrics)));
                    title
                };
                let first = self.text.len();
                let gap =
                    self.build_frame_title(&title, row, workspace.chrome, title_color, stroke);
                self.push_heading_pill(rectangles, gap, pill);
                self.capture_title(first, "popup", label);
                self.push_heading_button(
                    workspace,
                    focus,
                    rectangles,
                    crate::HeadingAction::HidePopup,
                    "–",
                    primary,
                    workspace.chrome,
                    background,
                );
            }
            rectangles.clip = Some(clip);
            rectangles.push_card_outline(
                card.bounds,
                card.radius,
                &gaps,
                stroke,
                palette::DARK.card_outline,
            );
            rectangles.clip = None;
        }
        let terminals = std::iter::once(workspace.terminal)
            .chain(workspace.other_columns.iter().map(|column| column.terminal));
        // `column_index` counts cards with the selected column's first, the order of
        // `backgrounds` and `title_tabs`; `stack_index` is the column's place from the left.
        // Cards build left to right, so Rune's captured headings read in VEN-C8's order.
        let mut cards: Vec<_> = workspace
            .column_cards()
            .zip(terminals)
            .enumerate()
            .collect();
        cards.sort_by_key(|(_, ((.., stack_index), _))| *stack_index);
        let border = physical_outline_width(self.border_width, self.metrics.scale);
        let focus_border = physical_outline_width(self.focus_border_width, self.metrics.scale);
        for (column_index, ((card, stack_label, panes, stack_index), terminal)) in cards {
            let selected_column = column_index == 0;
            let column_border = if selected_column {
                focus_border
            } else {
                border
            };
            if panes.is_empty() {
                continue;
            }
            let background = super::backdrop(backgrounds.get(column_index).copied());
            let backing = self.card_backing(background);
            let surfaces = backing.surfaces();
            let empty_gap = SceneRect {
                left: card.right(),
                ..SceneRect::default()
            };
            let fill = workspace.card_fill(card, self.metrics, self.card_stroke_width());
            let mut rules = crate::contour::pane_outlines(
                workspace,
                panes,
                terminal,
                fill,
                border,
                self.metrics,
                self.card_stroke_width(),
            )
            .into_iter()
            .map(|outline| (outline, [empty_gap; 2]))
            .collect::<Vec<_>>();
            for (index, (pane, (outline, rule_gaps))) in panes.iter().zip(&mut rules).enumerate() {
                // Only the selected column's expanded header shows selection and scrollback.
                let current = pane.selected && selected_column;
                let Some(rect) = pane.rect.intersection(workspace.header_viewport) else {
                    self.capture_reserved_pane(workspace, pane);
                    continue;
                };
                let scrollback_width = if current {
                    self.build_scrollback(
                        SceneRect {
                            left: pane.rect.left + self.metrics.width * 4.0,
                            width: (pane.header_content(self.metrics).width
                                - self.metrics.width * 4.0)
                                .max(0.0),
                            ..pane.rect
                        },
                        workspace.header_viewport,
                        true,
                        None,
                        rectangles,
                    )
                } else {
                    0.0
                };
                let width = (pane.header_content(self.metrics).width
                    - self.metrics.padding * 2.0
                    - scrollback_width)
                    .max(0.0)
                    .floor();
                let role: PaletteRole = if current {
                    |p| p.primary_text
                } else if !pane.live {
                    |p| p.dead_pane_text
                } else {
                    |p| p.secondary_text
                };
                let color = role(&palette::DARK);
                let bottom_edge = self.pane_frames && index + 1 == panes.len() && !pane.selected;
                // A hosted build captures the title at rest; Rune draws its hover.
                let hovered =
                    self.headings.is_none() && self.header.hovers(WorkspaceFocus::Panes, &pane.id);
                let title_ink = |hovered| pane_title_ink(role, hovered, bottom_edge, backing);
                let (title_color, pill_fill) = title_ink(hovered);
                let title_surfaces = pill_fill.map_or(surfaces, |fill| [fill; 2]);
                let row = if bottom_edge {
                    bottom_title_row(
                        pane.rect,
                        outline.bounds.bottom(),
                        chrome_title_metrics(self.metrics).text_height,
                    )
                } else {
                    pane.rect
                };
                let first_text = self.text.len();
                let notch = pane_tabs
                    .get(column_index)
                    .and_then(|tabs| tabs.get(index))
                    .and_then(Option::as_ref);
                let pill = if let Some(notch) = notch {
                    self.build_frame_title(
                        &notch.tab.title,
                        row,
                        rect,
                        title_color,
                        if current { focus_border } else { border },
                    )
                } else {
                    self.build_border_title(pane.label(), row, rect, width, title_color)
                };
                let id_color = pane_id_color(title_color, current, pane.live, title_surfaces);
                if id_color != title_color
                    && let Some(text) = self.text.get_mut(first_text)
                {
                    color_label_identity(
                        text.buffer.mutable(),
                        &mut self.fonts.font_system,
                        &pane.id,
                        id_color,
                    );
                }
                *rule_gaps = pane_rule_gaps(
                    pill,
                    if scrollback_width > 0.0 {
                        self.terminal.scrollback_rect.unwrap()
                    } else {
                        empty_gap
                    },
                    pane.visible_actions(),
                    notch.is_some(),
                );
                rectangles.clip = Some(rect);
                if self.headings.is_some() {
                    let ink = [false, true].map(|hovered| {
                        let (title, fill) = title_ink(hovered);
                        let surfaces = fill.map_or(surfaces, |fill| [fill; 2]);
                        (
                            title,
                            pane_id_color(title, current, pane.live, surfaces),
                            fill,
                        )
                    });
                    let ring = (notch.is_none() && current).then_some(WorkspaceFocus::Panes);
                    self.capture_pane_title(first_text, pane, rect, pill, ring, ink);
                } else if pill.width > self.metrics.padding {
                    if let Some(fill) = pill_fill {
                        rectangles.push_rounded(pill, tokens::inner_radius(self.metrics), fill);
                    }
                    if notch.is_none() && current && focus == WorkspaceFocus::Panes {
                        rectangles.push_rounded_outline(
                            pill,
                            tokens::inner_radius(self.metrics),
                            palette::DARK.accent,
                        );
                    }
                }
                rectangles.clip = Some(rect);
                if let Some(actions) = pane.visible_actions() {
                    for action in crate::PaneHeaderAction::ALL {
                        let target = actions[action.index()];
                        let enabled = action != crate::PaneHeaderAction::Zoom || pane.zoom_enabled;
                        let hovered = enabled
                            && self
                                .header
                                .hovers(WorkspaceFocus::PaneAction(action), &pane.id);
                        let pressed = self
                            .header
                            .pressed_pane
                            .as_ref()
                            .is_some_and(|(id, held)| id == &pane.id && *held == action);
                        let glyph = match action {
                            crate::PaneHeaderAction::Close => "×",
                            crate::PaneHeaderAction::Zoom if workspace.zoomed_pane().is_some() => {
                                tokens::RESTORE_GLYPH
                            }
                            crate::PaneHeaderAction::Zoom => tokens::ZOOM_GLYPH,
                        };
                        let control = || {
                            (
                                HeadingTarget::PaneAction(pane.id.clone(), action),
                                action.label(pane.label(), workspace.zoomed_pane().is_some()),
                                (current && enabled).then_some(WorkspaceFocus::PaneAction(action)),
                            )
                        };
                        self.push_header_button(
                            rectangles,
                            control,
                            target,
                            row,
                            rect,
                            glyph,
                            HeaderButtonState {
                                hovered,
                                pressed,
                                focused: current
                                    && focus == WorkspaceFocus::PaneAction(action)
                                    && enabled,
                                enabled,
                            },
                            color,
                            background,
                        );
                    }
                } else {
                    self.capture_reserved_actions(workspace, pane);
                }
                rectangles.clip = None;
            }
            // The Stack tab, or a compact title on the card's top line, always neutral.
            let mut stack_close = None;
            if let Some(stack_label) = stack_label
                && let Some((first, _)) = rules.first()
            {
                let mut stack = crate::contour::stack_outline(workspace, first, fill);
                let row = SceneRect {
                    height: chrome_title_metrics(self.metrics).text_height,
                    ..card
                };
                let close = crate::HeadingAction::CloseStack(stack_index);
                let target = workspace.heading_action(close);
                let tab = title_tabs.get(column_index).and_then(Option::as_ref);
                let compact = self.pane_frames && tab.is_none();
                let (color, pill) = pane_title_ink(|p| p.primary_text, false, compact, backing);
                let first_text = self.text.len();
                let gap = if let Some(tab) = tab {
                    rectangles.push_title_tab_outline(
                        fill,
                        tab,
                        border,
                        palette::DARK.card_outline,
                    );
                    let cut = fill.bounds.top + super::rounded_radius(fill.bounds, fill.radius);
                    let bottom = stack.clip.bottom();
                    stack.clip.top = cut;
                    stack.clip.height = (bottom - cut).max(0.0);
                    self.build_frame_title(&tab.title, row, card, color, border)
                } else {
                    // A compact title stops before the button.
                    let width = target.map_or(card.width - self.metrics.padding * 2.0, |close| {
                        close.left - row.left - self.metrics.padding * 2.0
                    });
                    self.build_border_title(stack_label, row, card, width.max(0.0), color)
                };
                self.push_heading_pill(rectangles, gap, pill.is_some());
                self.capture_title(first_text, &format!("stack:{stack_index}"), "");
                // Without its notch the button sits in a gap in the top edge.
                let button_gap = target
                    .filter(|_| tab.is_none_or(|tab| tab.action.is_none()))
                    .map_or(empty_gap, |close| heading_button_gap(close, self.metrics));
                rules.push((stack, [gap, button_gap]));
                stack_close = Some((close, color));
            }
            let outline_key = rectangles.pane_outline_key(
                fill,
                workspace.pane_viewport,
                &rules,
                pane_tabs.get(column_index).map_or(&[], Vec::as_slice),
                (selected_column && focus == WorkspaceFocus::Panes)
                    .then(|| panes.iter().position(|pane| pane.selected))
                    .flatten(),
                self.pane_frames.then_some(if selected_column {
                    self.focus_color
                } else {
                    palette::DARK.card_outline
                }),
                (border, column_border),
            );
            rectangles.push_cached_pane_outlines(&mut self.pane_outlines, &outline_key);
            // The Stack's Close, in the label's colour, over its card's outline.
            if let Some((close, color)) = stack_close {
                self.push_heading_button(
                    workspace, focus, rectangles, close, "×", color, card, background,
                );
            }
        }
    }

    /// Draws one header button: its hover pill, accent while held, focus outline and
    /// ink-centred `glyph`, readable over `background`. `clip` bounds the glyph.
    #[expect(clippy::too_many_arguments, reason = "paint and hit bounds agree")]
    fn push_header_button(
        &mut self,
        rectangles: &mut RectangleBatch,
        control: impl FnOnce() -> (HeadingTarget, String, Option<WorkspaceFocus>),
        target: SceneRect,
        row: SceneRect,
        clip: SceneRect,
        glyph: &str,
        state: HeaderButtonState,
        color: SceneColor,
        background: SceneColor,
    ) {
        if self.headings.is_some() {
            let (heading, label, ring) = control();
            self.capture_button(
                heading,
                label,
                ring,
                target,
                row,
                clip,
                glyph,
                state.enabled,
                color,
                background,
            );
            return;
        }
        let pill = if state.pressed {
            palette::DARK.accent
        } else {
            palette::DARK.chrome_highlight
        };
        let radius = tokens::inner_radius(self.metrics);
        if state.hovered {
            rectangles.push_rounded(target, radius, pill);
        }
        if state.focused {
            rectangles.push_rounded_outline(target, radius, palette::DARK.accent);
        }
        let (buffer, left, top, ink) = self.button_glyph(glyph, target, row, state.enabled, color);
        let c = ink(if state.hovered { pill } else { background });
        let bounds = button_glyph_bounds(target, clip);
        self.text.push(PlacedText {
            buffer: buffer.into(),
            custom_glyph: None,
            left,
            top,
            right: bounds.right() as i32,
            bottom: bounds.bottom() as i32,
            bound_left: bounds.left as i32,
            bound_top: bounds.top as i32,
            color: Color::rgb(c.r, c.g, c.b),
        });
    }

    /// A header button's `glyph`, ink-centred in `target` on `row`, and its ink over a fill:
    /// readable at 4.5:1, or at 3:1 in the dead-pane colour when disabled. Venus paints it and
    /// the Rune capture records it from here.
    fn button_glyph(
        &mut self,
        glyph: &str,
        target: SceneRect,
        row: SceneRect,
        enabled: bool,
        color: SceneColor,
    ) -> (Buffer, f32, f32, impl Fn(SceneColor) -> SceneColor + use<>) {
        let (buffer, left, top) = ink_centred_glyph(
            &mut self.fonts.font_system,
            &mut self.swash_cache,
            self.metrics,
            glyph,
            (target.left + target.width / 2.0, row.top + row.height / 2.0),
        );
        let base = if enabled {
            color
        } else {
            palette::DARK.dead_pane_text
        };
        let contrast = if enabled { 4.5 } else { 3.0 };
        (buffer, left, top, move |fill| {
            blend_to_contrast(base, fill, contrast)
        })
    }

    /// Draws a heading's button, which is as tall as its title row: a popup's or the Agents
    /// heading's Hide, or a Stack's Close, as its `glyph` in `color`.
    #[expect(clippy::too_many_arguments, reason = "action and paint owners")]
    fn push_heading_button(
        &mut self,
        workspace: &WorkspaceScene,
        focus: WorkspaceFocus,
        rectangles: &mut RectangleBatch,
        action: crate::HeadingAction,
        glyph: &str,
        color: SceneColor,
        clip: SceneRect,
        background: SceneColor,
    ) {
        let Some(target) = workspace.heading_action(action) else {
            return;
        };
        rectangles.clip = Some(clip);
        let control = || {
            (
                HeadingTarget::Heading(action),
                workspace.heading_action_label(action),
                Some(WorkspaceFocus::HeadingAction(action)),
            )
        };
        self.push_header_button(
            rectangles,
            control,
            target,
            target,
            clip,
            glyph,
            HeaderButtonState {
                hovered: self
                    .header
                    .hovers(WorkspaceFocus::HeadingAction(action), ""),
                pressed: self.header.pressed_heading == Some(action),
                focused: focus == WorkspaceFocus::HeadingAction(action),
                enabled: true,
            },
            color,
            background,
        );
        rectangles.clip = None;
    }

    /// Starts capturing the heading controls for a Rune host instead of painting them.
    pub(crate) fn enable_hosted_headings(&mut self) {
        self.headings = Some(super::headings::HeadingFrame::default());
        self.content_key = None;
    }

    /// The pointer state the heading view draws from.
    pub(crate) fn header_interaction(&self) -> &HeaderInteraction {
        &self.header
    }

    /// The heading controls the last build captured.
    pub(crate) fn hosted_headings(&self) -> Option<&std::sync::Arc<super::headings::HeadingFrame>> {
        self.hosted_headings.as_ref()
    }

    /// Why Rune no longer shapes a heading glyph face as admitted, if it does not.
    pub(crate) fn rune_face_problem(&mut self) -> Option<String> {
        self.fonts.rune_face_problem()
    }

    /// A captured control's visual state under the current pointer.
    pub(crate) fn heading_visual(
        &self,
        target: &HeadingTarget,
        enabled: bool,
    ) -> super::headings::Visual {
        use super::headings::{HOVERED, PRESSED, REST};
        let Some((region, id)) = target.hover() else {
            return REST;
        };
        if !enabled || !self.header.hovers(region, id) {
            return REST;
        }
        let pressed = match target {
            HeadingTarget::PaneAction(pane, action) => self
                .header
                .pressed_pane
                .as_ref()
                .is_some_and(|(id, held)| id == pane && held == action),
            HeadingTarget::Heading(action) => self.header.pressed_heading == Some(*action),
            _ => false,
        };
        if pressed { PRESSED } else { HOVERED }
    }

    /// The interaction a build depends on: a hosted build leaves the hover and press Rune draws
    /// out (eon-yp6vg.12). Tooltip-bearing button hovers stay, since Venus draws the tooltip.
    pub(super) fn header_key(&self) -> HeaderInteraction {
        let mut header = self.header.clone();
        if self.headings.is_some() {
            header.pressed_pane = None;
            header.pressed_heading = None;
            if header
                .hovered_header
                .as_ref()
                .is_some_and(|(focus, _)| *focus == WorkspaceFocus::Panes)
            {
                header.hovered_header = None;
            }
        }
        header
    }

    /// Ends a build's capture: a pill an overlay took is drawn but no longer acts.
    pub(super) fn finish_headings(&mut self) {
        let Some(headings) = &mut self.headings else {
            return;
        };
        if self.terminal.scrollback_rect.is_none() {
            for control in &mut headings.controls {
                if control.target == HeadingTarget::ReturnToLive {
                    control.state = ControlState::Inert;
                }
            }
        }
        if self.hosted_headings.as_deref() != Some(headings) {
            self.hosted_headings = Some(std::sync::Arc::new(headings.clone()));
        }
    }

    pub(super) fn capture(&mut self, control: Control) {
        if let Some(headings) = &mut self.headings {
            headings.push(control);
        }
    }

    /// The text placed from `first` on, taken out of Venus's paint for Rune.
    pub(super) fn take_run(&mut self, first: usize) -> Option<Run> {
        let text = self.text.drain(first..).next()?;
        let label = text
            .buffer
            .lines
            .iter()
            .map(|line| line.text())
            .collect::<String>();
        let weight = text.buffer.lines.first().map_or(400.0, |line| {
            f32::from(line.attrs_list().defaults().weight.0)
        });
        let color = SceneColor {
            r: text.color.r(),
            g: text.color.g(),
            b: text.color.b(),
        };
        let metrics = text.buffer.metrics();
        Some(Run {
            ink: plain(&label, color),
            label,
            origin: [text.left, text.top],
            bounds: SceneRect {
                left: text.bound_left as f32,
                top: text.bound_top as f32,
                width: (text.right - text.bound_left).max(0) as f32,
                height: (text.bottom - text.bound_top).max(0) as f32,
            },
            size: metrics.font_size,
            line_height: metrics.line_height,
            weight,
            family: None,
        })
    }

    /// A popup's title keeps its full accessible name after fitting the drawn text.
    fn capture_title(&mut self, first: usize, key: &str, label: &str) {
        if self.headings.is_none() {
            return;
        }
        let Some(run) = self.take_run(first) else {
            return;
        };
        let rect = run.bounds;
        self.capture(Control {
            text: Some(run),
            ..Control::new(
                HeadingTarget::Title(key.into()),
                ControlState::Inert,
                rect,
                label,
            )
        });
    }

    /// A pane's title with its pill, at rest and hovered: (title, identity, fill) inks.
    fn capture_pane_title(
        &mut self,
        first: usize,
        pane: &crate::WorkspacePane,
        rect: SceneRect,
        pill: SceneRect,
        ring: Option<WorkspaceFocus>,
        ink: [(SceneColor, SceneColor, Option<SceneColor>); 2],
    ) {
        let text = self.take_run(first).map(|mut run| {
            let segments = |(title, id, _): (SceneColor, SceneColor, Option<SceneColor>)| {
                if id != title && run.label.starts_with(&pane.id) {
                    vec![(pane.id.len(), id), (run.label.len(), title)]
                } else {
                    vec![(run.label.len(), title)]
                }
            };
            run.ink = [segments(ink[0]), segments(ink[1]), segments(ink[1])];
            run
        });
        let surface = (pill.width > self.metrics.padding).then(|| Surface {
            rect: pill,
            radius: tokens::inner_radius(self.metrics),
            fill: [ink[0].2, ink[1].2, ink[1].2],
            ring,
        });
        let target = HeadingTarget::Pane(pane.id.clone());
        self.capture(Control {
            surface,
            text,
            ..Control::new(target, ControlState::Interactive, rect, pane.label())
        });
    }

    /// A pane title scrolled out of view, and its reserved buttons: accessible only.
    fn capture_reserved_pane(&mut self, workspace: &WorkspaceScene, pane: &crate::WorkspacePane) {
        if self.headings.is_none() {
            return;
        }
        let target = HeadingTarget::Pane(pane.id.clone());
        self.capture(Control::new(
            target,
            ControlState::Reserved,
            pane.rect,
            pane.label(),
        ));
        self.capture_reserved_actions(workspace, pane);
    }

    /// A pane's hidden buttons, which keep their accessible bounds.
    fn capture_reserved_actions(
        &mut self,
        workspace: &WorkspaceScene,
        pane: &crate::WorkspacePane,
    ) {
        if self.headings.is_none() {
            return;
        }
        for action in crate::PaneHeaderAction::ALL {
            if let Some((bounds, enabled)) = workspace.pane_action(&pane.id, action) {
                let state = if enabled {
                    ControlState::Reserved
                } else {
                    ControlState::Hidden
                };
                self.capture(Control::new(
                    HeadingTarget::PaneAction(pane.id.clone(), action),
                    state,
                    bounds,
                    action.label(pane.label(), workspace.zoomed_pane().is_some()),
                ));
            }
        }
    }

    /// A header button as `push_header_button` draws it, in each visual state.
    #[expect(clippy::too_many_arguments, reason = "hit matches painted bounds")]
    fn capture_button(
        &mut self,
        heading: HeadingTarget,
        label: String,
        ring: Option<WorkspaceFocus>,
        target: SceneRect,
        row: SceneRect,
        clip: SceneRect,
        glyph: &str,
        enabled: bool,
        color: SceneColor,
        background: SceneColor,
    ) {
        let Some(rect) = target.intersection(clip) else {
            return;
        };
        let (buffer, left, top, ink) = self.button_glyph(glyph, target, row, enabled, color);
        let ink = [
            background,
            palette::DARK.chrome_highlight,
            palette::DARK.accent,
        ]
        .map(|fill| vec![(glyph.len(), ink(fill))]);
        let weight = buffer.lines.first().map_or(400.0, |line| {
            f32::from(line.attrs_list().defaults().weight.0)
        });
        let face = buffer
            .layout_runs()
            .next()
            .and_then(|run| run.glyphs.first())
            .map(|glyph| glyph.font_id);
        let family = match face.map(|id| self.fonts.rune_face(id, glyph)) {
            Some(Ok(family)) => Some(family),
            Some(Err(problem)) => {
                if let Some(headings) = &mut self.headings {
                    headings.face_problem.get_or_insert(problem);
                }
                None
            }
            None => None,
        };
        let text = Run {
            label: glyph.into(),
            origin: [left, top],
            bounds: button_glyph_bounds(target, clip),
            size: buffer.metrics().font_size,
            line_height: buffer.metrics().line_height,
            weight,
            family,
            ink,
        };
        let state = if enabled {
            ControlState::Interactive
        } else {
            ControlState::Disabled
        };
        self.capture(Control {
            surface: Some(Surface {
                rect: target,
                radius: tokens::inner_radius(self.metrics),
                fill: [
                    None,
                    Some(palette::DARK.chrome_highlight),
                    Some(palette::DARK.accent),
                ],
                ring: ring.filter(|_| enabled),
            }),
            text: Some(text),
            ..Control::new(heading, state, rect, label)
        });
    }

    fn push_heading_pill(&self, rects: &mut RectangleBatch, gap: SceneRect, pill: bool) {
        if pill && gap.width > self.metrics.padding {
            let bar = palette::DARK.bar_background;
            rects.push_rounded(gap, tokens::inner_radius(self.metrics), bar);
        }
    }

    /// Pane and sidebar titles share shaping, placement and their measured border gap.
    pub(super) fn build_border_title(
        &mut self,
        label: &str,
        row: SceneRect,
        clip: SceneRect,
        width: f32,
        color: SceneColor,
    ) -> SceneRect {
        let title = FrameTitle::fit(&mut self.fonts.font_system, self.metrics, label, width);
        self.build_frame_title(&title, row, clip, color, 1.0)
    }

    fn build_frame_title(
        &mut self,
        title: &FrameTitle,
        row: SceneRect,
        clip: SceneRect,
        color: SceneColor,
        stroke: f32,
    ) -> SceneRect {
        let metrics = chrome_title_metrics(self.metrics);
        self.push_text_clipped(
            &title.label,
            row.left + self.metrics.padding,
            row.top + (row.height - metrics.text_height) / 2.0,
            title.width,
            title.ink_width(self.metrics, stroke),
            metrics.text_height,
            color,
            DrawStyleKind::Status(Wrap::None),
            clip,
        );
        title.border_gap(row, self.metrics)
    }

    /// Draws a provider icon in `rect`, keeping the official Claude Spark and Gemini marks untinted.
    fn push_quota_icon(&mut self, provider: QuotaProvider, rect: SceneRect) {
        let (id, color) = match provider {
            QuotaProvider::Codex => (OPENAI_BLOSSOM_ID, palette::DARK.quota_icon_codex),
            QuotaProvider::Claude => (CLAUDE_SPARK_ID, grey(255)),
            QuotaProvider::Google => (GEMINI_MARK_ID, grey(255)),
        };
        self.text.extend(bar_icon(id, color, rect, None));
    }

    /// Draws a row's app icon: unknown-app monogram tile or custom glyph mask/mark.
    fn push_row_icon(
        &mut self,
        row: &crate::SidebarRow,
        list: SceneRect,
        backing: Backing,
        rects: &mut RectangleBatch,
    ) {
        let Some((AppIcon::Monogram(ch), rect)) = row.icon else {
            self.text.extend(attention_row_icon(row, list, backing));
            return;
        };
        let Some(clip) = rect.intersection(list) else {
            return;
        };
        let colors = monogram_colors(backing, row.current, row.glyph.dimmed);
        self.push_monogram(ch, rect, clip, colors, rects);
    }

    /// Draws `ch` as a bold neutral letter centred on a rounded `tile` square in `rect`.
    fn push_monogram(
        &mut self,
        ch: char,
        rect: SceneRect,
        clip: SceneRect,
        (tile, letter): (SceneColor, SceneColor),
        rects: &mut RectangleBatch,
    ) {
        rects.push_rounded(rect, tokens::rounded_square_radius(rect.width), tile);
        let mut text = [0u8; 4];
        let glyph = ch.encode_utf8(&mut text);
        let size = (rect.height * 0.62).round().max(1.0);
        let mut buf = Buffer::new(&mut self.fonts.font_system, Metrics::new(size, rect.height));
        buf.set_size(None, None);
        buf.set_wrap(Wrap::None);
        let attrs = Attrs::new().family(Family::SansSerif).weight(Weight::BOLD);
        buf.set_text(glyph, &attrs, shaping(glyph), None);
        buf.shape_until_scroll(&mut self.fonts.font_system, false);
        self.push_centered_icon(buf, rect, clip, letter);
    }

    fn push_centered_icon(
        &mut self,
        buf: Buffer,
        rect: SceneRect,
        clip: SceneRect,
        color: SceneColor,
    ) {
        let (l, t, r, b) = buffer_ink(&mut self.fonts.font_system, &mut self.swash_cache, &buf)
            .unwrap_or((0, 0, rect.width as i32, rect.height as i32));
        let bounds = super::text_clip_bounds(clip);
        self.text.push(PlacedText {
            buffer: buf.into(),
            custom_glyph: None,
            left: (rect.left + rect.width / 2.0 - (l + r) as f32 / 2.0).round(),
            top: (rect.top + rect.height / 2.0 - (t + b) as f32 / 2.0).round(),
            right: bounds.right,
            bottom: bounds.bottom,
            bound_left: bounds.left,
            bound_top: bounds.top,
            color: Color::rgb(color.r, color.g, color.b),
        });
    }
}

/// Nearest blend of `source` toward black or white reaching `ratio` outside `backing`'s desktop range.
fn adapt_outside(source: SceneColor, backing: Backing, ratio: f64) -> Option<SceneColor> {
    let [dark, light] = backing.surfaces();
    let (low, high) = (relative_luminance(dark), relative_luminance(light));
    let ok = |c| {
        let l = relative_luminance(c);
        (l <= low && contrast_ratio(c, dark) >= ratio)
            || (l >= high && contrast_ratio(c, light) >= ratio)
    };
    let first = contrast_extreme(backing.nominal());
    let order = [first, grey(255 - first.r)];
    order.into_iter().any(ok).then_some(())?;
    (0..=255u8).find_map(|s| {
        order
            .map(|e| palette::interpolate(source, e, f32::from(s) / 255.0))
            .into_iter()
            .find(|&c| ok(c))
    })
}

/// Pull `color` toward `to` while keeping `>= min` contrast and never raising contrast.
fn dim_toward(color: SceneColor, to: SceneColor, s: [SceneColor; 2], min: f64) -> SceneColor {
    let max = s.map(|bg| contrast_ratio(color, bg));
    (1..=255u8)
        .map(|i| palette::interpolate(color, to, f32::from(i) / 255.0))
        .take_while(|&c| s.into_iter().all(|g| contrast_ratio(c, g) >= min))
        .filter(|&c| s.iter().zip(max).all(|(&g, m)| contrast_ratio(c, g) <= m))
        .last()
        .unwrap_or(color)
}

/// Neutral tile and letter colours adapted to the row's resolved backing and stale state.
fn monogram_colors(backing: Backing, current: bool, dimmed: bool) -> (SceneColor, SceneColor) {
    let nom = backing.nominal();
    let seed = backing.palette().chrome_highlight;
    let tile =
        adapt_outside(seed, backing, 1.5).unwrap_or_else(|| blend_to_contrast(seed, nom, 1.5));
    let letter = blend_to_contrast(Backing::Surface(tile).palette().primary_text, tile, 4.5);
    if current || !dimmed {
        return (tile, letter);
    }
    let ceil = contrast_ratio(letter, tile);
    let mut st = dim_toward(tile, nom, backing.surfaces(), 1.5);
    let mut sl = blend_to_contrast(Backing::Surface(st).palette().secondary_text, st, 4.5);
    if contrast_ratio(sl, st) > ceil {
        sl = dim_toward(letter, st, [st; 2], 4.5);
        if contrast_ratio(sl, st) > ceil {
            (st, sl) = (tile, dim_toward(letter, tile, [tile; 2], 4.5));
        }
    }
    (st, sl)
}

/// Contrast-adapted, stale-aware neutral ink and optional 1px contour for the generic agent mask.
fn generic_icon_style(b: Backing, cur: bool, dim: bool) -> (SceneColor, Option<SceneColor>) {
    let (nom, pal) = (b.nominal(), b.palette());
    let adapt = |c| adapt_outside(c, b, 4.5);
    let (fresh, out, refs, stale, to) = match adapt(pal.primary_text) {
        Some(f) => {
            let s = adapt(pal.secondary_text).unwrap_or(f);
            (f, None, b.surfaces(), s, nom)
        }
        None => {
            // Black contour covers >= #757575 (4.56:1), white <= #767676 (4.54:1); ink covers the rest.
            let dark = contrast_extreme(nom) == grey(255);
            let cut = grey(if dark { 117 } else { 118 });
            let fit = |c| blend_to_contrast(blend_to_contrast(c, nom, 4.5), cut, 4.5);
            let (f, s) = (fit(pal.primary_text), fit(pal.secondary_text));
            let o = contrast_extreme(f);
            (f, Some(o), [nom, cut], s, o)
        }
    };
    if cur || !dim {
        return (fresh, out);
    }
    let ok =
        |s| contrast_ratio(stale, s) >= 4.5 && contrast_ratio(stale, s) <= contrast_ratio(fresh, s);
    let ink = if refs.into_iter().all(ok) {
        stale
    } else {
        dim_toward(fresh, to, refs, 4.5)
    };
    (ink, out)
}

/// Choose the vendor artwork with the more readable outer stroke on the painted row.
fn opencode_mark_id(background: SceneColor) -> u16 {
    if contrast_ratio(grey(238), background) >= contrast_ratio(grey(31), background) {
        OPENCODE_DARK_ID
    } else {
        OPENCODE_LIGHT_ID
    }
}

/// Conditional silhouette halo for a product mark below WCAG 3:1 non-text contrast.
fn mark_halo_color(id: u16, backing: Backing) -> Option<SceneColor> {
    static LUM: std::sync::LazyLock<[Option<f64>; 6]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| {
            let raw = product_mark_raster(CLAUDE_CODE_ID + i as u16, 22, 22)?;
            let (mut lum, mut wt) = (0.0, 0.0);
            for &[r, g, b, a] in raw.as_chunks::<4>().0 {
                let a = u16::from(a);
                if a > 0 {
                    let u = |c| ((u16::from(c) * 255 + a / 2) / a).min(255) as u8;
                    let [r, g, b] = [r, g, b].map(u);
                    lum += relative_luminance(SceneColor { r, g, b }) * f64::from(a);
                    wt += f64::from(a);
                }
            }
            Some(if wt > 0.0 { lum / wt } else { 0.0 })
        })
    });
    let mark = (*LUM.get(usize::from(id.checked_sub(CLAUDE_CODE_ID)?))?)?;
    let cr = |l: f64| (mark.max(l) + 0.05) / (mark.min(l) + 0.05);
    let seed = grey(if cr(0.0) >= cr(1.0) { 0 } else { 255 });
    let nom = backing.nominal();
    let [a, b] = if contrast_extreme(nom) == grey(0) {
        backing.surfaces()
    } else {
        [nom; 2]
    };
    let [lo, hi] = [relative_luminance(a), relative_luminance(b)];
    let ok = |&c: &SceneColor| contrast_ratio(c, a).min(contrast_ratio(c, b)) >= 3.0;
    let pick = [seed, grey(255 - seed.r)].into_iter().find(ok);
    (cr(mark.clamp(lo.min(hi), lo.max(hi))) < 3.0).then(|| pick.unwrap_or(seed))
}

/// Product images keep their colours with a conditional silhouette halo below 3:1;
/// OpenCode adapts its variant; the generic mask follows the neutral palette.
fn attention_row_icon(
    row: &crate::SidebarRow,
    clip: SceneRect,
    backing: Backing,
) -> impl Iterator<Item = PlacedText> {
    let slots = match row.icon {
        Some((AppIcon::Mark(m), r)) => {
            let id = match m {
                AppMark::Codex => CODEX_SYMBOL_ID,
                AppMark::ClaudeCode => CLAUDE_CODE_ID,
                AppMark::OpenCode => opencode_mark_id(backing.nominal()),
                AppMark::Antigravity => ANTIGRAVITY_MARK_ID,
            };
            let halo = mark_halo_color(id, backing).and_then(|c| {
                let p = ((r.width.min(r.height) as u16) / 30 + 1) as f32;
                let [l, t, right, bottom] = r.edges();
                let rect = SceneRect::from_edges([l - p, t - p, right + p, bottom + p]);
                bar_icon(id + MARK_OUTLINE_OFFSET, c, rect, Some(clip))
            });
            [halo, bar_icon(id, grey(255), r, Some(clip))]
        }
        Some((AppIcon::Generic, r)) => {
            let (ink, out) = generic_icon_style(backing, row.current, row.glyph.dimmed);
            [
                out.and_then(|c| bar_icon(GENERIC_AGENT_OUTLINE_ID, c, r, Some(clip))),
                bar_icon(GENERIC_AGENT_ID, ink, r, Some(clip)),
            ]
        }
        _ => [None, None],
    };
    slots.into_iter().flatten()
}

/// Draws the custom glyph `id` in `rect`, a mask tinted `color` or a colour image as it is,
/// cut to `clip` when one is given.
fn bar_icon(
    id: u16,
    color: SceneColor,
    rect: SceneRect,
    clip: Option<SceneRect>,
) -> Option<PlacedText> {
    let bounds = clip.map_or(Some(rect), |clip| rect.intersection(clip))?;
    let mut buffer = Buffer::new_empty(Metrics::new(rect.height, rect.height));
    buffer.set_size(Some(rect.width), Some(rect.height));
    Some(PlacedText {
        buffer: buffer.into(),
        custom_glyph: Some(CustomGlyph {
            id,
            width: rect.width,
            height: rect.height,
            snap_to_physical_pixel: true,
            ..CustomGlyph::default()
        }),
        left: rect.left,
        top: rect.top,
        right: bounds.right().ceil() as i32,
        bottom: bounds.bottom().ceil() as i32,
        bound_left: bounds.left.floor() as i32,
        bound_top: bounds.top.floor() as i32,
        color: Color::rgb(color.r, color.g, color.b),
    })
}

impl RectangleBatch {
    pub(super) fn push_dialog_frame(
        &mut self,
        bounds: SceneRect,
        padding: f32,
        tab: Option<&(CardFill, FrameTitleTab)>,
        stroke: f32,
    ) -> Vec<TextBounds> {
        if let Some((card, tab)) = tab {
            let fill = title_tab_bands(*card, tab, 0.0);
            for band in &fill {
                self.push(
                    band.left,
                    band.top,
                    band.width,
                    band.height,
                    palette::DARK.dialog_background,
                    1.0,
                );
            }
            self.push_title_tab_outline(*card, tab, stroke, palette::DARK.card_outline);
            let cut = card.bounds.top + super::rounded_radius(card.bounds, card.radius);
            self.clip = Some(SceneRect {
                top: cut,
                height: (bounds.bottom() - cut).max(0.0),
                ..bounds
            });
            self.push_card_outline(
                card.bounds,
                card.radius,
                &[],
                stroke,
                palette::DARK.card_outline,
            );
            self.clip = None;
            fill.into_iter().map(super::text_clip_bounds).collect()
        } else {
            let radius = tokens::dialog_radius(padding);
            self.push_rounded(bounds, radius, palette::DARK.dialog_background);
            self.push_rounded_outline_width(bounds, radius, stroke, palette::DARK.card_outline);
            vec![text_bounds(bounds)]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::palette::blend_to_contrast_pair;
    use super::super::{cells::NERD_FONT_FAMILY, *};
    use super::*;
    use glyphon::{cosmic_text::SubpixelBin, fontdb};
    #[test]
    fn scroll_thumb_tracks_viewport_and_clamps_its_minimum_height() {
        let track = SceneRect {
            left: 30.0,
            top: 10.0,
            width: 2.0,
            height: 100.0,
        };
        let start = scroll_thumb(track, 100.0, 0.0, 300.0);
        assert_eq!(start.top, track.top);
        assert_eq!(start.height, 25.0);
        let end = scroll_thumb(track, 100.0, 300.0, 300.0);
        assert_eq!(end.bottom(), track.bottom());
        assert_eq!(
            scroll_thumb(track, 100.0, 150.0, 300.0).top,
            (start.top + end.top) / 2.0
        );
        assert_eq!(
            scroll_thumb(track, 100.0, 0.0, 1_000_000.0).height,
            track.width * 2.0
        );
        let tiny = SceneRect {
            height: 1.0,
            ..track
        };
        assert_eq!(scroll_thumb(tiny, 1.0, 0.0, 300.0).height, tiny.height);
    }

    /// Venus's focus color when Eon passes none (`--focus-color`), readable on the dark bar.
    const DEFAULT_FOCUS: SceneColor = SceneColor {
        r: 0xb2,
        g: 0x07,
        b: 0xfb,
    };

    fn focus_colors() -> [SceneColor; 7] {
        [
            DEFAULT_FOCUS,
            palette::DARK.accent,
            SceneColor { r: 0, g: 0, b: 0 },
            grey(255),
            SceneColor { r: 255, g: 0, b: 0 },
            SceneColor { r: 0, g: 255, b: 0 },
            SceneColor { r: 0, g: 0, b: 255 },
        ]
    }

    fn card_surfaces(card: SceneColor, opacity: f32, srgb: bool) -> [SceneColor; 2] {
        Backing::Translucent(card, opacity, srgb).surfaces()
    }

    fn vertex_color(vertex: &[u8]) -> SceneColor {
        let rgb = [2, 3, 4].map(|i| {
            (f32::from_ne_bytes(vertex[i * 4..i * 4 + 4].try_into().unwrap()) * 255.0).round() as u8
        });
        SceneColor {
            r: rgb[0],
            g: rgb[1],
            b: rgb[2],
        }
    }

    fn chip_surface_matches(
        rectangles: &RectangleBatch,
        visual: SceneRect,
        dot: Option<(SceneRect, SceneColor)>,
        ring: bool,
        critical: bool,
        metrics: CellMetrics,
    ) -> bool {
        let within = |v: &[u8]| {
            let x = (f32::from_ne_bytes(v[..4].try_into().unwrap()) + 1.0)
                * rectangles.width as f32
                / 2.0;
            let y = (1.0 - f32::from_ne_bytes(v[4..8].try_into().unwrap()))
                * rectangles.height as f32
                / 2.0;
            x >= visual.left.floor() - 0.01
                && x <= visual.right().ceil() + 0.01
                && y >= visual.top.floor() - 0.01
                && y <= visual.bottom().ceil() + 0.01
        };
        let mut expected = RectangleBatch::new(rectangles.width, rectangles.height);
        expected.push_rounded(
            visual,
            tokens::capsule_radius(visual.height),
            palette::DARK.tab_idle,
        );
        push_chip_outline(
            &mut expected,
            visual,
            if critical {
                palette::DARK.load_critical
            } else {
                palette::DARK.card_outline
            },
            metrics,
        );
        if let Some((dot, color)) = dot {
            let radius = tokens::capsule_radius(dot.height);
            if ring {
                let stroke = physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, metrics.scale);
                expected.push_rounded_outline_width(dot, radius, stroke, color);
            } else {
                expected.push_rounded(dot, radius, color);
            }
        }
        let actual: Vec<u8> = triangle_chunks(&rectangles.bytes)
            .iter()
            .filter(|triangle| vertex_chunks(*triangle).iter().all(|v| within(v)))
            .flatten()
            .copied()
            .collect();
        actual == expected.bytes
    }

    fn paint_at(batch: &RectangleBatch, point: (f32, f32)) -> Option<SceneColor> {
        color_and_alpha_at(batch, point).map(|(color, _)| color)
    }

    fn color_and_alpha_at(batch: &RectangleBatch, point: (f32, f32)) -> Option<(SceneColor, f32)> {
        triangle_chunks(&batch.bytes)
            .iter()
            .rev()
            .find_map(|triangle| {
                let vertices: Vec<_> = vertex_chunks(triangle)
                    .iter()
                    .map(|v| {
                        (
                            (f32::from_ne_bytes(v[..4].try_into().unwrap()) + 1.0)
                                * batch.width as f32
                                / 2.0,
                            (1.0 - f32::from_ne_bytes(v[4..8].try_into().unwrap()))
                                * batch.height as f32
                                / 2.0,
                        )
                    })
                    .collect();
                let cross = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| {
                    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
                };
                if cross(vertices[0], vertices[1], vertices[2]).abs() < 0.0001 {
                    return None;
                }
                let sides = [
                    cross(vertices[0], vertices[1], point),
                    cross(vertices[1], vertices[2], point),
                    cross(vertices[2], vertices[0], point),
                ];
                (sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)).then(|| {
                    let alpha = f32::from_ne_bytes(triangle[20..24].try_into().unwrap());
                    (vertex_color(&triangle[..24]), alpha)
                })
            })
    }

    /// The ink box of `buffer` as glyphon draws it from `left` and `top`: left, top, right and
    /// bottom in physical pixels.
    fn drawn_ink(
        font_system: &mut FontSystem,
        buffer: &Buffer,
        left: f32,
        top: f32,
    ) -> (i32, i32, i32, i32) {
        let mut swash_cache = SwashCache::new();
        let mut ink = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((left, top), 1.0);
                let image = swash_cache
                    .get_image_uncached(font_system, physical.cache_key)
                    .expect("the bar glyph should rasterize");
                let x = physical.x + image.placement.left;
                let y = run.line_y.round() as i32 + physical.y - image.placement.top;
                ink = (
                    ink.0.min(x),
                    ink.1.min(y),
                    ink.2.max(x + image.placement.width as i32),
                    ink.3.max(y + image.placement.height as i32),
                );
            }
        }
        ink
    }

    #[test]
    fn close_glyph_ink_keeps_equal_right_and_top_insets() {
        let mut font_system = FontSystem::new();
        let mut swash_cache = SwashCache::new();
        let glyph = WorkspaceHeaderControl::CloseTab.glyph();
        for scale in [1.0, 1.25, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            // The bar's centre line on whole, half and quarter pixels; the window's right edge.
            for (centre_y, right) in [(25.0, 1920.0), (31.5, 1600.0), (49.25, 3840.0)] {
                // A corner target as wide as the bar is tall.
                let target = SceneRect {
                    left: right - centre_y * 2.0,
                    top: 0.0,
                    width: centre_y * 2.0,
                    height: centre_y * 2.0,
                };
                let (buffer, left, top) = ink_cornered_glyph(
                    &mut font_system,
                    &mut swash_cache,
                    metrics,
                    glyph,
                    (right - centre_y, centre_y),
                    target,
                );
                assert_eq!((left.fract(), top.fract()), (0.0, 0.0));
                let ink = drawn_ink(&mut font_system, &buffer, left, top);
                assert!(ink.2 > ink.0 && ink.3 > ink.1, "{scale}: the glyph has ink");
                assert_eq!(
                    right as i32 - ink.2,
                    ink.1,
                    "{scale}: right and top ink insets"
                );
                let ink_centre_y = (ink.1 + ink.3) as f32 / 2.0;
                assert!(
                    (ink_centre_y - centre_y).abs() <= 0.5,
                    "{scale}: ink centre {ink_centre_y}, bar centre {centre_y}"
                );
            }
        }
    }

    /// Alt+Shift's fourteen default hints, seven actions then seven popups, after one Alt hint.
    fn default_popup_hints() -> Vec<crate::ShortcutHint> {
        let hint = |modifiers: &str, names: &str, key: char, section| crate::ShortcutHint {
            modifiers: modifiers.into(),
            modifier_names: names.into(),
            key: key.into(),
            label: key.to_lowercase().collect(),
            short: format!("Do {key}"),
            description: format!("Run the {key} action in full"),
            section,
            accessible_label: format!("{names}+{key} — Run the {key} action in full"),
            priority: 0,
        };
        std::iter::once(hint("A", "Alt", 'M', HintSection::Actions))
            .chain(
                "TWZNDBH"
                    .chars()
                    .map(|key| hint("AS", "Alt+Shift", key, HintSection::Actions)),
            )
            .chain(
                "JLYAMSE"
                    .chars()
                    .map(|key| hint("AS", "Alt+Shift", key, HintSection::Popups)),
            )
            .collect()
    }

    #[test]
    fn hint_popup_sits_above_its_keycap_inside_the_window() {
        use crate::ShortcutHintsScene;
        let snapshot = crate::scene::tests::bar::one_pane_snapshot();
        let hints = default_popup_hints();
        let metrics = CellMetrics::for_scale(1.0);
        let measure = |text: &str| text.chars().count() as f32 * metrics.width;
        let line = chrome_title_metrics(metrics).line_height;
        let padding = metrics.padding;
        // Whether Alt+Shift's sections wrap into more columns, and whether they then point at
        // full help.
        for (width, height, wraps, cut) in [
            (1280, 800, false, false),
            (800, 600, false, false),
            (400, 300, false, false),
            (330, 300, false, false),
            (330, 200, true, true),
        ] {
            let size = PhysicalSize::new(width, height);
            let workspace = WorkspaceScene::from_snapshot_with_bar(
                &snapshot,
                crate::EonBar {
                    version: Some("9.8.7"),
                    ..crate::EonBar::default()
                },
                size,
                metrics,
                0.0,
                0.0,
                |_, text| (text.to_owned(), measure(text)),
                Some(ShortcutHintsScene::new(
                    hints.clone(),
                    size,
                    metrics,
                    Some(measure("EON 9.8.7")),
                    None,
                    measure,
                )),
            );
            let footer = workspace.hints.as_ref().unwrap();
            for group in &footer.groups {
                let edge = TooltipEdge::Above(footer.rect.top - padding / 3.0);
                let (room, tall) = tooltip_room(size, metrics, &workspace, edge);
                let lines = (tall - padding * 2.0) / line;
                let columns = hint_popup_layout(group, lines, room, padding, measure).unwrap();
                let popup_height = line
                    * columns
                        .iter()
                        .map(|column| column.lines.len())
                        .max()
                        .unwrap() as f32
                    + padding * 2.0;
                let popup_width = columns
                    .iter()
                    .map(|column| column.width + padding)
                    .sum::<f32>()
                    + padding;
                assert!(popup_width <= room, "{width}: {popup_width} > {room}");
                let popup = tooltip_rect(
                    width as f32,
                    padding,
                    group.rect.left,
                    popup_width,
                    popup_height,
                    edge,
                );
                assert!(
                    (popup.bottom() - (footer.rect.top - padding / 3.0)).abs() < 0.01,
                    "{width}"
                );
                assert!(popup.top >= workspace.header.bottom(), "{width}: {popup:?}");
                assert!(popup.left >= padding && popup.right() <= width as f32 - padding);
                // A popup that fits sits at its keycap's left.
                let narrow = tooltip_rect(width as f32, padding, group.rect.left, 1.0, 1.0, edge);
                assert_eq!(narrow.left, group.rect.left);
                let shown = columns
                    .iter()
                    .flat_map(|column| &column.lines)
                    .filter_map(|line| match line {
                        HintPopupLine::Row(_, _, row) => Some(*row),
                        HintPopupLine::Title(_) => None,
                    })
                    .collect::<Vec<_>>();
                let cut_here = shown.last() == Some(&None);
                let alt_shift = group.name == "Alt+Shift";
                assert_eq!(cut_here, cut && alt_shift, "{width}x{height}");
                assert_eq!(
                    hint_popup_columns(group, lines).unwrap().len() > 2,
                    wraps && alt_shift,
                    "{width}x{height}"
                );
                // The rows show in bar order, all of them unless the last points at full help.
                let rows = shown.iter().flatten().copied().collect::<Vec<_>>();
                assert_eq!(rows, (0..rows.len()).collect::<Vec<_>>());
                assert_eq!(rows.len() == group.rows.len(), !cut_here, "{width}");
                if alt_shift && !wraps {
                    // Actions beside Popups, eight lines high.
                    assert_eq!(columns.len(), 2, "{width}");
                    assert_eq!(columns[0].lines[0], HintPopupLine::Title(Some("Actions")));
                    assert_eq!(columns[1].lines[0], HintPopupLine::Title(Some("Popups")));
                    assert_eq!(popup_height, line * 8.0 + padding * 2.0);
                }
            }
            // The version's tooltip opens above it; a header item's below the header.
            let version = workspace.version.as_ref().unwrap();
            assert_eq!(
                tooltip_edge(&workspace, version.rect, metrics),
                TooltipEdge::Above(footer.rect.top - padding / 3.0)
            );
            assert_eq!(
                tooltip_edge(&workspace, workspace.tabs[0].rect, metrics),
                TooltipEdge::Below(workspace.header.bottom() + padding / 3.0)
            );
        }
    }

    #[test]
    fn hint_popup_keeps_the_pointer_and_shows_a_row_in_full_above() {
        let padding = 9.0;
        let metrics = CellMetrics {
            padding,
            ..CellMetrics::for_scale(1.0)
        };
        let popup = SceneRect {
            left: 100.0,
            top: 400.0,
            width: 160.0,
            height: 80.0,
        };
        let bar = popup.bottom() + padding / 3.0;
        let line = |top| SceneRect {
            left: padding,
            top,
            width: 70.0,
            height: 17.0,
        };
        let hit = HintPopupHit::new(
            2,
            popup,
            bar,
            vec![(line(padding), 0), (line(padding + 17.0), 5)],
        );
        // Over a row, over the popup's margin, and across the gap down to the bar.
        assert_eq!(
            hit.at(100.0 + padding + 1.0, 400.0 + padding + 18.0),
            Some((2, Some(5)))
        );
        assert_eq!(
            hit.at(100.0 + padding + 1.0, 400.0 + padding + 1.0),
            Some((2, Some(0)))
        );
        assert_eq!(hit.at(101.0, 401.0), Some((2, None)));
        assert_eq!(hit.at(150.0, bar - 0.5), Some((2, None)));
        // Not at the bar, beside the popup or above it.
        assert_eq!(hit.at(150.0, bar), None);
        assert_eq!(hit.at(99.0, 450.0), None);
        assert_eq!(hit.at(150.0, 399.0), None);
        // The full text sits just above, the popup's width; never into the header.
        let detail = hint_detail_rect(popup, 33.2, metrics, 40.0).unwrap();
        assert_eq!(detail.left, popup.left);
        assert_eq!(detail.width, popup.width);
        assert_eq!(detail.height, 34.0 + padding * 2.0);
        assert!((popup.top - detail.bottom() - padding / 3.0).abs() < 0.01);
        let header = detail.top - padding / 3.0;
        assert_eq!(hint_detail_rect(popup, 33.2, metrics, header), Some(detail));
        assert_eq!(hint_detail_rect(popup, 33.2, metrics, header + 1.0), None);
        assert_eq!(hint_detail_rect(popup, 0.0, metrics, 40.0), None);
    }

    #[test]
    fn hint_popup_full_text_counts_every_wrapped_line() {
        let mut fonts = FontSystem::new();
        let metrics = CellMetrics::for_scale(1.0);
        let cell_font = fitted_cell_font(&mut fonts, metrics, None, false);
        let text = "Detach: hide the window, keep terminals running";
        let one_line = wrapped_text_height(&mut fonts, metrics, cell_font, text, 10_000.0);
        assert!(one_line > 0.0);
        // Half its one-line width wraps it onto more lines, and every one counts, where a
        // buffer cut to the room for one line lays out only that line.
        let width = shape_styled_text(
            &mut fonts,
            metrics,
            cell_font,
            text,
            10_000.0,
            f32::MAX,
            DrawStyleKind::Status(Wrap::Word),
        )
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0, f32::max)
            / 2.0;
        let wrapped = wrapped_text_height(&mut fonts, metrics, cell_font, text, width);
        assert!(
            wrapped >= one_line * 2.0,
            "{wrapped} for one line {one_line}"
        );
        let cut = shape_styled_text(
            &mut fonts,
            metrics,
            cell_font,
            text,
            width,
            one_line,
            DrawStyleKind::Status(Wrap::Word),
        )
        .layout_runs()
        .map(|run| run.line_top + run.line_height)
        .fold(0.0, f32::max);
        assert!(cut < wrapped, "{cut} against {wrapped}");
        // With room above for the cut text but not the whole of it, no box shows.
        let padding = metrics.padding;
        let popup = SceneRect {
            left: 0.0,
            top: 500.0,
            width,
            height: 100.0,
        };
        let room = hint_detail_rect(popup, cut, metrics, 0.0).unwrap();
        let header = room.top - padding / 3.0;
        assert!(hint_detail_rect(popup, cut, metrics, header).is_some());
        assert_eq!(hint_detail_rect(popup, wrapped, metrics, header), None);
    }

    #[test]
    fn hint_popup_sections_wrap_into_columns() {
        use crate::scene::HintRow;
        use HintPopupLine::{Row, Title};
        let row = |key: &str, section| HintRow {
            key: key.into(),
            short: format!("Do {key}"),
            description: format!("Run the {key} action in full"),
            section,
        };
        let group = ShortcutHintGroup {
            name: "Alt+Shift".into(),
            legend: "Alt+Shift".into(),
            rect: SceneRect::default(),
            hover: SceneRect::default(),
            rows: "TWZ"
                .chars()
                .map(|key| row(&key.to_string(), HintSection::Actions))
                .chain(
                    "JL".chars()
                        .map(|key| row(&key.to_string(), HintSection::Popups)),
                )
                .collect(),
            accessible_label: String::new(),
        };
        let key = |index: usize| group.rows[index].key.as_str();
        let short = |index: usize| group.rows[index].short.as_str();
        let at = |index: usize| Row(key(index), short(index), Some(index));
        // With room, one column per section.
        assert_eq!(
            hint_popup_columns(&group, 9.0),
            Some(vec![
                vec![Title(Some("Actions")), at(0), at(1), at(2)],
                vec![Title(Some("Popups")), at(3), at(4)],
            ])
        );
        // A section past the room goes on under an empty title, so rows line up.
        assert_eq!(
            hint_popup_columns(&group, 2.0),
            Some(vec![
                vec![Title(Some("Actions")), at(0)],
                vec![Title(None), at(1)],
                vec![Title(None), at(2)],
                vec![Title(Some("Popups")), at(3)],
                vec![Title(None), at(4)],
            ])
        );
        // A group with one section has one column.
        let actions = ShortcutHintGroup {
            rows: group.rows[..2].to_vec(),
            ..group.clone()
        };
        assert_eq!(
            hint_popup_columns(&actions, 3.5),
            Some(vec![vec![Title(Some("Actions")), at(0), at(1)]])
        );
        // No popup without room for a title and a row.
        assert_eq!(hint_popup_columns(&group, 1.9), None);
        assert_eq!(hint_popup_columns(&group, f32::NAN), None);
        // Columns past the room give way to a last row pointing at full help. One character is
        // one pixel and the padding one: Actions is its title's 7 wide, Popups its rows' 1 + 1 +
        // 4, so both take 1 + 7 + 1 + 6 + 1.
        let measure = |text: &str| text.chars().count() as f32;
        let more = Row(HINT_POPUP_MORE.0.as_str(), HINT_POPUP_MORE.1, None);
        fn lines(columns: Vec<HintPopupColumn<'_>>) -> Vec<Vec<HintPopupLine<'_>>> {
            columns.into_iter().map(|column| column.lines).collect()
        }
        let all = hint_popup_layout(&group, 9.0, 16.0, 1.0, measure).unwrap();
        assert_eq!(all[0].keys, 1.0);
        assert_eq!(all[0].width, "Actions".len() as f32);
        assert_eq!(lines(all), hint_popup_columns(&group, 9.0).unwrap());
        assert_eq!(
            lines(hint_popup_layout(&group, 9.0, 15.0, 1.0, measure).unwrap()),
            vec![vec![Title(Some("Actions")), at(0), at(1), at(2), more]]
        );
        // In a full column, the pointer takes the last row's place.
        assert_eq!(
            lines(hint_popup_layout(&group, 4.0, 15.0, 1.0, measure).unwrap()),
            vec![vec![Title(Some("Actions")), at(0), at(1), more]]
        );
        // With room for one row under a title, the pointer takes the title's place, not the
        // row's.
        assert_eq!(
            lines(hint_popup_layout(&group, 2.0, 7.0, 1.0, measure).unwrap()),
            vec![vec![at(0), more]]
        );
        // The first column stays, however narrow the room.
        assert_eq!(
            lines(hint_popup_layout(&actions, 9.0, 0.0, 1.0, measure).unwrap()),
            vec![vec![Title(Some("Actions")), at(0), at(1)]]
        );
    }

    #[test]
    fn placed_control_glyphs_stay_inside_their_targets() {
        use eon_workspace_protocol::v53::{Column, Pane, PopupGeometry, Sidebar, Snapshot, Tab};
        let snapshot = Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: crate::fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: Vec::new(),
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                pending: false,
                selected_pane: Some("p1".into()),
                selected_popup: None,
                columns: vec![Column {
                    panes: vec![Pane {
                        stopped_reason: None,
                        label: "p1".into(),
                        pinned_name: None,
                        tag: None,
                        id: "p1".into(),
                        session: "s1".into(),
                        endpoint: b"/tmp/p1.sock".to_vec(),
                        live: true,
                        attention: None,
                    }],
                    expanded: "p1".into(),
                }],
                popups: Vec::new(),
                attention_rollup: None,
            }],
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let mut font_system = FontSystem::new();
        let mut swash_cache = SwashCache::new();
        for scale in [1.0, 1.25, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            for logical_width in [100, 120, 160, 1280] {
                let width = (f64::from(logical_width) * scale) as u32;
                let workspace = WorkspaceScene::from_snapshot_with_bar(
                    &snapshot,
                    crate::EonBar {
                        version: Some("9.8.7"),
                        icon: true,
                        ..crate::EonBar::default()
                    },
                    PhysicalSize::new(width, 600),
                    metrics,
                    0.0,
                    0.0,
                    |_, text| {
                        (
                            text.to_owned(),
                            text.chars().count() as f32 * 10.0 * scale as f32,
                        )
                    },
                    None,
                );
                let mut placed = 0;
                for control in &workspace.controls {
                    if control.rect.width <= 0.0 {
                        continue;
                    }
                    let Some((buffer, left, top)) = placed_control_glyph(
                        &mut font_system,
                        &mut swash_cache,
                        metrics,
                        &workspace,
                        control,
                    ) else {
                        continue;
                    };
                    placed += 1;
                    // Every pixel of ink lies inside the target the glyph is clipped to.
                    let ink = drawn_ink(&mut font_system, &buffer, left, top);
                    let bounds = super::super::text_clip_bounds(control.rect);
                    let at = format!("{:?} at {scale}, {logical_width} px", control.kind);
                    assert!(ink.2 > ink.0 && ink.3 > ink.1, "{at}: the glyph has ink");
                    assert!(
                        ink.0 >= bounds.left
                            && ink.2 <= bounds.right
                            && ink.1 >= bounds.top
                            && ink.3 <= bounds.bottom,
                        "{at}: ink {ink:?} outside {:?}",
                        (bounds.left, bounds.top, bounds.right, bounds.bottom)
                    );
                    // With room, Close keeps equal right and top ink insets.
                    if control.kind == WorkspaceHeaderControl::CloseTab && logical_width >= 160 {
                        assert_eq!(width as i32 - ink.2, ink.1, "{at}");
                    }
                }
                assert_eq!(
                    placed, 2,
                    "Shortcuts and Close at {scale}, {logical_width} px"
                );
            }
        }
    }

    #[test]
    fn shortcuts_glyph_centres_its_ink_in_the_slot() {
        let mut font_system = test_sans();
        let mut swash_cache = SwashCache::new();
        let glyph = WorkspaceHeaderControl::Shortcuts.glyph();
        for scale in [1.0, 1.125, 1.25, 1.5, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            // Slot centres fall on whole, half and quarter pixels.
            for centre in [(16.0, 20.0), (16.5, 20.5), (40.25, 23.75), (1203.5, 19.0)] {
                let (buffer, left, top) =
                    ink_centred_glyph(&mut font_system, &mut swash_cache, metrics, glyph, centre);
                assert_eq!((left.fract(), top.fract()), (0.0, 0.0));
                let ink = drawn_ink(&mut font_system, &buffer, left, top);
                assert!(ink.2 > ink.0 && ink.3 > ink.1, "{scale}: the glyph has ink");
                let ink_centre = ((ink.0 + ink.2) as f32 / 2.0, (ink.1 + ink.3) as f32 / 2.0);
                assert!(
                    (ink_centre.0 - centre.0).abs() <= 0.5
                        && (ink_centre.1 - centre.1).abs() <= 0.5,
                    "{scale}: ink centre {ink_centre:?}, slot centre {centre:?}"
                );
            }
        }
    }

    #[test]
    fn quota_pace_gradient_is_ordered_readable_and_colors_only_judged_windows() {
        assert_eq!(load_color(Load::Notice), palette::DARK.load_notice);
        for load in [Load::Normal, Load::Notice, Load::High, Load::Critical] {
            assert!(contrast_ratio(load_color(load), palette::DARK.tab_idle) >= 4.5);
        }
        assert!(contrast_ratio(palette::DARK.primary_text, palette::DARK.tab_idle) >= 4.5);
        assert!(contrast_ratio(palette::DARK.secondary_text, palette::DARK.tab_idle) >= 4.5);
        for (shortfall, color) in palette::DARK.quota_pace() {
            assert_eq!(quota_pace_color(shortfall), color);
            assert!(
                contrast_ratio(color, palette::DARK.tab_idle) >= 4.5,
                "{shortfall}"
            );
        }
        // Ten percent spare clamps to deep green and a quarter early clamps to red.
        assert_eq!(quota_pace_color(-1.0), palette::DARK.quota_pace_ahead);
        assert_eq!(quota_pace_color(1.0), palette::DARK.load_critical);
        let rgb = |r, g, b| SceneColor { r, g, b };
        for (pace, expected) in [
            (-0.15, rgb(69, 186, 80)),
            (-0.10, rgb(69, 186, 80)),
            (-0.05, rgb(93, 205, 102)),
            (0.0, rgb(117, 224, 124)),
            (0.025, rgb(186, 210, 106)),
            (0.05, rgb(255, 196, 87)),
            (0.10, rgb(255, 150, 70)),
            (0.25, rgb(255, 75, 75)),
        ] {
            assert_eq!(quota_pace_color(pace), expected, "{pace}");
        }
        assert_eq!(palette::DARK.load_critical, rgb(255, 75, 75));
        let mut previous = quota_pace_color(-1.0);
        for step in -10000..=10000 {
            let color = quota_pace_color(step as f32 / 10000.0);
            assert!(color.r >= previous.r, "{step}");
            if step <= 0 {
                assert!(color.g >= previous.g, "{step}");
            } else {
                assert!(color.g <= previous.g, "{step}");
            }
            for (channel, prior) in [
                (color.r, previous.r),
                (color.g, previous.g),
                (color.b, previous.b),
            ] {
                assert!(channel.abs_diff(prior) <= 1, "{step}");
            }
            assert!(
                contrast_ratio(color, palette::DARK.tab_idle) >= 4.5,
                "{step}"
            );
            previous = color;
        }
    }

    #[test]
    fn chip_dot_grades_and_outlines_snap_at_fractional_scales() {
        let judged = |shortfall| QuotaPace::Judged {
            shortfall,
            unused: 0,
            mostly_unused: false,
        };
        for remaining in [Some(1), Some(50), Some(100), None] {
            for (pace, expected) in [
                (None, None),
                (Some(-0.25), Some(palette::DARK.quota_pace_ahead)),
                (Some(-0.05), Some(quota_pace_color(-0.05))),
                (Some(0.0), Some(palette::DARK.quota_pace_on)),
                (Some(0.001), Some(quota_pace_color(0.001))),
                (Some(0.025), Some(quota_pace_color(0.025))),
                (Some(0.049), Some(quota_pace_color(0.049))),
            ] {
                assert_eq!(quota_dot_color(remaining, pace.map(judged)), expected);
            }
        }
        for step in 1..50 {
            let pace = step as f32 / 1000.0;
            assert_eq!(
                quota_dot_color(Some(50), Some(judged(pace))),
                Some(quota_pace_color(pace))
            );
        }
        assert_eq!(quota_dot_color(Some(0), None), None, "unjudged quota");
        // Exhausted quotas near reset stay yellow.
        for pace in [-0.25, 0.0, 0.01, 0.049] {
            assert_eq!(
                quota_dot_color(Some(0), Some(judged(pace))),
                Some(palette::DARK.load_notice)
            );
        }
        for pace in [0.05, 0.075, 0.10, 0.175, 0.25, 1.0] {
            for remaining in [Some(0), Some(50)] {
                assert_eq!(
                    quota_dot_color(remaining, Some(judged(pace))),
                    Some(quota_pace_color(pace))
                );
            }
        }
        for scale in [1.0, 1.125, 1.25, 1.5, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            for offset in [0.0, 0.25, 0.5, 0.75] {
                let visual = SceneRect {
                    left: 100.0 + offset,
                    top: 10.25,
                    width: 120.0 * metrics.scale,
                    height: 30.0 * metrics.scale,
                };
                let snapped = SceneRect {
                    left: visual.left.round(),
                    top: visual.top.round(),
                    width: visual.right().round() - visual.left.round(),
                    height: visual.bottom().round() - visual.top.round(),
                };
                let width = physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, metrics.scale);
                for color in [
                    load_color(Load::Notice),
                    load_color(Load::High),
                    load_color(Load::Critical),
                    quota_pace_color(0.075),
                ] {
                    assert_ne!(color, palette::DARK.accent);
                    let mut actual = RectangleBatch::new(1600, 900);
                    push_chip_outline(&mut actual, visual, color, metrics);
                    let mut expected = RectangleBatch::new(1600, 900);
                    expected.push_rounded_outline_width(
                        snapped,
                        tokens::capsule_radius(snapped.height),
                        width,
                        color,
                    );
                    assert_eq!(actual.bytes, expected.bytes);
                    assert!(!actual.bytes.is_empty());
                    for rectangle in quad_chunks(&actual.bytes) {
                        let coordinates: Vec<_> = vertex_chunks(rectangle)
                            .iter()
                            .map(|vertex| {
                                let x = (f32::from_ne_bytes(vertex[..4].try_into().unwrap()) + 1.0)
                                    * 800.0;
                                let y = (1.0
                                    - f32::from_ne_bytes(vertex[4..8].try_into().unwrap()))
                                    * 450.0;
                                (x.round(), y.round())
                            })
                            .collect();
                        let (left, top) = coordinates[0];
                        let (right, bottom) = coordinates[2];
                        assert!(
                            right <= snapped.left + snapped.height / 2.0
                                || left >= snapped.right() - snapped.height / 2.0
                                || bottom <= snapped.top + width
                                || top >= snapped.bottom() - width,
                            "no meter or fill across the capsule interior"
                        );
                    }
                    for vertex in vertex_chunks(&actual.bytes) {
                        assert_eq!(vertex_color(vertex), color);
                        let value = |at| f32::from_ne_bytes(vertex[at..at + 4].try_into().unwrap());
                        let x = (value(0) + 1.0) * 800.0;
                        let y = (1.0 - value(4)) * 450.0;
                        assert!((x - x.round()).abs() < 0.001);
                        assert!((y - y.round()).abs() < 0.001);
                        assert!(x >= snapped.left - 0.001 && x <= snapped.right() + 0.001);
                        assert!(y >= snapped.top - 0.001 && y <= snapped.bottom() + 0.001);
                    }
                }
            }
        }
    }

    fn chrome_renderer(size: (u32, u32), scale: f64) -> Renderer {
        let (device, queue) = wgpu::Device::noop(&Default::default());
        let fonts = FontSetup::new(&FontSettings::default()).unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        Renderer::hosted(device, queue, format, size, scale, fonts).unwrap()
    }

    #[test]
    fn bar_dots_follow_text_ink_and_only_critical_outlines_light_up() {
        use eon_workspace_protocol::v53::{CodexQuota, CodexQuotaState, QuotaWindow};
        let mut renderer = chrome_renderer((2200, 300), 1.0);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let size = PhysicalSize::new((2200.0 * scale) as u32, (300.0 * scale) as u32);
            renderer.resize(size, scale);
            let metrics = renderer.metrics();
            let mut dot_slot = None;
            let (neutral, blue) = (
                palette::DARK.secondary_text,
                palette::DARK.quota_pace_unused,
            );
            for (load, reset, stale, quota_color) in [
                (
                    Load::Normal,
                    Some(1_009_000),
                    false,
                    Some(palette::DARK.quota_pace_on),
                ),
                (
                    Load::Notice,
                    Some(1_009_450),
                    false,
                    Some(palette::DARK.load_notice),
                ),
                (
                    Load::High,
                    Some(1_009_900),
                    false,
                    Some(palette::DARK.load_high),
                ),
                (
                    Load::Critical,
                    Some(1_011_250),
                    false,
                    Some(palette::DARK.load_critical),
                ),
                // Ten minutes into 5h is a ring; 40% unused after 5d20h of 7d is blue.
                (Load::Normal, Some(1_017_400), false, Some(neutral)),
                (Load::Normal, Some(1_100_800), false, Some(blue)),
                (Load::Normal, Some(1_011_250), true, None),
                (Load::Normal, None, false, None),
            ] {
                let mut snapshot = popup_sidebar_snapshot();
                snapshot.codex_quota = Some(CodexQuota {
                    state: if stale {
                        CodexQuotaState::Stale
                    } else {
                        CodexQuotaState::Fresh
                    },
                    observed_at: 1_000_000,
                    windows: vec![QuotaWindow {
                        duration_minutes: if quota_color == Some(blue) {
                            10_080
                        } else {
                            300
                        },
                        remaining_percent: 50,
                        resets_at: reset,
                        scope: None,
                    }],
                });
                let cpu = crate::CpuUse {
                    percent: 80,
                    label: format!("{} 80%", crate::system::CPU_ICON),
                    tooltip: String::new(),
                    description: String::new(),
                    load,
                };
                let workspace = WorkspaceScene::from_snapshot_with_bar(
                    &snapshot,
                    crate::EonBar {
                        cpu: Some(&cpu),
                        ..crate::EonBar::default()
                    },
                    size,
                    metrics,
                    0.0,
                    0.0,
                    |kind, text| match kind {
                        crate::HeaderText::Reading => (text.to_owned(), renderer.reading_width()),
                        crate::HeaderText::Fact => renderer.measure_header_text(text),
                        _ => renderer.fit_tab_text(text),
                    },
                    None,
                );
                renderer.text.clear();
                let title_tabs = renderer.workspace_title_tabs(&workspace);
                let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                let mut rectangles = RectangleBatch::new(size.width, size.height);
                renderer.build_workspace(
                    &workspace,
                    WorkspaceFocus::Terminal,
                    &mut rectangles,
                    &[],
                    &title_tabs,
                    &pane_tabs,
                );
                let quota = &workspace.quotas[0];
                let width = quota.rect.width - renderer.measure_header_text(&quota.label).1;
                assert!((width - *dot_slot.get_or_insert(width)).abs() < 0.01);
                let cpu = workspace.cpu.as_ref().unwrap();
                for (slot, label, color, critical) in [
                    (
                        cpu.rect,
                        "80%",
                        Some(load_color(load)),
                        load == Load::Critical,
                    ),
                    (
                        workspace.quotas[0].rect,
                        workspace.quotas[0].label.as_str(),
                        quota_color,
                        !stale && reset == Some(1_011_250),
                    ),
                ] {
                    let text = renderer
                        .text
                        .iter()
                        .find(|t| {
                            t.buffer
                                .lines
                                .first()
                                .is_some_and(|line| line.text() == label)
                        })
                        .unwrap();
                    let ink = drawn_ink(
                        &mut renderer.fonts.font_system,
                        &text.buffer,
                        text.left,
                        text.top,
                    );
                    let diameter = (6.0 * scale as f32).round();
                    let left = (slot.right() - metrics.padding - diameter).round();
                    let top = ((ink.1 + ink.3) as f32 / 2.0 - diameter / 2.0).round();
                    let center = (left + diameter / 2.0, top + diameter / 2.0);
                    let visual =
                        workspace.bar_pill_rect(header_item_visual(slot, metrics), metrics);
                    assert!(left >= ink.2 as f32 + 4.0 * scale as f32 - 1.0);
                    assert!(top >= visual.top && top + diameter <= visual.bottom());
                    let ring = slot == quota.rect && reset == Some(1_017_400);
                    assert_eq!(
                        paint_at(&rectangles, center),
                        color.filter(|_| !ring).or(Some(palette::DARK.tab_idle))
                    );
                    if let Some(color) = color {
                        for point in [
                            (left + 0.5, center.1),
                            (left + diameter - 0.5, center.1),
                            (center.0, top + 0.5),
                            (center.0, top + diameter - 0.5),
                        ] {
                            assert_eq!(paint_at(&rectangles, point), Some(color));
                        }
                    }
                    for point in [(left - 0.5, center.1), (left + diameter + 0.5, center.1)] {
                        assert_eq!(paint_at(&rectangles, point), Some(palette::DARK.tab_idle));
                    }
                    let dot = color.map(|color| {
                        (
                            SceneRect {
                                left,
                                top,
                                width: diameter,
                                height: diameter,
                            },
                            color,
                        )
                    });
                    let matches = |batch: &RectangleBatch| {
                        chip_surface_matches(batch, visual, dot, ring, critical, metrics)
                    };
                    assert!(matches(&rectangles));
                    let original_length = rectangles.bytes.len();
                    for corruption in 0..3 {
                        match corruption {
                            0 => rectangles.push(
                                visual.left + 8.0 * scale as f32,
                                visual.top + visual.height * 0.75,
                                visual.width - 16.0 * scale as f32,
                                scale as f32,
                                color.unwrap_or(palette::DARK.secondary_text),
                                1.0,
                            ),
                            1 => push_chip_outline(
                                &mut rectangles,
                                visual,
                                chip_outline_color(critical),
                                metrics,
                            ),
                            _ => push_bar_widget(&mut rectangles, visual),
                        }
                        assert!(
                            !matches(&rectangles),
                            "extra chip paint {corruption} must fail the exact surface check"
                        );
                        rectangles.bytes.truncate(original_length);
                    }
                    let stroke = physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, metrics.scale);
                    assert_eq!(
                        paint_at(
                            &rectangles,
                            (
                                visual.left + visual.width / 2.0,
                                visual.top.round() + stroke / 2.0
                            )
                        ),
                        Some(if critical {
                            palette::DARK.load_critical
                        } else {
                            palette::DARK.card_outline
                        })
                    );
                }
            }
        }
    }

    #[test]
    fn stack_labels_keep_primary_text_unless_a_light_background_needs_contrast() {
        let dark = palette::DARK.primary_text;
        let stack = |b, compact| pane_title_ink(|p| p.primary_text, false, compact, b);
        for fill in [palette::DARK.terminal_fallback, grey(0), grey(40)] {
            assert_eq!(stack(Backing::card(fill, 0.8, true), false), (dark, None));
        }
        let light = Backing::Surface(grey(255)).palette().primary_text;
        for fill in [grey(255), rgb(Color::rgb(239, 241, 245)), grey(170)] {
            let b = Backing::card(fill, 0.8, true);
            let (ink, pill) = stack(b, false);
            assert!(pill.is_none() && b.surfaces().iter().all(|&s| contrast_ratio(ink, s) >= 4.5));
            assert!(fill == grey(170) || ink == light);
            assert_eq!(stack(b, true), (dark, Some(palette::DARK.bar_background)));
        }
        let (ink, pill) = stack(Backing::card(grey(118), 0.8, true), false);
        assert!(pill.is_none() && contrast_ratio(ink, grey(118)) >= 4.5);
    }

    fn title_contrast_renderer(size: PhysicalSize<u32>) -> Renderer {
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let mut renderer = Renderer::hosted(
            device,
            queue,
            wgpu::TextureFormat::Rgba8UnormSrgb,
            (size.width, size.height),
            1.0,
            FontSetup::new(&FontSettings::default()).unwrap(),
        )
        .unwrap();
        renderer.background_opacity = 0.8;
        renderer
    }

    #[test]
    fn agents_heading_contrasts_with_its_own_card() {
        let size = PhysicalSize::new(1280, 800);
        let mut renderer = title_contrast_renderer(size);
        let mut snapshot = popup_sidebar_snapshot();
        snapshot.tabs[0].selected_popup = Some("u1".into());
        let metrics = renderer.metrics();
        let workspace =
            WorkspaceScene::from_snapshot(&snapshot, size, metrics, 0.0, 0.0, |_, text| {
                renderer.fit_tab_text(text)
            });
        let dark = palette::DARK.terminal_fallback;
        let light = grey(255);
        for (frames, has_tab) in [(true, true), (true, false), (false, false)] {
            renderer.pane_frames = frames;
            let mut title_tabs = renderer.workspace_title_tabs(&workspace);
            let pane_tabs = renderer.workspace_pane_tabs(&workspace);
            assert_eq!(title_tabs.last().unwrap().is_some(), frames);
            if !has_tab {
                *title_tabs.last_mut().unwrap() = None;
            }
            let compact = frames && !has_tab;
            for (opacity, pane_fill, sidebar_fill, opaque_pill) in [
                (0.8, dark, light, compact),
                (0.8, light, dark, false),
                (0.1, dark, light, true),
                (0.1, light, dark, true),
            ] {
                renderer.background_opacity = opacity;
                renderer.text.clear();
                let mut batch = RectangleBatch::new(size.width, size.height);
                renderer.build_workspace(
                    &workspace,
                    WorkspaceFocus::Terminal,
                    &mut batch,
                    &[pane_fill, sidebar_fill],
                    &title_tabs,
                    &pane_tabs,
                );
                let text = renderer
                    .text
                    .iter()
                    .find(|text| {
                        text.buffer
                            .layout_runs()
                            .any(|run| run.text == SIDEBAR_TITLE)
                    })
                    .expect("painted Agents heading");
                let ink = rgb(text.color);
                let bar = palette::DARK.bar_background;
                let pill = opaque_pill.then_some(bar);
                let rule = crate::contour::title_rule_y(
                    text.top,
                    chrome_title_metrics(metrics).text_height,
                );
                for y in [rule - 2.5, rule + 2.5] {
                    assert_eq!(paint_at(&batch, (text.left + 8.0, y)), pill);
                }
                let surfaces = pill.map_or_else(
                    || card_surfaces(sidebar_fill, opacity, true),
                    |fill| [fill; 2],
                );
                for fill in surfaces {
                    assert!(contrast_ratio(ink, fill) >= 4.5, "{ink:?} on {fill:?}");
                }
                if compact {
                    assert!(contrast_ratio(ink, bar) >= 4.5);
                }
                if sidebar_fill == dark || opaque_pill {
                    assert_eq!(ink, palette::DARK.primary_text);
                } else {
                    assert_eq!(ink, Backing::Surface(light).palette().primary_text);
                }
                if opacity == 0.8 {
                    let g = &workspace.sidebar_headings[0];
                    let gt = renderer.text.iter().find(|t| t.top == g.rect.top).unwrap();
                    let run = gt.buffer.layout_runs().next().unwrap();
                    let name = rgb(gt.color);
                    let num = rgb(run.glyphs[0].color_opt.unwrap_or(gt.color));
                    assert_ne!(num, name);
                    if sidebar_fill == light {
                        for f in card_surfaces(light, opacity, true) {
                            assert!(
                                contrast_ratio(name, f) >= 4.5 && contrast_ratio(num, f) >= 4.5
                            );
                        }
                    } else {
                        assert!(name == palette::DARK.primary_text && num == palette::DARK.pane_id);
                    }
                }
                // The popup card title adapts to the popup terminal's background (eon-zcvbh).
                let popup = renderer.text.iter().find(|text| {
                    (text.buffer.layout_runs()).any(|run| Some(run.text) == workspace.popup_label())
                });
                let (ink, top) = popup.map(|text| (rgb(text.color), text.top)).unwrap();
                let rule = crate::contour::title_rule_y(top, metrics.height);
                let left = popup.unwrap().left + 8.0;
                let surfaces = paint_at(&batch, (left, rule - 2.5))
                    .map_or_else(|| card_surfaces(pane_fill, opacity, true), |fill| [fill; 2]);
                assert!(
                    surfaces
                        .iter()
                        .all(|&fill| contrast_ratio(ink, fill) >= 4.5)
                );
            }
        }
    }

    #[test]
    fn pane_header_labels_contrast_with_their_painted_backing() {
        let size = PhysicalSize::new(1280, 800);
        let mut renderer = title_contrast_renderer(size);
        let mut snapshot = popup_sidebar_snapshot();
        snapshot.sidebar = eon_workspace_protocol::v53::Sidebar::Closed;
        let panes = &mut snapshot.tabs[0].columns[0].panes;
        panes[0].label = "p1  Upper pane".into();
        panes[1].label = "p2  Lower pane".into();
        let [dark, middle, light] = [8, 160, 244].map(grey);
        let palette = &palette::DARK;
        for (frames, selected, hovered, background) in [
            (true, "p1", false, grey(255)),
            (true, "p1", false, light),
            (true, "p1", false, middle),
            (true, "p1", false, dark),
            (true, "p2", true, light),
            (false, "p2", true, light),
        ] {
            snapshot.tabs[0].selected_pane = Some(selected.into());
            snapshot.tabs[0].columns[0].expanded = selected.into();
            let metrics = renderer.metrics();
            let workspace =
                WorkspaceScene::from_snapshot(&snapshot, size, metrics, 0.0, 0.0, |_, text| {
                    renderer.fit_tab_text(text)
                });
            renderer.pane_frames = frames;
            renderer.text.clear();
            renderer.set_hovered_header(hovered.then(|| (WorkspaceFocus::Panes, selected.into())));
            let title_tabs = renderer.workspace_title_tabs(&workspace);
            let pane_tabs = renderer.workspace_pane_tabs(&workspace);
            let mut batch = RectangleBatch::new(size.width, size.height);
            renderer.build_workspace(
                &workspace,
                WorkspaceFocus::Terminal,
                &mut batch,
                &[background],
                &title_tabs,
                &pane_tabs,
            );
            for pane in &workspace.panes {
                let (text, run) = renderer
                    .text
                    .iter()
                    .flat_map(|text| text.buffer.layout_runs().map(move |run| (text, run)))
                    .find(|(_, run)| run.text == pane.label())
                    .expect("painted pane title");
                let bottom = frames && selected == "p1" && pane.id == "p2";
                let pill = if hovered && pane.selected {
                    Some(palette.chrome_highlight)
                } else if bottom && background != dark {
                    Some(palette.bar_background)
                } else {
                    None
                };
                let card =
                    workspace.card_fill(workspace.chrome, metrics, renderer.card_stroke_width());
                let center = if bottom {
                    card.bounds.bottom()
                } else {
                    text.top + 8.0
                };
                for y in [center - 2.5, center + 2.5] {
                    assert_eq!(paint_at(&batch, (text.left + 8.0, y)), pill);
                }
                let surfaces =
                    pill.map_or_else(|| card_surfaces(background, 0.8, true), |fill| [fill; 2]);
                assert_eq!(run.glyphs.first().unwrap().start, 0);
                assert!(run.glyphs.last().unwrap().start > pane.id.len() + 1);
                for glyph in run.glyphs {
                    let ink = rgb(glyph.color_opt.unwrap_or(text.color));
                    for fill in surfaces {
                        assert!(contrast_ratio(ink, fill) >= 4.5, "{} on {fill:?}", run.text);
                    }
                }
                if background == dark {
                    let seed = if pane.selected {
                        palette.primary_text
                    } else {
                        palette.secondary_text
                    };
                    assert_eq!(rgb(text.color), seed);
                }
            }
        }
        let b = Backing::card(light, 0.8, true);
        let focus = pane_title_ink(|p| p.primary_text, false, false, b).0;
        let idle = pane_title_ink(|p| p.secondary_text, false, false, b).0;
        let dead = pane_title_ink(|p| p.dead_pane_text, false, false, b).0;
        assert!(contrast_ratio(focus, light) > contrast_ratio(idle, light) && dead.r > dead.b + 30);
        for s in b.surfaces() {
            assert!(contrast_ratio(dead, s) >= 4.5);
        }
    }

    #[test]
    fn product_mark_conditional_halo_guards_low_contrast_surfaces() {
        use AppMark::{Antigravity, ClaudeCode, Codex, OpenCode};
        let sz = PhysicalSize::new(1280, 800);
        let mut r = chrome_renderer((sz.width, sz.height), 1.0);
        let m = r.metrics();
        let fit = |_: crate::scene::HeaderText<'_>, t: &str| (t.into(), t.len() as f32 * m.width);
        let ws = WorkspaceScene::from_snapshot(&popup_sidebar_snapshot(), sz, m, 0.0, 0.0, fit);
        let (base, surf) = (ws.sidebar_row("p1").unwrap(), Backing::Surface);
        let card = |c| Backing::card(c, 0.8, true);
        let slot = base.icon.unwrap().1;
        let [dark, latte, white] = [palette::DARK.terminal_fallback, grey(240), grey(255)];
        for (mark, s, hov, want) in [
            (Codex, surf(dark), false, false),
            (Codex, card(dark), false, false),
            (Codex, surf(latte), true, false),
            (Codex, surf(latte), false, true),
            (Codex, surf(white), false, true),
            (Codex, card(white), false, true),
            (Codex, surf(grey(90)), false, true),
            (ClaudeCode, surf(white), false, false),
            (ClaudeCode, surf(latte), false, true),
            (OpenCode, surf(latte), false, false),
            (OpenCode, card(white), false, false),
            (Antigravity, surf(white), false, false),
            (Antigravity, card(white), false, true),
            (ClaudeCode, card(grey(40)), false, false),
            (Antigravity, card(grey(40)), false, false),
        ] {
            let mut row = base.clone();
            row.icon = Some((AppIcon::Mark(mark), slot));
            r.text.clear();
            let mut b = RectangleBatch::new(sz.width, sz.height);
            r.push_attention_row(&row, ws.sidebar_list, hov, s, &mut b);
            let gs: Vec<_> = r.text.iter().filter(|t| t.custom_glyph.is_some()).collect();
            assert_eq!(gs.len(), 1 + usize::from(want), "{mark:?} {s:?} {hov}");
            let icon = gs.last().unwrap();
            assert!(icon.color == Color::rgb(255, 255, 255) && icon.left == slot.left);
            if want {
                let hg = gs[0].custom_glyph.unwrap();
                let px = rasterize_bar_icon(icon_req(hg.id, hg.width as u16), None).unwrap();
                assert!(
                    hg.width > slot.width && hg.width <= slot.width + 4.0 && px.data.contains(&255)
                );
                assert_eq!((px.content_type, px.data[0]), (ContentType::Mask, 0));
                for f in s.surfaces() {
                    assert!(contrast_ratio(rgb(gs[0].color), f) >= 3.0);
                }
            }
        }
        // The halo is pure black or white, the mark's own contrasting side when that reaches 3:1
        // (never a mid-grey near the mark); dark cards judge their nominal colour.
        let halo = |id, b| mark_halo_color(id, b).map(|c| c.r);
        let mid =
            [surf(grey(90)), card(grey(90)), card(grey(125))].map(|b| halo(CODEX_SYMBOL_ID, b));
        assert_eq!(
            (mid, halo(OPENCODE_LIGHT_ID, surf(grey(90)))),
            ([Some(0); 3], Some(255))
        );
        assert_eq!(halo(CLAUDE_CODE_ID, surf(grey(75))), Some(255));
        let low = Backing::card(rgb(Color::rgb(239, 241, 245)), 0.05, true);
        assert_eq!(halo(CLAUDE_CODE_ID, low), Some(0));
        for id in [CLAUDE_CODE_ID, ANTIGRAVITY_MARK_ID] {
            assert_eq!(halo(id, card(rgb(Color::rgb(30, 30, 46)))), None);
        }
    }

    #[test]
    fn empty_sidebar_hint_reads_on_light_and_dark_cards() {
        let (size, focus) = (PhysicalSize::new(1280, 800), WorkspaceFocus::Terminal);
        let mut r = title_contrast_renderer(size);
        r.pane_frames = true;
        let mut snapshot = popup_sidebar_snapshot();
        snapshot.tabs[0].columns[0].panes[0].attention = None;
        snapshot.tabs[0].popups[0].attention = None;
        let m = r.metrics();
        let fit = |_: crate::scene::HeaderText<'_>, t: &str| (t.into(), t.len() as f32 * m.width);
        let ws = WorkspaceScene::from_snapshot(&snapshot, size, m, 0.0, 0.0, fit);
        let t = (r.workspace_title_tabs(&ws), r.workspace_pane_tabs(&ws));
        assert!(t.0[0].is_some());
        let dark = palette::DARK.terminal_fallback;
        let latte = rgb(Color::rgb(239, 241, 245));
        for fill in [dark, grey(255), latte, grey(118)] {
            r.text.clear();
            let mut b = RectangleBatch::new(size.width, size.height);
            r.build_workspace(&ws, focus, &mut b, &[fill; 2], &t.0, &t.1);
            let seen = card_surfaces(fill, if fill.r > 200 { 0.8 } else { 1.0 }, true);
            let ok = |c| seen.iter().all(|&s| contrast_ratio(rgb(c), s) >= 4.5);
            let hint = (r.text.iter()).find(|t| t.buffer.lines[0].text().starts_with("No agent"));
            let stack = (r.text.iter()).find(|t| t.buffer.lines[0].text() == "Stack");
            let stack = stack.expect("painted Stack heading");
            assert!(ok(hint.unwrap().color) && ok(stack.color));
            assert_eq!(paint_at(&b, (stack.left + 8.0, stack.top + 8.0)), None);
        }
    }

    #[test]
    fn pane_identity_dimming_preserves_contrast_and_shaped_geometry() {
        let name = SceneColor {
            r: 239,
            g: 244,
            b: 248,
        };
        let black = SceneColor { r: 0, g: 0, b: 0 };
        let surfaces = |opacity| card_surfaces(black, opacity, true);
        let dim = pane_id_color(name, true, true, surfaces(0.8));
        assert_ne!(dim, name);
        assert!(
            contrast_ratio(
                dim,
                SceneColor {
                    r: 51,
                    g: 51,
                    b: 51
                }
            ) >= 4.5
        );
        assert_eq!(pane_id_color(name, true, true, surfaces(0.3)), name);
        let warm = rgb(Color::rgb(230, 220, 200));
        assert_eq!(
            pane_id_color(name, true, true, [warm; 2]),
            Backing::Surface(warm).palette().secondary_text
        );
        assert_eq!(pane_id_color(name, true, true, [grey(140); 2]), name);
        let s = card_surfaces(warm, 0.8, true);
        let id = pane_id_color(name, false, true, s);
        assert_eq!(id, Backing::Surface(warm).palette().pane_id);
        assert!(s.iter().all(|&f| contrast_ratio(id, f) >= 4.5));
        let mut fonts = test_sans();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(16.0, 18.0));
        buffer.set_size(Some(600.0), Some(40.0));
        buffer.set_text(
            "p7  Review pane labels",
            &Attrs::new().family(Family::SansSerif),
            shaping("p7  Review pane labels"),
            None,
        );
        buffer.shape_until_scroll(&mut fonts, false);
        let before = buffer.layout_runs().next().unwrap().line_w;
        color_label_identity(&mut buffer, &mut fonts, "p7", dim);
        let run = buffer.layout_runs().next().unwrap();
        assert_eq!(run.line_w, before);
        assert!(
            run.glyphs
                .iter()
                .filter(|glyph| glyph.start < 2)
                .all(|glyph| glyph.color_opt == Some(Color::rgb(dim.r, dim.g, dim.b)))
        );
        assert!(
            run.glyphs
                .iter()
                .filter(|glyph| glyph.start >= 4)
                .all(|glyph| glyph.color_opt.is_none())
        );
        let width = fit_header_text(&mut fonts, CellMetrics::for_scale(1.0), "p7", f32::INFINITY).1;
        let fitted = fit_header_text(
            &mut fonts,
            CellMetrics::for_scale(1.0),
            "p7  e\u{301} Review labels",
            width,
        );
        assert_eq!(fitted.0, "p7");
    }

    #[test]
    fn chrome_text_roles_keep_grey_labels_and_readable_identity_spans() {
        let light_blue = SceneColor {
            r: 162,
            g: 204,
            b: 230,
        };
        for color in [
            palette::DARK.hint_modifier_text,
            palette::DARK.hint_popup_text,
            palette::DARK.shortcut_key_text,
            palette::DARK.secondary_text,
            palette::DARK.primary_text,
            palette::DARK.pane_id,
            palette::DARK.dialog_scroll_thumb,
        ] {
            assert_ne!(color, palette::DARK.accent);
            assert_ne!(color, light_blue);
        }
        assert!(
            contrast_ratio(
                palette::DARK.dialog_scroll_thumb,
                palette::DARK.scrollbar_track
            ) >= 3.0
        );
        for (text, background) in [
            (
                palette::DARK.hint_popup_text,
                palette::DARK.tooltip_background,
            ),
            (palette::DARK.hint_modifier_text, palette::DARK.hint_keycap),
            (
                palette::DARK.hint_modifier_text,
                palette::DARK.chrome_highlight,
            ),
            (
                palette::DARK.shortcut_key_text,
                palette::DARK.dialog_background,
            ),
            (palette::DARK.shortcut_key_text, palette::DARK.control_hover),
            (
                palette::DARK.secondary_text,
                palette::DARK.dialog_background,
            ),
        ] {
            assert!(
                contrast_ratio(text, background) >= 4.5,
                "{text:?} on {background:?}"
            );
        }
        let black = SceneColor { r: 0, g: 0, b: 0 };
        assert!(
            contrast_ratio(palette::DARK.tab_idle, black)
                < contrast_ratio(palette::DARK.tab_hover, black)
        );
        assert!(
            contrast_ratio(palette::DARK.tab_hover, black)
                < contrast_ratio(palette::DARK.tab_selected, black)
        );
        assert!(contrast_ratio(palette::DARK.tab_selected, palette::DARK.bar_background) >= 3.0);
        assert!(contrast_ratio(palette::DARK.primary_text, palette::DARK.tab_selected) >= 4.5);
        let metrics = CellMetrics::for_scale(1.0);
        let mut fonts = test_sans();
        for (label, id) in [
            ("12  e\u{301}on", "12"),
            ("p7  Review pane", "p7"),
            ("12", "12"),
        ] {
            let mut buffer =
                Buffer::new(&mut fonts, Metrics::new(metrics.font_size, metrics.height));
            buffer.set_wrap(Wrap::None);
            buffer.set_text(
                label,
                &Attrs::new().family(Family::SansSerif),
                shaping(label),
                None,
            );
            buffer.shape_until_scroll(&mut fonts, false);
            let width = buffer.layout_runs().next().unwrap().line_w;
            for background in [
                palette::DARK.tab_idle,
                palette::DARK.tab_hover,
                SceneColor {
                    r: 40,
                    g: 42,
                    b: 54,
                },
                grey(255),
            ] {
                let identity = blend_to_contrast(palette::DARK.pane_id, background, 4.5);
                let name = blend_to_contrast(palette::DARK.primary_text, background, 4.5);
                assert!(contrast_ratio(identity, background) >= 4.5);
                assert!(contrast_ratio(name, background) >= 4.5);
                color_label_identity(&mut buffer, &mut fonts, id, identity);
                let run = buffer.layout_runs().next().unwrap();
                assert_eq!(run.line_w, width);
                assert_eq!(run.text, label);
                assert!(run.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
                for glyph in run.glyphs {
                    assert_eq!(
                        glyph.color_opt,
                        (glyph.start < id.len())
                            .then_some(Color::rgb(identity.r, identity.g, identity.b))
                    );
                }
            }
            let before = buffer.lines[0].attrs_list().clone();
            color_label_identity(&mut buffer, &mut fonts, "absent", palette::DARK.accent);
            assert_eq!(buffer.lines[0].attrs_list(), &before);
        }
    }

    #[test]
    fn eon_bar_widgets_fill_the_same_capsule_as_idle_tabs() {
        for scale in [1.0, 1.125, 1.25, 1.5, 2.0] {
            let visual = SceneRect {
                left: 8.0 * scale,
                top: 6.0 * scale,
                width: 40.0 * scale,
                height: 16.0 * scale,
            };
            let mut widget = RectangleBatch::new(128, 128);
            push_bar_widget(&mut widget, visual);
            let mut tab = RectangleBatch::new(128, 128);
            tab.push_rounded(
                visual,
                tokens::capsule_radius(visual.height),
                palette::DARK.tab_idle,
            );
            assert_eq!(widget.bytes, tab.bytes, "scale {scale}");
            // A filled capsule includes an opaque interior, unlike the old outline.
            assert!(vertex_chunks(&widget.bytes).iter().any(|vertex| {
                let value = |component: usize| {
                    f32::from_ne_bytes(vertex[component * 4..component * 4 + 4].try_into().unwrap())
                };
                (value(1) - (1.0 - (visual.top + visual.height / 2.0) / 64.0)).abs() < 0.1
                    && value(5) == 1.0
            }));
        }
    }

    #[test]
    fn bar_controls_keep_distinct_hover_press_and_mint_focus() {
        for scale in [1.0, 1.125, 1.25, 1.5, 2.0] {
            let visual = SceneRect {
                left: 8.0 * scale,
                top: 6.0 * scale,
                width: 40.0 * scale,
                height: 16.0 * scale,
            };
            for (hovered, pressed, fill) in [
                (false, false, palette::DARK.bar_background),
                (true, false, palette::DARK.control_hover),
                (true, true, palette::DARK.chrome_highlight),
            ] {
                let state = HeaderButtonState {
                    hovered,
                    pressed,
                    focused: false,
                    enabled: true,
                };
                let mut surface = RectangleBatch::new(128, 128);
                push_bar_control_surface(&mut surface, visual, state);
                let last = vertex_chunks(&surface.bytes).last().unwrap();
                for (i, component) in [fill.r, fill.g, fill.b].into_iter().enumerate() {
                    let offset = (i + 2) * 4;
                    assert_eq!(
                        f32::from_ne_bytes(last[offset..offset + 4].try_into().unwrap()),
                        f32::from(component) / 255.0
                    );
                }
                let mut focused = RectangleBatch::new(128, 128);
                push_bar_control_surface(
                    &mut focused,
                    visual,
                    HeaderButtonState {
                        focused: true,
                        ..state
                    },
                );
                let mut outline = RectangleBatch::new(128, 128);
                outline.push_rounded_outline(
                    visual,
                    tokens::capsule_radius(visual.height),
                    palette::DARK.accent,
                );
                assert!(focused.bytes.starts_with(&surface.bytes));
                assert!(focused.bytes.ends_with(&outline.bytes));
            }
        }
    }

    #[test]
    fn only_badges_wholly_inside_the_tab_viewport_are_drawn() {
        let badge = |left| TabBadge {
            state: AttentionState::Working,
            dimmed: false,
            rect: SceneRect {
                left,
                top: 4.0,
                width: 12.0,
                height: 12.0,
            },
        };
        let viewport = Some(SceneRect {
            width: 240.0,
            height: 40.0,
            ..SceneRect::default()
        });
        assert!(badge_inside(badge(228.0), viewport));
        // A fractional scroll that leaves a sliver inside still hides it past the edge.
        assert!(!badge_inside(badge(228.01), viewport));
        assert!(!badge_inside(badge(238.99), viewport));
        assert!(!badge_inside(badge(-0.01), viewport));
        assert!(badge_inside(badge(238.99), None));
    }

    #[test]
    fn braille_phases_rewrite_only_alpha_in_place_and_light_their_dots() {
        // A tick rewrites without the tab viewport's clip, which leaves a drawn badge unchanged,
        // down to the one-pixel badge of the smallest typography, at the viewport's edge.
        let viewport = Some(SceneRect {
            width: 240.0,
            height: 40.0,
            ..SceneRect::default()
        });
        for size in [24.0, 12.0, 6.0, 1.0] {
            let badge = TabBadge {
                state: AttentionState::Working,
                dimmed: false,
                rect: SceneRect {
                    left: 240.0 - size,
                    top: 4.0,
                    width: size,
                    height: size,
                },
            };
            let glyph = |phase, clip| {
                let mut rectangles = RectangleBatch::new(800, 600);
                rectangles.clip = clip;
                push_badge_glyph(
                    &mut rectangles,
                    badge,
                    Some(phase),
                    DEFAULT_FOCUS,
                    None,
                    false,
                );
                rectangles
                    .bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&value| f32::from_ne_bytes(value))
                    .collect::<Vec<_>>()
            };
            assert!(badge_inside(badge, viewport));
            let first = glyph(0, None);
            for (phase, character) in "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏".chars().enumerate() {
                let bits = SPINNER_FRAMES[phase];
                assert_eq!(char::from_u32(0x2800 + u32::from(bits)), Some(character));
                let turned = glyph(phase, None);
                assert_eq!(turned, glyph(phase, viewport));
                assert_eq!(turned.len(), first.len());
                // Each vertex is x, y, r, g, b, alpha: only alpha changes.
                for (vertex, first) in turned
                    .as_chunks::<6>()
                    .0
                    .iter()
                    .zip(first.as_chunks::<6>().0)
                {
                    assert_eq!(vertex[..5], first[..5]);
                }
                if size < 6.0 {
                    continue;
                }
                // Six dots of six vertices each; a lit dot's column and row name its braille dot.
                // Vertices are in clip space, whose y points up.
                let dots = turned
                    .as_chunks::<36>()
                    .0
                    .iter()
                    .map(|dot| (dot[0], -dot[1], dot[5]))
                    .collect::<Vec<_>>();
                assert_eq!(dots.len(), 6);
                let mut columns = dots.iter().map(|dot| dot.0).collect::<Vec<_>>();
                let mut rows = dots.iter().map(|dot| dot.1).collect::<Vec<_>>();
                for axis in [&mut columns, &mut rows] {
                    axis.sort_by(f32::total_cmp);
                    axis.dedup();
                }
                assert_eq!((columns.len(), rows.len()), (2, 3));
                let lit = dots
                    .iter()
                    .filter(|dot| dot.2 > 0.0)
                    .map(|dot| {
                        let column = columns.iter().position(|x| *x == dot.0).unwrap();
                        let row = rows.iter().position(|y| *y == dot.1).unwrap();
                        1u32 << (column * 3 + row)
                    })
                    .sum::<u32>();
                assert_eq!(lit, character as u32 - 0x2800, "{character} at {size}");
            }
        }
    }

    /// A badge's dots as one character per pixel: # a lit dot, . an unlit one.
    fn badge_art(
        state: AttentionState,
        left: f32,
        top: f32,
        size: f32,
        phase: Option<usize>,
    ) -> Vec<String> {
        let badge = TabBadge {
            state,
            dimmed: false,
            rect: SceneRect {
                left,
                top,
                width: size,
                height: size,
            },
        };
        let mut rectangles = RectangleBatch::new(800, 600);
        push_badge_glyph(&mut rectangles, badge, phase, DEFAULT_FOCUS, None, false);
        let side = size as usize;
        let mut rows = vec![vec![' '; side]; side];
        // Each dot is one quad of six vertices of x, y, r, g, b, alpha, in clip space.
        for dot in quad_chunks(&rectangles.bytes) {
            let value = |at: usize| f32::from_ne_bytes(dot[at..at + 4].try_into().unwrap());
            let xs = [0, 24, 48].map(|at| (value(at) + 1.0) * 400.0);
            let ys = [4, 28, 52].map(|at| (1.0 - value(at)) * 300.0);
            let low = |values: [f32; 3]| values.into_iter().fold(f32::MAX, f32::min);
            let high = |values: [f32; 3]| values.into_iter().fold(0.0, f32::max);
            let (dot_left, dot_top, dot_right, dot_bottom) = (low(xs), low(ys), high(xs), high(ys));
            for edge in [dot_left, dot_top, dot_right, dot_bottom] {
                assert!(
                    (edge - edge.round()).abs() < 1e-3,
                    "dots keep to whole pixels"
                );
            }
            let [dot_left, dot_top, dot_right, dot_bottom] =
                [dot_left, dot_top, dot_right, dot_bottom].map(f32::round);
            assert!(dot_left >= left && dot_right <= left + size);
            assert!(dot_top >= top && dot_bottom <= top + size);
            let mark = if value(20) > 0.0 { '#' } else { '.' };
            let (x, y) = (left.ceil(), top.ceil());
            for row in &mut rows[(dot_top - y) as usize..(dot_bottom - y) as usize] {
                row[(dot_left - x) as usize..(dot_right - x) as usize].fill(mark);
            }
        }
        rows.into_iter()
            .map(|row| row.into_iter().collect::<String>())
            .collect()
    }

    #[test]
    fn working_badges_draw_braille_dots_on_whole_pixels() {
        // The badges of the default typography at scales 1 and 2.
        let art =
            |left, top, size, phase| badge_art(AttentionState::Working, left, top, size, phase);
        // Frame 0, ⠋, is also the still form.
        assert_eq!(
            art(4.0, 4.0, 12.0, None),
            [
                "            ",
                "            ",
                "   ## ##    ",
                "   ## ##    ",
                "            ",
                "   ## ..    ",
                "   ## ..    ",
                "            ",
                "   .. ..    ",
                "   .. ..    ",
                "            ",
                "            ",
            ]
        );
        assert_eq!(
            art(4.0, 4.0, 24.0, None),
            [
                "                        ",
                "                        ",
                "                        ",
                "                        ",
                "       ####  ####       ",
                "       ####  ####       ",
                "       ####  ####       ",
                "       ####  ####       ",
                "                        ",
                "                        ",
                "       ####  ....       ",
                "       ####  ....       ",
                "       ####  ....       ",
                "       ####  ....       ",
                "                        ",
                "                        ",
                "       ....  ....       ",
                "       ....  ....       ",
                "       ....  ....       ",
                "       ....  ....       ",
                "                        ",
                "                        ",
                "                        ",
                "                        ",
            ]
        );
        for size in [12.0, 24.0] {
            assert_eq!(art(4.0, 4.0, size, None), art(4.0, 4.0, size, Some(0)));
            // A badge between pixels still draws whole-pixel dots inside it.
            art(4.5, 3.25, size, Some(4));
        }
    }

    #[test]
    fn background_badges_pulse_round_dots_and_keep_rewrite_geometry() {
        let badge = TabBadge {
            state: AttentionState::Background,
            dimmed: false,
            rect: SceneRect {
                left: 20.0,
                top: 30.0,
                width: 27.0,
                height: 27.0,
            },
        };
        for turning in [false, true] {
            let mut spinners = Spinners::new(turning, DEFAULT_FOCUS);
            let mut batch = RectangleBatch::new(800, 600);
            spinners.push_badge(
                badge,
                Backing::Surface(palette::DARK.bar_background),
                &mut batch,
            );
            assert_eq!(spinners.slots.len(), usize::from(turning));
        }
        let draw = |phase| {
            let mut batch = RectangleBatch::new(800, 600);
            push_badge_glyph(&mut batch, badge, phase, DEFAULT_FOCUS, None, true);
            batch.bytes
        };
        let first = draw(Some(0));
        assert_ne!(first, draw(Some(10)), "Background must pulse");
        for phase in 0..30 {
            let current = draw(Some(phase));
            assert_eq!(current.len(), first.len());
            for (current, first) in vertex_chunks(&current).iter().zip(vertex_chunks(&first)) {
                assert_eq!(current[..20], first[..20], "ticks change alpha only");
            }
        }
        let peaks = |bytes: &[u8]| {
            let mut peaks = [0.0_f32; 3];
            for quad in quad_chunks(bytes) {
                let x = (f32::from_ne_bytes(quad[..4].try_into().unwrap()) + 1.0) * 400.0;
                let dot =
                    (((x - badge.rect.left) / badge.rect.width * 3.0).floor() as usize).min(2);
                let alpha = f32::from_ne_bytes(quad[20..24].try_into().unwrap());
                peaks[dot] = peaks[dot].max(alpha);
            }
            peaks
        };
        assert_eq!(peaks(&draw(None)), [1.0; 3]);
        for (phase, dot) in [(0, 0), (10, 1), (20, 2)] {
            let peaks = peaks(&draw(Some(phase)));
            assert_eq!(peaks[dot], 1.0);
            assert!(peaks.into_iter().all(|alpha| (0.65..=1.0).contains(&alpha)));
            assert!(peaks.into_iter().filter(|alpha| *alpha == 1.0).count() == 1);
        }
    }

    #[test]
    fn round_attention_glyphs_have_soft_edges_and_bounded_axis_aligned_vertices() {
        let mut maximum = (0.0_f32, String::new());
        for size in [6.0, 12.0, 15.0, 16.0, 20.0, 24.0, 32.0, 256.0] {
            for state in [
                AttentionState::Background,
                AttentionState::Idle,
                AttentionState::Unavailable,
                AttentionState::Error,
                AttentionState::Finished,
            ] {
                for outline in [None, Some(palette::DARK.primary_text)] {
                    for dimmed in [false, true] {
                        let badge = TabBadge {
                            state,
                            dimmed,
                            rect: SceneRect {
                                left: 20.25,
                                top: 30.5,
                                width: size,
                                height: size,
                            },
                        };
                        let mut batch = RectangleBatch::new(800, 600);
                        push_badge_glyph(&mut batch, badge, None, DEFAULT_FOCUS, outline, true);
                        let opacity = if dimmed { 0.45 } else { 1.0 };
                        assert!(
                            vertex_chunks(&batch.bytes).iter().any(|v| {
                                let alpha = f32::from_ne_bytes(v[20..24].try_into().unwrap());
                                alpha > 0.0 && alpha < opacity
                            }),
                            "round edges need fractional coverage, {state:?}, {size}"
                        );
                        let ratio = batch.bytes.len() as f32 / 24.0 / size.ceil();
                        if ratio > maximum.0 {
                            maximum = (ratio, format!("{state:?} size={size} outline={outline:?}"));
                        }
                        assert!(
                            batch.bytes.len() / 24 <= 96 * size.ceil() as usize,
                            "{state:?} size={size} outline={outline:?}: {} vertices",
                            batch.bytes.len() / 24
                        );
                        for quad in quad_chunks(&batch.bytes) {
                            let mut xs = Vec::new();
                            let mut ys = Vec::new();
                            for vertex in vertex_chunks(quad) {
                                let x = (f32::from_ne_bytes(vertex[..4].try_into().unwrap()) + 1.0)
                                    * 400.0;
                                let y = (1.0
                                    - f32::from_ne_bytes(vertex[4..8].try_into().unwrap()))
                                    * 300.0;
                                let alpha = f32::from_ne_bytes(vertex[20..24].try_into().unwrap());
                                assert!(
                                    x >= badge.rect.left - 0.001 && x <= badge.rect.right() + 0.001
                                );
                                assert!(
                                    y >= badge.rect.top - 0.001 && y <= badge.rect.bottom() + 0.001
                                );
                                assert!(alpha >= 0.0 && alpha <= opacity);
                                xs.push(x);
                                ys.push(y);
                            }
                            for values in [&mut xs, &mut ys] {
                                values.sort_by(f32::total_cmp);
                                values.dedup();
                                assert!(
                                    values.len() <= 2,
                                    "round edges use coverage, not angled quads"
                                );
                            }
                        }
                    }
                }
            }
        }
        println!("maximum vertices/side: {maximum:?}");
    }

    #[test]
    fn animated_badge_ranges_keep_neighbor_bytes_and_soft_edges_in_every_backing() {
        for size in [12.0, 16.0, 20.0, 24.0, 32.0] {
            for backing in [
                Backing::BarPill(palette::DARK.tab_selected),
                Backing::Surface(palette::DARK.bar_background),
                Backing::card(
                    SceneColor {
                        r: 10,
                        g: 13,
                        b: 20,
                    },
                    0.4,
                    true,
                ),
            ] {
                let mut batch = RectangleBatch::new(800, 600);
                let mut spinners = Spinners::new(true, DEFAULT_FOCUS);
                for (index, state) in [AttentionState::Working, AttentionState::Background]
                    .into_iter()
                    .enumerate()
                {
                    batch.push(0.0, index as f32, 1.0, 1.0, palette::DARK.primary_text, 1.0);
                    let badge = TabBadge {
                        state,
                        dimmed: true,
                        rect: SceneRect {
                            left: 20.25 + index as f32 * 100.0,
                            top: 30.5,
                            width: size,
                            height: size,
                        },
                    };
                    spinners.push_badge(badge, backing, &mut batch);
                }
                batch.push(0.0, 2.0, 1.0, 1.0, palette::DARK.primary_text, 1.0);
                assert_eq!(spinners.slots.len(), 2);
                for phase in 0..tokens::BACKGROUND_PULSE_FRAMES {
                    let mut rewritten = batch.bytes.clone();
                    for slot in &spinners.slots {
                        let mut tick = RectangleBatch::new(800, 600);
                        push_badge_glyph(
                            &mut tick,
                            slot.badge,
                            Some(phase),
                            slot.color,
                            slot.outline,
                            slot.row,
                        );
                        assert_eq!(tick.bytes.len(), slot.length);
                        let original = &batch.bytes[slot.offset..slot.offset + slot.length];
                        for (first, current) in vertex_chunks(original)
                            .iter()
                            .zip(vertex_chunks(&tick.bytes))
                        {
                            assert_eq!(first[..20], current[..20]);
                        }
                        if slot.badge.state == AttentionState::Background {
                            assert!(
                                vertex_chunks(&tick.bytes).iter().any(|v| {
                                    let alpha = f32::from_ne_bytes(v[20..24].try_into().unwrap());
                                    alpha > 0.0 && alpha < 0.45 * tokens::BACKGROUND_PULSE_MIN_ALPHA
                                }),
                                "soft edges survive pulse and stale opacity"
                            );
                        }
                        rewritten[slot.offset..slot.offset + slot.length]
                            .copy_from_slice(&tick.bytes);
                    }
                    for (index, (original, current)) in
                        batch.bytes.iter().zip(&rewritten).enumerate()
                    {
                        if !spinners
                            .slots
                            .iter()
                            .any(|s| (s.offset..s.offset + s.length).contains(&index))
                        {
                            assert_eq!(
                                original, current,
                                "neighbor outside badge upload stays cached"
                            );
                        }
                    }
                }
                spinners.clear();
                assert!(
                    spinners.slots.is_empty(),
                    "no visible badge means no animation"
                );
            }
        }
    }

    #[test]
    fn round_glyph_coverage_is_symmetric_hollow_and_leaves_compact_dot_gaps() {
        for size in [12.0, 16.0, 20.0, 24.0, 32.0] {
            for state in [
                AttentionState::Idle,
                AttentionState::Unavailable,
                AttentionState::Background,
            ] {
                for outline in [None, Some(palette::DARK.primary_text)] {
                    let badge = TabBadge {
                        state,
                        dimmed: false,
                        rect: SceneRect {
                            left: 20.0,
                            top: 30.0,
                            width: size,
                            height: size,
                        },
                    };
                    let mut batch = RectangleBatch::new(800, 600);
                    push_badge_glyph(&mut batch, badge, None, DEFAULT_FOCUS, outline, true);
                    let mut coverage = vec![vec![0.0_f32; size as usize]; size as usize];
                    for quad in quad_chunks(&batch.bytes) {
                        let value = |at| f32::from_ne_bytes(quad[at..at + 4].try_into().unwrap());
                        let left = (((value(0) + 1.0) * 400.0 - badge.rect.left).round()) as usize;
                        let right =
                            (((value(48) + 1.0) * 400.0 - badge.rect.left).round()) as usize;
                        let y = (((1.0 - value(4)) * 300.0 - badge.rect.top).round()) as usize;
                        coverage[y][left..right].fill(value(20));
                    }
                    if state == AttentionState::Background {
                        if size == 12.0 {
                            assert!(
                                (0..12).all(|y| coverage[y][3] == 0.0 && coverage[y][7] == 0.0),
                                "one clear pixel between 3px compact discs"
                            );
                            assert!((0..3).all(|x| coverage[5][x] > 0.0));
                            assert!(
                                coverage[4][0] < coverage[5][1],
                                "round corner has less coverage than the centre"
                            );
                        }
                    } else {
                        for (y, row) in coverage.iter().enumerate() {
                            for (x, value) in row.iter().enumerate() {
                                assert_eq!(
                                    *value,
                                    coverage[x][size as usize - 1 - y],
                                    "quarter-turn symmetry, {state:?} {size}"
                                );
                            }
                        }
                        if state == AttentionState::Unavailable {
                            assert_eq!(
                                coverage[size as usize / 2][size as usize / 2],
                                0.0,
                                "Unavailable ring centre remains transparent"
                            );
                        } else {
                            assert_eq!(
                                coverage[size as usize / 2][size as usize / 2],
                                1.0,
                                "Idle dot centre is filled"
                            );
                            let area: f32 = coverage.iter().flatten().sum();
                            let radius = size * 0.175;
                            assert!(
                                outline.is_some()
                                    || (area - std::f32::consts::PI * radius * radius).abs() < size,
                                "Idle dot diameter scales from 5.6px at 1x"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn stroke_glyphs_join_without_a_notch_and_fit_their_badges() {
        for state in [AttentionState::Finished, AttentionState::Error] {
            for size in [16.0, 12.0, 24.0, 32.0] {
                for outline in [None, Some(grey(255))] {
                    let rect = SceneRect {
                        left: 20.0,
                        top: 30.0,
                        width: size,
                        height: size,
                    };
                    let badge = TabBadge {
                        state,
                        dimmed: false,
                        rect,
                    };
                    let mut batch = RectangleBatch::new(800, 600);
                    push_badge_glyph(&mut batch, badge, None, DEFAULT_FOCUS, outline, true);
                    let side = size as usize;
                    // Alpha, and how much of it is core colour rather than white outline.
                    let ink = |(x, y): (usize, usize)| {
                        let point = (rect.left + x as f32 + 0.5, rect.top + y as f32 + 0.5);
                        color_and_alpha_at(&batch, point).map_or((0.0, 0.0), |(color, alpha)| {
                            let core = f32::from(255 - color.g) / f32::from(255 - DEFAULT_FOCUS.g);
                            (alpha, alpha * core)
                        })
                    };
                    let line = |pixel: &dyn Fn(usize) -> (usize, usize)| {
                        (0..side).map(|i| ink(pixel(i))).collect::<Vec<_>>()
                    };
                    let strokes = if state == AttentionState::Finished {
                        [[(0.1, 0.6), (0.4, 0.88)], [(0.4, 0.88), (0.9, 0.2)]]
                    } else {
                        [[(0.15, 0.15), (0.85, 0.85)], [(0.85, 0.15), (0.15, 0.85)]]
                    };
                    let ring = (size / 12.0_f32).floor();
                    for (step, [a, b]) in (0..=8).flat_map(|i| strokes.map(|s| (i as f32 / 8.0, s)))
                    {
                        let at = |a: f32, b: f32| {
                            (ring + (size - 2.0 * ring) * (a + (b - a) * step)) as usize
                        };
                        let pixel = (at(a.0, b.0), at(a.1, b.1));
                        assert!(
                            ink(pixel).1 >= 0.5,
                            "no core at {pixel:?}, {state:?} size={size} {outline:?}"
                        );
                    }
                    if state == AttentionState::Finished {
                        for y in side * 3 / 4..side {
                            let row = line(&|x| (x, y));
                            let solid = (0..side).filter(|&x| row[x].1 >= 0.5).collect::<Vec<_>>();
                            assert!(
                                solid.windows(2).all(|pair| pair[0] + 1 == pair[1]),
                                "notched elbow, size={size} {outline:?} row {y}: {row:?}"
                            );
                        }
                    }
                    // A round end that fits touches an edge at a point. A clipped one is flat.
                    for edge in [
                        line(&|x| (x, 0)),
                        line(&|x| (x, side - 1)),
                        line(&|y| (0, y)),
                        line(&|y| (side - 1, y)),
                    ] {
                        assert!(
                            edge.windows(2).all(|pair| pair[0].0.min(pair[1].0) < 1.0),
                            "clipped stroke, {state:?} size={size} {outline:?}: {edge:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn software_adapters_draw_animated_badges_still_and_never_tick() {
        for state in [AttentionState::Working, AttentionState::Background] {
            let badge = TabBadge {
                state,
                dimmed: false,
                rect: SceneRect {
                    width: 12.0,
                    height: 12.0,
                    ..SceneRect::default()
                },
            };
            let mut spinners = Spinners::new(false, DEFAULT_FOCUS);
            let mut batch = RectangleBatch::new(800, 600);
            spinners.push_badge(
                badge,
                Backing::Surface(palette::DARK.bar_background),
                &mut batch,
            );
            assert!(
                spinners.slots.is_empty(),
                "motion-off/CPU schedules no tick"
            );
            let mut expected = RectangleBatch::new(800, 600);
            push_badge_glyph(
                &mut expected,
                badge,
                None,
                blend_to_contrast(DEFAULT_FOCUS, palette::DARK.bar_background, 3.0),
                None,
                true,
            );
            assert_eq!(batch.bytes, expected.bytes);
        }
    }

    fn popup_sidebar_snapshot() -> eon_workspace_protocol::v53::Snapshot {
        use eon_workspace_protocol::v53::{
            Attention, AttentionRecord, Column, Pane, Popup, PopupEntry, PopupGeometry, PopupKey,
            Sidebar, Snapshot, Tab,
        };

        let attention = Attention {
            state: AttentionState::Working,
            record: Some(AttentionRecord {
                kind: None,
                progress: None,
                app: "codex".into(),
                name: String::new(),
                title: "Review output".into(),
                message: String::new(),
                changed_at: 1,
                stale: false,
                others: 0,
            }),
        };
        let pane = |id: &str, attention| Pane {
            stopped_reason: None,
            id: id.into(),
            label: id.into(),
            pinned_name: None,
            tag: None,
            session: format!("terminal-{id}"),
            endpoint: format!("/tmp/{id}.sock").into_bytes(),
            live: true,
            attention,
        };
        Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: crate::fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![eon_workspace_protocol::v53::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: Some(AttentionState::Working),
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![PopupEntry {
                id: "agent".into(),
                label: "Agent".into(),
                shortcut: PopupKey::Unbound,
            }],
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                pending: false,
                selected_pane: Some("p2".into()),
                selected_popup: None,
                columns: vec![Column {
                    panes: vec![pane("p1", Some(attention.clone())), pane("p2", None)],
                    expanded: "p2".into(),
                }],
                popups: vec![Popup {
                    stopped_reason: None,
                    catalog_missing: false,
                    launch_directory: None,
                    saved_label: None,
                    id: "u1".into(),
                    entry: "agent".into(),
                    session: "terminal-u1".into(),
                    endpoint: b"/tmp/u1.sock".to_vec(),
                    attention: Some(attention),
                }],
                attention_rollup: Some(AttentionState::Working),
            }],
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: Sidebar::Open,
            attention_queue: Vec::new(),
        }
    }

    fn popup_sidebar_renderer() -> Renderer {
        let mut renderer = chrome_renderer((1280, 800), 1.0);
        renderer.background_opacity = 0.8;
        renderer
    }

    #[test]
    fn popup_keeps_workspace_backdrop_colors() {
        use super::super::{
            card_backdrops, push_frameless_backdrop,
            tests::{padding_scene, painted_rects},
        };
        use eon_workspace_protocol::v53::{Column, Response, Snapshot, encode_response};

        let mut snapshot = popup_sidebar_snapshot();
        let columns = &mut snapshot.tabs[0].columns;
        let selected = columns[0].panes.pop().unwrap();
        columns[0].expanded = columns[0].panes[0].id.clone();
        columns.push(Column {
            expanded: selected.id.clone(),
            panes: vec![selected],
        });
        let [left, right, popup] = [240, 60, 9].map(grey);
        let [left_scene, right_scene, popup_scene] =
            [(1, left), (2, right), (3, popup)].map(|(attachment, background)| {
                let mut scene = padding_scene();
                scene.graphics.attachment = attachment;
                crate::Scene {
                    background,
                    ..scene
                }
            });
        let mut model = crate::WorkspaceModel::default();
        model.apply(Response::Snapshot(snapshot.clone()));
        model.record_pane_background(Some(b"/tmp/p1.sock"), Some(&right_scene));
        model.record_pane_background(Some(b"/tmp/p1.sock"), Some(&left_scene));
        model.record_pane_background(Some(b"/tmp/p2.sock"), Some(&right_scene));
        let size = PhysicalSize::new(1280, 800);
        let mut renderer = popup_sidebar_renderer();
        renderer.panel_heading = crate::PanelHeading::Notch;
        let metrics = renderer.metrics();
        let peers = [Some(&left_scene)];
        let mut render = |model: &mut crate::WorkspaceModel,
                          snapshot: &Snapshot,
                          generation,
                          zoom,
                          outside: [SceneColor; 2]| {
            let showing = crate::active_popup(snapshot).is_some();
            encode_response(&Response::Snapshot(snapshot.clone())).unwrap();
            let (scene, peers) = if showing {
                (&popup_scene, &[][..])
            } else {
                (&right_scene, &peers[..])
            };
            let ws = WorkspaceScene::from_snapshot(snapshot, size, metrics, 0.0, 0.0, |_, text| {
                (text.into(), text.len() as f32 * metrics.width)
            });
            model.apply(Response::Snapshot(snapshot.clone()));
            model.record_pane_background(Some(b"/tmp/u1.sock"), Some(&popup_scene));
            ws.column_backgrounds
                .replace(model.column_backgrounds(zoom, Some(grey(0))));
            renderer.rebuild_if_needed(
                Some(scene),
                None,
                0.0,
                Some(&ws),
                peers,
                None,
                WorkspaceFocus::Terminal,
                "",
                true,
                "",
                generation,
            );
            assert_eq!(renderer.clear, wgpu::Color::TRANSPARENT);
            let stroke = renderer.card_stroke_width();
            let cards = card_backdrops(&ws, Some(scene), peers, metrics, stroke);
            if showing {
                let mut batch = RectangleBatch::new(1280, 800);
                let title = renderer.workspace_title_tabs(&ws).remove(0).unwrap();
                push_frameless_backdrop(&mut batch, &ws, &cards, Some(&title), metrics, 0.8);
                let quads = super::super::quad_chunks(&batch.bytes);
                assert!(quads.iter().all(|q| q[20..24] == 0.8_f32.to_ne_bytes()));
                let fills: Vec<_> = painted_rects(&batch).collect();
                for (i, a) in fills.iter().enumerate() {
                    assert!(!fills[..i].iter().any(|b| {
                        a.intersection(*b)
                            .is_some_and(|r| r.width > 0.01 && r.height > 0.01)
                    }));
                }
                let notch = ((title.row.left + title.start) / 2.0, title.top + 0.5);
                for (point, expected) in [
                    ((0.5, 799.5), outside[0]),
                    ((1279.5, 799.5), outside[1]),
                    ((600.5, 400.5), popup),
                    (notch, popup),
                ] {
                    assert_eq!(paint_at(&batch, point), Some(expected), "at {point:?}");
                }
            }
            let ink = ws.sidebar_headings.first().map(|heading| {
                renderer
                    .text
                    .iter()
                    .find(|text| text.left == heading.rect.left && text.top == heading.rect.top)
                    .unwrap()
                    .color
            });
            let fills: Vec<_> = cards.into_iter().map(|(_, color)| color).collect();
            (fills, ink)
        };
        let mut covered = snapshot.clone();
        covered.tabs[0].selected_popup = Some("u1".into());
        let mut cold = crate::WorkspaceModel::default();
        render(&mut cold, &covered, 0, false, [grey(0); 2]);

        let before = render(&mut model, &snapshot, 1, false, [left, right]);
        assert_eq!(before.0, [right, left, left]);
        assert!(before.1.is_some());
        snapshot.tabs[0].selected_popup = Some("u1".into());
        let during = render(&mut model, &snapshot, 2, false, [left, right]);
        let zoomed = render(&mut model, &snapshot, 3, true, [right; 2]);
        assert_eq!(zoomed.0, [popup, right]);
        assert_eq!(during, (vec![popup, left], before.1));
        snapshot.tabs[0].selected_popup = None;
        let uncovered = render(&mut model, &snapshot, 4, false, [left, right]);
        assert_eq!(uncovered, before);
        // The selected pane's last frame continues to supply its color after loss.
        snapshot.tabs[0].selected_pane = Some("p1".into());
        snapshot.tabs[0].columns[0].panes[0].live = false;
        snapshot.tabs[0].selected_popup = Some("u1".into());
        let after_loss = render(&mut model, &snapshot, 5, false, [left, right]);
        assert_eq!(after_loss, during);

        (snapshot.entries[0].id, snapshot.entries[0].label) = ("files".into(), "Files".into());
        let mut other = snapshot.tabs[0].clone();
        other.id = "t2".into();
        other.pending = true;
        other.columns.clear();
        other.selected_pane = None;
        other.popups[0].entry = "files".into();
        snapshot.tabs[0].selected_popup = None;
        snapshot.tabs[0].popups.clear();
        snapshot.tabs.push(other);
        snapshot.workspaces[0].tab_count = 2;
        snapshot.active_tab = "t2".into();
        let popup_only = render(&mut model, &snapshot, 6, false, [grey(0); 2]);
        assert_eq!(popup_only.0, [popup, grey(0)]);
        assert!(model.column_backgrounds(false, None).is_empty());
        snapshot.active_tab = "t1".into();
        model.apply(Response::Snapshot(snapshot));
        assert_eq!(
            model.column_backgrounds(false, None),
            [Some(left), Some(right)]
        );
    }

    #[test]
    fn covered_sidebar_uses_its_tabs_last_leftmost_background() {
        use eon_workspace_protocol::v53::{Response, encode_response};

        let size = PhysicalSize::new(1280, 800);
        let mut renderer = popup_sidebar_renderer();
        let metrics = renderer.metrics();
        let scene = |background| crate::Scene {
            background,
            ..super::super::tests::padding_scene()
        };
        let popup = scene(grey(90));
        let mut generation = 0;
        let mut render = |model: &mut crate::WorkspaceModel, terminal_default| {
            let snapshot = model.snapshot().unwrap();
            encode_response(&Response::Snapshot(snapshot.clone())).unwrap();
            let active = crate::active_popup(snapshot).map(|popup| popup.endpoint.clone());
            let ws = WorkspaceScene::from_snapshot(snapshot, size, metrics, 0.0, 0.0, |_, text| {
                (text.into(), text.len() as f32 * metrics.width)
            });
            let shown = active.as_deref().map(|endpoint| {
                model.record_pane_background(Some(endpoint), Some(&popup));
                &popup
            });
            ws.column_backgrounds
                .replace(model.column_backgrounds(false, Some(terminal_default)));
            generation += 1;
            renderer.rebuild_if_needed(
                shown,
                None,
                0.0,
                Some(&ws),
                &[],
                None,
                WorkspaceFocus::Terminal,
                "",
                true,
                "",
                generation,
            );
            let cards = card_backdrops(&ws, shown, &[], metrics, renderer.card_stroke_width());
            let heading = &ws.sidebar_headings[0];
            let ink = renderer
                .text
                .iter()
                .find(|text| text.left == heading.rect.left && text.top == heading.rect.top)
                .unwrap()
                .color;
            (cards[0].1, cards.last().unwrap().1, ink)
        };
        let mut failures = Vec::new();
        let mut check = |stage: &str, model: &mut crate::WorkspaceModel, terminal_default, bg| {
            let ink = card_text_ink(Backing::Surface(bg), |p| p.primary_text);
            let primary = model
                .snapshot()
                .and_then(crate::active_popup)
                .map_or(bg, |_| grey(90));
            let expected = (primary, bg, Color::rgb(ink.r, ink.g, ink.b));
            let actual = render(model, terminal_default);
            if actual != expected {
                failures.push((stage.to_owned(), actual, expected));
            }
        };
        for (theme, default) in [("dark", grey(0)), ("light", grey(240))] {
            let mut snapshot = popup_sidebar_snapshot();
            let mut pending = snapshot.clone();
            (pending.entries[0].id, pending.entries[0].label) = ("files".into(), "Files".into());
            let first = &mut pending.tabs[0];
            let mut one = first.columns.pop().unwrap();
            one.panes.truncate(1);
            one.expanded = one.panes[0].id.clone();
            first.pending = true;
            first.selected_pane = None;
            first.popups[0].entry = "files".into();
            first.selected_popup = Some("u1".into());
            let mut model = crate::WorkspaceModel::default();
            model.apply(Response::Snapshot(pending.clone()));
            check(&format!("{theme} pending"), &mut model, default, default);

            let first = &mut pending.tabs[0];
            first.pending = false;
            first.selected_popup = None;
            first.selected_pane = Some(one.expanded.clone());
            first.columns.push(one);
            model.apply(Response::Snapshot(pending));
            check(&format!("{theme} esc"), &mut model, default, default);

            snapshot.tabs[0].selected_popup = Some("u1".into());
            let mut model = crate::WorkspaceModel::default();
            model.apply(Response::Snapshot(snapshot.clone()));
            check(&format!("{theme} fresh"), &mut model, default, default);

            snapshot.tabs[0].selected_popup = None;
            model.apply(Response::Snapshot(snapshot.clone()));
            model.record_pane_background(Some(b"/tmp/p2.sock"), Some(&scene(grey(70))));
            snapshot.tabs[0].selected_popup = Some("u1".into());
            model.apply(Response::Snapshot(snapshot));
            check(&format!("{theme} frame"), &mut model, default, grey(70));
        }
        for level in [0, 32, 240] {
            let terminal_default = grey(0);
            let mut snapshot = popup_sidebar_snapshot();
            let mut other = snapshot.tabs[0].clone();
            other.id = "t2".into();
            other.columns[0].panes.truncate(1);
            let pane = &mut other.columns[0].panes[0];
            pane.id = "p3".into();
            pane.label = "p3".into();
            pane.session = "terminal-p3".into();
            pane.endpoint = b"/tmp/p3.sock".to_vec();
            other.columns[0].expanded = "p3".into();
            other.selected_pane = Some("p3".into());
            other.popups[0].id = "u2".into();
            other.popups[0].session = "terminal-u2".into();
            other.popups[0].endpoint = b"/tmp/u2.sock".to_vec();
            other.selected_popup = Some("u2".into());
            snapshot.tabs.push(other);
            snapshot.workspaces[0].tab_count = 2;
            let mut model = crate::WorkspaceModel::default();
            model.apply(Response::Snapshot(snapshot.clone()));
            model.record_pane_background(Some(b"/tmp/p2.sock"), Some(&scene(grey(level))));
            snapshot.tabs[0].selected_popup = Some("u1".into());
            model.apply(Response::Snapshot(snapshot.clone()));
            check("before close", &mut model, terminal_default, grey(level));

            let first = &mut snapshot.tabs[0];
            first.columns[0].panes.pop().unwrap();
            first.columns[0].expanded = "p1".into();
            first.selected_pane = Some("p1".into());
            model.apply(Response::Snapshot(snapshot.clone()));
            check("after close", &mut model, terminal_default, grey(level));

            snapshot.active_tab = "t2".into();
            model.apply(Response::Snapshot(snapshot.clone()));
            check("unseen tab", &mut model, terminal_default, terminal_default);
            snapshot.active_tab = "t1".into();
            model.apply(Response::Snapshot(snapshot));
            check("return to tab", &mut model, terminal_default, grey(level));
            model.record_pane_background(Some(b"/tmp/p1.sock"), Some(&scene(grey(70))));
            check("replacement frame", &mut model, terminal_default, grey(70));
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn popup_and_pane_rows_share_surfaces_in_every_state() {
        let snapshot = popup_sidebar_snapshot();
        let metrics = CellMetrics::for_scale(1.0);
        let scene = WorkspaceScene::from_snapshot(
            &snapshot,
            PhysicalSize::new(1600, 900),
            metrics,
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * metrics.width),
        );
        assert_eq!(scene.sidebar_rows().len(), 2);
        let mut row = scene.sidebar_rows()[0].clone();
        assert!(row.popup_marker.is_some());
        let [mid, white] = [128, 255].map(grey);
        let dark = palette::DARK.terminal_fallback;
        for srgb in [true, false] {
            let over_white = Backing::card(dark, 0.8, srgb).surfaces()[1];
            assert!(contrast_ratio(palette::DARK.tertiary_text, over_white) < 4.5);
        }
        for focus in focus_colors() {
            for (focused, current, hovered, dimmed) in
                (0..16).map(|bits| (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0))
            {
                row.focused = focused;
                row.current = current;
                row.glyph.dimmed = dimmed;
                for surface in [
                    Backing::card(dark, 0.8, true),
                    Backing::card(dark, 0.8, false),
                    Backing::card(white, 0.8, true),
                    Backing::card(white, 0.8, false),
                    Backing::card(mid, 0.8, true),
                    Backing::card(grey(170), 0.8, true),
                    Backing::Surface(dark),
                    Backing::Surface(white),
                ] {
                    let background = surface.nominal();
                    let paint = |row: &crate::SidebarRow| {
                        let mut rectangles = RectangleBatch::new(1600, 900);
                        let colors = push_attention_row_surface(
                            row,
                            hovered,
                            metrics.padding / 2.0,
                            surface,
                            &mut Spinners::new(false, focus),
                            &mut rectangles,
                        );
                        (colors, rectangles.bytes)
                    };
                    let popup = paint(&row);
                    let mut pane = row.clone();
                    pane.popup_marker = None;
                    assert_eq!(popup, paint(&pane));
                    let backing = if focused || hovered {
                        let rgb = [2, 3, 4].map(|i| {
                            (f32::from_ne_bytes(popup.1[i * 4..i * 4 + 4].try_into().unwrap())
                                * 255.0)
                                .round() as u8
                        });
                        Backing::Surface(SceneColor {
                            r: rgb[0],
                            g: rgb[1],
                            b: rgb[2],
                        })
                    } else {
                        surface
                    };
                    let resting = !focused && !hovered;
                    let roles = if resting {
                        surface.palette()
                    } else {
                        &palette::DARK
                    };
                    let seeds = if current {
                        [roles.primary_text; 2]
                    } else if dimmed {
                        [roles.secondary_text, roles.tertiary_text]
                    } else {
                        [roles.primary_text, roles.secondary_text]
                    };
                    for (text, seed) in [popup.0.0, popup.0.1].into_iter().zip(seeds) {
                        if resting && background != mid {
                            for painted in surface.surfaces() {
                                let ratio = contrast_ratio(text, painted);
                                assert!(ratio >= 4.5, "{text:?} on {painted:?}: {ratio:.2}:1");
                            }
                            // Only the stale detail on a translucent dark card may leave its seed.
                            let lifted = seed == palette::DARK.tertiary_text
                                && matches!(surface, Backing::Translucent(..));
                            let pinned = [white, dark].contains(&background) && !lifted;
                            assert!(!pinned || text == seed, "{text:?}");
                        } else {
                            assert_eq!(text, blend_to_contrast(seed, backing.nominal(), 4.5));
                        }
                    }
                    assert_eq!(popup.0.2, backing);
                    if resting && dimmed && !current && background == dark {
                        for painted in surface.surfaces() {
                            let ratio = |ink| contrast_ratio(ink, painted);
                            assert!(ratio(popup.0.1) < ratio(popup.0.0), "{painted:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sidebar_hover_and_keyboard_fill_remain_distinct_from_rest() {
        let snapshot = popup_sidebar_snapshot();
        let metrics = CellMetrics::for_scale(1.0);
        let scene = WorkspaceScene::from_snapshot(
            &snapshot,
            PhysicalSize::new(1600, 900),
            metrics,
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * metrics.width),
        );
        let mut row = scene.sidebar_rows()[0].clone();
        for background in [palette::DARK.bar_background, palette::DARK.chrome_highlight]
            .into_iter()
            .chain((0..=255).map(|value| SceneColor {
                r: value,
                g: value,
                b: value,
            }))
        {
            for current in [false, true] {
                row.current = current;
                for (focused, hovered) in [(false, true), (true, false), (true, true)] {
                    row.focused = focused;
                    let mut batch = RectangleBatch::new(1600, 900);
                    push_attention_row_surface(
                        &row,
                        hovered,
                        tokens::inner_radius(metrics),
                        Backing::Surface(background),
                        &mut Spinners::new(false, DEFAULT_FOCUS),
                        &mut batch,
                    );
                    let rgb = [2, 3, 4].map(|i| {
                        (f32::from_ne_bytes(batch.bytes[i * 4..i * 4 + 4].try_into().unwrap())
                            * 255.0)
                            .round() as u8
                    });
                    let fill = SceneColor {
                        r: rgb[0],
                        g: rgb[1],
                        b: rgb[2],
                    };
                    assert!(contrast_ratio(fill, background) >= 1.5);
                    let expected =
                        if contrast_ratio(palette::DARK.chrome_highlight, background) >= 1.5 {
                            palette::DARK.chrome_highlight
                        } else {
                            blend_to_contrast(background, background, 1.5)
                        };
                    assert_eq!(fill, expected, "{background:?}, current={current}");
                }
            }
        }
    }

    #[test]
    fn sidebar_rows_keep_current_and_keyboard_outlines_distinct_and_content_readable() {
        let snapshot = popup_sidebar_snapshot();

        // The approved outline stays the same on hover; 3:1 is against the sidebar background.
        assert!(contrast_ratio(DEFAULT_FOCUS, palette::DARK.chrome_highlight) < 3.0);
        assert_ne!(DEFAULT_FOCUS, palette::DARK.chrome_highlight);
        for scale in [1.0, 1.125, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            let size = PhysicalSize::new((1600.0 * scale) as u32, (900.0 * scale) as u32);
            let scene =
                WorkspaceScene::from_snapshot(&snapshot, size, metrics, 0.0, 0.0, |_, text| {
                    (text.into(), text.len() as f32 * metrics.width)
                });
            let mut row = scene.sidebar_rows()[0].clone();
            row.glyph.dimmed = false;
            // Exercise fractional placement and the clipping used by the shared list painter.
            row.rect.left += 0.25;
            row.rect.top += 0.25;
            let outer = SceneRect {
                left: row.rect.left.ceil(),
                top: row.rect.top.ceil(),
                width: row.rect.right().floor() - row.rect.left.ceil(),
                height: row.rect.bottom().floor() - row.rect.top.ceil(),
            };
            let inner = SceneRect {
                left: outer.left + 1.0,
                top: outer.top + 1.0,
                width: outer.width - 2.0,
                height: outer.height - 2.0,
            };
            for background in [
                palette::DARK.bar_background,
                palette::DARK.chrome_highlight,
                SceneColor { r: 4, g: 5, b: 7 },
                grey(80),
                grey(100),
                grey(128),
                grey(255),
            ] {
                for focus in focus_colors() {
                    let current_color = blend_to_contrast(focus, background, 3.0);
                    assert!(contrast_ratio(current_color, background) >= 3.0);
                    for opacity in [0.8, 1.0] {
                        let surface = Backing::card(background, opacity, true);
                        for (current, focused, hovered) in
                            (0..8).map(|bits| (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0))
                        {
                            row.current = current;
                            row.focused = focused;
                            let fill = (focused || hovered).then(|| {
                                if contrast_ratio(palette::DARK.chrome_highlight, background) >= 1.5
                                {
                                    palette::DARK.chrome_highlight
                                } else {
                                    blend_to_contrast(background, background, 1.5)
                                }
                            });
                            let under = fill.unwrap_or(background);
                            for state in [
                                AttentionState::NeedsInput,
                                AttentionState::Error,
                                AttentionState::Finished,
                                AttentionState::Working,
                                AttentionState::Background,
                                AttentionState::Idle,
                                AttentionState::Unavailable,
                            ] {
                                row.glyph.state = state;
                                let mut batch = RectangleBatch::new(size.width, size.height);
                                batch.clip = Some(row.rect);
                                let colors = push_attention_row_surface(
                                    &row,
                                    hovered,
                                    tokens::inner_radius(metrics),
                                    surface,
                                    &mut Spinners::new(false, focus),
                                    &mut batch,
                                );
                                let mut expected = RectangleBatch::new(size.width, size.height);
                                expected.clip = Some(row.rect);
                                if let Some(fill) = fill {
                                    expected.push_rounded(
                                        row.rect,
                                        tokens::inner_radius(metrics),
                                        fill,
                                    );
                                    assert_ne!(current_color, fill);
                                }
                                let outline_start = expected.bytes.len();
                                if current {
                                    expected.push_rounded_outline(
                                        outer,
                                        tokens::inner_radius(metrics).round(),
                                        current_color,
                                    );
                                }
                                if focused {
                                    let mint = blend_to_contrast(palette::DARK.accent, under, 3.0);
                                    assert!(contrast_ratio(mint, under) >= 3.0);
                                    expected.push_rounded_outline(
                                        if current { inner } else { outer },
                                        (tokens::inner_radius(metrics).round()
                                            - if current { 1.0 } else { 0.0 })
                                        .max(0.0),
                                        mint,
                                    );
                                }
                                let outline_end = expected.bytes.len();
                                let backing = fill.map_or(surface, Backing::Surface);
                                let mut badge = RectangleBatch::new(size.width, size.height);
                                badge.clip = Some(row.rect);
                                Spinners::new(false, focus)
                                    .push_badge(row.glyph, backing, &mut badge);
                                expected.bytes.extend_from_slice(&badge.bytes);
                                assert_eq!(
                                    batch.bytes, expected.bytes,
                                    "scale={scale}, {background:?}, {focus:?}, {state:?}, current={current}, focused={focused}, hovered={hovered}, opacity={opacity}"
                                );
                                for vertex in
                                    vertex_chunks(&batch.bytes[outline_start..outline_end])
                                {
                                    let ndc = [0, 1].map(|i| {
                                        f32::from_ne_bytes(
                                            vertex[i * 4..i * 4 + 4].try_into().unwrap(),
                                        )
                                    });
                                    for pixel in [
                                        (ndc[0] + 1.0) * size.width as f32 / 2.0,
                                        (1.0 - ndc[1]) * size.height as f32 / 2.0,
                                    ] {
                                        assert!(
                                            (pixel - pixel.round()).abs() < 0.001,
                                            "scale={scale}, fractional outline edge {pixel}"
                                        );
                                    }
                                }
                                for text in [colors.0, colors.1] {
                                    assert!(
                                        contrast_ratio(text, under) >= 4.5,
                                        "{background:?}, {text:?}"
                                    );
                                }
                                for vertex in vertex_chunks(&badge.bytes) {
                                    let color = vertex_color(vertex);
                                    for under in backing.surfaces() {
                                        assert!(
                                            contrast_ratio(color, under) >= 3.0,
                                            "{state:?}: {color:?} on {under:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn popup_marker_is_two_crisp_hollow_windows_with_the_back_occluded() {
        let mut snapshot = popup_sidebar_snapshot();
        let attention = snapshot.tabs[0].popups[0].attention.as_mut().unwrap();
        attention.state = AttentionState::NeedsInput;
        attention.record.as_mut().unwrap().message = "A question".into();
        let color = palette::DARK.secondary_text;
        let mut fractional_top = false;
        for (scale, font_size, height, padding) in [
            (1.0_f32, 16.0_f32, 19.0, 12.0),
            (1.125, 18.0, 21.0, 14.0),
            (2.0, 32.0, 38.0, 24.0),
            (1.0, 16.0, 18.0, 13.0),
            (1.0, 6.0, 7.0, 5.0),
            (1.125, 6.75, 8.0, 6.0),
            (2.0, 12.0, 14.0, 10.0),
        ] {
            let metrics = CellMetrics {
                scale,
                width: (font_size * 0.625).round(),
                height,
                font_size,
                padding,
            };
            let scene = WorkspaceScene::from_snapshot(
                &snapshot,
                PhysicalSize::new((1600.0 * scale) as u32, (900.0 * scale) as u32),
                metrics,
                0.0,
                0.0,
                |_, text| (text.into(), text.len() as f32 * metrics.width),
            );
            let row = &scene.sidebar_rows()[0];
            let marker = row.popup_marker.unwrap();
            fractional_top |=
                marker.top.fract() != 0.0 && (row.rect.height - marker.height) % 2.0 != 0.0;
            let rect = SceneRect {
                left: marker.left.round(),
                top: marker.top.round(),
                ..marker
            };
            let side = (rect.width * 2.0 / 3.0).round();
            let offset = rect.width - side;
            let front = SceneRect {
                left: rect.left + offset,
                width: side,
                height: side,
                ..rect
            };
            let back = SceneRect {
                left: rect.left,
                top: rect.top + offset,
                ..front
            };
            for border in 1..=3 {
                let full_stroke = physical_outline_width(border, scale);
                let stroke = full_stroke.min(((side - 1.0) / 2.0).floor());
                let mut batch = RectangleBatch::new(2048, 2048);
                push_popup_marker(&mut batch, marker, full_stroke, color);
                let ink = quad_chunks(&batch.bytes)
                    .iter()
                    .map(|quad| {
                        let value = |vertex: usize, component: usize| {
                            let offset = vertex * VERTEX_SIZE as usize + component * 4;
                            f32::from_ne_bytes(quad[offset..offset + 4].try_into().unwrap())
                        };
                        let quad = SceneRect {
                            left: (value(0, 0) + 1.0) * 1024.0,
                            top: (1.0 - value(0, 1)) * 1024.0,
                            width: (value(2, 0) - value(0, 0)) * 1024.0,
                            height: (value(0, 1) - value(2, 1)) * 1024.0,
                        };
                        assert_eq!((quad.top.fract(), quad.bottom().fract()), (0.0, 0.0));
                        if quad.height > 1.0 {
                            assert_eq!((quad.left.fract(), quad.right().fract()), (0.0, 0.0));
                        }
                        assert!(quad.left >= rect.left && quad.right() <= rect.right());
                        assert!(quad.top >= rect.top && quad.bottom() <= rect.bottom());
                        (quad, value(0, 5))
                    })
                    .collect::<Vec<_>>();
                let coverage = |x, y| {
                    ink.iter()
                        .filter(|(quad, _)| quad.contains(x, y))
                        .map(|(_, alpha)| alpha)
                        .sum::<f32>()
                };
                let old_top = rect.left + (rect.width / 4.0).round() + 0.5;
                assert_eq!(
                    coverage(old_top, rect.top + 0.5),
                    0.0,
                    "single checkbox outline"
                );
                for pixel in 0..side as u32 {
                    let position = pixel as f32 + 0.5;
                    let expected = if position < stroke || position >= side - stroke {
                        1.0
                    } else {
                        0.0
                    };
                    assert_eq!(
                        coverage(front.left + side / 2.0, front.top + position),
                        expected,
                        "front vertical at scale {scale}, border {border}, pixel {pixel}"
                    );
                    assert_eq!(
                        coverage(front.left + position, front.top + side / 2.0),
                        expected,
                        "front horizontal at scale {scale}, border {border}, pixel {pixel}"
                    );
                }
                let radius = (side / 4.0).round();
                for x in stroke as u32..(side - stroke) as u32 {
                    for y in stroke as u32..(side - stroke) as u32 {
                        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                        let dx = (radius - x + 0.5).max(x + 0.5 - (side - radius)).max(0.0);
                        let dy = (radius - y + 0.5).max(y + 0.5 - (side - radius)).max(0.0);
                        if dx * dx + dy * dy <= (radius - stroke).max(0.0).powi(2) {
                            assert_eq!(
                                coverage(front.left + x, front.top + y),
                                0.0,
                                "rear stroke inside front at scale {scale}, border {border}"
                            );
                        }
                    }
                }
                assert_eq!(
                    coverage(back.left + stroke / 2.0, back.top + side / 2.0),
                    1.0
                );
                assert_eq!(
                    coverage(back.left + side / 2.0, back.bottom() - stroke / 2.0),
                    1.0
                );
                assert_eq!(coverage(back.left + side / 2.0, back.top + side / 2.0), 0.0);
                for (x, y) in [
                    (front.right() - 0.5, front.top + 0.5),
                    (back.left + 0.5, back.bottom() - 0.5),
                ] {
                    assert!(coverage(x, y) < 1.0, "square corner remains");
                }
                for vertex in vertex_chunks(&batch.bytes) {
                    for (component, channel) in [color.r, color.g, color.b].into_iter().enumerate()
                    {
                        let offset = (component + 2) * 4;
                        let actual =
                            f32::from_ne_bytes(vertex[offset..offset + 4].try_into().unwrap());
                        assert!((actual - f32::from(channel) / 255.0).abs() < 0.001);
                    }
                }
            }
            let mut empty = RectangleBatch::new(2048, 2048);
            push_popup_marker(
                &mut empty,
                SceneRect {
                    width: 0.0,
                    height: 0.0,
                    ..marker
                },
                1.0,
                color,
            );
            assert!(empty.bytes.is_empty());
        }
        assert!(
            fractional_top,
            "scene geometry must exercise odd row/marker parity"
        );
    }

    #[test]
    fn attention_badges_use_bare_surfaces_and_only_outline_impossible_pairs() {
        for (state, source) in [
            (
                AttentionState::NeedsInput,
                palette::DARK.attention_needs_input,
            ),
            (AttentionState::Error, palette::DARK.attention_error),
            (AttentionState::Finished, palette::DARK.attention_finished),
            (AttentionState::Working, DEFAULT_FOCUS),
            (AttentionState::Background, DEFAULT_FOCUS),
            (AttentionState::Idle, palette::DARK.attention_idle),
            (AttentionState::Unavailable, palette::DARK.attention_idle),
        ] {
            for focus in focus_colors() {
                let source =
                    if matches!(state, AttentionState::Working | AttentionState::Background) {
                        focus
                    } else {
                        source
                    };
                let contrast = |edge: &SceneColor| contrast_ratio(source, *edge);
                let outline = [grey(255), grey(0)]
                    .into_iter()
                    .max_by(|a, b| contrast(a).total_cmp(&contrast(b)))
                    .unwrap();
                assert!(contrast(&outline) >= 3.0);
                for background in [
                    palette::DARK.terminal_fallback,
                    palette::DARK.dialog_background,
                    palette::DARK.bar_background,
                    palette::DARK.tab_idle,
                    palette::DARK.tab_hover,
                    palette::DARK.tab_selected,
                    grey(119),
                    grey(255),
                    SceneColor {
                        r: 10,
                        g: 80,
                        b: 150,
                    },
                ] {
                    for opacity in [0.0, 0.3, 0.4, 0.8, 1.0] {
                        let surfaces = card_surfaces(background, opacity, true);
                        let resolved = if opacity == 1.0 {
                            Some(blend_to_contrast(source, background, 3.0))
                        } else {
                            blend_to_contrast_pair(source, surfaces, 3.0)
                        };
                        if opacity == 0.8 || opacity == 1.0 {
                            assert!(resolved.is_some());
                        }
                        for dimmed in [false, true] {
                            let badge = TabBadge {
                                state,
                                dimmed,
                                rect: SceneRect {
                                    width: 16.0,
                                    height: 16.0,
                                    ..SceneRect::default()
                                },
                            };
                            let mut actual = RectangleBatch::new(800, 600);
                            let mut spinners = Spinners::new(true, focus);
                            spinners.push_badge(
                                badge,
                                Backing::card(background, opacity, true),
                                &mut actual,
                            );
                            assert!(!actual.bytes.is_empty());
                            let alpha = if dimmed { 0.45 } else { 1.0 };
                            for vertex in vertex_chunks(&actual.bytes) {
                                let color = vertex_color(vertex);
                                let value = f32::from_ne_bytes(vertex[20..24].try_into().unwrap());
                                assert!((0.0..=alpha).contains(&value));
                                if let Some(resolved) = resolved {
                                    assert_eq!(
                                        color, resolved,
                                        "{state:?}, {background:?}, opacity={opacity}, source={source:?}"
                                    );
                                    assert!(
                                        surfaces
                                            .into_iter()
                                            .all(|surface| contrast_ratio(color, surface) >= 3.0)
                                    );
                                } else {
                                    // Round glyphs premix 32 coverage steps. The rest stay unmixed.
                                    let steps = match state {
                                        AttentionState::Working | AttentionState::NeedsInput => 1,
                                        _ => 32,
                                    };
                                    let [mixed, core, edge] = [color, source, outline]
                                        .map(|color| [color.r, color.g, color.b].map(f32::from));
                                    assert!(
                                        (0..=steps).any(|step| {
                                            let t = step as f32 / steps as f32;
                                            (0..3).all(|i| {
                                                mixed[i]
                                                    == (edge[i] + (core[i] - edge[i]) * t).round()
                                            })
                                        }),
                                        "{state:?} {color:?} is no blend of {source:?} and {outline:?}"
                                    );
                                }
                            }
                            if resolved.is_none() && state != AttentionState::Working {
                                for row in
                                    quad_chunks(&actual.bytes).chunk_by(|a, b| a[4..8] == b[4..8])
                                {
                                    let ends = [&row[0], &row[row.len() - 1]]
                                        .map(|quad| vertex_color(&quad[..24]));
                                    assert_eq!(ends, [outline; 2], "unenclosed core, {state:?}");
                                }
                            }
                            if let Some(color) = resolved {
                                let mut expected = RectangleBatch::new(800, 600);
                                push_badge_glyph(&mut expected, badge, Some(0), color, None, true);
                                assert_eq!(
                                    actual.bytes, expected.bytes,
                                    "a plain badge has only glyph geometry"
                                );
                            }
                            assert_eq!(
                                spinners.slots.first().map(|slot| slot.offset),
                                matches!(
                                    state,
                                    AttentionState::Working | AttentionState::Background
                                )
                                .then_some(0)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn card_surfaces_match_native_srgb_premultiplication() {
        let white = grey(255);
        assert_eq!(
            card_surfaces(white, 0.3, true),
            [
                SceneColor {
                    r: 149,
                    g: 149,
                    b: 149
                },
                white
            ]
        );
        assert_eq!(
            card_surfaces(white, 0.3, false)[0],
            SceneColor {
                r: 77,
                g: 77,
                b: 77
            }
        );
        assert_eq!(
            card_surfaces(palette::DARK.terminal_fallback, 1.0, true),
            [palette::DARK.terminal_fallback; 2]
        );
    }

    #[test]
    fn row_spinner_dots_grow_while_bar_dots_keep_their_size() {
        for (size, surface, expected) in [
            (16.0, Backing::Surface(palette::DARK.bar_background), 4.0),
            (12.0, Backing::Surface(palette::DARK.bar_background), 3.0),
            (20.0, Backing::Surface(palette::DARK.bar_background), 5.0),
            (24.0, Backing::Surface(palette::DARK.bar_background), 6.0),
            (27.0, Backing::Surface(palette::DARK.bar_background), 7.0),
            (32.0, Backing::Surface(palette::DARK.bar_background), 8.0),
            (54.0, Backing::Surface(palette::DARK.bar_background), 14.0),
            (12.0, Backing::BarPill(palette::DARK.tab_selected), 2.0),
        ] {
            let badge = TabBadge {
                state: AttentionState::Working,
                dimmed: false,
                rect: SceneRect {
                    width: size,
                    height: size,
                    ..SceneRect::default()
                },
            };
            let mut batch = RectangleBatch::new(800, 600);
            let mut spinners = Spinners::new(true, DEFAULT_FOCUS);
            spinners.push_badge(badge, surface, &mut batch);
            let x = |at| f32::from_ne_bytes(batch.bytes[at..at + 4].try_into().unwrap()) * 400.0;
            assert!(
                (x(48) - x(0) - expected).abs() < 0.001,
                "size={size}, {surface:?}"
            );
            let slot = &spinners.slots[0];
            let mut visited = [false; 6];
            let mut lit_bounds = [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ];
            for phase in 0..SPINNER_FRAMES.len() {
                let mut turned = RectangleBatch::new(800, 600);
                push_badge_glyph(
                    &mut turned,
                    slot.badge,
                    Some(phase),
                    slot.color,
                    slot.outline,
                    slot.row,
                );
                assert_eq!(turned.bytes.len(), batch.bytes.len());
                for (first, turned) in vertex_chunks(&batch.bytes)
                    .iter()
                    .zip(vertex_chunks(&turned.bytes))
                {
                    assert_eq!(first[..20], turned[..20], "ticks only change dot alpha");
                }
                for (index, dot) in quad_chunks(&turned.bytes).iter().enumerate() {
                    if f32::from_ne_bytes(dot[20..24].try_into().unwrap()) == 0.0 {
                        continue;
                    }
                    visited[index] = true;
                    for vertex in vertex_chunks(dot) {
                        let x = (f32::from_ne_bytes(vertex[..4].try_into().unwrap()) + 1.0) * 400.0;
                        let y =
                            (1.0 - f32::from_ne_bytes(vertex[4..8].try_into().unwrap())) * 300.0;
                        lit_bounds[0] = lit_bounds[0].min(x);
                        lit_bounds[1] = lit_bounds[1].min(y);
                        lit_bounds[2] = lit_bounds[2].max(x);
                        lit_bounds[3] = lit_bounds[3].max(y);
                    }
                }
            }
            assert!(
                visited.into_iter().all(|lit| lit),
                "the cycle lights the complete grid"
            );
            for (low, high) in [
                (lit_bounds[0], lit_bounds[2]),
                (lit_bounds[1], lit_bounds[3]),
            ] {
                assert!(
                    ((low + high) / 2.0 - size / 2.0).abs() < 0.501,
                    "the animated grid stays centred, size={size}, {surface:?}"
                );
                assert!(low >= -0.001 && high <= size + 0.001);
            }
        }
    }

    #[test]
    fn translucent_badge_outline_threshold_depends_on_the_card() {
        for (card, samples) in [
            (
                SceneColor {
                    r: 10,
                    g: 13,
                    b: 20,
                },
                [
                    (0.3, false),
                    (0.34, false),
                    (0.35, true),
                    (0.43, true),
                    (0.45, false),
                    (0.8, false),
                ],
            ),
            (
                grey(255),
                [
                    (0.06, false),
                    (0.08, true),
                    (0.1, true),
                    (0.11, false),
                    (0.8, false),
                    (0.3, false),
                ],
            ),
        ] {
            for (opacity, outlined) in samples {
                let badge = TabBadge {
                    state: AttentionState::Working,
                    dimmed: false,
                    rect: SceneRect {
                        width: 16.0,
                        height: 16.0,
                        ..SceneRect::default()
                    },
                };
                let mut spinners = Spinners::new(true, DEFAULT_FOCUS);
                spinners.push_badge(
                    badge,
                    Backing::card(card, opacity, true),
                    &mut RectangleBatch::new(800, 600),
                );
                assert_eq!(
                    spinners.slots[0].outline.is_some(),
                    outlined,
                    "{card:?}, {opacity}"
                );
                if outlined {
                    assert_eq!(spinners.slots[0].color, DEFAULT_FOCUS);
                }
            }
        }
    }

    #[test]
    fn glyph_contours_preserve_gaps_alpha_clipping_and_spinner_rewrites() {
        let core = DEFAULT_FOCUS;
        let outline = grey(255);
        for size in [1.0, 6.0, 10.0, 12.0, 16.0, 20.0, 24.0, 32.0] {
            for state in [
                AttentionState::Working,
                AttentionState::Background,
                AttentionState::NeedsInput,
                AttentionState::Error,
                AttentionState::Finished,
                AttentionState::Idle,
                AttentionState::Unavailable,
            ] {
                let badge = TabBadge {
                    state,
                    dimmed: true,
                    rect: SceneRect {
                        left: 20.0,
                        top: 20.0,
                        width: size,
                        height: size,
                    },
                };
                let mut first = None;
                for (phase, frame) in
                    SPINNER_FRAMES
                        .iter()
                        .enumerate()
                        .take(if state == AttentionState::Working {
                            SPINNER_FRAMES.len()
                        } else {
                            1
                        })
                {
                    let mut batch = RectangleBatch::new(800, 600);
                    batch.clip = Some(badge.rect);
                    push_badge_glyph(&mut batch, badge, Some(phase), core, Some(outline), true);
                    let mut unclipped = RectangleBatch::new(800, 600);
                    push_badge_glyph(
                        &mut unclipped,
                        badge,
                        Some(phase),
                        core,
                        Some(outline),
                        true,
                    );
                    assert_eq!(
                        batch.bytes, unclipped.bytes,
                        "the contour must fit before clipping"
                    );
                    let rects = quad_chunks(&batch.bytes)
                        .iter()
                        .map(|quad| {
                            let value = |i| f32::from_ne_bytes(quad[i..i + 4].try_into().unwrap());
                            let x = |i| (value(i) + 1.0) * 400.0;
                            let y = |i| (1.0 - value(i)) * 300.0;
                            (
                                SceneRect {
                                    left: x(0),
                                    top: y(4),
                                    width: x(48) - x(0),
                                    height: y(28) - y(4),
                                },
                                vertex_color(&quad[..24]),
                                value(20),
                            )
                        })
                        .collect::<Vec<_>>();
                    assert!(!rects.is_empty());
                    if size >= 12.0 {
                        if matches!(state, AttentionState::Idle | AttentionState::Background)
                            && size < 20.0
                        {
                            assert!(
                                rects
                                    .iter()
                                    .any(|(_, color, a)| *color != outline && *a > 0.0)
                            );
                        } else {
                            assert!(
                                rects.iter().any(|(_, color, a)| *color == core && *a > 0.0),
                                "{state:?} size={size}"
                            );
                        }
                        assert!(
                            rects
                                .iter()
                                .any(|(_, color, a)| *color == outline && *a > 0.0)
                        );
                        // Only the 12 px cross may leave a faint soft pixel there.
                        let faint = state == AttentionState::Error && size == 12.0;
                        let limit = if faint { 0.45 * 0.25 } else { 0.0 };
                        assert!(
                            !rects
                                .iter()
                                .any(|(r, _, a)| *a > limit && r.contains(20.01, 20.01)),
                            "no filled backing at the badge corner, {state:?} size={size}"
                        );
                        if state == AttentionState::Unavailable {
                            assert!(
                                !rects.iter().any(|(r, _, a)| *a > 0.0
                                    && r.contains(20.0 + size / 2.0, 20.0 + size / 2.0)),
                                "the ring's centre stays hollow"
                            );
                        }
                    }
                    assert!(rects.iter().all(|(r, _, a)| r.left >= 19.999
                        && r.top >= 19.999
                        && r.right() <= 20.001 + size
                        && r.bottom() <= 20.001 + size
                        && (0.0..=0.45).contains(a)));
                    // Every fragment belongs to exactly one core/contour rectangle: stale joins cannot brighten.
                    for y in 0..(size * 4.0) as u32 {
                        for x in 0..(size * 4.0) as u32 {
                            let (x, y) =
                                (20.0 + (x as f32 + 0.5) / 4.0, 20.0 + (y as f32 + 0.5) / 4.0);
                            assert!(
                                rects
                                    .iter()
                                    .filter(|(r, _, a)| *a > 0.0 && r.contains(x, y))
                                    .count()
                                    <= 1
                            );
                        }
                    }
                    if state == AttentionState::Working {
                        let geometry = vertex_chunks(&batch.bytes)
                            .iter()
                            .map(|v| v[..20].to_vec())
                            .collect::<Vec<_>>();
                        if let Some(first) = &first {
                            assert_eq!(&geometry, first);
                        } else {
                            first = Some(geometry);
                        }
                        // The six dot cores and contours always leave a strictly positive gap.
                        let dots = rects.as_chunks::<5>().0;
                        assert_eq!(dots.len(), 6);
                        if size >= 12.0 {
                            assert!(
                                (dots[0][0].0.height - 1.0).abs() < 0.001,
                                "contours stay one physical pixel"
                            );
                        }
                        assert!(dots[0][0].0.bottom() < dots[1][0].0.top);
                        assert!(dots[0][0].0.right() < dots[3][0].0.left);
                        assert_eq!(
                            dots.iter()
                                .enumerate()
                                .filter(|(_, dot)| dot[4].2 > 0.0)
                                .fold(0, |bits, (i, _)| bits | 1 << i),
                            *frame
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn overflow_badges_adapt_only_to_pills_beneath_them() {
        let pill = SceneRect {
            left: 10.0,
            top: 10.0,
            width: 100.0,
            height: 24.0,
        };
        let badge = TabBadge {
            state: AttentionState::Error,
            dimmed: false,
            rect: SceneRect {
                left: 40.0,
                top: 8.0,
                width: 12.0,
                height: 12.0,
            },
        };
        let far = SceneRect {
            left: 200.0,
            ..pill
        };
        let check = |badge, pills, color| {
            let mut actual = RectangleBatch::new(800, 600);
            Spinners::new(false, DEFAULT_FOCUS).push_edge_badge(badge, pills, &mut actual);
            let mut expected = RectangleBatch::new(800, 600);
            push_badge_glyph(&mut expected, badge, None, color, None, false);
            assert_eq!(
                actual.bytes, expected.bytes,
                "only intersecting pill fills may adapt the glyph"
            );
        };
        for fill in [
            palette::DARK.tab_idle,
            palette::DARK.tab_hover,
            palette::DARK.tab_selected,
        ] {
            check(
                badge,
                [(pill, fill), (far, palette::DARK.tab_selected)],
                blend_to_contrast(palette::DARK.attention_error, fill, 3.0),
            );
        }
        check(
            badge,
            [(far, palette::DARK.tab_selected); 2],
            palette::DARK.attention_error,
        );
        // A rounded pill's empty corner is bar, even where its bounding box intersects.
        check(
            TabBadge {
                rect: SceneRect {
                    left: 4.0,
                    top: 4.0,
                    ..badge.rect
                },
                ..badge
            },
            [
                (
                    SceneRect {
                        height: 48.0,
                        ..pill
                    },
                    palette::DARK.tab_selected,
                ),
                (far, palette::DARK.tab_selected),
            ],
            palette::DARK.attention_error,
        );
    }

    #[test]
    fn bar_badges_contrast_with_both_the_pill_and_the_bar() {
        for focus in focus_colors() {
            for fill in [
                palette::DARK.tab_idle,
                palette::DARK.tab_hover,
                palette::DARK.tab_selected,
            ] {
                for state in [
                    AttentionState::NeedsInput,
                    AttentionState::Error,
                    AttentionState::Finished,
                    AttentionState::Working,
                    AttentionState::Background,
                ] {
                    let badge = TabBadge {
                        state,
                        dimmed: false,
                        rect: SceneRect {
                            width: 12.0,
                            height: 12.0,
                            ..SceneRect::default()
                        },
                    };
                    let mut rectangles = RectangleBatch::new(800, 600);
                    Spinners::new(true, focus).push_badge(
                        badge,
                        Backing::BarPill(fill),
                        &mut rectangles,
                    );
                    for vertex in vertex_chunks(&rectangles.bytes) {
                        let color = vertex_color(vertex);
                        for surface in [fill, palette::DARK.bar_background] {
                            assert!(
                                contrast_ratio(color, surface) >= 3.0,
                                "{state:?}, focus={focus:?}, {color:?} on {surface:?}"
                            );
                        }
                        if fill == palette::DARK.tab_selected {
                            for surface in [palette::DARK.tab_idle, palette::DARK.tab_hover] {
                                assert!(contrast_ratio(color, surface) >= 3.0);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn focus_color_adaptation_reaches_three_to_one_without_unnecessary_blending() {
        // Any focus color, black and white included, reads at 3:1 on any surface: one that
        // already does is kept, any other blends no further than it needs, which the search over
        // increasing blends guarantees.
        let steps = (0..=255).step_by(17).map(|value| value as u8);
        for r in steps.clone() {
            for g in steps.clone() {
                for b in steps.clone() {
                    let focus = SceneColor { r, g, b };
                    for surface in [
                        palette::DARK.bar_background,
                        palette::DARK.chrome_highlight,
                        palette::DARK.dialog_background,
                        grey(25),
                        grey(119),
                        grey(255),
                    ] {
                        let color = blend_to_contrast(focus, surface, 3.0);
                        let ratio = contrast_ratio(color, surface);
                        assert!(ratio >= 3.0, "{focus:?} on {surface:?}");
                        if contrast_ratio(focus, surface) >= 3.0 {
                            assert_eq!(color, focus);
                        } else {
                            assert!(ratio < 3.1, "{focus:?} on {surface:?} at {ratio}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn working_badges_turn_only_on_hardware_adapters_with_animation_on() {
        use rune::wgpu::DeviceType;
        for device in [
            DeviceType::Other,
            DeviceType::IntegratedGpu,
            DeviceType::DiscreteGpu,
            DeviceType::VirtualGpu,
            DeviceType::Cpu,
        ] {
            assert_eq!(spinners_turn(device, true), device != DeviceType::Cpu);
            // `--animate-working-badge false` keeps every adapter's badge still.
            assert!(!spinners_turn(device, false));
        }
    }

    #[test]
    fn product_mark_sources_are_premultiplied() {
        for id in [
            CLAUDE_SPARK_ID,
            CLAUDE_CODE_ID,
            CODEX_SYMBOL_ID,
            GEMINI_MARK_ID,
            OPENCODE_DARK_ID,
            OPENCODE_LIGHT_ID,
            ANTIGRAVITY_MARK_ID,
        ] {
            let sides: &[u16] = match id {
                CLAUDE_SPARK_ID | GEMINI_MARK_ID => &[16, 20, 24, 32, 104],
                CODEX_SYMBOL_ID => &[22, 33, 44, 104],
                _ => &[22, 33, 44, 256],
            };
            for &side in sides {
                let source = product_mark_raster(id, side, side).unwrap();
                assert_eq!(source.len(), usize::from(side).pow(2) * 4);
                for (index, pixel) in source.as_chunks::<4>().0.iter().enumerate() {
                    assert!(
                        pixel[..3].iter().all(|channel| *channel <= pixel[3]),
                        "mark {id}, {side}px source, pixel {index} must be premultiplied: {pixel:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn product_marks_keep_their_own_colours_and_alpha_at_row_scales() {
        for (id, size) in [
            CLAUDE_SPARK_ID,
            CLAUDE_CODE_ID,
            CODEX_SYMBOL_ID,
            GEMINI_MARK_ID,
            OPENCODE_DARK_ID,
            OPENCODE_LIGHT_ID,
            ANTIGRAVITY_MARK_ID,
        ]
        .into_iter()
        .flat_map(|id| [11, 16, 20, 22, 24, 32, 33, 44, 104, 253, 256].map(|size| (id, size)))
        {
            let image = rasterize_bar_icon(
                RasterizeCustomGlyphRequest {
                    id,
                    width: size,
                    height: size,
                    x_bin: SubpixelBin::Zero,
                    y_bin: SubpixelBin::Zero,
                    scale: f32::from(size) / 16.0,
                },
                None,
            )
            .expect("product mark must rasterize without an Eon icon");
            assert_eq!(image.content_type, ContentType::Color);
            assert_eq!(image.data.len(), usize::from(size) * usize::from(size) * 4);
            assert_eq!(image.data[3], 0, "the full canvas keeps its clear corner");
            if matches!(id, OPENCODE_DARK_ID | OPENCODE_LIGHT_ID) {
                let ink = if id == OPENCODE_DARK_ID { 238 } else { 31 };
                assert!(
                    image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] == 255 && p[..3] == [ink; 3])
                );
                assert!(
                    image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[0] == p[1] && p[1] == p[2])
                );
            } else {
                assert!(
                    image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| { pixel[3] > 200 && pixel[0].abs_diff(pixel[2]) > 30 }),
                    "the product's colour survives instead of a tinted silhouette"
                );
                if id == ANTIGRAVITY_MARK_ID {
                    assert!(
                        image.data.as_chunks::<4>().0.iter().any(|pixel| {
                            pixel[3] > 200 && pixel[0] > pixel[2].saturating_add(30)
                        }),
                        "Antigravity keeps its warm apex colours at {size}px"
                    );
                    assert!(
                        image.data.as_chunks::<4>().0.iter().any(|pixel| {
                            pixel[3] > 200 && pixel[2] > pixel[0].saturating_add(30)
                        }),
                        "Antigravity keeps its cool blue base colours at {size}px"
                    );
                } else if id == CLAUDE_SPARK_ID {
                    let side = usize::from(size);
                    let px = image.data.as_chunks::<4>().0;
                    for corner in [0, side - 1, (side - 1) * side, side * side - 1] {
                        assert_eq!(
                            px[corner][3], 0,
                            "Claude Spark corner {corner} clear at {size}px"
                        );
                    }
                    let opaque: Vec<_> = px.iter().filter(|p| p[3] == 255).collect();
                    assert!(
                        !opaque.is_empty() && opaque.iter().all(|p| p[..3] == [217, 119, 87]),
                        "Claude Spark keeps unaltered Clay #D97757 at {size}px"
                    );
                } else if id == GEMINI_MARK_ID {
                    let side = usize::from(size);
                    let px = image.data.as_chunks::<4>().0;
                    for corner in [0, side - 1, (side - 1) * side, side * side - 1] {
                        assert_eq!(px[corner][3], 0, "Gemini corner {corner} clear at {size}px");
                    }
                    let has = |f: fn(&[u8; 4]) -> bool| px.iter().any(|p| p[3] > 180 && f(p));
                    assert!(
                        has(|p| p[0] > 180 && p[1] < 120 && p[2] < 120),
                        "Gemini red at {size}px"
                    );
                    assert!(
                        has(|p| p[0] > 180 && p[1] > 140 && p[2] < 90),
                        "Gemini yellow at {size}px"
                    );
                    assert!(
                        has(|p| p[1] > 130 && p[0] < 100 && p[2] < 140),
                        "Gemini green at {size}px"
                    );
                    assert!(has(|p| p[2] > 180 && p[0] < 110), "Gemini blue at {size}px");
                }
            }
            let source = match (id, size) {
                (CLAUDE_SPARK_ID, 16) => Some(CLAUDE_SPARK_RGBA_16.as_slice()),
                (CLAUDE_SPARK_ID, 20) => Some(CLAUDE_SPARK_RGBA_20.as_slice()),
                (CLAUDE_SPARK_ID, 24) => Some(CLAUDE_SPARK_RGBA_24.as_slice()),
                (CLAUDE_SPARK_ID, 32) => Some(CLAUDE_SPARK_RGBA_32.as_slice()),
                (CLAUDE_SPARK_ID, 104) => Some(CLAUDE_SPARK_RGBA_104.as_slice()),
                (CLAUDE_CODE_ID, 22) => Some(CLAUDE_CODE_RGBA_22.as_slice()),
                (CLAUDE_CODE_ID, 33) => Some(CLAUDE_CODE_RGBA_33.as_slice()),
                (CLAUDE_CODE_ID, 44) => Some(CLAUDE_CODE_RGBA_44.as_slice()),
                (CODEX_SYMBOL_ID, 22) => Some(CODEX_SYMBOL_RGBA_22.as_slice()),
                (CODEX_SYMBOL_ID, 33) => Some(CODEX_SYMBOL_RGBA_33.as_slice()),
                (CODEX_SYMBOL_ID, 44) => Some(CODEX_SYMBOL_RGBA_44.as_slice()),
                (CODEX_SYMBOL_ID, 104) => Some(CODEX_SYMBOL_RGBA_104.as_slice()),
                (GEMINI_MARK_ID, 16) => Some(GEMINI_SYMBOL_RGBA_16.as_slice()),
                (GEMINI_MARK_ID, 20) => Some(GEMINI_SYMBOL_RGBA_20.as_slice()),
                (GEMINI_MARK_ID, 24) => Some(GEMINI_SYMBOL_RGBA_24.as_slice()),
                (GEMINI_MARK_ID, 32) => Some(GEMINI_SYMBOL_RGBA_32.as_slice()),
                (GEMINI_MARK_ID, 104) => Some(GEMINI_SYMBOL_RGBA_104.as_slice()),
                (OPENCODE_DARK_ID, 22) => Some(OPENCODE_DARK_RGBA_22.as_slice()),
                (OPENCODE_DARK_ID, 33) => Some(OPENCODE_DARK_RGBA_33.as_slice()),
                (OPENCODE_DARK_ID, 44) => Some(OPENCODE_DARK_RGBA_44.as_slice()),
                (OPENCODE_LIGHT_ID, 22) => Some(OPENCODE_LIGHT_RGBA_22.as_slice()),
                (OPENCODE_LIGHT_ID, 33) => Some(OPENCODE_LIGHT_RGBA_33.as_slice()),
                (OPENCODE_LIGHT_ID, 44) => Some(OPENCODE_LIGHT_RGBA_44.as_slice()),
                (ANTIGRAVITY_MARK_ID, 22) => Some(ANTIGRAVITY_RGBA_22.as_slice()),
                (ANTIGRAVITY_MARK_ID, 33) => Some(ANTIGRAVITY_RGBA_33.as_slice()),
                (ANTIGRAVITY_MARK_ID, 44) => Some(ANTIGRAVITY_RGBA_44.as_slice()),
                _ => None,
            };
            if let Some(source) = source {
                let side = usize::from(size);
                // Exact-size sources retain their prepared coverage directly without runtime resampling.
                assert!(
                    image
                        .data
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(source.as_chunks::<4>().0)
                        .all(|(drawn, original)| {
                            drawn[3] == original[3]
                                && (0..3).all(|c| {
                                    let premul = ((u16::from(drawn[c]) * u16::from(drawn[3]) + 127)
                                        / 255)
                                        as u8;
                                    premul.abs_diff(original[c]) <= 1
                                })
                        })
                );
                if id == CODEX_SYMBOL_ID {
                    let has_bright =
                        |xs: std::ops::RangeInclusive<usize>,
                         mut ys: std::ops::RangeInclusive<usize>| {
                            ys.any(|y| {
                                xs.clone().any(|x| {
                                    let p = &image.data[(y * side + x) * 4..][..4];
                                    p[3] > 200 && p[0] > 190 && p[1] > 200 && p[2] > 230
                                })
                            })
                        };
                    assert!(
                        has_bright(
                            (side * 25 / 100)..=(side * 50 / 100 - 1),
                            (side * 35 / 100)..=(side * 68 / 100)
                        ),
                        "Codex keeps its bright '>' prompt stroke at {size}px"
                    );
                    assert!(
                        has_bright(
                            (side * 50 / 100)..=(side * 75 / 100),
                            (side * 55 / 100)..=(side * 68 / 100)
                        ),
                        "Codex keeps its bright '_' prompt stroke at {size}px"
                    );
                } else if id == CLAUDE_CODE_ID {
                    let cell = side / 11;
                    let alpha = |x, y| image.data[(y * side + x) * 4 + 3];
                    assert_eq!(alpha(3 * cell, side / 3), 255, "column starts on the grid");
                    assert_eq!(alpha(2 * cell + 1, side / 3), 0, "Clawd eye stays clear");
                    assert!(
                        alpha(2 * cell, side / 3) < 64,
                        "only the SVG's overlapping cell fringe softens this edge"
                    );
                } else if id == ANTIGRAVITY_MARK_ID {
                    let alpha = |x, y| image.data[(y * side + x) * 4 + 3];
                    assert_eq!(alpha(side / 2, side / 3), 255, "arch apex stays solid");
                    assert_eq!(alpha(side / 2, side * 3 / 4), 0, "arch cavity stays clear");
                }
            }
        }
    }

    #[test]
    fn antigravity_mark_is_never_tinted_by_row_background() {
        let scale = 1.0;
        let size = PhysicalSize::new(1280, 800);
        let mut renderer = chrome_renderer((size.width, size.height), scale);
        renderer.background_opacity = 1.0;
        let metrics = renderer.metrics();
        let mut snapshot = popup_sidebar_snapshot();
        snapshot.tabs[0].popups[0].attention = None;
        let attention = snapshot.tabs[0].columns[0].panes[0]
            .attention
            .as_mut()
            .unwrap();
        attention.state = AttentionState::Working;
        let record = attention.record.as_mut().unwrap();
        record.app = "antigravity".into();
        snapshot.attention_queue = vec![eon_workspace_protocol::v53::QueueEntry {
            workspace: snapshot.workspace.clone(),
            tab: "t1".into(),
            target: "p1".into(),
            attention: attention.clone(),
        }];
        let scene = WorkspaceScene::from_snapshot(&snapshot, size, metrics, 0.0, 0.0, |_, text| {
            (text.into(), text.len() as f32 * metrics.width)
        });
        let inbox = DialogScene::attention_inbox(
            &snapshot,
            crate::scene::AttentionFilter::All,
            None,
            size,
            metrics,
            0.0,
            1,
        );
        let backgrounds = [
            palette::DARK.terminal_fallback,
            palette::DARK.dialog_background,
            SceneColor {
                r: 239,
                g: 241,
                b: 245,
            },
            grey(255),
            SceneColor {
                r: 48,
                g: 58,
                b: 72,
            },
        ];
        let states = [
            (false, false, false, false),
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
            (true, false, true, true),
            (false, true, true, true),
        ];
        let mut checked_raster = false;
        for (base_row, clip) in [
            (scene.sidebar_row("p1").unwrap(), scene.sidebar_list),
            (&inbox.attention_rows[0], inbox.content),
        ] {
            for background in backgrounds {
                for (hovered, focused, current, stale) in states {
                    let mut row = base_row.clone();
                    row.focused = focused;
                    row.current = current;
                    row.glyph.dimmed = stale;
                    renderer.text.clear();
                    renderer.push_attention_row(
                        &row,
                        clip,
                        hovered,
                        Backing::Surface(background),
                        &mut RectangleBatch::new(size.width, size.height),
                    );
                    let mark = renderer
                        .text
                        .iter()
                        .rfind(|text| text.custom_glyph.is_some())
                        .expect("Antigravity row emits its custom mark");
                    let glyph = mark.custom_glyph.as_ref().unwrap();
                    assert_eq!(
                        glyph.id, ANTIGRAVITY_MARK_ID,
                        "{background:?}, hovered={hovered}, focused={focused}, current={current}, stale={stale}"
                    );
                    assert_eq!(
                        mark.color,
                        Color::rgb(255, 255, 255),
                        "{background:?}, hovered={hovered}, focused={focused}, current={current}, stale={stale}"
                    );
                    if !checked_raster {
                        let raster = rasterize_bar_icon(
                            RasterizeCustomGlyphRequest {
                                id: glyph.id,
                                width: glyph.width as u16,
                                height: glyph.height as u16,
                                x_bin: SubpixelBin::Zero,
                                y_bin: SubpixelBin::Zero,
                                scale: scale as f32,
                            },
                            None,
                        )
                        .expect("Antigravity mark rasterizes as colour");
                        assert_eq!(raster.content_type, ContentType::Color);
                        checked_raster = true;
                    }
                }
            }
        }
        assert!(checked_raster);
    }

    #[test]
    fn row_marks_preserve_product_colours_across_stale_rows() {
        let mut snapshot = popup_sidebar_snapshot();
        for (app, mark, id, content, color) in [
            (
                "codex",
                AppMark::Codex,
                CODEX_SYMBOL_ID,
                ContentType::Color,
                Color::rgb(255, 255, 255),
            ),
            (
                "claude-code",
                AppMark::ClaudeCode,
                CLAUDE_CODE_ID,
                ContentType::Color,
                Color::rgb(255, 255, 255),
            ),
            (
                "opencode",
                AppMark::OpenCode,
                OPENCODE_DARK_ID,
                ContentType::Color,
                Color::rgb(255, 255, 255),
            ),
            (
                "antigravity",
                AppMark::Antigravity,
                ANTIGRAVITY_MARK_ID,
                ContentType::Color,
                Color::rgb(255, 255, 255),
            ),
        ] {
            for scale in [0.75, 1.0, 1.25, 1.5, 1.75, 2.0] {
                let metrics = CellMetrics::for_scale(scale);
                let size = PhysicalSize::new((1600.0 * scale) as u32, (900.0 * scale) as u32);
                for state in [
                    AttentionState::Working,
                    AttentionState::Finished,
                    AttentionState::NeedsInput,
                    AttentionState::Error,
                    AttentionState::Idle,
                    AttentionState::Background,
                    AttentionState::Unavailable,
                ] {
                    let mut fresh = None;
                    for stale in [false, true] {
                        let attention = snapshot.tabs[0].columns[0].panes[0]
                            .attention
                            .as_mut()
                            .unwrap();
                        attention.state = state;
                        let record = attention.record.as_mut().unwrap();
                        record.message = "A question on the third line".into();
                        record.app = app.into();
                        record.stale = stale;
                        snapshot.attention_queue = vec![eon_workspace_protocol::v53::QueueEntry {
                            workspace: snapshot.workspace.clone(),
                            tab: "t1".into(),
                            target: "p1".into(),
                            attention: attention.clone(),
                        }];
                        let scene = WorkspaceScene::from_snapshot(
                            &snapshot,
                            size,
                            metrics,
                            0.0,
                            0.0,
                            |_, text| (text.into(), text.len() as f32 * metrics.width),
                        );
                        let inbox = DialogScene::attention_inbox(
                            &snapshot,
                            crate::scene::AttentionFilter::All,
                            None,
                            size,
                            metrics,
                            0.0,
                            1,
                        );
                        for (row, clip) in [
                            (scene.sidebar_row("p1").unwrap(), scene.sidebar_list),
                            (&inbox.attention_rows[0], inbox.content),
                        ] {
                            assert_eq!(row.icon.unwrap().0, AppIcon::Mark(mark));
                            assert_eq!(row.glyph.dimmed, stale);
                            let symbol = row.icon.unwrap().1;
                            let status = row.glyph.rect;
                            assert_eq!(status.width, metrics.font_size.round());
                            assert_eq!(status.top.fract(), 0.0);
                            let centre = row.rect.top + row.rect.height / 2.0;
                            assert!((status.top + status.height / 2.0 - centre).abs() <= 0.5);
                            assert_eq!(symbol.top.fract(), 0.0);
                            let centre = row.rect.top + row.rect.height / 2.0;
                            assert!((symbol.top + symbol.height / 2.0 - centre).abs() <= 0.5);
                            assert!(row.text_right - row.text_left >= row.rect.width / 2.0);
                            assert_eq!(
                                symbol.width,
                                match scale {
                                    0.75 | 1.0 | 1.25 => 22.0,
                                    1.5 | 1.75 => 33.0,
                                    2.0 => 44.0,
                                    _ => unreachable!(),
                                }
                            );
                            let bg = Backing::Surface(palette::DARK.terminal_fallback);
                            let icon = attention_row_icon(row, clip, bg).next().unwrap();
                            let glyph = icon.custom_glyph.as_ref().unwrap();
                            assert_eq!(glyph.id, id);
                            assert_eq!(icon.color, color);
                            let pixels = rasterize_bar_icon(
                                RasterizeCustomGlyphRequest {
                                    id: glyph.id,
                                    width: glyph.width as u16,
                                    height: glyph.height as u16,
                                    x_bin: SubpixelBin::Zero,
                                    y_bin: SubpixelBin::Zero,
                                    scale: scale as f32,
                                },
                                None,
                            )
                            .unwrap();
                            assert_eq!(pixels.content_type, content);
                            if let Some(fresh) = &fresh {
                                assert_eq!(&pixels.data, fresh);
                            } else {
                                fresh = Some(pixels.data);
                            }
                        }
                    }
                }
            }
        }
    }

    fn assert_production_badge_alpha(
        batch: &RectangleBatch,
        badge: TabBadge,
        phase: Option<usize>,
        row: bool,
    ) {
        let mut expected = RectangleBatch::new(batch.width, batch.height);
        push_badge_glyph(&mut expected, badge, phase, DEFAULT_FOCUS, None, row);
        let mut peaks = [0.0_f32; 3];
        for quad in quad_chunks(&expected.bytes) {
            let actual = quad_chunks(&batch.bytes)
                .iter()
                .find(|actual| {
                    vertex_chunks(*actual).iter().zip(vertex_chunks(quad)).all(
                        |(actual, expected)| {
                            actual[..8] == expected[..8] && actual[20..24] == expected[20..24]
                        },
                    )
                })
                .expect("production caller emits the badge geometry and phase alpha");
            if badge.state == AttentionState::Background {
                let x = (f32::from_ne_bytes(actual[..4].try_into().unwrap()) + 1.0)
                    * batch.width as f32
                    / 2.0;
                let dot =
                    (((x - badge.rect.left) / badge.rect.width * 3.0).floor() as usize).min(2);
                let alpha = f32::from_ne_bytes(actual[20..24].try_into().unwrap());
                peaks[dot] = peaks[dot].max(alpha);
            }
        }
        if badge.state == AttentionState::Background {
            if phase.is_none() {
                assert_eq!(peaks, [1.0; 3], "static Background cores are all fully lit");
            } else {
                assert_eq!(peaks[0], 1.0);
                assert!(
                    peaks[1] < 1.0 && peaks[2] < 1.0,
                    "enabled Background has staggered pulse alpha"
                );
            }
        }
    }

    #[test]
    fn production_tab_and_overflow_callers_keep_background_soft_and_animated() {
        for scale in [1.0, 1.5, 2.0] {
            let size = PhysicalSize::new((800.0 * scale) as u32, (600.0 * scale) as u32);
            let mut renderer = chrome_renderer((size.width, size.height), scale);
            let metrics = renderer.metrics();
            let mut snapshot = popup_sidebar_snapshot();
            snapshot.sidebar = eon_workspace_protocol::v53::Sidebar::Closed;
            let mut tab = snapshot.tabs.remove(0);
            tab.popups.clear();
            tab.attention_rollup = Some(AttentionState::Background);
            tab.columns[0].panes[0].attention.as_mut().unwrap().state = AttentionState::Background;
            for index in 1..=8 {
                let mut tab = tab.clone();
                tab.id = format!("t{index}");
                tab.directory = format!("/tmp/a-long-agent-directory-{index}").into_bytes();
                snapshot.tabs.push(tab);
            }
            let scene =
                WorkspaceScene::from_snapshot(&snapshot, size, metrics, 0.0, 0.0, |_, text| {
                    (text.into(), text.len() as f32 * metrics.width)
                });
            let tabs: Vec<_> = scene
                .tabs
                .iter()
                .filter_map(|tab| tab.badge)
                .filter(|badge| badge_inside(*badge, Some(scene.tab_viewport)))
                .collect();
            assert!(!tabs.is_empty());
            assert!(!scene.edge_badges.is_empty());
            for (adapter, animate, turning) in [
                (wgpu::DeviceType::IntegratedGpu, true, true),
                (wgpu::DeviceType::IntegratedGpu, false, false),
                (wgpu::DeviceType::Cpu, true, false),
            ] {
                assert_eq!(spinners_turn(adapter, animate), turning);
                renderer.spinners = Spinners::new(spinners_turn(adapter, animate), DEFAULT_FOCUS);
                let mut batch = RectangleBatch::new(size.width, size.height);
                let titles = renderer.workspace_title_tabs(&scene);
                let panes = renderer.workspace_pane_tabs(&scene);
                renderer.build_workspace(
                    &scene,
                    WorkspaceFocus::Terminal,
                    &mut batch,
                    &[],
                    &titles,
                    &panes,
                );
                assert_eq!(
                    renderer.spinners.slots.len(),
                    if turning {
                        tabs.len() + scene.edge_badges.len()
                    } else {
                        0
                    }
                );
                assert_eq!(renderer.spinning(), turning);
                for badge in tabs.iter().chain(&scene.edge_badges) {
                    assert_production_badge_alpha(&batch, *badge, turning.then_some(0), false);
                    let Some(slot) = renderer
                        .spinners
                        .slots
                        .iter()
                        .find(|slot| slot.badge.rect == badge.rect)
                    else {
                        assert!(!turning);
                        continue;
                    };
                    assert_eq!(slot.badge.state, AttentionState::Background);
                    let bytes = &batch.bytes[slot.offset..slot.offset + slot.length];
                    assert!(
                        vertex_chunks(bytes).iter().any(|v| {
                            let alpha = f32::from_ne_bytes(v[20..24].try_into().unwrap());
                            alpha > 0.0 && alpha < tokens::BACKGROUND_PULSE_MIN_ALPHA
                        }),
                        "production tab/overflow has soft round edges"
                    );
                    for phase in 0..tokens::BACKGROUND_PULSE_FRAMES {
                        let mut turned = RectangleBatch::new(size.width, size.height);
                        push_badge_glyph(
                            &mut turned,
                            slot.badge,
                            Some(phase),
                            slot.color,
                            slot.outline,
                            slot.row,
                        );
                        assert_eq!(turned.bytes.len(), slot.length);
                    }
                }
            }
        }
    }

    #[test]
    fn sidebar_and_inbox_render_full_row_symbols_and_keep_text_positions() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let size = PhysicalSize::new((1600.0 * scale) as u32, (900.0 * scale) as u32);
            let mut renderer = chrome_renderer((size.width, size.height), scale);
            renderer.background_opacity = 1.0;
            let metrics = renderer.metrics();
            for (app, id) in [
                ("codex", CODEX_SYMBOL_ID),
                ("claude-code", CLAUDE_CODE_ID),
                ("opencode", OPENCODE_DARK_ID),
                ("antigravity", ANTIGRAVITY_MARK_ID),
            ] {
                for (state, message) in [
                    (AttentionState::Working, ""),
                    (AttentionState::Background, ""),
                    (AttentionState::Idle, ""),
                    (AttentionState::Unavailable, ""),
                    (AttentionState::NeedsInput, "Allow this action?"),
                ] {
                    let mut snapshot = popup_sidebar_snapshot();
                    snapshot.tabs[0].popups[0].attention = None;
                    let attention = snapshot.tabs[0].columns[0].panes[0]
                        .attention
                        .as_mut()
                        .unwrap();
                    attention.state = state;
                    let record = attention.record.as_mut().unwrap();
                    record.app = app.into();
                    record.message = message.into();
                    snapshot.attention_queue = vec![eon_workspace_protocol::v53::QueueEntry {
                        workspace: snapshot.workspace.clone(),
                        tab: "t1".into(),
                        target: "p1".into(),
                        attention: attention.clone(),
                    }];
                    let scene = WorkspaceScene::from_snapshot(
                        &snapshot,
                        size,
                        metrics,
                        0.0,
                        0.0,
                        |_, text| (text.into(), text.len() as f32 * metrics.width),
                    );
                    let inbox = DialogScene::attention_inbox(
                        &snapshot,
                        crate::scene::AttentionFilter::All,
                        None,
                        size,
                        metrics,
                        0.0,
                        1,
                    );
                    for (adapter, animate, turning) in [
                        (wgpu::DeviceType::IntegratedGpu, true, true),
                        (wgpu::DeviceType::IntegratedGpu, false, false),
                        (wgpu::DeviceType::Cpu, true, false),
                    ] {
                        assert_eq!(spinners_turn(adapter, animate), turning);
                        for inbox_view in [false, true] {
                            let row = if inbox_view {
                                &inbox.attention_rows[0]
                            } else {
                                scene.sidebar_row("p1").unwrap()
                            };
                            if app == "opencode"
                                && state == AttentionState::Idle
                                && adapter == wgpu::DeviceType::Cpu
                            {
                                let white = grey(255);
                                for (background, hovered, focused, expected) in [
                                    (
                                        palette::DARK.terminal_fallback,
                                        false,
                                        false,
                                        OPENCODE_DARK_ID,
                                    ),
                                    (white, false, false, OPENCODE_LIGHT_ID),
                                    (white, true, false, OPENCODE_DARK_ID),
                                    (white, false, true, OPENCODE_DARK_ID),
                                ] {
                                    for stale in [false, true] {
                                        let mut row = row.clone();
                                        row.focused = focused;
                                        row.glyph.dimmed = stale;
                                        renderer.text.clear();
                                        renderer.push_attention_row(
                                            &row,
                                            row.rect,
                                            hovered,
                                            Backing::Surface(background),
                                            &mut RectangleBatch::new(size.width, size.height),
                                        );
                                        let mark = renderer
                                            .text
                                            .iter()
                                            .find_map(|text| text.custom_glyph.as_ref())
                                            .unwrap();
                                        assert_eq!(
                                            mark.id, expected,
                                            "{background:?}, hovered={hovered}, focused={focused}, stale={stale}"
                                        );
                                    }
                                }
                            }
                            renderer.text.clear();
                            renderer.spinners =
                                Spinners::new(spinners_turn(adapter, animate), DEFAULT_FOCUS);
                            let mut batch = RectangleBatch::new(size.width, size.height);
                            if inbox_view {
                                renderer.build_dialog(&inbox, &mut batch);
                            } else {
                                let titles = renderer.workspace_title_tabs(&scene);
                                let panes = renderer.workspace_pane_tabs(&scene);
                                renderer.build_workspace(
                                    &scene,
                                    WorkspaceFocus::Terminal,
                                    &mut batch,
                                    &[],
                                    &titles,
                                    &panes,
                                );
                            }
                            let marks: Vec<_> = renderer
                                .text
                                .iter()
                                .filter(|text| {
                                    text.custom_glyph.as_ref().is_some_and(|glyph| {
                                        matches!(
                                            glyph.id,
                                            CODEX_SYMBOL_ID
                                                | CLAUDE_CODE_ID
                                                | OPENCODE_DARK_ID
                                                | OPENCODE_LIGHT_ID
                                                | ANTIGRAVITY_MARK_ID
                                        )
                                    })
                                })
                                .collect();
                            let [mark] = marks.as_slice() else {
                                panic!("one row app mark expected")
                            };
                            let symbol = row.icon.unwrap().1;
                            let glyph = mark.custom_glyph.as_ref().unwrap();
                            assert_eq!(glyph.id, id);
                            assert_eq!((mark.left, mark.top), (symbol.left, symbol.top));
                            assert_eq!((glyph.width, glyph.height), (symbol.width, symbol.height));
                            assert_production_badge_alpha(
                                &batch,
                                row.glyph,
                                turning.then_some(0),
                                true,
                            );
                            let animated = turning
                                && matches!(
                                    state,
                                    AttentionState::Working | AttentionState::Background
                                );
                            assert_eq!(
                                renderer
                                    .spinners
                                    .slots
                                    .iter()
                                    .filter(|slot| slot.badge.rect == row.glyph.rect)
                                    .count(),
                                usize::from(animated)
                            );
                            if !turning {
                                assert!(!renderer.spinning());
                            }
                            let lines: Vec<_> = renderer
                                .text
                                .iter()
                                .filter(|text| {
                                    text.custom_glyph.is_none()
                                        && text.left == row.text_left
                                        && text.top >= row.rect.top
                                        && text.top < row.rect.bottom()
                                })
                                .collect();
                            assert_eq!(lines.len(), if message.is_empty() { 2 } else { 3 });
                            for (index, text) in lines.iter().enumerate() {
                                assert_eq!(
                                    text.top,
                                    row.rect.top
                                        + tokens::attention_row_gap(metrics) / 2.0
                                        + metrics.height * index as f32
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn quota_chip_draw_inputs_keep_provider_glyphs_and_tints() {
        let mut renderer = chrome_renderer((320, 180), 1.0);
        let rect = SceneRect {
            left: 10.0,
            top: 20.0,
            width: 16.0,
            height: 16.0,
        };
        for (provider, id, color, content_type) in [
            (
                QuotaProvider::Claude,
                CLAUDE_SPARK_ID,
                grey(255),
                ContentType::Color,
            ),
            (
                QuotaProvider::Codex,
                OPENAI_BLOSSOM_ID,
                palette::DARK.quota_icon_codex,
                ContentType::Mask,
            ),
            (
                QuotaProvider::Google,
                GEMINI_MARK_ID,
                grey(255),
                ContentType::Color,
            ),
        ] {
            renderer.text.clear();
            renderer.push_quota_icon(provider, rect);
            let [icon] = renderer.text.as_slice() else {
                panic!("one quota mark expected")
            };
            let glyph = icon.custom_glyph.as_ref().unwrap();
            assert_eq!(glyph.id, id, "{provider:?} quota keeps its provider mark");
            assert_eq!(icon.color, Color::rgb(color.r, color.g, color.b));
            let pixels = rasterize_bar_icon(icon_req(glyph.id, 16), None).unwrap();
            assert_eq!(pixels.content_type, content_type);
        }
        assert!(
            contrast_ratio(
                SceneColor {
                    r: 217,
                    g: 119,
                    b: 87,
                },
                palette::DARK.tab_idle
            ) >= 3.0,
            "Claude Spark in Clay clears 3:1 contrast on dark bar pills"
        );
        assert_eq!(
            mark_halo_color(GEMINI_MARK_ID, Backing::BarPill(palette::DARK.tab_idle)),
            None,
            "Gemini symbol clears 3:1 contrast on dark bar pills without a halo"
        );
    }

    fn icon_req(id: u16, size: u16) -> RasterizeCustomGlyphRequest {
        RasterizeCustomGlyphRequest {
            id,
            width: size,
            height: size,
            x_bin: SubpixelBin::Zero,
            y_bin: SubpixelBin::Zero,
            scale: f32::from(size) / 16.0,
        }
    }

    #[test]
    fn quota_icons_preserve_transparency_and_shape_across_scales() {
        for (id, original) in [
            (OPENAI_BLOSSOM_ID, OPENAI_BLOSSOM_ALPHA),
            (GENERIC_AGENT_ID, GENERIC_AGENT_ALPHA),
        ] {
            for size in [11, 16, 20, 22, 32, 33, 44, 104] {
                let image = rasterize_bar_icon(icon_req(id, size), None).unwrap();
                assert_eq!(image.content_type, ContentType::Mask);
                assert_eq!(image.data.len(), usize::from(size * size));
                assert_eq!(image.data[0], 0, "transparent corner remains clear");
                assert!(
                    image.data.iter().any(|alpha| *alpha > 200),
                    "the mark remains visible"
                );
                if usize::from(size) == ALPHA_MASK_SIZE {
                    assert_eq!(image.data.as_slice(), original);
                }
                if id == GENERIC_AGENT_ID {
                    let out =
                        rasterize_bar_icon(icon_req(GENERIC_AGENT_OUTLINE_ID, size), None).unwrap();
                    let lit = |d: &[u8]| d.iter().filter(|a| **a > 0).count();
                    let zip = || out.data.iter().zip(&image.data);
                    assert_eq!((out.content_type, out.data[0]), (ContentType::Mask, 0));
                    assert!(image.data.contains(&255) && lit(&out.data) > lit(&image.data));
                    assert!(zip().all(|(o, b)| o >= b) && zip().any(|(&o, &b)| o == 255 && b == 0));
                }
            }
        }
        assert!(rasterize_bar_icon(icon_req(u16::MAX, 16), Some(&[255; 256])).is_none());
    }

    fn rgb(c: Color) -> SceneColor {
        let [r, g, b] = [c.r(), c.g(), c.b()];
        SceneColor { r, g, b }
    }

    fn blend(res: Backing, desk: SceneColor, layers: &[(SceneColor, u8)]) -> SceneColor {
        let (bg, mut a, srgb) = match res {
            Backing::Translucent(c, o, s) => (c, f64::from(o), s),
            Backing::BarPill(c) | Backing::Surface(c) => (c, 1.0, true),
        };
        let lin = palette::linear_channel;
        let dec = |v| if srgb { lin(v) } else { f64::from(v) / 255.0 };
        let mut px = [bg.r, bg.g, bg.b].map(|v| dec(v) * a);
        for &(c, u) in layers {
            let sa = f64::from(u) / 255.0;
            for (p, v) in px.iter_mut().zip([c.r, c.g, c.b]) {
                *p = dec(v) * sa + *p * (1.0 - sa);
            }
            a = sa + a * (1.0 - sa);
        }
        let [r, g, b] = [0, 1, 2].map(|i| {
            let v = px[i].clamp(0.0, 1.0);
            let pm = if srgb { palette::encoded_channel(v) } else { v };
            let d = f64::from([desk.r, desk.g, desk.b][i]);
            (pm * 255.0 + d * (1.0 - a)).round().clamp(0.0, 255.0) as u8
        });
        SceneColor { r, g, b }
    }

    #[test]
    fn monogram_and_generic_icons_adapt_contrast_and_stale_palette_across_backgrounds() {
        let cr = contrast_ratio;
        let pal = &palette::DARK;
        let (dark, dialog) = (pal.terminal_fallback, pal.dialog_background);
        let [r, g, b] = [239, 241, 245];
        let light = SceneColor { r, g, b };
        let [low, g74, cut, mid_g, g180, white] = [25, 74, 118, 119, 180, 255].map(grey);
        let card = |c, o| Backing::card(c, o, true);
        let desktops = [0, 50, 100, 116, 117, 119, 154, 255].map(grey);
        let is_k = |t: &PlacedText| t.buffer.lines.first().map(|l| l.text()) == Some("K");
        let mut r = chrome_renderer((1280, 800), 1.0);
        let (m, sz) = (r.metrics(), PhysicalSize::new(1280, 800));
        let fit = |_: crate::scene::HeaderText<'_>, t: &str| (t.into(), t.len() as f32 * m.width);
        let scene = WorkspaceScene::from_snapshot(&popup_sidebar_snapshot(), sz, m, 0.0, 0.0, fit);
        let (base, list) = (scene.sidebar_row("p1").unwrap(), scene.sidebar_list);
        let slot = base.icon.unwrap().1;
        assert_eq!((slot.width, slot.height), (22.0, 22.0));
        let rs = [11, 22].map(|s| {
            [GENERIC_AGENT_ID, GENERIC_AGENT_OUTLINE_ID]
                .map(|id| rasterize_bar_icon(icon_req(id, s), None).unwrap().data)
        });
        let paint = |r: &mut Renderer, row: &crate::SidebarRow, clip, hov, surface: Backing| {
            r.text.clear();
            let mut b = RectangleBatch::new(1280, 800);
            b.clip = Some(clip);
            r.push_attention_row(row, clip, hov, surface, &mut b);
            b.bytes
        };
        let plain = |s| (s, false, false);
        let mut cases = vec![
            plain(Backing::card(dark, 0.8, false)),
            plain(Backing::card(light, 0.8, false)),
            plain(card(low, 0.1)),
            (card(light, 0.8), true, false),
            (card(light, 0.8), false, true),
        ];
        for bg in [dark, dialog, g74, cut, mid_g, g180, light, white] {
            cases.extend([Backing::Surface(bg), card(bg, 0.8), card(bg, 0.0)].map(plain));
        }
        for (s, hov, foc) in cases {
            let (mut row, mut res) = (base.clone(), s);
            (row.focused, row.icon) = (foc, None);
            if foc || hov {
                res = Backing::Surface(vertex_color(&paint(&mut r, &row, list, hov, s)[..24]));
            }
            let peak = |desk, out: Option<SceneColor>, ink, [mask, halo]: &[Vec<u8>; 2]| {
                let bg = blend(res, desk, &[]);
                let px = |(&m, &h)| match out {
                    Some(o) if m > 0 || h > 0 => cr(blend(res, desk, &[(o, h), (ink, m)]), bg),
                    None if m > 0 => cr(blend(res, desk, &[(ink, m)]), bg),
                    _ => 0.0,
                };
                mask.iter().zip(halo).map(px).fold(0.0_f64, f64::max)
            };
            let (pair, nom) = (res.surfaces(), res.nominal());
            assert_eq!([grey(0), white].map(|d| blend(res, d, &[])), pair);
            let tiled = cr(grey(0), pair[0]) >= 1.5 || cr(white, pair[1]) >= 1.5;
            let mut eval = |cur, stale| {
                (row.current, row.glyph.dimmed, row.icon) = (cur, stale, None);
                let base_b = paint(&mut r, &row, list, hov, s);
                let empty = |t: &PlacedText| t.custom_glyph.is_none() && t.left == row.text_left;
                assert!(r.text.iter().all(empty));
                row.icon = Some((AppIcon::Monogram('K'), slot));
                let mono_b = paint(&mut r, &row, list, hov, s);
                let tile = vertex_color(&mono_b[base_b.len()..base_b.len() + 24]);
                let mono = r.text.iter().find(|t| is_k(t)).unwrap();
                let (l, t, ri, b) =
                    buffer_ink(&mut r.fonts.font_system, &mut r.swash_cache, &mono.buffer).unwrap();
                let dx = mono.left + (l + ri) as f32 / 2.0 - (slot.left + slot.width / 2.0);
                let dy = mono.top + (t + b) as f32 / 2.0 - (slot.top + slot.height / 2.0);
                let ch = rgb(mono.color);
                assert!(dx.abs() <= 0.5 && dy.abs() <= 0.5 && (mono.right as f32) < row.text_left);
                assert!(cr(ch, tile) >= 4.5 && cr(tile, nom) >= 1.5);
                let ok_t = |d| cr(tile, blend(res, d, &[])) >= 1.5;
                assert!(!tiled || desktops.into_iter().all(ok_t));
                row.icon = Some((AppIcon::Generic, slot));
                let _ = paint(&mut r, &row, list, hov, s);
                let gs: Vec<_> = r.text.iter().filter(|t| t.custom_glyph.is_some()).collect();
                let ids: Vec<_> = gs.iter().map(|g| g.custom_glyph.unwrap().id).collect();
                assert!(gs.iter().all(|g| (g.left, g.top) == (slot.left, slot.top)));
                let (ink, out) = if ids == [GENERIC_AGENT_OUTLINE_ID, GENERIC_AGENT_ID] {
                    let (o, i) = (rgb(gs[0].color), rgb(gs[1].color));
                    assert!(o == contrast_extreme(i) && cr(i, o) >= 4.5 && cr(i, nom) >= 4.5);
                    (i, Some(o))
                } else {
                    assert_eq!(ids, [GENERIC_AGENT_ID]);
                    (rgb(gs[0].color), None)
                };
                let ok = |d| rs.iter().all(|g| peak(d, out, ink, g) >= 4.5);
                assert!(desktops.into_iter().all(ok));
                ((tile, ch), (ink, out))
            };
            let ((ft, fl), (fg, fo)) = eval(false, false);
            let ((st, sl), (sg, so)) = eval(false, true);
            assert_eq!((eval(true, true), fo), (eval(true, false), so));
            let need = pair == [grey(0), white]
                || [card(cut, 0.8), card(mid_g, 0.8), card(low, 0.1)].contains(&s);
            assert_eq!(fo.is_some(), need);
            assert!(!tiled || pair.into_iter().all(|s| cr(st, s) <= cr(ft, s)));
            assert!(cr(sl, st) < cr(fl, ft));
            assert!(cr(sg, nom) <= cr(fg, nom) && fo.is_none_or(|o| cr(sg, o) <= cr(fg, o)));
            let le = |d| rs.iter().all(|g| peak(d, so, sg, g) <= peak(d, fo, fg, g));
            assert!(desktops.into_iter().all(le));
        }
        let (mut row, mut clipped) = (base.clone(), list);
        clipped.top = slot.top + slot.height / 2.0;
        clipped.height = list.bottom() - clipped.top;
        let w = super::super::text_clip_bounds(slot.intersection(clipped).unwrap());
        let want = [w.left, w.top, w.right, w.bottom];
        for (icon, surface) in [
            (AppIcon::Monogram('K'), Backing::Surface(dark)),
            (AppIcon::Generic, Backing::Surface(dark)),
            (AppIcon::Generic, card(mid_g, 0.8)),
        ] {
            row.icon = Some((icon, slot));
            let _ = paint(&mut r, &row, clipped, false, surface);
            let hit = |t: &&PlacedText| t.custom_glyph.is_some() || is_k(t);
            let eq = |p: &PlacedText| [p.bound_left, p.bound_top, p.right, p.bottom] == want;
            let drawn: Vec<_> = r.text.iter().filter(hit).collect();
            assert!(!drawn.is_empty() && drawn.into_iter().all(eq));
        }
    }

    #[test]
    fn eon_icon_loads_only_bounded_square_rgba_images() {
        let root = std::env::temp_dir().join(format!("venus-eon-icon-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let image = |name: &str, length: usize| {
            let path = root.join(name);
            std::fs::write(&path, vec![7; length]).unwrap();
            path
        };
        for side in [16, 256, 512] {
            let icon = read_eon_icon(&image("square", side * side * 4)).unwrap();
            assert_eq!(icon.len(), side * side * 4);
            assert!(icon.iter().all(|byte| *byte == 7));
        }
        for path in [
            image("small", 15 * 15 * 4),
            image("large", 513 * 513 * 4),
            image("oblong", 256 * 255 * 4),
            image("ragged", 256 * 256 * 4 - 1),
            image("empty", 0),
            root.join("missing"),
            root.clone(),
        ] {
            let error = read_eon_icon(&path).unwrap_err();
            assert!(error.contains(path.to_str().unwrap()), "{error}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn eon_icon_rasterizes_in_its_own_colours_at_the_requested_pixels() {
        // A 16-pixel image, clear but for its lower right quarter: solid orange, and orange at a
        // fifth of full coverage in its last row, both premultiplied.
        let image = (0..256)
            .flat_map(|index| match (index / 16, index % 16) {
                (15, 8..) => [40, 20, 10, 51],
                (8.., 8..) => [200, 100, 50, 255],
                _ => [0; 4],
            })
            .collect::<Vec<u8>>();
        let request = |width, height| RasterizeCustomGlyphRequest {
            id: EON_ICON_ID,
            width,
            height,
            x_bin: SubpixelBin::Zero,
            y_bin: SubpixelBin::Zero,
            scale: 1.0,
        };
        for side in [1, 8, 11, 16, 22, 40] {
            let glyph = rasterize_bar_icon(request(side, side), Some(&image)).unwrap();
            assert_eq!(glyph.content_type, ContentType::Color);
            assert_eq!(glyph.data.len(), usize::from(side) * usize::from(side) * 4);
            // Glyphon blends straight alpha, so every coloured pixel keeps the colour whatever
            // its coverage.
            for pixel in glyph.data.chunks(4).filter(|pixel| pixel[3] > 0) {
                assert!(pixel[0].abs_diff(200) <= 2, "{pixel:?}");
                assert!(pixel[1].abs_diff(100) <= 2, "{pixel:?}");
                assert!(pixel[2].abs_diff(50) <= 2, "{pixel:?}");
            }
            if side >= 8 {
                assert_eq!(glyph.data[..4], [0; 4], "the clear corner stays clear");
            }
            if (8..=16).contains(&side) {
                let row = usize::from(side) * 4;
                let above_last = glyph.data.len() - row - 4;
                assert_eq!(glyph.data[above_last..above_last + 4], [200, 100, 50, 255]);
            }
            if side == 16 {
                assert_eq!(glyph.data[glyph.data.len() - 4..], [200, 100, 50, 51]);
            }
        }
        assert!(rasterize_bar_icon(request(11, 11), None).is_none());
        // The provider marks keep their ids beside the Eon icon.
        for (id, content_type) in [
            (OPENAI_BLOSSOM_ID, ContentType::Mask),
            (CLAUDE_SPARK_ID, ContentType::Color),
        ] {
            let quota = |eon_icon| {
                let glyph = rasterize_bar_icon(
                    RasterizeCustomGlyphRequest {
                        id,
                        ..request(16, 16)
                    },
                    eon_icon,
                )
                .unwrap();
                assert_eq!(glyph.content_type, content_type);
                glyph.data
            };
            assert_eq!(quota(Some(&image)), quota(None));
        }
    }

    #[test]
    fn version_stage_measurement_includes_greek_fallback() {
        for family in [None, Some(NERD_FONT_FAMILY)] {
            let mut fonts = FontSetup::new(&FontSettings {
                family: family.map(str::to_owned),
                ..FontSettings::default()
            })
            .unwrap();
            let primary = family.map(|family| {
                fonts
                    .font_system
                    .db()
                    .query(&fontdb::Query {
                        families: &[Family::Name(family)],
                        ..Default::default()
                    })
                    .unwrap()
            });
            for scale in [1.0, 1.25, 2.0] {
                let metrics = fonts.metrics(scale);
                let cell_font =
                    fitted_cell_font(&mut fonts.font_system, metrics, fonts.family, false);
                for text in ["EON α0.1.24", "EON β0.2.0", "EON 1.0.0"] {
                    let width =
                        measure_monospace_text(&mut fonts.font_system, metrics, cell_font, text);
                    let buffer = shape_styled_text(
                        &mut fonts.font_system,
                        metrics,
                        cell_font,
                        text,
                        width,
                        metrics.height,
                        DrawStyleKind::Monospace,
                    );
                    let runs: Vec<_> = buffer.layout_runs().collect();
                    assert_eq!(runs.len(), 1, "{family:?} {scale} {text}");
                    assert!(
                        runs[0].line_w <= width,
                        "{family:?} {scale} {text}: line {}, width {width}",
                        runs[0].line_w
                    );
                    for glyph in runs[0].glyphs {
                        assert!(
                            glyph.glyph_id != 0 && glyph.x + glyph.w <= width + 0.01,
                            "{family:?} {scale} {text}: width {width}, glyph {glyph:?}"
                        );
                    }
                    if let Some(primary) = primary.filter(|_| text.contains(['α', 'β'])) {
                        let greek = runs[0]
                            .glyphs
                            .iter()
                            .find(|glyph| glyph.start == 4)
                            .unwrap();
                        assert_ne!(
                            greek.font_id, primary,
                            "the symbol-only primary needs Greek fallback"
                        );
                    }
                }
            }
        }
    }

    fn test_sans() -> FontSystem {
        let font = std::env::var_os("EON_VENUS_TEST_SANS_FONT")
            .expect("run in nix develop with the exact packaged sans fixture");
        let mut db = fontdb::Database::new();
        db.load_font_file(std::path::Path::new(&font)).unwrap();
        let family = db.faces().next().unwrap().families[0].0.clone();
        db.set_sans_serif_family(&family);
        db.set_monospace_family(&family);
        FontSystem::new_with_locale_and_db("en-US".into(), db)
    }

    fn test_sans_variants() -> [FontSystem; 2] {
        let dejavu = FontSetup::new(&FontSettings {
            ui_family: Some("DejaVu Sans".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(dejavu.sans_serif_family_name(), Some("DejaVu Sans"));
        [test_sans(), dejavu.font_system]
    }

    #[test]
    fn readings_reserve_interface_percentage_widths() {
        // No host font discovery: the explicit database contains one known sans file.
        let mut fonts = test_sans();
        for size in [6.0, 16.0, 96.0] {
            for scale in [1.0, 1.125, 1.25, 1.5, 2.0] {
                let metrics = CellMetrics {
                    font_size: size * scale,
                    height: size * 1.125 * scale,
                    ..CellMetrics::for_scale(f64::from(scale))
                };
                let cell_font = fitted_cell_font(&mut fonts, metrics, None, false);
                let widest = measure_reading_width(&mut fonts, metrics);
                let mut measured_max: f32 = 0.0;
                for percent in 0..=100 {
                    let value = format!("{percent}%");
                    let buffer = shape_styled_text(
                        &mut fonts,
                        metrics,
                        cell_font,
                        &value,
                        2000.0,
                        metrics.height,
                        DrawStyleKind::Status(Wrap::None),
                    );
                    assert_eq!(
                        buffer.lines[0].attrs_list().get_span(0).family,
                        Family::SansSerif
                    );
                    let run = buffer.layout_runs().next().unwrap();
                    assert!(run.glyphs.iter().all(|glyph| glyph.glyph_id != 0));
                    assert!(run.line_w <= widest, "{value} at {size}, {scale}");
                    measured_max = measured_max.max(run.line_w);
                }
                assert_eq!(measured_max, widest);
                let full = fit_header_text(&mut fonts, metrics, "100%", f32::INFINITY).1;
                assert!((full - widest).abs() < 0.01);
            }
        }
    }

    #[test]
    fn zoom_marker_uses_the_shared_restore_glyph_and_fits_without_symbol_fonts() {
        let mut fonts = test_sans();
        let all = FontSystem::new();
        let id = all
            .db()
            .query(&fontdb::Query {
                families: &[Family::Name("DejaVu Sans")],
                ..Default::default()
            })
            .unwrap();
        fonts
            .db_mut()
            .push_face_info(all.db().face(id).unwrap().clone());
        for scale in [1.0, 1.3, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            let plain = "1  eon";
            let label = format!("{plain} {}", tokens::RESTORE_GLYPH);
            let (fitted, width) = fit_header_text(&mut fonts, metrics, &label, f32::INFINITY);
            assert_eq!(fitted, label);
            let plain_width = fit_header_text(&mut fonts, metrics, plain, f32::INFINITY).1;
            assert!(width > plain_width, "the marker consumes tab width");
            let narrow = fit_header_text(&mut fonts, metrics, &label, plain_width);
            assert!(narrow.1 <= plain_width);
            assert_ne!(narrow.0, fitted);
            let title = chrome_title_metrics(metrics);
            let mut buffer =
                Buffer::new(&mut fonts, Metrics::new(title.font_size, title.line_height));
            buffer.set_wrap(Wrap::None);
            buffer.set_text(
                &fitted,
                &Attrs::new().family(Family::SansSerif),
                shaping(&fitted),
                None,
            );
            buffer.shape_until_scroll(&mut fonts, false);
            let runs: Vec<_> = buffer.layout_runs().collect();
            assert_eq!(runs.len(), 1);
            assert!((runs[0].line_w - width).abs() < 0.01);
            assert!(runs[0].glyphs.iter().all(|glyph| glyph.glyph_id != 0));
        }
    }

    #[test]
    fn tab_text_fits_shaped_width_without_splitting_combining_clusters() {
        for mut fonts in test_sans_variants() {
            for scale in [1.0, 1.25, 2.0] {
                let metrics = CellMetrics::for_scale(scale);
                let available = (crate::contour::tab_max_width(metrics, 1000.0 * scale as f32)
                    - metrics.padding * 2.0)
                    .floor();
                for label in ["1  eon", "2  machine_vs_aliens"] {
                    let fitted = fit_header_text(&mut fonts, metrics, label, available);
                    assert_eq!(fitted.0, label);
                    assert!(fitted.1 > 0.0 && fitted.1 <= available);
                }
                let label = format!("3  {}", "e\u{301}".repeat(80));
                let (fitted, measured) = fit_header_text(&mut fonts, metrics, &label, available);
                assert!(measured <= available);
                let (head, tail) = fitted.split_once('…').expect("long label must elide");
                assert!(head.starts_with("3  ") && head.ends_with('\u{301}'));
                assert!(tail.starts_with('e') && tail.ends_with('\u{301}'));
                assert!(label.starts_with(head) && label.ends_with(tail));
                let exact = fit_header_text(&mut fonts, metrics, &fitted, f32::INFINITY);
                assert!((exact.1 - measured).abs() < 0.01);

                let identity_width = fit_header_text(&mut fonts, metrics, "64", f32::INFINITY).1;
                let fitted =
                    fit_header_text(&mut fonts, metrics, "64  machine_vs_aliens", identity_width);
                assert_eq!(
                    fitted.0, "64",
                    "keep a fitting identity when the name cannot fit"
                );
                assert!(fitted.1 <= identity_width);
                assert_eq!(
                    fit_header_text(&mut fonts, metrics, "64  eon", 0.0),
                    (String::new(), 0.0)
                );
            }
        }
    }

    #[test]
    fn sidebar_tag_fit_keeps_the_prefix_whole_and_elides_only_the_tag() {
        use crate::contour::fit_header_text_after as fit;
        let metrics = CellMetrics::for_scale(1.0);
        for mut fonts in test_sans_variants() {
            let (prefix, text) = ("1h · p25 · ", "1h · p25 · eon-eon-agent-lr8sx.39.13");
            let (n, least) = (prefix.len(), format!("{prefix}…"));
            let full = fit(&mut fonts, metrics, text, 0, f32::INFINITY).1;
            let (fitted, measured) = fit(&mut fonts, metrics, text, n, full - 1.0);
            let tag = fitted.strip_prefix(prefix).expect("the prefix stays whole");
            let (head, tail) = tag.split_once('…').expect("only the tag elides");
            assert!(measured <= full - 1.0 && !head.is_empty() && !tail.is_empty());
            assert!(text[n..].starts_with(head) && text.ends_with(tail));
            let width = fit(&mut fonts, metrics, &least, 0, f32::INFINITY).1;
            assert_eq!(fit(&mut fonts, metrics, text, n, width).0, least);
            assert!(fit(&mut fonts, metrics, text, n, width - 1.0).0.len() < n);
        }
    }

    #[test]
    fn bar_chips_keep_equal_icon_to_text_gap_across_kinds_and_sizes() {
        use crate::BarItem::*;
        use eon_workspace_protocol::v53::{
            ClaudeQuota, ClaudeQuotaState, CodexQuota, CodexQuotaState,
        };

        fn clip_ink((l, t, r, b): (i32, i32, i32, i32), p: &PlacedText) -> (i32, i32, i32, i32) {
            (
                l.max(p.bound_left),
                t.max(p.bound_top),
                r.min(p.right),
                b.min(p.bottom),
            )
        }

        fn chip_gap(
            renderer: &mut Renderer,
            rect: SceneRect,
            expected: f32,
            symbol_face: fontdb::ID,
            context: &str,
        ) -> f32 {
            let visible: Vec<_> = renderer
                .text
                .iter()
                .filter(|t| rect.contains(t.left, t.top))
                .collect();
            let [icon, value] = visible.as_slice() else {
                panic!("expected an icon and value in {rect:?} ({context})");
            };
            let icon_ink = if let Some(glyph) = &icon.custom_glyph {
                let width = glyph.width.round() as u16;
                let pixels = rasterize_bar_icon(icon_req(glyph.id, width), None).unwrap();
                let stride = if pixels.content_type == ContentType::Color {
                    4
                } else {
                    1
                };
                let (l, t, r, b) = pixels
                    .data
                    .chunks(stride)
                    .enumerate()
                    .filter(|(_, p)| p[stride - 1] > 0)
                    .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |box_, (i, _)| {
                        let (x, y) = (
                            (i % usize::from(width)) as i32,
                            (i / usize::from(width)) as i32,
                        );
                        (
                            box_.0.min(x),
                            box_.1.min(y),
                            box_.2.max(x + 1),
                            box_.3.max(y + 1),
                        )
                    });
                let (x0, y0) = (icon.left.round() as i32, icon.top.round() as i32);
                (x0 + l, y0 + t, x0 + r, y0 + b)
            } else {
                assert_eq!(
                    icon.buffer.lines[0].attrs_list().get_span(0).family,
                    Family::Name(NERD_FONT_FAMILY),
                    "reading icon must request bundled symbol family for {context}"
                );
                let run = icon.buffer.layout_runs().next().expect("reading icon run");
                assert!(
                    !run.glyphs.is_empty()
                        && run
                            .glyphs
                            .iter()
                            .all(|g| g.glyph_id != 0 && g.font_id == symbol_face),
                    "reading icon must use bundled symbol face for {context}"
                );
                drawn_ink(
                    &mut renderer.fonts.font_system,
                    &icon.buffer,
                    icon.left,
                    icon.top,
                )
            };
            let icon_vis = clip_ink(icon_ink, icon);
            assert!(
                icon_vis.2 > icon_vis.0 && icon_vis.3 > icon_vis.1 && icon_ink == icon_vis,
                "icon clipped in {rect:?} ({context}): ink {icon_ink:?}, visible {icon_vis:?}"
            );
            let icon_box_right = rect.left + renderer.metrics.padding + renderer.metrics.font_size;
            let value_run = value.buffer.layout_runs().next().expect("chip value run");
            assert_eq!(
                value.left + value_run.glyphs[0].x,
                icon_box_right + expected,
                "value pen start mismatch for {context}"
            );
            let value_vis = clip_ink(
                drawn_ink(
                    &mut renderer.fonts.font_system,
                    &value.buffer,
                    value.left,
                    value.top,
                ),
                value,
            );
            assert!(
                value_vis.2 > value_vis.0 && value_vis.3 > value_vis.1,
                "label clipped away in {rect:?} ({context})"
            );
            (value_vis.0 - icon_vis.2) as f32
        }

        let mut snapshot = crate::scene::tests::bar::google_snapshot();
        let google = snapshot.google_quota.as_ref().unwrap();
        let mut window = google.windows[0].clone();
        window.scope = None;
        snapshot.codex_quota = Some(CodexQuota {
            state: CodexQuotaState::Fresh,
            observed_at: google.observed_at,
            windows: vec![window.clone()],
        });
        snapshot.claude_quota = Some(ClaudeQuota {
            state: ClaudeQuotaState::Fresh,
            observed_at: google.observed_at,
            windows: vec![window],
        });
        let items = [
            CodexQuota5h,
            ClaudeQuota5h,
            GoogleQuota {
                scope: "Gemini Models".into(),
                duration_minutes: 300,
            },
            Cpu,
            Ram,
            Disk,
            Gpu,
        ];
        const KINDS: [&str; 7] = ["Codex", "Claude", "Google", "CPU", "RAM", "Disk", "GPU"];
        let sans_font = std::env::var_os("EON_VENUS_TEST_SANS_FONT")
            .expect("run in nix develop with the exact packaged sans fixture");
        for (size, scale, expected) in [(16.0, 1.0, 6.0), (20.0, 1.0, 6.0), (16.0, 1.5, 9.0)] {
            let mut fonts = FontSetup::new(&FontSettings {
                size,
                ..FontSettings::default()
            })
            .unwrap();
            fonts
                .set_header_font_file(std::path::Path::new(&sans_font))
                .unwrap();
            let (device, queue) = wgpu::Device::noop(&Default::default());
            let bounds = PhysicalSize::new(2400, 800);
            let mut renderer = Renderer::hosted(
                device,
                queue,
                wgpu::TextureFormat::Rgba8Unorm,
                (bounds.width, bounds.height),
                scale,
                fonts,
            )
            .unwrap();
            let symbol_face = renderer
                .fonts
                .font_system
                .db()
                .query(&fontdb::Query {
                    families: &[Family::Name(NERD_FONT_FAMILY)],
                    ..Default::default()
                })
                .expect("the packaged symbol face");
            assert_eq!(tokens::icon_gap(renderer.metrics()), expected);
            let mut previous = None;
            for readings @ [cpu, ram, disk, gpu] in
                [[5, 43, 80, 0], [42, 8, 99, 65], [42, 8, 99, 100]]
            {
                let cpu = crate::CpuUse {
                    percent: cpu,
                    label: format!("{} {cpu}%", crate::system::CPU_ICON),
                    tooltip: String::new(),
                    description: String::new(),
                    load: Load::Normal,
                };
                let ram = crate::RamUse::parse(&format!(
                    "MemTotal: 100 kB\nMemAvailable: {} kB\n",
                    100 - ram
                ))
                .unwrap();
                let disk = crate::DiskUse::of(100, 100 - disk, 100 - disk, 4096, "/").unwrap();
                let gpu = crate::GpuUse {
                    percent: gpu,
                    label: format!("{} {gpu}%", crate::system::GPU_ICON),
                    tooltip: String::new(),
                    description: String::new(),
                    devices: Vec::new(),
                };
                let scene = WorkspaceScene::from_snapshot_with_bar(
                    &snapshot,
                    crate::EonBar {
                        items: &items,
                        cpu: Some(&cpu),
                        ram: Some(&ram),
                        disk: Some(&disk),
                        gpu: Some(&gpu),
                        ..crate::EonBar::default()
                    },
                    bounds,
                    renderer.metrics(),
                    0.0,
                    0.0,
                    |_, text| renderer.measure_header_text(text),
                    None,
                );
                renderer.text.clear();
                renderer.build_workspace(
                    &scene,
                    WorkspaceFocus::Terminal,
                    &mut RectangleBatch::new(bounds.width, bounds.height),
                    &[],
                    &[],
                    &[],
                );
                assert_eq!(scene.quotas.len(), 3);
                let rects: Vec<_> = scene
                    .quotas
                    .iter()
                    .map(|chip| chip.rect)
                    .chain(
                        [&scene.cpu, &scene.ram, &scene.disk, &scene.gpu]
                            .map(|chip| chip.as_ref().unwrap().rect),
                    )
                    .collect();
                if let Some(previous) = previous.replace(rects.clone()) {
                    assert_eq!(previous, rects);
                }
                let gaps: Vec<_> = KINDS
                    .into_iter()
                    .zip(&rects)
                    .map(|(kind, &rect)| {
                        let context = format!("{kind} ({size}px at {scale}x)");
                        chip_gap(&mut renderer, rect, expected, symbol_face, &context)
                    })
                    .collect();
                let min = gaps.iter().copied().fold(f32::INFINITY, f32::min);
                let max = gaps.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                // Spread comes from first-glyph left sidebearing and fractional icon edge rounding.
                assert!(
                    max - min <= 2.0 && min >= expected - 1.0,
                    "{size}px at {scale}x {readings:?}: {gaps:.2?}, spread {}px, min {min}px (floor {}px)",
                    max - min,
                    expected - 1.0
                );
            }
        }
    }

    #[test]
    fn reading_chips_fit_at_1280x800_and_stay_put_at_100_percent() {
        use crate::{BarItem, EonBar, HeaderText, WorkspaceScene};
        let snapshot = crate::scene::tests::bar::one_pane_snapshot();
        let items = [BarItem::Cpu, BarItem::Ram, BarItem::Disk];
        let mut fonts = FontSetup::new(&FontSettings::default()).unwrap();
        fonts
            .set_header_font_file(std::path::Path::new(
                &std::env::var_os("EON_VENUS_TEST_SANS_FONT")
                    .expect("run in nix develop with the exact packaged sans fixture"),
            ))
            .unwrap();
        let (device, queue) = wgpu::Device::noop(&Default::default());
        let size = PhysicalSize::new(1280, 800);
        let mut renderer = Renderer::hosted(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            (size.width, size.height),
            1.0,
            fonts,
        )
        .unwrap();
        let metrics = renderer.metrics();
        let mut previous = None;
        for [cpu_percent, ram_percent, disk_percent] in [[99, 99, 99], [100, 100, 100]] {
            let cpu = crate::CpuUse {
                percent: cpu_percent,
                label: format!("{} {cpu_percent}%", crate::system::CPU_ICON),
                tooltip: String::new(),
                description: String::new(),
                load: Load::Normal,
            };
            let ram = crate::RamUse::parse(&format!(
                "MemTotal: 100 kB\nMemAvailable: {} kB\n",
                100 - ram_percent
            ))
            .unwrap();
            let disk =
                crate::DiskUse::of(100, 100 - disk_percent, 100 - disk_percent, 4096, "/").unwrap();
            let workspace = WorkspaceScene::from_snapshot_with_bar(
                &snapshot,
                EonBar {
                    items: &items,
                    cpu: Some(&cpu),
                    ram: Some(&ram),
                    disk: Some(&disk),
                    ..EonBar::default()
                },
                size,
                metrics,
                0.0,
                0.0,
                |kind, text| match kind {
                    HeaderText::Reading => (text.to_owned(), renderer.reading_width()),
                    HeaderText::Fact => renderer.measure_header_text(text),
                    _ => renderer.fit_tab_text(text),
                },
                None,
            );
            let chips = [
                workspace.cpu.as_ref().expect("CPU chip fits at 1280x800"),
                workspace.ram.as_ref().expect("RAM chip fits at 1280x800"),
                workspace.disk.as_ref().expect("disk chip fits at 1280x800"),
            ]
            .map(|chip| chip.rect);
            assert!(workspace.drag_region.width >= 0.0);
            assert!(chips[0].left >= workspace.drag_region.right() - 0.01);
            for pair in chips.windows(2) {
                assert!(pair[0].right() <= pair[1].left + 0.01);
            }
            assert!(chips[2].right() <= workspace.controls[1].rect.left + 0.01);
            assert!(chips.iter().all(|rect| rect.left >= workspace.header.left
                && rect.right() <= workspace.header.right() + 0.01));
            if let Some(previous) = previous {
                assert_eq!(chips, previous, "readings must not move chips");
            }
            previous = Some(chips);
        }
    }

    #[test]
    fn long_workspace_labels_stay_on_the_visible_line() {
        use crate::EonBar;
        use eon_workspace_protocol::v53::{Pane, Snapshot, Tab};

        fn assert_reading_alignment(renderer: &mut Renderer) {
            fn assert_outline(
                renderer: &mut Renderer,
                rectangles: &RectangleBatch,
                slot: SceneRect,
                visual: SceneRect,
                color: Option<SceneColor>,
            ) {
                let metrics = renderer.metrics();
                let dot = color.map(|color| {
                    let text = renderer
                        .text
                        .iter()
                        .rev()
                        .find(|text| {
                            text.custom_glyph.is_none()
                                && text.left >= slot.left
                                && text.left < slot.right()
                                && text.top < slot.bottom()
                        })
                        .expect("painted chip label");
                    let ink = drawn_ink(
                        &mut renderer.fonts.font_system,
                        &text.buffer,
                        text.left,
                        text.top,
                    );
                    let size = tokens::chip_dot_size(metrics);
                    (
                        SceneRect {
                            left: (slot.right() - metrics.padding - size).round(),
                            top: ((ink.1 + ink.3) as f32 / 2.0 - size / 2.0).round(),
                            width: size,
                            height: size,
                        },
                        color,
                    )
                });
                assert!(chip_surface_matches(
                    rectangles,
                    visual,
                    dot,
                    false,
                    color == Some(palette::DARK.load_critical),
                    metrics
                ));
            }

            fn assert_neutral(text: &PlacedText) {
                let neutral = palette::DARK.secondary_text;
                let expected = Color::rgb(neutral.r, neutral.g, neutral.b);
                assert_eq!(text.color, expected);
                for run in text.buffer.layout_runs() {
                    for glyph in run.glyphs {
                        assert_eq!(
                            glyph.color_opt.unwrap_or(text.color),
                            expected,
                            "{}",
                            run.text
                        );
                    }
                }
            }
            let mut snapshot = popup_sidebar_snapshot();
            snapshot.codex_quota = Some(eon_workspace_protocol::v53::CodexQuota {
                state: eon_workspace_protocol::v53::CodexQuotaState::Fresh,
                observed_at: 1_000_000,
                windows: vec![eon_workspace_protocol::v53::QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 50,
                    resets_at: Some(1_009_000),
                    scope: None,
                }],
            });
            for scale in [1.0, 1.25, 2.0] {
                let size = PhysicalSize::new((1600.0 * scale) as u32, (900.0 * scale) as u32);
                renderer.resize(size, scale);
                let metrics = renderer.metrics();
                let mut previous = None;
                for readings in [
                    [8, 61, 67],
                    [61, 8, 99],
                    [8, 61, 100],
                    [61, 100, 8],
                    [100, 8, 61],
                    [100, 100, 100],
                    [80, 80, 80],
                    [0, 0, 0],
                ] {
                    let [cpu_percent, ram_percent, disk_percent] = readings;
                    let cpu = crate::CpuUse {
                        percent: cpu_percent,
                        label: format!("{} {cpu_percent}%", crate::system::CPU_ICON),
                        tooltip: "CPU".into(),
                        description: "CPU".into(),
                        load: match cpu_percent {
                            0..60 => Load::Normal,
                            60..75 => Load::Notice,
                            75..90 => Load::High,
                            _ => Load::Critical,
                        },
                    };
                    let ram = crate::RamUse::parse(&format!(
                        "MemTotal: 100000 kB\nMemAvailable: {} kB\n",
                        (100 - ram_percent) * 1000
                    ))
                    .unwrap();
                    let disk =
                        crate::DiskUse::of(100, 100 - disk_percent, 100 - disk_percent, 4096, "/")
                            .unwrap();
                    let workspace = WorkspaceScene::from_snapshot_with_bar(
                        &snapshot,
                        EonBar {
                            cpu: Some(&cpu),
                            ram: Some(&ram),
                            disk: Some(&disk),
                            gpu: None,
                            ..EonBar::default()
                        },
                        size,
                        metrics,
                        0.0,
                        0.0,
                        |kind, text| match kind {
                            crate::HeaderText::Reading => {
                                (text.to_owned(), renderer.reading_width())
                            }
                            crate::HeaderText::Fact => renderer.measure_header_text(text),
                            _ => renderer.fit_tab_text(text),
                        },
                        None,
                    );
                    renderer.text.clear();
                    let title_tabs = renderer.workspace_title_tabs(&workspace);
                    let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                    let mut rectangles = RectangleBatch::new(size.width, size.height);
                    renderer.build_workspace(
                        &workspace,
                        WorkspaceFocus::Terminal,
                        &mut rectangles,
                        &[],
                        &title_tabs,
                        &pane_tabs,
                    );
                    let quota = &workspace.quotas[0];
                    let visual =
                        workspace.bar_pill_rect(header_item_visual(quota.rect, metrics), metrics);
                    assert_outline(
                        renderer,
                        &rectangles,
                        quota.rect,
                        visual,
                        Some(palette::DARK.quota_pace_on),
                    );
                    assert_neutral(
                        renderer
                            .text
                            .iter()
                            .find(|text| {
                                text.buffer
                                    .lines
                                    .first()
                                    .is_some_and(|line| line.text() == quota.label)
                            })
                            .expect("painted quota label"),
                    );
                    let chips = [&workspace.cpu, &workspace.ram, &workspace.disk];
                    let positions: [_; 3] = std::array::from_fn(|index| {
                        let chip = chips[index]
                            .as_ref()
                            .expect("room for all three reading chips");
                        let percent = readings[index];
                        let visual = workspace
                            .bar_pill_rect(header_item_visual(chip.rect, metrics), metrics);
                        assert_outline(
                            renderer,
                            &rectangles,
                            chip.rect,
                            visual,
                            Some(load_color(chip.load)),
                        );
                        let icon = chip.label.chars().next().unwrap().to_string();
                        let index = renderer
                            .text
                            .iter()
                            .position(|text| {
                                text.buffer
                                    .lines
                                    .first()
                                    .is_some_and(|line| line.text() == icon)
                            })
                            .expect("painted reading icon");
                        let icon = &renderer.text[index];
                        let value = &renderer.text[index + 1];
                        assert_neutral(icon);
                        assert_neutral(value);
                        let line = value.buffer.layout_runs().next().unwrap();
                        assert_eq!(line.text, format!("{percent}%"));
                        let right = value.left + line.line_w;
                        let padded_right =
                            chip.rect.right() - metrics.padding - tokens::chip_dot_reserve(metrics);
                        let gap = tokens::icon_gap(metrics);
                        let value_left = chip.rect.left + metrics.padding + metrics.font_size + gap;
                        let icon_ink = drawn_ink(
                            &mut renderer.fonts.font_system,
                            &icon.buffer,
                            icon.left,
                            icon.top,
                        );
                        let ink_gap = value.left - icon_ink.2 as f32;
                        assert!(
                            (ink_gap - gap).abs() <= 1.0,
                            "{percent}% at scale {scale}: ink gap {ink_gap}, expected {gap}"
                        );
                        assert!(
                            right <= padded_right + 0.01,
                            "{percent}% at scale {scale}: right {right} exceeds {padded_right}"
                        );
                        assert_eq!(value.left, value_left);
                        assert_eq!(value.bound_left, (value_left - 0.5).ceil() as i32);
                        (chip.rect, icon.left, padded_right)
                    });
                    if let Some(previous) = previous {
                        assert_eq!(positions, previous, "readings must not move chips");
                    }
                    previous = Some(positions);
                }
            }
            let snapshot = crate::scene::tests::bar::google_snapshot();
            let items = [crate::BarItem::GoogleQuota {
                scope: "Gemini Models".into(),
                duration_minutes: 300,
            }];
            for scale in [1.0, 1.25, 2.0] {
                let size = PhysicalSize::new((1600.0 * scale) as u32, 900);
                renderer.resize(size, scale);
                let metrics = renderer.metrics();
                let workspace = WorkspaceScene::from_snapshot_with_bar(
                    &snapshot,
                    EonBar {
                        items: &items,
                        ..EonBar::default()
                    },
                    size,
                    metrics,
                    0.0,
                    0.0,
                    |_, text| renderer.measure_header_text(text),
                    None,
                );
                renderer.text.clear();
                let title_tabs = renderer.workspace_title_tabs(&workspace);
                let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                let mut rectangles = RectangleBatch::new(size.width, size.height);
                renderer.build_workspace(
                    &workspace,
                    WorkspaceFocus::Terminal,
                    &mut rectangles,
                    &[],
                    &title_tabs,
                    &pane_tabs,
                );
                let quota = &workspace.quotas[0];
                let text = renderer
                    .text
                    .iter()
                    .find(|text| {
                        text.buffer
                            .lines
                            .first()
                            .is_some_and(|line| line.text() == quota.label)
                    })
                    .expect("painted Google label");
                assert_eq!(text.left, quota.logo.right() + tokens::icon_gap(metrics));
                assert_neutral(text);
                // The Google chip leads with Google's untinted Gemini symbol custom glyph.
                assert!(renderer.text.iter().any(|text| {
                    text.custom_glyph
                        .as_ref()
                        .is_some_and(|glyph| glyph.id == GEMINI_MARK_ID)
                        && text.color == Color::rgb(255, 255, 255)
                }));
                assert_outline(
                    renderer,
                    &rectangles,
                    quota.rect,
                    workspace.bar_pill_rect(header_item_visual(quota.rect, metrics), metrics),
                    quota_dot_color(quota.remaining_percent, quota.pace),
                );
            }
            use eon_workspace_protocol::v53::{
                ClaudeQuota, ClaudeQuotaState, CodexQuota, CodexQuotaState, GoogleQuota,
                GoogleQuotaState, QuotaWindow,
            };
            let items = [
                crate::BarItem::CodexQuota5h,
                crate::BarItem::ClaudeQuota5h,
                crate::BarItem::ClaudeQuotaScoped,
                crate::BarItem::GoogleQuota {
                    scope: "Gemini Models".into(),
                    duration_minutes: 300,
                },
            ];
            for scale in [1.0, 1.25, 2.0] {
                let size = PhysicalSize::new((2400.0 * scale) as u32, 900);
                renderer.resize(size, scale);
                let metrics = renderer.metrics();
                for (remaining, reset, stale, expected) in [
                    (
                        50,
                        Some(1_009_000),
                        false,
                        Some(palette::DARK.quota_pace_on),
                    ), // On pace.
                    (
                        50,
                        Some(1_008_000),
                        false,
                        Some(palette::DARK.quota_pace_ahead),
                    ), // Comfortably under pace.
                    (50, Some(1_009_180), false, Some(quota_pace_color(0.02))), // Slightly over pace.
                    (50, Some(1_009_450), false, Some(quota_pace_color(0.05))),
                    (50, Some(1_009_900), false, Some(quota_pace_color(0.10))),
                    (50, Some(1_011_250), false, Some(quota_pace_color(0.25))),
                    (0, Some(1_000_001), false, Some(palette::DARK.load_notice)),
                    (0, Some(1_011_250), false, Some(quota_pace_color(0.625))),
                    (50, Some(1_011_250), true, None),
                    (50, None, false, None),
                    (100, Some(1_009_000), false, Some(quota_pace_color(-1.0))), // Not blue in 5h.
                ] {
                    let window = QuotaWindow {
                        duration_minutes: 300,
                        remaining_percent: remaining,
                        resets_at: reset,
                        scope: None,
                    };
                    let mut scoped = window.clone();
                    scoped.scope = Some("Fable".into());
                    let mut google = window.clone();
                    google.scope = Some("Gemini Models".into());
                    let mut snapshot = popup_sidebar_snapshot();
                    snapshot.codex_quota = Some(CodexQuota {
                        state: if stale {
                            CodexQuotaState::Stale
                        } else {
                            CodexQuotaState::Fresh
                        },
                        observed_at: 1_000_000,
                        windows: vec![window.clone()],
                    });
                    snapshot.claude_quota = Some(ClaudeQuota {
                        state: if stale {
                            ClaudeQuotaState::Stale
                        } else {
                            ClaudeQuotaState::Fresh
                        },
                        observed_at: 1_000_000,
                        windows: vec![window, scoped],
                    });
                    snapshot.google_quota = Some(GoogleQuota {
                        state: if stale {
                            GoogleQuotaState::Stale
                        } else {
                            GoogleQuotaState::Fresh
                        },
                        observed_at: 1_000_000,
                        windows: vec![google],
                    });
                    let workspace = WorkspaceScene::from_snapshot_with_bar(
                        &snapshot,
                        EonBar {
                            items: &items,
                            ..EonBar::default()
                        },
                        size,
                        metrics,
                        0.0,
                        0.0,
                        |_, text| renderer.measure_header_text(text),
                        None,
                    );
                    assert_eq!(workspace.quotas.len(), 4);
                    renderer.text.clear();
                    let title_tabs = renderer.workspace_title_tabs(&workspace);
                    let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                    let mut rectangles = RectangleBatch::new(size.width, size.height);
                    renderer.build_workspace(
                        &workspace,
                        WorkspaceFocus::Terminal,
                        &mut rectangles,
                        &[],
                        &title_tabs,
                        &pane_tabs,
                    );
                    for quota in &workspace.quotas {
                        // Computed shortfalls can differ by a float rounding unit at anchors.
                        let color = expected.map(|_| {
                            quota_dot_color(quota.remaining_percent, quota.pace)
                                .expect("adverse quota must be tinted")
                        });
                        if let (Some(actual), Some(expected)) = (color, expected) {
                            for (a, e) in [
                                (actual.r, expected.r),
                                (actual.g, expected.g),
                                (actual.b, expected.b),
                            ] {
                                assert!(a.abs_diff(e) <= 1);
                            }
                        }
                        assert_outline(
                            renderer,
                            &rectangles,
                            quota.rect,
                            workspace
                                .bar_pill_rect(header_item_visual(quota.rect, metrics), metrics),
                            color,
                        );
                    }
                }
                for state in [CodexQuotaState::Blocked, CodexQuotaState::Unknown] {
                    let mut snapshot = popup_sidebar_snapshot();
                    snapshot.codex_quota = Some(CodexQuota {
                        state,
                        observed_at: 1_000_000,
                        windows: vec![],
                    });
                    let workspace = WorkspaceScene::from_snapshot_with_bar(
                        &snapshot,
                        EonBar {
                            items: &items,
                            ..EonBar::default()
                        },
                        size,
                        metrics,
                        0.0,
                        0.0,
                        |_, text| renderer.measure_header_text(text),
                        None,
                    );
                    renderer.text.clear();
                    let title_tabs = renderer.workspace_title_tabs(&workspace);
                    let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                    let mut rectangles = RectangleBatch::new(size.width, size.height);
                    renderer.build_workspace(
                        &workspace,
                        WorkspaceFocus::Terminal,
                        &mut rectangles,
                        &[],
                        &title_tabs,
                        &pane_tabs,
                    );
                    assert_eq!(workspace.quotas.len(), 1);
                    let quota = &workspace.quotas[0];
                    assert_outline(
                        renderer,
                        &rectangles,
                        quota.rect,
                        workspace.bar_pill_rect(header_item_visual(quota.rect, metrics), metrics),
                        None,
                    );
                }
            }

            renderer.resize(PhysicalSize::new(1600, 900), 1.0);
        }

        fn assert_chrome_text(renderer: &mut Renderer) {
            fn color(color: SceneColor) -> Color {
                Color::rgb(color.r, color.g, color.b)
            }
            fn source(text: &PlacedText) -> &str {
                text.buffer.lines.first().map_or("", |line| line.text())
            }
            fn identity(text: &PlacedText, id: &str, number: SceneColor, name: SceneColor) {
                let run = text.buffer.layout_runs().next().unwrap();
                assert!(run.text.starts_with(id));
                assert!(run.glyphs.iter().any(|glyph| glyph.start < id.len()));
                assert!(run.glyphs.iter().any(|glyph| glyph.start > id.len()));
                for glyph in run.glyphs {
                    assert_eq!(
                        glyph.color_opt.unwrap_or(text.color),
                        color(if glyph.start < id.len() { number } else { name }),
                        "{} at {}",
                        run.text,
                        glyph.start
                    );
                }
            }
            fn grey_text(texts: &[PlacedText]) {
                for text in texts.iter().filter(|text| text.custom_glyph.is_none()) {
                    for ink in std::iter::once(text.color).chain(
                        text.buffer
                            .layout_runs()
                            .flat_map(|run| run.glyphs.iter().filter_map(|glyph| glyph.color_opt)),
                    ) {
                        assert_ne!(
                            ink,
                            color(palette::DARK.accent),
                            "mint text: {}",
                            source(text)
                        );
                        assert_ne!(
                            ink,
                            Color::rgb(162, 204, 230),
                            "blue text: {}",
                            source(text)
                        );
                    }
                }
            }
            let size = PhysicalSize::new(1600, 900);
            renderer.resize(size, 1.0);
            renderer.header = HeaderInteraction::default();
            renderer.set_scrollback_label(None);
            let metrics = renderer.metrics();
            let mut snapshot = popup_sidebar_snapshot();
            snapshot.tabs[0].directory = b"/tmp/first".to_vec();
            let mut second = snapshot.tabs[0].clone();
            second.id = "t2".into();
            second.directory = b"/tmp/second".to_vec();
            second.selected_pane = Some("p4".into());
            second.columns[0].expanded = "p4".into();
            for (index, pane) in second.columns[0].panes.iter_mut().enumerate() {
                pane.id = format!("p{}", index + 3);
            }
            second.popups[0].id = "u2".into();
            snapshot.tabs.push(second);
            snapshot.workspaces[0].tab_count = 2;
            for tab in &mut snapshot.tabs {
                for pane in &mut tab.columns[0].panes {
                    pane.label = format!("{}  pane", pane.id);
                }
            }
            let mut hint_definitions = default_popup_hints();
            hint_definitions.push(crate::ShortcutHint {
                modifiers: String::new(),
                modifier_names: String::new(),
                key: "F6".into(),
                label: "focus".into(),
                short: "Focus chrome".into(),
                description: "Focus chrome".into(),
                section: HintSection::Actions,
                accessible_label: "F6 — Focus chrome".into(),
                priority: 0,
            });
            let hints =
                ShortcutHintsScene::new(hint_definitions, size, metrics, None, None, |text| {
                    renderer.measure_header_text(text).1
                });
            let workspace = WorkspaceScene::from_snapshot_with_bar(
                &snapshot,
                EonBar::default(),
                size,
                metrics,
                0.0,
                0.0,
                |_, text| renderer.fit_tab_text(text),
                Some(hints),
            );
            for background in [SceneColor { r: 4, g: 5, b: 7 }, grey(255)] {
                renderer.text.clear();
                let title_tabs = renderer.workspace_title_tabs(&workspace);
                let pane_tabs = renderer.workspace_pane_tabs(&workspace);
                renderer.build_workspace(
                    &workspace,
                    WorkspaceFocus::Terminal,
                    &mut RectangleBatch::new(1600, 900),
                    &[background, background],
                    &title_tabs,
                    &pane_tabs,
                );
                for (index, tab) in workspace.tabs.iter().enumerate() {
                    let text = renderer
                        .text
                        .iter()
                        .find(|text| {
                            source(text) == tab.label() && text.top < workspace.header.bottom()
                        })
                        .expect("painted tab label");
                    identity(
                        text,
                        &(index + 1).to_string(),
                        if tab.selected {
                            palette::DARK.primary_text
                        } else {
                            palette::DARK.pane_id
                        },
                        if tab.selected {
                            palette::DARK.primary_text
                        } else {
                            palette::DARK.tab_text
                        },
                    );
                }
                for (index, heading) in workspace.sidebar_headings.iter().enumerate() {
                    let text = renderer
                        .text
                        .iter()
                        .find(|text| {
                            source(text) == heading.label && text.top >= workspace.header.bottom()
                        })
                        .expect("painted sidebar heading");
                    let backing = renderer.card_backing(background);
                    identity(
                        text,
                        &(index + 1).to_string(),
                        card_text_ink(backing, |p| p.pane_id),
                        card_text_ink(backing, |p| p.primary_text),
                    );
                }
                let hints = workspace.hints.as_ref().unwrap();
                assert!(!hints.pieces.is_empty());
                for hint in &hints.pieces {
                    for (label, expected) in [
                        (&hint.key, palette::DARK.tab_text),
                        (&hint.label, palette::DARK.secondary_text),
                    ] {
                        let text = renderer
                            .text
                            .iter()
                            .find(|text| {
                                source(text) == label.as_str() && text.top >= hints.rect.top
                            })
                            .expect("painted hint key or label");
                        assert_eq!(text.color, color(expected), "bar hint {label}");
                    }
                }
                for group in &hints.groups {
                    let text = renderer
                        .text
                        .iter()
                        .find(|text| source(text) == group.legend)
                        .expect("painted keycap legend");
                    assert_eq!(text.color, color(palette::DARK.hint_modifier_text));
                }
                grey_text(&renderer.text);
            }
            let hints = workspace.hints.as_ref().unwrap();
            let group = &hints.groups[1];
            let first = renderer.text.len();
            renderer.build_hint_popup(
                &workspace,
                hints.rect.top - tokens::tooltip_gap(metrics),
                1,
                group,
                &mut RectangleBatch::new(1600, 900),
            );
            let painted = &renderer.text[first..];
            for section in HintSection::ALL {
                assert!(painted.iter().any(|text| source(text) == section.title()
                    && text.color == color(palette::DARK.hint_popup_text)));
            }
            for row in &group.rows {
                assert!(painted.iter().any(|text| source(text) == row.key
                    && text.color == color(palette::DARK.hint_popup_text)));
            }
            grey_text(painted);
            let mut inbox_snapshot = popup_sidebar_snapshot();
            let entry_attention = inbox_snapshot.tabs[0].columns[0].panes[0]
                .attention
                .clone()
                .unwrap();
            inbox_snapshot.attention_queue = (0..40)
                .map(|index| eon_workspace_protocol::v53::QueueEntry {
                    workspace: inbox_snapshot.workspace.clone(),
                    tab: "t1".into(),
                    target: format!("p{index}"),
                    attention: entry_attention.clone(),
                })
                .collect();
            let dialog = DialogScene::attention_inbox(
                &inbox_snapshot,
                crate::scene::AttentionFilter::All,
                None,
                size,
                metrics,
                0.0,
                1,
            );
            assert!(dialog.max_scroll > 0.0);
            renderer.text.clear();
            let mut batch = RectangleBatch::new(1600, 900);
            renderer.build_dialog(&dialog, &mut batch);
            let track = SceneRect {
                left: dialog.content.right() - metrics.scale * 3.0,
                top: dialog.content.top,
                width: metrics.scale * 2.0,
                height: dialog.content.height,
            };
            let thumb = scroll_thumb(
                track,
                dialog.content.height,
                dialog.scroll,
                dialog.max_scroll,
            );
            let mut scrollbar = RectangleBatch::new(batch.width, batch.height);
            scrollbar.clip = Some(dialog.content);
            let radius = tokens::capsule_radius(track.width);
            scrollbar.push_rounded(track, radius, palette::DARK.scrollbar_track);
            scrollbar.push_rounded(thumb, radius, palette::DARK.dialog_scroll_thumb);
            assert_ne!(palette::DARK.dialog_scroll_thumb, palette::DARK.accent);
            assert!(batch.bytes.ends_with(&scrollbar.bytes), "painted scrollbar");
        }

        let mut fonts = FontSetup::new(&FontSettings::default()).unwrap();
        fonts
            .set_header_font_file(std::path::Path::new(
                &std::env::var_os("EON_VENUS_TEST_SANS_FONT")
                    .expect("run in nix develop with the exact packaged sans fixture"),
            ))
            .unwrap();
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let mut renderer = Renderer::hosted_with_look(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            (1600, 900),
            1.0,
            fonts,
            HostedLook {
                pane_frames: true,
                panel_heading: crate::PanelHeading::Notch,
                detect_local_hosts: true,
                focus_color: SceneColor {
                    r: 178,
                    g: 7,
                    b: 251,
                },
                focus_border_width: 2,
                animate_working_badge: true,
                ..HOSTED_LOOK
            },
        )
        .unwrap();
        let snapshot = Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: crate::fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![eon_workspace_protocol::v53::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t2".into(),
            geometry: eon_workspace_protocol::v53::PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            tabs: ["eon", "machines_vs_aliens"]
                .into_iter()
                .enumerate()
                .map(|(index, directory)| Tab {
                    inert: false,
                    pending: false,
                    selected_popup: None,
                    popups: Vec::new(),
                    id: format!("t{}", index + 1),
                    directory: format!("/tmp/{directory}").into_bytes(),
                    selected_pane: Some(format!("p{}", index + 1)),
                    columns: vec![eon_workspace_protocol::v53::Column {
                        panes: vec![Pane {
                            stopped_reason: None,
                            label: format!("p{}", index + 1),
                            pinned_name: None,
                            tag: None,
                            id: format!("p{}", index + 1),
                            session: format!("terminal-{}", index + 1),
                            endpoint: format!("/tmp/terminal-{}.sock", index + 1).into_bytes(),
                            live: true,
                            attention: None,
                        }],
                        expanded: format!("p{}", index + 1),
                    }],
                    attention_rollup: None,
                })
                .collect(),
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: eon_workspace_protocol::v53::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let workspace = WorkspaceScene::from_snapshot(
            &snapshot,
            PhysicalSize::new(900, 600),
            renderer.metrics(),
            0.0,
            0.0,
            |_, label| renderer.fit_tab_text(label),
        );
        let title_tabs = renderer.workspace_title_tabs(&workspace);
        let pane_tabs = renderer.workspace_pane_tabs(&workspace);
        renderer.build_workspace(
            &workspace,
            WorkspaceFocus::Terminal,
            &mut RectangleBatch::new(900, 600),
            &[],
            &title_tabs,
            &pane_tabs,
        );
        let label = &renderer.text[1];
        let line = label.buffer.layout_runs().next().unwrap();
        assert_eq!(
            line.glyphs.last().unwrap().end,
            workspace.tabs[1].label().len(),
            "the directory name wrapped below the visible tab header"
        );
        assert!(workspace.tabs[1].rect.width > workspace.tabs[0].rect.width);
        assert!(line.line_w <= (label.right - label.bound_left) as f32);
        let underscore = line
            .glyphs
            .iter()
            .find(|glyph| &line.text[glyph.start..glyph.end] == "_")
            .unwrap()
            .physical((label.left, label.top), 1.0);
        let ink = renderer
            .swash_cache
            .get_image(&mut renderer.fonts.font_system, underscore.cache_key)
            .as_ref()
            .unwrap();
        let top = line.line_y.round() as i32 + underscore.y - ink.placement.top;
        assert!(ink.placement.height > 0);
        assert!(
            top >= label.bound_top && top + ink.placement.height as i32 <= label.bottom,
            "the directory underscore is clipped outside the header"
        );
        renderer.set_hovered_header(Some((WorkspaceFocus::Tabs, "t2".into())));
        renderer.build_header_tooltip(&workspace, &mut RectangleBatch::new(900, 600));
        let (first, masks) = renderer.text_overlay.as_ref().unwrap();
        let first = *first;
        let overlay = masks[0];
        let areas: Vec<_> =
            text_areas(&renderer.text[..first], renderer.text_overlay.as_ref()).collect();
        assert!(
            areas.iter().all(|area| {
                let b = area.bounds;
                b.right <= overlay.left
                    || b.left >= overlay.right
                    || b.bottom <= overlay.top
                    || b.top >= overlay.bottom
            }),
            "underlying text must not paint over the hover path"
        );
        assert_eq!(
            renderer.text[first].buffer.lines[0].text(),
            "Tab 2 of 2  /tmp/machines_vs_aliens"
        );
        let mut snapshot = snapshot;
        snapshot.tabs[1].columns[0].panes.push(Pane {
            stopped_reason: None,
            label: "p3  offline".into(),
            pinned_name: None,
            tag: None,
            id: "p3".into(),
            session: "s3".into(),
            endpoint: b"/tmp/p3.sock".to_vec(),
            live: false,
            attention: None,
        });
        snapshot.tabs[1].columns[0].panes[0].live = false;
        snapshot.tabs[1].columns[0].panes[0].label = "p2  offline".into();
        let workspace = WorkspaceScene::from_snapshot(
            &snapshot,
            PhysicalSize::new(900, 600),
            renderer.metrics(),
            0.0,
            0.0,
            |_, label| renderer.fit_tab_text(label),
        );
        renderer.pane_frames = false;
        renderer.set_hovered_header(None);
        renderer.rebuild_if_needed(
            None,
            None,
            0.0,
            Some(&workspace),
            &[],
            None,
            WorkspaceFocus::Terminal,
            "",
            false,
            "",
            1,
        );
        let pane_color = |label| {
            renderer
                .text
                .iter()
                .find(|text| text.buffer.lines[0].text() == label)
                .unwrap()
                .color
        };
        assert_ne!(
            pane_color("p2  offline"),
            pane_color("p3  offline"),
            "offline pane selection disappears with decorative frames off"
        );
        renderer.rebuild_if_needed(
            None,
            None,
            0.0,
            None,
            &[],
            None,
            WorkspaceFocus::Terminal,
            &"Sessions unavailable. ".repeat(32),
            false,
            "",
            1,
        );
        assert!(renderer.text[1].buffer.layout_runs().count() > 1);
        snapshot.tabs[1].columns[0].panes[0].live = true;
        for pane in &mut snapshot.tabs[1].columns[0].panes {
            pane.label = format!("{}  /{}mountain/gyp_leaf", pane.id, "W".repeat(42));
        }
        let workspace = WorkspaceScene::from_snapshot_with_bar(
            &snapshot,
            EonBar::default(),
            PhysicalSize::new(900, 600),
            renderer.metrics(),
            0.0,
            0.0,
            |_, label| renderer.fit_tab_text(label),
            None,
        );
        // Exercise the real shaped title and rectangle path in this existing native probe.
        for frames in [true, false] {
            renderer.pane_frames = frames;
            renderer.text.clear();
            renderer.set_hovered_header(Some((WorkspaceFocus::Panes, "p3".into())));
            let mut batch = RectangleBatch::new(900, 600);
            let title_tabs = renderer.workspace_title_tabs(&workspace);
            let pane_tabs = renderer.workspace_pane_tabs(&workspace);
            renderer.build_workspace(
                &workspace,
                WorkspaceFocus::Panes,
                &mut batch,
                &[],
                &title_tabs,
                &pane_tabs,
            );
            let pane = &workspace.panes[0];
            let label = renderer
                .text
                .iter()
                .find(|text| text.buffer.lines[0].text().starts_with("p2  "))
                .unwrap();
            let line = label.buffer.layout_runs().next().unwrap();
            for glyph in line.glyphs {
                let physical = glyph.physical((label.left, label.top), 1.0);
                let Some(ink) = renderer
                    .swash_cache
                    .get_image(&mut renderer.fonts.font_system, physical.cache_key)
                    .as_ref()
                else {
                    continue;
                };
                let top = line.line_y.round() as i32 + physical.y - ink.placement.top;
                assert!(
                    top >= label.bound_top && top + ink.placement.height as i32 <= label.bottom,
                    "pane title descender is clipped: {}",
                    &line.text[glyph.start..glyph.end]
                );
            }
            let colors_at = |x: f32, y: f32| {
                quad_chunks(&batch.bytes)
                    .iter()
                    .filter_map(|quad| {
                        let value = |vertex: usize, component: usize| {
                            let offset = vertex * 24 + component * 4;
                            f32::from_ne_bytes(quad[offset..offset + 4].try_into().unwrap())
                        };
                        let rect = SceneRect {
                            left: (value(0, 0) + 1.0) * 450.0,
                            top: (1.0 - value(0, 1)) * 300.0,
                            width: (value(2, 0) - value(0, 0)) * 450.0,
                            height: (value(0, 1) - value(2, 1)) * 300.0,
                        };
                        rect.contains(x, y)
                            .then(|| [2, 3, 4].map(|c| (value(0, c) * 255.0).round() as u8))
                    })
                    .collect::<Vec<_>>()
            };
            let rule_y = (pane.rect.top + pane.rect.height / 2.0).floor() + 0.5;
            let band_y = pane_tabs
                .first()
                .and_then(|tabs| tabs.first())
                .and_then(Option::as_ref)
                .map_or(rule_y, |tab| tab.tab.top + 0.5);
            let rule = colors_at(pane.rect.right() - 20.0, band_y);
            assert_eq!(
                rule,
                if frames { vec![[178, 7, 251]] } else { vec![] },
                "first top rule takes the focus colour; frameless has none"
            );
            assert!(
                colors_at(label.left + line.line_w / 2.0, rule_y).is_empty(),
                "rule enters the label gap"
            );
            assert!(
                colors_at(pane.rect.right() - 20.0, pane.rect.top + 0.5).is_empty(),
                "extra top stroke"
            );
            assert_eq!(
                colors_at(
                    label.left + line.line_w / 2.0,
                    if frames { band_y } else { pane.rect.top + 1.5 }
                ),
                vec![[126, 231, 185]],
                "focus stays local to the label"
            );
            let hovered = &workspace.panes[1];
            assert_eq!(
                colors_at(
                    hovered.rect.left + renderer.metrics.padding + 8.0,
                    hovered.rect.top + hovered.rect.height / 2.0
                ),
                vec![[40, 54, 70]],
                "hover pill remains visible in both modes"
            );
        }
        // Keyboard selection can move while the pointer rests on the old Close button.
        let mut changed = snapshot.clone();
        changed.tabs[1].selected_pane = Some("p3".into());
        changed.tabs[1].columns[0].expanded = "p3".into();
        let changed = WorkspaceScene::from_snapshot(
            &changed,
            PhysicalSize::new(900, 600),
            renderer.metrics(),
            0.0,
            0.0,
            |_, label| renderer.fit_tab_text(label),
        );
        for frames in [true, false] {
            renderer.pane_frames = frames;
            for (scene, visible) in [(&workspace, true), (&changed, false)] {
                renderer.text.clear();
                renderer.text_overlay = None;
                renderer.set_hovered_header(Some((
                    WorkspaceFocus::PaneAction(crate::PaneHeaderAction::Close),
                    "p2".into(),
                )));
                let title_tabs = renderer.workspace_title_tabs(scene);
                let pane_tabs = renderer.workspace_pane_tabs(scene);
                let mut hovered = RectangleBatch::new(900, 600);
                renderer.build_workspace(
                    scene,
                    WorkspaceFocus::Terminal,
                    &mut hovered,
                    &[],
                    &title_tabs,
                    &pane_tabs,
                );
                assert_eq!(
                    renderer
                        .text
                        .iter()
                        .filter(|text| {
                            text.top >= scene.header_viewport.top
                                && matches!(text.buffer.lines[0].text(), "□" | "×")
                        })
                        .count(),
                    2,
                    "only the selected pane emits button glyphs"
                );
                renderer.build_header_tooltip(scene, &mut hovered);
                assert_eq!(renderer.text_overlay.is_some(), visible);
                if !visible {
                    renderer.text.clear();
                    renderer.set_hovered_header(None);
                    let mut resting = RectangleBatch::new(900, 600);
                    renderer.build_workspace(
                        scene,
                        WorkspaceFocus::Terminal,
                        &mut resting,
                        &[],
                        &title_tabs,
                        &pane_tabs,
                    );
                    assert_eq!(
                        hovered.bytes, resting.bytes,
                        "a hidden button retains neither hover fill nor tooltip"
                    );
                }
            }
        }
        renderer.pane_frames = false;
        renderer.set_hovered_header(None);
        renderer.set_scrollback_label(Some("↓ 240 rows".into()));
        renderer.rebuild_if_needed(
            None,
            None,
            0.0,
            Some(&workspace),
            &[],
            None,
            WorkspaceFocus::Terminal,
            "",
            false,
            "",
            2,
        );
        let indicator = renderer
            .text
            .iter()
            .find(|text| text.buffer.lines[0].text() == "↓ 240 rows")
            .unwrap();
        let pill = renderer.terminal.scrollback_rect.unwrap();
        assert!(pill.contains(pill.left + 1.0, pill.top + 1.0));
        let pane = workspace.panes.iter().find(|pane| pane.selected).unwrap();
        assert!(
            fit_header_text(
                &mut renderer.fonts.font_system,
                renderer.metrics,
                pane.label(),
                f32::INFINITY
            )
            .1 <= pane.rect.width - renderer.metrics.padding * 2.0,
            "the label fits before reserving the scrollback count"
        );
        assert!(indicator.top >= pane.rect.top);
        assert!(indicator.bottom as f32 <= pane.rect.bottom());
        let pane_text = renderer
            .text
            .iter()
            .find(|text| text.buffer.lines[0].text().starts_with("p2  "))
            .unwrap();
        assert!(pane_text.right <= indicator.bound_left);
        let line = pane_text.buffer.layout_runs().next().unwrap();
        assert!(line.text.ends_with("/gyp_leaf"));
        assert!(
            line.line_w <= (pane_text.right - pane_text.bound_left) as f32,
            "the scrollback count clips the directory leaf"
        );
        renderer.set_scrollback_label(None);
        assert!(renderer.rebuild_if_needed(
            None,
            None,
            0.0,
            Some(&workspace),
            &[],
            None,
            WorkspaceFocus::Terminal,
            "",
            false,
            "",
            2
        ));
        assert!(
            renderer
                .text
                .iter()
                .all(|text| !text.buffer.lines[0].text().starts_with('↓'))
        );
        assert!(renderer.terminal.scrollback_rect.is_none());
        renderer.set_scrollback_label(Some("↓ 18446744073709551615 rows".into()));
        let viewport = SceneRect {
            left: 0.0,
            top: 0.0,
            width: 900.0,
            height: 600.0,
        };
        let mut rectangles = RectangleBatch::new(900, 600);
        assert!(renderer.build_scrollback(viewport, viewport, false, None, &mut rectangles) > 0.0);
        let (first, masks) = renderer.text_overlay.as_ref().unwrap();
        let first = *first;
        let overlay = masks[0];
        assert_eq!(
            renderer.text[first].buffer.lines[0].text(),
            "↓ 18446744073709551615 rows"
        );
        assert!(
            text_areas(&renderer.text[..first], renderer.text_overlay.as_ref()).all(|area| {
                let b = area.bounds;
                b.right <= overlay.left
                    || b.left >= overlay.right
                    || b.bottom <= overlay.top
                    || b.top >= overlay.bottom
            })
        );
        assert_eq!(
            renderer.build_scrollback(viewport, viewport, false, Some(viewport), &mut rectangles),
            0.0,
            "the indicator must yield to an overlapping terminal cursor"
        );
        let narrow = SceneRect {
            width: 40.0,
            ..viewport
        };
        let count = renderer.text.len();
        assert_eq!(
            renderer.build_scrollback(narrow, narrow, false, None, &mut rectangles),
            0.0
        );
        assert_eq!(
            renderer.text.len(),
            count,
            "never clip digits into a different number"
        );
        // Shared popup/sidebar titles use the pane metric and interrupt their top edge.
        snapshot
            .entries
            .push(eon_workspace_protocol::v53::PopupEntry {
                id: "files".into(),
                label: "Files".into(),
                shortcut: eon_workspace_protocol::v53::PopupKey::Bound(
                    eon_workspace_protocol::v53::Shortcut {
                        modifiers: eon_workspace_protocol::v53::ALT,
                        key: "KeyF".into(),
                    },
                ),
            });
        snapshot.tabs[1]
            .popups
            .push(eon_workspace_protocol::v53::Popup {
                stopped_reason: None,
                catalog_missing: false,
                launch_directory: None,
                saved_label: None,
                id: "u1".into(),
                entry: "files".into(),
                session: "files-session".into(),
                endpoint: b"/tmp/files.sock".to_vec(),
                attention: None,
            });
        snapshot.tabs[1].selected_popup = Some("u1".into());
        renderer.set_scrollback_label(None);
        renderer.set_hovered_header(None);
        renderer.pane_frames = true;
        for scale in [1.0, 1.3] {
            renderer.resize(PhysicalSize::new(1600, 900), scale);
            let workspace = WorkspaceScene::from_snapshot(
                &snapshot,
                PhysicalSize::new(1600, 900),
                renderer.metrics(),
                0.0,
                0.0,
                |_, label| renderer.fit_tab_text(label),
            );
            renderer.text.clear();
            let mut batch = RectangleBatch::new(1600, 900);
            let title_tabs = renderer.workspace_title_tabs(&workspace);
            let pane_tabs = renderer.workspace_pane_tabs(&workspace);
            renderer.build_workspace(
                &workspace,
                WorkspaceFocus::Terminal,
                &mut batch,
                &[],
                &title_tabs,
                &pane_tabs,
            );
            let title = chrome_title_metrics(renderer.metrics);
            for (name, card) in [
                ("Agents", workspace.sidebar().unwrap()),
                (
                    "Files",
                    crate::scene::popup_card_rect(workspace.chrome, renderer.metrics),
                ),
            ] {
                let text = renderer
                    .text
                    .iter()
                    .find(|text| text.buffer.lines[0].text() == name)
                    .unwrap();
                assert_eq!(text.left, card.left + renderer.metrics.padding);
                assert!(
                    (text.top + title.text_height / 2.0 - card.top).abs() < 1.0,
                    "title is not in its border"
                );
                assert_eq!(text.buffer.metrics().font_size, title.font_size);
                assert_eq!(text.buffer.metrics().line_height, title.line_height);
                let line = text.buffer.layout_runs().next().unwrap();
                for glyph in line.glyphs {
                    let physical = glyph.physical((text.left, text.top), 1.0);
                    let Some(ink) = renderer
                        .swash_cache
                        .get_image(&mut renderer.fonts.font_system, physical.cache_key)
                        .as_ref()
                    else {
                        continue;
                    };
                    let top = line.line_y.round() as i32 + physical.y - ink.placement.top;
                    assert!(
                        top >= text.bound_top && top + ink.placement.height as i32 <= text.bottom,
                        "{name} descender clipped"
                    );
                }
                let x = text.left + line.line_w / 2.0;
                assert!(
                    !quad_chunks(&batch.bytes).iter().any(|quad| {
                        let value = |vertex: usize, component: usize| {
                            let offset = vertex * 24 + component * 4;
                            f32::from_ne_bytes(quad[offset..offset + 4].try_into().unwrap())
                        };
                        SceneRect {
                            left: (value(0, 0) + 1.0) * 800.0,
                            top: (1.0 - value(0, 1)) * 450.0,
                            width: (value(2, 0) - value(0, 0)) * 800.0,
                            height: (value(0, 1) - value(2, 1)) * 450.0,
                        }
                        .contains(x, card.top + 0.5)
                    }),
                    "{name} border crosses its label"
                );
            }
        }
        // Popup text must stay clear of its marker, including RTL and zero-width lines.
        use eon_workspace_protocol::v53::{
            Attention, AttentionRecord, Popup, PopupEntry, PopupKey,
        };
        let attention = Attention {
            state: AttentionState::NeedsInput,
            record: Some(AttentionRecord {
                kind: None,
                progress: None,
                app: "codex".into(),
                name: String::new(),
                title: "Long popup agent title ".repeat(20),
                message: "Long question ".repeat(20),
                changed_at: 1,
                stale: true,
                others: 2,
            }),
        };
        snapshot.entries.push(PopupEntry {
            id: "agent".into(),
            label: "חלון ".repeat(40),
            shortcut: PopupKey::Unbound,
        });
        snapshot.tabs[1].popups.push(Popup {
            stopped_reason: None,
            catalog_missing: false,
            launch_directory: None,
            saved_label: None,
            id: "u2".into(),
            entry: "agent".into(),
            session: "popup".into(),
            endpoint: b"/tmp/popup.sock".to_vec(),
            attention: Some(attention),
        });
        snapshot.tabs[1].attention_rollup = Some(AttentionState::NeedsInput);
        let workspace = WorkspaceScene::from_snapshot(
            &snapshot,
            PhysicalSize::new(1600, 900),
            renderer.metrics(),
            0.0,
            0.0,
            |_, label| renderer.fit_tab_text(label),
        );
        let row = workspace.sidebar_row("u2").unwrap();
        let marker = row.popup_marker.unwrap();
        for width in [0.0, 1.0, row.text_right - row.text_left] {
            let mut row = row.clone();
            row.text_left = row.text_right - width;
            renderer.text.clear();
            renderer.push_attention_row(
                &row,
                workspace.sidebar_list,
                false,
                Backing::card(palette::DARK.terminal_fallback, 0.8, true),
                &mut RectangleBatch::new(1600, 900),
            );
            let lines: Vec<_> = renderer
                .text
                .iter()
                .filter(|text| text.custom_glyph.is_none())
                .collect();
            if width == 0.0 {
                assert!(lines.is_empty());
            } else {
                assert_eq!(lines.len(), 3);
                for text in lines {
                    assert!(text.right as f32 <= row.text_right.ceil());
                    assert!((text.right as f32) < marker.left);
                    assert_eq!(text.buffer.layout_runs().count(), 1);
                }
            }
        }
        assert_reading_alignment(&mut renderer);
        assert_chrome_text(&mut renderer);
    }

    /// Tab and workspace chip labels and bottom-bar hint text with descenders, shaped in Eon's
    /// packaged Open Sans and in DejaVu Sans (whose ascent and descent, 1.164 em, exceed a
    /// terminal line of 1 em and nearly fill the default 1.125 em): their ink lies inside their
    /// clip bounds, drawn where their terminal-height line always drew it. In a chip shorter than
    /// the face, the line lifts by whole pixels to keep the descenders inside.
    #[test]
    fn chip_label_descenders_stay_inside_their_clip_and_chip() {
        use eon_workspace_protocol::v53::{
            Column, Pane, PopupGeometry, Sidebar, Snapshot, Tab, WorkspaceInfo,
        };

        let font = std::env::var_os("EON_VENUS_TEST_SANS_FONT")
            .expect("EON_VENUS_TEST_SANS_FONT names Eon's packaged Open Sans; run in nix develop");
        let tab = |index: usize, directory: &str| Tab {
            inert: false,
            id: format!("t{index}"),
            directory: directory.as_bytes().to_vec(),
            pending: false,
            selected_pane: Some(format!("p{index}")),
            selected_popup: None,
            columns: vec![Column {
                panes: vec![Pane {
                    stopped_reason: None,
                    label: format!("p{index}"),
                    pinned_name: None,
                    tag: None,
                    id: format!("p{index}"),
                    session: format!("s{index}"),
                    endpoint: format!("/tmp/s{index}.sock").into_bytes(),
                    live: true,
                    attention: None,
                }],
                expanded: format!("p{index}"),
            }],
            popups: Vec::new(),
            attention_rollup: None,
        };
        let snapshot = Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: crate::fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: Some("gpy-jq".into()),
                tab_count: 2,
                attention: None,
                recency: 0,
            }],
            active_tab: "t2".into(),
            tabs: vec![tab(1, "/tmp/eon"), tab(2, "/tmp/rota-gtp")],
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: Sidebar::Closed,
            attention_queue: Vec::new(),
        };
        for ui_family in [None, Some("DejaVu Sans")] {
            let setup = |size, line_height| {
                let mut fonts = FontSetup::new(&FontSettings {
                    ui_family: ui_family.map(str::to_owned),
                    size,
                    line_height,
                    ..FontSettings::default()
                })
                .unwrap();
                match ui_family {
                    None => fonts
                        .set_header_font_file(std::path::Path::new(&font))
                        .unwrap(),
                    Some(name) => assert_eq!(fonts.sans_serif_family_name(), Some(name)),
                }
                fonts
            };
            let fam = ui_family.unwrap_or("Open Sans");
            for (line_height, scale) in [
                (1.0, 1.0),
                (1.0, 1.25),
                (1.0, 1.5),
                (1.0, 2.0),
                (1.125, 1.0),
                (1.125, 1.25),
                (1.125, 1.5),
                (1.125, 2.0),
            ] {
                let mut fonts = setup(FontSettings::default().size, line_height);
                let metrics = fonts.metrics(scale);
                let case = format!("{fam} line height {line_height} at scale {scale}");
                let size = PhysicalSize::new((1280.0 * scale) as u32, (800.0 * scale) as u32);
                let width = WorkspaceScene::tab_text_width(size, metrics);
                let workspace = WorkspaceScene::from_snapshot(
                    &snapshot,
                    size,
                    metrics,
                    0.0,
                    0.0,
                    |_, label| fit_header_text(&mut fonts.font_system, metrics, label, width),
                );
                let tab = &workspace.tabs[1];
                assert_eq!(tab.label(), "2  rota-gtp");
                let name = workspace.workspace_label.as_ref().unwrap();
                assert!(name.label.contains("gpy-jq"), "{}", name.label);
                let cell_font =
                    fitted_cell_font(&mut fonts.font_system, metrics, fonts.family, false);
                let line = chrome_title_metrics(metrics).line_height;
                let mut swash_cache = SwashCache::new();
                let mut place = |font_system: &mut FontSystem, text: &str, label: SceneRect| {
                    let mut buffer = shape_styled_text(
                        font_system,
                        metrics,
                        cell_font,
                        text,
                        label.width,
                        line,
                        DrawStyleKind::Status(Wrap::None),
                    );
                    let top =
                        chip_label_top(font_system, &mut swash_cache, &mut buffer, label, line);
                    let ink = drawn_ink(font_system, &buffer, label.left, top);
                    (buffer, top, ink)
                };
                let header_clip = SceneRect {
                    top: workspace.header.top,
                    height: workspace.header.height,
                    ..name.rect
                };
                for (text, slot, clip) in [
                    (tab.label(), tab.rect, workspace.tab_label_clip),
                    (name.label.as_str(), name.rect, header_clip),
                ] {
                    let label = chip_label_box(&workspace, slot, metrics);
                    let (buffer, top, ink) = place(&mut fonts.font_system, text, label);
                    let bounds = chip_label_bounds(label, clip).unwrap();
                    assert!(
                        ink.1 >= bounds.top && ink.3 <= bounds.bottom,
                        "{text} at {case}: ink rows {}..{} leave the clip rows {}..{}",
                        ink.1,
                        ink.3,
                        bounds.top,
                        bounds.bottom
                    );
                    let pill = workspace.bar_pill_rect(slot, metrics);
                    assert_eq!((label.top, label.height), (pill.top, pill.height));
                    // The label draws where the line centred in the pill always put it, and at 1 em
                    // the descenders reach below that line, the box that used to clip them.
                    let centred = pill.top + (pill.height - line) / 2.0;
                    assert_eq!(top, centred, "{text} at {case}");
                    assert_eq!(
                        ink,
                        drawn_ink(&mut fonts.font_system, &buffer, label.left, centred)
                    );
                    if line_height == 1.0 {
                        assert!(ink.3 as f32 > centred + line, "{text} at {case}");
                    }
                }
                let slot = SceneRect {
                    left: 100.0 * metrics.scale,
                    width: 400.0 * metrics.scale,
                    ..workspace.header
                };
                let visual = workspace.bar_pill_rect(header_item_visual(slot, metrics), metrics);
                let outline_top = visual.bottom().round()
                    - physical_outline_width(tokens::CHIP_OUTLINE_WIDTH, metrics.scale);
                for text in ["100%", "gpy 2h30m/5h 50% old"] {
                    let (_, _, ink) = place(
                        &mut fonts.font_system,
                        text,
                        SceneRect {
                            left: slot.left + metrics.padding,
                            width: slot.width - metrics.padding * 2.0,
                            ..visual
                        },
                    );
                    assert!(
                        ink.3 as f32 <= outline_top,
                        "{text} at {case}: ink bottom {} overlaps outline interior edge {outline_top}",
                        ink.3
                    );
                }
                // Bare hint text in the bottom bar, as Left/Right and its label show in tabs focus.
                let hints = ShortcutHintsScene::new(
                    vec![crate::ShortcutHint {
                        modifiers: String::new(),
                        modifier_names: String::new(),
                        key: "Left/Right".into(),
                        label: "gpy-jq".into(),
                        short: "gpy-jq".into(),
                        description: "gpy-jq".into(),
                        section: crate::HintSection::Actions,
                        accessible_label: "Left/Right gpy-jq".into(),
                        priority: 0,
                    }],
                    size,
                    metrics,
                    None,
                    None,
                    |text| fit_header_text(&mut fonts.font_system, metrics, text, f32::INFINITY).1,
                );
                let piece = &hints.pieces[0];
                for (text, left, width) in [
                    (piece.key.as_str(), piece.rect.left, piece.label_offset),
                    (
                        piece.label.as_str(),
                        piece.rect.left + piece.label_offset,
                        piece.rect.width - piece.label_offset,
                    ),
                ] {
                    let label = hint_label_box(&hints, piece.rect, left, width, metrics);
                    let (_, top, ink) = place(&mut fonts.font_system, text, label);
                    let clip = SceneRect {
                        top: label.top,
                        height: label.height,
                        ..piece.rect
                    };
                    let bounds = chip_label_bounds(label, clip).unwrap();
                    assert!(
                        ink.1 >= bounds.top && ink.3 <= bounds.bottom,
                        "hint {text} at {case}: ink rows {}..{} leave the clip rows {}..{}",
                        ink.1,
                        ink.3,
                        bounds.top,
                        bounds.bottom
                    );
                    assert_eq!(top, piece.rect.top, "hint {text} at {case}");
                    if line_height == 1.0 && text.contains('g') {
                        assert!(ink.3 as f32 > piece.rect.top + line, "hint at {case}");
                    }
                }
                // A chip shorter than the face lifts the line by whole pixels, keeping g and p in.
                let short = SceneRect {
                    height: metrics.font_size.round(),
                    ..chip_label_box(&workspace, tab.rect, metrics)
                };
                let (_, top, ink) = place(&mut fonts.font_system, tab.label(), short);
                let bounds = chip_label_bounds(short, short).unwrap();
                assert!(
                    ink.1 >= bounds.top && ink.3 <= bounds.bottom,
                    "short chip at {case}: ink rows {}..{} leave the clip rows {}..{}",
                    ink.1,
                    ink.3,
                    bounds.top,
                    bounds.bottom
                );
                let centred = short.top + (short.height - line) / 2.0;
                assert!(top != centred && top.fract() == centred.fract(), "{case}");
            }
            // At font size 96, a chip shorter than the face but taller than "É-gp"'s ink keeps both
            // the accent and the descenders; one shorter than that ink keeps the descenders.
            let mut fonts = setup(96.0, 1.0);
            let metrics = fonts.metrics(1.0);
            let cell_font = fitted_cell_font(&mut fonts.font_system, metrics, fonts.family, false);
            let line = metrics.height;
            let mut buffer = shape_styled_text(
                &mut fonts.font_system,
                metrics,
                cell_font,
                "É-gp",
                1000.0,
                line,
                DrawStyleKind::Status(Wrap::None),
            );
            let free = drawn_ink(&mut fonts.font_system, &buffer, 0.0, 0.0);
            let face = buffer.line_layout(&mut fonts.font_system, 0).unwrap()[0].clone();
            let ink_height = (free.3 - free.1) as f32;
            assert!(ink_height + 2.0 < face.max_ascent + face.max_descent);
            let mut swash_cache = SwashCache::new();
            for (height, fits) in [(ink_height + 1.0, true), (ink_height - 6.0, false)] {
                let chip = SceneRect {
                    left: 0.0,
                    top: 50.0,
                    width: 1000.0,
                    height,
                };
                let top = chip_label_top(
                    &mut fonts.font_system,
                    &mut swash_cache,
                    &mut buffer,
                    chip,
                    line,
                );
                let ink = drawn_ink(&mut fonts.font_system, &buffer, 0.0, top);
                let bounds = chip_label_bounds(chip, chip).unwrap();
                assert!(
                    ink.3 <= bounds.bottom && (ink.1 >= bounds.top) == fits,
                    "{fam} É-gp in a {height}-pixel chip: ink rows {}..{}, clip rows {}..{}",
                    ink.1,
                    ink.3,
                    bounds.top,
                    bounds.bottom
                );
            }
        }
        // Long workspace chip with position/count suffix under Open Sans and DejaVu Sans.
        let mut multi = snapshot.clone();
        multi.workspaces[0].name = Some("very-long-workspace-session-name-for-ellipsis-gpy".into());
        multi
            .workspaces
            .extend(["s2", "s3"].map(|id| WorkspaceInfo {
                id: id.into(),
                persistent_id: Some(id.into()),
                name: Some(id.into()),
                ..multi.workspaces[0].clone()
            }));
        for mut fs in test_sans_variants() {
            let (metrics, size) = (CellMetrics::for_scale(1.0), PhysicalSize::new(1280, 800));
            let ws =
                WorkspaceScene::from_snapshot(&multi, size, metrics, 0.0, 0.0, |k, l| match k {
                    crate::HeaderText::After(0, w) => {
                        crate::contour::fit_header_text_after(&mut fs, metrics, l, 0, w)
                    }
                    _ => fit_header_text(&mut fs, metrics, l, f32::INFINITY),
                });
            let chip = ws.workspace_label.as_ref().unwrap();
            let measured = fit_header_text(&mut fs, metrics, &chip.label, f32::INFINITY).1;
            assert!(chip.label.contains('…') && chip.label.ends_with(" 1/3"));
            assert!(
                measured <= chip.rect.width - metrics.padding * 2.0 + 1.0
                    && chip.rect.width
                        <= WorkspaceScene::tab_text_width(size, metrics)
                            + metrics.padding * 2.0
                            + 1.0
            );
        }
    }

    #[test]
    fn quota_bar_dot_and_accessibility_hold_reanchor_through_blip_at_1280x800() {
        use crate::{BarItem, EonBar, HeaderText, WorkspaceModel};
        use CodexQuotaState::{Blocked, Fresh};
        use eon_workspace_protocol::v53::{CodexQuota, CodexQuotaState, QuotaWindow, Response};
        let sz = PhysicalSize::new(1280, 800);
        let mut r = chrome_renderer((1280, 800), 1.0);
        let m = r.metrics();
        let (t0, t1, r_old, r_mv) = (8_000_000, 8_000_600, 8_259_200, 8_432_000);
        let push =
            |model: &mut WorkspaceModel, obs: Option<u64>, st, win: Option<(u8, Option<u64>)>| {
                let mut s = popup_sidebar_snapshot();
                let w = win.map(|(remaining_percent, resets_at)| QuotaWindow {
                    duration_minutes: 10_080,
                    remaining_percent,
                    resets_at,
                    scope: None,
                });
                s.codex_quota = obs.map(|observed_at| CodexQuota {
                    state: st,
                    observed_at,
                    windows: w.into_iter().collect(),
                });
                model.apply(Response::Snapshot(s));
            };
        let mut model = WorkspaceModel::default();
        for (obs, st, win) in [
            (Some(t0), Fresh, Some((60, Some(r_old)))),
            (Some(t1), Fresh, Some((60, Some(r_mv)))),
            (Some(t1 + 600), Blocked, None),
            (None, Fresh, None),
            (Some(t1 + 1_200), Fresh, Some((60, None))),
        ] {
            push(&mut model, obs, st, win);
        }
        let items = [BarItem::CodexQuota7d];
        let tf = WorkspaceFocus::Terminal;
        for (obs, rem, crit) in [(t1 + 3 * 3600, 55, false), (t1 + 5 * 3600, 50, true)] {
            push(&mut model, Some(obs), Fresh, Some((rem, Some(r_mv))));
            let bar = EonBar {
                items: &items,
                quota_pace: Some(model.quota_pace()),
                ..EonBar::default()
            };
            let snap = model.snapshot().unwrap();
            let measure = |k: HeaderText<'_>, t: &str| {
                if k == HeaderText::Fact {
                    r.measure_header_text(t)
                } else {
                    r.fit_tab_text(t)
                }
            };
            let ws =
                WorkspaceScene::from_snapshot_with_bar(snap, bar, sz, m, 0.0, 0.0, measure, None);
            r.text.clear();
            r.text_overlay = None;
            let (tt, pt) = (r.workspace_title_tabs(&ws), r.workspace_pane_tabs(&ws));
            let mut rects = RectangleBatch::new(1280, 800);
            r.build_workspace(&ws, tf, &mut rects, &[], &tt, &pt);
            let q = &ws.quotas[0];
            let mut texts = r.text.iter();
            let lbl = texts
                .find(|t| t.buffer.lines.first().is_some_and(|l| l.text() == q.label))
                .unwrap();
            let ink = drawn_ink(&mut r.fonts.font_system, &lbl.buffer, lbl.left, lbl.top);
            let left = (q.rect.right() - m.padding - 6.0).round();
            let top = ((ink.1 + ink.3) as f32 / 2.0 - 3.0).round();
            let vis = ws.bar_pill_rect(header_item_visual(q.rect, m), m);
            let col = if crit {
                palette::DARK.load_critical
            } else {
                palette::DARK.secondary_text
            };
            let dot_r = SceneRect {
                left,
                top,
                width: 6.0,
                height: 6.0,
            };
            let dot = Some((dot_r, col));
            assert!(chip_surface_matches(&rects, vis, dot, !crit, crit, m));
            r.set_quota_hovered(Some(0));
            r.build_header_tooltip(&ws, &mut rects);
            let lines = &r.text[r.text_overlay.as_ref().unwrap().0].buffer.lines;
            let tip: Vec<_> = lines.iter().map(|l| l.text()).collect();
            assert_eq!(tip.join("\n"), q.tooltip);
            let mut a11y = crate::accessibility::Snapshot::rune(false);
            let tree = a11y.rune_update(Some(&ws), None, None, None, Some(tf), None, sz, m);
            let want_lbl = Some(&*q.accessible_label);
            let (_, n) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.value() == want_lbl)
                .unwrap();
            assert_eq!(n.description(), Some(&*q.description));
            let want = if crit {
                "runs out about 3d18h before reset"
            } else {
                "too early to judge pace"
            };
            for text in [&q.tooltip, &q.description] {
                assert!(text.to_lowercase().contains(want), "{text}");
            }
        }
    }
}
