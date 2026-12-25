//! Venus native hosting and presentation through Rune.

use super::clipboard::{self, Outcome, Selection};
use super::*;
use crate::render::{RenderTimings, gpu_adapter_line, slot_scene};
use crate::rune_candidate::{
    Failure, SlotGeometry, dialog,
    rune_host::{
        FrameTarget, chrome_effect, compose_chrome_instances, frame_target, hosted_renderer,
        without_chrome,
    },
};
use NativeClipboard::{Both, Standard};
use eon_workspace_protocol::SESSION_CLEANUP_TIMEOUT;
use rune::{
    App, AppHandle, AppSpec, CloseResponse, Compositor, Frame, FrameEncoded, FrameOutcome,
    FrameSkip, GpuHandle, QuitResponse, Tx, WindowBackdrop, WindowGeometry, WindowHandle,
    WindowOptions,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use winit::window::Window;

mod a11y;
pub(crate) mod headings;
pub(crate) mod layout;
#[cfg(feature = "gpu-recovery-proof")]
#[path = "../../tests/support/rune_recovery_probe.rs"]
mod recovery_probe;
#[cfg(test)]
mod recovery_tests;
use headings::{HEADINGS, HeadingTarget};
use layout::{BACKDROP, EFFECT_BASE, Layout, OVERLAY, PARTS, SELECTED};

const INITIAL_TITLE: &str = "Venus";

fn ime_rect(area: PhysicalCaretArea, scale: f32) -> [f32; 4] {
    let (pos, size) = area;
    let scale = f64::from(scale);
    [pos.x, pos.y, size.width, size.height].map(|value| (value / scale) as f32)
}

pub(super) fn read_clipboard(events: EventSink) {
    let complete = move |outcome| {
        events.send(UserEvent::PasteRead(paste_result(outcome)));
    };
    clipboard::read_text(Selection::Regular, session::MAX_PASTE_BYTES, complete);
}

fn paste_result(outcome: Outcome) -> PasteResult {
    match outcome {
        Outcome::Text(text) => {
            check_clipboard_paste_size(text.len()).map(|()| ClientMessage::Paste(text.into_bytes()))
        }
        Outcome::Empty | Outcome::NonText => Err(CLIPBOARD_EMPTY.into()),
        Outcome::TooLarge => Err(clipboard_paste_limit()),
        Outcome::InvalidUtf8 => Err(CLIPBOARD_INVALID_UTF8.into()),
        Outcome::Unavailable | Outcome::Written => Err(CLIPBOARD_UNAVAILABLE.into()),
    }
}

// Bound memory while a native read is holding the shared worker. Each effect already has
// Orbit's byte cap and can offer at most two destinations.
const MAX_CLIPBOARD_WRITES: usize = 8;

impl RuneWindow {
    fn reserve_clipboard_write(&self) -> bool {
        let pending = self.clipboard_writes.get();
        if pending == MAX_CLIPBOARD_WRITES {
            return false;
        }
        self.clipboard_writes.set(pending + 1);
        true
    }

    pub(super) fn complete_clipboard_write(&self) {
        let pending = &self.clipboard_writes;
        pending.set(pending.get().saturating_sub(1));
    }

    pub(super) fn copy_link(
        &self,
        events: EventSink,
        uri: String,
        request: u64,
        serial: u64,
    ) -> bool {
        if !self.reserve_clipboard_write() {
            return false;
        }
        clipboard::write_text(Selection::Regular, uri, move |outcome| {
            events.send(UserEvent::LinkCopied(
                request,
                serial,
                outcome == Outcome::Written,
            ));
        });
        true
    }

    pub(super) fn write_clipboard(
        &self,
        events: &EventSink,
        model: &mut SessionModel,
        target: NativeClipboard,
        text: String,
    ) {
        let Some(attachment) = model.image_attachment() else {
            return;
        };
        if !self.reserve_clipboard_write() {
            model.set_venus_notice(
                LocalNoticeSource::Clipboard,
                clipboard_notice(target, Err("Too many native clipboard writes are pending")),
            );
            return;
        }
        let events = events.clone();
        let completed = move |success| {
            events.send(UserEvent::RuneClipboardWritten(attachment, target, success));
        };
        // Both requests are submitted before another effect can enqueue. The FIFO worker
        // completes the first before it can successfully write the second.
        let regular = (target == Both).then(|| {
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            clipboard::write_text(Selection::Regular, text.clone(), move |outcome| {
                let _ = send.try_send(outcome == Outcome::Written);
            });
            receive
        });
        let selection = if target == Standard {
            Selection::Regular
        } else {
            Selection::Primary
        };
        clipboard::write_text(selection, text, move |outcome| {
            completed(
                outcome == Outcome::Written
                    && regular.is_none_or(|result| result.try_recv() == Ok(true)),
            );
        });
    }
}

pub(super) fn clipboard_written(
    app: &mut Application,
    attachment: u64,
    target: NativeClipboard,
    success: bool,
) {
    let Some(window) = app.window.as_ref().map(|state| &state.native) else {
        return;
    };
    window.complete_clipboard_write();
    if let Some(view) = std::iter::once(&mut app.terminal)
        .chain(&mut app.column_views)
        .find(|view| view.model.image_attachment() == Some(attachment))
    {
        let result = success.then_some(()).ok_or("Native clipboard write failed");
        let notice = clipboard_notice(target, result);
        view.model
            .set_venus_notice(LocalNoticeSource::Clipboard, notice);
        app.refresh_client_view();
    }
}

/// One window's ordered native request lane: Rune's `WindowHandle`.
pub(super) trait Lane: Send + Sync + 'static {
    /// An attention request with no direct focus or unminimize, as Present must (VEN-C14).
    fn request_attention(&self);
    fn focus(&self);
    fn close(&self);
}

impl Lane for WindowHandle {
    fn request_attention(&self) {
        WindowHandle::request_attention(self);
    }

    fn focus(&self) {
        WindowHandle::focus(self);
    }

    fn close(&self) {
        WindowHandle::close(self);
    }
}

/// Presentation control on the Rune host, shared by the control thread and the UI thread.
/// Present and EOF are sent on the session window's lane from the control thread, so each is
/// stamped when it is read and none waits for the UI thread (VEN-C14's bound).
pub(super) struct Control<L> {
    lane: Mutex<Option<L>>,
    /// `present_admitted` for the window now, kept by the UI thread after every callback.
    admitted: AtomicBool,
    /// A committed exit takes precedence over late renderer failures. Under the lane lock,
    /// an exiting control with a lane has queued a close; without a lane it has queued app quit.
    exiting: AtomicBool,
    /// Ends the app when it has no usable window lane.
    quit: Box<dyn Fn() + Send + Sync>,
}

impl<L: Lane> Control<L> {
    pub(super) fn new(quit: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            lane: Mutex::new(None),
            admitted: AtomicBool::new(false),
            exiting: AtomicBool::new(false),
            quit: Box::new(quit),
        }
    }

    fn lane(&self) -> std::sync::MutexGuard<'_, Option<L>> {
        crate::lock(&self.lane)
    }

    /// The session window's lane, from Rune's `on_window`. Requests sent on a Rune handle before
    /// its window exists are queued and run in order when it does.
    pub(super) fn bind(&self, lane: L) {
        let mut slot = self.lane();
        if !self.exiting.load(Ordering::Acquire) {
            *slot = Some(lane);
        }
    }

    pub(super) fn admit(&self, admitted: bool) {
        self.admitted.store(admitted, Ordering::Release);
    }

    fn quit(&self) {
        let mut lane = self.lane();
        let was_bound = lane.take().is_some();
        self.admit(false);
        if !self.exiting.swap(true, Ordering::AcqRel) || was_bound {
            (self.quit)();
        }
    }

    /// A presentation control event, on the control thread; false ends the reader.
    pub(super) fn control(&self, event: UserEvent) -> bool {
        match event {
            UserEvent::Present => {
                if self.admitted.load(Ordering::Acquire) {
                    self.present();
                }
                true
            }
            UserEvent::Exit => {
                self.exit();
                false
            }
            _ => true,
        }
    }

    /// Asks for attention on the lane, and for nothing more.
    fn present(&self) {
        // `report` ignores write errors, so a closed stderr cannot panic this reader before EOF;
        // the relay behind it only appends to files (the window's `launch.log`), so the write
        // cannot wait on a reader. It runs after the lane lock is released all the same.
        // mac-proof's `attention_after` and the Linux Present observation match this text.
        if self.lane().as_ref().map(L::request_attention).is_some() {
            report("Present: attention requested");
        }
    }

    /// Focuses the window on its lane, unless its close is already queued there.
    pub(super) fn focus(&self) {
        let lane = self.lane();
        (!self.exiting.load(Ordering::Acquire)).then(|| lane.as_ref().map(L::focus));
    }

    /// Closes the session window on its lane, after every Present sent before it. Before the
    /// window exists, no Present can have been sent, and the app ends at once.
    pub(super) fn exit(&self) {
        let lane = self.lane();
        if self.exiting.swap(true, Ordering::AcqRel) {
            return;
        }
        self.admit(false);
        match &*lane {
            Some(lane) => lane.close(),
            None => (self.quit)(),
        }
    }
}

/// The last native geometry Rune reported.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    size: (u32, u32),
    scale: f64,
    has_output: bool,
}

