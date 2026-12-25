//! The PTY child and the terminal that reads its output.

use crate::{
    Timer,
    boundary::{Effect, Foreground, TickState},
    errno,
    frame::{FrameExtractor, SCROLLBACK_BUDGET_BYTES, title_and_directory, viewport_preview},
    input::encode_input,
    platform,
    pointer::{Pointer, phase_position},
    status::{Records, Turn},
};
use libghostty_vt::{
    Terminal,
    color::Rgb as RgbColor,
    effect::{ClipboardLocation as GhosttyClipboardLocation, ClipboardWrite, ClipboardWriteError},
    mode::Mode,
    report::SizeReportSize,
    screen::Screen as GhosttyScreen,
    terminal::ScrollViewport,
};
use orbit_protocol::{
    Frame, MAX_CELLS,
    management::{LeaseInput, Refusal},
    session::{
        self, ClientMessage, ClipboardLocation, Metadata, ScrollOutcome, ServerMessage,
        VerticalDirection, WheelOutcome,
    },
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    process::{Child, Command, ExitStatus, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

/// Client input and terminal replies wait here for the PTY, bounded at
/// one maximum paste plus a bracketed-paste frame.
const MAX_PTY_WRITE_BYTES: usize = session::MAX_PASTE_BYTES + 16;

const DEFAULT_FOREGROUND: RgbColor = RgbColor {
    r: 255,
    g: 255,
    b: 255,
};
const DEFAULT_BACKGROUND: RgbColor = RgbColor { r: 0, g: 0, b: 0 };

/// The pause before reading a hung-up PTY again.
const PTY_EIO_RETRY_DELAY: Duration = Duration::from_millis(10);

/// Bounds shutdown reads so a surviving writing descendant cannot pin the
/// host past ORB-C12's deadlines.
const MAX_SHUTDOWN_PTY_READS: usize = 64;

/// Bytes waiting for the PTY: client input and libghostty's replies to the
/// child's queries, in one order.
#[derive(Clone, Default)]
pub(crate) struct PtyWrites(Rc<RefCell<VecDeque<u8>>>);

impl PtyWrites {
    /// Whether `len` more bytes fit the queue.
    pub(crate) fn fits(&self, len: usize) -> bool {
        self.0.borrow().len().saturating_add(len) <= MAX_PTY_WRITE_BYTES
    }

    /// Queues bytes whole, or reports that they do not fit.
    pub(crate) fn push(&self, bytes: &[u8]) -> bool {
        if !self.fits(bytes.len()) {
            return false;
        }
        self.0.borrow_mut().extend(bytes);
        true
    }

    /// Drops every queued byte and its storage, once the PTY has closed.
    pub(crate) fn discard(&self) {
        drop(self.0.take());
    }
}

/// The bound on clipboard writes captured in one PTY turn.
const MAX_CLIPBOARD_WRITES: usize = 64;

/// The terminal's clipboard writes from one PTY turn, captured only while
/// Bend's last `Capture` turned capture on (ORB-C11). Each is
/// one nonempty UTF-8 `text/plain` text without NUL; together they stay under
/// 64 writes and one maximum copy, and a turn that passes either bound keeps
/// nothing more and marks the turn overflowed.
#[derive(Default)]
pub(crate) struct ClipboardWrites {
    enabled: bool,
    pub(crate) writes: VecDeque<(ClipboardLocation, String)>,
    pub(crate) overflowed: bool,
}

impl ClipboardWrites {
    fn capture(&mut self, write: &ClipboardWrite<'_>) -> Result<(), ClipboardWriteError> {
        if !self.enabled {
            return Err(ClipboardWriteError::Denied);
        }
        if self.overflowed {
            return Err(ClipboardWriteError::Busy);
        }
        // libghostty normalizes every destination to these three; the safe
        // API reports an unknown one as the standard clipboard.
        let location = match write.location() {
            GhosttyClipboardLocation::Standard => ClipboardLocation::Standard,
            GhosttyClipboardLocation::Selection => ClipboardLocation::Selection,
            GhosttyClipboardLocation::Primary => ClipboardLocation::Primary,
        };
        // A clear has no representation, and a write may carry several.
        let mut contents = write.contents();
        let (Some(content), None) = (contents.next(), contents.next()) else {
            return Err(ClipboardWriteError::Unsupported);
        };
        if content.mime != b"text/plain" {
            return Err(ClipboardWriteError::Unsupported);
        }
        let text =
            std::str::from_utf8(content.data).map_err(|_| ClipboardWriteError::InvalidData)?;
        if text.is_empty() || text.len() > session::MAX_COPY_BYTES || text.contains('\0') {
            return Err(ClipboardWriteError::InvalidData);
        }
        let bytes: usize = self.writes.iter().map(|(_, text)| text.len()).sum();
        if self.writes.len() >= MAX_CLIPBOARD_WRITES || bytes + text.len() > session::MAX_COPY_BYTES
        {
            self.overflowed = true;
            return Err(ClipboardWriteError::Busy);
        }
        self.writes.push_back((location, text.to_owned()));
        Ok(())
    }
}

/// One read of the PTY: the bytes fed to the terminal, its close, or nothing
/// to read yet.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PtyRead {
    Bytes(usize),
    Closed,
    Blocked,
}

pub(crate) struct Orbit {
    pub(crate) master: File,
    pub(crate) pid: u32,
    /// The command process group that counts as `Foreground::Child` (equals `pid`
    /// unless `--resume-stops` runs a job-control parent above the command).
    pub(crate) foreground_pid: u32,
    /// The direct child until it is reaped.
    pub(crate) child: Option<Child>,
    pub(crate) terminal: Terminal<'static, 'static>,
    pub(crate) extractor: FrameExtractor,
    pub(crate) hold: Timer,
    hold_armed: bool,
    surface: session::SurfaceSize,
    /// The size the PTY reports, which libghostty's size answers repeat:
    /// the text area of the client's last size, with zero-pixel cells until
    /// one arrives (ORB-C16). A program's own column switch, which resizes
    /// libghostty's grid, does not change it.
    pty_size: Rc<Cell<SizeReportSize>>,
    /// The child's exit status once it is reaped.
    reaped: Option<ExitStatus>,
    /// Bytes for the PTY, written as it drains so the host never waits on it.
    pub(crate) writes: PtyWrites,
    /// A terminal reply did not fit the queue; the session fails
    /// rather than drop part of an answer.
    reply_overflow: Rc<Cell<bool>>,
    /// The clipboard writes of the current PTY turn.
    pub(crate) clipboard: Rc<RefCell<ClipboardWrites>>,
    /// libghostty's gesture and the frozen copy.
    pub(crate) pointer: Pointer,
    /// The program status events of the current PTY turn.
    status_turn: Rc<RefCell<Turn>>,
    /// The program status records (ORB-C15).
    pub(crate) status: Records,
    /// When an attached client's key press or repeat, or paste, last wrote
    /// to the PTY; lease input refuses within its quiet window after it
    /// (ORB-C5).
    typed: Option<Instant>,
    /// How many queued bytes stand before the end of that typing while the
    /// PTY has not taken it all; 0 once it has.
    typed_queued: usize,
}

impl Orbit {
    /// Spawns the PTY child as the host's direct child after installing the
    /// terminal's launch defaults, which color resets restore.
    pub(crate) fn spawn(
        command: &[OsString],
        palette: Option<[RgbColor; 16]>,
        default_colors: Option<[RgbColor; 2]>,
        cols: u16,
        rows: u16,
        resume_stops: bool,
    ) -> io::Result<Self> {
        let mut terminal = Terminal::new(cols, rows).map_err(|_| errno(libc::EIO))?;
        // libghostty's render snapshot updates either colour only when both exist.
        let [foreground, background] =
            default_colors.unwrap_or([DEFAULT_FOREGROUND, DEFAULT_BACKGROUND]);
        terminal
            .set_default_fg_color(Some(foreground))
            .and_then(|terminal| terminal.set_default_bg_color(Some(background)))
            .map_err(|_| errno(libc::EIO))?;
        // Grapheme clustering (mode 2027) is on, as in Ghostty, and a reset keeps it.
        terminal
            .set_default_mode(Mode::GRAPHEME_CLUSTER, true)
            .map_err(|_| errno(libc::EIO))?;
        terminal
            .set_scrollback_max_bytes(Some(SCROLLBACK_BUDGET_BYTES))
            .map_err(|_| errno(libc::EIO))?;
        // libghostty stores Kitty images within its limit on each screen,
        // read only from the escape sequence itself, and with no PNG decoder
        // installed decodes none (ORB-C16).
        terminal
            .set_kitty_image_storage_limit(Some(10_000_000))
            .and_then(|terminal| terminal.set_kitty_image_from_file_allowed(false))
            .and_then(|terminal| terminal.set_kitty_image_temp_file_dir(None))
            .and_then(|terminal| terminal.set_kitty_image_from_shared_mem_allowed(false))
            .map_err(|_| errno(libc::EIO))?;
        if let Some(colors) = palette {
            let mut defaults = terminal
                .default_color_palette()
                .map_err(|_| errno(libc::EIO))?;
            defaults.0[..16].copy_from_slice(&colors);
            terminal
                .set_default_color_palette(Some(defaults))
                .map_err(|_| errno(libc::EIO))?;
        }
        // Orbit alone answers the child's terminal queries (ORB-C2).
        let writes = PtyWrites::default();
        let reply_overflow = Rc::new(Cell::new(false));
        let (replies, overflow) = (writes.clone(), Rc::clone(&reply_overflow));
        terminal
            .on_pty_write(move |_, bytes| {
                if !replies.push(bytes) {
                    overflow.set(true);
                }
            })
            .map_err(|_| errno(libc::EIO))?;
        let clipboard = Rc::new(RefCell::new(ClipboardWrites::default()));
        let captured = Rc::clone(&clipboard);
        terminal
            .on_clipboard_write(move |_, write| {
                let result = captured.borrow_mut().capture(&write);
                write.reply(result).finish();
            })
            .map_err(|_| errno(libc::EIO))?;
        // Setting the callback also makes libghostty answer the OSC 7501
        // support probe through the PTY write callback, in stream order.
        let status_turn = Rc::new(RefCell::new(Turn::default()));
        let (reports, prompts) = (Rc::clone(&status_turn), Rc::clone(&status_turn));
        terminal
            .on_program_status(move |_, report| reports.borrow_mut().report(report))
            .map_err(|_| errno(libc::EIO))?
            .on_semantic_prompt(move |_, event| prompts.borrow_mut().prompt(event))
            .map_err(|_| errno(libc::EIO))?;
        // libghostty answers CSI 14t, 16t, 18t and 19t, and mode 2048's
        // report when a program sets it, from the PTY's size.
        let pty_size = Rc::new(Cell::new(SizeReportSize {
            rows,
            columns: cols,
            cell_width: 0,
            cell_height: 0,
        }));
        let reported = Rc::clone(&pty_size);
        terminal
            .on_size(move |_| Some(reported.get()))
            .map_err(|_| errno(libc::EIO))?;
        // ORB-C16's internal switch is on: frames carry Kitty placements.
        let extractor = FrameExtractor::new(true)?;
        let hold = Timer::default();
        let (master, child, foreground_pid) = spawn_pty_child(command, cols, rows, resume_stops)?;
        let pid = child.id();
        Ok(Self {
            master,
            pid,
            foreground_pid,
            child: Some(child),
            terminal,
            extractor,
            hold,
            hold_armed: false,
            pty_size,
            surface: session::SurfaceSize {
                cols,
                rows,
                screen_width: u32::from(cols) * 10,
                screen_height: u32::from(rows) * 18,
                cell_width: 10,
                cell_height: 18,
                padding_top: 0,
                padding_bottom: 0,
                padding_left: 0,
                padding_right: 0,
            },
            reaped: None,
            writes,
            reply_overflow,
            clipboard,
            pointer: Pointer::default(),
            status_turn,
            status: Records::default(),
            typed: None,
            typed_queued: 0,
        })
    }

    /// Starts a PTY turn: no clipboard write or program status event from an
    /// earlier turn is retained or replayed.
    pub(crate) fn start_turn(&self) {
        let mut clipboard = self.clipboard.borrow_mut();
        clipboard.writes.clear();
        clipboard.overflowed = false;
        self.status_turn.take();
    }

    /// Whether the current PTY turn carried a prompt mark.
    pub(crate) fn status_marks(&self) -> bool {
        self.status_turn.borrow().marks()
    }

    /// Applies the current PTY turn's program status events as Bend's
    /// `StatusLifetime` decides.
    pub(crate) fn apply_status(&mut self, edge: bool, marks: bool) {
        let turn = self.status_turn.take();
        self.status.apply(turn, edge, marks);
    }

    /// Captures the terminal's clipboard writes from the next PTY turn on, or
    /// refuses them, as Bend's `Capture` decides.
    pub(crate) fn capture_clipboard(&self, on: bool) {
        self.clipboard.borrow_mut().enabled = on;
    }

    /// Reaps the child if it has exited and reports its exit code.
    pub(crate) fn try_reap(&mut self) -> io::Result<Option<u32>> {
        if self.reaped.is_none() {
            self.reaped = self
                .child
                .as_mut()
                .ok_or_else(|| errno(libc::ECHILD))?
                .try_wait()?;
            if self.reaped.is_some() {
                self.child = None;
            }
        }
        Ok(self.reaped.map(child_code))
    }

    /// The reaped child's exact exit status.
    pub(crate) fn exit_status(&self) -> Option<ExitStatus> {
        self.reaped
    }

    /// Feeds one PTY read to the terminal and reports its length, or that the
    /// PTY has closed or has nothing to read.
    /// Linux reports EIO while no process holds the terminal open, which a
    /// live child may do briefly before reopening it, so EIO closes the PTY
    /// only after the direct child has exited (ORB-C1); until then it waits
    /// briefly, so a hung-up PTY cannot spin.
    pub(crate) fn read_into(&mut self, data: &mut [u8]) -> io::Result<PtyRead> {
        loop {
            match self.master.read(data) {
                Ok(0) => return Ok(PtyRead::Closed),
                Ok(len) => {
                    let watched = self.pointer.watch(&self.terminal)?;
                    self.terminal.vt_write(&data[..len]);
                    self.sync_surface_after_output()?;
                    self.extractor.below = None;
                    if let Some(tracked_before) = watched {
                        self.pointer.after_output(&self.terminal, tracked_before)?;
                    }
                    if self.reply_overflow.get() {
                        return Err(errno(libc::ENOBUFS));
                    }
                    return Ok(PtyRead::Bytes(len));
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(PtyRead::Blocked);
                }
                Err(error) if error.raw_os_error() == Some(libc::EIO) => {
                    if self.try_reap()?.is_some() {
                        return Ok(PtyRead::Closed);
                    }
                    thread::sleep(PTY_EIO_RETRY_DELAY);
                    return Ok(PtyRead::Blocked);
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Reads and discards pending PTY output during shutdown, ignoring errors.
    pub(crate) fn discard_shutdown_output(&mut self) {
        let mut data = [0; 8192];
        for _ in 0..MAX_SHUTDOWN_PTY_READS {
            match self.master.read(&mut data) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    }

    /// Whether queued bytes wait for the PTY to drain.
    pub(crate) fn writes_pending(&self) -> bool {
        !self.writes.0.borrow().is_empty()
    }

    /// Writes queued bytes until the PTY would block. A closed PTY discards
    /// them; the read side reports the close.
    pub(crate) fn flush_writes(&mut self) -> io::Result<()> {
        let mut writes = self.writes.0.borrow_mut();
        while !writes.is_empty() {
            let (front, back) = writes.as_slices();
            let bytes = if front.is_empty() { back } else { front };
            match self.master.write(bytes) {
                Ok(0) => writes.clear(),
                Ok(written) => {
                    crate::host::bench_trace("pty_write", written);
                    drop(writes.drain(..written));
                    // The typing's last byte reached the PTY now (ORB-C5).
                    if self.typed_queued > 0 && self.typed_queued <= written {
                        self.typed = Some(Instant::now());
                    }
                    self.typed_queued = self.typed_queued.saturating_sub(written);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.raw_os_error() == Some(libc::EIO) => writes.clear(),
                Err(error) => return Err(error),
            }
        }
        if writes.is_empty() {
            self.typed_queued = 0;
        }
        Ok(())
    }

    /// Resizes the PTY and the terminal. The PTY's pixel fields hold the
    /// text area, without the surface's padding (ORB-C16).
    fn resize(&mut self, size: session::SurfaceSize) -> io::Result<()> {
        let pixels = |cells: u16, cell: u32| {
            u16::try_from(u32::from(cells).saturating_mul(cell)).unwrap_or(u16::MAX)
        };
        platform::set_window_size(
            &self.master,
            size.cols,
            size.rows,
            pixels(size.cols, size.cell_width),
            pixels(size.rows, size.cell_height),
        )?;
        self.pty_size.set(SizeReportSize {
            rows: size.rows,
            columns: size.cols,
            cell_width: size.cell_width,
            cell_height: size.cell_height,
        });
        self.terminal
            .resize(size.cols, size.rows, size.cell_width, size.cell_height)
            .map_err(|_| errno(libc::EIO))?;
        self.surface = size;
        Ok(())
    }

    /// Reports libghostty's synchronized-output mode. The bound is armed once
    /// while the mode is set and cleared when it is not.
    pub(crate) fn synchronized(&mut self, bound_ms: u32) -> io::Result<bool> {
        if bound_ms == 0 {
            return Err(errno(libc::EINVAL));
        }
        let held = self
            .terminal
            .mode(Mode::SYNC_OUTPUT)
            .map_err(|_| errno(libc::EIO))?;
        if held != self.hold_armed {
            self.hold.set(held.then_some(bound_ms));
            self.hold_armed = held;
        }
        Ok(held)
    }

    /// Ends a synchronized update and clears its bound; reports whether one was held.
    pub(crate) fn release(&mut self) -> io::Result<bool> {
        let held = self
            .terminal
            .mode(Mode::SYNC_OUTPUT)
            .map_err(|_| errno(libc::EIO))?;
        if held {
            self.terminal
                .set_mode(Mode::SYNC_OUTPUT, false)
                .map_err(|_| errno(libc::EIO))?;
        }
        if self.hold_armed {
            self.hold.set(None);
            self.hold_armed = false;
        }
        Ok(held)
    }

    /// Whether the terminal tracks the mouse, so a pointer sequence without
    /// Shift goes to it.
    pub(crate) fn tracking(&self) -> io::Result<bool> {
        self.terminal
            .is_mouse_tracking()
            .map_err(|_| errno(libc::EIO))
    }

    /// Keeps PTY-driven grid resizes within MAX_CELLS (ORB-C6) and syncs the
    /// pointer surface to the live grid without changing pty_size (ORB-C16).
    fn sync_surface_after_output(&mut self) -> io::Result<()> {
        let eio = |_| errno(libc::EIO);
        let s = &mut self.surface;
        let mut cols = self.terminal.cols().map_err(eio)?;
        let rows = self.terminal.rows().map_err(eio)?;
        if usize::from(cols) * usize::from(rows) > MAX_CELLS {
            cols = (MAX_CELLS / usize::from(rows)) as u16;
            let sync = self.terminal.mode(Mode::SYNC_OUTPUT).map_err(eio)?;
            let in_band = self.terminal.mode(Mode::IN_BAND_RESIZE).map_err(eio)?;
            if in_band {
                self.terminal
                    .set_mode(Mode::IN_BAND_RESIZE, false)
                    .map_err(eio)?;
            }
            self.terminal
                .resize(cols, rows, s.cell_width, s.cell_height)
                .map_err(eio)?;
            if sync {
                self.terminal
                    .set_mode(Mode::SYNC_OUTPUT, true)
                    .map_err(eio)?;
            }
            if in_band {
                self.terminal
                    .set_mode(Mode::IN_BAND_RESIZE, true)
                    .map_err(eio)?;
            }
        }
        if cols != s.cols {
            s.cols = cols;
            s.screen_width = u32::from(cols)
                .saturating_mul(s.cell_width)
                .saturating_add(s.padding_left)
                .saturating_add(s.padding_right);
        }
        Ok(())
    }

    /// The mouse input a pointer phase sends the terminal on its route: a left
    /// press, motion or release at its position.
    pub(crate) fn pointer_input(&self, action: session::SelectionAction) -> io::Result<Vec<u8>> {
        let position = phase_position(action).ok_or_else(|| errno(libc::EINVAL))?;
        let (mouse_action, modifiers) = match action {
            session::SelectionAction::Begin { modifiers, .. } => {
                (session::MouseAction::Press, modifiers)
            }
            session::SelectionAction::Update { modifiers, .. } => {
                (session::MouseAction::Motion, modifiers)
            }
            session::SelectionAction::Finish { modifiers, .. } => {
                (session::MouseAction::Release, modifiers)
            }
            _ => return Err(errno(libc::EINVAL)),
        };
        let input = ClientMessage::Mouse(session::MouseEvent {
            action: mouse_action,
            button: Some(session::MouseButton::Left),
            modifiers,
            x: position.x,
            y: position.y,
        });
        encode_input(&self.terminal, self.surface, input)
    }

    /// Carries out a host phase; reports whether a selection is presented
    /// after it, or None if it failed.
    pub(crate) fn select_host(&mut self, action: session::SelectionAction) -> Option<bool> {
        self.pointer
            .host_phase(action, &self.terminal, self.surface)
            .ok()
    }

    /// Whether a tick has a valid edge position and tracked anchor.
    pub(crate) fn tick_state(
        &self,
        direction: VerticalDirection,
        position: session::SelectionPosition,
    ) -> io::Result<TickState> {
        Ok(
            if crate::pointer::selection_tick_point(direction, position, self.surface).is_none() {
                TickState::WrongEdge
            } else if !self.pointer.anchored(&self.terminal)? {
                TickState::AnchorLost
            } else {
                TickState::Fits
            },
        )
    }

    /// Carries out one selection tick and returns the scroll outcome and
    /// whether a selection is presented. A failed gesture is cleared.
    pub(crate) fn tick(
        &mut self,
        direction: VerticalDirection,
        position: session::SelectionPosition,
        revision: u64,
    ) -> io::Result<Option<(ServerMessage, bool)>> {
        let offset = |terminal: &Terminal<'static, 'static>| {
            terminal
                .scrollbar()
                .map(|scrollbar| scrollbar.offset)
                .map_err(|_| errno(libc::EIO))
        };
        let before = offset(&self.terminal)?;
        let Ok(presented) = self
            .pointer
            .tick(&self.terminal, direction, position, self.surface)
        else {
            return Ok(None);
        };
        let requested_rows = match direction {
            VerticalDirection::Up => -1,
            VerticalDirection::Down => 1,
        };
        let applied_rows = i16::try_from(i128::from(offset(&self.terminal)?) - i128::from(before))
            .ok()
            .filter(|&rows| rows == 0 || rows == requested_rows)
            .ok_or_else(|| errno(libc::EIO))?;
        let frame = self.frame(revision)?;
        let next = viewport_preview(&self.terminal, &self.extractor, direction)?;
        Ok(Some((
            ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                requested_rows,
                applied_rows,
                frame: Box::new(frame),
                next,
            }),
            presented,
        )))
    }

    /// Whether a host phase's position lies outside the viewport.
    pub(crate) fn outside(&self, action: session::SelectionAction) -> bool {
        phase_position(action)
            .and_then(|position| crate::pointer::viewport_point(position, self.surface))
            .is_none()
    }

    /// Whether the alternate screen is active.
    pub(crate) fn alternate(&self) -> io::Result<bool> {
        Ok(matches!(
            self.terminal
                .active_screen()
                .map_err(|_| errno(libc::EIO))?,
            GhosttyScreen::Alternate
        ))
    }

    /// Whether mouse tracking or alternate-screen mode 1007 routes the
    /// vertical wheel to the terminal.
    pub(crate) fn routed(&self) -> io::Result<bool> {
        let terminal = &self.terminal;
        Ok(terminal.is_mouse_tracking().map_err(|_| errno(libc::EIO))?
            || self.alternate()?
                && terminal
                    .mode(Mode::ALT_SCROLL)
                    .map_err(|_| errno(libc::EIO))?)
    }

    /// The observer's view at `revision`: the title and working directory.
    pub(crate) fn metadata(&self, revision: u64) -> Metadata {
        let (title, working_directory) = title_and_directory(&self.terminal);
        Metadata {
            revision,
            title: title.to_owned(),
            working_directory: working_directory.to_owned(),
        }
    }

    /// The current terminal at `revision`, which Bend names (ORB-C4).
    pub(crate) fn frame(&mut self, revision: u64) -> io::Result<Frame> {
        self.extractor.frame(revision, &self.terminal)
    }

    /// Commits one signed viewport move: libghostty clamps it at the history
    /// edges, and the outcome carries the frame at `revision`. No PTY input is
    /// sent.
    pub(crate) fn scroll(&mut self, rows: i16, revision: u64) -> io::Result<ServerMessage> {
        let applied_rows =
            i16::try_from(self.move_viewport(isize::from(rows))?).map_err(|_| errno(libc::EIO))?;
        if applied_rows != 0
            && (applied_rows.is_negative() != rows.is_negative()
                || applied_rows.unsigned_abs() > rows.unsigned_abs())
        {
            return Err(errno(libc::EIO));
        }
        let frame = self.frame(revision)?;
        let direction = if rows.is_negative() {
            VerticalDirection::Up
        } else {
            VerticalDirection::Down
        };
        let next = viewport_preview(&self.terminal, &self.extractor, direction)?;
        Ok(ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
            requested_rows: rows,
            applied_rows,
            frame: Box::new(frame),
            next,
        }))
    }

    /// Moves the viewport by `rows`, clamped at the history edges, and returns
    /// the rows it moved.
    fn move_viewport(&mut self, rows: isize) -> io::Result<i128> {
        let offset = |terminal: &Terminal<'static, 'static>| {
            terminal
                .scrollbar()
                .map(|scrollbar| scrollbar.offset)
                .map_err(|_| errno(libc::EIO))
        };
        let before = offset(&self.terminal)?;
        self.terminal
            .scroll_viewport(ScrollViewport::Delta(rows))
            .map_err(|_| errno(libc::EIO))?;
        Ok(i128::from(offset(&self.terminal)?) - i128::from(before))
    }

    /// Moves the viewport one row for a physical wheel that the terminal does
    /// not own; the outcome carries the frame at `revision`.
    /// No PTY input is sent.
    pub(crate) fn wheel(
        &mut self,
        direction: VerticalDirection,
        revision: u64,
    ) -> io::Result<ServerMessage> {
        let applied_rows = self.move_viewport(match direction {
            VerticalDirection::Up => -1,
            VerticalDirection::Down => 1,
        })?;
        let applied_rows = i8::try_from(applied_rows)
            .ok()
            .filter(|rows| matches!(rows, -1..=1))
            .ok_or_else(|| errno(libc::EIO))?;
        Ok(ServerMessage::WheelOutcome(WheelOutcome::Viewport {
            applied_rows,
            frame: Box::new(self.frame(revision)?),
        }))
    }

    /// The input a terminal-routed vertical wheel sends: the mouse event under
    /// mouse tracking, otherwise an arrow-key press, as alternate-screen mode
    /// 1007 asks.
    pub(crate) fn routed_wheel(
        &self,
        input: session::MouseEvent,
        direction: VerticalDirection,
    ) -> io::Result<Vec<u8>> {
        let tracking = self
            .terminal
            .is_mouse_tracking()
            .map_err(|_| errno(libc::EIO))?;
        let routed = if tracking {
            ClientMessage::Mouse(input)
        } else {
            ClientMessage::Key(session::KeyEvent {
                action: session::KeyAction::Press,
                key: match direction {
                    VerticalDirection::Up => session::PhysicalKey::ARROW_UP,
                    VerticalDirection::Down => session::PhysicalKey::ARROW_DOWN,
                },
                modifiers: session::Modifiers::empty(),
                consumed_modifiers: session::Modifiers::empty(),
                composing: false,
                text: None,
                unshifted_codepoint: None,
            })
        };
        encode_input(&self.terminal, self.surface, routed)
    }

    /// Moves the viewport to live output once and publishes one frame at
    /// `revision`. No PTY input is sent.
    pub(crate) fn return_to_live(&mut self, revision: u64) -> io::Result<ServerMessage> {
        self.bottom()?;
        Ok(ServerMessage::Frame(Box::new(self.frame(revision)?)))
    }

    /// Applies one input request and reports its effect: a resize, nothing
    /// to write, bytes queued for the PTY (from a key or paste, which return
    /// to live output, or from other input), or a full queue that took
    /// nothing.
    pub(crate) fn apply(&mut self, request: ClientMessage) -> io::Result<Effect> {
        if let ClientMessage::Resize(size) = request {
            self.resize(size)?;
            return Ok(Effect::Resize);
        }
        crate::host::bench_trace("input_encode", "");
        let returns_live = matches!(request, ClientMessage::Key(_) | ClientMessage::Paste(_));
        let typing = match &request {
            ClientMessage::Key(event) => event.action != session::KeyAction::Release,
            ClientMessage::Paste(_) => true,
            _ => false,
        };
        let bytes = encode_input(&self.terminal, self.surface, request)?;
        if bytes.is_empty() {
            crate::host::bench_trace("input_quiet", "");
            return Ok(Effect::Quiet);
        }
        if !self.writes.push(&bytes) {
            crate::host::bench_trace("input_rejected", "pty-full");
            return Ok(Effect::Full);
        }
        crate::host::bench_trace("input_encoded", bytes.len());
        if typing {
            self.typed_queued = self.writes.0.borrow().len();
        }
        self.flush_writes()?;
        Ok(if returns_live {
            Effect::Key
        } else {
            Effect::Write
        })
    }

    /// Writes one lease input request whole, encoded as an attached client's
    /// paste, unmodified Enter press or lease key press (each key with its
    /// release, when the keyboard mode reports releases) would be, and
    /// reports whether a paste was bracketed (ORB-C5). It refuses input less
    /// than `quiet_ms` after an attached client typed, before it checks the
    /// payload; then a paste holding a control character other than tab,
    /// line feed and carriage return, one holding a line feed or carriage
    /// return while the program has not enabled bracketed paste, a key
    /// outside the lease set or carrying a modifier other than Shift, Ctrl,
    /// Alt and Super, and input the PTY queue cannot take whole; a refusal
    /// writes nothing.
    pub(crate) fn lease_input(
        &mut self,
        input: LeaseInput,
        quiet_ms: u16,
    ) -> io::Result<Result<bool, Refusal>> {
        let quiet = Duration::from_millis(quiet_ms.into());
        let typing =
            self.typed_queued > 0 || self.typed.is_some_and(|typed| typed.elapsed() < quiet);
        if quiet_ms > 0 && typing {
            return Ok(Err(Refusal::Typing));
        }
        let (bytes, bracketed) = match input {
            LeaseInput::Paste(text) => {
                if text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
                {
                    return Ok(Err(Refusal::InvalidInput));
                }
                let bracketed = self
                    .terminal
                    .mode(Mode::BRACKETED_PASTE)
                    .map_err(|_| errno(libc::EIO))?;
                if !bracketed && text.contains(['\n', '\r']) {
                    return Ok(Err(Refusal::UnbracketedNewline));
                }
                let paste = ClientMessage::Paste(text.into_bytes());
                (
                    encode_input(&self.terminal, self.surface, paste)?,
                    bracketed,
                )
            }
            LeaseInput::Enter => (
                encode_lease_key(
                    &self.terminal,
                    self.surface,
                    session::PhysicalKey::ENTER,
                    session::Modifiers::empty(),
                )?,
                false,
            ),
            LeaseInput::Key { key, modifiers } => {
                let Some((key, modifiers)) = LeaseInput::allowed_key(key, modifiers) else {
                    return Ok(Err(Refusal::InvalidInput));
                };
                (
                    encode_lease_key(&self.terminal, self.surface, key, modifiers)?,
                    false,
                )
            }
        };
        if !self.writes.push(&bytes) {
            return Ok(Err(Refusal::InputFull));
        }
        self.flush_writes()?;
        Ok(Ok(bracketed))
    }

    /// The terminal's foreground process group, if it has one.
    pub(crate) fn foreground_group(&self) -> Option<platform::pid_t> {
        platform::foreground_group(&self.master)
    }

    /// Whether the direct child's own group leads the terminal's foreground,
    /// another group does, or none (ORB-C15).
    pub(crate) fn foreground(&self) -> Foreground {
        self.foreground_of(self.foreground_group())
    }

    /// What a foreground group sampled with `foreground_group` is to the
    /// direct child: its own group, another group, or none.
    pub(crate) fn foreground_of(&self, group: Option<platform::pid_t>) -> Foreground {
        match group {
            None => Foreground::Unknown,
            Some(group) if u32::try_from(group) == Ok(self.foreground_pid) => Foreground::Child,
            Some(_) => Foreground::Other,
        }
    }

    /// Whether the primary screen's viewport is above live output.
    pub(crate) fn above_live(&self) -> io::Result<bool> {
        if self.alternate()? {
            return Ok(false);
        }
        let scrollbar = self.terminal.scrollbar().map_err(|_| errno(libc::EIO))?;
        Ok(scrollbar.offset.saturating_add(scrollbar.len) < scrollbar.total)
    }

    /// Moves the viewport to live output; the next frame shows it.
    pub(crate) fn bottom(&mut self) -> io::Result<()> {
        self.terminal
            .scroll_viewport(ScrollViewport::Bottom)
            .map_err(|_| errno(libc::EIO))
    }
}

fn spawn_pty_child(
    command: &[OsString],
    cols: u16,
    rows: u16,
    resume_stops: bool,
) -> io::Result<(File, Child, u32)> {
    let (program, arguments) = command.split_first().ok_or_else(|| errno(libc::EINVAL))?;
    let (master, slave) = platform::open_pty(cols, rows)?;
    let (stdin, stdout) = (slave.try_clone()?, slave.try_clone()?);
    let parent = std::process::id() as platform::pid_t;
    let prep = |mut cmd: Command| {
        cmd.stdin(Stdio::from(stdin))
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(slave))
            .env_remove("EON_BENCH_TRACE")
            .env("TERM", "eon")
            .env("COLORTERM", "truecolor");
        cmd
    };
    let (child, foreground_pid) = if resume_stops {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.args(["--job-parent", "--"]).args(command);
        platform::spawn_job_parent(prep(cmd), parent)?
    } else {
        let mut cmd = Command::new(program);
        cmd.args(arguments);
        let child = platform::spawn_child(prep(cmd), parent)?;
        let pid = child.id();
        (child, pid)
    };
    Ok((master, child, foreground_pid))
}

/// The child's exit code as Orbit reports it, in Exited and as
/// the server's own status: a child killed by a signal has code 1.
fn child_code(status: ExitStatus) -> u32 {
    status.code().unwrap_or(1) as u32
}

pub(crate) fn status_code(status: ExitStatus) -> u32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| status.signal().map_or(1, |signal| 128 + signal)) as u32
}

