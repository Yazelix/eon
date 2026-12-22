//! Canonical frames and vertical previews read from libghostty.

use crate::errno;
use libghostty_vt::{
    Error as GhosttyError, RenderState, Terminal,
    color::Rgb as RgbColor,
    fmt::{Format, Formatter},
    grid_ref::GridRef,
    kitty::graphics::{Graphics as Storage, Image, ImageFormat},
    point::{Coordinate, Point, Space},
    render::{
        CellIterator, ImageIterator, ImageLayer as GhosttyImageLayer, ImageProtocol, RowIterator,
        Snapshot,
    },
    screen::{CellContentTag, CellWide as GhosttyCellWidth, Screen as GhosttyScreen},
    selection::{Order, Selection},
    style::{Style, StyleColor as GhosttyStyleColor, Underline as GhosttyUnderline},
    terminal::CursorStyle as GhosttyCursorShape,
};
use orbit_protocol::{
    Capabilities, Cell as ProtocolCell, CellStyle, CellWidth, Colors, Cursor, CursorShape,
    CursorViewport, Dimensions, FRAME_BUDGET_BYTES, Frame, FrameSize, Graphics, ImageLayer,
    MAX_CELLS, MAX_FRAME_RESOURCES, MAX_PLACEMENTS, Placement, PlacementState, Rgb, Row,
    Screen as ProtocolScreen, ScrollPosition, SourceRect, StyleColor, Underline,
    session::{PixelFormat, PreviewOutcome, ResourceAnnounce, VerticalDirection},
};
use std::{
    collections::{BTreeMap, HashMap},
    io::{self},
};

pub(crate) const SCROLLBACK_BUDGET_BYTES: usize = 16 * 1024 * 1024;

/// The Kitty graphics Unicode placeholder, which ORB-C16 frames carry blank.
const PLACEHOLDER: char = '\u{10EEEE}';

/// The most resources announced and not retired per attachment (ORB-C16).
const MAX_UNRETIRED: usize = 1024;

pub(crate) struct FrameExtractor {
    state: RenderState<'static>,
    rows: RowIterator<'static>,
    cells: CellIterator<'static>,
    images: ImageIterator<'static>,
    /// ORB-C16's internal switch: frames carry graphics state and blank
    /// placeholder cells.
    graphics: bool,
    /// The last frame extraction's serial; each extraction takes the next.
    serial: u64,
    resources: Resources,
    /// What the selection below the viewport holds; PTY output clears it.
    pub(crate) below: Option<((u32, Coordinate, u16), Below)>,
}

/// What the selection below the viewport holds, as the copy's formatter reads
/// it, keyed in the cache by its first row, the selection's last cell and the
/// column count (ORB-C9).
#[derive(Clone, Copy, Default)]
pub(crate) struct Below {
    /// Kept text follows.
    text: bool,
    /// Kept text follows on the bottom row's line, before a hard break.
    kept: bool,
    /// Kept text follows on the bottom row's logical line, on the copy's first
    /// line of text below, past only empty rows: where the copy writes the
    /// bottom row's unwritten cells as spaces.
    carry: bool,
}

/// The rows in the first chunk the copy's formatter reads below the viewport;
/// each later chunk doubles (ORB-C9).
const PROBE_ROWS: u32 = 64;

/// The current attachment's resources (ORB-C16).
struct Resources {
    /// The number the next new resource takes.
    next: u64,
    /// Numbers by libghostty image generation, which no other image, screen
    /// or terminal reuses: the resources the last frame referenced and the
    /// started ones not retired. A resource that leaves the frames before it
    /// starts is skipped and takes a fresh number when referenced again.
    numbers: HashMap<u64, u64>,
    /// The started resources not retired, by number.
    started: BTreeMap<u64, Started>,
    /// The last extraction's pending references that have not started,
    /// lowest number first; they become the candidates if its frame is
    /// queued.
    extracted: Vec<Candidate>,
    /// The last queued frame's pending references that have not started,
    /// which Bend's `Transfer` starts in number order.
    candidates: Vec<Candidate>,
    /// Whether a resource's last chunk was written since the last report.
    delivered: bool,
    /// Whether Bend has not heard of new candidates, a delivery, a start
    /// that left candidates, or a retirement.
    changed: bool,
    /// The plane last reported to Bend.
    reported: Plane,
}

/// A resource a queued frame references: its number, generation and Kitty
/// image id.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Candidate {
    number: u64,
    generation: u64,
    image: u32,
}

/// A resource whose announcement was queued.
struct Started {
    generation: u64,
    image: u32,
    /// The screen whose storage it was copied from.
    alternate: bool,
    /// Whether its last chunk was written.
    delivered: bool,
    /// The serial of the first extraction that found it gone from its
    /// screen's storage.
    gone_after: Option<u64>,
}

/// The resource plane as fact `Resources` reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plane {
    pub(crate) delivered: bool,
    pub(crate) idle: bool,
    pub(crate) capped: bool,
    pub(crate) due: bool,
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            next: 0,
            numbers: HashMap::new(),
            started: BTreeMap::new(),
            extracted: Vec::new(),
            candidates: Vec::new(),
            delivered: false,
            changed: false,
            // A new attachment has nothing in transfer, started or due.
            reported: Plane {
                delivered: false,
                idle: true,
                capped: false,
                due: false,
            },
        }
    }
}

impl Resources {
    /// The started resources whose retirement is due: gone after a frame
    /// serial that has been written, and not still queueing chunks.
    fn due(&self, written: u64, transferring: Option<u64>) -> impl Iterator<Item = u64> + '_ {
        self.started.iter().filter_map(move |(&number, started)| {
            (started.gone_after.is_some_and(|serial| serial <= written)
                && transferring != Some(number))
            .then_some(number)
        })
    }
}

impl FrameExtractor {
    pub(crate) fn new(graphics: bool) -> io::Result<Self> {
        Ok(Self {
            state: RenderState::new().map_err(|_| errno(libc::EIO))?,
            rows: RowIterator::new().map_err(|_| errno(libc::EIO))?,
            cells: CellIterator::new().map_err(|_| errno(libc::EIO))?,
            images: ImageIterator::new().map_err(|_| errno(libc::EIO))?,
            graphics,
            serial: 0,
            resources: Resources::default(),
            below: None,
        })
    }

    /// Starts a new attachment, which has no resources yet.
    pub(crate) fn attach(&mut self) {
        self.resources = Resources::default();
    }

    /// The last frame extraction's serial.
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// The last extraction's frame was queued for the client: its pending
    /// references that have not started replace the candidates.
    pub(crate) fn queued(&mut self) {
        let resources = &mut self.resources;
        let extracted = std::mem::take(&mut resources.extracted);
        resources.changed |= !extracted.is_empty() && extracted != resources.candidates;
        resources.candidates = extracted;
    }

    /// Starts the lowest-numbered candidate that a current frame still
    /// numbers and storage still holds at its generation with its pixels:
    /// copies them and returns its announcement. A candidate whose copy fails
    /// starts nothing and loses its number, so a later frame gives it a
    /// fresh one.
    /// `retiring` counts the retirements queued but not yet written, whose
    /// resources still count toward the cap.
    pub(crate) fn start(
        &mut self,
        terminal: &Terminal<'static, '_>,
        retiring: usize,
    ) -> io::Result<Option<(ResourceAnnounce, Vec<u8>)>> {
        let alternate = matches!(
            terminal.active_screen().map_err(|_| errno(libc::EIO))?,
            GhosttyScreen::Alternate
        );
        let storage = terminal.kitty_graphics().map_err(|_| errno(libc::EIO))?;
        let resources = &mut self.resources;
        if resources.started.len() + retiring >= MAX_UNRETIRED {
            return Err(errno(libc::EPROTO));
        }
        while !resources.candidates.is_empty() {
            let candidate = resources.candidates.remove(0);
            let current = resources.numbers.get(&candidate.generation) == Some(&candidate.number)
                && !resources.started.contains_key(&candidate.number);
            if !current {
                continue;
            }
            if let Some(copied) = copy(&storage, candidate)? {
                resources.started.insert(
                    candidate.number,
                    Started {
                        generation: candidate.generation,
                        image: candidate.image,
                        alternate,
                        delivered: false,
                        gone_after: None,
                    },
                );
                resources.changed |= !resources.candidates.is_empty();
                return Ok(Some(copied));
            }
            resources.numbers.remove(&candidate.generation);
        }
        Ok(None)
    }

    /// A resource's last chunk was written.
    pub(crate) fn delivered(&mut self, resource: u64) {
        if let Some(started) = self.resources.started.get_mut(&resource) {
            started.delivered = true;
            self.resources.delivered = true;
            self.resources.changed = true;
        }
    }

    /// Forgets the resources whose retirement is due, given the highest
    /// frame serial written and the resource still queueing chunks, and
    /// returns them for their retirements.
    pub(crate) fn retire(&mut self, written: u64, transferring: Option<u64>) -> Vec<u64> {
        let resources = &mut self.resources;
        let due: Vec<_> = resources.due(written, transferring).collect();
        for number in &due {
            if let Some(started) = resources.started.remove(number) {
                resources.numbers.remove(&started.generation);
            }
        }
        resources.changed |= !due.is_empty();
        due
    }

    /// The plane to report to Bend while the switch is on and it changed
    /// since the last report: new candidates, a delivery, a start that left
    /// candidates, a retirement, or a change in whether a resource may start
    /// (`room`), the cap is reached or a retirement is due. A resource counts
    /// toward the cap until its retirement is written, so `retiring` counts
    /// the retirements queued but not yet written.
    pub(crate) fn plane(
        &mut self,
        written: u64,
        transferring: Option<u64>,
        room: bool,
        retiring: usize,
    ) -> Option<Plane> {
        let resources = &mut self.resources;
        let plane = Plane {
            delivered: resources.delivered,
            idle: room,
            capped: resources.started.len() + retiring >= MAX_UNRETIRED,
            due: resources.due(written, transferring).next().is_some(),
        };
        let quiet = Plane {
            delivered: false,
            ..plane
        };
        if !self.graphics || !resources.changed && quiet == resources.reported {
            return None;
        }
        resources.delivered = false;
        resources.changed = false;
        resources.reported = quiet;
        Some(plane)
    }

    pub(crate) fn frame(
        &mut self,
        revision: u64,
        terminal: &Terminal<'static, '_>,
    ) -> io::Result<Frame> {
        self.frame_within(revision, terminal, FRAME_BUDGET_BYTES)
    }