impl From<WindowGeometry> for Geometry {
    fn from(geometry: WindowGeometry) -> Self {
        Self {
            size: geometry.physical_size,
            scale: geometry.scale_factor,
            has_output: geometry.has_output,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Receipt {
    identity: PresentationIdentity,
    target: Option<FrameTarget>,
    attachments: [u64; PARTS],
    drawn: u8,
    /// The heading binding the frame drew.
    headings: u64,
}

#[derive(Default)]
struct FrameWork {
    revision: Option<u64>,
    received: Option<u64>,
    scene: u64,
    scene_in_encode: u64,
    render: RenderTimings,
    venus: u64,
}

struct PaintedView {
    workspace: Option<Rc<WorkspaceScene>>,
    dialog: Option<Rc<DialogScene>>,
    focus: Option<WorkspaceFocus>,
    status: String,
    unshifted: bool,
    shown: Option<LinkFocus>,
}

fn slot_scenes(layout: &Layout, models: [Option<&SessionModel>; PARTS], drawn: u8) -> Vec<String> {
    let mut rows = Vec::with_capacity(layout.slots.len());
    for slot in &layout.slots {
        let model = models[slot.mark as usize].filter(|_| drawn & (1 << slot.mark) != 0);
        rows.push(slot_scene(
            slot.column,
            model.and_then(SessionModel::current_scene),
        ));
    }
    rows
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Completion {
    Drawn(Option<Receipt>),
    Covered,
    Surface,
}

/// The compositor and Rune's post-present hook run in order on the UI thread.
#[derive(Default)]
struct FrameHandoff {
    staged: Cell<Option<Receipt>>,
    completed: Cell<Option<Completion>>,
    queued: Cell<bool>,
    animating: Cell<bool>,
    dialog_staged: Cell<Option<DialogReceipt>>,
    dialog_completed: Cell<Option<DialogReceipt>>,
    work: RefCell<Option<FrameWork>>,
    slot_scenes: Option<RefCell<Vec<String>>>,
    view: RefCell<Option<PaintedView>>,
    painted: RefCell<Option<PaintedView>>,
    a11y: RefCell<Option<a11y::Bridge>>,
    adapter: RefCell<Option<String>>,
    timings: RefCell<FrameTimings>,
    trace: RefCell<Option<BenchTrace>>,
    #[cfg(any(target_os = "macos", test))]
    command_q: Cell<u8>,
}

impl FrameHandoff {
    fn record(&self, frame: &FrameEncoded) {
        let work = self.work.take();
        let (Some(update), Some(encode)) = (frame.update_ms(), frame.encode_ms()) else {
            bench_trace(
                "rune_skip",
                format_args!(
                    "{} {:?} {:?}",
                    frame.seq(),
                    frame.outcome(),
                    frame.skipped()
                ),
            );
            return;
        };
        let update = (update * 1_000_000.0).round() as u64;
        let encode = (encode * 1_000_000.0).round() as u64;
        if let (Some(mut work), Some(present)) = (work, crate::frame_time()) {
            work.render.present_ns = present;
            work.render.render_ns = update
                .saturating_add(encode)
                .saturating_sub(work.scene_in_encode);
            let receipt = self.staged.get();
            let revision = receipt.and_then(|receipt| receipt.identity.revision);
            let encode_end = present.saturating_sub(frame.at().elapsed().as_nanos() as u64);
            bench_trace(
                "rune_frame",
                format_args!(
                    "{} {update} {encode} {} {} {} {:?} {} {encode_end}",
                    frame.seq(),
                    work.venus,
                    frame.refresh_hz().unwrap_or(f64::NAN),
                    receipt.map_or(0, |receipt| receipt.identity.generation),
                    revision,
                    receipt.map_or(0, |receipt| receipt.drawn),
                ),
            );
            self.timings.borrow_mut().record(
                PresentOutcome::Presented(Some(work.render)),
                revision,
                work.received.filter(|_| revision == work.revision),
                work.scene,
                || self.adapter.borrow().clone().unwrap_or_default(),
            );
        }
    }

    fn report(&self, outcome: FrameOutcome, skip: Option<FrameSkip>) -> bool {
        let staged = self.staged.take();
        let dialog = self.dialog_staged.take();
        let completion = match (outcome, skip) {
            (FrameOutcome::Drawn, _) => Completion::Drawn(staged),
            (FrameOutcome::Unchanged, _) | (FrameOutcome::Skipped, Some(FrameSkip::Timeout)) => {
                return false;
            }
            (FrameOutcome::Skipped, Some(FrameSkip::Covered)) => Completion::Covered,
            _ => Completion::Surface,
        };
        if matches!(completion, Completion::Covered | Completion::Surface) {
            self.animating.set(false);
        }
        // A less severe skip can arrive before a pending surface withdrawal is applied.
        if self.completed.get() != Some(Completion::Surface) {
            self.completed.set(Some(completion));
            self.dialog_completed
                .set(dialog.filter(|_| outcome == FrameOutcome::Drawn));
        }
        !self.queued.replace(true)
    }

    fn discard(&self) {
        self.animating.set(false);
        self.staged.take();
        self.completed.take();
        self.dialog_staged.take();
        self.dialog_completed.take();
        self.view.take();
        self.painted.take();
        if let Some(rows) = &self.slot_scenes {
            rows.borrow_mut().clear();
        }
    }

    fn end_diagnostics(&self) {
        drop(self.timings.take());
        self.trace.take();
    }
}

/// Native facts that arrive before the first frame makes Venus's window, kept latest-only and
/// applied once it exists.
#[derive(Default)]
struct Early {
    geometry: Option<Geometry>,
    focused: Option<bool>,
    visible: Option<bool>,
    modifiers: Option<winit::event::Modifiers>,
}

/// The Rune app's state: Venus's `Application` and the host's own bookkeeping.
pub(crate) struct Host {
    app: Application,
    handle: AppHandle<Self>,
    control: Arc<Control<WindowHandle>>,
    failure: Failure,
    failed: bool,
    frames: Rc<FrameHandoff>,
    /// Owned by the hosted renderer after the first frame.
    fonts: Option<FontSetup>,
    dialog_font: Option<dialog::Font>,
    early: Early,
    geometry: Option<Geometry>,
    startup_width: OnceLock<u32>,
    /// Rune's raw size and scale while they differ from `geometry`, before the idle report
    /// applies them: no frame re-admits input meanwhile.
    raw: Option<Geometry>,
    identity: Option<FrameTarget>,
    loss: Option<GpuHandle>,
    #[cfg(feature = "gpu-recovery-proof")]
    proof: Option<recovery_probe::Probe>,
    mismatches: [Option<(String, bool)>; PARTS + 1],
    /// The heading Rune's accessibility focus is on: where the host moved it, following
    /// Venus's focus, or where a Focus request to Rune took it.
    heading_focus: Option<String>,
    /// The window is closing or gone: an exit needs no second close.
    closing: bool,
    storms: Storms,
}

impl Host {
    fn new(
        app: Application,
        handle: AppHandle<Self>,
        control: Arc<Control<WindowHandle>>,
        frames: Rc<FrameHandoff>,
        fonts: Option<FontSetup>,
    ) -> Self {
        Self {
            app,
            handle,
            control,
            failure: Failure::default(),
            failed: false,
            frames,
            fonts,
            dialog_font: None,
            early: Early::default(),
            geometry: None,
            startup_width: OnceLock::new(),
            raw: None,
            identity: None,
            loss: None,
            #[cfg(feature = "gpu-recovery-proof")]
            proof: None,
            mismatches: Default::default(),
            heading_focus: None,
            closing: false,
            storms: Storms::default(),
        }
    }

    /// Command+Q release across `AboutToWait` (`standard_macos::settle()`, VEN-C8): 0..=4.
    #[cfg(any(target_os = "macos", test))]
    fn step_command_q(&self, ev: &str, mut op: impl FnMut(&'static str) -> bool) -> bool {
        let next = match (self.frames.command_q.get(), ev) {
            _ if self.app.workspace_socket.is_none() => return false,
            (0, "poll") if !op("run") => return true,
            (0, "poll") => 1,
            (1, "sync") => 2,
            (2, "redraw") => 3,
            (3, "sync") => 4,
            _ => return false,
        };
        matches!(next, 1 | 4).then(|| op("rel"));
        self.frames.command_q.set(next);
        matches!(next, 1 | 3).then(|| op("sync"));
        next == 2
    }

    fn rune_window(&self) -> Option<&RuneWindow> {
        self.app
            .window
            .as_ref()
            .map(|window| window.native.as_ref())
    }

    fn apply(&mut self, request: NativeRequest) {
        match request {
            // Rune makes its window when it runs.
            NativeRequest::Redraw => {
                if let Some(window) = self.rune_window() {
                    window.request_redraw();
                }
            }
            NativeRequest::Exit if self.closing => {}
            NativeRequest::Exit => self.control.exit(),
        }
    }

    fn finish(&mut self, tx: &mut Tx) -> bool {
        self.finish_with_deadline(tx, self.app.pending_deadline())
    }

    /// The end of a Rune callback: applies Venus's native requests, records a fatal error
    /// for the exit status, keeps the control thread's Present admission current, and gives the
    /// window its title. True when the view must redraw.
    fn finish_with_deadline(&mut self, tx: &mut Tx, deadline: Option<Instant>) -> bool {
        self.finish_with_title(tx, deadline, |tx, title| tx.set_title(title))
    }

    fn finish_with_title(
        &mut self,
        tx: &mut Tx,
        deadline: Option<Instant>,
        set_title: impl FnOnce(&mut Tx, String),
    ) -> bool {
        if self.check_failure() {
            return false;
        }
        // A Rune dialog saves the focus it returns when it closes, so blur a heading before it
        // mounts.
        if self.app.rune_dialog_open() {
            self.sync_heading_focus(tx);
        }
        if self.frames.animating.get()
            && !self
                .app
                .window
                .as_ref()
                .is_some_and(|window| window.renderer.cursor_animation_active())
        {
            self.frames.animating.set(false);
        }
        if self.app.rune_dialog_open() && self.app.prepare_rune_dialog() {
            self.app.native_requests.redraw = true;
        }
        while let Some(request) = self.app.native_requests.take() {
            self.apply(request);
        }
        if let Some(deadline) = deadline {
            tx.wake_after(deadline.saturating_duration_since(Instant::now()));
        }
        self.admit_present();
        let Some(window) = self.rune_window() else {
            return false;
        };
        if let Some(title) = window.take_title() {
            set_title(tx, title);
        }
        window.redraw.replace(false)
    }

    /// Keeps the control thread's Present admission current: shown and unfocused (VEN-C14). It
    /// must be current before ready-v1 is written, since a supervisor may present at once.
    fn admit_present(&self) {
        self.control.admit(
            !self.control.exiting.load(Ordering::Acquire)
                && present_admitted(self.app.window_focused, self.app.window.is_some()),
        );
    }

    /// `finish` for a callback whose state change Rune assumes unless told otherwise.
    fn finish_live(&mut self, tx: &mut Tx) {
        if !self.finish(tx) {
            tx.live_only();
        }
    }

    fn live_menu_action(&self, action: &WindowMenuAction) -> bool {
        self.app.window_menu.open
            && self.app.dialog.as_ref().is_some_and(|scene| {
                scene
                    .menu_rows()
                    .any(|row| row.menu_action.as_ref() == Some(action))
            })
    }

    fn menu_focus_key(&self) -> String {
        self.app
            .window_menu
            .highlighted
            .as_ref()
            .filter(|action| self.live_menu_action(action))
            .map_or_else(|| "eon-dialog".into(), dialog::menu_action_key)
    }

    fn admits_menu_action(&mut self, action: &WindowMenuAction) -> bool {
        self.begin()
            && self
                .app
                .presented_rune_dialog(DialogKindTag::WindowMenu)
                .is_some()
            && self.live_menu_action(action)
    }

    pub(crate) fn menu_press(&mut self, action: &WindowMenuAction, tx: &mut Tx) {
        if self.admits_menu_action(action) {
            self.app.activate_window_action(action.clone());
        }
        self.finish_live(tx);
    }

    pub(crate) fn menu_focus(&mut self, action: &WindowMenuAction, focused: bool, tx: &mut Tx) {
        if !focused
            || self.live_menu_action(action)
                && self.app.window_menu.highlighted.as_ref() == Some(action)
        {
            tx.live_only();
            return;
        }
        if self.admits_menu_action(action) {
            self.app.select_window_action(action.clone());
        } else if self.app.dialog_open() {
            tx.focus(self.menu_focus_key(), false);
        } else {
            tx.blur();
        }
        self.finish_live(tx);
    }

    fn window_event(&mut self, event: WindowEvent) {
        self.app.handle_window_event(event);
    }

    fn native_event(
        &mut self,
        event: &WindowEvent,
        drag_window: impl FnOnce() -> std::result::Result<(), winit::error::ExternalError>,
        tx: &mut Tx,
    ) -> bool {
        match event {
            WindowEvent::Destroyed if !self.closing => {
                self.closing = true;
                if !self.check_failure() {
                    self.control.quit();
                }
                self.frames.discard();
                self.frames.end_diagnostics();
                tx.live_only();
                return true;
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::ModifiersChanged(_) => {}
            _ => return false,
        }
        let synthetic = matches!(
            event,
            WindowEvent::KeyboardInput {
                is_synthetic: true,
                ..
            }
        );
        if !synthetic && self.begin() {
            if let WindowEvent::ModifiersChanged(modifiers) = event
                && self.app.window.is_none()
            {
                self.early.modifiers = Some(*modifiers);
            } else {
                let was_open = self.app.window_menu.open;
                let highlighted = self.app.window_menu.highlighted.clone();
                self.window_event(event.clone());
                if self.rune_window().is_some_and(RuneWindow::take_drag)
                    && let Err(error) = drag_window()
                {
                    report(format!("cannot drag window: {error}"));
                }
                // A heading still holding Rune focus blurs first on this Tx, so let the
                // modal focus its first row rather than override that blur.
                if self.app.window_menu.open
                    && self.heading_focus.is_none()
                    && (!was_open || self.app.window_menu.highlighted != highlighted)
                {
                    tx.focus(self.menu_focus_key(), false);
                }
            }
        }
        self.finish_live(tx);
        // Rune consumes input but keeps its own modifier bookkeeping even when this returns true.
        true
    }

    fn begin(&mut self) -> bool {
        if self.check_failure() || self.control.exiting.load(Ordering::Acquire) {
            return false;
        }
        if self.loss.as_ref().is_some_and(GpuHandle::is_lost) {
            self.withdraw_device();
        }
        self.complete_frame();
        true
    }

    fn withdraw_device(&mut self) {
        let Some(state) = &self.app.window else {
            return;
        };
        if !state.renderer.withdraw_hosted_device() {
            return;
        }
        let window = &state.native;
        window.recovery.set(RuneRecovery::WaitingForDraw);
        window.dialog_paint.take();
        self.app.paste_target = None;
        self.withdraw_surface(true);
        if let Some(focus) = self.app.input.retire_orbit_generation() {
            self.app.send(focus);
        }
        self.app.dialog = None;
        self.app.next_dialog_age = None;
        if let Some(prompt) = &mut self.app.close_prompt {
            prompt.withdraw_draw();
        }
        self.mismatches = Default::default();
        self.app.render_notice = Some("Recovering GPU renderer".into());
        self.app.refresh_client_view();
    }

    fn receive_frame(&mut self, tx: &mut Tx) -> bool {
        self.frames.queued.set(false);
        self.begin();
        // A receipt may attest the control Venus's focus is waiting on.
        self.sync_heading_focus(tx);
        self.finish(tx)
            || matches!(&*self.frames.a11y.borrow(), Some(bridge) if bridge.changed(self))
    }

    fn complete_frame(&mut self) {
        let completion = self.frames.completed.take();
        let dialog = self.frames.dialog_completed.take();
        if let Some(Completion::Drawn(receipt)) = completion
            && receipt.is_none_or(|receipt| receipt.target == self.identity)
            && let Some(window) = self.rune_window()
            && (receipt.is_some() || window.recovery.get() != RuneRecovery::WaitingForDraw)
        {
            let kind = self.app.dialog.as_deref().map(DialogScene::kind);
            let same_frame = dialog.filter(|receipt| {
                kind.map(DialogKindTag::of) == Some(receipt.kind)
                    && self.app.rune_dialog_open()
                    && receipt.generation == window.dialog_generation.get()
                    && !self.app.window_occluded
                    && self.raw.is_none()
                    && self.geometry.is_some_and(|geometry| geometry.has_output)
            });
            window.dialog_receipt.set(same_frame);
            if same_frame.is_some()
                && let Some(prompt) = &mut self.app.close_prompt
            {
                prompt.presented(kind, Instant::now(), self.app.turns);
            }
        }
        match completion {
            Some(Completion::Drawn(Some(Receipt {
                identity: mut candidate,
                target,
                attachments,
                mut drawn,
                headings,
            }))) => {
                if self.app.window_occluded
                    || !self.geometry.is_some_and(|geometry| geometry.has_output)
                    || self.raw.is_some()
                    || self.identity != target
                    || candidate.generation != self.app.presentation.generation
                {
                    return;
                }
                let Some(window) = self.rune_window() else {
                    return;
                };
                let first_replacement = window.recovery.get() == RuneRecovery::WaitingForDraw;
                if first_replacement {
                    window.recovery.set(RuneRecovery::WaitingForTerminal);
                    self.app.render_notice = None;
                    self.app.resync_lost_device_images();
                    candidate.generation = self.app.presentation.generation;
                }
                let window = self.rune_window().unwrap();
                for (mark, (current, drawn_attachment)) in self
                    .attachments(&window.layout.borrow())
                    .into_iter()
                    .zip(attachments)
                    .enumerate()
                {
                    if current != drawn_attachment {
                        drawn &= !(1 << mark);
                    }
                }
                // A frame of an earlier heading binding certifies no heading.
                if headings != window.heading_binding.get() {
                    drawn &= !(1 << HEADINGS);
                }
                if drawn & (1 << SELECTED) == 0 {
                    candidate.revision = None;
                }
                let reopen = window.recovery.get() == RuneRecovery::WaitingForTerminal
                    && candidate.revision.is_some();
                if reopen {
                    window.recovery.set(RuneRecovery::Ready);
                }
                window.withdrawn.set(false);
                window.covered.set(false);
                let readiness_changed =
                    (drawn ^ window.drawn.replace(drawn)) & (1 << SELECTED) != 0;
                self.app.presentation.publish(candidate);
                if reopen && let Some(focus) = self.app.input.latest_focus() {
                    self.app.send(focus);
                }
                if let Some(mut painted) = self.frames.view.take() {
                    self.app.links.unshifted = painted.unshifted && drawn & (1 << SELECTED) != 0;
                    self.app.links.shown =
                        painted.shown.take().filter(|_| self.app.links.unshifted);
                    if let Some(bridge) = self.frames.a11y.borrow_mut().as_mut() {
                        bridge.painted(self.frames.painted.borrow().as_ref(), &painted);
                    }
                    self.frames.painted.replace(Some(painted));
                }
                if first_replacement
                    || reopen
                    || readiness_changed && self.app.terminal_ime_allowed()
                {
                    self.app.refresh_client_view();
                }
                self.trace_presented(candidate, drawn, dialog.map(|receipt| receipt.bounds));
                #[cfg(feature = "gpu-recovery-proof")]
                if let Some(target) = target {
                    recovery_probe::presented(self, target, candidate);
                }
                self.app.inspect_pointer_link();
                if let Some(revision) = candidate.revision {
                    let now = Instant::now();
                    self.app.terminal.selection_presented(revision, now);
                    self.app.flush_deferred_selection(revision);
                    self.app.native_requests.redraw |= self.app.advance_terminal_scroll(now);
                }
            }
            Some(Completion::Surface) => {
                self.app.reset_cursor_animation();
                self.withdraw_surface(false);
            }
            Some(Completion::Drawn(None)) => {
                self.frames.animating.set(false);
                self.withdraw_terminal(false);
            }
            Some(Completion::Covered) => {
                if let Some(window) = self.rune_window() {
                    window.covered.set(true);
                    window.forget_draw();
                }
                self.app.presentation.unpublish();
                self.app.presentation.popup_close = None;
                self.app.presentation.terminal_presented = false;
                self.app.stop_covered_motion();
                self.app.reset_cursor_animation();
            }
            None => {}
        }
    }

    fn withdraw_surface(&mut self, device_lost: bool) {
        self.frames.discard();
        if let Some(window) = self.rune_window() {
            window.forget_draw();
        }
        self.withdraw_terminal(device_lost);
    }

    fn withdraw_terminal(&mut self, device_lost: bool) {
        if self.rune_window().is_some_and(|window| {
            window.drawn.set(0);
            device_lost || !window.withdrawn.get()
        }) {
            self.app.presentation.withdraw();
        }
        // A dialog-only draw keeps its own presented controls live.
        let menu_press = self.app.window_menu.pressed.take().filter(|_| {
            self.app
                .presented_rune_dialog(DialogKindTag::WindowMenu)
                .is_some()
        });
        self.app.cancel_native_pointer_sequence(true);
        self.app.window_menu.pressed = menu_press;
        self.app.input.reset_scroll();
        self.app.cancel_terminal_scroll();
    }

    /// Applies one native geometry report: the output fact, then a scale change and a resize as
    /// winit orders them. The first report after the window exists compares against scale 1,
    /// the scale the initial size was chosen at (VEN-C19).
    fn apply_geometry(&mut self, geometry: Geometry) {
        self.apply_geometry_with(geometry, |control, size| {
            control
                .lane()
                .as_ref()
                .ok_or("the Rune window has no handle yet")?
                .resize_instant(size);
            Ok(())
        });
    }

    fn apply_geometry_with(
        &mut self,
        geometry: Geometry,
        resize: impl FnOnce(&Control<WindowHandle>, (f32, f32)) -> Result,
    ) {
        let Some(window) = self.rune_window() else {
            self.early.geometry = Some(geometry);
            self.begin();
            return;
        };
        let started = crate::frame_time();
        let had_output = self.geometry.is_some_and(|last| last.has_output);
        window.output.set(geometry.has_output);
        let (scale_changed, size_changed) = match self.geometry {
            None => (geometry.scale != 1.0, true),
            Some(last) => (last.scale != geometry.scale, last.size != geometry.size),
        };
        self.geometry = Some(geometry);
        self.raw = None;
        if size_changed || scale_changed {
            self.frames.discard();
            if let Some(window) = self.rune_window() {
                window.dialog_receipt.set(None);
            }
        } else if had_output && !geometry.has_output {
            self.withdraw_surface(false);
        }
        if !self.begin() {
            return;
        }
        if scale_changed {
            let scale = geometry.scale;
            self.app.apply_scale(scale, |size| {
                let width = f64::from(size.width) / scale;
                // The launch snapshot may have no bound. Never query or wait for one here.
                let width = self
                    .startup_width
                    .get()
                    .map_or(width, |&bound| width.min(f64::from(bound)));
                resize(
                    &self.control,
                    (width as f32, (f64::from(size.height) / scale) as f32),
                )
            });
        }
        // A scale change resizes too, at the same physical size: the renderer and the Orbit grid
        // follow the new cell metrics.
        if (size_changed || scale_changed) && !self.check_failure() {
            let (width, height) = geometry.size;
            self.window_event(WindowEvent::Resized(PhysicalSize::new(width, height)));
        }
        if geometry.has_output
            && !had_output
            && let Some(window) = self.rune_window()
        {
            window.request_redraw();
        }
        bench_trace(
            "rune_geometry",
            format_args!(
                "{} {} {} {}",
                geometry.size.0, geometry.size.1, geometry.scale, geometry.has_output
            ),
        );
        if (size_changed || scale_changed)
            && let Some(started) = started
        {
            bench_trace(
                "rune_apply",
                format_args!("{started} {}", crate::frame_elapsed(Some(started))),
            );
        }
    }

    /// Rune's raw size or scale, before Rune applies it and before `on_window_geometry` reports
    /// it. Input admitted at the applied geometry stops at once. A draw can qualify after the
    /// window returns to that geometry or the idle report applies the new one, with the
    /// canonical Resize. True when state changed.
    fn raw_geometry(&mut self, size: Option<(u32, u32)>, scale: Option<f64>) -> bool {
        let Some(applied) = self.geometry else {
            return false;
        };
        let last = self.raw.unwrap_or(applied);
        let raw = Geometry {
            size: size.unwrap_or(last.size),
            scale: scale.unwrap_or(last.scale),
            ..last
        };
        if raw != applied {
            self.raw = Some(raw);
        } else if self.raw.take().is_none() {
            return false;
        }
        if let Some(window) = self.rune_window() {
            window.output.set(self.raw.is_none() && applied.has_output);
            if self.raw.is_none() {
                // The idle report will see no change and Rune's own resize asks for no frame.
                window.request_redraw();
            }
        }
        // Input queued since the last move used a geometry the window no longer has.
        self.withdraw_surface(false);
        true
    }

    /// A raw event, counted once (typed callbacks share its cause): Venus settles size and scale;
    /// other events are unknown, never a no-op. True when the callback must finish.
    fn raw(&mut self, event: &WindowEvent, scale: impl FnOnce() -> f64, now: Instant) -> bool {
        let kind = Kind::of(event);
        let (size, scale) = match *event {
            WindowEvent::Resized(size) => (Some((size.width, size.height)), None),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => (None, Some(scale_factor)),
            // On macOS a drag across displays rescales the drawable before winit reports the scale.
            WindowEvent::Moved(_) => (None, Some(scale())),
            _ => {
                self.storms.count(kind, Effect::Unknown, now);
                return false;
            }
        };
        let (applied, raw) = (self.geometry.is_some(), self.raw);
        let changed = self.raw_geometry(size, scale);
        let failed = !self.begin();
        let finish = failed || changed;
        if let WindowEvent::Resized(s) = *event {
            let g = self.app.presentation.generation;
            bench_trace("resized", format_args!("{}x{} g={g}", s.width, s.height));
        }
        let outcome = match (self.raw != raw, applied && !failed && kind != Kind::Moved) {
            (true, _) => Effect::Productive,
            (false, true) => Effect::NoOp,
            (false, false) => Effect::Unknown,
        };
        self.storms.count(kind, outcome, now);
        finish
    }

    fn user_event(&mut self, event: UserEvent, tx: &mut Tx) -> bool {
        // Periodic workspace refreshes only redraw when Venus requests it.
        let force_redraw = !matches!(event, UserEvent::Workspace);
        if self.begin() {
            // Requests the event's own catch-up drains go to a queue of their own: put back into
            // Application's, the drain loop that hands them out would never end.
            let mut requested = NativeRequests::default();
            self.app.handle_user_event(event, collect(&mut requested));
            if !self.check_failure() {
                while let Some(request) = requested.take() {
                    self.apply(request);
                }
            }
        }
        self.finish(tx) || force_redraw
    }

    /// The first frame: Venus's window, with its hosted renderer on Rune's device, then the
    /// tail of `create_window` and the native facts that came first.
    fn create_window(&mut self, renderer: Renderer, geometry: SlotGeometry) {
        let scale_factor = f64::from(geometry.scale());
        report(format_args!("window scale factor {scale_factor}"));
        self.app.window = Some(WindowState {
            renderer,
            scale_factor,
            native: Box::new(RuneWindow {
                dialog_font: RefCell::new(self.dialog_font.take()),
                applied_title: RefCell::new(Some(INITIAL_TITLE.into())),
                ..RuneWindow::default()
            }),
        });
        let early = std::mem::take(&mut self.early);
        if let Some(geometry) = early.geometry {
            self.apply_geometry(geometry);
        }
        if self.check_failure() {
            return;
        }
        if self.app.initial_scale_pending {
            self.app.reveal_workspace_selection();
        } else {
            self.app.start_initial_attachment();
        }
        self.app.refresh_client_view();
        if let Some(focused) = early.focused {
            self.window_event(WindowEvent::Focused(focused));
        }
        if let Some(modifiers) = early.modifiers {
            self.window_event(WindowEvent::ModifiersChanged(modifiers));
        }
        if let Some(visible) = early.visible {
            self.window_event(WindowEvent::Occluded(!visible));
        }
        self.admit_present();
    }

    fn check_failure(&mut self) -> bool {
        if !self.failed
            && !self.control.exiting.load(Ordering::Acquire)
            && let Some(message) = self
                .app
                .fatal_error
                .take()
                .or_else(|| self.handle.window_error())
        {
            self.latch_failure(message);
        }
        self.failed
    }

    fn latch_failure(&mut self, message: String) {
        self.failed = true;
        self.failure.set(message);
        self.control.quit();
        self.frames.discard();
        self.app.presentation.invalidate();
        self.app.terminal.deferred_selection.clear();
        self.app.input.cancel_selection();
        self.app.terminal.transport = None;
        self.app.column_views.clear();
        self.app.workspace_transport = None;
        self.app.paste_target = None;
        self.app.window = None;
        self.app.dialog = None;
        self.app.next_dialog_age = None;
        self.app.close_prompt = None;
        self.app.native_requests = NativeRequests::default();
    }

    fn fail(&mut self, message: String) {
        if !self.failed && !self.control.exiting.load(Ordering::Acquire) {
            self.latch_failure(message);
        }
    }

    fn renderer_ready(f: &mut Frame<'_, Self>) -> Result {
        Self::renderer_ready_with(f, |f, size_scale, fonts, look| {
            if device_loss_reported(f) {
                return Err("the Venus GPU device was lost during renderer setup".into());
            }
            let renderer = hosted_renderer(f, size_scale, fonts, look)?;
            if device_loss_reported(f) {
                return Err("the Venus GPU device was lost during renderer setup".into());
            }
            Ok(renderer)
        })
    }

    fn renderer_ready_with<'a>(
        f: &mut Frame<'a, Self>,
        hosted: impl FnOnce(
            &Frame<'a, Self>,
            ((u32, u32), f64),
            FontSetup,
            crate::render::HostedLook,
        ) -> std::result::Result<Renderer, String>,
    ) -> Result {
        let current =
            f.rt.state
                .identity
                .filter(|(key, _)| *key == f.device_key());
        let target = frame_target(f, current)?;
        if current.is_none() {
            let host = &mut f.rt.state;
            let app = &host.app;
            if app.background_opacity < 1.0 && !f.rt.transparent {
                return Err("the GPU surface does not support premultiplied transparency".into());
            }
            // The dialog face that draws the headings is the host's until the first window takes
            // it. Rune writes linear heading colours where Venus writes encoded ones (eon-yp6vg.12).
            let headings = host.dialog_font.is_some()
                || host
                    .rune_window()
                    .is_some_and(|window| window.dialog_font.borrow().is_some());
            if headings && !f.format.is_srgb() {
                return Err("Rune draws heading controls only on an sRGB target".into());
            }
            bench_trace(
                "surface_alpha",
                format_args!("{} {}", app.background_opacity, f.rt.transparent),
            );
            let look = crate::render::HostedLook {
                background_opacity: app.background_opacity,
                padding_color: app.padding_color,
                cursor_tail: app.cursor_tail,
                pane_frames: app.pane_frames,
                panel_heading: app.panel_heading,
                detect_local_hosts: app.detect_local_hosts,
                focus_color: app.focus_color,
                border_width: app.border_width,
                focus_border_width: app.focus_border_width,
                animate_working_badge: app.animate_working_badge,
            };
            let icon = app.eon_icon.clone();
            rune::text::lend(&mut f.rt.text, || f.rt.state.withdraw_device());
            let geometry = root_slot(f.size, f.rt.env.scale);
            let (previous, size, scale, gpu, fonts) = match f.rt.state.app.window.take() {
                Some(WindowState {
                    renderer,
                    native,
                    scale_factor,
                }) => (
                    Some(native),
                    renderer.size().into(),
                    scale_factor,
                    !renderer.software,
                    renderer.into_fonts(),
                ),
                None => (
                    None,
                    geometry.size(),
                    f64::from(geometry.scale()),
                    false,
                    f.rt.state
                        .fonts
                        .take()
                        .ok_or("the Venus host lost its fonts before its first window")?,
                ),
            };
            let mut renderer = match hosted(f, (size, scale), fonts, look) {
                Ok(renderer) => renderer,
                Err(error) => {
                    f.rt.state.fail(error.clone());
                    return Err(error.into());
                }
            };
            f.rt.state.app.adapter_replaced(gpu, renderer.software);
            let adapter = gpu_adapter_line(&renderer.adapter_info());
            f.rt.state.frames.timings.borrow_mut().started = false;
            renderer.enable_workspace_slots(icon);
            if headings {
                renderer.enable_hosted_headings();
            }
            if crate::frame_time().is_some() {
                f.rt.state
                    .frames
                    .adapter
                    .replace(Some(renderer.frame_adapter()));
            }
            f.rt.state.identity = Some(target);
            if let Some(native) = previous {
                f.rt.state.app.window = Some(WindowState {
                    renderer,
                    native,
                    scale_factor: scale,
                });
            } else {
                rune::text::lend(&mut f.rt.text, || {
                    f.rt.state.create_window(renderer, geometry);
                });
            }
            // A first window that fails initial admission discards its renderer unrecorded.
            if f.rt.state.app.window.is_some() {
                report(format_args!("gpu adapter {adapter}"));
            }
        }
        Ok(())
    }

    fn prepare_workspace_frame(&mut self, cursor_delta: f32) -> Result<PresentationIdentity> {
        let app = &mut self.app;
        let started = crate::frame_time();
        app.sync_images();
        app.prepare_workspace();
        app.reset_cursor_animation_for_frame();
        let offset = app.terminal_scroll_offset();
        let unshifted = offset == 0.0;
        let DrawView {
            dialog,
            workspace,
            candidate,
            shown,
        } = app.draw_view(unshifted);
        let scene = app.terminal.model.current_scene();
        let columns = column_scenes(
            &app.workspace_model,
            &app.column_views,
            workspace.as_deref(),
        );
        let scroll = if candidate.revision.is_some() {
            (app.terminal.model.scroll_preview(), offset)
        } else {
            (None, 0.0)
        };
        let status = app.status_for(scroll.1 == 0.0, candidate);
        let scrollback = app.visible_scrollback_label(workspace.as_deref());
        let focus = app.projected_focus();
        let held_dialog = dialog.as_deref().filter(|_| !app.rune_dialog_open());
        let scene_ns = crate::frame_elapsed(started);
        let window = app
            .window
            .as_mut()
            .expect("prepared after window admission");
        window.renderer.set_scrollback_label(scrollback);
        window
            .renderer
            .set_hyperlink(shown.as_ref().map(|link| (link.row, link.column)));
        let mut clips = [None; PARTS];
        for slot in &window.native.layout.borrow().slots {
            clips[slot.mark as usize] = slot.clip.map(|clip| (clip, slot.card));
        }
        let (full_rebuild, rebuild_ns, prepare_ns) = window.renderer.prepare_workspace_slots(
            scene,
            scroll,
            workspace.as_deref(),
            &columns,
            held_dialog,
            focus.unwrap_or(WorkspaceFocus::Terminal),
            &status,
            (app.blink_visible, Some(cursor_delta)),
            app.input.preedit(),
            candidate.generation,
            clips,
        )?;
        self.frames.view.replace(Some(PaintedView {
            workspace,
            dialog,
            focus,
            status,
            unshifted,
            shown,
        }));
        if started.is_some() {
            let mut work = self.frames.work.take().unwrap_or_default();
            work.revision = candidate.revision;
            work.received = work
                .revision
                .and_then(|revision| app.terminal.transport.as_ref()?.frame_received_ns(revision));
            work.scene += scene_ns + take_scene_build_ns(&mut app.terminal, &mut app.column_views);
            work.scene_in_encode += scene_ns;
            work.render.rebuild_ns += rebuild_ns;
            work.render.prepare_ns += prepare_ns;
            work.render.full_rebuild |= full_rebuild;
            work.venus += crate::frame_elapsed(started);
            self.frames.work.replace(Some(work));
        }
        Ok(candidate)
    }

    fn trace_presented(&self, candidate: PresentationIdentity, drawn: u8, rune: Option<SceneRect>) {
        if !bench_tracing() {
            return;
        }
        let Some(WindowState {
            native: window,
            renderer,
            ..
        }) = &self.app.window
        else {
            return;
        };
        let layout = window.layout.borrow();
        let metrics = renderer.metrics();
        let models = self.slot_models(&layout);
        bench_trace(
            "grid",
            format_args!("{} {} {}", metrics.width, metrics.height, metrics.padding),
        );
        let target = |name: &str, rect: SceneRect| {
            let (x, y, w, h) = (rect.left, rect.top, rect.width, rect.height);
            bench_trace("target", format_args!("{name} {x} {y} {w} {h}"));
        };
        for slot in &layout.slots {
            if drawn & (1 << slot.mark) == 0 {
                continue;
            }
            let name = slot
                .column
                .map_or_else(|| "terminal".to_owned(), |index| format!("column-{index}"));
            target(&name, slot.viewport);
            let clip = slot.clip.expect("published slot is clipped");
            let stamp = models[slot.mark as usize]
                .and_then(SessionModel::image_attachment)
                .unwrap_or_default();
            bench_trace(
                "rune_slot",
                format_args!(
                    "{name} {} {stamp} {} {} {} {} {}",
                    slot.pane,
                    layout.scale,
                    clip.left,
                    clip.top,
                    clip.right(),
                    clip.bottom()
                ),
            );
        }
        let painted = self.frames.painted.borrow();
        if let Some(workspace) = painted.as_ref().and_then(|view| view.workspace.as_ref()) {
            // Only the visible part takes a click, as in `hit_test`.
            for tab in &workspace.tabs {
                if let Some(rect) = tab.rect.intersection(workspace.tab_viewport) {
                    target(&format!("tab-{}", tab.id), rect);
                }
            }
            for pane in workspace.column_panes().flat_map(|(panes, _)| panes) {
                if let Some(rect) = pane.rect.intersection(workspace.header_viewport) {
                    target(&format!("pane-{}", pane.id), rect);
                }
            }
            for control in &workspace.controls {
                target(&format!("control-{:?}", control.kind), control.rect);
            }
        }
        // Rune attests the dialogs that it draws. Venus paints only the inbox.
        if let Some(bounds) = rune {
            target("dialog", bounds);
        } else if let Some(dialog) = painted.as_ref().and_then(|view| view.dialog.as_ref())
            && *dialog.kind() == DialogKind::AttentionInbox
        {
            target("dialog", dialog.bounds);
            for chip in &dialog.filters {
                target(&format!("filter-{:?}", chip.filter), chip.rect);
            }
        }
        self.app.trace_presented(candidate);
    }

    fn slot_models(&self, layout: &Layout) -> [Option<&SessionModel>; PARTS] {
        let mut models = [None; PARTS];
        models[SELECTED as usize] = Some(&self.app.terminal.model);
        for (index, endpoint, _) in self.app.workspace_model.column_attachments() {
            if let Some(slot) = layout.peer(index) {
                models[slot.mark as usize] = self
                    .app
                    .column_views
                    .iter()
                    .find(|view| view.active_endpoint.as_deref() == Some(endpoint))
                    .map(|view| &view.model);
            }
        }
        models
    }

    fn attachments(&self, layout: &Layout) -> [u64; PARTS] {
        self.slot_models(layout).map(|model| {
            model
                .and_then(SessionModel::image_attachment)
                .unwrap_or_default()
        })
    }

    fn view(&self, scale: f32, active: bool) -> rune::El {
        let window = self.rune_window();
        let layout = window
            .map(|window| window.layout.borrow().clone())
            .unwrap_or_default();
        let attachments = self.attachments(&layout);
        let headings = window
            .and_then(|window| {
                let family = window.dialog_font.borrow().as_ref()?.family();
                Some(headings::view(
                    &window.headings.borrow(),
                    family,
                    &self.app.window.as_ref()?.renderer,
                    self.app
                        .projected_focus()
                        .unwrap_or(WorkspaceFocus::Terminal),
                ))
            })
            .unwrap_or_else(|| [rune::el(), rune::el()]);
        let headings = if active && a11y::modal(self).1 {
            headings.map(rune::El::a11y_hidden)
        } else {
            headings
        };
        let root = layout.view(|slot| attachments[slot.mark as usize], headings);
        let caret = window
            .filter(|window| window.drawn.get() & (1 << SELECTED) != 0)
            .and_then(|window| window.ime_area.get());
        if let Some(window) = window {
            window.ime_caret.set(caret.is_some());
        }
        root.children(caret.map(|area| {
            let [x, y, w, h] = ime_rect(area, scale);
            rune::el().absolute(x, y).w(w).h(h).ime_cursor()
        }))
        .children(window.and_then(|window| {
            let paint = window.dialog_paint.borrow();
            self.app
                .dialog
                .as_deref()
                .filter(|_| self.app.rune_dialog_open())
                .zip(paint.as_ref())
                .map(|(scene, paint)| {
                    let version = (
                        window.dialog_generation.get(),
                        active,
                        &self.app.window_menu.highlighted,
                    );
                    rune::memo("eon-dialog", version, || paint.view(scene, active))
                })
        }))
        .children(a11y::view(self, active, &layout, scale))
    }

    fn admit_drawn(
        &mut self,
        layout: &Layout,
        mut identity: PresentationIdentity,
        mask: u8,
        attachments: [u64; PARTS],
        headings: bool,
    ) {
        let Some(window) = &self.app.window else {
            return;
        };
        let metrics = window.renderer.metrics();
        let models = self.slot_models(layout);
        let mut drawn = 0;
        for slot in &layout.slots {
            if mask & (1 << slot.mark) != 0
                && models[slot.mark as usize].is_some_and(|model| {
                    model
                        .current_scene()
                        .zip(surface_size(rect_screen(slot.viewport), metrics))
                        .is_some_and(|(scene, size)| Application::scene_matches_grid(scene, size))
                })
            {
                drawn |= 1 << slot.mark;
            }
        }
        if drawn & (1 << SELECTED) == 0 {
            identity.revision = None;
        }
        if self.raw.is_none()
            && self.geometry.is_some_and(|geometry| {
                geometry.has_output
                    && geometry.size == (layout.size.width, layout.size.height)
                    && geometry.scale as f32 == layout.scale
            })
        {
            self.frames.staged.set(Some(Receipt {
                identity,
                target: self.identity,
                attachments,
                drawn: drawn | (1 << OVERLAY) | (u8::from(headings) << HEADINGS),
                headings: self
                    .rune_window()
                    .map_or(0, |window| window.heading_binding.get()),
            }));
        }
    }

    /// Whether accessibility may act on a heading control now (eon-yp6vg.12): the attested
    /// frame holds it, the presented geometry is current, and a focus event
    /// is not the echo of Venus's own focus.
    fn admits_heading(&self, target: &HeadingTarget, click: bool) -> bool {
        let Some(frame) = self.rune_window().and_then(RuneWindow::attested_headings) else {
            return false;
        };
        frame.admits(target)
            && (*target != HeadingTarget::ReturnToLive || frame.scrollback().is_some())
            && self.app.presentation.has_presented_geometry()
            && (click || self.app.focused_heading().as_ref() != Some(target))
    }

    /// Before the view: hover and press from the current pointer. True when the heading visuals
    /// changed.
    fn refresh_headings(&mut self) -> bool {
        let Some(window) = &self.app.window else {
            return false;
        };
        let before = window.renderer.header_interaction().clone();
        let workspace = self.app.workspace_scene();
        let dialog_open = self.app.dialog_open();
        self.app
            .update_chrome_interaction(workspace.as_deref(), dialog_open);
        self.app
            .window
            .as_ref()
            .is_some_and(|window| *window.renderer.header_interaction() != before)
    }

    fn heading_attested(&self, target: &HeadingTarget) -> bool {
        self.rune_window()
            .and_then(|window| window.attested_headings())
            .is_some_and(|frame| frame.focusable(target))
    }

    /// Moves Rune's accessibility focus to the heading Venus's focus is on, once an attested
    /// frame holds that control, and off any other heading meanwhile. A Rune dialog keeps Rune's
    /// focus in its modal and saves no heading to restore, so a heading blurs as that dialog
    /// mounts. Behind one Venus paints (the Attention inbox) the heading blurs once the built
    /// tree is modal and restores once the next tree is not.
    fn sync_heading_focus(&mut self, tx: &mut Tx) {
        let (built_modal, next_modal) = a11y::modal(self);
        let rune_dialog = self.app.rune_dialog_open();
        let venus_dialog = !rune_dialog && next_modal;
        if venus_dialog && !built_modal {
            return;
        }
        let focus = (!rune_dialog && !venus_dialog)
            .then(|| self.app.focused_heading())
            .flatten()
            .filter(|target| self.heading_attested(target))
            .map(|target| target.key());
        if focus != self.heading_focus {
            match &focus {
                Some(key) => tx.focus(key, false),
                None => tx.blur(),
            }
            self.heading_focus = focus;
        }
    }

    fn dispatch_window_event(
        &mut self,
        event: &WindowEvent,
        scale: impl FnOnce() -> f64,
        drag_window: impl FnOnce() -> std::result::Result<(), winit::error::ExternalError>,
        tx: &mut Tx,
    ) -> (bool, Option<CursorIcon>) {
        // Input goes on to Venus; `native_event` ignores the size and scale events `raw` settles.
        let consumed = (self.raw(event, scale, Instant::now()) && self.finish(tx))
            || self.native_event(event, drag_window, tx);
        let cursor = (!self.closing)
            .then(|| self.rune_window()?.take_cursor())
            .flatten();
        (consumed, cursor)
    }

    fn observe_mismatch(&mut self, mark: u32, detail: Option<String>) -> bool {
        let cache = &mut self.mismatches[mark as usize];
        let Some(detail) = detail else {
            *cache = None;
            return false;
        };
        if let Some((last, reported)) = cache
            && *last == detail
        {
            if !*reported {
                report(&detail);
                *reported = true;
            }
            return false;
        }
        *cache = Some((detail, false));
        true
    }
}

#[cfg(test)]
std::thread_local! {
    /// Simulates Rune's frame GPU handle reporting a device loss during hosted setup.
    static SYNTHETIC_DEVICE_LOSS: Cell<bool> = const { Cell::new(false) };
}

/// Whether Rune reports the frame's GPU device lost, including a synthetic test loss signal.
fn device_loss_reported(f: &Frame<'_, Host>) -> bool {
    #[cfg(test)]
    if SYNTHETIC_DEVICE_LOSS.with(|pending| pending.replace(false)) {
        return true;
    }
    f.gpu_handle().is_some_and(|gpu| gpu.is_lost())
}

/// The heading controls the hosted renderer captured last.
fn window_headings(host: &Host) -> Option<Arc<headings::HeadingFrame>> {
    host.app
        .window
        .as_ref()?
        .renderer
        .hosted_headings()
        .cloned()
}

fn root_slot((width, height): (u32, u32), scale: f32) -> SlotGeometry {
    SlotGeometry::new([0.0, 0.0, width as f32, height as f32], scale)
}

/// Draws the held layers and each independently attested terminal slot.
struct HostCompositor {
    frames: Rc<FrameHandoff>,
    instances: Vec<rune::render::Instance>,
}

impl Compositor<Host> for HostCompositor {
    fn animating(&self) -> bool {
        self.frames.animating.get()
    }

    fn render(&mut self, f: &mut Frame<'_, Host>) {
        if let Err(error) = self.render_frame(f) {
            let recoverable =
                f.rt.state.app.window.is_some() && f.gpu_handle().is_some_and(|gpu| gpu.is_lost());
            if recoverable {
                rune::text::lend(&mut f.rt.text, || f.rt.state.withdraw_device());
            } else {
                f.rt.state.fail(error.to_string());
            }
        }
    }
}

impl HostCompositor {
    fn new(frames: &Rc<FrameHandoff>) -> Self {
        Self {
            frames: Rc::clone(frames),
            instances: Vec::new(),
        }
    }

    fn render_frame(&mut self, f: &mut Frame<'_, Host>) -> Result {
        self.frames.animating.set(false);
        if let Some(rows) = &self.frames.slot_scenes {
            rows.borrow_mut().clear();
        }
        let loss = f.gpu_handle();
        if f.rt
            .state
            .identity
            .is_some_and(|(key, _)| key != f.device_key())
        {
            self.frames.discard();
        }
        if !rune::text::lend(&mut f.rt.text, || f.rt.state.begin()) {
            return Ok(());
        }
        if !cfg!(test) && loss.is_none() {
            return Err("Rune native frame has no device loss signal".into());
        }
        if loss.as_ref().is_some_and(GpuHandle::is_lost) {
            rune::text::lend(&mut f.rt.text, || f.rt.state.withdraw_device());
            return Ok(());
        }
        Host::renderer_ready(f)?;
        f.rt.state.loss = loss;
        #[cfg(feature = "gpu-recovery-proof")]
        if let Some(probe) = &mut f.rt.state.proof {
            probe.device = Some(f.device.clone());
        }
        let host = &mut f.rt.state;
        if host.rune_window().is_none() {
            return Ok(());
        }
        host.frames.work.take();
        let candidate =
            rune::text::lend(&mut f.rt.text, || host.prepare_workspace_frame(f.dt as f32))?;
        let layout = host.rune_window().unwrap().layout.borrow().clone();
        let attachments = host.attachments(&layout);
        let mut seen = 0_u8;
        let mut drawn = 0_u8;
        let mut unknown = false;
        let mut failure = None;
        let mut wrong: [Option<String>; PARTS] = Default::default();
        let (size, format) = (f.size, f.format);
        let mounted = f.rt.presented("eon-dialog").is_some();
        let mut dialog_receipt = None;
        let instances = if mounted || f.rt.marks.len() != f.rt.instances.len() {
            let host = &f.rt.state;
            let native = host.rune_window().unwrap();
            let paint = native.dialog_paint.borrow();
            let scale = f.rt.env.scale;
            let dialog = paint
                .as_ref()
                .filter(|paint| {
                    mounted
                        && paint.size == size
                        && paint.metrics.scale == scale
                        && host.app.dialog.is_some()
                        && host.app.rune_dialog_open()
                        && !host.app.window_occluded
                        && host.raw.is_none()
                        && host.geometry.is_some_and(|geo| {
                            geo.has_output && geo.size == size && geo.scale as f32 == scale
                        })
                })
                .and_then(|paint| {
                    let (rect, opacity) = f.rt.presented(&paint.key)?;
                    if opacity <= 0.0
                        || !f
                            .rt
                            .instances
                            .iter()
                            .any(|instance| chrome_effect(instance, dialog::FRAME))
                    {
                        return None;
                    }
                    let [left, top, width, height] = rect.map(|value| value * scale);
                    let kind = DialogKindTag::of(host.app.dialog.as_deref()?.kind());
                    dialog_receipt = paint.family.map(|_| DialogReceipt {
                        generation: native.dialog_generation.get(),
                        bounds: SceneRect {
                            left,
                            top,
                            width,
                            height,
                        },
                        kind,
                    });
                    Some(paint)
                });
            if !compose_chrome_instances(f.rt, dialog, &mut self.instances) {
                self.instances
                    .extend_from_slice(without_chrome(&f.rt.instances));
                dialog_receipt = None;
            }
            if dialog_receipt.is_none() {
                native.dialog_receipt.set(None);
                host.frames.dialog_completed.take();
            }
            self.instances.as_slice()
        } else {
            &f.rt.instances
        };
        let window = f.rt.state.app.window.as_mut().unwrap();
        f.ui.prepare(f.device, f.queue, &mut f.rt.text.atlas, instances, size);
        f.ui.draw_with(f.encoder, f.target, [0.0; 4], &mut |pass, site| {
            let Some(mark) = site
                .mark
                .checked_sub(EFFECT_BASE)
                .filter(|&mark| mark <= OVERLAY)
            else {
                unknown = true;
                return;
            };
            if site.format != format || site.in_layer || site.srgb_blend {
                failure = Some(format!(
                    "incompatible Venus workspace pass ({:?}, layer: {}, sRGB: {})",
                    site.format, site.in_layer, site.srgb_blend
                ));
                return;
            }
            if seen & (1 << mark) != 0 {
                unknown = true;
                return;
            }
            seen |= 1 << mark;
            if site.origin != [0.0; 2]
                || site.size != [size.0, size.1]
                || (layout.size.width, layout.size.height) != size
                || site.scale != layout.scale
            {
                unknown = true;
                return;
            }
            if matches!(mark, BACKDROP | OVERLAY) {
                if site.instance.rect != [0.0, 0.0, size.0 as f32, size.1 as f32]
                    || site.instance.fade != [0; 4]
                {
                    unknown = true;
                    return;
                }
            } else {
                let Some(slot) = layout.slots.iter().find(|slot| slot.mark == mark) else {
                    unknown = true;
                    return;
                };
                if !slot.attests(site, attachments[mark as usize]) {
                    wrong[mark as usize] = Some(format!(
                        "Venus slot {} at generation {} expected {:?}/{:?} at {}, drew {:?}/{:?} at {}",
                        slot.pane,
                        candidate.generation,
                        slot.viewport,
                        slot.clip,
                        layout.scale,
                        site.instance.rect,
                        site.instance.clip,
                        site.scale
                    ));
                    return;
                }
                let clip = slot.clip.expect("attested visible clip");
                pass.set_scissor_rect(
                    clip.left as u32,
                    clip.top as u32,
                    clip.width as u32,
                    clip.height as u32,
                );
            }
            pass.set_viewport(0.0, 0.0, size.0 as f32, size.1 as f32, 0.0, 1.0);
            match window.renderer.draw_workspace_part(pass, mark) {
                Ok(()) => drawn |= 1 << mark,
                Err(error) => failure = Some(error.to_string()),
            }
        });
        window.renderer.end_frame_hosted();
        if drawn & (1 << SELECTED) == 0 {
            window.renderer.reset_cursor_animation();
        }
        self.frames
            .animating
            .set(window.renderer.cursor_animation_active());
        if let Some(error) = failure {
            return Err(error.into());
        }
        // The heading controls: a new capture binds for the next frame's view; the bound one
        // attests from this frame's instances.
        let face_problem = rune::text::lend(&mut f.rt.text, || window.renderer.rune_face_problem());
        let host = &f.rt.state;
        let native = host.rune_window().unwrap();
        let captured = window_headings(host);
        let binding = captured
            .as_ref()
            .map_or(headings::Binding::Same, |frame| native.bind_headings(frame));
        let rebound = binding == headings::Binding::Rebound;
        // This frame drew the wider capture a narrowing kept, attested or not.
        let narrowed = binding == headings::Binding::Narrowed;
        let heading_problem = if rebound || narrowed || captured.is_none() {
            None
        } else if let Some(problem) = captured
            .as_ref()
            .and_then(|frame| frame.face_problem.clone())
            .or(face_problem)
        {
            Some(problem)
        } else if !rune::text::lend(&mut f.rt.text, || {
            native
                .dialog_font
                .borrow_mut()
                .as_mut()
                .is_some_and(dialog::Font::validate)
        }) {
            Some("Rune no longer selects the admitted heading face".to_owned())
        } else {
            headings::attest(&native.headings.borrow(), &f.rt.instances, &f.rt.marks).err()
        };
        let headings_drawn = captured.is_some()
            && !rebound
            && heading_problem.is_none()
            && (!narrowed || native.attested_headings().is_some());
        let host = &mut f.rt.state;
        if let Some(rows) = &host.frames.slot_scenes {
            rows.replace(slot_scenes(&layout, host.slot_models(&layout), drawn));
        }
        // A narrowing frame drew the wider capture: the next frame draws the narrower one.
        let mut retry = rebound || narrowed;
        retry |= host.observe_mismatch(HEADINGS, heading_problem);
        for slot in &layout.slots {
            let problem = wrong[slot.mark as usize].take().or_else(|| {
                (slot.clip.is_some() && seen & (1 << slot.mark) == 0).then(|| {
                    format!(
                        "Venus slot {} missing, expected {:?}/{:?} at {}",
                        slot.pane, slot.viewport, slot.clip, layout.scale
                    )
                })
            });
            retry |= host.observe_mismatch(slot.mark, problem);
        }
        let chrome = (1 << BACKDROP) | (1 << OVERLAY);
        if unknown || drawn & chrome != chrome {
            host.withdraw_surface(false);
            retry |= host.observe_mismatch(
                BACKDROP,
                Some(format!(
                    "Venus workspace target did not attest: applied {:?}, drawable {size:?}",
                    layout.size
                )),
            );
        } else {
            host.observe_mismatch(BACKDROP, None);
            host.admit_drawn(&layout, candidate, drawn, attachments, headings_drawn);
            host.frames.dialog_staged.set(dialog_receipt);
        }
        let reprepare = mounted
            && host.app.rune_dialog_open()
            && host.app.dialog.is_none()
            && host.raw.is_none()
            && rune::text::lend(&mut f.rt.text, || host.app.prepare_rune_dialog());
        if retry || reprepare {
            f.rt.invalidate();
        }
        Ok(())
    }
}

fn view(host: &Host, cx: &mut rune::Cx<Host>) -> rune::El {
    host.view(cx.env().scale, cx.a11y_active())
}

/// The native callback for Application's own drains: requests go to `requested`, never back
/// into the queue being drained.
fn collect(requested: &mut NativeRequests) -> impl FnMut(&mut Application, NativeRequest) + '_ {
    |_, request| requested.request(request)
}

fn on_geometry(host: &mut Host, geometry: WindowGeometry, tx: &mut Tx) -> bool {
    host.apply_geometry(geometry.into());
    host.finish(tx)
}

/// Structural events withdraw geometry before any pending receipt can be applied.
fn on_window_event(host: &mut Host, window: &Window, event: &WindowEvent, tx: &mut Tx) -> bool {
    #[cfg(target_os = "macos")]
    matches!(event, WindowEvent::RedrawRequested).then(|| macos_command_q(host, "redraw"));
    dispatch_native_window_event(
        host,
        event,
        || window.scale_factor(),
        || window.drag_window(),
        |icon| window.set_cursor(icon),
        tx,
    )
}

fn dispatch_native_window_event(
    host: &mut Host,
    event: &WindowEvent,
    scale: impl FnOnce() -> f64,
    drag_window: impl FnOnce() -> std::result::Result<(), winit::error::ExternalError>,
    set_cursor: impl FnOnce(CursorIcon),
    tx: &mut Tx,
) -> bool {
    let (consumed, cursor) = host.dispatch_window_event(event, scale, drag_window, tx);
    if let Some(icon) = cursor {
        set_cursor(icon);
    }
    consumed
}

fn on_focus(host: &mut Host, focused: bool, tx: &mut Tx) {
    if host.begin() {
        if host.app.window.is_none() {
            host.early.focused = Some(focused);
            host.early.modifiers = host.early.modifiers.filter(|_| focused);
        } else {
            host.window_event(WindowEvent::Focused(focused));
        }
    }
    host.finish_live(tx);
}

fn on_visibility(host: &mut Host, visible: bool, tx: &mut Tx) {
    if !visible {
        host.frames.discard();
        if let Some(window) = host.rune_window() {
            window.forget_draw();
        }
    }
    if host.begin() {
        if host.app.window.is_none() {
            host.early.visible = Some(visible);
        } else {
            host.window_event(WindowEvent::Occluded(!visible));
        }
    }
    host.finish_live(tx);
}

/// A compositor close request (or macOS Quit, before the first frame too) is Venus's to decide
/// under VEN-C8; Rune keeps the window until Venus exits through its lane.
fn on_close_request(host: &mut Host, tx: &mut Tx) -> CloseResponse {
    if !host.closing && host.begin() {
        if host.app.window.is_some() {
            host.window_event(WindowEvent::CloseRequested);
        } else {
            host.app.request_close();
        }
    }
    host.finish_live(tx);
    CloseResponse::Defer
}

/// Yes only for a Venus already exiting, so a logout is not refused for a window that ends.
fn on_quit_request(host: &mut Host, tx: &mut Tx) -> QuitResponse {
    on_close_request(host, tx);
    let exit = host.closing || host.failed || host.control.exiting.load(Ordering::Acquire);
    [QuitResponse::Defer, QuitResponse::Quit][usize::from(exit)]
}

/// A shown window takes `focus`, and Rune's default restores a hidden one; an exiting one neither.
fn on_reopen_with(host: &mut Host, shown: bool, tx: &mut Tx, focus: impl FnOnce(&Host)) -> bool {
    let live = !host.closing && host.begin();
    (live && shown).then(|| focus(host));
    host.finish_live(tx);
    !live
}

#[cfg(target_os = "macos")]
fn macos_command_q(host: &Host, ev: &str) -> bool {
    let run = |m| objc2_app_kit::NSApplication::sharedApplication(m).isRunning();
    let sync = || host.handle.update_if(|h, _| macos_command_q(h, "sync"));
    host.step_command_q(ev, |op| match op {
        "run" => objc2::MainThreadMarker::new().is_some_and(run),
        "rel" => (super::release_command_q(), false).1,
        _ => (sync(), false).1,
    })
}

/// Rune is already closing the window. Record teardown without requesting another close.
fn on_close(host: &mut Host, tx: &mut Tx) {
    host.closing = true;
    host.frames.discard();
    if host.begin() {
        host.window_event(WindowEvent::Destroyed);
    }
    host.frames.end_diagnostics();
    host.finish_live(tx);
}

/// Every frame and wake: the end of a native turn, as winit's `about_to_wait`.
fn poll(host: &mut Host, _clock: f64, tx: &mut Tx) -> bool {
    if !host.begin() {
        return host.finish(tx);
    }
    if host.app.window.is_none() {
        // The first frame makes the window; admission is sampled on the turn after it.
        tx.wake_after(Duration::ZERO);
        return true;
    }
    host.admit_present();
    #[cfg(target_os = "macos")]
    macos_command_q(host, "poll").then(|| tx.wake_after(Duration::ZERO));
    let deadline = host.app.end_turn();
    let headings = host.refresh_headings();
    host.finish_with_deadline(tx, deadline) || headings
}

/// A heading control's accessibility action, between `begin` and `finish_live` as every input.
fn heading_act(host: &mut Host, target: &HeadingTarget, click: bool, tx: &mut Tx) {
    if !click {
        // Rune's focus is already on the control, admitted or not.
        host.heading_focus = Some(target.key());
    }
    if host.begin() && host.admits_heading(target, click) {
        host.app.heading_accessibility(target, click);
    }
    host.sync_heading_focus(tx);
    host.finish_live(tx);
}

/// Runs a launch through the Rune host. Errors are startup refusals and fatal window, render or
/// admission failures, as on winit.
pub(crate) fn run(arguments: LaunchArguments) -> Result {
    if arguments.supervised && arguments.workspace_socket.is_some() && !arguments.startup_admission
    {
        return Err(
            "Venus needs startup admission (stdin-ready-focus-v2) in an Eon \
                    workspace"
                .into(),
        );
    }
    #[cfg(target_os = "linux")]
    rune::tooling::set_app_id(Box::leak(arguments.application_id.clone().into_boxed_str()));
    #[cfg(target_os = "macos")]
    objc2_foundation::NSProcessInfo::processInfo()
        .setProcessName(&objc2_foundation::NSString::from_str("Eon"));
    let handle: Arc<OnceLock<AppHandle<Host>>> = Arc::default();
    let events = {
        let handle = Arc::clone(&handle);
        EventSink(Arc::new(move |event| match handle.get() {
            Some(handle) => {
                handle.update_if(move |host: &mut Host, tx| host.user_event(event, tx));
                true
            }
            None => false,
        }))
    };
    let mut application = Application::new(arguments, events);
    if application.startup_admission && application.workspace_socket.is_some() {
        let response = crate::read_workspace_response(&mut io::stdin().lock())?;
        if !matches!(response, eon_workspace_protocol::v52::Response::Snapshot(_)) {
            return Err("Venus startup admission requires an Eon workspace snapshot".into());
        }
        application.workspace_model.apply(response);
    }
    // VEN-C19: fonts and the initial grid are known before the window exists.
    let (fonts, dialog_font) = FontSetup::admit_startup(
        &application.fonts,
        std::env::var_os("EON_VENUS_FONT_DIRS").as_deref(),
        std::env::var_os("EON_VENUS_UI_FONT_DIR").as_deref(),
        application.workspace_socket.is_some(),
    )?;
    if let Some(warning) = &fonts.ui_font_warning {
        eprintln!("{warning}");
    }
    let initial = initial_window_size(
        application.columns,
        application.rows,
        fonts.metrics(1.0),
        1.0,
        application.workspace_model.snapshot(),
    )?;
    let failure = Failure::default();
    let launch_failure = failure.clone();
    let _ = EXIT_FAILURE.set(failure.clone());
    rune::fast_exit(exit_status);
    let result =
        rune::try_run_windows_with_args(rune::RunOptions::default(), [], move |displays| {
            startup_window(
                application,
                (fonts, dialog_font),
                handle,
                initial,
                displays,
                launch_failure.clone(),
                App::new,
            )
            .map_err(|error| launch_failure.set(error.to_string()))
            .ok()
        });
    failure.into_result()?;
    result.map_err(Into::into)
}

fn startup_window(
    mut application: Application,
    (fonts, dialog_font): (FontSetup, Option<dialog::Font>),
    handle: Arc<OnceLock<AppHandle<Host>>>,
    initial: PhysicalSize<u32>,
    displays: &[rune::Display],
    failure: Failure,
    build_app: impl FnOnce(AppSpec<Host>) -> App<Host>,
) -> Result<rune::WindowSpec<Host>> {
    let bound = initial_split_requested(&application)
        .then(|| smallest_startup_width(displays))
        .flatten();
    let width = initial.width.min(bound.unwrap_or(initial.width));
    let mut spec = AppSpec::new(
        INITIAL_TITLE,
        (width as f32, initial.height as f32),
        || unreachable!("App::init supplies the state"),
        view,
    );
    spec.poll = Some(poll);
    let frames = Rc::new(FrameHandoff {
        timings: RefCell::new(std::mem::take(&mut application.frame_timings)),
        trace: RefCell::new(Some(BenchTrace::start())),
        slot_scenes: bench_tracing().then(RefCell::default),
        ..FrameHandoff::default()
    });
    let mut app = configure_rune_window(build_app(spec).args(Vec::new()), &application)
        .srgb_blend(false)
        .attention_wait(SESSION_CLEANUP_TIMEOUT)
        .on_window_geometry(on_geometry)
        .on_window_event(on_window_event)
        .on_focus(on_focus)
        .on_visibility(on_visibility)
        .on_close_request(on_close_request)
        .on_quit_request(on_quit_request)
        .on_reopen(|h, v, tx| on_reopen_with(h, v, tx, |h| h.control.focus()))
        .on_close(on_close)
        .compositor(HostCompositor::new(&frames));
    // Vulkan blocks start at 16 MiB and grow to 64 MiB, as Eon's Rune fork did before eon-yp6vg.94:
    // Rune's 4..16 MiB default grows them early on Intel. macOS keeps Rune's default.
    #[cfg(target_os = "linux")]
    {
        app = app.gpu_memory_policy(rune::GpuMemoryPolicy::Manual {
            block_size: (16 << 20)..(64 << 20),
        });
    }
    let _ = handle.set(app.handle());
    let receipt_handle = app.handle();
    app = app.on_frame_encoded({
        let frames = Rc::clone(&frames);
        move |frame| {
            frames.record(frame);
            if let Some(rows) = &frames.slot_scenes {
                let rows = rows.take();
                if frame.outcome() == FrameOutcome::Drawn {
                    for row in rows {
                        bench_trace("slot_scene", format_args!("{row} {}", frame.seq()));
                    }
                }
            }
            if frames.report(frame.outcome(), frame.skipped()) {
                receipt_handle.update_if(Host::receive_frame);
            }
        }
    });
    let control = {
        let quit = app.handle();
        Arc::new(Control::new(move || quit.quit()))
    };
    app = app.on_window({
        let control = Arc::clone(&control);
        move |window: &WindowHandle| control.bind(window.clone())
    });
    if application.supervised {
        let control = Arc::clone(&control);
        thread::Builder::new()
            .name("venus-presentation-control".into())
            .spawn(move || {
                run_presentation_control(io::stdin().lock(), |event| control.control(event));
            })?;
        if !application.startup_admission {
            application.focus_reporter = admit_presentation(
                &mut io::stdout(),
                false,
                application.workspace_socket.is_some(),
                application.window_focused,
            )?;
        }
    }
    let mut host = Host::new(application, app.handle(), control, frames, Some(fonts));
    host.dialog_font = dialog_font;
    host.startup_width = bound.map_or_else(OnceLock::new, OnceLock::from);
    host.failure = failure;
    #[cfg(feature = "gpu-recovery-proof")]
    if let Ok(mode) = std::env::var("EON_VENUS_RECOVERY_PROOF_WORKER") {
        host.proof = Some(recovery_probe::Probe {
            mode,
            ..Default::default()
        });
    }
    Ok(rune::WindowSpec::from_app("main", app.init(move || host)))
}

fn smallest_startup_width(displays: &[rune::Display]) -> Option<u32> {
    displays
        .iter()
        .map(|display| (f64::from(display.size.0) / display.scale) as u32)
        .filter(|&width| width > 0)
        .min()
}

fn initial_split_requested(app: &Application) -> bool {
    app.initial_scale_pending
        && app.startup_admission
        && app.columns.is_some()
        && app
            .workspace_model
            .snapshot()
            .and_then(WorkspaceScene::startup_split)
            .is_some()
}

trait RuneWindowBuilder: Sized {
    fn window_options(self, options: WindowOptions) -> Self;
    fn window_backdrop(self, backdrop: WindowBackdrop) -> Self;
}

impl<S: 'static> RuneWindowBuilder for App<S> {
    fn window_options(self, options: WindowOptions) -> Self {
        App::window_options(self, options)
    }
    fn window_backdrop(self, backdrop: WindowBackdrop) -> Self {
        App::window_backdrop(self, backdrop)
    }
}

fn configure_rune_window<B: RuneWindowBuilder>(builder: B, app: &Application) -> B {
    builder
        .window_options(WindowOptions {
            transparent: app.background_opacity < 1.0,
            borderless: !app.decorations,
            min_size: Some((0.0, 0.0)),
            ..WindowOptions::default()
        })
        .window_backdrop(if app.background_blur {
            WindowBackdrop::Blur
        } else {
            WindowBackdrop::None
        })
}

/// The failure a fast exit reports: set once, by `run`.
static EXIT_FAILURE: OnceLock<Failure> = OnceLock::new();

/// Rune's fast exit, once the window's hooks (and its attention wait) have run: exit 1 with the
/// recorded fatal error, else Rune ends the process with 0. An orderly exit would drop the window
/// and GPU device first, and that teardown waits on the compositor: with it stopped, control EOF
/// would no longer exit within `SESSION_CLEANUP_TIMEOUT` (VEN-C14).
fn exit_status() {
    if let Some(message) = EXIT_FAILURE.get().and_then(Failure::get) {
        eprintln!("eon-venus: {message}");
        std::process::exit(1);
    }
}

/// A native window event's variant for the storm detector, without its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Resized,
    Moved,
    Scale,
    Focused,
    Occluded,
    Keyboard,
    Modifiers,
    Ime,
    Pointer,
    Other,
}

const KINDS: [Kind; 10] = {
    use Kind::*;
    [
        Resized, Moved, Scale, Focused, Occluded, Keyboard, Modifiers, Ime, Pointer, Other,
    ]
};

impl Kind {
    fn of(event: &WindowEvent) -> Self {
        match event {
            WindowEvent::Resized(_) => Self::Resized,
            WindowEvent::Moved(_) => Self::Moved,
            WindowEvent::ScaleFactorChanged { .. } => Self::Scale,
            WindowEvent::Focused(_) => Self::Focused,
            WindowEvent::Occluded(_) => Self::Occluded,
            WindowEvent::KeyboardInput { .. } => Self::Keyboard,
            WindowEvent::ModifiersChanged(_) => Self::Modifiers,
            WindowEvent::Ime(_) => Self::Ime,
            WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. } => Self::Pointer,
            _ => Self::Other,
        }
    }
}

/// What a raw event did: Venus changed state, Venus settled it unchanged, or it went on unseen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    Productive,
    NoOp,
    Unknown,
}