/// One lease key's press, plus its release when the keyboard mode reports
/// releases, encoded against `terminal` (ORB-C5).
fn encode_lease_key(
    terminal: &Terminal<'static, '_>,
    surface: session::SurfaceSize,
    key: session::PhysicalKey,
    modifiers: session::Modifiers,
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for action in [session::KeyAction::Press, session::KeyAction::Release] {
        let event = session::KeyEvent::us_qwerty(key, modifiers, action);
        let event = ClientMessage::Key(event);
        bytes.extend(encode_input(terminal, surface, event)?);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn clipboard_capture_is_attached_typed_and_bounded() {
        let clipboard = Rc::new(RefCell::new(ClipboardWrites::default()));
        let last_error = Rc::new(Cell::new(None));
        let (sink, error_sink) = (Rc::clone(&clipboard), Rc::clone(&last_error));
        let mut terminal = Terminal::new(80, 24).unwrap();
        terminal
            .on_clipboard_write(move |_, write| {
                let result = sink.borrow_mut().capture(&write);
                error_sink.set(result.err());
                write.reply(result).finish();
            })
            .unwrap();
        let writes = || clipboard.borrow().writes.clone();

        // Nothing is captured while capture is off.
        terminal.vt_write(b"\x1b]52;c;ZGV0YWNoZWQ=\x1b\\");
        assert_eq!(last_error.get(), Some(ClipboardWriteError::Denied));
        assert!(writes().is_empty());

        // A clear, text with NUL and text that is not UTF-8 are refused.
        clipboard.borrow_mut().enabled = true;
        terminal.vt_write(
            b"\x1b]52;c;\x1b\\\x1b]52;c;YQBi\x1b\\\x1b]52;c;/w==\x1b\\\x1b]52;c;b25l\x1b\\\x1b]52;s;dHdv\x1b\\\x1b]52;p;dGhyZWU=\x1b\\",
        );
        assert_eq!(
            writes(),
            [
                (ClipboardLocation::Standard, "one".into()),
                (ClipboardLocation::Selection, "two".into()),
                (ClipboardLocation::Primary, "three".into()),
            ]
        );

        // One write above the maximum copy is refused alone.
        let mut oversized = b"\x1b]52;c;".to_vec();
        oversized.extend_from_slice(&b"eHh4".repeat(session::MAX_COPY_BYTES / 3));
        oversized.extend_from_slice(b"eHg=\x1b\\");
        terminal.vt_write(&oversized);
        assert_eq!(last_error.get(), Some(ClipboardWriteError::InvalidData));
        assert_eq!(writes().len(), 3);
        assert!(!clipboard.borrow().overflowed);

        // Passing the turn's count bound keeps nothing more.
        for _ in 3..=MAX_CLIPBOARD_WRITES {
            terminal.vt_write(b"\x1b]52;c;eA==\x1b\\");
        }
        assert!(clipboard.borrow().overflowed);
        assert_eq!(writes().len(), MAX_CLIPBOARD_WRITES);
        terminal.vt_write(b"\x1b]52;c;eA==\x1b\\");
        assert_eq!(last_error.get(), Some(ClipboardWriteError::Busy));

        // So does passing the turn's byte bound.
        *clipboard.borrow_mut() = ClipboardWrites {
            enabled: true,
            writes: VecDeque::from([(
                ClipboardLocation::Standard,
                "x".repeat(session::MAX_COPY_BYTES - 1),
            )]),
            overflowed: false,
        };
        terminal.vt_write(b"\x1b]52;c;eHg=\x1b\\\x1b]52;c;eA==\x1b\\");
        assert_eq!(last_error.get(), Some(ClipboardWriteError::Busy));
        assert_eq!(writes().len(), 1);
        assert!(clipboard.borrow().overflowed);
    }

    /// Lease keys carry canonical US-QWERTY metadata (ORB-C5): functional keys
    /// no text, printable keys their text on press and release, consuming
    /// Shift only alone; each encodes as an equivalent attached client's key
    /// would, with these independent bytes in every keyboard mode. Orbit's
    /// encoder leaves macOS Option unmapped to Alt.
    #[test]
    fn lease_key_encoding_and_venus_parity_across_modes() {
        use session::{KeyAction, KeyEvent, Modifiers as M, PhysicalKey as K};
        let (shift, ctrl, alt) = (M::SHIFT, M::CTRL, M::ALT);
        let all = [M::SHIFT, M::CTRL, M::ALT, M::SUPER];
        let subsets = (0..16).map(|bits: usize| {
            (0..4)
                .filter(|bit| bits & (1 << bit) != 0)
                .fold(M::empty(), |set, bit| set.union(all[bit]))
        });
        for key in LeaseInput::KEYS {
            for modifiers in subsets.clone() {
                for action in [KeyAction::Press, KeyAction::Release] {
                    let event = KeyEvent::us_qwerty(key, modifiers, action);
                    assert!(modifiers.contains(event.consumed_modifiers));
                    let printable = event.unshifted_codepoint.is_some();
                    assert_eq!(printable, event.text.is_some());
                    assert_eq!(printable, key == K::SPACE || key.raw() <= 50, "{key:?}");
                    assert_eq!(
                        event.consumed_modifiers == shift,
                        printable && key != K::SPACE && modifiers == shift
                    );
                }
            }
        }
        let surface = session::SurfaceSize {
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
        let mac = cfg!(target_os = "macos");
        let alt_shift = alt.union(shift);
        let cases: [(&[u8], K, M, &[u8]); 30] = [
            (b"", K::C, ctrl, b"\x03"),
            (b"\x1b[>4;2m", K::C, ctrl, b"\x1b[27;5;99~"),
            (b"\x1b[>1u", K::C, ctrl, b"\x1b[99;5u"),
            (b"\x1b[>31u", K::C, ctrl, b"\x1b[99;5u\x1b[99;5:3u"),
            (b"", K::MINUS, ctrl.union(shift), b"\x1f"),
            (b"\x1b[>4;2m", K::MINUS, ctrl.union(shift), b"\x1b[27;6;95~"),
            (
                b"\x1b[>31u",
                K::MINUS,
                ctrl.union(shift),
                b"\x1b[45:95;6u\x1b[45:95;6:3u",
            ),
            (b"", K::R, shift, b"R"),
            (b"\x1b[>1u", K::R, shift, b"R"),
            (b"\x1b[>3u", K::R, shift, b"R\x1b[114;2:3u"),
            (
                b"\x1b[>31u",
                K::R,
                shift,
                b"\x1b[114:82;2;82u\x1b[114:82;2:3u",
            ),
            (b"", K::SLASH, shift, b"?"),
            (b"\x1b[>3u", K::SLASH, shift, b"?\x1b[47;2:3u"),
            (
                b"\x1b[>31u",
                K::SLASH,
                shift,
                b"\x1b[47:63;2;63u\x1b[47:63;2:3u",
            ),
            (b"", K::ARROW_UP, M::empty(), b"\x1b[A"),
            (b"\x1b[?1h", K::ARROW_UP, M::empty(), b"\x1bOA"),
            (b"", K::ARROW_LEFT, shift, b"\x1b[1;2D"),
            (
                b"\x1b[>31u",
                K::ARROW_LEFT,
                shift,
                b"\x1b[1;2:1D\x1b[1;2:3D",
            ),
            (b"\x1b[>31u", K::ESCAPE, M::empty(), b"\x1b[27u\x1b[27;1:3u"),
            (b"\x1b[>31u", K::ENTER, M::empty(), b"\x1b[13u\x1b[13;1:3u"),
            (b"", K::SPACE, M::empty(), b" "),
            (b"", K::SPACE, ctrl, b"\x00"),
            (b"\x1b[>4;2m", K::SPACE, ctrl, b"\x1b[27;5;32~"),
            (b"\x1b[>31u", K::SPACE, ctrl, b"\x1b[32;5u\x1b[32;5:3u"),
            (b"\x1b[>4;2m", K::SPACE, shift, b"\x1b[27;2;32~"),
            (b"\x1b[>31u", K::SPACE, shift, b"\x1b[32;2;32u\x1b[32;2:3u"),
            (b"", K::X, alt, if mac { b"x" } else { b"\x1bx" }),
            (b"", K::X, alt_shift, if mac { b"X" } else { b"\x1bX" }),
            (
                b"\x1b[>31u",
                K::X,
                alt_shift,
                if mac {
                    b"\x1b[120:88;4;88u\x1b[120:88;4:3u"
                } else {
                    b"\x1b[120:88;4u\x1b[120:88;4:3u"
                },
            ),
            (b"", K::A, M::SUPER, if mac { b"" } else { b"a" }),
        ];
        for (mode, key, modifiers, expected) in cases {
            let mut terminal = Terminal::new(80, 24).unwrap();
            terminal.vt_write(mode);
            let lease = encode_lease_key(&terminal, surface, key, modifiers).unwrap();
            assert_eq!(lease, expected, "{key:?} {modifiers:?} after {mode:?}");
            // An attached client's equivalent canonical events encode alike.
            let layout = [
                (K::C, 'c', 'C'),
                (K::R, 'r', 'R'),
                (K::X, 'x', 'X'),
                (K::A, 'a', 'A'),
                (K::MINUS, '-', '_'),
                (K::SLASH, '/', '?'),
                (K::SPACE, ' ', ' '),
            ];
            let characters = layout.iter().find(|(k, ..)| *k == key);
            let unshifted = characters.map(|(_, unshifted, _)| *unshifted);
            let text = characters.map(|(_, unshifted, shifted)| {
                String::from(if modifiers.contains(shift) {
                    *shifted
                } else {
                    *unshifted
                })
            });
            let mut client = Vec::new();
            for action in [KeyAction::Press, KeyAction::Release] {
                let event = session::KeyEvent {
                    action,
                    key,
                    modifiers,
                    consumed_modifiers: if modifiers == shift && key != K::SPACE {
                        shift
                    } else {
                        M::empty()
                    },
                    composing: false,
                    text: text.clone(),
                    unshifted_codepoint: unshifted,
                };
                let message = ClientMessage::Key(event);
                client.extend(encode_input(&terminal, surface, message).unwrap());
            }
            assert_eq!(client, lease);
        }
    }

    /// A key or paste that writes PTY bytes reports `Effect::Key`, which
    /// returns a scrolled-back viewport to live output (ORB-C8); other input
    /// that writes reports `Effect::Write`, and input that writes nothing
    /// is quiet.
    #[test]
    fn paste_and_keys_that_write_return_to_live() {
        use session::{FocusEvent, KeyAction, KeyEvent, Modifiers, PhysicalKey};
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let command = ["/bin/sh", "-c", "read x"].map(OsString::from);
        let mut orbit = Orbit::spawn(&command, None, None, 80, 24, false).unwrap();
        let release =
            KeyEvent::us_qwerty(PhysicalKey::ENTER, Modifiers::empty(), KeyAction::Release);
        let press = KeyEvent::us_qwerty(PhysicalKey::SPACE, Modifiers::empty(), KeyAction::Press);
        let focus = || ClientMessage::Focus(FocusEvent::Gained);
        let mut apply = |request| orbit.apply(request).unwrap();
        assert_eq!(apply(ClientMessage::Paste(b"x".to_vec())), Effect::Key);
        assert_eq!(apply(ClientMessage::Key(press)), Effect::Key);
        assert_eq!(apply(ClientMessage::Key(release)), Effect::Quiet);
        assert_eq!(apply(ClientMessage::Paste(Vec::new())), Effect::Quiet);
        assert_eq!(apply(focus()), Effect::Quiet);
        orbit.terminal.vt_write(b"\x1b[?2004h\x1b[?1004h");
        let mut apply = |request| orbit.apply(request).unwrap();
        // libghostty brackets an empty paste, so it writes and returns too.
        assert_eq!(apply(ClientMessage::Paste(Vec::new())), Effect::Key);
        assert_eq!(apply(focus()), Effect::Write);
        assert!(orbit.writes.push(b"\n"));

        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            orbit.flush_writes().unwrap();
            // On macOS the shell can wait for echoed input to drain before exiting.
            orbit.discard_shutdown_output();
            if let Some(status) = orbit.try_reap().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "PTY child did not exit in time");
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status, 0);
    }

    /// A PTY read renews what the frame knows below the viewport (ORB-C9);
    /// the read path is the boundary, so a real child writes.
    #[test]
    fn pty_output_renews_the_selection_below_the_viewport() {
        use libghostty_vt::{
            point::{Coordinate, Point},
            selection::Selection,
        };
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let script = "stty -echo; printf R; read x; printf '\\033[2;1Hq'";
        let command = ["/bin/sh", "-c", script].map(OsString::from);
        let mut orbit = Orbit::spawn(&command, None, None, 10, 4, false).unwrap();
        let mut data = [0; 8192];
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut read = |orbit: &mut Orbit, until: u8| loop {
            assert!(Instant::now() < deadline, "PTY child did not write in time");
            orbit.flush_writes().unwrap();
            match orbit.read_into(&mut data).unwrap() {
                PtyRead::Bytes(len) if data[..len].contains(&until) => break,
                PtyRead::Closed => panic!("PTY closed early"),
                PtyRead::Bytes(_) => {}
                PtyRead::Blocked => thread::sleep(Duration::from_millis(10)),
            }
        };
        read(&mut orbit, b'R');
        orbit
            .terminal
            .vt_write(b"\ra0\r\na1\r\na2\r\na3\r\n\r\n\r\n\r\n\r\nz");
        let at = |x, y| {
            orbit
                .terminal
                .grid_ref(Point::Screen(Coordinate { x, y }))
                .unwrap()
        };
        let selection = Selection::new(&orbit.terminal, at(9, 6), at(0, 1), false);
        orbit.terminal.set_selection(Some(selection)).unwrap();
        orbit.terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        let marked = |orbit: &mut Orbit, revision| {
            let frame = orbit.frame(revision).unwrap();
            frame.rows[3]
                .cells
                .iter()
                .filter(|cell| cell.style.selected)
                .count()
        };
        // Only blank rows follow `a3`, so it ends the copy without a break.
        assert_eq!(marked(&mut orbit, 1), 2);
        assert!(orbit.writes.push(b"\n"));
        read(&mut orbit, b'q');
        orbit.terminal.scroll_viewport(ScrollViewport::Top).unwrap();
        assert_eq!(marked(&mut orbit, 2), 3);
    }

    #[test]
    fn spawn_failure_releases_partial_resources() {
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        assert_eq!(
            code(spawn_pty_child(
                &[OsString::from("/does/not/exist")],
                80,
                24,
                false,
            )),
            Some(libc::ENOENT)
        );

        let command = Command::new("/bin/true");
        assert_eq!(
            platform::spawn_child(command, platform::pid_t::MAX)
                .unwrap_err()
                .raw_os_error(),
            Some(libc::ESRCH)
        );
    }

    #[test]
    fn clamp_keeps_sync_output_and_in_band_resize() {
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let command = ["/bin/sh", "-c", "true"].map(OsString::from);
        let mut orbit = Orbit::spawn(&command, None, None, 50, 800, false).unwrap();
        let cases: [(&[u8], &[u8], bool); 2] = [
            (b"\x1b[?2048h", b"\x1b[?40h\x1b[?3h\x1b[?2026h", true),
            (b"\x1b[?2026l\x1b[?2048l\x1b[?3l", b"\x1b[?3h", false),
        ];
        for (setup, switch, expected) in cases {
            orbit.terminal.vt_write(setup);
            assert_eq!(orbit.writes_pending(), expected);
            orbit.writes.0.borrow_mut().clear();

            orbit.terminal.vt_write(switch);
            assert_eq!(orbit.terminal.mode(Mode::SYNC_OUTPUT).unwrap(), expected);
            orbit.sync_surface_after_output().unwrap();
            assert_eq!(orbit.terminal.cols().unwrap(), 125);
            assert_eq!(orbit.terminal.mode(Mode::SYNC_OUTPUT).unwrap(), expected);
            assert_eq!(orbit.terminal.mode(Mode::IN_BAND_RESIZE).unwrap(), expected);
            assert_eq!(orbit.synchronized(1_000).unwrap(), expected);
            assert!(!orbit.writes_pending());
        }
        let _ = orbit.child.take().unwrap().wait();
    }
}