    /// A frame that fits `budget` bytes: every cell's first codepoint, then
    /// full cell text and then links in reading order while they fit. From
    /// the first cell whose text does not fit, cells keep only their first
    /// codepoint, and from the first link that does not fit, cells have no
    /// link. A program's output never ends its terminal (ORB-C6).
    fn frame_within(
        &mut self,
        revision: u64,
        terminal: &Terminal<'static, '_>,
        budget: usize,
    ) -> io::Result<Frame> {
        self.serial += 1;
        let snapshot = self.state.update(terminal).map_err(|_| errno(libc::EIO))?;
        let cols = snapshot.cols().map_err(|_| errno(libc::EIO))?;
        let rows = snapshot.rows().map_err(|_| errno(libc::EIO))?;
        if usize::from(cols) * usize::from(rows) > MAX_CELLS {
            return Err(errno(libc::EOVERFLOW));
        }

        let colors = snapshot.colors().map_err(|_| errno(libc::EIO))?;
        let screen = match terminal.active_screen().map_err(|_| errno(libc::EIO))? {
            GhosttyScreen::Primary => ProtocolScreen::Primary,
            GhosttyScreen::Alternate => ProtocolScreen::Alternate,
        };
        let scrollbar = terminal.scrollbar().map_err(|_| errno(libc::EIO))?;
        if scrollbar.len != u64::from(rows) {
            return Err(errno(libc::EPROTO));
        }
        let history_rows = scrollbar
            .total
            .checked_sub(scrollbar.len)
            .ok_or_else(|| errno(libc::EPROTO))?;
        let cursor = Cursor {
            visible: snapshot.cursor_visible().map_err(|_| errno(libc::EIO))?,
            blinking: snapshot.cursor_blinking().map_err(|_| errno(libc::EIO))?,
            password_input: snapshot
                .cursor_password_input()
                .map_err(|_| errno(libc::EIO))?,
            shape: cursor_shape(
                snapshot
                    .cursor_visual_style()
                    .map_err(|_| errno(libc::EIO))?,
            )?,
            viewport: snapshot
                .cursor_viewport()
                .map_err(|_| errno(libc::EIO))?
                .map(|cursor| CursorViewport {
                    x: cursor.x,
                    y: cursor.y,
                    at_wide_tail: cursor.at_wide_tail,
                }),
        };
        let (title, working_directory) = title_and_directory(terminal);
        let size = FrameSize::new(
            title,
            working_directory,
            colors.cursor.is_some(),
            cursor.viewport.is_some(),
        )
        .map_err(|_| errno(libc::EOVERFLOW))?;
        let mut fit = CellBudget::new(size, budget);
        let title = title.to_owned();
        let working_directory = working_directory.to_owned();
        let mut row_iter = self.rows.update(&snapshot).map_err(|_| errno(libc::EIO))?;
        let mut text = String::new();
        let mut frame_rows = Vec::with_capacity(usize::from(rows));
        let mut marks = Vec::new();
        for y in 0..rows {
            fit.size.add_row().map_err(|_| errno(libc::EOVERFLOW))?;
            let row = row_iter.next().ok_or_else(|| errno(libc::EPROTO))?;
            // Ghostty can clear this row's continuation without marking it dirty
            // when the previous row unwraps, leaving the render snapshot stale.
            let at = Point::Viewport(Coordinate { x: 0, y: y.into() });
            let raw_row = terminal
                .grid_ref(at)
                .and_then(|r| r.row())
                .map_err(|_| errno(libc::EIO))?;
            let range = row.selection().map_err(|_| errno(libc::EIO))?;
            let (mut last_written, mut last_kept) = (None, None);
            let mut cell_iter = self.cells.update(row).map_err(|_| errno(libc::EIO))?;
            let mut frame_cells = Vec::with_capacity(usize::from(cols));
            for x in 0..cols {
                let cell = cell_iter.next().ok_or_else(|| errno(libc::EPROTO))?;
                let raw_cell = cell.raw_cell().map_err(|_| errno(libc::EIO))?;
                let mut style = cell.style().map_err(|_| errno(libc::EIO))?;
                if let Some(background) = cell.bg_color().map_err(|_| errno(libc::EIO))? {
                    style.bg_color = GhosttyStyleColor::Rgb(background);
                }
                let grapheme_count = cell.graphemes_len().map_err(|_| errno(libc::EIO))?;
                if grapheme_count as usize > FRAME_BUDGET_BYTES / size_of::<char>() {
                    return Err(errno(libc::EOVERFLOW));
                }
                text.clear();
                cell.graphemes_utf8(&mut text)
                    .map_err(|_| errno(libc::EOVERFLOW))?;
                // The copy trims only spaces, so it keeps a combining mark on
                // one, and it keeps a placeholder's text, which the frame clears.
                if range.is_some_and(|r| (r.start_x..=r.end_x).contains(&x)) && !text.is_empty() {
                    last_written = Some(x);
                    last_kept = text.contains(|c| c != ' ').then_some(x).or(last_kept);
                }
                let placeholder = self.graphics && text.starts_with(PLACEHOLDER);
                if placeholder {
                    text.clear();
                }
                let hyperlink = fit.cell(&mut text, || {
                    if !placeholder && raw_cell.has_hyperlink().map_err(|_| errno(libc::EIO))? {
                        let at = Point::Viewport(Coordinate { x, y: u32::from(y) });
                        hyperlink_uri(&terminal.grid_ref(at).map_err(|_| errno(libc::EIO))?)
                    } else {
                        Ok(String::new())
                    }
                })?;
                let style = cell_style(
                    style,
                    raw_cell.is_protected().map_err(|_| errno(libc::EIO))?,
                )?;
                frame_cells.push(ProtocolCell {
                    width: cell_width(raw_cell.wide().map_err(|_| errno(libc::EIO))?),
                    style: if placeholder { blank(style) } else { style },
                    text: text.clone(),
                    hyperlink,
                });
            }
            if cell_iter.next().is_some() {
                return Err(errno(libc::EPROTO));
            }
            frame_rows.push(Row {
                wrapped: raw_row.is_wrapped().map_err(|_| errno(libc::EIO))?,
                wrap_continuation: raw_row
                    .is_wrap_continuation()
                    .map_err(|_| errno(libc::EIO))?,
                cells: frame_cells,
            });
            marks.push(range.map(|r| (r.start_x, r.end_x, last_written, last_kept)));
        }
        if row_iter.next().is_some() {
            return Err(errno(libc::EPROTO));
        }
        let top =
            u32::try_from(scrollbar.offset + scrollbar.len).map_err(|_| errno(libc::EOVERFLOW))?;
        mark(
            &mut frame_rows,
            &marks,
            below(&mut self.below, terminal, top, cols),
        );
        fit.settle(&mut frame_rows);
        let graphics = if self.graphics {
            Some(graphics(
                &mut self.images,
                &mut self.resources,
                &snapshot,
                terminal,
                self.serial,
            )?)
        } else {
            None
        };
        Ok(Frame {
            revision,
            dimensions: Dimensions { cols, rows },
            screen,
            title,
            working_directory,
            capabilities: Capabilities { hyperlinks: true },
            colors: Colors {
                background: rgb(colors.background),
                foreground: rgb(colors.foreground),
                cursor: colors.cursor.map(rgb),
                palette: colors.palette.map(rgb),
            },
            cursor,
            scroll_position: ScrollPosition {
                rows_from_live: history_rows
                    .checked_sub(scrollbar.offset)
                    .ok_or_else(|| errno(libc::EPROTO))?,
                history_rows,
            },
            rows: frame_rows,
            graphics,
        })
    }
}

impl FrameExtractor {
    /// One canonical row from libghostty's screen coordinates, for history
    /// beyond the viewport, its cells counted against `fit`.
    fn row(
        &self,
        terminal: &Terminal<'static, '_>,
        screen_y: u32,
        cols: u16,
        fit: &mut CellBudget,
    ) -> io::Result<Row> {
        let at = |x| {
            terminal
                .grid_ref(Point::Screen(Coordinate { x, y: screen_y }))
                .map_err(|_| errno(libc::EIO))
        };
        let raw_row = at(0)?.row().map_err(|_| errno(libc::EIO))?;
        let palette = terminal.color_palette().map_err(|_| errno(libc::EIO))?;
        fit.size.add_row().map_err(|_| errno(libc::EOVERFLOW))?;
        let mut chars = vec!['\0'; 8];
        let mut text = String::new();
        let mut cells = Vec::with_capacity(usize::from(cols));
        for x in 0..cols {
            let reference = at(x)?;
            let raw_cell = reference.cell().map_err(|_| errno(libc::EIO))?;
            let mut style = reference.style().map_err(|_| errno(libc::EIO))?;
            style.bg_color = match raw_cell.content_tag().map_err(|_| errno(libc::EIO))? {
                CellContentTag::BgColorPalette => GhosttyStyleColor::Rgb(
                    palette.get(raw_cell.bg_color_palette().map_err(|_| errno(libc::EIO))?),
                ),
                CellContentTag::BgColorRgb => {
                    GhosttyStyleColor::Rgb(raw_cell.bg_color_rgb().map_err(|_| errno(libc::EIO))?)
                }
                CellContentTag::Codepoint | CellContentTag::CodepointGrapheme => {
                    match style.bg_color {
                        GhosttyStyleColor::Palette(index) => {
                            GhosttyStyleColor::Rgb(palette.get(index))
                        }
                        background => background,
                    }
                }
            };
            let length = match reference.graphemes(&mut chars) {
                Ok(length) => length,
                Err(GhosttyError::OutOfSpace { required })
                    if required <= FRAME_BUDGET_BYTES / size_of::<char>() =>
                {
                    chars.resize(required, '\0');
                    reference
                        .graphemes(&mut chars)
                        .map_err(|_| errno(libc::EIO))?
                }
                Err(GhosttyError::OutOfSpace { .. }) => return Err(errno(libc::EOVERFLOW)),
                Err(_) => return Err(errno(libc::EIO)),
            };
            let style = cell_style(
                style,
                raw_cell.is_protected().map_err(|_| errno(libc::EIO))?,
            )?;
            let placeholder = self.graphics && chars[..length].first() == Some(&PLACEHOLDER);
            text.clear();
            if !placeholder {
                text.extend(&chars[..length]);
            }
            let hyperlink = fit.cell(&mut text, || {
                if !placeholder && raw_cell.has_hyperlink().map_err(|_| errno(libc::EIO))? {
                    hyperlink_uri(&reference)
                } else {
                    Ok(String::new())
                }
            })?;
            cells.push(ProtocolCell {
                width: cell_width(raw_cell.wide().map_err(|_| errno(libc::EIO))?),
                style: if placeholder { blank(style) } else { style },
                text: text.clone(),
                hyperlink,
            });
        }
        Ok(Row {
            wrapped: raw_row.is_wrapped().map_err(|_| errno(libc::EIO))?,
            wrap_continuation: raw_row
                .is_wrap_continuation()
                .map_err(|_| errno(libc::EIO))?,
            cells,
        })
    }
}

/// ORB-C6's frame budget over cells in reading order. Each cell reserves its
/// first codepoint and an empty link, so its other codepoints and its link
/// add only their bytes, and later cells only shrink the room.
struct CellBudget {
    size: FrameSize,
    budget: usize,
    text: usize,
    links: usize,
}

impl CellBudget {
    fn new(size: FrameSize, budget: usize) -> Self {
        Self {
            size,
            budget,
            text: 0,
            links: 0,
        }
    }

    /// A preview's budget: the row codec bounds its rows alone by the frame
    /// budget, so the empty header that `FrameSize::new` counts is added back.
    fn preview() -> io::Result<Self> {
        let size = FrameSize::new("", "", false, false).map_err(|_| errno(libc::EOVERFLOW))?;
        Ok(Self::new(size, FRAME_BUDGET_BYTES + size.bytes()))
    }

    /// Reserves one cell, cutting `text` to its first codepoint once the text
    /// read passes the budget, and reads its link only while the links fit.
    fn cell(
        &mut self,
        text: &mut String,
        link: impl FnOnce() -> io::Result<String>,
    ) -> io::Result<String> {
        let base = first_codepoint_len(text);
        self.size
            .add_cell(&text[..base], "")
            .map_err(|_| errno(libc::EOVERFLOW))?;
        self.text += text.len() - base;
        if self.size.bytes() + self.text > self.budget {
            text.truncate(base);
        }
        if self.size.bytes() + self.links > self.budget {
            return Ok(String::new());
        }
        let link = link()?;
        self.links += link.len();
        Ok(link)
    }

    /// Keeps full text, then links, in reading order while they fit; from the
    /// first that does not, cells keep their first codepoint and no link.
    fn settle(&self, rows: &mut [Row]) {
        let (mut text, mut links, mut bytes) = (0, 0, self.size.bytes());
        for cell in rows.iter_mut().flat_map(|row| &mut row.cells) {
            let base = first_codepoint_len(&cell.text);
            text += cell.text.len() - base;
            if self.size.bytes() + text <= self.budget {
                bytes = self.size.bytes() + text;
            } else {
                cell.text.truncate(base);
            }
        }
        for cell in rows.iter_mut().flat_map(|row| &mut row.cells) {
            links += cell.hyperlink.len();
            if bytes + links > self.budget {
                cell.hyperlink.clear();
            }
        }
    }
}

/// The terminal's title and working directory, each empty when libghostty
/// cannot read it or it is not UTF-8: an OSC 7 directory can be invalid UTF-8,
/// and so is a title cut inside a character at libghostty's 1024 bytes. A
/// program's bad metadata never ends its terminal.
pub(crate) fn title_and_directory<'a>(terminal: &'a Terminal<'static, '_>) -> (&'a str, &'a str) {
    let text = |bytes: libghostty_vt::error::Result<&'a [u8]>| {
        std::str::from_utf8(bytes.unwrap_or_default()).unwrap_or_default()
    };
    (text(terminal.title()), text(terminal.pwd()))
}

/// Plain text of `selection`, or of the active screen's retained history and
/// live area when None: one line per row, or per logical line with `unwrap`,
/// through [`plain_lines`], with wide-cell spacers omitted. libghostty's own
/// trim stays off: it treats a blank cell that carries a combining mark as
/// blank and drops the mark.
pub(crate) fn plain_text<'t>(
    terminal: &'t Terminal<'static, '_>,
    selection: Option<Selection<'t>>,
    unwrap: bool,
) -> Option<String> {
    let bytes = untrimmed(terminal, selection, unwrap)?;
    if unwrap && bytes.windows(2).any(|w| w == b"\n ") {
        return split_hard_break_carry(terminal, selection, bytes);
    }
    Some(plain_lines(std::str::from_utf8(&bytes).ok()?))
}