/// Per variant, the count of each outcome in one bucket.
type Counts = [[u32; 3]; KINDS.len()];
type Storm = (Kind, [u32; 3], [u32; 3]); // A warning: a variant and its two buckets' counts.

/// Fixed diagnostic bounds (eon-33cww.3 records why): a storm is at least 256 no-ops, at least
/// 95% of the variant's events and none unknown, in each of two consecutive 1 s buckets.
const STORM_NO_OPS: u32 = 256;
const STORM_PERCENT: u64 = 95;
const STORM_QUIET: Duration = Duration::from_secs(60);

/// The event-storm detector: 1 s buckets from the first event, closed by the next event's arrival.
#[derive(Default)]
struct Storms {
    origin: Option<Instant>,
    bucket: u64,
    previous: Counts,
    current: Counts,
    warned: Option<Instant>,
    writer: Option<mpsc::SyncSender<Storm>>,
}

impl Storms {
    fn count(&mut self, kind: Kind, outcome: Effect, now: Instant) {
        let origin = *self.origin.get_or_insert(now);
        let bucket = now.saturating_duration_since(origin).as_secs();
        if bucket > self.bucket {
            self.close(bucket, now);
        }
        let count = &mut self.current[kind as usize][outcome as usize];
        *count = count.saturating_add(1);
    }