/// Works around Ghostty's `PageFormatter` carrying unwritten cells past a hard
/// break onto a wrap-continuation row (`eon-fnee5`). Remove once upstream
/// resets `blank_cells` on blank rows with `!row.wrap_continuation` and clears
/// wrap flags on region scrolls.
fn split_hard_break_carry<'t>(
    terminal: &'t Terminal<'static, '_>,
    selection: Option<Selection<'t>>,
    bytes: libghostty_vt::alloc::Bytes<'static>,
) -> Option<String> {
    let finish = |raw: &[u8]| Some(plain_lines(std::str::from_utf8(raw).ok()?));
    let cols = terminal.cols().ok()?;
    if cols == 0 || selection.is_some_and(|s| s.rectangle()) {
        return finish(&bytes);
    }
    let at = |x, y| terminal.grid_ref(Point::Screen(Coordinate { x, y })).ok();
    let row = |y| at(0, y)?.row().ok();
    let is_spacer =
        |r: GridRef<'_>| Some(r.cell().ok()?.wide().ok()? == GhosttyCellWidth::SpacerHead);
    let pos = |r| terminal.point_from_grid_ref(r, Space::Screen).ok()?;
    let seg = |a, b, u| untrimmed(terminal, Some(Selection::new(terminal, a, b, false)), u);
    let (start_ref, first_y, end_ref, wrapped) = match selection {
        Some(sel) => {
            let ordered = sel.to_ordered(Order::Forward).ok()?;
            let (start_ref, mut end_ref) = (ordered.start(), ordered.end());
            let (start, end) = (pos(start_ref)?, pos(end_ref)?);
            if is_spacer(end_ref)?
                && let Some(next) = at(0, end.y + 1)
            {
                end_ref = next;
            }
            let first_y = start.y + u32::from(start.x > 0 && is_spacer(start_ref)?);
            (start_ref, first_y, end_ref, seg(start_ref, end_ref, false)?)
        }
        None => {
            // With scrollback disabled, CSI 22 J can leave rows beyond the scrollbar.
            let total = u32::try_from(terminal.total_rows().ok()?).ok()?;
            if total == 0 {
                return finish(&bytes);
            }
            let end_ref = at(cols - 1, total - 1)?;
            (at(0, 0)?, 0, end_ref, untrimmed(terminal, None, false)?)
        }
    };
    if *wrapped == *bytes {
        drop(wrapped);
        return finish(&bytes);
    }
    let (mut splits, mut prev) = (Vec::new(), None);
    for (offset, line) in wrapped.split(|&b| b == b'\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let y = first_y.checked_add(u32::try_from(offset).ok()?)?;
        if let Some(y_prev) = prev
            && row(y)?.is_wrap_continuation().ok()?
        {
            let prev_wrapped = row(y_prev)?.is_wrapped().ok()?;
            let mut connected = prev_wrapped;
            for m in y_prev + 1..y {
                if !connected {
                    break;
                }
                let blank = row(m)?;
                connected = blank.is_wrap_continuation().ok()? && blank.is_wrapped().ok()?;
            }
            if !connected {
                splits.push((y_prev, y, prev_wrapped));
            }
        }
        prev = Some(y);
    }
    if splits.is_empty() {
        drop(wrapped);
        return finish(&bytes);
    }
    let mut joined = String::with_capacity(bytes.len());
    drop((bytes, wrapped));
    let mut seg_start = start_ref;
    for &(y_prev, y_after, prev_wrapped) in &splits {
        let mut seg_end = at(cols - 1, y_prev)?;
        if cols > 1 && is_spacer(seg_end)? {
            seg_end = at(cols - 2, y_prev)?;
        }
        joined.push_str(std::str::from_utf8(&seg(seg_start, seg_end, true)?).ok()?);
        let breaks = usize::try_from(y_after - y_prev - 1).ok()? + usize::from(!prev_wrapped);
        joined.extend(std::iter::repeat_n('\n', breaks));
        seg_start = at(0, y_after)?;
    }
    joined.push_str(std::str::from_utf8(&seg(seg_start, end_ref, true)?).ok()?);
    Some(plain_lines(&joined))
}

/// The plain text [`plain_text`] trims, as libghostty writes it.
fn untrimmed<'t>(
    terminal: &'t Terminal<'static, '_>,
    selection: Option<Selection<'t>>,
    unwrap: bool,
) -> Option<libghostty_vt::alloc::Bytes<'static>> {
    let mut formatter = Formatter::new(terminal).ok()?;
    formatter
        .set_format(Format::Plain)
        .ok()?
        .set_unwrap(unwrap)
        .ok()?
        .set_trim(false)
        .ok()?
        .set_selection(selection)
        .ok()?;
    formatter.format_alloc(None).ok()
}

/// The text with each line's trailing spaces and the trailing blank lines
/// trimmed, and every control character but line feeds as U+FFFD, holding no
/// more memory than it needs: a copy keeps it.
fn plain_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split('\n') {
        out.extend(
            line.trim_end_matches(' ')
                .chars()
                .map(|c| if c.is_control() { '\u{fffd}' } else { c }),
        );
        out.push('\n');
    }
    out.truncate(out.trim_end_matches('\n').len());
    out.shrink_to_fit();
    out
}

/// Up to one viewport of rows beyond the viewport, nearest first, within the
/// frame budget as a frame is, in that reading order (ORB-C6).
pub(crate) fn viewport_preview(
    terminal: &Terminal<'static, '_>,
    extractor: &FrameExtractor,
    direction: VerticalDirection,
) -> io::Result<PreviewOutcome> {
    let scrollbar = terminal.scrollbar().map_err(|_| errno(libc::EIO))?;
    let cols = terminal.cols().map_err(|_| errno(libc::EIO))?;
    let window = u64::from(terminal.rows().map_err(|_| errno(libc::EIO))?);
    let below = scrollbar.offset.saturating_add(scrollbar.len);
    let mut fit = CellBudget::preview()?;
    let mut rows = Vec::new();
    for index in 0..window {
        let target = match direction {
            VerticalDirection::Up => scrollbar.offset.checked_sub(index + 1),
            VerticalDirection::Down => below.checked_add(index).filter(|y| *y < scrollbar.total),
        };
        let Some(target) = target else {
            break;
        };
        rows.push(extractor.row(
            terminal,
            u32::try_from(target).map_err(|_| errno(libc::EOVERFLOW))?,
            cols,
            &mut fit,
        )?);
    }
    fit.settle(&mut rows);
    let edge_reached = match direction {
        VerticalDirection::Up => scrollbar.offset <= window,
        VerticalDirection::Down => below.saturating_add(window) >= scrollbar.total,
    };
    Ok(PreviewOutcome::Viewport {
        cols,
        edge_reached,
        rows,
    })
}

/// ORB-C16's graphics state for the snapshot's viewport: libghostty's
/// placements by layer, z-index and Kitty image id, libghostty's order
/// breaking ties, up to the first entry that would pass either cap. An entry
/// within the resource limits is ready once its resource was delivered, and
/// pending until then. A started resource of the active screen that its
/// storage no longer holds is gone after this extraction's `serial`.
fn graphics(
    images: &mut ImageIterator<'static>,
    resources: &mut Resources,
    snapshot: &Snapshot<'static, '_>,
    terminal: &Terminal<'static, '_>,
    serial: u64,
) -> io::Result<Graphics> {
    let storage = terminal.kitty_graphics().map_err(|_| errno(libc::EIO))?;
    let alternate = matches!(
        terminal.active_screen().map_err(|_| errno(libc::EIO))?,
        GhosttyScreen::Alternate
    );
    for started in resources.started.values_mut() {
        if started.alternate == alternate && started.gone_after.is_none() {
            let held = match storage.image(started.image) {
                Some(image) => {
                    image.generation().map_err(|_| errno(libc::EIO))? == started.generation
                }
                None => false,
            };
            if !held {
                started.gone_after = Some(serial);
            }
        }
    }
    let mut entries = Vec::new();
    let mut iteration = images.update(snapshot).map_err(|_| errno(libc::EIO))?;
    while let Some(placement) = iteration.next() {
        // Another protocol, including one this crate does not know, is not
        // ORB-C16's.
        let Ok(ImageProtocol::Kitty) = placement.protocol() else {
            continue;
        };
        let id = placement.image_id().map_err(|_| errno(libc::EIO))?;
        let state = match storage.image(id) {
            Some(image) if announcement(&image, 0, 0)?.is_some() => PlacementState::Pending,
            _ => PlacementState::Unavailable,
        };
        let entry = Placement {
            resource: 0,
            layer: image_layer(placement.layer().map_err(|_| errno(libc::EIO))?),
            z: placement.z().map_err(|_| errno(libc::EIO))?,
            col: placement.viewport_col().map_err(|_| errno(libc::EIO))?,
            row: placement.viewport_row().map_err(|_| errno(libc::EIO))?,
            grid_cols: placement.grid_cols().map_err(|_| errno(libc::EIO))?,
            grid_rows: placement.grid_rows().map_err(|_| errno(libc::EIO))?,
            offset_x: placement.cell_offset_x().map_err(|_| errno(libc::EIO))?,
            offset_y: placement.cell_offset_y().map_err(|_| errno(libc::EIO))?,
            width: placement.pixel_width().map_err(|_| errno(libc::EIO))?,
            height: placement.pixel_height().map_err(|_| errno(libc::EIO))?,
            source: SourceRect {
                x: placement.source_x().map_err(|_| errno(libc::EIO))?,
                y: placement.source_y().map_err(|_| errno(libc::EIO))?,
                width: placement.source_width().map_err(|_| errno(libc::EIO))?,
                height: placement.source_height().map_err(|_| errno(libc::EIO))?,
            },
            state,
        };
        let generation = placement.image_generation().map_err(|_| errno(libc::EIO))?;
        entries.push((id, generation, entry));
    }
    // A stable sort keeps libghostty's order among equal keys.
    entries.sort_by_key(|(id, _, entry)| (entry.layer, entry.z, *id));
    let mut numbers = HashMap::new();
    let mut extracted = BTreeMap::new();
    let mut placements = Vec::with_capacity(entries.len().min(MAX_PLACEMENTS));
    let mut placements_omitted = false;
    for (image, generation, mut entry) in entries {
        if placements.len() == MAX_PLACEMENTS
            || !numbers.contains_key(&generation) && numbers.len() == MAX_FRAME_RESOURCES
        {
            placements_omitted = true;
            break;
        }
        entry.resource = *numbers.entry(generation).or_insert_with(|| {
            resources
                .numbers
                .get(&generation)
                .copied()
                .unwrap_or_else(|| {
                    let number = resources.next;
                    resources.next += 1;
                    number
                })
        });
        if entry.state == PlacementState::Pending {
            match resources.started.get(&entry.resource) {
                Some(started) if started.delivered => entry.state = PlacementState::Ready,
                Some(_) => {}
                None => {
                    extracted.insert(
                        entry.resource,
                        Candidate {
                            number: entry.resource,
                            generation,
                            image,
                        },
                    );
                }
            }
        }
        placements.push(entry);
    }
    // A started resource keeps its number until it retires.
    for (&number, started) in &resources.started {
        numbers.insert(started.generation, number);
    }
    resources.numbers = numbers;
    resources.extracted = extracted.into_values().collect();
    // libghostty's geometry uses these cells; with no client size yet it
    // has none, and the list is empty.
    let cell = |pixels: libghostty_vt::error::Result<u32>, cells| {
        pixels
            .map(|pixels| (pixels / u32::from(cells)).max(1))
            .map_err(|_| errno(libc::EIO))
    };
    Ok(Graphics {
        cell_width: cell(
            terminal.width_px(),
            terminal.cols().map_err(|_| errno(libc::EIO))?,
        )?,
        cell_height: cell(
            terminal.height_px(),
            terminal.rows().map_err(|_| errno(libc::EIO))?,
        )?,
        placements_omitted,
        placements,
    })
}

/// An image's announcement as this resource, or None when it breaks
/// ORB-C16's resource limits: 8-bit RGB or RGBA, 1 to 4,096 pixels on each
/// side and at most 10,000,000 decoded bytes.
fn announcement(
    image: &Image<'_>,
    resource: u64,
    generation: u64,
) -> io::Result<Option<ResourceAnnounce>> {
    let format = match image.format() {
        Ok(ImageFormat::Rgb) => PixelFormat::Rgb,
        Ok(ImageFormat::Rgba) => PixelFormat::Rgba,
        _ => return Ok(None),
    };
    let width = image.width().map_err(|_| errno(libc::EIO))?;
    let height = image.height().map_err(|_| errno(libc::EIO))?;
    Ok(ResourceAnnounce::new(
        resource, generation, format, width, height,
    ))
}

/// A candidate's announcement and a copy of its pixels, if storage still
/// holds its image at its generation with all of its pixels.
fn copy(
    storage: &Storage<'_>,
    candidate: Candidate,
) -> io::Result<Option<(ResourceAnnounce, Vec<u8>)>> {
    let Some(image) = storage.image(candidate.image) else {
        return Ok(None);
    };
    if image.generation().map_err(|_| errno(libc::EIO))? != candidate.generation {
        return Ok(None);
    }
    let Some(announce) = announcement(&image, candidate.number, candidate.generation)? else {
        return Ok(None);
    };
    Ok(match image.data().map_err(|_| errno(libc::EIO))? {
        Some(pixels) if pixels.len() == announce.byte_length as usize => {
            Some((announce, pixels.to_vec()))
        }
        _ => None,
    })
}