    /// Judges the closing bucket with the one before it; a skipped bucket breaks the streak.
    fn close(&mut self, bucket: u64, now: Instant) {
        let (previous, current) = (&self.previous, &self.current);
        if let Some(kind) = KINDS.into_iter().find(|&kind| {
            storm_bucket(previous[kind as usize]) && storm_bucket(current[kind as usize])
        }) && self.warned.is_none_or(|at| now - at >= STORM_QUIET)
        {
            self.warned = Some(now);
            let storm = (kind, previous[kind as usize], current[kind as usize]);
            let writer = self
                .writer
                .get_or_insert_with(|| storm_writer(write_stderr));
            // A busy or gone writer drops the warning: stderr never stalls the native thread.
            let _ = writer.try_send(storm);
        }
        self.previous = std::mem::take(&mut self.current);
        if bucket > self.bucket + 1 {
            self.previous = Counts::default();
        }
        self.bucket = bucket;
    }
}

fn storm_bucket([productive, no_ops, unknown]: [u32; 3]) -> bool {
    let events = u64::from(productive) + u64::from(no_ops);
    unknown == 0 && no_ops >= STORM_NO_OPS && u64::from(no_ops) * 100 >= events * STORM_PERCENT
}

/// One write, which a pipe keeps whole, to the stderr the supervisor relays into its log.
fn write_stderr(line: &[u8]) {
    while let Err(rustix::io::Errno::INTR) = rustix::io::write(io::stderr(), line) {}
}

/// The thread that writes warnings as lines; one more may wait while it writes, later ones drop.
fn storm_writer(mut write: impl FnMut(&[u8]) + Send + 'static) -> mpsc::SyncSender<Storm> {
    let (sender, storms) = mpsc::sync_channel::<Storm>(1);
    let _ = thread::Builder::new()
        .name("venus-storm-warn".into())
        .spawn(move || {
            for (kind, [p1, n1, _], [p2, n2, _]) in storms {
                let (e1, e2) = (u64::from(p1) + u64::from(n1), u64::from(p2) + u64::from(n2));
                let line = format!(
                    "venus: WARN event storm: {kind:?} no-ops {n1}/{e1} then {n2}/{e2} in two \
                     consecutive 1 s windows (at most one warning per 60 s)\n"
                );
                write(line.as_bytes());
            }
        });
    sender
}

#[cfg(test)]
pub(super) mod tests;