fn image_layer(layer: GhosttyImageLayer) -> ImageLayer {
    match layer {
        GhosttyImageLayer::BelowBackground => ImageLayer::BelowBackground,
        GhosttyImageLayer::BelowText => ImageLayer::BelowText,
        GhosttyImageLayer::AboveText => ImageLayer::AboveText,
    }
}

/// A placeholder cell's style, keeping only what decides the background a
/// client paints: its colors, inverse, selection and protection (ORB-C16).
fn blank(style: CellStyle) -> CellStyle {
    CellStyle {
        foreground: style.foreground,
        background: style.background,
        underline_color: StyleColor::None,
        bold: false,
        italic: false,
        faint: false,
        blink: false,
        inverse: style.inverse,
        invisible: false,
        strikethrough: false,
        overline: false,
        selected: style.selected,
        protected: style.protected,
        underline: Underline::None,
    }
}

/// A row's selected columns, the last one with text, and the last one whose
/// text the trimmed copy keeps.
type Marks = Option<(u16, u16, Option<u16>, Option<u16>)>;

/// Marks what the trimmed copy keeps and one cell per line break it holds,
/// walking up from what follows the viewport (ORB-C9).
fn mark(rows: &mut [Row], marks: &[Marks], below: Below) {
    let (mut text, mut kept, mut carry) = (below.text, below.kept, below.carry);
    for (row, marks) in rows.iter_mut().zip(marks).rev() {
        let Some((start, end, last_written, last_kept)) = *marks else {
            continue;
        };
        let (start, end) = (usize::from(start), usize::from(end));
        let cells = &mut row.cells;
        // The copy skips a first row that starts on a wide character's
        // spacer at the wrap.
        if start > 0 && matches!(cells.get(start), Some(c) if c.width == CellWidth::SpacerHead) {
            continue;
        }
        // A row with no text writes a line break, as a hard break does.
        let has_text = last_written.is_some();
        let breaks = !row.wrapped || !has_text;
        let tail =
            |x: usize| matches!(cells.get(x + 1), Some(c) if c.width == CellWidth::SpacerTail);
        let kept_end = last_kept.map(usize::from).map(|x| x + usize::from(tail(x)));
        let last = (row.wrapped && has_text && kept)
            .then_some(end)
            .or(kept_end);
        let stub = (breaks && text).then(|| last.map_or(start, |last| last + 1));
        let stub = stub.filter(|&stub| stub <= end);
        // A wide character's second cell may follow the selected range.
        let upto = last.map_or(end, |last| last.max(end));
        // Unwritten cells after a soft-wrapped row's text, unlike written
        // spaces, carry down the wrap past empty rows' breaks to the next text;
        // the formatter skips a wide character's spacer at the wrap.
        let carried = last_written.filter(|_| carry && row.wrapped);
        for (x, cell) in cells.iter_mut().enumerate().take(upto + 1).skip(start) {
            let carried = carried.is_some_and(|written| x > usize::from(written))
                && cell.width != CellWidth::SpacerHead;
            cell.style.selected = last.is_some_and(|last| x <= last) || stub == Some(x) || carried;
        }
        text |= last_kept.is_some();
        kept = last_kept.is_some() || (!breaks && kept);
        carry = row.wrap_continuation && (kept || (!has_text && row.wrapped && carry));
    }
}

/// What the selection below the viewport, from screen row `top`, holds, as the
/// copy's formatter writes it, read in row chunks doubling from `PROBE_ROWS` so
/// the work stops at the first kept text: within the bottom row's logical
/// line, only under a soft-wrapped bottom row, and to the end. Kept in `cache`,
/// and taken as kept text when libghostty fails, so the highlight never fails a
/// frame (ORB-C9).
fn below(
    cache: &mut Option<((u32, Coordinate, u16), Below)>,
    terminal: &Terminal<'static, '_>,
    top: u32,
    cols: u16,
) -> Below {
    let mut facts = || -> Result<_, GhosttyError> {
        let Some(selection) = terminal.selection()? else {
            return Ok(Below::default());
        };
        let mut end = selection.to_ordered(Order::Forward)?.end();
        let last = terminal.point_from_grid_ref(end, Space::Screen)?;
        let mut last = last.ok_or(GhosttyError::InvalidValue)?;
        // A drag ending on a wide character's spacer at the wrap copies the
        // character on the next row.
        if end.cell()?.wide()? == GhosttyCellWidth::SpacerHead {
            last = Coordinate {
                x: 1,
                y: last.y + 1,
            };
            end = terminal.grid_ref(Point::Screen(last))?;
        }
        if last.y < top {
            return Ok(Below::default());
        }
        let key = (top, last, cols);
        if let Some((_, facts)) = cache.filter(|(cached, _)| *cached == key) {
            return Ok(facts);
        }
        let at = |x, y| terminal.grid_ref(Point::Screen(Coordinate { x, y }));
        let wrapped = |y| at(0, y)?.row()?.is_wrapped();
        // The copy's untrimmed text of rows `y..=to`; it trims spaces and line
        // breaks alone, so any other byte is kept text.
        let read = |y, to| {
            let stop = if to < last.y { at(cols - 1, to)? } else { end };
            let range = Selection::new(terminal, at(0, y)?, stop, false);
            untrimmed(terminal, Some(range), true).ok_or(GhosttyError::InvalidValue)
        };
        let kept_text = |bytes: &[u8]| bytes.iter().any(|&byte| byte != b' ' && byte != b'\n');
        let scan = || -> Result<bool, GhosttyError> {
            let (mut y, mut rows) = (top, PROBE_ROWS);
            while y <= last.y {
                let to = last.y.min(y.saturating_add(rows - 1));
                if kept_text(&read(y, to)?) {
                    return Ok(true);
                }
                (y, rows) = (to + 1, rows.saturating_mul(2));
            }
            Ok(false)
        };
        // Within the bottom row's logical line, whether the copy's first line
        // of text, past any empty rows' breaks, keeps text, and whether no
        // break comes first. A chunk ending on an empty row ends the line it
        // reads: the copy writes that row's break before the next text.
        let line = || -> Result<(bool, bool), GhosttyError> {
            let (mut y, mut rows, mut broke, mut lead) = (top, PROBE_ROWS, false, true);
            while y <= last.y {
                let mut to = y;
                while to < last.y.min(y.saturating_add(rows - 1)) && wrapped(to)? {
                    to += 1;
                }
                let bytes = read(y, to)?;
                let mut text = &bytes[..];
                if lead {
                    let breaks = text.iter().take_while(|&&byte| byte == b'\n').count();
                    (broke, lead) = (broke || breaks > 0, breaks == text.len());
                    text = &text[breaks..];
                }
                let line_end = text.iter().position(|&byte| byte == b'\n');
                if kept_text(&text[..line_end.unwrap_or(text.len())]) {
                    return Ok((!broke, true));
                }
                let empty = read(to, to)?.is_empty();
                if line_end.is_some() || !wrapped(to)? || (empty && !lead) {
                    break;
                }
                broke |= empty;
                (y, rows) = (to + 1, rows.saturating_mul(2));
            }
            Ok((false, false))
        };
        // Only a soft-wrapped bottom row continues its line below.
        let (kept, carry) = wrapped(top - 1)?
            .then(line)
            .transpose()?
            .unwrap_or_default();
        let text = carry || scan()?;
        let facts = Below { text, kept, carry };
        *cache = Some((key, facts));
        Ok(facts)
    };
    facts().unwrap_or(Below {
        text: true,
        kept: true,
        carry: true,
    })
}

fn first_codepoint_len(text: &str) -> usize {
    text.chars().next().map_or(0, char::len_utf8)
}

/// The cell's hyperlink URI, empty when it is not valid UTF-8: libghostty
/// stores OSC 8 bytes unchecked, and a program's bad link never ends its
/// terminal. A lossy decode would link somewhere the program never named.
fn hyperlink_uri(reference: &GridRef<'_>) -> io::Result<String> {
    let mut bytes = vec![0; 256];
    let length = match reference.hyperlink_uri(&mut bytes) {
        Ok(length) => length,
        Err(GhosttyError::OutOfSpace { required }) if required <= FRAME_BUDGET_BYTES => {
            bytes.resize(required, 0);
            reference
                .hyperlink_uri(&mut bytes)
                .map_err(|_| errno(libc::EIO))?
        }
        Err(GhosttyError::OutOfSpace { .. }) => return Err(errno(libc::EOVERFLOW)),
        Err(_) => return Err(errno(libc::EIO)),
    };
    bytes.truncate(length);
    Ok(String::from_utf8(bytes).unwrap_or_default())
}

fn rgb(color: RgbColor) -> Rgb {
    Rgb {
        r: color.r,
        g: color.g,
        b: color.b,
    }
}

fn cursor_shape(shape: GhosttyCursorShape) -> io::Result<CursorShape> {
    match shape {
        GhosttyCursorShape::Bar => Ok(CursorShape::Bar),
        GhosttyCursorShape::Block => Ok(CursorShape::Block),
        GhosttyCursorShape::Underline => Ok(CursorShape::Underline),
        GhosttyCursorShape::BlockHollow => Ok(CursorShape::BlockHollow),
        _ => Err(errno(libc::EPROTO)),
    }
}

fn cell_width(width: GhosttyCellWidth) -> CellWidth {
    match width {
        GhosttyCellWidth::Narrow => CellWidth::Narrow,
        GhosttyCellWidth::Wide => CellWidth::Wide,
        GhosttyCellWidth::SpacerTail => CellWidth::SpacerTail,
        GhosttyCellWidth::SpacerHead => CellWidth::SpacerHead,
    }
}

fn style_color(color: GhosttyStyleColor) -> StyleColor {
    match color {
        GhosttyStyleColor::None => StyleColor::None,
        GhosttyStyleColor::Palette(index) => StyleColor::Palette(index.0),
        GhosttyStyleColor::Rgb(color) => StyleColor::Rgb(rgb(color)),
    }
}

fn underline(value: GhosttyUnderline) -> io::Result<Underline> {
    match value {
        GhosttyUnderline::None => Ok(Underline::None),
        GhosttyUnderline::Single => Ok(Underline::Single),
        GhosttyUnderline::Double => Ok(Underline::Double),
        GhosttyUnderline::Curly => Ok(Underline::Curly),
        GhosttyUnderline::Dotted => Ok(Underline::Dotted),
        GhosttyUnderline::Dashed => Ok(Underline::Dashed),
        _ => Err(errno(libc::EPROTO)),
    }
}

fn cell_style(style: Style, protected: bool) -> io::Result<CellStyle> {
    Ok(CellStyle {
        foreground: style_color(style.fg_color),
        background: style_color(style.bg_color),
        underline_color: style_color(style.underline_color),
        bold: style.bold,
        italic: style.italic,
        faint: style.faint,
        blink: style.blink,
        inverse: style.inverse,
        invisible: style.invisible,
        strikethrough: style.strikethrough,
        overline: style.overline,
        selected: false,
        protected,
        underline: underline(style.underline)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer::format_selection;
    use libghostty_vt::terminal::ScrollViewport;
    use orbit_protocol::session::{self, MAX_RESOURCE_SIDE, ServerMessage, VerticalPreview};

    /// One history row read on its own, with a preview's budget.
    fn direct_row(e: &FrameExtractor, t: &Terminal<'static, '_>, y: u32, cols: u16) -> Row {
        e.row(t, y, cols, &mut CellBudget::preview().unwrap())
            .unwrap()
    }

    /// An upward preview as a client receives it.
    fn encode_up(outcome: PreviewOutcome) -> session::Result<Vec<u8>> {
        session::encode_server_message(&ServerMessage::VerticalPreview(VerticalPreview {
            frame_revision: 1,
            direction: VerticalDirection::Up,
            outcome,
        }))
    }

    #[test]
    fn styled_underlines_keep_independent_colors_and_resets() {
        for color in ["\x1b[58;2;18;52;86m", "\x1b[58:2::18:52:86m"] {
            let mut terminal = Terminal::new(10, 2).unwrap();
            terminal.vt_write(b"\x1b[38;2;210;220;230m");
            terminal.vt_write(color.as_bytes());
            let styles = [
                Underline::None,
                Underline::Single,
                Underline::Double,
                Underline::Curly,
                Underline::Dotted,
                Underline::Dashed,
            ];
            for number in 0..styles.len() {
                terminal.vt_write(format!("\x1b[4:{number}m{number}").as_bytes());
            }
            terminal.vt_write(b"\x1b[4:0mO\x1b[4:3m\x1b[59mR\x1b[0mN");
            let frame = FrameExtractor::new(false)
                .unwrap()
                .frame(1, &terminal)
                .unwrap();
            let cells = &frame.rows[0].cells;
            let foreground = StyleColor::Rgb(Rgb {
                r: 210,
                g: 220,
                b: 230,
            });
            let underline_color = StyleColor::Rgb(Rgb {
                r: 18,
                g: 52,
                b: 86,
            });
            for (cell, style) in cells.iter().zip(styles) {
                assert_eq!(cell.style.underline, style, "{color:?}");
                assert_eq!(cell.style.underline_color, underline_color);
                assert_eq!(cell.style.foreground, foreground);
            }
            assert_eq!(cells[6].style.underline, Underline::None);
            assert_eq!(cells[6].style.underline_color, underline_color);
            assert_eq!(cells[7].style.underline, Underline::Curly);
            assert_eq!(cells[7].style.underline_color, StyleColor::None);
            assert_eq!(cells[7].style.foreground, foreground);
            assert_eq!(cells[8].style.underline, Underline::None);
            assert_eq!(cells[8].style.underline_color, StyleColor::None);
            assert_eq!(cells[8].style.foreground, StyleColor::None);
        }
    }

    /// Transmits a white RGB image of `width` by `height` pixels as Kitty
    /// image `id`, with the control keys `keys`.
    fn transmit(
        terminal: &mut Terminal<'static, '_>,
        id: u32,
        width: u32,
        height: u32,
        keys: &str,
    ) {
        // Three 0xFF bytes are one "////" in base64.
        let pixels = "////".repeat((width * height) as usize);
        terminal.vt_write(
            format!("\x1b_Gf=24,s={width},v={height},i={id},q=2,{keys};{pixels}\x1b\\").as_bytes(),
        );
    }

    fn graphics(frame: &Frame) -> &Graphics {
        frame.graphics.as_ref().expect("the switch is on")
    }

    /// Yazi's Kitty stream: a virtual placement, then rows of Unicode
    /// placeholder cells whose foreground names the image and whose
    /// diacritics name its row. Each row is one pending entry with
    /// libghostty's geometry, and its cells are blank in frames and previews
    /// (ORB-C16). Identities hold while frames reference a resource, and a
    /// new generation or a skipped resource takes a fresh one.
    #[test]
    fn placeholder_rows_are_pending_entries_over_blank_cells() {
        let mut terminal = Terminal::new(10, 4).unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        // With no client size libghostty has no cells to place images in.
        transmit(&mut terminal, 7, 30, 40, "a=T,U=1,c=3,r=2");
        let before_size = extractor.frame(1, &terminal).unwrap();
        assert_eq!(
            (
                graphics(&before_size).cell_width,
                graphics(&before_size).placements.len()
            ),
            (1, 0)
        );
        terminal.resize(10, 4, 10, 20).unwrap();
        // Two rows of three cells at column 2, under a background, an
        // underline and a link.
        let rows = "\x1b]8;;https://example.test\x1b\\\x1b[38;5;7;48;2;1;2;3;4m\x1b[2;3H\u{10EEEE}\u{305}\u{305}\u{10EEEE}\u{10EEEE}\x1b[3;3H\u{10EEEE}\u{30D}\u{305}\u{10EEEE}\u{10EEEE}\x1b[0m\x1b]8;;\x1b\\";
        terminal.vt_write(rows.as_bytes());
        let frame = extractor.frame(2, &terminal).unwrap();
        let entry = |row, source_y| Placement {
            resource: 0,
            layer: ImageLayer::BelowText,
            z: -1,
            col: 2,
            row,
            grid_cols: 3,
            grid_rows: 1,
            offset_x: 0,
            offset_y: 0,
            width: 30,
            height: 20,
            source: SourceRect {
                x: 0,
                y: source_y,
                width: 30,
                height: 20,
            },
            state: PlacementState::Pending,
        };
        assert_eq!(
            *graphics(&frame),
            Graphics {
                cell_width: 10,
                cell_height: 20,
                placements_omitted: false,
                placements: vec![entry(1, 0), entry(2, 20)],
            }
        );
        let blank_cells = |row: &Row| {
            row.cells[2..5].iter().all(|cell| {
                cell.text.is_empty()
                    && cell.style.background == StyleColor::Rgb(Rgb { r: 1, g: 2, b: 3 })
                    && cell.style.underline == Underline::None
                    && cell.hyperlink.is_empty()
            })
        };
        assert!(blank_cells(&frame.rows[1]) && blank_cells(&frame.rows[2]));
        assert!(blank_cells(&direct_row(&extractor, &terminal, 1, 10)));
        session::encode_server_message(&ServerMessage::Frame(Box::new(frame))).unwrap();

        // Pixels sent again under the same id are a new generation.
        transmit(&mut terminal, 7, 30, 40, "a=T,U=1,c=3,r=2");
        let replaced = extractor.frame(3, &terminal).unwrap();
        let resources = |frame: &Frame| -> Vec<u64> {
            graphics(frame)
                .placements
                .iter()
                .map(|entry| entry.resource)
                .collect()
        };
        assert_eq!(resources(&replaced), [1, 1]);
        assert_eq!(
            graphics(&extractor.frame(4, &terminal).unwrap()).placements,
            graphics(&replaced).placements
        );
        // Erased cells leave the image stored but unreferenced, so printing
        // them again starts over with a fresh identity.
        terminal.vt_write(b"\x1b[2;3H   \x1b[3;3H   ");
        assert!(
            graphics(&extractor.frame(5, &terminal).unwrap())
                .placements
                .is_empty()
        );
        terminal.vt_write(rows.as_bytes());
        assert_eq!(resources(&extractor.frame(6, &terminal).unwrap()), [2, 2]);
        // A new attachment numbers its resources afresh.
        extractor.attach();
        assert_eq!(resources(&extractor.frame(7, &terminal).unwrap()), [0, 0]);

        // With the switch off frames carry no graphics and keep the cells.
        let off = FrameExtractor::new(false)
            .unwrap()
            .frame(8, &terminal)
            .unwrap();
        assert!(off.graphics.is_none());
        let kept = &off.rows[1].cells[2];
        assert!(kept.text.starts_with(PLACEHOLDER) && kept.hyperlink == "https://example.test");
    }

    /// Cold compressed pages keep rich rows, tracked selection, Kitty storage
    /// and exact history text through reads and resize/reflow.
    #[cfg(target_os = "linux")]
    #[test]
    fn compression_preserves_rich_history_selection_and_images() {
        use libghostty_vt::{
            mode::Mode,
            terminal::{CompressionMode, CompressionResult},
        };

        fn compress(terminal: &mut Terminal<'_, '_>) {
            for _ in 0..1000 {
                match terminal.compress(CompressionMode::Incremental).unwrap() {
                    CompressionResult::Pending => {}
                    CompressionResult::Complete => {
                        assert!(terminal.memory_usage().unwrap().primary.compressed_pages > 0);
                        return;
                    }
                    result => panic!("Linux compression did not finish: {result:?}"),
                }
            }
            panic!("compression did not finish");
        }

        let mut terminal = Terminal::new(80, 24).unwrap();
        terminal
            .set_default_mode(Mode::GRAPHEME_CLUSTER, true)
            .unwrap();
        terminal
            .set_scrollback_max_bytes(Some(SCROLLBACK_BUDGET_BYTES))
            .unwrap();
        terminal.resize(80, 24, 10, 18).unwrap();
        transmit(&mut terminal, 7, 2, 1, "a=T,U=1,c=2,r=1");
        let mut rich_rows = Vec::new();
        for line in 0..2000 {
            if line % 256 == 0 {
                rich_rows.extend([line + line / 256, line + line / 256 + 1]);
                terminal.vt_write(format!("\x1b[38;5;7m\u{10EEEE}\u{305}\u{305}\u{10EEEE}\x1b[0m\x1b]8;;https://example.test\x1b\\\x1b[1\"q\x1b[1;3;4;38;2;12;34;56;48;5;17m{line:04} e\u{301}界👩‍💻 {}\x1b[0m\x1b[0\"q\x1b]8;;\x1b\\\r\n", "soft-wrap ".repeat(8)).as_bytes());
            } else {
                terminal.vt_write(format!("{line:04} {}\r\n", "x".repeat(66)).as_bytes());
            }
        }
        let retained = terminal.scrollback_rows().unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        let rows: Vec<_> = rich_rows
            .into_iter()
            .map(|y| (y, direct_row(&extractor, &terminal, y as u32, 80)))
            .collect();
        let text = crate::history::read(&terminal, 0).unwrap().text;
        terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        let top = extractor.frame(0, &terminal).unwrap();
        assert!(!graphics(&top).placements.is_empty());
        assert!(
            top.rows
                .iter()
                .flat_map(|row| &row.cells)
                .any(|cell| cell.text == "e\u{301}")
        );
        assert!(
            top.rows
                .iter()
                .flat_map(|row| &row.cells)
                .any(|cell| cell.style.protected)
        );

        // Select rich text at the top, then make those anchored pages cold.
        let mut pointer = crate::pointer::Pointer::default();
        let size = session::SurfaceSize {
            cols: 80,
            rows: 24,
            screen_width: 800,
            screen_height: 432,
            cell_width: 10,
            cell_height: 18,
            padding_top: 0,
            padding_bottom: 0,
            padding_left: 0,
            padding_right: 0,
        };
        let begin = session::SelectionPosition { x: 25.0, y: 9.0 };
        let end = session::SelectionPosition { x: 175.0, y: 9.0 };
        pointer
            .host_phase(
                session::SelectionAction::Begin {
                    frame_revision: 0,
                    position: begin,
                    time_ns: 1_000_000_000,
                    modifiers: session::Modifiers::empty(),
                },
                &terminal,
                size,
            )
            .unwrap();
        pointer
            .host_phase(
                session::SelectionAction::Update {
                    position: end,
                    modifiers: session::Modifiers::empty(),
                },
                &terminal,
                size,
            )
            .unwrap();
        let selected = crate::pointer::format_selection(&terminal).unwrap();
        assert!(!selected.is_empty());
        let selected_frame = extractor.frame(0, &terminal).unwrap();
        terminal.scroll_viewport(ScrollViewport::Bottom).unwrap();
        compress(&mut terminal);
        assert_eq!(
            crate::pointer::format_selection(&terminal).as_ref(),
            Some(&selected)
        );
        terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        assert_eq!(extractor.frame(0, &terminal).unwrap(), selected_frame);
        pointer
            .host_phase(
                session::SelectionAction::Finish {
                    position: end,
                    modifiers: session::Modifiers::empty(),
                },
                &terminal,
                size,
            )
            .unwrap();
        let frozen = pointer.copied.clone();
        pointer.clear(&terminal).unwrap();
        terminal.scroll_viewport(ScrollViewport::Bottom).unwrap();
        compress(&mut terminal);
        for (y, row) in &rows {
            assert_eq!(
                direct_row(&extractor, &terminal, *y as u32, 80),
                *row,
                "row {y}"
            );
        }
        assert_eq!(terminal.scrollback_rows().unwrap(), retained);
        assert_eq!(crate::history::read(&terminal, 0).unwrap().text, text);
        terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        assert_eq!(extractor.frame(0, &terminal).unwrap(), top);
        extractor.queued();
        let (announce, pixels) = extractor.start(&terminal, 0).unwrap().unwrap();
        assert_eq!((announce.width, announce.height), (2, 1));
        assert_eq!(pixels, [255; 6]);

        // Resize restores compressed storage; logical text and the frozen copy survive.
        terminal.scroll_viewport(ScrollViewport::Bottom).unwrap();
        compress(&mut terminal);
        terminal.resize(60, 24, 10, 18).unwrap();
        assert_eq!(crate::history::read(&terminal, 0).unwrap().text, text);
        terminal.resize(80, 24, 10, 18).unwrap();
        compress(&mut terminal);
        assert_eq!(crate::history::read(&terminal, 0).unwrap().text, text);
        assert!(!frozen.is_empty());
        assert_eq!(pointer.copied, frozen);
    }

    /// Fixed placements are listed by layer, z-index and image id, and an
    /// image past the resource limits is unavailable. Past 256 resources or
    /// 4,096 entries the list stops and says so, and the terminal goes on
    /// (ORB-C16).
    #[test]
    fn placements_are_ordered_and_capped() {
        let mut terminal = Terminal::new(10, 4).unwrap();
        terminal.resize(10, 4, 10, 20).unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        // Image 3 is two pixels wide, which tells it from image 1.
        for (id, width, z) in [(3, 2, 5), (1, 1, 5), (2, 1, -1), (4, 1, i32::MIN)] {
            transmit(&mut terminal, id, width, 1, &format!("a=T,C=1,z={z}"));
        }
        transmit(&mut terminal, 5, MAX_RESOURCE_SIDE + 1, 1, "a=T,C=1");
        let frame = extractor.frame(1, &terminal).unwrap();
        let order: Vec<_> = graphics(&frame)
            .placements
            .iter()
            .map(|entry| (entry.layer, entry.z, entry.width, entry.state))
            .collect();
        let pending = PlacementState::Pending;
        assert_eq!(
            order,
            [
                (ImageLayer::BelowBackground, i32::MIN, 1, pending),
                (ImageLayer::BelowText, -1, 1, pending),
                (ImageLayer::AboveText, 0, 4097, PlacementState::Unavailable),
                (ImageLayer::AboveText, 5, 1, pending),
                (ImageLayer::AboveText, 5, 2, pending),
            ]
        );
        assert!(!graphics(&frame).placements_omitted);

        // 257 more images: the list stops at the 256th resource.
        terminal.vt_write(b"\x1bc");
        terminal.resize(10, 4, 10, 20).unwrap();
        for id in 1..=257 {
            transmit(&mut terminal, id, 1, 1, "a=T,C=1");
        }
        let frame = extractor.frame(2, &terminal).unwrap();
        assert_eq!(graphics(&frame).placements.len(), MAX_FRAME_RESOURCES);
        assert!(graphics(&frame).placements_omitted);
        frame.encode().unwrap();

        // 4,097 placements of one image: the list stops at 4,096 entries.
        terminal.vt_write(b"\x1bc");
        terminal.resize(10, 4, 10, 20).unwrap();
        transmit(&mut terminal, 1, 1, 1, "a=t");
        for placement in 1..=4097 {
            terminal.vt_write(format!("\x1b_Ga=p,i=1,p={placement},C=1,q=2\x1b\\").as_bytes());
        }
        let frame = extractor.frame(3, &terminal).unwrap();
        assert_eq!(graphics(&frame).placements.len(), MAX_PLACEMENTS);
        assert!(graphics(&frame).placements_omitted);
        frame.encode().unwrap();
    }

    fn states(frame: &Frame) -> Vec<(u64, PlacementState)> {
        graphics(frame)
            .placements
            .iter()
            .map(|entry| (entry.resource, entry.state))
            .collect()
    }

    /// Only a queued frame's pending references can start. An entry is
    /// ready once its resource's last chunk was written, and a resource that
    /// left storage retires only once a frame extracted after that is
    /// written, and not while its chunks are still queueing (ORB-C16).
    #[test]
    fn resources_are_ready_once_delivered_and_retire_after_a_written_frame() {
        let mut terminal = Terminal::new(10, 4).unwrap();
        terminal.resize(10, 4, 10, 20).unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        transmit(&mut terminal, 1, 2, 1, "a=T,C=1");
        let pending = PlacementState::Pending;
        assert_eq!(
            states(&extractor.frame(1, &terminal).unwrap()),
            [(0, pending)]
        );
        // A frame built but never queued makes nothing startable.
        assert!(extractor.start(&terminal, 0).unwrap().is_none());
        assert_eq!(
            states(&extractor.frame(2, &terminal).unwrap()),
            [(0, pending)]
        );
        extractor.queued();
        let (announce, pixels) = extractor.start(&terminal, 0).unwrap().unwrap();
        assert_eq!((announce.resource, pixels), (0, vec![0xff; 6]));
        assert_eq!(
            states(&extractor.frame(3, &terminal).unwrap()),
            [(0, pending)]
        );
        extractor.delivered(0);
        let ready = PlacementState::Ready;
        assert_eq!(
            states(&extractor.frame(4, &terminal).unwrap()),
            [(0, ready)]
        );
        let plane = extractor.plane(0, None, true, 0).unwrap();
        assert!(plane.delivered && plane.idle && !plane.capped && !plane.due);
        assert_eq!(extractor.plane(0, None, true, 0), None);

        // Deleting the image and its pixels: it is gone after the next
        // extraction, which no longer references it.
        terminal.vt_write(b"\x1b_Ga=d,d=I,i=1,q=2\x1b\\");
        assert!(states(&extractor.frame(5, &terminal).unwrap()).is_empty());
        let gone = extractor.serial();
        assert!(extractor.retire(gone - 1, None).is_empty());
        assert!(extractor.retire(gone, Some(0)).is_empty());
        assert_eq!(
            extractor.plane(gone, None, true, 0).map(|plane| plane.due),
            Some(true)
        );
        assert_eq!(extractor.retire(gone, None), [0]);
        assert_eq!(
            extractor.plane(gone, None, true, 0).map(|plane| plane.due),
            Some(false)
        );
    }

    /// A resource counts toward the 1,024 cap until its retirement is
    /// written, not only until it is queued, so a slow client cannot gather
    /// more announced resources than the cap (ORB-C16).
    #[test]
    fn retirements_count_toward_the_cap_until_written() {
        let mut terminal = Terminal::new(10, 4).unwrap();
        terminal.resize(10, 4, 10, 20).unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        transmit(&mut terminal, 1, 2, 1, "a=T,C=1");
        extractor.frame(1, &terminal).unwrap();
        extractor.queued();
        // libghostty's generations are process-wide, so the fixture's are
        // taken from the top of the range, where no real image reaches.
        for number in u64::MAX - MAX_UNRETIRED as u64..u64::MAX {
            extractor.resources.started.insert(
                number,
                Started {
                    generation: number,
                    image: 2,
                    alternate: false,
                    delivered: true,
                    gone_after: Some(1),
                },
            );
        }
        let capped = |extractor: &mut FrameExtractor, retiring| {
            extractor.resources.changed = true;
            extractor.plane(1, None, true, retiring).unwrap().capped
        };
        assert!(capped(&mut extractor, 0));
        assert_eq!(extractor.retire(1, None).len(), MAX_UNRETIRED);
        // Every retirement is queued and none is written yet.
        assert!(capped(&mut extractor, MAX_UNRETIRED));
        assert!(extractor.start(&terminal, MAX_UNRETIRED).is_err());
        // One retirement written leaves room for one start.
        assert!(!capped(&mut extractor, MAX_UNRETIRED - 1));
        let (announce, _) = extractor
            .start(&terminal, MAX_UNRETIRED - 1)
            .unwrap()
            .unwrap();
        assert_eq!(announce.resource, 0);
    }

    /// A copy that fails starts nothing, and the next frame gives the
    /// resource a fresh number (ORB-C16). The alternate screen's storage does
    /// not hold the primary screen's image.
    #[test]
    fn a_failed_copy_takes_a_fresh_number() {
        let mut terminal = Terminal::new(10, 4).unwrap();
        terminal.resize(10, 4, 10, 20).unwrap();
        let mut extractor = FrameExtractor::new(true).unwrap();
        transmit(&mut terminal, 1, 2, 1, "a=T,C=1");
        let pending = PlacementState::Pending;
        assert_eq!(
            states(&extractor.frame(1, &terminal).unwrap()),
            [(0, pending)]
        );
        extractor.queued();
        terminal.vt_write(b"\x1b[?1049h");
        assert!(extractor.start(&terminal, 0).unwrap().is_none());
        terminal.vt_write(b"\x1b[?1049l");
        assert_eq!(
            states(&extractor.frame(2, &terminal).unwrap()),
            [(1, pending)]
        );
    }

    #[test]
    fn terminal_frame_uses_the_canonical_protocol_owner() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        terminal.vt_write(b"\x1b]8;;https://example.test\x1b\\READY\x1b]8;;\x1b\\");
        let frame = FrameExtractor::new(false)
            .unwrap()
            .frame(1, &terminal)
            .unwrap();
        assert_eq!(
            (frame.revision, frame.dimensions.cols, frame.dimensions.rows),
            (1, 8, 2)
        );
        assert!(frame.capabilities.hyperlinks);
        assert_eq!(frame.rows[0].cells[0].text, "R");
        assert_eq!(frame.rows[0].cells[0].hyperlink, "https://example.test");
        let encoded =
            session::encode_server_message(&ServerMessage::Frame(Box::new(frame))).unwrap();
        assert!(matches!(
            session::decode_server_message(&encoded).unwrap(),
            ServerMessage::Frame(frame) if frame.revision == 1
        ));
    }

    /// A frame, and a preview of the same rows in history, whose links pass the
    /// budget keep every cell's text and a reading-order prefix of the links
    /// (ORB-C6). 2,000-byte links on a 100x24 screen pass it, and a preview fits
    /// one more of them than it would if it counted a frame header.
    #[test]
    fn hyperlinks_over_the_frame_budget_keep_the_frame() {
        let mut terminal = Terminal::new(100, 24).unwrap();
        terminal.set_scrollback_max_bytes(Some(1 << 24)).unwrap();
        let uri = format!("https://example.test/{}", "x".repeat(1979));
        // Screen row y holds letter `A` + y; the first cell is marked, the last unwritten.
        let mut cells = Vec::from_iter(('A'..='X').flat_map(|c| [c; 100]).map(String::from));
        cells[0].push('\u{301}');
        cells[2399].clear();
        terminal.vt_write(format!("\x1b]8;;{uri}\x1b\\{}", cells.concat()).as_bytes());
        let keeps_text_and_a_link_prefix = |rows: &mut [Row], top: usize| {
            for (i, row) in rows.iter().enumerate() {
                let line = &cells[i.abs_diff(top) * 100..][..100];
                assert!(row.cells.iter().map(|c| &c.text).eq(line));
            }
            assert!(rows[23 - top].cells[99].hyperlink.is_empty());
            let mut linked: Vec<_> = rows
                .iter_mut()
                .flat_map(|row| &mut row.cells)
                .filter(|cell| !cell.text.is_empty())
                .collect();
            let kept = linked.iter().take_while(|c| c.hyperlink == uri).count();
            assert!(kept > 0 && kept < linked.len());
            assert!(linked[kept..].iter().all(|c| c.hyperlink.is_empty()));
            // The first link left out is the one that would not fit.
            linked[kept].hyperlink.clone_from(&uri);
        };
        let mut extractor = FrameExtractor::new(false).unwrap();
        let mut frame = extractor.frame(1, &terminal).unwrap();
        frame.encode().unwrap();
        keeps_text_and_a_link_prefix(&mut frame.rows, 0);
        assert!(frame.encode().is_err());

        terminal.vt_write(&b"\r\n".repeat(24));
        let mut outcome = viewport_preview(&terminal, &extractor, VerticalDirection::Up).unwrap();
        encode_up(outcome.clone()).unwrap();
        let PreviewOutcome::Viewport {
            edge_reached: true,
            rows,
            ..
        } = &mut outcome
        else {
            panic!("the preview did not reach the oldest row");
        };
        assert_eq!(rows.len(), 24);
        keeps_text_and_a_link_prefix(rows, 23);
        assert!(encode_up(outcome).is_err());
    }

    /// A frame whose cell text exceeds its budget keeps every cell's first
    /// codepoint and full text in reading order while it fits, before any
    /// link (ORB-C6). A full screen of cells with 64 combining marks passes
    /// the 4 MiB budget; a small budget keeps the debug build fast.
    #[test]
    fn cell_text_over_the_frame_budget_keeps_first_codepoints() {
        let mut terminal = Terminal::new(10, 5).unwrap();
        let marked = format!("a{}", "\u{20D0}".repeat(64));
        let uri = format!("https://example.test/{}", "x".repeat(130));
        terminal.vt_write(
            format!(
                "\x1b]8;;{uri}\x1b\\{marked}\x1b]8;;\x1b\\{}",
                marked.repeat(48)
            )
            .as_bytes(),
        );
        let mut extractor = FrameExtractor::new(false).unwrap();
        let whole = extractor
            .frame(1, &terminal)
            .unwrap()
            .encode()
            .unwrap()
            .len();
        let extra = marked.len() - 1;
        let budget = whole - 49 * extra - uri.len() + 3 * extra + 100;
        let frame = extractor.frame_within(1, &terminal, budget).unwrap();
        let cells: Vec<_> = frame.rows.iter().flat_map(|row| &row.cells).collect();
        assert!(cells[..3].iter().all(|cell| cell.text == marked));
        assert!(cells[3..49].iter().all(|cell| cell.text == "a"));
        assert!(cells.iter().all(|cell| cell.hyperlink.is_empty()));
        assert!(frame.encode().unwrap().len() <= budget);
    }

    /// Rows read directly from libghostty's screen equal the canonical frame's
    /// rows, for rich text that keeps protection, spacer-head and wide-cell
    /// width roles, colors and a hyperlink, before and after a resize reflows
    /// it (ORB-C6).
    #[test]
    fn direct_rows_match_rich_canonical_frame_rows() {
        let mut terminal = Terminal::new(12, 4).unwrap();
        terminal.set_scrollback_max_bytes(Some(100)).unwrap();
        terminal.vt_write(
            "\x1b]8;;https://example.test\x1b\\\x1b[1\"q\x1b[1;38;2;12;34;56;48;5;17mAe\u{301}界1234567界wrap-me-long\x1b[0m\x1b[0\"q\x1b]8;;\x1b\\\r\n\x1b[48;2;5;6;7m\x1b[2K\x1b[0m\r\nplain\r\ntail-1\r\ntail-2\r\ntail-3"
                .as_bytes(),
        );
        let mut extractor = FrameExtractor::new(false).unwrap();
        let mut frame_at_top = |terminal: &mut Terminal<'static, '_>, revision| {
            terminal.scroll_viewport(ScrollViewport::Top).unwrap();
            let frame = extractor.frame(revision, terminal).unwrap();
            session::encode_server_message(&ServerMessage::Frame(Box::new(frame.clone()))).unwrap();
            for (y, expected) in frame.rows.iter().enumerate() {
                let direct = direct_row(&extractor, terminal, y as u32, frame.dimensions.cols);
                assert_eq!(direct, *expected, "row {y} at revision {revision}");
            }
            frame
        };

        let frame = frame_at_top(&mut terminal, 1);
        let cells = || frame.rows.iter().flat_map(|row| &row.cells);
        assert!(frame.rows.iter().any(|row| row.wrapped));
        assert!(cells().any(|cell| cell.hyperlink == "https://example.test"));
        assert!(cells().any(|cell| cell.style.protected));
        assert!(cells().any(|cell| {
            cell.style.foreground
                == StyleColor::Rgb(Rgb {
                    r: 12,
                    g: 34,
                    b: 56,
                })
        }));
        assert!(
            cells().any(|cell| cell.style.background == StyleColor::Rgb(Rgb { r: 0, g: 0, b: 95 }))
        );
        assert!(
            cells().any(|cell| cell.style.background == StyleColor::Rgb(Rgb { r: 5, g: 6, b: 7 }))
        );
        assert!(cells().any(|cell| cell.text == "e\u{301}"));
        assert!(cells().any(|cell| cell.width == CellWidth::Wide));
        assert!(cells().any(|cell| cell.width == CellWidth::SpacerTail));
        assert!(cells().any(|cell| cell.width == CellWidth::SpacerHead));

        // Narrower columns reflow the wrapped rich text; its rows still match
        // and keep their protection and hyperlink.
        terminal.resize(9, 4, 8, 16).unwrap();
        let reflowed = frame_at_top(&mut terminal, 2);
        assert_eq!(reflowed.dimensions.cols, 9);
        let cells = || reflowed.rows.iter().flat_map(|row| &row.cells);
        assert!(reflowed.rows.iter().filter(|row| row.wrapped).count() >= 2);
        assert!(cells().any(|cell| cell.style.protected));
        assert!(cells().any(|cell| cell.hyperlink == "https://example.test"));
    }

    #[test]
    fn reused_frames_clear_the_continuation_when_the_previous_row_unwraps() {
        let flags = |row: &Row| (row.wrapped, row.wrap_continuation);
        let cases = [
            ("abc", "\x1b[P"),
            ("abc", "\x1b[K"),
            ("abc", "\x1b[2K"),
            ("a界", "\x1b[2K"),
        ];
        let results = cases.map(|(input, edit)| {
            let mut terminal = Terminal::new(2, 2).unwrap();
            terminal.vt_write(input.as_bytes());
            terminal.vt_write(b"\x1b[H");
            let mut extractor = FrameExtractor::new(false).unwrap();
            let before = extractor.frame(1, &terminal).unwrap();
            assert!(before.rows[0].wrapped && before.rows[1].wrap_continuation);

            if input == "a界" {
                assert_eq!(before.rows[0].cells[1].width, CellWidth::SpacerHead);
            }
            terminal.vt_write(edit.as_bytes());
            let reused = extractor.frame(2, &terminal).unwrap();
            let mut fresh = FrameExtractor::new(false).unwrap();
            let fresh = fresh.frame(2, &terminal).unwrap();
            let direct = direct_row(&extractor, &terminal, 1, 2);
            assert!(!reused.rows[0].wrapped);
            reused.encode().unwrap();
            assert_eq!(fresh.rows[1], direct);
            (flags(&reused.rows[1]), flags(&direct))
        });
        assert_eq!(results, [((false, false), (false, false)); 4]);
    }

    /// A frame's scroll position follows libghostty's viewport through output
    /// below a held viewport, the alternate screen, reflow, byte-budget
    /// eviction, `CSI 3 J` and reset (ORB-C8).
    #[test]
    fn scroll_position_follows_reflow_eviction_and_clears() {
        let mut terminal = Terminal::new(8, 4).unwrap();
        terminal.set_scrollback_max_bytes(Some(64 * 1024)).unwrap();
        let mut extractor = FrameExtractor::new(false).unwrap();
        let mut frame = |terminal: &Terminal<'static, '_>| extractor.frame(0, terminal).unwrap();
        let position = |rows_from_live, history_rows| ScrollPosition {
            rows_from_live,
            history_rows,
        };
        for line in 0..100 {
            terminal.vt_write(format!("{line:07}\r\n").as_bytes());
        }
        assert_eq!(frame(&terminal).scroll_position, position(0, 97));

        // Output below a held viewport keeps its rows and deepens it.
        terminal.scroll_viewport(ScrollViewport::Delta(-3)).unwrap();
        let held = frame(&terminal);
        assert_eq!(held.scroll_position, position(3, 97));
        terminal.vt_write(b"0000100\r\n0000101\r\n");
        let output = frame(&terminal);
        assert_eq!(output.rows, held.rows);
        assert_eq!(output.scroll_position, position(5, 99));

        // The alternate screen has no history; leaving it restores the primary viewport.
        terminal.vt_write(b"\x1b[?1049hAlternate");
        assert_eq!(frame(&terminal).scroll_position, position(0, 0));
        terminal.vt_write(b"\x1b[?1049l");
        let primary = frame(&terminal);
        assert_eq!(primary.scroll_position, output.scroll_position);
        assert_eq!(primary.rows, output.rows);

        // Narrower columns reflow history into more rows.
        terminal.resize(4, 4, 8, 16).unwrap();
        let reflowed = frame(&terminal).scroll_position;
        assert!(reflowed.history_rows > primary.scroll_position.history_rows);
        assert!(reflowed.rows_from_live > primary.scroll_position.rows_from_live);

        // Output past the byte budget evicts the oldest rows under a viewport
        // held at the top. Wider rows fill libghostty's pages in fewer rows,
        // each of which costs about a millisecond in a debug build.
        terminal.resize(80, 4, 8, 16).unwrap();
        terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        let oldest = frame(&terminal);
        for line in 102..1_602 {
            terminal.vt_write(format!("{line:07}\r\n").as_bytes());
        }
        let evicted = frame(&terminal);
        assert!(evicted.scroll_position.history_rows < 1_500);
        assert_eq!(
            evicted.scroll_position.rows_from_live,
            evicted.scroll_position.history_rows
        );
        assert_ne!(evicted.rows, oldest.rows);

        // CSI 3 J and reset leave no history.
        terminal.scroll_viewport(ScrollViewport::Bottom).unwrap();
        assert_eq!(frame(&terminal).scroll_position.rows_from_live, 0);
        terminal.vt_write(b"\x1b[3J");
        assert_eq!(frame(&terminal).scroll_position, position(0, 0));
        terminal.vt_write(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n");
        terminal.scroll_viewport(ScrollViewport::Delta(-1)).unwrap();
        let refilled = frame(&terminal).scroll_position;
        assert!(refilled.history_rows > 0 && refilled.rows_from_live == 1);
        terminal.vt_write(b"\x1bc");
        assert_eq!(frame(&terminal).scroll_position, position(0, 0));
    }

    #[test]
    fn vertical_preview_reads_history_nearest_first() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        terminal
            .set_scrollback_max_bytes(Some(SCROLLBACK_BUDGET_BYTES))
            .unwrap();
        terminal.vt_write(
            b"\x1b]8;;https://example.test\x1b\\one\x1b]8;;\x1b\\\r\n\x1b]8;;http://x/\xff\x1b\\two\x1b]8;;\x1b\\\r\nthree\r\nlongerthan8\r\nlast",
        );
        let extractor = FrameExtractor::new(false).unwrap();
        let text = |row: &Row| {
            row.cells
                .iter()
                .map(|cell| cell.text.as_str())
                .collect::<String>()
        };
        let up = viewport_preview(&terminal, &extractor, VerticalDirection::Up).unwrap();
        let encoded = encode_up(up).unwrap();
        let ServerMessage::VerticalPreview(VerticalPreview {
            outcome:
                PreviewOutcome::Viewport {
                    cols: 8,
                    edge_reached: false,
                    rows,
                },
            ..
        }) = session::decode_server_message(&encoded).unwrap()
        else {
            panic!("preview was not a canonical viewport window");
        };
        let rows: Vec<_> = rows.iter().map(|row| (text(row), row.wrapped)).collect();
        assert_eq!(rows, [("longerth".into(), true), ("three".into(), false)]);

        let oldest = direct_row(&extractor, &terminal, 0, 8);
        assert_eq!(text(&oldest), "one");
        assert_eq!(oldest.cells[0].hyperlink, "https://example.test");
        // A URI that is not UTF-8 is no link, and the text stays.
        let invalid = direct_row(&extractor, &terminal, 1, 8);
        assert_eq!(
            (text(&invalid).as_str(), invalid.cells[0].hyperlink.as_str()),
            ("two", "")
        );
        assert_eq!(
            viewport_preview(&terminal, &extractor, VerticalDirection::Down).unwrap(),
            PreviewOutcome::Viewport {
                cols: 8,
                edge_reached: true,
                rows: Vec::new(),
            }
        );
    }

    /// Each line loses its trailing spaces and the text its trailing blank
    /// lines; every control but line feeds becomes U+FFFD.
    #[test]
    fn plain_lines_trim_spaces_and_replace_controls() {
        assert_eq!(
            plain_lines("a\u{1b}b\tc\u{85}\r\nd \u{301}  \n  \n\n"),
            "a\u{fffd}b\u{fffd}c\u{fffd}\u{fffd}\nd \u{301}"
        );
    }

    /// Selects screen cells `from..=to`, in either order.
    fn select(terminal: &Terminal<'static, 'static>, from: (u16, u32), to: (u16, u32)) {
        let at = |(x, y)| terminal.grid_ref(Point::Screen(Coordinate { x, y }));
        let selection = Selection::new(terminal, at(from).unwrap(), at(to).unwrap(), false);
        terminal.set_selection(Some(selection)).unwrap();
    }

    /// Each row's marks: `#` kept text, `.` a blank or stub, `~` a spacer,
    /// `-` unmarked, without trailing unmarked cells or rows.
    fn masks(frame: &Frame) -> Vec<String> {
        let mark = |cell: &ProtocolCell| match cell {
            cell if !cell.style.selected => '-',
            cell if matches!(cell.width, CellWidth::SpacerHead | CellWidth::SpacerTail) => '~',
            cell if !cell.text.contains(|c| c != ' ') => '.',
            _ => '#',
        };
        let row = |row: &Row| row.cells.iter().map(mark).collect::<String>();
        let mut masks: Vec<_> = frame.rows.iter().map(row).collect();
        masks
            .iter_mut()
            .for_each(|mask| mask.truncate(mask.trim_end_matches('-').len()));
        while masks.last().is_some_and(String::is_empty) {
            masks.pop();
        }
        masks
    }

    /// The text the marks spell: a blank as a space, which on a wrapped row
    /// waits for later text; the final blank of a line-ending or empty row as
    /// its line break; and a full row's break before later marks.
    fn spelled(frame: &Frame) -> String {
        let (mut text, mut spaces) = (String::new(), String::new());
        let kept = |cell: &ProtocolCell| cell.text.contains(|c| c != ' ');
        for (y, row) in frame.rows.iter().enumerate() {
            let marked: Vec<_> = row.cells.iter().filter(|c| c.style.selected).collect();
            let empty = marked.iter().all(|cell| cell.text.is_empty());
            for (index, cell) in marked.iter().enumerate() {
                if matches!(cell.width, CellWidth::SpacerHead | CellWidth::SpacerTail) {
                    continue;
                }
                if kept(cell) {
                    text += &std::mem::take(&mut spaces);
                    text += &cell.text;
                } else if index + 1 == marked.len() && (!row.wrapped || empty) {
                    if !row.wrapped {
                        text += &std::mem::take(&mut spaces);
                    }
                    text.push('\n');
                } else {
                    spaces.push(' ');
                }
            }
            let full =
                matches!(marked.last(), Some(c) if c.width == CellWidth::SpacerTail || kept(c));
            let later = frame.rows[y + 1..].iter().flat_map(|row| &row.cells);
            if !row.wrapped && full && later.into_iter().any(|cell| cell.style.selected) {
                text.push('\n');
            }
        }
        text
    }

    /// A selection marks exactly what its copy keeps, plus one cell for each
    /// line break the copy holds: the marks spell the copied text (ORB-C9).
    #[test]
    fn the_highlight_spells_the_copy_with_one_stub_per_line_break() {
        let short = "ab\r\ncdef\r\ng";
        let (long, edge) = ("xxxxxxxxxxxxxx\r\ny", "xxxxxxxxxx   \r\nz");
        let spaces = "abcdefg      \r\nz";
        // A wrapped row erased after the fact still breaks the line, which
        // drops the space before it.
        let erased = "abcdefg hijklmnop\x1b[2;8H\x1b[1K";
        // An unwritten cell before a wide character's wrap carries past the
        // erased row and copies as a space before the next text.
        let unwritten = "abcdef\x1b[8G界hijklmp\x1b[2;8H\x1b[1K";
        // A written space is trimmed, and the wide character's spacer skipped.
        let written = "abcdef \x1b[8G界hijklmp\x1b[2;8H\x1b[1K";
        let broken = "ab\r\n123456789\x1b[2;8H\x1b[1K";
        let broken_mark = "a \u{301}  \r\n12345678 \u{301}  \x1b[2;8H\x1b[1K";
        let broken_lead = "ab\r\n123456789\x1b[2;8H\x1b[1K\x1b[3;1H\x1b[X\x1b[3;3H9";
        let two_soft = "abcdef\x1b[8G界12345678901234p\x1b[2;8H\x1b[1K\x1b[3;8H\x1b[1K";
        let two_hard = "abcdef\x1b[8G界\r\n12345678p\x1b[2;8H\x1b[1K\x1b[3;8H\x1b[1K";
        let head_start = "abcdefg界\r\n123456789\x1b[3;8H\x1b[1K";
        let il_shift = "abcdef\x1b[8G界12345678\x1b[2;4r\x1b[2;1H\x1b[L";
        let scroll_adj = "ab\r\n123456789\x1b[2;4r\x1b[4;1H\n";
        let scroll_head = "abcdef\x1b[8G界\x1b[2;4r\x1b[2;1H\x1b[L123456789\x1b[4;1H\n";
        let scroll_gap = "x\r\nx\r\nabcdef\x1b[8G界\x1b[2;3r\x1b[3;1H\n";
        for (cols, text, from, to, expected) in [
            (10, short, (0, 0), (9, 2), &["##.", "####.", "#"][..]),
            (10, short, (9, 2), (0, 0), &["##.", "####.", "#"]),
            (10, "ab\r\n\r\ncd", (0, 0), (9, 2), &["##.", ".", "##"]),
            (10, "ab   \r\ncd", (0, 0), (9, 1), &["##.", "##"]),
            (10, long, (0, 0), (9, 2), &["##########", "####.", "#"]),
            (10, "abcdefg   hij", (0, 0), (9, 1), &["#######...", "###"]),
            (10, "abcdefg   hij", (0, 0), (9, 0), &["#######"]),
            (10, edge, (0, 0), (9, 2), &["##########", ".", "#"]),
            (10, spaces, (0, 0), (9, 2), &["#######", ".", "#"]),
            (10, "a界\r\nb", (0, 0), (9, 1), &["##~.", "#"]),
            (10, "a界b", (0, 0), (1, 0), &["##~"]),
            (10, "a界b", (2, 0), (3, 0), &["-#~#"]),
            (4, "abc界", (0, 0), (3, 1), &["###~", "#~"]),
            (4, "abc界", (0, 0), (2, 0), &["###"]),
            (4, "abc界\r\nd", (3, 0), (3, 2), &["", "#~.", "#"]),
            (4, "abc界\r\nd", (0, 0), (3, 0), &["###~", "#~"]),
            (4, "abc界\r\nd", (3, 0), (3, 0), &["", "#~"]),
            (10, "abcdefghij\r\nk", (0, 0), (9, 1), &["##########", "#"]),
            (4, "ab界\r\nz", (0, 0), (3, 1), &["###~", "#"]),
            (10, "ab\r\ncd", (5, 0), (9, 1), &["-----.", "##"]),
            (10, "ab\r\ncd", (0, 0), (8, 1), &["##.", "##"]),
            (10, "a\tb", (0, 0), (9, 0), &["#.......#"]),
            (10, "a  b", (1, 0), (2, 0), &[]),
            (10, "ab\r\n   ", (0, 0), (9, 1), &["##"]),
            (10, "ab \u{301}\r\nc", (0, 0), (9, 1), &["###.", "#"]),
            (10, "a \u{301}b", (0, 0), (9, 0), &["###"]),
            (10, "\u{10EEEE}\r\nb", (0, 0), (9, 1), &["..", "#"]),
            (8, erased, (0, 0), (7, 2), &["#######", ".", "#"]),
            (8, erased, (0, 0), (7, 1), &["#######"]),
            (8, unwritten, (0, 0), (7, 2), &["######.", ".", "#"]),
            (8, written, (0, 0), (7, 2), &["######", ".", "#"]),
            (8, broken, (0, 0), (7, 2), &["##.", ".", "#"]),
            (8, broken, (7, 2), (0, 0), &["##.", ".", "#"]),
            (8, broken_mark, (0, 0), (7, 2), &["##.", ".", "#"]),
            (8, broken_lead, (0, 0), (7, 2), &["##.", ".", "..#"]),
            (8, two_soft, (0, 0), (7, 3), &["######.", ".", ".", "#"]),
            (8, two_hard, (0, 0), (7, 3), &["######", ".", ".", "#"]),
            (8, head_start, (7, 0), (7, 3), &["", "#~.", ".", "#"]),
            (8, broken, (1, 0), (7, 2), &["-#.", ".", "#"]),
            (
                8,
                il_shift,
                (0, 0),
                (7, 3),
                &["######.", ".", "#~######", "##"],
            ),
            (8, scroll_adj, (0, 0), (7, 1), &["##.", "#"]),
            (8, scroll_head, (0, 0), (7, 1), &["######.", "#"]),
            (8, scroll_gap, (0, 1), (7, 3), &["", "######", ".", "#~"]),
        ] {
            let mut terminal = Terminal::new(cols, 4).unwrap();
            terminal.vt_write(text.as_bytes());
            select(&terminal, from, to);
            let mut extractor = FrameExtractor::new(true).unwrap();
            let frame = extractor.frame(1, &terminal).unwrap();
            assert_eq!(masks(&frame), expected, "{text:?} {from:?} {to:?}");
            // The placeholder's text reaches clients blank (ORB-C16).
            let copied = format_selection(&terminal)
                .unwrap()
                .replace(PLACEHOLDER, " ");
            assert_eq!(spelled(&frame), copied, "{text:?}");
            // Each mark lies in the row's selected range as libghostty renders
            // it, or is the second cell of a marked wide character.
            let snapshot = extractor.state.update(&terminal).unwrap();
            let mut ranges = extractor.rows.update(&snapshot).unwrap();
            for (y, row) in frame.rows.iter().enumerate() {
                let range = ranges.next().unwrap().selection().unwrap();
                for (x, cell) in row.cells.iter().enumerate() {
                    let inside = range.is_some_and(|r| (r.start_x..=r.end_x).contains(&(x as u16)));
                    let tail = cell.width == CellWidth::SpacerTail
                        && x > 0
                        && row.cells[x - 1].style.selected;
                    assert!(
                        !cell.style.selected || inside || tail,
                        "{text:?} at {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn blank_continuation_ending_a_wrap_drops_trailing_blanks() {
        let mut terminal = Terminal::new(4, 4).unwrap();
        terminal.vt_write(b"ABCDE\x1b[?2J\x1b[HAB\x1b[3r\x1b[4;4Habcdef");
        let history = crate::history::read(&terminal, 0).unwrap().text;
        select(&terminal, (0, 0), (3, 3));
        let copy = format_selection(&terminal).unwrap();
        assert_eq!([history, copy], ["AB\nbcdef"; 2]);
        let mut extractor = FrameExtractor::new(false).unwrap();
        let frame = extractor.frame(1, &terminal).unwrap();
        assert_eq!(masks(&frame), ["##", ".", "####", "#"]);
    }

    #[test]
    fn plain_text_drops_unwritten_cells_across_hard_breaks() {
        let mut hist = Terminal::new(8, 4).unwrap();
        hist.vt_write(b"ab\r\n123456789\x1b[2;8H\x1b[1K");
        assert_eq!(crate::history::read(&hist, 0).unwrap().text, "ab\n\n9");
        let multi = &b"ab\r\n12345678c\r\n123456789\x1b[2;8H\x1b[1K\x1b[4;8H\x1b[1K"[..];
        let end_head = &b"ab\r\n\x1b[8G\xe7\x95\x8c"[..];
        let indent = &b"fn a()\r\n\r\n    let x = 1;"[..];
        for (cols, rows, bytes, from, to, expected) in [
            (8, 5, multi, (0, 0), (7, 4), "ab\n\nc\n\n9"),
            (8, 4, end_head, (0, 0), (7, 1), "ab\n\n界"),
            (20, 4, indent, (0, 0), (19, 2), "fn a()\n\n    let x = 1;"),
        ] {
            let mut terminal = Terminal::new(cols, rows).unwrap();
            terminal.vt_write(bytes);
            select(&terminal, from, to);
            assert_eq!(format_selection(&terminal).unwrap(), expected);
        }
    }

    /// Below the viewport, what the copy reads decides the bottom row's line
    /// break and soft wrap, until output may change it (ORB-C9).
    #[test]
    fn a_selection_past_the_viewport_bottom_keeps_only_what_follows() {
        // A reversed selection, whose end is the one below the viewport.
        let open = |rest: &str, end| {
            let mut terminal = Terminal::new(10, 4).unwrap();
            terminal.set_scrollback_max_bytes(Some(4096)).unwrap();
            terminal.vt_write(format!("a0\r\na1\r\na2\r\n{rest}").as_bytes());
            select(&terminal, end, (0, 1));
            terminal.scroll_viewport(ScrollViewport::Top).unwrap();
            (terminal, FrameExtractor::new(false).unwrap())
        };
        for (rest, end, bottom) in [
            ("a3\r\na4\r\na5", (1, 5), "##."),
            ("a3\r\n\r\n\r\n\r\n\r\nz", (9, 6), "##"),
            ("a3\r\n   \r\nz", (9, 4), "##"),
            ("abcdefg     hij", (9, 4), "#######..."),
            ("abcdefg      \r\nz", (0, 5), "#######"),
            // A drag ending on the spacer before a wrapped wide character
            // copies the character below the viewport.
            ("xxxxxxxxx界\r\nz", (9, 3), "#########~"),
            // An erased wrapped row's break, flushed by a trailing space, is
            // no kept text for the bottom row's line.
            (
                "abcdefghi 0123456789 \x1b[3;10H\x1b[1K",
                (0, 5),
                "#########",
            ),
            // Nor is the text after that break.
            (
                "abcdefghi 0123456789 z\x1b[3;10H\x1b[1K",
                (9, 5),
                "#########",
            ),
            // An unwritten cell carries past an erased row below it.
            (
                "abcdefgh\x1b[10G界klmnopqrz\x1b[3;10H\x1b[1K",
                (9, 5),
                "########.",
            ),
            // The 64-row chunk ending on an erased row still ends the line.
            (
                &format!("abcdefghi {}z\x1b[3;10H\x1b[1K", " ".repeat(640)),
                (9, 68),
                "#########",
            ),
        ] {
            let (terminal, mut extractor) = open(rest, end);
            let frame = extractor.frame(1, &terminal).unwrap();
            assert_eq!(masks(&frame)[3], bottom, "{rest:?}");
            let copied = format_selection(&terminal).unwrap();
            assert!(copied.starts_with(&spelled(&frame)), "{rest:?} {copied:?}");
        }
        let (wide, _) = open("xxxxxxxxx界\r\nz", (9, 3));
        assert_eq!(format_selection(&wide).unwrap(), "a1\na2\nxxxxxxxxx界");
        // Output into the rows below once reported, or a new selection end,
        // renews what the bottom row shows.
        let (mut terminal, mut extractor) = open("a3\r\n\r\n\r\n\r\n\r\nz", (9, 6));
        assert_eq!(masks(&extractor.frame(1, &terminal).unwrap())[3], "##");
        terminal.vt_write(b"\x1b[2;1Hq");
        terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        assert_eq!(masks(&extractor.frame(2, &terminal).unwrap())[3], "##");
        extractor.below = None;
        assert_eq!(masks(&extractor.frame(3, &terminal).unwrap())[3], "##.");
        select(&terminal, (9, 4), (0, 1));
        assert_eq!(masks(&extractor.frame(4, &terminal).unwrap())[3], "##");
    }
}
