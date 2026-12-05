#![forbid(unsafe_code)]

use crate::{
    Accessibility, AccessibilityTarget, AttentionFilter, BarItem, BarLoad, BenchTrace, CellMetrics,
    CellText, ClipboardEffect, Color, ConnectionState, CpuReadings, CpuTimes, CpuUse, DialogKind,
    DialogScene, DialogText, DiskUse, EonBar, FontSettings, FontSetup, FrameTimings, GpuUse,
    HeaderText, HeadingAction, Hyperlink, ImageKey, ImageResync, InputState, LocalClock,
    LocalNoticeSource, MAX_LINK_BYTES, ModelEffect, ModelError, Outgoing, PaddingColor,
    PaneHeaderAction, PresentOutcome, RamUse, ReleaseStage, Renderer, Scene, SceneRect, SendError,
    SessionModel, ShortcutHintsScene, SidebarView, Transport, TransportEvent, WindowMenuAction,
    WorkspaceEvent, WorkspaceFocus, WorkspaceHeaderControl, WorkspaceHit, WorkspaceModel,
    WorkspaceScene, WorkspaceTransport, active_popup, attention_only_change, bench_trace,
    bench_tracing, focused_terminal, labels_only_change, read_eon_icon, shown_workspace,
    transport::PeerIdentity, validate_copy_uri, validate_open_uri, wrapped_lines,
};
use crate::{Result, launch::LaunchArguments};
use crate::{WindowCommand, external_command};
use accesskit_winit::{Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent};
use eon_workspace_protocol::v51::{
    Action as WorkspaceAction, CloseConsent, CloseEnd, CloseScope, FocusReport, InvokeIntent,
    PopupEntry, PopupTarget, Response as WorkspaceResponse, Sidebar, Snapshot,
    WorkspaceAction as CommonAction,
};
use orbit_protocol::{
    PlacementState,
    session::{
        self, ClientMessage, ClipboardLocation, FailureCode, ScrollOutcome, SelectionAction,
        ServerMessage, SurfaceSize, WheelOutcome,
    },
};
#[cfg(any(test, feature = "candidate-rune"))]
use std::cell::Cell;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque, hash_map::Entry},
    ffi::OsString,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::AsFd,
        unix::{ffi::OsStringExt, net::UnixStream},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, KeyCode, NamedKey, PhysicalKey},
    window::{CursorIcon, UserAttentionType, Window, WindowAttributes, WindowId},
};
#[cfg(target_os = "linux")]
use winit::{
    dpi::{LogicalPosition, Position, Size},
    platform::wayland::WindowAttributesExtWayland,
};

mod geometry;
#[cfg(feature = "candidate-rune")]
pub(crate) mod rune_host;
mod scroll;
mod shortcuts;

use geometry::{
    MIN_COLUMN_CELLS, admits_column, initial_window_size, rect_screen, surface_size,
    terminal_screen,
};

use scroll::{
    PendingViewportRequest, SelectionAutoscroll, TerminalScroll, finish_scroll_failure,
    list_scroll_delta, list_scroll_offset, sidebar_wheel,
};

use shortcuts::{
    HintPopupLatch, NativeShortcutAction, NativeShortcutExt, ShortcutDirection, command_q,
    detach_chord, invoke_popup, native_key_shortcut, native_pointer_shortcut, popup_shortcut,
    position_key_action, quit_retry_chord, shortcut, shortcut_groups, shortcut_hints_for,
    sideways_move_opens_column, workspace_picker_tooltip, workspace_shortcut,
};

#[cfg(test)]
use eon_workspace_protocol::v51::Direction as WorkspaceDirection;
#[cfg(test)]
use shortcuts::{copy_paste_modifiers, native_key_shortcut_for};

const BLINK_INTERVAL: Duration = Duration::from_millis(500);
/// A working badge steps one braille frame at most 10 times a second (VEN-C21, AP-PERF-001).
const SPINNER_INTERVAL: Duration = Duration::from_millis(100);
const MINUTE: Duration = Duration::from_secs(60);
const READING_INTERVAL: Duration = Duration::from_secs(2);
/// Disk use changes slowly, so the disk chip reads every 30 seconds rather than every 2.
const DISK_INTERVAL: Duration = Duration::from_secs(30);
const ANIMATION_FRAME_INTERVAL: Duration = Duration::from_millis(16);
const INITIAL_RETRY_DELAY: Duration = Duration::from_millis(250);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(5);
const MAX_DEFERRED_SELECTION_MESSAGES: usize = 256;

struct BenchInput;
impl BenchInput {
    fn start(event: &WindowEvent) -> Option<Self> {
        if !bench_tracing() {
            return None;
        }
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                let class = if modifier_key(event.physical_key) {
                    "modifier"
                } else {
                    "key"
                };
                bench_trace("input", format_args!("{class} {:?}", event.state));
            }
            WindowEvent::MouseInput { state, .. } => {
                bench_trace("input", format_args!("pointer {state:?}"));
            }
            _ => return None,
        }
        Some(Self)
    }
}
impl Drop for BenchInput {
    fn drop(&mut self) {
        bench_trace("input_end", "");
    }
}
fn trace_resized(hosted: bool, s: PhysicalSize<u32>, g: u64) {
    if !hosted {
        bench_trace("resized", format_args!("{}x{} g={g}", s.width, s.height));
    }
}

fn modifier_key(key: PhysicalKey) -> bool {
    matches!(
        key,
        PhysicalKey::Code(
            KeyCode::ControlLeft
                | KeyCode::ControlRight
                | KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::AltLeft
                | KeyCode::AltRight
                | KeyCode::SuperLeft
                | KeyCode::SuperRight
        )
    )
}

use eon_workspace_protocol::shortcuts::{Platform as NativePlatform, ReleasedShortcuts};
const NATIVE_PLATFORM: NativePlatform = NativePlatform::CURRENT;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeClipboard {
    Standard,
    Primary,
    Both,
}

struct OrbitRetry {
    deadline: Option<Instant>,
    next_delay: Duration,
}

impl Default for OrbitRetry {
    fn default() -> Self {
        Self {
            deadline: None,
            next_delay: INITIAL_RETRY_DELAY,
        }
    }
}

impl OrbitRetry {
    fn schedule(&mut self, now: Instant) {
        if self.deadline.is_none() {
            self.deadline = Some(now + self.next_delay);
            self.next_delay = self.next_delay.saturating_mul(2).min(MAX_RETRY_DELAY);
        }
    }

    fn take_due(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            true
        } else {
            false
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PresentationIdentity {
    generation: u64,
    revision: Option<u64>,
}

#[derive(Debug)]
enum PopupClose {
    Ready,
    /// The Closed sequence (absent for a pending startup pane) and one held catalog entry.
    Waiting(Option<u64>, Option<String>),
}

#[derive(Debug, Default)]
struct PresentationState {
    generation: u64,
    /// Counts invalidations; output revisions keep it, so a link target survives them.
    epoch: u64,
    presented: Option<PresentationIdentity>,
    /// One post-close admission, or a shortcut waiting for the close to settle.
    popup_close: Option<PopupClose>,
    /// Whether the current attachment has published a terminal frame. Survives geometry
    /// invalidation, including a departing attachment's `Exited`. Resets on attachment changes,
    /// surface withdrawal and a covered Rune frame.
    terminal_presented: bool,
}

impl PresentationState {
    fn candidate(&self, revision: Option<u64>) -> PresentationIdentity {
        PresentationIdentity {
            generation: self.generation,
            revision,
        }
    }

    fn content_changed(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("presentation generation exhausted");
    }

    fn invalidate(&mut self) {
        self.content_changed();
        self.epoch = self
            .epoch
            .checked_add(1)
            .expect("presentation epoch exhausted");
        self.unpublish();
    }

    fn withdraw(&mut self) {
        self.popup_close = None;
        self.terminal_presented = false;
        self.invalidate();
    }

    fn publish(&mut self, candidate: PresentationIdentity) {
        if candidate.generation == self.generation {
            self.presented = Some(candidate);
            if candidate.revision.is_some() {
                self.terminal_presented = true;
                self.popup_close
                    .take_if(|close| matches!(close, PopupClose::Ready));
            }
        }
    }

    fn unpublish(&mut self) {
        self.presented = None;
    }

    fn has_presented_geometry(&self) -> bool {
        self.presented.is_some()
    }

    fn presented_revision(&self) -> Option<u64> {
        self.presented.and_then(|identity| identity.revision)
    }

    fn is_current(&self, identity: PresentationIdentity) -> bool {
        identity.revision.is_some()
            && identity.generation == self.generation
            && self.presented == Some(identity)
    }
}

fn link_hint_for(
    platform: NativePlatform,
    uri: &str,
    entries: &[PopupEntry],
    input_locked: bool,
) -> String {
    let open = format!(
        "{}\n{} Open",
        uri.escape_default(),
        shortcut(NativeShortcutAction::OpenLink)
            .trigger
            .display_label_for(platform),
    );
    let copy = shortcut(NativeShortcutAction::Copy);
    if !input_locked && copy.overriding_popup(platform, entries).is_none() {
        format!("{open} · {} Copy", copy.trigger.display_label_for(platform))
    } else {
        open
    }
}

/// What the window says while Eon refuses refreshes after a failed Stop: Quit retries it.
fn stop_incomplete_notice(entries: &[PopupEntry], input_locked: bool) -> String {
    if input_locked {
        return "Quit did not finish. Retry with eon quit.".into();
    }
    match quit_retry_chord(entries) {
        Some(chord) => format!("Quit did not finish; press {chord} to retry."),
        None => "Quit did not finish.".into(),
    }
}

fn link_copy_shortcut(
    key: PhysicalKey,
    modifiers: session::Modifiers,
    entries: &[PopupEntry],
    selected: bool,
    current: bool,
) -> bool {
    native_key_shortcut(key, modifiers, entries)
        .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::Copy)
        && !selected
        && current
}

/// A link target: its URI over the same cells within one presentation epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkFocus {
    epoch: u64,
    row: u16,
    column: u16,
    columns: u16,
    uri: String,
}

impl LinkFocus {
    fn find<'a>(&self, scene: &'a Scene, epoch: u64, local_hosts: bool) -> Option<Hyperlink<'a>> {
        scene
            .hyperlink_at(self.row, self.column, local_hosts)
            .filter(|link| {
                epoch == self.epoch
                    && (link.row, link.column, link.columns)
                        == (self.row, self.column, self.columns)
                    && link.uri == self.uri
            })
    }
}

/// A captured link press; once its target leaves the scene it only consumes the release.
#[derive(Clone)]
enum LinkPress {
    Live(LinkFocus),
    Retired,
}

#[derive(Default)]
struct LinkInteraction {
    focus: Option<LinkFocus>,
    /// The target highlighted in the last presented frame.
    shown: Option<LinkFocus>,
    unshifted: bool,
    pointer_inside: bool,
    pressed: Option<LinkPress>,
    notice: Option<LinkNotice>,
}

struct DrawView {
    workspace: Option<Rc<WorkspaceScene>>,
    dialog: Option<Rc<DialogScene>>,
    candidate: PresentationIdentity,
    shown: Option<LinkFocus>,
    hover_changed: bool,
    scene_ns: u64,
}

/// How long a link success notice shows without input (VEN-C5).
const LINK_SUCCESS_NOTICE: Duration = Duration::from_secs(2);

struct LinkNotice {
    text: String,
    /// When a success notice clears itself; other notices wait for input.
    expires: Option<Instant>,
    /// The shown workspace notice's serial when it appeared; a workspace notice given a later
    /// serial outranks it.
    workspace_serial: u64,
}

impl LinkNotice {
    /// Whether it is newer than the shown workspace notice, which `workspace_serial` numbers.
    /// A covered notice shown again after the slow notice keeps its older serial.
    fn outranks(&self, workspace_serial: u64) -> bool {
        self.workspace_serial >= workspace_serial
    }
}

impl LinkInteraction {
    fn show_notice(&mut self, text: &str, success: bool, now: Instant, workspace_serial: u64) {
        self.notice = Some(LinkNotice {
            text: text.into(),
            expires: success.then(|| now + LINK_SUCCESS_NOTICE),
            workspace_serial,
        });
    }

    fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|notice| notice.text.as_str())
    }

    fn notice_deadline(&self) -> Option<Instant> {
        self.notice.as_ref()?.expires
    }

    /// Clears a success notice at its deadline, returning whether it cleared.
    fn expire_notice(&mut self, now: Instant) -> bool {
        self.notice_deadline()
            .is_some_and(|deadline| now >= deadline)
            && self.notice.take().is_some()
    }
}

struct LinkOpener {
    child: Child,
    deadline: Instant,
}

fn link_command(platform: NativePlatform, uri: &str) -> Command {
    let mut command = match platform {
        NativePlatform::Linux => {
            let mut command = external_command("gio");
            command.args(["open", "--", uri]);
            command
        }
        NativePlatform::Macos => {
            let mut command = external_command("/usr/bin/open");
            command.args(["-u", uri]);
            command
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn link_spawn_error(platform: NativePlatform) -> &'static str {
    match platform {
        NativePlatform::Linux => "Cannot open link: install GIO (gio) on the desktop host PATH.",
        NativePlatform::Macos => "Cannot open link: /usr/bin/open is unavailable.",
    }
}

fn run_new_window(executable: &WindowCommand) -> std::result::Result<(), String> {
    run_window_command(executable, &["window", "new"], "open a new Eon window").map(|_| ())
}

fn run_window_command(
    executable: &WindowCommand,
    args: &[&str],
    action: &str,
) -> std::result::Result<Vec<u8>, String> {
    let output = executable
        .command()?
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Cannot {action}: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        Err(format!(
            "Cannot {action}: {}",
            if detail.is_empty() {
                output.status.to_string()
            } else {
                detail.chars().take(500).collect()
            }
        ))
    }
}

impl LinkOpener {
    fn start(uri: &str) -> std::result::Result<Self, &'static str> {
        validate_open_uri(uri)?;
        let child = link_command(NATIVE_PLATFORM, uri)
            .spawn()
            .map_err(|_| link_spawn_error(NATIVE_PLATFORM))?;
        Ok(Self {
            child,
            deadline: Instant::now() + Duration::from_secs(10),
        })
    }

    fn poll(&mut self, now: Instant) -> Option<std::result::Result<&'static str, &'static str>> {
        match self.child.try_wait() {
            Ok(Some(status)) if status.success() => Some(Ok("Link handed to the desktop handler.")),
            Ok(Some(_)) => Some(Err(
                "Could not open link. Check the desktop's HTTP/HTTPS handler.",
            )),
            Err(_) => Some(Err("Could not observe the native link dispatcher.")),
            Ok(None) if now >= self.deadline => Some(Err(
                "Link dispatcher timed out. The handler may already have opened.",
            )),
            Ok(None) => None,
        }
    }
}

impl Drop for LinkOpener {
    fn drop(&mut self) {
        // Native dispatchers hand off to a separate handler; retire only our child.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
enum SelectionGate {
    #[default]
    Ready,
    AwaitingFinish,
    AwaitingPresentation(u64),
}

impl SelectionGate {
    fn finish_sent(&mut self) {
        *self = Self::AwaitingFinish;
    }

    fn finish_received(&mut self, frame_revision: u64) {
        if matches!(self, Self::AwaitingFinish) {
            *self = Self::AwaitingPresentation(frame_revision);
        }
    }

    fn admits(&mut self, presented_revision: u64) -> bool {
        if matches!(self, Self::AwaitingPresentation(required) if presented_revision >= *required) {
            *self = Self::Ready;
        }
        matches!(self, Self::Ready)
    }
}

#[derive(Debug)]
enum UserEvent {
    AccessKit(AccessKitEvent),
    #[cfg(any(target_os = "linux", feature = "candidate-rune", test))]
    PasteRead(PasteResult),
    #[cfg(feature = "candidate-rune")]
    RuneClipboardWritten(u64, NativeClipboard, bool),
    Exit,
    Present,
    Transport,
    Workspace,
    WindowCommandFailed(String),
    /// A disk reading taken off the event-loop thread, not yet rated.
    Disk(Option<DiskUse>),
    Gpu(io::Result<Option<GpuUse>>),
}

impl From<AccessKitEvent> for UserEvent {
    fn from(value: AccessKitEvent) -> Self {
        Self::AccessKit(value)
    }
}

/// Operations chosen by Venus policy; native hosts execute them without interpreting consent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeRequest {
    Resume,
    Present,
    Redraw,
    Exit,
}

/// Fixed pending work, drained at every native callback and synchronously at workspace catch-up.
#[derive(Default)]
struct NativeRequests {
    resume: bool,
    present: bool,
    redraw: bool,
    exit: bool,
}

impl NativeRequests {
    /// Marks `request` pending, for a host that applies requests only after its callback.
    #[cfg(feature = "candidate-rune")]
    fn request(&mut self, request: NativeRequest) {
        *match request {
            NativeRequest::Resume => &mut self.resume,
            NativeRequest::Present => &mut self.present,
            NativeRequest::Redraw => &mut self.redraw,
            NativeRequest::Exit => &mut self.exit,
        } = true;
    }

    fn take(&mut self) -> Option<NativeRequest> {
        for (pending, request) in [
            (&mut self.resume, NativeRequest::Resume),
            (&mut self.present, NativeRequest::Present),
            (&mut self.redraw, NativeRequest::Redraw),
            (&mut self.exit, NativeRequest::Exit),
        ] {
            if std::mem::take(pending) {
                return Some(request);
            }
        }
        None
    }
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Where worker threads (transports, presentation control, readings, window commands) send
/// events for the native event loop: winit's proxy, or the Rune candidate host's sender.
#[derive(Clone)]
enum EventSink {
    Winit(EventLoopProxy<UserEvent>),
    #[cfg(any(test, feature = "candidate-rune"))]
    Host(Arc<dyn Fn(UserEvent) -> bool + Send + Sync>),
}

impl EventSink {
    /// False once the event loop is gone.
    fn send(&self, event: UserEvent) -> bool {
        match self {
            Self::Winit(proxy) => proxy.send_event(event).is_ok(),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Host(send) => send(event),
        }
    }

    fn winit_proxy(&self) -> Option<&EventLoopProxy<UserEvent>> {
        match self {
            Self::Winit(proxy) => Some(proxy),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Host(_) => None,
        }
    }
}

struct WindowState {
    renderer: Renderer,
    scale_factor: f64,
    native: NativeWindow,
    effects: NativeEffects,
}

impl WindowState {
    fn grid_screen(&self, workspace: Option<&WorkspaceScene>) -> Option<PhysicalSize<u32>> {
        #[cfg(feature = "candidate-rune")]
        if let NativeWindow::Rune(window) = &self.native {
            return window
                .layout
                .borrow()
                .selected()
                .map(|slot| rect_screen(slot.viewport));
        }
        Some(terminal_screen(workspace, self.renderer.size()))
    }

    fn set_title(&mut self, title: &str) {
        if self.effects.title(title) {
            self.native.set_title(title);
        }
    }

    fn set_cursor(&mut self, icon: CursorIcon) {
        if self.effects.cursor(icon) {
            self.native.set_cursor(icon);
        }
    }

    fn sync_ime(&mut self, allowed: bool, area: Option<PhysicalCaretArea>) {
        if let Some(area) = self.effects.ime(allowed, area) {
            self.native.sync_ime(allowed, area);
        }
    }

    fn ime_enabled(&mut self) {
        if self.native.ime_enabled() {
            self.effects.ime_enabled();
        }
    }
}

/// The window settings Venus last sent to its native host, which get each only when it changes,
/// so an event a setting causes cannot send it again (VEN-C2; `docs/INTERACTION.md`).
#[derive(Default)]
struct NativeEffects {
    title: Option<String>,
    cursor: Option<CursorIcon>,
    ime: Option<(bool, Option<PhysicalCaretArea>)>,
    #[cfg(test)]
    ime_sends: usize,
}

impl NativeEffects {
    fn title(&mut self, title: &str) -> bool {
        let changed = self.title.as_deref() != Some(title);
        if changed {
            self.title = Some(title.to_owned());
        }
        changed
    }

    fn cursor(&mut self, icon: CursorIcon) -> bool {
        self.cursor.replace(icon) != Some(icon)
    }

    /// The caret area to send with `allowed` when the setting changed; none while not allowed.
    fn ime(
        &mut self,
        allowed: bool,
        area: Option<PhysicalCaretArea>,
    ) -> Option<Option<PhysicalCaretArea>> {
        let ime = (allowed, area.filter(|_| allowed));
        let changed = self.ime.replace(ime) != Some(ime);
        #[cfg(test)]
        {
            self.ime_sends += usize::from(changed);
        }
        changed.then_some(ime.1)
    }

    /// A host IME epoch can follow a setting sent while IME was not allowed: send it again then.
    fn ime_enabled(&mut self) {
        if !matches!(self.ime, Some((true, _))) {
            self.ime = None;
        }
    }
}

type PhysicalCaretArea = (PhysicalPosition<f64>, PhysicalSize<f64>);

#[cfg(target_os = "linux")]
type LogicalCaretArea = (LogicalPosition<u32>, LogicalSize<u32>);

#[cfg(target_os = "linux")]
struct WaylandIme {
    scale_factor: f64,
    ready: bool,
    eligible: Option<LogicalCaretArea>,
    issued: Option<LogicalCaretArea>,
}

#[cfg(target_os = "linux")]
impl WaylandIme {
    fn new(scale_factor: f64) -> Self {
        Self {
            scale_factor,
            ready: false,
            eligible: None,
            issued: None,
        }
    }

    fn update(&mut self, allowed: bool, area: Option<PhysicalCaretArea>) {
        self.ready &= allowed;
        self.eligible = area.filter(|_| allowed).map(|(position, size)| {
            (
                Position::from(position).to_logical(self.scale_factor),
                Size::from(size).to_logical(self.scale_factor),
            )
        });
        if self.eligible.is_none() {
            self.issued = None;
        }
    }

    fn enabled(&mut self) -> bool {
        // The enter may have added a peer that has never received our rectangle.
        self.ready = true;
        self.issued = None;
        self.eligible.is_some()
    }

    fn presented(&mut self) -> Option<LogicalCaretArea> {
        let area = self.eligible?;
        if !self.ready || self.issued == Some(area) {
            return None;
        }
        self.issued = Some(area);
        Some(area)
    }
}

#[cfg(feature = "candidate-rune")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RuneRecovery {
    #[default]
    Ready,
    WaitingForDraw,
    WaitingForTerminal,
}

#[cfg(feature = "candidate-rune")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogKindTag {
    Shortcuts,
    AttentionInbox,
    WindowMenu,
    QuitOtherWindow,
    CloseLastTab,
    CloseLastPane,
    QuitWindow,
    CloseStack,
}

#[cfg(feature = "candidate-rune")]
impl DialogKindTag {
    fn of(kind: &DialogKind) -> Self {
        match kind {
            DialogKind::Shortcuts { .. } => Self::Shortcuts,
            DialogKind::AttentionInbox => Self::AttentionInbox,
            DialogKind::WindowMenu => Self::WindowMenu,
            DialogKind::QuitOtherWindow { .. } => Self::QuitOtherWindow,
            DialogKind::CloseLastTab { .. } => Self::CloseLastTab,
            DialogKind::CloseLastPane { .. } => Self::CloseLastPane,
            DialogKind::QuitWindow { .. } => Self::QuitWindow,
            DialogKind::CloseStack { .. } => Self::CloseStack,
        }
    }
}

#[cfg(feature = "candidate-rune")]
#[derive(Clone, Copy, Debug)]
struct DialogReceipt {
    generation: u64,
    bounds: SceneRect,
    kind: DialogKindTag,
}

/// The workspace hit of an attested heading control, by the scene's own ids.
#[cfg(feature = "candidate-rune")]
fn heading_hit<'a>(
    workspace: &'a WorkspaceScene,
    target: &rune_host::headings::HeadingTarget,
) -> Option<WorkspaceHit<'a>> {
    use rune_host::headings::HeadingTarget;
    let pane = |id: &str| {
        workspace
            .column_panes()
            .flat_map(|(panes, _)| panes)
            .find(|pane| pane.id == id)
            .map(|pane| pane.id.as_str())
    };
    match target {
        HeadingTarget::Pane(id) => pane(id).map(WorkspaceHit::Pane),
        HeadingTarget::PaneAction(id, action) => {
            pane(id).map(|id| WorkspaceHit::PaneAction(id, *action))
        }
        HeadingTarget::Heading(action) => workspace
            .heading_action(*action)
            .map(|_| WorkspaceHit::HeadingAction(*action)),
        HeadingTarget::ReturnToLive | HeadingTarget::Title(_) => None,
    }
}

/// Venus's side of the Rune window. Rune takes title and redraw from a callback's `Tx`, and
/// window drag and cursor from `on_window_event`'s window, so Application's requests wait here.
#[cfg(any(test, feature = "candidate-rune"))]
#[derive(Default)]
struct RuneWindow {
    output: Cell<bool>,
    #[cfg(feature = "candidate-rune")]
    recovery: Cell<RuneRecovery>,
    #[cfg(feature = "candidate-rune")]
    withdrawn: Cell<bool>,
    #[cfg(feature = "candidate-rune")]
    covered: Cell<bool>,
    #[cfg(feature = "candidate-rune")]
    layout: RefCell<Rc<rune_host::layout::Layout>>,
    #[cfg(feature = "candidate-rune")]
    drawn: Cell<u8>,
    redraw: Cell<bool>,
    drag: Cell<bool>,
    title: RefCell<Option<String>>,
    cursor: Cell<Option<CursorIcon>>,
    applied_cursor: Cell<Option<CursorIcon>>,
    ime_area: Cell<Option<PhysicalCaretArea>>,
    #[cfg(feature = "candidate-rune")]
    clipboard_writes: Cell<usize>,
    #[cfg(feature = "candidate-rune")]
    dialog_font: RefCell<Option<crate::rune_candidate::dialog::Font>>,
    #[cfg(feature = "candidate-rune")]
    dialog_paint: RefCell<Option<crate::rune_candidate::dialog::Paint>>,
    #[cfg(feature = "candidate-rune")]
    dialog_generation: Cell<u64>,
    #[cfg(feature = "candidate-rune")]
    dialog_receipt: Cell<Option<DialogReceipt>>,
    /// The heading controls Rune draws, bound apart from `layout` (eon-yp6vg.12), and the
    /// count of their bindings, which a receipt names.
    #[cfg(feature = "candidate-rune")]
    headings: RefCell<rune_host::headings::Bound>,
    #[cfg(feature = "candidate-rune")]
    heading_binding: Cell<u64>,
    #[cfg(test)]
    accessibility: Option<Accessibility>,
}

#[cfg(any(test, feature = "candidate-rune"))]
impl RuneWindow {
    #[cfg(feature = "candidate-rune")]
    fn bind(&self, layout: rune_host::layout::Layout) -> bool {
        let mut current = self.layout.borrow_mut();
        if **current == layout {
            return false;
        }
        *current = Rc::new(layout);
        self.forget_draw();
        true
    }

    #[cfg(feature = "candidate-rune")]
    fn forget_draw(&self) {
        self.drawn.set(0);
        self.dialog_receipt.set(None);
    }

    /// Binds a new capture: a rebind clears only its own receipt bit.
    #[cfg(feature = "candidate-rune")]
    fn bind_headings(
        &self,
        frame: &Arc<rune_host::headings::HeadingFrame>,
    ) -> rune_host::headings::Binding {
        use rune_host::headings::Binding;
        let mut bound = self.headings.borrow_mut();
        if *bound.frame == **frame {
            return Binding::Same;
        }
        if let Some(narrowed) = bound.narrow(frame) {
            *bound = narrowed;
            return Binding::Narrowed;
        }
        *bound = bound.rebind(frame);
        self.drawn
            .set(self.drawn.get() & !(1 << rune_host::headings::HEADINGS));
        self.heading_binding.set(self.heading_binding.get() + 1);
        Binding::Rebound
    }

    /// The attested heading frame.
    #[cfg(feature = "candidate-rune")]
    fn attested_headings(&self) -> Option<Arc<rune_host::headings::HeadingFrame>> {
        (self.drawn.get() & (1 << rune_host::headings::HEADINGS) != 0)
            .then(|| Arc::clone(&self.headings.borrow().frame))
    }

    #[cfg(feature = "candidate-rune")]
    fn slot_contains(&self, slot: &rune_host::layout::Slot, x: f32, y: f32) -> bool {
        self.drawn.get() & (1 << slot.mark) != 0
            && slot.clip.is_some_and(|clip| clip.contains(x, y))
    }

    fn sync_ime(&self, allowed: bool, area: Option<PhysicalCaretArea>) {
        self.ime_area.set(allowed.then(|| {
            area.unwrap_or((PhysicalPosition::new(0.0, 0.0), PhysicalSize::new(1.0, 1.0)))
        }));
    }

    fn request_redraw(&self) {
        self.redraw.set(true);
    }

    fn request_drag(&self) {
        self.drag.set(true);
    }

    #[cfg(feature = "candidate-rune")]
    fn take_drag(&self) -> bool {
        self.drag.replace(false)
    }

    /// Venus's native-effects boundary sends only a changed title.
    fn set_title(&self, title: &str) {
        *self.title.borrow_mut() = Some(title.to_owned());
    }

    /// The title to give the window now, if it changed.
    #[cfg(feature = "candidate-rune")]
    fn take_title(&self) -> Option<String> {
        self.title.take()
    }

    /// The pointer icon to give the window now, if it differs from the last native send.
    fn take_cursor(&self) -> Option<CursorIcon> {
        let icon = self.cursor.take()?;
        (self.applied_cursor.replace(Some(icon)) != Some(icon)).then_some(icon)
    }
}

/// The native window under Venus's policy: winit's window and its AccessKit adapter, or the
/// Rune candidate host's window (eon-yp6vg.7.9), which Rune owns.
enum NativeWindow {
    Winit {
        window: Arc<Window>,
        adapter: accesskit_winit::Adapter,
        accessibility: Accessibility,
        #[cfg(target_os = "linux")]
        ime: WaylandIme,
    },
    #[cfg(any(test, feature = "candidate-rune"))]
    Rune(Box<RuneWindow>),
}

impl NativeWindow {
    fn awaiting_rune_replacement(&self) -> bool {
        #[cfg(feature = "candidate-rune")]
        if let Self::Rune(window) = self {
            return window.recovery.get() == RuneRecovery::WaitingForDraw;
        }
        false
    }

    fn id(&self) -> Option<WindowId> {
        match self {
            Self::Winit { window, .. } => Some(window.id()),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => None,
        }
    }

    /// Whether `event` came from this window. Rune delivers only its own window's events.
    fn is(&self, id: WindowId) -> bool {
        match self {
            Self::Winit { window, .. } => window.id() == id,
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => true,
        }
    }

    /// The initial output admission fact: winit's current monitor, Rune's reported output.
    fn has_output(&self) -> bool {
        match self {
            Self::Winit { window, .. } => window.current_monitor().is_some(),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => window.output.get(),
        }
    }

    fn request_redraw(&self) {
        match self {
            Self::Winit { window, .. } => window.request_redraw(),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => window.request_redraw(),
        }
    }

    fn set_title(&self, title: &str) {
        match self {
            Self::Winit { window, .. } => window.set_title(title),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => window.set_title(title),
        }
    }

    fn is_rune(&self) -> bool {
        !matches!(self, Self::Winit { .. })
    }

    fn chrome_drawn(&self) -> bool {
        #[cfg(feature = "candidate-rune")]
        if let Self::Rune(window) = self {
            return window.drawn.get() & (1 << rune_host::layout::OVERLAY) != 0;
        }
        !self.is_rune()
    }

    fn workspace_hit<'a>(
        &self,
        workspace: &'a WorkspaceScene,
        x: f32,
        y: f32,
    ) -> Option<WorkspaceHit<'a>> {
        #[cfg(feature = "candidate-rune")]
        if let Self::Rune(window) = self {
            // Heading controls hit only where an attested frame drew them.
            if let Some(frame) = window.attested_headings()
                && let Some(target) = frame.hit(x, y)
            {
                return heading_hit(workspace, target);
            }
            if let Some(chrome) = workspace.chrome_hit(x, y) {
                let ported = matches!(
                    chrome,
                    WorkspaceHit::Pane(_)
                        | WorkspaceHit::PaneAction(..)
                        | WorkspaceHit::HeadingAction(_)
                );
                return (!ported && self.chrome_drawn()).then_some(chrome);
            }
            let layout = window.layout.borrow();
            let slot = layout
                .slots
                .iter()
                .find(|slot| window.slot_contains(slot, x, y))?;
            return match slot.column {
                None => Some(WorkspaceHit::Terminal),
                Some(index) => workspace
                    .other_columns
                    .iter()
                    .find(|column| column.index == index)
                    .and_then(|column| column.panes.iter().find(|pane| pane.selected))
                    .map(|pane| WorkspaceHit::ColumnTerminal(&pane.id)),
            };
        }
        workspace.hit_test(x, y)
    }

    fn terminal_pointer(
        &self,
        at: PhysicalPosition<f64>,
        screen: Option<PhysicalSize<u32>>,
    ) -> bool {
        #[cfg(feature = "candidate-rune")]
        if let Self::Rune(window) = self {
            return window
                .layout
                .borrow()
                .selected()
                .is_some_and(|slot| window.slot_contains(slot, at.x as f32, at.y as f32));
        }
        !self.is_rune() || screen.is_some_and(|screen| within_screen(at, screen))
    }

    fn sync_ime(&mut self, allowed: bool, area: Option<PhysicalCaretArea>) {
        match self {
            #[cfg(target_os = "linux")]
            Self::Winit { window, ime, .. } => {
                ime.update(allowed, area);
                window.set_ime_allowed(allowed);
            }
            #[cfg(not(target_os = "linux"))]
            Self::Winit { window, .. } => {
                if let Some((position, size)) = area {
                    window.set_ime_cursor_area(position, size);
                }
                window.set_ime_allowed(allowed);
            }
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => window.sync_ime(allowed, area),
        }
    }

    /// Whether the enable starts a new host IME epoch, as a Wayland enable does.
    fn ime_enabled(&mut self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Winit { window, ime, .. } => {
                if ime.enabled() {
                    window.request_redraw();
                }
                true
            }
            #[cfg(not(target_os = "linux"))]
            Self::Winit { .. } => false,
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => false,
        }
    }

    fn ime_presented(&mut self) {
        #[cfg(target_os = "linux")]
        match self {
            Self::Winit { window, ime, .. } => {
                if let Some((position, size)) = ime.presented() {
                    window.set_ime_cursor_area(position, size);
                }
            }
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => {}
        }
    }

    #[cfg(target_os = "linux")]
    fn ime_resized(&mut self, scale_factor: f64) {
        match self {
            Self::Winit { ime, .. } => ime.scale_factor = scale_factor,
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => {}
        }
    }

    fn set_cursor(&self, icon: CursorIcon) {
        match self {
            Self::Winit { window, .. } => window.set_cursor(icon),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => window.cursor.set(Some(icon)),
        }
    }

    fn drag_window(&self) -> std::result::Result<(), winit::error::ExternalError> {
        match self {
            Self::Winit { window, .. } => window.drag_window(),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(window) => {
                window.request_drag();
                Ok(())
            }
        }
    }

    fn accessibility(&mut self) -> Option<(&Accessibility, Option<&mut accesskit_winit::Adapter>)> {
        match self {
            Self::Winit {
                accessibility,
                adapter,
                ..
            } => Some((accessibility, Some(adapter))),
            #[cfg(test)]
            Self::Rune(window) => window.accessibility.as_ref().map(|a| (a, None)),
            #[cfg(all(not(test), feature = "candidate-rune"))]
            Self::Rune(_) => None,
        }
    }

    fn process_event(&mut self, event: &WindowEvent) {
        match self {
            Self::Winit {
                window, adapter, ..
            } => adapter.process_event(window, event),
            #[cfg(any(test, feature = "candidate-rune"))]
            Self::Rune(_) => {}
        }
    }
}

#[derive(Clone)]
enum HeaderPress {
    Control(WorkspaceHeaderControl),
    Pane(String, PaneHeaderAction),
    /// A heading's button, with what it would send when pressed: a release sends only that.
    Heading(HeadingAction, WorkspaceAction),
    Drag,
}

#[derive(Debug, Default)]
struct ShortcutViewerState {
    open: bool,
    scroll: f32,
    /// The pointer button whose press closed the viewer, held until its release.
    dismissal: Option<MouseButton>,
}

#[derive(Debug, Default)]
struct WindowMenuState {
    open: bool,
    highlighted: Option<WindowMenuAction>,
    scroll: f32,
    dismissal: Option<MouseButton>,
    pressed: Option<WindowMenuAction>,
}

impl WindowMenuState {
    fn hover(&mut self, action: WindowMenuAction) {
        self.highlighted = Some(action);
    }
    fn button(
        &mut self,
        button: MouseButton,
        state: ElementState,
        target: Option<WindowMenuAction>,
    ) -> Option<WindowMenuAction> {
        if button != MouseButton::Left {
            return None;
        }
        if state == ElementState::Pressed {
            self.pressed = target;
            None
        } else {
            self.pressed
                .take()
                .filter(|pressed| Some(pressed) == target.as_ref())
        }
    }
}

#[derive(Debug, Default)]
struct AttentionInboxState {
    open: bool,
    filter: AttentionFilter,
    highlighted: Option<(String, String)>,
    scroll: f32,
    reveal: bool,
}

impl AttentionInboxState {
    fn entries<'a>(
        &self,
        snapshot: &'a eon_workspace_protocol::v51::Snapshot,
    ) -> impl Iterator<Item = &'a eon_workspace_protocol::v51::QueueEntry> {
        let filter = self.filter;
        snapshot
            .attention_queue
            .iter()
            .filter(move |entry| filter.matches(entry.attention.state))
    }

    fn index(&self, snapshot: &eon_workspace_protocol::v51::Snapshot) -> Option<usize> {
        let (tab, target) = self.highlighted.as_ref()?;
        self.entries(snapshot)
            .position(|entry| entry.tab == *tab && entry.target == *target)
    }

    fn select(&mut self, snapshot: &eon_workspace_protocol::v51::Snapshot, index: usize) {
        let entries: Vec<_> = self.entries(snapshot).collect();
        self.highlighted = entries
            .get(index.min(entries.len().saturating_sub(1)))
            .map(|entry| (entry.tab.clone(), entry.target.clone()));
    }

    fn set_filter(
        &mut self,
        snapshot: &eon_workspace_protocol::v51::Snapshot,
        filter: AttentionFilter,
    ) {
        self.filter = filter;
        self.scroll = 0.0;
        self.reveal = false;
        self.select(snapshot, 0);
    }

    fn move_highlight(
        &mut self,
        snapshot: &eon_workspace_protocol::v51::Snapshot,
        backwards: bool,
    ) {
        let index = self.index(snapshot).unwrap_or(0);
        self.select(
            snapshot,
            if backwards {
                index.saturating_sub(1)
            } else {
                index + 1
            },
        );
    }

    fn reconcile(
        &mut self,
        snapshot: &eon_workspace_protocol::v51::Snapshot,
        previous_index: usize,
    ) {
        if self.index(snapshot).is_none() {
            self.select(snapshot, previous_index);
        }
    }

    fn activation(&self, presentation: &PresentationState) -> Option<WorkspaceAction> {
        if !self.open || !presentation.has_presented_geometry() {
            return None;
        }
        let (tab, target) = self.highlighted.clone()?;
        Some(WorkspaceAction::FocusAttention { tab, target })
    }

    fn target(&self) -> Option<(&str, &str)> {
        self.highlighted
            .as_ref()
            .map(|(tab, target)| (tab.as_str(), target.as_str()))
    }
}

/// A jump awaiting its result before terminal focus settles (VEN-C30, VEN-C32).
struct AttentionJump {
    tab: String,
    target: String,
    /// The transport's ticket for the jump's `FocusAttention`.
    ticket: u64,
    inbox: bool,
}

/// FocusId must be accepted before a header action can use the new selection.
struct PendingPaneAction {
    workspace: String,
    tab: String,
    pane: String,
    ticket: u64,
    accepted: bool,
    action: PaneHeaderAction,
    activate: bool,
}

impl PendingPaneAction {
    /// None waits for this request's answer; false retires a failed or displaced target.
    fn update(
        &mut self,
        snapshot: Option<&eon_workspace_protocol::v51::Snapshot>,
        answer: Option<(u64, bool)>,
    ) -> Option<bool> {
        if let Some((_, accepted)) = answer.filter(|(ticket, _)| *ticket == self.ticket) {
            if !accepted {
                return Some(false);
            }
            self.accepted = true;
        }
        let Some(snapshot) = snapshot else {
            return Some(false);
        };
        if snapshot.workspace != self.workspace
            || snapshot.active_tab != self.tab
            || active_popup(snapshot).is_some()
            || !snapshot
                .tabs
                .iter()
                .any(|tab| tab.id == self.tab && tab.panes().any(|pane| pane.id == self.pane))
        {
            return Some(false);
        }
        self.accepted
            .then(|| focused_terminal(snapshot) == Some(self.pane.as_str()))
    }
}

/// A Sessions key's opening request, then its exact reply until the next key.
struct PendingPicker {
    workspace: String,
    tab: String,
    ticket: Option<u64>,
    // The selected instance that Toggle addressed while waiting, then the reply's selection.
    instance: Option<String>,
    confirm: bool,
}

impl PendingPicker {
    fn in_scope(&self, snapshot: &Snapshot) -> bool {
        !snapshot.input_locked
            && snapshot.workspace == self.workspace
            && snapshot.active_workspace == self.workspace
            && snapshot.active_tab == self.tab
            && (self.ticket.is_some()
                || active_popup(snapshot)
                    .is_some_and(|popup| self.instance.as_ref() == Some(&popup.id)))
    }
}

/// A Stack close between its request and Runtime's answer (VEN-C8).
#[derive(Debug, PartialEq)]
struct PendingClose {
    pane: String,
    ticket: u64,
    /// The request carried a consent, so a `Confirm` answer means the Stack changed.
    consented: bool,
    /// The `Confirm` just delivered for `pane`, until the next event.
    answer: Option<CloseScope>,
}

impl PendingClose {
    /// Takes each workspace event before the model applies it. Returns the answer to ask
    /// about, and whether it replaces a consented one: the `Confirm` delivered immediately
    /// before this request's ticket, which is how the transport orders an answer.
    fn on_workspace(slot: &mut Option<Self>, event: &WorkspaceEvent) -> Option<(CloseScope, bool)> {
        let pending = slot.as_mut()?;
        match event {
            WorkspaceEvent::Response(eon_workspace_protocol::v51::Response::Confirm(scope)) => {
                pending.answer = (scope.pane == pending.pane).then(|| scope.clone());
            }
            WorkspaceEvent::Answered { ticket, .. } if *ticket == pending.ticket => {
                let pending = slot.take()?;
                return pending.answer.map(|scope| (scope, pending.consented));
            }
            WorkspaceEvent::AnswersLostThrough(n) if pending.ticket <= *n => *slot = None,
            // A `Confirm` followed by anything else answered another request.
            WorkspaceEvent::Answered { .. }
            | WorkspaceEvent::AnswersLostThrough(_)
            | WorkspaceEvent::Response(_) => pending.answer = None,
            WorkspaceEvent::Unavailable { .. } | WorkspaceEvent::NoWorker { .. } => *slot = None,
            WorkspaceEvent::Slow
            | WorkspaceEvent::Degraded { .. }
            | WorkspaceEvent::PopupClosed(..)
            | WorkspaceEvent::PopupCloseInspected(_) => {}
        }
        None
    }

    /// Forgets the request on local input, and when the window gains or loses focus: its
    /// answer then opens nothing.
    fn on_window(slot: &mut Option<Self>, event: &WindowEvent) {
        if local_input(event) || matches!(event, WindowEvent::Focused(_)) {
            *slot = None;
        }
    }
}

/// An IME commit, a pointer press or a wheel step: local input that a pending pane action
/// does not outlive.
fn local_input(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Ime(Ime::Commit(_))
            | WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
            | WindowEvent::MouseWheel { .. }
    )
}

/// When a prompt's list was first on screen: the time its frame was presented, and the
/// event-loop turn that presented it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    at: Instant,
    turn: u64,
}

/// How long a Stack close prompt's list is on screen before Enter counts (VEN-C8). Fixed: it
/// decides whether a key press can be consent to stopping terminals.
const CONFIRM_DELAY: Duration = Duration::from_millis(400);

/// Whether Enter may count: the list was presented, `CONFIRM_DELAY` ago or longer, and one
/// event-loop turn that began after that presentation has finished. `turns` counts finished
/// turns, so the presenting turn's end is `shown.turn + 1`.
fn enter_approves(now: Instant, shown: Option<Shown>, turns: u64) -> bool {
    shown.is_some_and(|shown| {
        now.checked_duration_since(shown.at)
            .is_some_and(|waited| waited >= CONFIRM_DELAY)
            && turns.wrapping_sub(shown.turn) >= 2
    })
}

/// The consent that repeats `scope` exactly: its generation, the run IDs of its terminals and
/// then its untracked runs, and its end (EON-C8).
fn consent_of(scope: &CloseScope) -> CloseConsent {
    CloseConsent {
        generation: scope.generation.clone(),
        runs: scope
            .terminals
            .iter()
            .map(|terminal| terminal.run.clone())
            .chain(scope.untracked.iter().map(|run| run.run.clone()))
            .collect(),
        end: scope.end,
    }
}

/// A consent names stable runs; only the initial request needs presented target geometry.
fn stack_close_admitted(presentation: &PresentationState, consent: Option<&CloseConsent>) -> bool {
    consent.is_some() || presentation.has_presented_geometry()
}

/// A pending workspace close or Quit prompt.
#[derive(Debug)]
struct ClosePrompt {
    target: PromptTarget,
    scroll: f32,
    shown: Option<Shown>, // First frame presenting this prompt.
    #[cfg(feature = "candidate-rune")]
    redraw_required: bool,
}

#[derive(Debug)]
enum PromptTarget {
    CloseTab {
        tab: String,
        action: WorkspaceAction,
    },
    /// Quit this window: Stop for the generation the current snapshot names (EON-C8).
    QuitWindow,
    QuitOtherWindow(WindowMenuAction),
    /// A Stack close Runtime answered: Enter consents to exactly `scope` (EON-C8). `changed`
    /// says the answer replaces one Enter already consented to.
    CloseColumn {
        scope: CloseScope,
        changed: bool,
    },
}

impl ClosePrompt {
    fn new(target: PromptTarget) -> Self {
        Self {
            target,
            scroll: 0.0,
            shown: None,
            #[cfg(feature = "candidate-rune")]
            redraw_required: false,
        }
    }

    /// Only a frame drawing this prompt counts. The window menu and inbox draw ahead of it.
    fn presented(&mut self, drawn: Option<&DialogKind>, now: Instant, turns: u64) {
        if self.shown.is_none()
            && matches!(
                (&self.target, drawn),
                (
                    PromptTarget::CloseColumn { .. },
                    Some(DialogKind::CloseStack { .. })
                ) | (
                    PromptTarget::CloseTab { .. },
                    Some(DialogKind::CloseLastTab { .. })
                ) | (
                    PromptTarget::CloseTab {
                        action: WorkspaceAction::ClosePane { .. },
                        ..
                    },
                    Some(DialogKind::CloseLastPane { .. })
                ) | (
                    PromptTarget::QuitWindow,
                    Some(DialogKind::QuitWindow { .. })
                ) | (
                    PromptTarget::QuitOtherWindow(_),
                    Some(DialogKind::QuitOtherWindow { .. })
                )
            )
        {
            self.shown = Some(Shown {
                at: now,
                turn: turns,
            });
        }
    }

    #[cfg(feature = "candidate-rune")]
    fn withdraw_draw(&mut self) {
        self.shown = None;
        self.redraw_required = true;
    }

    /// Whether Enter can confirm the current prompt.
    fn accepts_enter(&self, now: Instant, turns: u64) -> bool {
        #[cfg(feature = "candidate-rune")]
        if self.redraw_required && self.shown.is_none() {
            return false;
        }
        match &self.target {
            PromptTarget::CloseColumn { .. } => enter_approves(now, self.shown, turns),
            PromptTarget::CloseTab { .. } | PromptTarget::QuitWindow => self.shown.is_some(),
            PromptTarget::QuitOtherWindow(_) => self.shown.is_some(),
        }
    }

    fn confirm_turn_deadline(&self, turns: u64) -> Option<Instant> {
        let shown = self.shown?;
        (matches!(self.target, PromptTarget::CloseColumn { .. })
            && turns.wrapping_sub(shown.turn) < 2)
            .then_some(shown.at + CONFIRM_DELAY)
    }

    /// Whether the snapshot still holds what the prompt names: the tab and pane of a close, or
    /// the running window of a quit.
    fn names_live_target(&self, snapshot: &eon_workspace_protocol::v51::Snapshot) -> bool {
        match &self.target {
            PromptTarget::CloseTab { tab, action } => snapshot
                .tabs
                .iter()
                .find(|live| live.id == *tab)
                .is_some_and(|tab| match action {
                    WorkspaceAction::ClosePane { pane } => tab.panes().any(|live| live.id == *pane),
                    _ => true,
                }),
            PromptTarget::QuitWindow => snapshot.running.is_some(),
            PromptTarget::QuitOtherWindow(action) => peer_window(snapshot, action).is_some(),
            PromptTarget::CloseColumn { scope, .. } => snapshot_has_pane(snapshot, &scope.pane),
        }
    }
}

/// Quota metadata repaints the bar without resetting workspace navigation.
fn quota_change(current: &Snapshot, next: &Snapshot) -> (bool, bool) {
    let changed = current.codex_quota != next.codex_quota
        || current.claude_quota != next.claude_quota
        || current.google_quota != next.google_quota
        || current.codex_quota_failure != next.codex_quota_failure
        || current.claude_quota_failure != next.claude_quota_failure
        || current.google_quota_failure != next.google_quota_failure;
    let only = changed && {
        let mut plain = next.clone();
        plain.codex_quota.clone_from(&current.codex_quota);
        plain.claude_quota.clone_from(&current.claude_quota);
        plain.google_quota.clone_from(&current.google_quota);
        plain
            .codex_quota_failure
            .clone_from(&current.codex_quota_failure);
        plain
            .claude_quota_failure
            .clone_from(&current.claude_quota_failure);
        plain
            .google_quota_failure
            .clone_from(&current.google_quota_failure);
        current == &plain || attention_only_change(current, &plain)
    };
    (changed, only)
}

/// Either workspace loss path must retire cached quota presentation.
fn has_quota(snapshot: &Snapshot) -> bool {
    snapshot.codex_quota.is_some()
        || snapshot.claude_quota.is_some()
        || snapshot.google_quota.is_some()
}

/// Whether `pane` is a pane of some tab of the snapshot.
fn snapshot_has_pane(snapshot: &eon_workspace_protocol::v51::Snapshot, pane: &str) -> bool {
    snapshot
        .tabs
        .iter()
        .any(|tab| tab.panes().any(|live| live.id == pane))
}

/// The one-based number of the Stack holding `pane`, unless its tab has one column.
fn stack_number(snapshot: &eon_workspace_protocol::v51::Snapshot, pane: &str) -> Option<usize> {
    snapshot.tabs.iter().find_map(|tab| {
        let index = tab
            .columns
            .iter()
            .position(|column| column.panes.iter().any(|live| live.id == pane))?;
        (tab.columns.len() > 1).then_some(index + 1)
    })
}

/// The Stop `eon quit` sends for the snapshot's window; None without a running-windows
/// summary (eonbase).
fn quit_action(snapshot: &eon_workspace_protocol::v51::Snapshot) -> Option<Outgoing> {
    let running = snapshot.running.as_ref()?;
    Some(Outgoing::Stop {
        generation: running.this.generation.clone(),
    })
}

/// Whether quitting asks first. An absent busy list reads as every terminal busy; an empty one
/// quits without asking, as `eon quit` does (EON-C11).
fn quit_asks(snapshot: &eon_workspace_protocol::v51::Snapshot) -> bool {
    snapshot
        .busy
        .as_ref()
        .is_none_or(|busy| !busy.terminals.is_empty() || busy.omitted > 0)
}

/// What a compositor close request does (EON-C8).
#[derive(Debug, PartialEq)]
enum CloseRequest {
    /// Quit this window as Alt+Shift+Q does, prompt included.
    Quit,
    /// Detach as Alt+Shift+D does.
    Detach,
}

/// The one place a close request chooses between quitting and detaching: a window that can
/// quit does, and one without a running-windows summary (eonbase), without a snapshot yet, or
/// while the workspace is unavailable, detaches.
fn close_request(
    snapshot: Option<&eon_workspace_protocol::v51::Snapshot>,
    unavailable: bool,
) -> CloseRequest {
    if !unavailable && snapshot.is_some_and(|snapshot| snapshot.running.is_some()) {
        CloseRequest::Quit
    } else {
        CloseRequest::Detach
    }
}

/// Whether an open quit prompt words `next` differently from `current`.
fn quit_prompt_changed(
    current: &eon_workspace_protocol::v51::Snapshot,
    next: &eon_workspace_protocol::v51::Snapshot,
) -> bool {
    let count = |snapshot: &Snapshot| {
        snapshot
            .running
            .as_ref()
            .map(|running| running.this.live_terminals)
    };
    count(current) != count(next) || current.busy != next.busy
}

/// Where Quit this window stands (EON-C8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum QuitProgress {
    #[default]
    Idle,
    /// The last snapshot was idle; the next workspace response decides, so a command started
    /// since still asks.
    Pending,
    /// A Stop is in flight under this ticket; quitting again does nothing until it is answered.
    Stopping(u64),
}

/// What Venus's shortcut handlers read of a key event.
#[derive(Clone, Copy, Debug)]
struct ShortcutKey {
    physical_key: PhysicalKey,
    state: ElementState,
    repeat: bool,
}

impl ShortcutKey {
    fn of(event: &winit::event::KeyEvent) -> Self {
        Self {
            physical_key: event.physical_key,
            state: event.state,
            repeat: event.repeat,
        }
    }
}

/// What Quit this window does next: open its prompt, or send this Stop.
#[derive(Debug, PartialEq)]
enum QuitStep {
    Ask,
    Stop(Outgoing),
}

impl QuitProgress {
    /// Alt+Shift+Q, or another way to quit: a busy snapshot asks at once; an idle one waits for
    /// the next workspace response. Nothing happens without a running window or while a quit is
    /// already under way.
    fn begin(
        &mut self,
        snapshot: Option<&eon_workspace_protocol::v51::Snapshot>,
    ) -> Option<QuitStep> {
        let snapshot = snapshot.filter(|snapshot| snapshot.running.is_some())?;
        if *self != Self::Idle {
            return None;
        }
        if quit_asks(snapshot) {
            Some(QuitStep::Ask)
        } else {
            *self = Self::Pending;
            None
        }
    }

    /// Takes a workspace event before the model applies it. `current` is the snapshot the
    /// model holds.
    fn on_workspace(
        &mut self,
        current: Option<&eon_workspace_protocol::v51::Snapshot>,
        event: &WorkspaceEvent,
    ) -> Option<QuitStep> {
        use eon_workspace_protocol::v51::Response;
        let decides_on = match event {
            WorkspaceEvent::Response(Response::Snapshot(snapshot)) => Some(snapshot),
            // After a failed Stop the supervisor refuses every refresh, so a pending quit
            // decides on the snapshot it keeps. Another failure says nothing about what runs,
            // so the quit waits for a snapshot.
            WorkspaceEvent::Response(Response::Failure(failure))
                if failure.code == "stop-incomplete" =>
            {
                current
            }
            WorkspaceEvent::Answered { ticket, .. }
            | WorkspaceEvent::AnswersLostThrough(ticket) => {
                // An answer that reaches here did not end the window, so quitting may retry.
                let lost = matches!(event, WorkspaceEvent::AnswersLostThrough(_));
                if matches!(*self, Self::Stopping(t) if t == *ticket || (lost && t <= *ticket)) {
                    *self = Self::Idle;
                }
                return None;
            }
            WorkspaceEvent::Unavailable { .. } | WorkspaceEvent::NoWorker { .. } => {
                if *self == Self::Pending {
                    *self = Self::Idle;
                }
                return None;
            }
            WorkspaceEvent::Slow | WorkspaceEvent::Degraded { .. } => {
                unreachable!("handle_workspace returns before a slow or degraded report")
            }
            WorkspaceEvent::Response(_)
            | WorkspaceEvent::PopupClosed(..)
            | WorkspaceEvent::PopupCloseInspected(_) => return None,
        };
        if *self == Self::Pending {
            *self = Self::Idle;
            decides_on.and_then(|snapshot| {
                if quit_asks(snapshot) {
                    Some(QuitStep::Ask)
                } else {
                    quit_action(snapshot).map(QuitStep::Stop)
                }
            })
        } else {
            None
        }
    }

    /// Whether a Stop may be sent; one in flight holds the next.
    fn may_stop(self) -> bool {
        !matches!(self, Self::Stopping(_))
    }

    /// While a Stop is in flight, the quit prompt's Enter does nothing (VEN-C8).
    fn holds_key(self, code: KeyCode, modifiers: session::Modifiers) -> bool {
        !self.may_stop() && close_prompt_answer(code, modifiers) == Some(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ShortcutViewerCommand {
    Toggle,
    Close,
    ScrollLines(f32),
    ScrollPages(f32),
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AttentionInboxCommand {
    Toggle,
    Close,
    Filter(bool),
    Move(bool),
    Activate,
    Scroll(ShortcutViewerCommand),
}

/// One Orbit terminal this window presents: its attachment, model and viewport state.
struct TerminalView {
    orbit_socket: Option<PathBuf>,
    endpoint_identity: Option<PeerIdentity>,
    transport: Option<Transport>,
    model: SessionModel,
    deferred_selection: VecDeque<ClientMessage>,
    selection_gate: SelectionGate,
    last_resize: Option<SurfaceSize>,
    active_endpoint: Option<Vec<u8>>,
    active_endpoint_live: bool,
    orbit_retry: OrbitRetry,
    retry_suppressed: bool,
    scrollback_press: Option<PresentationIdentity>,
    terminal_scroll: TerminalScroll,
    selection_scroll: SelectionAutoscroll,
    pending_viewport: Option<PendingViewportRequest>,
    pending_return_to_live: bool,
    /// Set by an image resync: the next attachment's pending entries show the marker at once,
    /// until its frame has none pending (VEN-C31).
    images_resyncing: bool,
    refusal_resync: RefusalResync,
}

/// VEN-C31's one resync for refused images, across attachments. A reattach spends it; it returns
/// once the terminal's placements change or, after the next refusal, the budget gains room.
#[derive(Default)]
struct RefusalResync(Option<SpentResync>);

struct SpentResync {
    /// The placement target sizes when the resync was spent; identities change with each
    /// attachment.
    targets: Vec<SceneRect>,
    /// Resident image bytes when the frame next lacked a refused resource.
    resident: Option<u64>,
}

impl RefusalResync {
    /// Whether the refusal a frame `lacks` reattaches now, given the frame's placement `targets`
    /// and the window's `resident` image bytes.
    fn admit(
        &mut self,
        lacks: Option<ImageResync>,
        targets: Vec<SceneRect>,
        resident: u64,
    ) -> bool {
        if self.0.as_ref().is_some_and(|spent| {
            spent.targets != targets || spent.resident.is_some_and(|spent| resident < spent)
        }) {
            self.0 = None;
        }
        match (&mut self.0, lacks) {
            (_, None) => false,
            (Some(spent), Some(_)) => {
                spent.resident.get_or_insert(resident);
                false
            }
            (None, Some(lacks)) => {
                let resync = lacks == ImageResync::Refused;
                if resync {
                    self.0 = Some(SpentResync {
                        targets,
                        resident: None,
                    });
                }
                resync
            }
        }
    }
}

impl TerminalView {
    fn scrolled_back(&self) -> bool {
        self.model.rows_from_live().is_some_and(|rows| rows > 0)
    }

    fn selection_presented(&mut self, revision: u64, now: Instant) {
        let above_live = self.scrolled_back();
        self.selection_scroll
            .presented(revision, now, self.pending_viewport, above_live);
    }

    fn input_deadline(&self) -> Option<Instant> {
        let retry = self.terminal_scroll.preview_retry_at();
        self.selection_scroll.next.into_iter().chain(retry).min()
    }

    fn new(orbit_socket: Option<PathBuf>) -> Self {
        Self {
            orbit_socket,
            endpoint_identity: None,
            transport: None,
            model: SessionModel::new(),
            deferred_selection: VecDeque::new(),
            selection_gate: SelectionGate::default(),
            last_resize: None,
            active_endpoint: None,
            active_endpoint_live: false,
            orbit_retry: OrbitRetry::default(),
            retry_suppressed: false,
            scrollback_press: None,
            terminal_scroll: TerminalScroll::default(),
            selection_scroll: SelectionAutoscroll::default(),
            pending_viewport: None,
            pending_return_to_live: false,
            images_resyncing: false,
            refusal_resync: RefusalResync::default(),
        }
    }

    fn connect(&mut self, wake: &Wake, socket: PathBuf) {
        self.orbit_socket = Some(socket.clone());
        let (wake, expected) = (wake.clone(), self.endpoint_identity);
        self.transport = Some(Transport::start_pinned(socket, expected, move || wake()));
    }

    fn pin_endpoint(&mut self) {
        self.endpoint_identity = self
            .endpoint_identity
            .or_else(|| self.transport.as_ref()?.endpoint_identity());
    }

    /// Whether this terminal reattaches now to recover its images (VEN-C31): whenever its
    /// attached frame references a resource the budget freed, and for refusals as
    /// [`RefusalResync`] allows.
    fn wants_image_resync(
        &mut self,
        renderer: &Renderer,
        referenced: &HashSet<ImageKey>,
        resident: u64,
    ) -> bool {
        let Some(graphics) = self.model.scene().map(|scene| &scene.graphics) else {
            return false;
        };
        let lacks = self
            .model
            .image_attachment()
            .filter(|attachment| *attachment == graphics.attachment)
            .and_then(|attachment| {
                renderer.image_resync(attachment, &graphics.placements, referenced)
            });
        // Sizes only: rows that scroll move every target without changing what is shown.
        let targets = graphics
            .placements
            .iter()
            .map(|placement| SceneRect {
                left: 0.0,
                top: 0.0,
                ..placement.target
            })
            .collect();
        lacks == Some(ImageResync::Freed) || self.refusal_resync.admit(lacks, targets, resident)
    }
}

/// Every resource that an attached terminal's current frame references, which the budget never
/// frees (VEN-C31).
fn image_references<'a>(views: impl IntoIterator<Item = &'a TerminalView>) -> HashSet<ImageKey> {
    views
        .into_iter()
        .filter_map(|view| {
            let attachment = view.model.image_attachment()?;
            let scene = view
                .model
                .scene()
                .filter(|scene| scene.graphics.attachment == attachment)?;
            Some(
                scene
                    .graphics
                    .placements
                    .iter()
                    .map(move |placement| ImageKey {
                        attachment,
                        resource: placement.resource,
                    }),
            )
        })
        .flatten()
        .collect()
}

const LAYOUT_WORKSPACE: u8 = 1;
const ANCHOR_SIDEBAR: u8 = 2 | LAYOUT_WORKSPACE;
const REVEAL_SELECTION: u8 = 4 | ANCHOR_SIDEBAR;
const RESIZE_WORKSPACE: u8 = 8;

struct Application {
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "macOS application identity is not mapped yet")
    )]
    application_id: String,
    workspace_socket: Option<PathBuf>,
    new_window_executable: Option<WindowCommand>,
    supervised: bool,
    startup_admission: bool,
    decorations: bool,
    pane_frames: bool,
    panel_heading: crate::PanelHeading,
    /// Whether bare loopback hosts and ports are links; Eon's `--detect-local-hosts` (VEN-C5).
    detect_local_hosts: bool,
    focus_color: Color,
    border_width: u8,
    focus_border_width: u8,
    /// Whether working badges may turn; Eon's `--animate-working-badge` (VEN-C21).
    animate_working_badge: bool,
    /// Whether Alt+Shift+1..9 and Alt+Shift+0 show workspaces; Eon's `--number-keys` (VEN-C8).
    number_keys: bool,
    eon_version: Option<String>,
    eon_release_stage: ReleaseStage,
    /// The Eon icon's RGBA image, read once at startup; none when Eon supplied no readable one.
    eon_icon: Option<Arc<[u8]>>,
    bar_items: Vec<BarItem>,
    load_levels: BarLoad,
    gpu_interval: Duration,
    /// The absolute path whose filesystem the disk chip measures, if any.
    disk_path: Option<PathBuf>,
    background_opacity: f32,
    padding_color: PaddingColor,
    background_blur: bool,
    cursor_tail: Option<(Color, f32)>,
    fonts: FontSettings,
    columns: Option<u16>,
    rows: Option<u16>,
    fatal_error: Option<String>,
    initial_scale_pending: bool,
    events: EventSink,
    transport_wake: Wake,
    workspace_wake: Wake,
    native_requests: NativeRequests,
    defer_refresh: bool,
    refresh_pending: bool,
    window: Option<WindowState>,
    /// The terminal that receives keyboard and pointer input: the selected column's,
    /// a popup's, or the standalone session's.
    terminal: TerminalView,
    /// Display-only terminals of the active tab's other columns, one per expanded live pane.
    column_views: Vec<TerminalView>,
    /// Counts replacements of the selected terminal's attachment, so events drained from one
    /// are never applied to the next, even on the same endpoint.
    attachments: u64,
    reading_paste: bool,
    /// A retired read keeps its slot until completion.
    paste_target: Option<(u64, u64)>,
    /// The selected terminal's presented identity, which pairs its input; column output
    /// repaints without changing it.
    presentation: PresentationState,
    frame_timings: FrameTimings,
    links: LinkInteraction,
    workspace_transport: Option<WorkspaceTransport>,
    workspace_model: WorkspaceModel,
    input: InputState,
    input_epoch: Instant,
    link_opener: Option<LinkOpener>,
    render_notice: Option<String>,
    blink_visible: bool,
    next_blink: Option<Instant>,
    next_spinner: Option<Instant>,
    next_animation: Option<Instant>,
    /// The image marker deadline a redraw was last requested for, so a redraw that never derives
    /// the next one, as after a renderer failure, wakes Venus once rather than on every turn.
    marker_wake: Option<Instant>,
    clock: Option<LocalClock>,
    next_clock: Option<Instant>,
    /// The CPU readings that the shown use and its average over the window come from.
    cpu_readings: CpuReadings,
    cpu: Option<CpuUse>,
    ram: Option<RamUse>,
    next_reading: Option<Instant>,
    disk: Option<DiskUse>,
    next_disk: Option<Instant>,
    /// Whether a disk reading is outstanding; while one is, due readings are skipped.
    disk_reading: bool,
    gpu: Option<GpuUse>,
    next_gpu: Option<Instant>,
    gpu_reading: bool,
    gpu_busy_since: Option<Instant>,
    window_focused: bool,
    /// Reports `window_focused` to a supervising Eon workspace (VEN-C14).
    focus_reporter: Option<FocusReporter>,
    window_occluded: bool,
    workspace_focus: WorkspaceFocus,
    /// The agent sidebar row that holds keyboard focus while `workspace_focus` is `Sidebar`.
    sidebar_row: Option<String>,
    sidebar_scroll: f32,
    /// A sidebar or Inbox jump awaiting its result, which focus follows (VEN-C30, VEN-C32).
    attention_jump: Option<AttentionJump>,
    pending_pane: Option<PendingPaneAction>,
    /// A Stack's Close awaiting Runtime's answer, which opens its prompt (VEN-C8).
    pending_close: Option<PendingClose>,
    pending_picker: Option<PendingPicker>,
    /// Finished event-loop turns, which the Stack close prompt's confirmation delay counts.
    turns: u64,
    /// The next sidebar label change.
    next_age: Option<Instant>,
    next_dialog_age: Option<Instant>,
    header_press: Option<HeaderPress>,
    shortcut_viewer: ShortcutViewerState,
    window_menu: WindowMenuState,
    attention_inbox: AttentionInboxState,
    warning_close_last_tab: bool,
    close_prompt: Option<ClosePrompt>,
    quit: QuitProgress,
    hints_visible: bool,
    hint_popup: HintPopupLatch,
    zoom: Option<ZoomTarget>,
    workspace: Option<Rc<WorkspaceScene>>,
    workspace_update: u8,
    /// The open dialog's texts measured in its row typography, with the metrics they were
    /// measured at.
    dialog_texts: DialogTexts,
    dialog: Option<Rc<DialogScene>>,
    tab_scroll: f32,
    pane_scroll: f32,
    cursor: PhysicalPosition<f64>,
}

#[cfg(test)]
thread_local! {
    static WORKSPACE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DIALOG_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TEST_LOCAL_TIME: RefCell<Option<jiff::Zoned>> = const { RefCell::new(None) };
}

impl Application {
    fn new(arguments: LaunchArguments, events: EventSink) -> Self {
        let LaunchArguments {
            application_id,
            orbit_socket,
            workspace_socket,
            supervised,
            startup_admission,
            decorations,
            pane_frames,
            panel_heading,
            detect_local_hosts,
            focus_color,
            border_width,
            focus_border_width,
            warning_close_last_tab,
            animate_working_badge,
            number_keys,
            eon_version,
            eon_release_stage,
            eon_icon,
            bar_items,
            load_levels,
            gpu_interval,
            disk_path,
            background_opacity,
            padding_color,
            background_blur,
            cursor_tail,
            fonts,
            columns,
            rows,
        } = arguments;
        // A missing or unusable icon leaves the Eon Bar without it; launch goes on.
        let eon_icon = eon_icon.and_then(|path| {
            read_eon_icon(&path)
                .map_err(|error| report(format_args!("Eon icon not shown: {error}")))
                .ok()
        });
        let initial_scale_pending = startup_admission
            || columns.is_some()
            || rows.is_some()
            || fonts != FontSettings::default();
        let transport_events = events.clone();
        let workspace_events = events.clone();
        Self {
            transport_wake: Arc::new(move || {
                transport_events.send(UserEvent::Transport);
            }),
            workspace_wake: Arc::new(move || {
                workspace_events.send(UserEvent::Workspace);
            }),
            native_requests: NativeRequests::default(),
            defer_refresh: false,
            refresh_pending: false,
            application_id,
            terminal: TerminalView::new(orbit_socket),
            column_views: Vec::new(),
            presentation: PresentationState::default(),
            frame_timings: FrameTimings::from_environment(),
            links: LinkInteraction::default(),
            workspace_socket,
            new_window_executable: std::env::var_os(
                eon_workspace_protocol::launch::NEW_WINDOW_EXECUTABLE,
            )
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map(|path| WindowCommand::new(path, std::env::vars_os())),
            supervised,
            startup_admission,
            decorations,
            pane_frames,
            panel_heading,
            detect_local_hosts,
            focus_color,
            border_width,
            focus_border_width,
            animate_working_badge,
            number_keys,
            eon_version,
            eon_release_stage,
            eon_icon,
            bar_items,
            load_levels,
            gpu_interval,
            disk_path,
            background_opacity,
            padding_color,
            background_blur,
            cursor_tail,
            fonts,
            columns,
            rows,
            events,
            fatal_error: None,
            initial_scale_pending,
            window: None,
            attachments: 0,
            reading_paste: false,
            paste_target: None,
            workspace_transport: None,
            workspace_model: WorkspaceModel::default(),
            input: InputState::default(),
            input_epoch: Instant::now(),
            link_opener: None,
            render_notice: None,
            blink_visible: true,
            next_blink: None,
            next_spinner: None,
            marker_wake: None,
            clock: None,
            next_clock: None,
            cpu_readings: CpuReadings::default(),
            cpu: None,
            ram: None,
            next_reading: None,
            disk: None,
            next_disk: None,
            disk_reading: false,
            gpu: None,
            next_gpu: None,
            gpu_reading: false,
            gpu_busy_since: None,
            next_animation: None,
            window_focused: false,
            focus_reporter: None,
            window_occluded: false,
            workspace_focus: WorkspaceFocus::Terminal,
            sidebar_row: None,
            sidebar_scroll: 0.0,
            attention_jump: None,
            pending_pane: None,
            pending_close: None,
            pending_picker: None,
            turns: 0,
            next_age: None,
            next_dialog_age: None,
            header_press: None,
            shortcut_viewer: ShortcutViewerState::default(),
            window_menu: WindowMenuState::default(),
            attention_inbox: AttentionInboxState::default(),
            warning_close_last_tab,
            close_prompt: None,
            quit: QuitProgress::Idle,
            hints_visible: true,
            hint_popup: HintPopupLatch::default(),
            zoom: None,
            workspace: None,
            workspace_update: 0,
            dialog_texts: DialogTexts::default(),
            dialog: None,
            tab_scroll: 0.0,
            pane_scroll: 0.0,
            cursor: PhysicalPosition::new(0.0, 0.0),
        }
    }

    fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result {
        // The Darwin package wrapper sets this list; Linux gets its fonts from FONTCONFIG_FILE.
        let fonts = FontSetup::with_directories(
            &self.fonts,
            std::env::var_os("EON_VENUS_FONT_DIRS").as_deref(),
        )?;
        let initial = initial_window_size(
            self.columns,
            self.rows,
            fonts.metrics(1.0),
            1.0,
            self.workspace_model.snapshot(),
        )?;
        let attributes = window_attributes(
            self.decorations,
            self.background_opacity,
            self.background_blur,
        )
        .with_inner_size(initial.to_logical::<f64>(1.0));
        #[cfg(target_os = "linux")]
        let attributes = attributes.with_name(self.application_id.as_str(), "eon-venus");
        let window = Arc::new(event_loop.create_window(attributes)?);
        if self.initial_scale_pending && window.scale_factor() != 1.0 {
            let initial = initial_window_size(
                self.columns,
                self.rows,
                fonts.metrics(window.scale_factor()),
                window.scale_factor(),
                self.workspace_model.snapshot(),
            )?;
            let _ = window.request_inner_size(initial);
        }
        let accessibility = Accessibility::new(window.inner_size(), self.detect_local_hosts);
        let proxy = self
            .events
            .winit_proxy()
            .ok_or("the winit window needs the winit event loop's proxy")?
            .clone();
        let adapter = accesskit_winit::Adapter::with_mixed_handlers(
            event_loop,
            &window,
            accessibility.activation(),
            proxy,
        );
        let renderer = pollster::block_on(Renderer::new(
            Arc::clone(&window),
            event_loop,
            self.background_opacity,
            self.padding_color,
            self.cursor_tail,
            self.pane_frames,
            self.panel_heading,
            self.detect_local_hosts,
            self.focus_color,
            self.border_width,
            self.focus_border_width,
            self.animate_working_badge,
            self.eon_icon.clone(),
            fonts,
        ))?;
        window.set_visible(true);
        let scale_factor = window.scale_factor();
        report(format_args!("window scale factor {scale_factor}"));

        self.window = Some(WindowState {
            renderer,
            scale_factor,
            native: NativeWindow::Winit {
                window,
                adapter,
                accessibility,
                #[cfg(target_os = "linux")]
                ime: WaylandIme::new(scale_factor),
            },
            effects: NativeEffects::default(),
        });
        if !self.initial_scale_pending {
            self.start_initial_attachment();
        } else {
            self.reveal_workspace_selection();
        }
        self.refresh_client_view();
        Ok(())
    }

    fn start_initial_attachment(&mut self) {
        if self.workspace_transport.is_none()
            && let Some(socket) = self.workspace_socket.clone()
        {
            self.start_workspace(socket);
        }
        self.reveal_workspace_selection();
        if self.workspace_socket.is_some() {
            if let Some((endpoint, live)) = self.workspace_model.active_attachment() {
                self.set_orbit_attachment(Some(endpoint.to_vec()), live);
                self.reconcile_column_views();
            }
        } else {
            self.start_orbit(
                self.terminal
                    .orbit_socket
                    .clone()
                    .expect("standalone launch has an Orbit socket"),
            );
        }
    }

    fn start_workspace(&mut self, socket: PathBuf) {
        let wake = self.workspace_wake.clone();
        self.workspace_transport = Some(WorkspaceTransport::start(socket, move || wake()));
    }

    fn start_orbit(&mut self, socket: PathBuf) {
        self.terminal.connect(&self.transport_wake, socket);
    }

    /// Clears attachment-bound input and returns any focus loss for the outgoing transport.
    fn reset_terminal_interaction(&mut self) -> Option<ClientMessage> {
        self.paste_target = None;
        self.terminal.terminal_scroll.reset();
        self.terminal.selection_scroll.reset();
        self.terminal.pending_viewport = None;
        self.terminal.pending_return_to_live = false;
        self.terminal.deferred_selection.clear();
        self.terminal.selection_gate = SelectionGate::Ready;
        self.input.retire_orbit_generation()
    }

    fn reset_cursor_animation(&mut self) {
        self.next_animation = None;
        if let Some(state) = &mut self.window {
            state.renderer.reset_cursor_animation();
        }
    }

    fn cancel_terminal_scroll(&mut self) {
        let redraw = self
            .terminal
            .terminal_scroll
            .active(self.terminal.pending_viewport);
        self.terminal
            .terminal_scroll
            .cancel(&mut self.terminal.pending_viewport);
        if !redraw {
            return;
        }
        if let Some(state) = &mut self.window {
            state.renderer.reset_cursor_animation();
            self.native_requests.redraw = true;
        }
    }

    fn drive_terminal_scroll(&mut self) {
        let pending = self.terminal.pending_viewport;
        let hosted = self
            .window
            .as_ref()
            .is_some_and(|window| window.native.is_rune());
        if matches!(pending, Some(PendingViewportRequest::SelectionTick(_)))
            || hosted && self.presented_revision().is_none()
        {
            return;
        }
        let Some(frame_revision) = self.terminal.model.scene().map(|scene| scene.revision) else {
            self.terminal.terminal_scroll.reset();
            self.terminal.pending_viewport = None;
            return;
        };
        let Some(metrics) = self.window.as_ref().map(|state| state.renderer.metrics()) else {
            return;
        };
        let (lines, request) = {
            let preview = self.terminal.model.scroll_preview();
            (
                self.terminal.terminal_scroll.resolve_preview(preview),
                self.terminal.terminal_scroll.next_request(
                    self.terminal.pending_viewport,
                    frame_revision,
                    preview,
                    f64::from(metrics.height),
                    self.terminal
                        .model
                        .preview_may_be_stale()
                        .then(Instant::now),
                ),
            )
        };
        if let Some(lines) = lines {
            for message in self.input.wheel(
                MouseScrollDelta::LineDelta(0.0, lines as f32),
                metrics.width,
                metrics.height,
            ) {
                if !self.send(message) {
                    break;
                }
            }
        }
        if let Some(message) = request
            && !self.send(message)
        {
            self.terminal.terminal_scroll.reset();
        }
        if !self
            .terminal
            .terminal_scroll
            .active(self.terminal.pending_viewport)
        {
            self.terminal.model.clear_viewport_preview();
        }
    }

    fn drive_selection_autoscroll(&mut self, now: Instant) {
        if self
            .terminal
            .selection_scroll
            .next
            .is_none_or(|deadline| now < deadline)
        {
            return;
        }
        let position = (self.window_focused
            && !self.window_occluded
            && !self.dialog_open()
            && self.terminal.model.is_attached()
            && self.terminal.deferred_selection.is_empty()
            && matches!(self.terminal.selection_gate, SelectionGate::Ready)
            && self.terminal.pending_viewport.is_none()
            && self.presentation.presented_revision()
                == self.terminal.model.scene().map(|scene| scene.revision))
        .then(|| {
            self.window.as_ref().and_then(|state| {
                self.terminal_size()
                    .and_then(|screen| surface_size(screen, state.renderer.metrics()))
            })
        })
        .flatten()
        .filter(|size| self.terminal.last_resize == Some(*size))
        .and_then(|size| {
            self.input
                .selection_edge(size, self.terminal.scrolled_back())
        });
        let Some((direction, position)) = position else {
            self.terminal.selection_scroll.next = None;
            return;
        };
        if self
            .terminal
            .selection_scroll
            .take_due(now, self.terminal.pending_viewport)
            && !self.send(ClientMessage::Selection(SelectionAction::Autoscroll {
                direction,
                position,
            }))
        {
            self.terminal.selection_scroll.fail(direction, now);
        }
    }

    fn workspace_scene(&self) -> Option<Rc<WorkspaceScene>> {
        self.window.as_ref()?;
        self.workspace.clone()
    }

    fn prepare_workspace(&mut self) {
        if self.workspace_update & LAYOUT_WORKSPACE != 0 {
            let keep_scroll = self.workspace_update & REVEAL_SELECTION != REVEAL_SELECTION;
            self.build_workspace(keep_scroll, keep_scroll);
        }
    }

    /// Whether the selected pane and the active tab's layout still match the zoom target.
    fn zoomed(&self) -> bool {
        self.zoom.is_some() && self.workspace_model.snapshot().and_then(zoom_target) == self.zoom
    }

    fn popup_entries(&self) -> &[PopupEntry] {
        self.workspace_model
            .snapshot()
            .map_or(&[][..], |snapshot| snapshot.entries.as_slice())
    }

    fn released_shortcuts(&self) -> ReleasedShortcuts {
        self.workspace_model
            .snapshot()
            .map_or_else(ReleasedShortcuts::default, |snapshot| {
                snapshot.released_shortcuts
            })
    }

    fn input_locked(&self) -> bool {
        self.workspace_model
            .snapshot()
            .is_some_and(|snapshot| snapshot.input_locked)
    }

    /// Whether a dialog takes input from the workspace and terminal.
    fn dialog_open(&self) -> bool {
        self.window_menu.open
            || self.shortcut_viewer.open
            || self.close_prompt.is_some()
            || self.attention_inbox.open
    }

    fn terminal_has_focus(&self) -> bool {
        terminal_focused(self.window_focused, self.workspace_focus)
            && !self.dialog_open()
            && self.attention_jump.is_none()
    }

    fn projected_focus(&self) -> Option<WorkspaceFocus> {
        let wait = self.attention_jump.as_ref();
        wait.is_none_or(|jump| !jump.inbox && self.workspace_focus != WorkspaceFocus::Terminal)
            .then_some(self.workspace_focus)
    }

    /// The open dialog, using the cached Rune layout for hosted dialogs.
    fn dialog_scene(&self) -> Option<Rc<DialogScene>> {
        #[cfg(feature = "candidate-rune")]
        if self.rune_dialog_open()
            && self
                .window
                .as_ref()
                .is_some_and(|window| window.native.is_rune())
        {
            return self.dialog.clone();
        }
        self.dialog
            .clone()
            .or_else(|| self.dialog_scene_with(&self.dialog_text()?).map(Rc::new))
    }

    fn prepare_dialog(&mut self) -> Option<Rc<DialogScene>> {
        #[cfg(feature = "candidate-rune")]
        if self.rune_dialog_open()
            && self
                .window
                .as_ref()
                .is_some_and(|window| window.native.is_rune())
        {
            return self.dialog.clone();
        }
        if self.dialog.is_none() && self.dialog_open() {
            self.dialog = self.measure_dialog_texts().map(Rc::new);
            if let Some(dialog) = &self.dialog
                && *dialog.kind() == DialogKind::AttentionInbox
            {
                self.attention_inbox.scroll = dialog.scroll;
                self.attention_inbox.reveal = false;
            }
            self.next_dialog_age = self
                .dialog
                .as_deref()
                .and_then(DialogScene::attention_age_wait)
                .map(|wait| Instant::now() + Duration::from_millis(wait));
        }
        self.dialog.clone()
    }

    fn dialog_snapshot_changed(&self, before: &Snapshot, after: &Snapshot) -> bool {
        let entries = before.entries != after.entries;
        let lock = before.input_locked != after.input_locked;
        if self.window_menu.open {
            return before.running != after.running || entries;
        }
        if self.attention_inbox.open {
            return before.attention_queue != after.attention_queue
                || entries
                || before.tabs != after.tabs
                || before.active_tab != after.active_tab
                || before.workspace != after.workspace
                || before.workspaces != after.workspaces;
        }
        match self.close_prompt.as_ref().map(|prompt| &prompt.target) {
            Some(PromptTarget::QuitOtherWindow(action)) => {
                peer_window(before, action) != peer_window(after, action)
            }
            Some(PromptTarget::QuitWindow) => entries || lock || quit_prompt_changed(before, after),
            Some(PromptTarget::CloseColumn { scope, .. }) => {
                scope.end != CloseEnd::Column && (entries || lock)
                    || stack_number(before, &scope.pane) != stack_number(after, &scope.pane)
            }
            Some(PromptTarget::CloseTab { tab, .. }) => {
                entries
                    || lock
                    || before.tabs.iter().find(|live| live.id == *tab)
                        != after.tabs.iter().find(|live| live.id == *tab)
                    || close_prompt_workspace(before) != close_prompt_workspace(after)
            }
            None => {
                self.shortcut_viewer.open
                    && (entries
                        || lock
                        || before.sidebar != after.sidebar
                        || before.running.is_some() != after.running.is_some()
                        || before.input_lock != after.input_lock
                        || before.released_shortcuts != after.released_shortcuts)
            }
        }
    }

    /// Dialog text as the renderer measured it, estimated where it has not yet.
    fn dialog_text(&self) -> Option<MeasuredText<'_>> {
        Some(
            self.dialog_texts
                .at(self.window.as_ref()?.renderer.metrics()),
        )
    }

    /// Measures what the open dialog lays out that the renderer has not measured yet, so its
    /// scene sizes rows as they are drawn. Measured widths can move the wrap widths a layout
    /// asks for, so a few passes settle it; the measurements last while the dialog stays open
    /// at the same metrics.
    fn measure_dialog_texts(&mut self) -> Option<DialogScene> {
        let state = self.window.as_ref()?;
        if self.attention_inbox.open && !self.window_menu.open {
            return self.dialog_scene_with(&self.dialog_text()?);
        }
        let metrics = state.renderer.metrics();
        if self.dialog_texts.metrics != Some(metrics) {
            self.dialog_texts = DialogTexts {
                metrics: Some(metrics),
                ..DialogTexts::default()
            };
        }
        for _ in 0..4 {
            let asked = RefCell::default();
            let dialog = self.dialog_scene_with(&MeasuredText {
                asked: Some(&asked),
                ..self.dialog_texts.at(metrics)
            });
            let Asked { widths, lines } = asked.into_inner();
            self.dialog_texts
                .widths
                .retain(|text, _| widths.contains(text));
            self.dialog_texts.lines.retain(|key, _| lines.contains(key));
            let state = self.window.as_mut()?;
            let mut measured = false;
            for text in widths {
                if let Entry::Vacant(entry) = self.dialog_texts.widths.entry(text) {
                    let width = state.renderer.measure_header_text(entry.key()).1;
                    entry.insert(width);
                    measured = true;
                }
            }
            for key in lines {
                if let Entry::Vacant(entry) = self.dialog_texts.lines.entry(key) {
                    let (text, width) = entry.key();
                    let count = state
                        .renderer
                        .dialog_text_lines(text, f32::from_bits(*width));
                    entry.insert(count);
                    measured = true;
                }
            }
            if !measured {
                return dialog;
            }
        }
        self.dialog_scene_with(&self.dialog_text()?)
    }

    fn dialog_scene_with(&self, measure: &dyn DialogText) -> Option<DialogScene> {
        #[cfg(test)]
        DIALOG_BUILDS.with(|calls| calls.set(calls.get() + 1));
        if self.window_menu.open {
            let state = self.window.as_ref()?;
            return Some(DialogScene::window_menu(
                self.workspace_model.snapshot()?.running.as_ref()?,
                self.popup_entries(),
                self.window_menu.highlighted.as_ref(),
                state.renderer.size(),
                state.renderer.metrics(),
                self.window_menu.scroll,
                measure,
            ));
        }
        if self.attention_inbox.open {
            let state = self.window.as_ref()?;
            let mut dialog = DialogScene::attention_inbox(
                self.workspace_model.snapshot()?,
                self.attention_inbox.filter,
                self.attention_inbox.target(),
                state.renderer.size(),
                state.renderer.metrics(),
                self.attention_inbox.scroll,
                sidebar_view(None, None, self.sidebar_scroll).now,
            );
            if self.attention_inbox.reveal {
                dialog.reveal_attention();
            }
            return Some(dialog);
        }
        let Some(prompt) = &self.close_prompt else {
            return self.shortcut_viewer_scene_with(measure);
        };
        let state = self.window.as_ref()?;
        let snapshot = self.workspace_model.snapshot()?;
        let detach = || {
            (!snapshot.input_locked)
                .then(|| detach_chord(&snapshot.entries))
                .flatten()
        };
        let (tab, pane) = match &prompt.target {
            PromptTarget::CloseTab { tab, action } => (
                tab,
                match action {
                    WorkspaceAction::ClosePane { pane } => Some(pane.as_str()),
                    _ => None,
                },
            ),
            PromptTarget::QuitOtherWindow(action) => {
                return Some(DialogScene::quit_other_window(
                    peer_window(snapshot, action)?,
                    state.renderer.size(),
                    state.renderer.metrics(),
                    prompt.scroll,
                    measure,
                ));
            }
            // Worded from Runtime's answer, so a later snapshot cannot change the list Enter
            // consents to; only the Stack's number and the detach chord follow the snapshot.
            PromptTarget::CloseColumn { scope, changed, .. } => {
                return Some(DialogScene::close_stack(
                    scope,
                    stack_number(snapshot, &scope.pane),
                    (scope.end != CloseEnd::Column).then(detach).flatten(),
                    *changed,
                    state.renderer.size(),
                    state.renderer.metrics(),
                    prompt.scroll,
                    measure,
                ));
            }
            // Worded from the current snapshot, so an open prompt follows the busy list.
            PromptTarget::QuitWindow => {
                return Some(DialogScene::quit_window(
                    snapshot.running.as_ref()?.this.live_terminals,
                    snapshot.busy.as_ref(),
                    detach(),
                    state.renderer.size(),
                    state.renderer.metrics(),
                    prompt.scroll,
                    measure,
                ));
            }
        };
        let tab = snapshot.tabs.iter().find(|live| live.id == *tab)?;
        // The open prompt follows the workspace count and which popups can survive.
        Some(DialogScene::close_last_tab(
            tab,
            pane,
            &snapshot.entries,
            detach(),
            close_prompt_workspace(snapshot),
            state.renderer.size(),
            state.renderer.metrics(),
            prompt.scroll,
            measure,
        ))
    }

    fn shortcut_viewer_scene_with(&self, measure: &dyn DialogText) -> Option<DialogScene> {
        let state = self.window.as_ref()?;
        let snapshot = self.workspace_model.snapshot()?;
        self.shortcut_viewer.open.then(|| {
            DialogScene::new(
                DialogKind::Shortcuts {
                    locked: snapshot.input_locked,
                },
                shortcut_groups(
                    &snapshot.entries,
                    snapshot.sidebar,
                    snapshot.running.is_some(),
                    self.number_keys,
                    snapshot.released_shortcuts,
                    &snapshot.input_lock,
                ),
                state.renderer.size(),
                state.renderer.metrics(),
                self.shortcut_viewer.scroll,
                measure,
            )
        })
    }

    /// Whether the shortcut viewer is the dialog shown and the pointer is outside it.
    /// The inbox and the close prompt draw over it, as in `dialog_scene`.
    fn pointer_outside_viewer(&self) -> bool {
        #[cfg(feature = "candidate-rune")]
        if let Some(NativeWindow::Rune(_)) = self.window.as_ref().map(|state| &state.native) {
            return self
                .presented_rune_dialog(DialogKindTag::Shortcuts)
                .is_some_and(|receipt| {
                    !receipt
                        .bounds
                        .contains(self.cursor.x as f32, self.cursor.y as f32)
                });
        }
        self.shortcut_viewer.open
            && self.dialog_scene().is_some_and(|dialog| {
                matches!(dialog.kind(), DialogKind::Shortcuts { .. })
                    && !dialog
                        .bounds
                        .contains(self.cursor.x as f32, self.cursor.y as f32)
            })
    }

    fn rune_dialog_open(&self) -> bool {
        self.window_menu.open
            || (!self.attention_inbox.open
                && (self.close_prompt.is_some() || self.shortcut_viewer.open))
    }

    #[cfg(feature = "candidate-rune")]
    fn presented_rune_dialog(&self, kind: DialogKindTag) -> Option<DialogReceipt> {
        let NativeWindow::Rune(window) = &self.window.as_ref()?.native else {
            return None;
        };
        let receipt = window.dialog_receipt.get()?;
        (receipt.generation == window.dialog_generation.get()
            && receipt.kind == kind
            && DialogKindTag::of(self.dialog.as_deref()?.kind()) == kind
            && !self.window_occluded
            && window.output.get())
        .then_some(receipt)
    }

    #[cfg(feature = "candidate-rune")]
    fn prepare_rune_dialog(&mut self) -> bool {
        use crate::rune_candidate::dialog::Paint;
        let Some(WindowState {
            native: NativeWindow::Rune(window),
            renderer,
            ..
        }) = &self.window
        else {
            return false;
        };
        if !self.rune_dialog_open() {
            window.dialog_paint.take();
            window.dialog_receipt.set(None);
            return false;
        }
        let mut font = window.dialog_font.borrow_mut();
        let Some(font) = font.as_mut() else {
            return false;
        };
        let before = font.epoch;
        let valid = font.validate();
        if self.dialog.is_some() && font.epoch == before {
            return false;
        }
        let metrics = renderer.metrics();
        let size = renderer.size();
        bench_trace("dialog_layout_begin", "");
        let shortcuts = !self.window_menu.open
            && !self.attention_inbox.open
            && self.close_prompt.is_none()
            && self.shortcut_viewer.open;
        let scene = if valid {
            self.dialog_scene_with(&font.measure_dialog(metrics, shortcuts))
        } else {
            self.dialog_scene_with(&CellText(metrics)).map(|scene| {
                DialogScene::new(
                    scene.kind,
                    Vec::new(),
                    size,
                    metrics,
                    0.0,
                    &CellText(metrics),
                )
            })
        };
        let generation = window.dialog_generation.get().wrapping_add(1);
        window.dialog_generation.set(generation);
        window.dialog_receipt.set(None);
        window.dialog_paint.replace(scene.as_ref().map(|scene| {
            Paint::new(
                format!("dialog-frame-{generation}"),
                (size.width, size.height),
                scene,
                metrics,
                valid.then_some(&*font),
                self.panel_heading,
                self.border_width,
            )
        }));
        self.dialog = scene.map(Rc::new);
        if !valid && let Some(prompt) = &mut self.close_prompt {
            prompt.shown = None;
        }
        bench_trace("dialog_layout_end", generation);
        true
    }

    fn set_shortcut_viewer(&mut self, open: bool) {
        if self.shortcut_viewer.open == open || open && self.workspace_model.snapshot().is_none() {
            return;
        }
        self.change_dialog(|app| {
            app.shortcut_viewer.open = open;
            app.shortcut_viewer.scroll = 0.0;
        });
    }

    fn set_window_menu(&mut self, open: bool) {
        if open
            && self
                .workspace_model
                .snapshot()
                .is_none_or(|s| s.running.is_none())
        {
            return;
        }
        self.change_dialog(|app| {
            app.window_menu.open = open;
            app.window_menu.pressed = None;
            app.window_menu.scroll = 0.0;
            app.window_menu.highlighted = Some(WindowMenuAction::Detach);
        });
    }

    fn hover_window_action(&mut self, action: WindowMenuAction) {
        if let Some(dialog) = &mut self.dialog {
            Rc::make_mut(dialog).set_menu_focus(&action);
        }
        self.window_menu.hover(action);
        self.refresh_client_view();
    }

    fn window_menu_hit_scene(&self) -> Option<(Rc<DialogScene>, SceneRect)> {
        if !self.window_menu.open {
            return None;
        }
        let scene = self.dialog_scene()?;
        let bounds = if self
            .window
            .as_ref()
            .is_some_and(|state| state.native.is_rune())
        {
            #[cfg(feature = "candidate-rune")]
            {
                self.presented_rune_dialog(DialogKindTag::WindowMenu)?
                    .bounds
            }
            #[cfg(not(feature = "candidate-rune"))]
            return None;
        } else {
            scene.bounds
        };
        Some((scene, bounds))
    }

    fn select_window_action(&mut self, action: WindowMenuAction) {
        if let Some(dialog) = self.dialog_scene() {
            let scroll = dialog.menu_action_scroll(&action);
            if scroll == self.window_menu.scroll {
                self.hover_window_action(action);
                return;
            }
            self.window_menu.scroll = scroll;
        }
        self.window_menu.hover(action);
        self.dialog = None;
        self.refresh_client_view();
    }

    fn activate_window_action(&mut self, action: WindowMenuAction) {
        if !self.window_menu.open {
            return;
        }
        match action {
            WindowMenuAction::Detach => {
                self.native_requests.exit = true;
            }
            WindowMenuAction::Quit => {
                self.set_window_menu(false);
                self.begin_quit();
            }
            WindowMenuAction::Updates => {
                self.set_window_menu(false);
                if let Some(action) = self
                    .workspace_model
                    .snapshot()
                    .and_then(|snapshot| invoke_popup(snapshot, "commands", false))
                    && self.request_workspace(action)
                {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
            }
            action @ WindowMenuAction::QuitOther { .. } => {
                if self
                    .workspace_model
                    .snapshot()
                    .is_none_or(|snapshot| peer_window(snapshot, &action).is_none())
                {
                    return;
                }
                self.change_dialog(|app| {
                    app.window_menu.open = false;
                    app.close_prompt =
                        Some(ClosePrompt::new(PromptTarget::QuitOtherWindow(action)));
                });
            }
        }
    }

    fn handle_window_menu_button(
        &mut self,
        button: MouseButton,
        state: ElementState,
        outside: bool,
        target: Option<WindowMenuAction>,
    ) -> bool {
        match viewer_button(&mut self.window_menu.dismissal, button, state, outside) {
            ViewerButton::Dismiss => {
                self.set_window_menu(false);
                return true;
            }
            ViewerButton::Capture => return true,
            ViewerButton::Pass => {}
        }
        if !self.window_menu.open {
            return false;
        }
        if let Some(action) = self.window_menu.button(button, state, target) {
            self.activate_window_action(action);
        }
        true
    }

    fn handle_window_menu_key(&mut self, event: &ShortcutKey) -> bool {
        if !self.window_menu.open
            || !self
                .input
                .consumes_shortcut(event.physical_key, event.state, event.repeat, true)
        {
            return false;
        }
        if event.state != ElementState::Pressed {
            return true;
        }
        let PhysicalKey::Code(code) = event.physical_key else {
            return true;
        };
        let modifiers = self.input.modifiers();
        if code == KeyCode::Escape && !event.repeat {
            self.set_window_menu(false);
        } else if matches!(code, KeyCode::Enter | KeyCode::Space)
            && !event.repeat
            && modifiers == session::Modifiers::empty()
        {
            if let Some(action) = self.window_menu.highlighted.clone() {
                self.activate_window_action(action);
            }
        } else if (matches!(code, KeyCode::ArrowUp | KeyCode::ArrowDown)
            && modifiers == session::Modifiers::empty())
            || (code == KeyCode::Tab
                && (modifiers == session::Modifiers::empty()
                    || modifiers == session::Modifiers::SHIFT))
        {
            if let Some(dialog) = self.dialog_scene() {
                let actions = dialog
                    .menu_rows()
                    .filter_map(|row| row.menu_action.clone())
                    .collect::<Vec<_>>();
                let backwards = code == KeyCode::ArrowUp || modifiers == session::Modifiers::SHIFT;
                if let Some(action) =
                    next_window_action(&actions, self.window_menu.highlighted.as_ref(), backwards)
                {
                    self.select_window_action(action);
                }
            }
        } else if let Some(command) = shortcut_viewer_command(true, code, modifiers, event.repeat) {
            self.scroll_dialog_by(command);
        }
        true
    }

    fn set_attention_inbox(&mut self, open: bool) {
        if self.attention_inbox.open == open || open && self.workspace_model.snapshot().is_none() {
            return;
        }
        self.change_dialog(|app| {
            app.attention_inbox = AttentionInboxState {
                open,
                ..AttentionInboxState::default()
            };
            if open && let Some(snapshot) = app.workspace_model.snapshot() {
                app.attention_inbox.select(snapshot, 0);
            }
        });
    }

    fn reveal_inbox_highlight(&mut self) {
        self.attention_inbox.reveal = true;
        self.dialog = None;
        self.presentation.invalidate();
    }

    fn filter_attention_inbox(&mut self, filter: AttentionFilter) {
        if let Some(snapshot) = self.workspace_model.snapshot() {
            self.attention_inbox.set_filter(snapshot, filter);
            self.dialog = None;
            self.presentation.invalidate();
            self.refresh_client_view();
        }
    }

    fn activate_inbox_row(&mut self, tab: String, target: String) {
        if !self.presentation.has_presented_geometry() {
            return;
        }
        self.focus_attention(tab, target);
        self.set_attention_inbox(false);
    }

    fn handle_attention_inbox_key(&mut self, event: &ShortcutKey) -> bool {
        if !self.attention_inbox.open && self.dialog_open() {
            return false;
        }
        let command = match event.physical_key {
            PhysicalKey::Code(code) => attention_inbox_command(
                self.attention_inbox.open,
                code,
                self.input.modifiers(),
                event.repeat,
                self.popup_entries(),
                self.released_shortcuts(),
            ),
            PhysicalKey::Unidentified(_) => None,
        };
        let command = command.filter(|command| {
            !self.input_locked() || !matches!(command, AttentionInboxCommand::Toggle)
        });
        let captures = self.attention_inbox.open
            || command.is_some() && self.workspace_model.snapshot().is_some();
        if !self
            .input
            .consumes_shortcut(event.physical_key, event.state, event.repeat, captures)
        {
            return false;
        }
        if event.state == ElementState::Pressed {
            match command {
                Some(AttentionInboxCommand::Toggle) => {
                    self.set_attention_inbox(!self.attention_inbox.open)
                }
                Some(AttentionInboxCommand::Close) => self.set_attention_inbox(false),
                Some(AttentionInboxCommand::Filter(backwards)) => {
                    self.filter_attention_inbox(self.attention_inbox.filter.step(backwards))
                }
                Some(AttentionInboxCommand::Move(backwards)) => {
                    if let Some(snapshot) = self.workspace_model.snapshot() {
                        self.attention_inbox.move_highlight(snapshot, backwards);
                        self.reveal_inbox_highlight();
                        self.refresh_client_view();
                    }
                }
                Some(AttentionInboxCommand::Activate) => {
                    if let Some(WorkspaceAction::FocusAttention { tab, target }) =
                        self.attention_inbox.activation(&self.presentation)
                    {
                        self.activate_inbox_row(tab, target);
                    }
                }
                Some(AttentionInboxCommand::Scroll(command)) => self.scroll_dialog_by(command),
                None => {}
            }
        }
        true
    }

    /// An intervening interaction retires actions waiting on Runtime.
    fn forget_pending(&mut self) {
        self.pending_pane = None;
        self.pending_close = None;
        self.pending_picker = None;
    }

    /// Opens or closes a dialog, reporting the terminal's focus change with it.
    fn change_dialog(&mut self, change: impl FnOnce(&mut Self)) {
        self.presentation.popup_close = None;
        self.forget_pending();
        let was_terminal_focused = self.terminal_has_focus();
        self.cancel_terminal_scroll();
        self.cancel_pointer_sequence();
        let inbox = self.attention_inbox.open;
        let held_dialog = self.dialog_open() && !self.rune_dialog_open();
        change(self);
        self.dialog = None;
        self.next_dialog_age = None;
        if !self.dialog_open() {
            self.dialog_texts = DialogTexts::default();
        }
        let inbox_changed = inbox != self.attention_inbox.open;
        if inbox_changed {
            self.workspace_update |= LAYOUT_WORKSPACE;
        }
        if inbox_changed
            || cfg!(feature = "candidate-rune")
                && (held_dialog || self.dialog_open() && !self.rune_dialog_open())
                && self
                    .window
                    .as_ref()
                    .is_some_and(|state| state.native.is_rune())
        {
            self.presentation.invalidate();
        }
        let is_terminal_focused = self.terminal_has_focus();
        if !is_terminal_focused {
            self.paste_target = None;
        }
        let message = self.input.terminal_focus(is_terminal_focused);
        if was_terminal_focused != is_terminal_focused {
            self.send(message);
        }
        self.refresh_client_view();
    }

    /// A compositor close request, or Command+Q on macOS (EON-C8, VEN-C8).
    fn request_close(&mut self) {
        match close_request(
            self.workspace_model.snapshot(),
            self.workspace_model.unavailable(),
        ) {
            // An open prompt owns the answer: Enter, Esc or Alt+Shift+D.
            CloseRequest::Quit if self.close_prompt.is_some() => {}
            CloseRequest::Quit => self.begin_quit(),
            CloseRequest::Detach => {
                self.native_requests.exit = true;
            }
        }
    }

    /// Command+Q in an Eon workspace on macOS is the window's close request in any dialog
    /// state, as the close button is (VEN-C8).
    fn handle_command_q(&mut self, event: &ShortcutKey) -> bool {
        let closes = self.workspace_socket.is_some()
            && command_q(
                event.physical_key,
                self.input.modifiers(),
                self.popup_entries(),
            );
        // Any other key, including a release after Command is up, passes on.
        if !closes
            || !self
                .input
                .consumes_shortcut(event.physical_key, event.state, event.repeat, true)
        {
            return false;
        }
        if shortcut_is_ready(event.state, event.repeat) {
            self.request_close();
        }
        true
    }

    /// Alt+Shift+D detaches from any workspace state (VEN-C14).
    fn handle_detach_key(&mut self, event: &ShortcutKey) -> bool {
        let detaches = self.workspace_model.snapshot().is_some()
            && native_key_shortcut(
                event.physical_key,
                self.input.modifiers(),
                self.popup_entries(),
            )
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::Detach);
        // Any other key, including a repeat another handler captured, passes on.
        if !detaches
            || !self
                .input
                .consumes_shortcut(event.physical_key, event.state, event.repeat, true)
        {
            return false;
        }
        if shortcut_is_ready(event.state, event.repeat) {
            self.native_requests.exit = true;
        }
        true
    }

    /// Escape dismisses the prompt. Enter before admission is consumed without confirming.
    fn handle_close_prompt_key(&mut self, event: &ShortcutKey) -> bool {
        if self.close_prompt.is_none()
            || !self
                .input
                .consumes_shortcut(event.physical_key, event.state, event.repeat, true)
        {
            return false;
        }
        let PhysicalKey::Code(code) = event.physical_key else {
            return true;
        };
        if event.state != ElementState::Pressed {
            return true;
        }
        let modifiers = self.input.modifiers();
        match close_prompt_answer(code, modifiers).filter(|_| !event.repeat) {
            Some(true)
                if !self
                    .close_prompt
                    .as_ref()
                    .is_some_and(|prompt| prompt.accepts_enter(Instant::now(), self.turns)) => {}
            Some(quit) => {
                let mut prompt = None;
                self.change_dialog(|app| prompt = app.close_prompt.take());
                if quit && let Some(prompt) = prompt {
                    self.send_close(prompt);
                }
            }
            None => {
                if let Some(command) = shortcut_viewer_command(true, code, modifiers, event.repeat)
                {
                    self.scroll_dialog_by(command);
                }
            }
        }
        true
    }

    /// Sends the prompt's close or quit.
    fn send_close(&mut self, prompt: ClosePrompt) {
        match prompt.target {
            PromptTarget::CloseTab { action, .. } => {
                if self.queue_workspace(action)
                    && self.workspace_focus == WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
                {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
            }
            PromptTarget::QuitWindow => {
                if let Some(action) = self.workspace_model.snapshot().and_then(quit_action) {
                    self.send_stop(action);
                }
            }
            PromptTarget::QuitOtherWindow(action) => self.stop_other_window(action),
            // The one place a consent is built: an accepted Enter, for exactly the answer shown.
            PromptTarget::CloseColumn { scope, .. } => {
                // First, since a focus change forgets a pending request.
                self.set_workspace_focus(WorkspaceFocus::Terminal);
                self.request_stack_close(scope.pane.clone(), Some(consent_of(&scope)));
            }
        }
    }

    /// Sends a Stack's column close and awaits Runtime's answer: with no consent it stops
    /// nothing, and its `Confirm` opens the prompt.
    fn request_stack_close(&mut self, pane: String, consent: Option<CloseConsent>) {
        if !stack_close_admitted(&self.presentation, consent.as_ref()) {
            bench_trace("input_rejected", "unpublished-request-geometry");
            return;
        }
        let consented = consent.is_some();
        if let Some(ticket) = self.queue_workspace_ticket(WorkspaceAction::CloseColumn {
            pane: pane.clone(),
            consent,
        }) {
            self.pending_close = Some(PendingClose {
                pane,
                ticket,
                consented,
                answer: None,
            });
        }
    }

    /// Opens the Stack close prompt for Runtime's answer. Another dialog, or a pane that has
    /// left, takes precedence: nothing opens.
    fn ask_stack_close(&mut self, scope: CloseScope, changed: bool) {
        if self.dialog_open()
            || !self
                .workspace_model
                .snapshot()
                .is_some_and(|snapshot| snapshot_has_pane(snapshot, &scope.pane))
        {
            return;
        }
        self.change_dialog(|app| {
            app.close_prompt = Some(ClosePrompt::new(PromptTarget::CloseColumn {
                scope,
                changed,
            }))
        });
    }

    /// Quit this window (EON-C8): the prompt while a terminal is busy, else Stop once the next
    /// workspace response confirms that none is.
    fn begin_quit(&mut self) {
        self.pending_close = None;
        let step = self.quit.begin(self.workspace_model.snapshot());
        self.take_quit_step(step);
    }

    fn take_quit_step(&mut self, step: Option<QuitStep>) {
        match step {
            // A close request, or a pending quit's snapshot, can arrive while the attention inbox
            // or Shortcuts is open; the prompt takes their place in one dialog change, so it is
            // the dialog shown and the one that answers keys, and the terminal keeps no focus.
            Some(QuitStep::Ask) if self.close_prompt.is_none() => self.change_dialog(|app| {
                if app.attention_inbox.open {
                    app.attention_inbox = AttentionInboxState::default();
                    app.presentation.invalidate();
                }
                app.shortcut_viewer.open = false;
                app.window_menu.open = false;
                app.shortcut_viewer.scroll = 0.0;
                app.close_prompt = Some(ClosePrompt::new(PromptTarget::QuitWindow))
            }),
            Some(QuitStep::Stop(action)) => self.send_stop(action),
            _ => {}
        }
    }

    /// The Stop `eon quit` sends; its `Stopped` reply exits as `Ended` does (VEN-C14).
    fn send_stop(&mut self, action: Outgoing) {
        if !self.quit.may_stop() {
            return;
        }
        if let Some(ticket) = self.queue_workspace_ticket(action) {
            self.quit = QuitProgress::Stopping(ticket);
        }
    }

    /// Offers a key to Venus's own shortcuts in precedence order; true when one took it, so
    /// it reaches no terminal.
    fn handle_shortcut_key(&mut self, event: &ShortcutKey) -> bool {
        let fresh =
            shortcut_is_ready(event.state, event.repeat) && !modifier_key(event.physical_key);
        if fresh && let Some(PopupClose::Waiting(_, entry)) = &mut self.presentation.popup_close {
            *entry = None;
        }
        if fresh
            && !self.dialog_open()
            && !self.input_locked()
            && let PhysicalKey::Code(code) = event.physical_key
            && let Some(snapshot) = self.workspace_model.snapshot()
            && active_popup(snapshot).is_some()
            && popup_shortcut(code, self.input.modifiers(), snapshot, false).is_some()
            && let Some(transport) = &self.workspace_transport
        {
            self.apply_workspace_events(transport.catch_up());
        }
        let popup_close = fresh
            .then(|| self.presentation.popup_close.take())
            .flatten();
        let pending_picker = if event.state == ElementState::Pressed {
            let pending = self.pending_picker.take();
            self.forget_pending();
            if !fresh {
                self.pending_picker = pending;
                None
            } else {
                pending
            }
        } else {
            None
        };
        let locked = self.input_locked();
        self.input
            .suppresses_retired_key(event.physical_key, event.state, event.repeat)
            || self.handle_input_lock_key(event)
            || (!locked && self.handle_command_q(event))
            || (locked && self.handle_quit_hold_key(event))
            || self.handle_attention_inbox_key(event)
            || (!locked && (self.handle_detach_key(event) || self.handle_quit_hold_key(event)))
            || self.handle_close_prompt_key(event)
            || self.handle_window_menu_key(event)
            || self.handle_shortcut_viewer_key(event)
            || (locked && self.dialog_open())
            || (!locked && self.handle_link_copy(event.physical_key, event.state, event.repeat))
            || self.handle_workspace_key(event, pending_picker, popup_close)
    }

    /// Runtime toggles the current value, which may have changed since Venus last read it.
    fn handle_input_lock_key(&mut self, event: &ShortcutKey) -> bool {
        let recognized = shortcut_is_ready(event.state, event.repeat)
            && self.workspace_model.snapshot().is_some_and(|snapshot| {
                let chord = &snapshot.input_lock;
                matches!(event.physical_key, PhysicalKey::Code(code)
                    if self.input.modifiers() == shortcuts::native_modifiers(chord.modifiers)
                        && format!("{code:?}") == chord.key)
            });
        if !self.input.consumes_input_lock(
            event.physical_key,
            event.state,
            event.repeat,
            recognized,
        ) {
            return false;
        }
        if recognized {
            self.queue_workspace(WorkspaceAction::InputLock(
                eon_workspace_protocol::v51::InputLock::Toggle,
            ));
        }
        true
    }

    /// While a Stop is in flight, Enter's press and its matching release reach nothing.
    fn handle_quit_hold_key(&mut self, event: &ShortcutKey) -> bool {
        let PhysicalKey::Code(code) = event.physical_key else {
            return false;
        };
        // Only Enter: a release of another key belongs to the handler that captured its press.
        close_prompt_answer(code, session::Modifiers::empty()) == Some(true)
            && self.input.consumes_shortcut(
                event.physical_key,
                event.state,
                event.repeat,
                self.quit.holds_key(code, self.input.modifiers()),
            )
    }

    fn handle_shortcut_viewer_key(&mut self, event: &ShortcutKey) -> bool {
        if !self.shortcut_viewer.open && self.workspace_model.snapshot().is_none() {
            return false;
        }
        let locked = self.input_locked();
        if !locked
            && native_key_shortcut(
                event.physical_key,
                self.input.modifiers(),
                self.popup_entries(),
            )
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::NewWindow)
        {
            return false;
        }
        let command = match event.physical_key {
            PhysicalKey::Code(code) => shortcut_viewer_command(
                self.shortcut_viewer.open,
                code,
                self.input.modifiers(),
                event.repeat,
            ),
            PhysicalKey::Unidentified(_) => None,
        };
        if !self.input.consumes_shortcut(
            event.physical_key,
            event.state,
            event.repeat,
            self.shortcut_viewer.open || command.is_some() && !locked,
        ) {
            return false;
        }
        if event.state == ElementState::Pressed {
            match command {
                Some(ShortcutViewerCommand::Toggle) if !locked => {
                    self.set_shortcut_viewer(!self.shortcut_viewer.open)
                }
                Some(ShortcutViewerCommand::Close) => self.set_shortcut_viewer(false),
                Some(command) => self.scroll_dialog_by(command),
                None => {}
            }
        }
        true
    }

    /// The open dialog's scroll: the close prompt's, else the shortcut viewer's.
    fn dialog_scroll(&mut self) -> &mut f32 {
        if self.window_menu.open {
            return &mut self.window_menu.scroll;
        }
        if self.attention_inbox.open {
            return &mut self.attention_inbox.scroll;
        }
        match &mut self.close_prompt {
            Some(prompt) => &mut prompt.scroll,
            None => &mut self.shortcut_viewer.scroll,
        }
    }

    fn scroll_dialog_by(&mut self, command: ShortcutViewerCommand) {
        match command {
            ShortcutViewerCommand::ScrollLines(lines) => {
                let height = self
                    .window
                    .as_ref()
                    .map_or(0.0, |state| state.renderer.metrics().height);
                self.scroll_dialog(lines * height)
            }
            ShortcutViewerCommand::ScrollPages(pages) => {
                let height = self
                    .dialog_scene()
                    .map_or(0.0, |dialog| dialog.content.height);
                self.scroll_dialog(pages * height)
            }
            ShortcutViewerCommand::Start => {
                self.scroll_dialog(-f32::MAX);
            }
            ShortcutViewerCommand::End => {
                self.scroll_dialog(f32::MAX);
            }
            ShortcutViewerCommand::Toggle | ShortcutViewerCommand::Close => {}
        }
    }

    fn scroll_dialog(&mut self, pixels: f32) {
        if !pixels.is_finite() {
            return;
        }
        let Some(dialog) = self.dialog_scene() else {
            return;
        };
        let scroll = list_scroll_offset(dialog.scroll, pixels, dialog.max_scroll);
        if *self.dialog_scroll() != scroll {
            *self.dialog_scroll() = scroll;
            self.dialog = None;
            if self.window_menu.open {
                self.presentation.invalidate();
            }
            if self.attention_inbox.open {
                self.attention_inbox.reveal = false;
                if let Some((tab, target)) = dialog.attention_scrolled_target(scroll) {
                    self.attention_inbox.highlighted = Some((tab.to_owned(), target.to_owned()));
                }
                self.presentation.invalidate();
            }
            self.refresh_client_view();
        }
    }

    fn terminal_size(&self) -> Option<PhysicalSize<u32>> {
        if self.workspace_model.snapshot().is_some()
            && self.workspace_model.active_attachment().is_none()
        {
            return None;
        }
        self.window.as_ref()?.grid_screen(self.workspace.as_deref())
    }

    fn scene_matches_grid(scene: &Scene, size: SurfaceSize) -> bool {
        (scene.columns, scene.rows) == (size.cols, size.rows)
    }

    fn scrollback_label(&self, workspace: Option<&WorkspaceScene>) -> Option<String> {
        let state = self.window.as_ref()?;
        let scene = self.terminal.model.scene()?;
        let size = surface_size(state.grid_screen(workspace)?, state.renderer.metrics())?;
        if !Self::scene_matches_grid(scene, size) {
            return None;
        }
        self.terminal.model.scrollback_label()
    }

    fn visible_scrollback_label(&self, workspace: Option<&WorkspaceScene>) -> Option<String> {
        self.scrollback_label(workspace).filter(|_| {
            workspace.is_some_and(|workspace| workspace.popup_label().is_none())
                || (!self.input.pointer_busy()
                    && self.links.focus.is_none()
                    && !self
                        .terminal
                        .model
                        .scene()
                        .is_some_and(Scene::has_selected_content))
        })
    }

    fn scrollback_rect(&self, workspace: Option<&WorkspaceScene>) -> Option<SceneRect> {
        self.visible_scrollback_label(workspace)?;
        if !self
            .presentation
            .is_current(self.presentation_candidate(workspace))
        {
            return None;
        }
        let window = self.window.as_ref()?;
        #[cfg(feature = "candidate-rune")]
        if let NativeWindow::Rune(native) = &window.native
            && window.renderer.hosted_headings().is_some()
        {
            // The pill Rune drew and attested, while no overlay covers it. Without heading
            // capture Venus paints the pill, and its presented rect stands.
            return native.attested_headings()?.scrollback();
        }
        window.renderer.presented_scrollback_rect()
    }

    fn presentation_candidate(&self, workspace: Option<&WorkspaceScene>) -> PresentationIdentity {
        let revision = self.terminal.model.current_scene().and_then(|scene| {
            let state = self.window.as_ref()?;
            surface_size(state.grid_screen(workspace)?, state.renderer.metrics())
                .filter(|&size| {
                    matches!(state.native, NativeWindow::Winit { .. })
                        || Self::scene_matches_grid(scene, size)
                })
                .map(|_| scene.revision)
        });
        self.presentation.candidate(revision)
    }

    fn build_workspace(&mut self, keep_tabs: bool, keep_panes: bool) {
        let zoom = self.zoomed();
        let previous = self.workspace.take();
        let update = self.workspace_update;
        self.workspace_update &= RESIZE_WORKSPACE;
        self.next_age = None;
        #[cfg(feature = "candidate-rune")]
        if self.workspace_model.snapshot().is_none()
            && let Some(WindowState {
                native: NativeWindow::Rune(window),
                renderer,
                scale_factor,
                ..
            }) = &self.window
            && window.bind(rune_host::layout::Layout::project(
                renderer,
                *scale_factor as f32,
                None,
                self.workspace_socket.is_none(),
                None,
            ))
        {
            self.presentation.invalidate();
            self.cancel_native_pointer_sequence(false);
        }
        let focus = self.projected_focus();
        let (Some(state), Some(snapshot)) = (self.window.as_mut(), self.workspace_model.snapshot())
        else {
            return;
        };
        #[cfg(test)]
        WORKSPACE_BUILDS.with(|calls| calls.set(calls.get() + 1));
        let zoom = WorkspaceScene::zoom_visible(snapshot, zoom);
        let version_width = self
            .eon_version
            .as_deref()
            .filter(|_| self.hints_visible && self.bar_items.contains(&BarItem::Version))
            .map(|version| {
                state
                    .renderer
                    .measure_monospace_text(&self.eon_release_stage.version_label(version))
            });
        let hints = |renderer: &mut Renderer, focus| {
            self.hints_visible.then(|| {
                ShortcutHintsScene::new(
                    if self.attention_inbox.open {
                        crate::attention_inbox_hints()
                    } else if snapshot.input_locked {
                        Vec::new()
                    } else {
                        shortcut_hints_for(
                            NATIVE_PLATFORM,
                            focus,
                            &snapshot.entries,
                            snapshot.sidebar,
                            snapshot.running.is_some(),
                            snapshot.released_shortcuts,
                        )
                    },
                    renderer.size(),
                    renderer.metrics(),
                    version_width,
                    // The clock's `HH:MM` is drawn in cells too.
                    self.clock
                        .as_ref()
                        .filter(|_| self.bar_items.contains(&BarItem::Clock))
                        .map(|_| "00:00".len() as f32 * renderer.metrics().width),
                    |text| renderer.measure_header_text(text).1,
                )
            })
        };
        let picker = workspace_picker_tooltip(&snapshot.entries, snapshot.input_locked);
        let now = local_now();
        let bar = EonBar {
            items: &self.bar_items,
            version: self.eon_version.as_deref(),
            release_stage: self.eon_release_stage,
            icon: self.eon_icon.is_some(),
            cpu: self.cpu.as_ref(),
            ram: self.ram.as_ref(),
            disk: self.disk.as_ref(),
            gpu: self.gpu.as_ref(),
            clock: self.clock.as_ref(),
            now: now.as_ref(),
            quota_pace: Some(self.workspace_model.quota_pace()),
            workspace_picker: picker.as_deref(),
        };
        let chrome_focus = focus.unwrap_or(WorkspaceFocus::Terminal);
        let initial_hints = hints(&mut state.renderer, chrome_focus);
        let mut scene = WorkspaceScene::from_snapshot_with_zoom(
            snapshot,
            bar,
            state.renderer.size(),
            state.renderer.metrics(),
            keep_tabs.then_some(self.tab_scroll),
            keep_panes.then_some(self.pane_scroll),
            |kind, label| match kind {
                HeaderText::Tab(_) => state.renderer.fit_tab_text(label),
                HeaderText::Reading => (label.to_owned(), state.renderer.reading_width()),
                HeaderText::Fact => state.renderer.measure_header_text(label),
                HeaderText::Fit(width) => state.renderer.fit_header_text(label, width),
                HeaderText::After(prefix, width) => {
                    state.renderer.fit_header_text_after(label, prefix, width)
                }
            },
            initial_hints,
            zoom,
            sidebar_view(focus, self.sidebar_row.as_deref(), self.sidebar_scroll),
        );
        if update & ANCHOR_SIDEBAR == ANCHOR_SIDEBAR
            && let Some(previous) = previous
        {
            scene.set_sidebar_scroll(scene.sidebar_preserved_scroll(&previous));
        }
        let focus_lost = focus.is_some_and(|focus| {
            !Self::chrome_focus_retained(&scene, focus, self.sidebar_row.as_deref())
        });
        if focus_lost {
            scene.set_hints(hints(&mut state.renderer, WorkspaceFocus::Terminal), &bar);
        }
        #[cfg(feature = "candidate-rune")]
        if let NativeWindow::Rune(window) = &state.native
            && window.bind(rune_host::layout::Layout::project(
                &state.renderer,
                state.scale_factor as f32,
                Some(&mut scene),
                false,
                active_popup(snapshot).map(|popup| popup.id.as_str()),
            ))
        {
            self.presentation.invalidate();
            self.cancel_native_pointer_sequence(false);
        }
        self.tab_scroll = scene.tab_scroll();
        self.pane_scroll = scene.pane_scroll();
        self.sidebar_scroll = scene.sidebar_scroll();
        self.next_age = scene
            .sidebar_age_wait()
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        self.workspace = Some(Rc::new(scene));
        if focus_lost {
            self.change_workspace_focus(WorkspaceFocus::Terminal, false, false);
        }
    }

    fn reveal_workspace_selection(&mut self) {
        self.build_workspace(false, false);
    }

    /// Puts keyboard focus on the sidebar row whose target is `target`, while it shows.
    fn focus_sidebar_row(&mut self, target: String) {
        if self
            .workspace_scene()
            .is_none_or(|scene| scene.sidebar_row(&target).is_none())
        {
            return;
        }
        if self.workspace_focus != WorkspaceFocus::Sidebar {
            self.sidebar_row = Some(target);
            self.set_workspace_focus(WorkspaceFocus::Sidebar);
        } else {
            let changed = self.attention_jump.take_if(|jump| jump.inbox).is_some()
                || self.sidebar_row.as_ref() != Some(&target);
            self.sidebar_row = Some(target);
            let previous = self.sidebar_scroll;
            self.reveal_sidebar_row();
            if changed || self.sidebar_scroll != previous {
                self.workspace_update |= LAYOUT_WORKSPACE;
                // Revealing the row can scroll every row, and rows are hit targets.
                self.presentation.invalidate();
                self.refresh_client_view();
            }
        }
    }

    fn reveal_sidebar_row(&mut self) {
        if let Some(scene) = self.workspace_scene()
            && let Some(target) = self.sidebar_row.as_deref()
        {
            self.sidebar_scroll = scene.sidebar_reveal_scroll(target);
        }
    }

    /// Returns keyboard focus to the sidebar's rows: the row it last held while that row shows,
    /// else the first.
    fn focus_sidebar_rows(&mut self) {
        if let Some(row) = self.workspace_scene().and_then(|scene| {
            self.sidebar_row
                .as_deref()
                .and_then(|row| scene.sidebar_row(row))
                .or_else(|| scene.sidebar_rows().first())
                .map(|row| row.target.clone())
        }) {
            self.focus_sidebar_row(row);
        }
    }

    /// Sends `FocusAttention` for a sidebar row; focus follows the result (`AttentionJump`).
    fn activate_sidebar_row(&mut self, target: &str) {
        if !self.presentation.has_presented_geometry() {
            return;
        }
        let Some(tab) = self
            .workspace_scene()
            .and_then(|scene| scene.sidebar_row(target).map(|row| row.tab.clone()))
        else {
            return;
        };
        self.focus_attention(tab, target.to_owned());
    }

    fn focus_attention(&mut self, tab: String, target: String) {
        if let Some(ticket) = self.queue_workspace_ticket(WorkspaceAction::FocusAttention {
            tab: tab.clone(),
            target: target.clone(),
        }) && (self.workspace_focus == WorkspaceFocus::Sidebar || self.attention_inbox.open)
        {
            self.attention_jump = Some(AttentionJump {
                tab,
                target,
                ticket,
                inbox: self.attention_inbox.open,
            });
        }
    }

    /// Settles a pending jump: on any snapshot that focuses its exact target, or on its own
    /// answer. A rejected answer keeps prior focus or releases terminal focus.
    fn settle_attention_jump(&mut self, answer: Option<(u64, bool)>) {
        let Some(jump) = &self.attention_jump else {
            return;
        };
        let answered = answer.filter(|(ticket, _)| *ticket == jump.ticket);
        let reached = !matches!(answered, Some((_, false)))
            && self
                .workspace_model
                .snapshot()
                .is_some_and(|snapshot| attention_jump_reached(jump, snapshot, answered.is_some()));
        if answered.is_some() || reached {
            if reached || self.workspace_focus == WorkspaceFocus::Terminal {
                self.set_workspace_focus(WorkspaceFocus::Terminal);
            } else if self.attention_jump.take().is_some_and(|jump| jump.inbox) {
                self.workspace_update |= LAYOUT_WORKSPACE;
                self.presentation.content_changed();
            }
        }
    }

    fn chrome_focus_retained(
        scene: &WorkspaceScene,
        focus: WorkspaceFocus,
        sidebar_row: Option<&str>,
    ) -> bool {
        match focus {
            WorkspaceFocus::Terminal => true,
            WorkspaceFocus::Tabs => scene.tabs.iter().any(|tab| tab.selected),
            WorkspaceFocus::Panes => scene.panes.iter().any(|pane| {
                pane.selected && pane.rect.intersection(scene.header_viewport).is_some()
            }),
            WorkspaceFocus::PaneAction(action) => scene
                .panes
                .iter()
                .find(|pane| pane.selected)
                .and_then(|pane| scene.pane_action(&pane.id, action))
                .is_some_and(|(_, enabled)| enabled),
            WorkspaceFocus::Sidebar => {
                sidebar_row.is_some_and(|row| scene.sidebar_row(row).is_some())
            }
            WorkspaceFocus::HeadingAction(action) => scene.heading_action(action).is_some(),
            WorkspaceFocus::Header(control) => scene.has_control(control),
        }
    }

    fn set_workspace_focus(&mut self, focus: WorkspaceFocus) {
        self.change_workspace_focus(focus, true, true);
    }

    fn change_workspace_focus(&mut self, focus: WorkspaceFocus, layout: bool, clear_jump: bool) {
        let settling = clear_jump && self.projected_focus().is_none();
        if self.workspace_focus == focus && !settling {
            return;
        }
        self.forget_pending();
        let was_focused = self.terminal_has_focus();
        if clear_jump {
            self.attention_jump = None;
        }
        self.cancel_terminal_scroll();
        let sidebar_scroll = self.sidebar_scroll;
        self.workspace_focus = focus;
        if focus != WorkspaceFocus::Terminal {
            self.presentation.popup_close = None;
        }
        if focus == WorkspaceFocus::Sidebar {
            self.reveal_sidebar_row();
        }
        if layout {
            self.workspace_update |= LAYOUT_WORKSPACE;
        }
        // Revealing a sidebar row can move its hit target.
        if self.sidebar_scroll != sidebar_scroll {
            self.presentation.invalidate();
        } else {
            self.presentation.content_changed();
        }
        let is_focused = self.terminal_has_focus();
        if was_focused != is_focused {
            if !is_focused {
                self.paste_target = None;
                self.cancel_pointer_sequence();
            }
            let message = self.input.terminal_focus(is_focused);
            self.send(message);
        }
        self.refresh_client_view();
    }

    fn toggle_hints(&mut self) {
        self.cancel_terminal_scroll();
        self.cancel_pointer_sequence();
        self.hints_visible = !self.hints_visible;
        self.workspace_update |= LAYOUT_WORKSPACE;
        self.presentation.invalidate();
        self.send_resize();
        self.refresh_client_view();
    }

    /// Show the selected pane alone across the tab, or restore its columns. Hidden
    /// attachments keep their last size.
    fn toggle_zoom(&mut self) {
        self.forget_pending();
        let Some(snapshot) = self.workspace_model.snapshot() else {
            return;
        };
        let has_columns = snapshot
            .tabs
            .iter()
            .find(|tab| tab.id == snapshot.active_tab)
            .is_some_and(|tab| !tab.columns.is_empty());
        if active_popup(snapshot).is_some() || !has_columns {
            return;
        }
        let Some(target) = zoom_target(snapshot) else {
            if self
                .workspace_model
                .reject_action("Nothing to zoom: this tab has one pane.")
            {
                self.refresh_client_view();
            }
            return;
        };
        self.zoom = (!self.zoomed()).then_some(target);
        self.cancel_terminal_scroll();
        self.cancel_pointer_sequence();
        self.build_workspace(true, self.zoom.is_some());
        self.presentation.invalidate();
        self.send_resize();
        self.refresh_client_view();
    }

    /// Focuses a heading's button, or with `activate` sends what it does. A Stack's Close
    /// asks Runtime first and never goes through the final-close warning.
    fn heading_button(&mut self, action: HeadingAction, activate: bool) {
        if !self.presentation.has_presented_geometry()
            || self.dialog_open()
            || self
                .workspace_scene()
                .and_then(|scene| scene.heading_action(action))
                .is_none()
        {
            return;
        }
        if !activate {
            self.set_workspace_focus(WorkspaceFocus::HeadingAction(action));
        } else if let Some(request) = self
            .workspace_model
            .snapshot()
            .and_then(|snapshot| heading_request(snapshot, action))
        {
            match request {
                WorkspaceAction::CloseColumn { pane, .. } => self.request_stack_close(pane, None),
                request => {
                    self.request_workspace(request);
                }
            }
        }
    }

    fn pane_button(&mut self, pane: &str, action: PaneHeaderAction, activate: bool) {
        if !self.presentation.has_presented_geometry()
            || self.dialog_open()
            || !self.workspace_scene().is_some_and(|scene| {
                scene
                    .pane_action(pane, action)
                    .is_some_and(|(_, enabled)| enabled)
            })
        {
            return;
        }
        self.forget_pending();
        if activate && action == PaneHeaderAction::Close {
            if self.request_workspace(WorkspaceAction::ClosePane { pane: pane.into() })
                && self.workspace_focus == WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
            {
                self.set_workspace_focus(WorkspaceFocus::Terminal);
            }
            return;
        }
        let Some(snapshot) = self.workspace_model.snapshot() else {
            return;
        };
        if focused_terminal(snapshot) == Some(pane) {
            if activate {
                self.toggle_zoom();
            } else {
                self.set_workspace_focus(WorkspaceFocus::PaneAction(action));
            }
            return;
        }
        let workspace = snapshot.workspace.clone();
        let tab = snapshot.active_tab.clone();
        if !activate {
            self.set_workspace_focus(WorkspaceFocus::Terminal);
        }
        if let Some(ticket) = self.queue_workspace_ticket(WorkspaceAction::Workspace(
            CommonAction::FocusId(pane.into()),
        )) {
            self.pending_pane = Some(PendingPaneAction {
                workspace,
                tab,
                pane: pane.into(),
                ticket,
                accepted: false,
                action,
                activate,
            });
        }
    }

    fn settle_pane_action(&mut self, answer: Option<(u64, bool)>) {
        let Some(pending) = &mut self.pending_pane else {
            return;
        };
        let Some(ready) = pending.update(self.workspace_model.snapshot(), answer) else {
            return;
        };
        let pending = self.pending_pane.take().unwrap();
        if ready {
            self.prepare_workspace();
        }
        if ready
            && self.workspace_scene().is_some_and(|scene| {
                scene
                    .pane_action(&pending.pane, pending.action)
                    .is_some_and(|(_, enabled)| enabled)
            })
        {
            if pending.activate {
                self.toggle_zoom();
            } else {
                self.set_workspace_focus(WorkspaceFocus::PaneAction(pending.action));
            }
        }
    }

    fn set_orbit_attachment(&mut self, endpoint: Option<Vec<u8>>, live: bool) {
        // Every path below swaps in another view or replaces this one's transport.
        self.attachments += 1;
        self.presentation.terminal_presented = false;
        let same_endpoint = self.terminal.active_endpoint == endpoint;
        // A terminal that stays visible in another column keeps its view; one that Orbit
        // still owes an ordered viewport response reattaches after the retry delay, giving
        // Orbit time to release this attachment first.
        let owes_viewport = self.terminal.pending_viewport.is_some();
        let keep_outgoing = !same_endpoint
            && self.terminal.active_endpoint_live
            && self
                .terminal
                .active_endpoint
                .as_deref()
                .is_some_and(|outgoing| {
                    self.workspace_model
                        .column_attachments()
                        .iter()
                        .any(|&(_, column, live)| live && column == outgoing)
                });
        if keep_outgoing
            && pointer_sequence_needs_cancel(
                &self.terminal.selection_gate,
                self.input.is_selecting(),
                &self.terminal.deferred_selection,
            )
        {
            self.send(ClientMessage::Selection(SelectionAction::Cancel));
        }
        if let Some(message) = self.reset_terminal_interaction() {
            self.send(message);
        }
        if !same_endpoint
            && self.workspace_socket.is_some()
            && self.terminal.active_endpoint_live
            && live
            && endpoint.is_some()
            && (self.terminal.model.scene().is_none()
                || self.terminal.model.current_scene().is_some())
        {
            self.next_animation = None;
            if let Some(state) = &mut self.window {
                state.renderer.suspend_cursor_animation();
            }
        } else {
            self.reset_cursor_animation();
        }
        if !same_endpoint {
            let incoming = endpoint.as_deref().filter(|_| live).and_then(|endpoint| {
                let index = self.column_views.iter().position(|view| {
                    view.active_endpoint_live && view.active_endpoint.as_deref() == Some(endpoint)
                })?;
                Some(self.column_views.swap_remove(index))
            });
            let swapped = incoming.is_some();
            let mut outgoing = std::mem::replace(
                &mut self.terminal,
                incoming.unwrap_or_else(|| TerminalView::new(None)),
            );
            if keep_outgoing {
                outgoing.model.clear_viewport_preview();
                outgoing.scrollback_press = None;
                if owes_viewport {
                    outgoing.transport = None;
                    outgoing.model.prepare_reconnect();
                    outgoing.last_resize = None;
                    outgoing.orbit_retry.schedule(Instant::now());
                }
                self.column_views.push(outgoing);
            }
            if swapped {
                self.terminal.model.clear_viewport_preview();
                self.presentation.invalidate();
                if self.terminal.model.is_attached()
                    && let Some(message) = self.input.latest_focus()
                {
                    self.send(message);
                }
                return;
            }
        }
        self.terminal.active_endpoint = endpoint.clone();
        self.terminal.active_endpoint_live = live;
        self.terminal.transport = None;
        self.terminal.orbit_retry.reset();
        self.terminal.retry_suppressed = !live;
        if same_endpoint {
            self.terminal.model.prepare_reconnect();
        } else {
            self.terminal.model = SessionModel::new();
        }
        if !live && endpoint.is_some() {
            self.terminal.endpoint_identity = None;
            self.terminal
                .model
                .mark_lost("The selected Eon pane is offline");
        }
        self.terminal.last_resize = None;
        self.presentation.invalidate();
        if let Some(endpoint) = endpoint.filter(|_| live) {
            self.start_orbit(PathBuf::from(OsString::from_vec(endpoint)));
        } else if self.terminal.active_endpoint.is_none() {
            self.terminal.orbit_socket = None;
        }
    }

    /// Uploads or refuses a completed resource, or retires one, before the next message is
    /// handled (VEN-C31). A refusal leaves the marker over its entries and the renderer working.
    fn apply_image_effect(&mut self, effect: ModelEffect) {
        match effect {
            ModelEffect::Resource(resource) => {
                let referenced = self.sweep_images();
                if let Some(state) = &mut self.window
                    && !state.native.awaiting_rune_replacement()
                    && let Err(error) = state.renderer.upload_image(resource, &referenced)
                {
                    report(format!("image not shown: {error}"));
                }
            }
            ModelEffect::Retired(key) => {
                if let Some(state) = &mut self.window {
                    state.renderer.retire_image(key);
                }
                // An unreferenced texture goes now, not at the next redraw.
                self.sweep_images();
            }
            ModelEffect::Clipboard(_) => {}
        }
    }

    /// Before each redraw, reattaches the terminals whose frames want their images back, then
    /// frees the resources that no attachment or current frame keeps (VEN-C31).
    fn sync_images(&mut self) {
        let Some(state) = &self.window else {
            return;
        };
        if state.native.awaiting_rune_replacement() {
            return;
        }
        let referenced =
            image_references(std::iter::once(&self.terminal).chain(&self.column_views));
        let resident = state.renderer.image_resident();
        let resyncs = std::iter::once(&mut self.terminal)
            .chain(&mut self.column_views)
            .enumerate()
            .filter_map(|(index, view)| {
                view.wants_image_resync(&state.renderer, &referenced, resident)
                    .then_some(index)
            })
            .collect::<Vec<_>>();
        for index in resyncs {
            match index.checked_sub(1) {
                None => self.resync_terminal_images(),
                Some(column) => self.resync_column_images(column),
            }
        }
        let views = std::iter::once(&mut self.terminal).chain(&mut self.column_views);
        for view in views {
            let attachment = view.model.image_attachment();
            if view.model.scene().is_some_and(|scene| {
                Some(scene.graphics.attachment) == attachment
                    && !scene
                        .graphics
                        .placements
                        .iter()
                        .any(|placement| placement.state == PlacementState::Pending)
            }) {
                view.images_resyncing = false;
            }
        }
        self.sweep_images();
    }

    #[cfg(feature = "candidate-rune")]
    fn resync_lost_device_images(&mut self) {
        for view in std::iter::once(&mut self.terminal).chain(&mut self.column_views) {
            view.refusal_resync = RefusalResync::default();
        }
        if self.terminal.model.holds_images() {
            self.resync_terminal_images();
        }
        for index in 0..self.column_views.len() {
            if self.column_views[index].model.holds_images() {
                self.resync_column_images(index);
            }
        }
        self.sweep_images();
    }

    /// Frees the resources that no attachment or current frame keeps, also while redraws are
    /// withheld, and returns the resources current frames reference (VEN-C31).
    fn sweep_images(&mut self) -> HashSet<ImageKey> {
        let views = || std::iter::once(&self.terminal).chain(&self.column_views);
        let referenced = image_references(views());
        let live = views()
            .filter_map(|view| view.model.image_attachment())
            .collect();
        let at_once = views()
            .filter(|view| view.images_resyncing)
            .filter_map(|view| view.model.image_attachment())
            .collect();
        if let Some(state) = &mut self.window {
            state.renderer.sweep_images(live, at_once, &referenced);
        }
        referenced
    }

    /// Reattaches the selected terminal to recover its images (VEN-C31). Until the new
    /// attachment's first frame it shows what a reconnect shows, with markers over its images.
    fn resync_terminal_images(&mut self) {
        let Some(socket) = self.terminal.orbit_socket.clone() else {
            return;
        };
        if let Some(message) = self.reset_terminal_interaction() {
            self.send(message);
        }
        self.reset_cursor_animation();
        self.terminal.transport = None;
        self.terminal.orbit_retry.reset();
        self.terminal.retry_suppressed = false;
        self.terminal.model.prepare_reconnect();
        self.terminal.images_resyncing = true;
        self.terminal.last_resize = None;
        self.presentation.invalidate();
        self.start_orbit(socket);
        self.refresh_client_view();
    }

    /// Reattaches another column's terminal to recover its images (VEN-C31).
    fn resync_column_images(&mut self, index: usize) {
        let view = &mut self.column_views[index];
        let Some(socket) = view.orbit_socket.clone() else {
            return;
        };
        view.transport = None;
        view.model.prepare_reconnect();
        view.images_resyncing = true;
        view.retry_suppressed = false;
        view.last_resize = None;
        view.orbit_retry.reset();
        view.connect(&self.transport_wake, socket);
    }

    fn retry_allowed(&self) -> bool {
        retry_is_allowed(
            self.workspace_socket.is_some(),
            self.workspace_model.active_attachment(),
            self.terminal.active_endpoint.as_deref(),
        )
    }

    fn retry_orbit(&mut self, now: Instant) {
        if !self.terminal.orbit_retry.take_due(now) {
            return;
        }
        if self.terminal.transport.is_some() || !self.retry_allowed() {
            self.terminal.orbit_retry.reset();
            return;
        }
        self.terminal.model.prepare_reconnect();
        self.reset_terminal_interaction();
        self.reset_cursor_animation();
        self.terminal.retry_suppressed = false;
        self.terminal.last_resize = None;
        self.presentation.invalidate();
        self.start_orbit(
            self.terminal
                .orbit_socket
                .clone()
                .expect("Orbit retry has an attachment socket"),
        );
        self.refresh_client_view();
    }

    /// Attach each other visible column's live expanded pane and release views no column shows.
    fn reconcile_column_views(&mut self) {
        let selected = self.terminal.active_endpoint.as_deref();
        let wanted = self
            .workspace_model
            .column_attachments()
            .into_iter()
            .filter(|&(_, endpoint, live)| live && Some(endpoint) != selected)
            .map(|(_, endpoint, _)| endpoint.to_vec())
            .collect::<Vec<_>>();
        let before = self.column_views.len();
        self.column_views.retain(|view| {
            view.active_endpoint
                .as_ref()
                .is_some_and(|endpoint| wanted.contains(endpoint))
        });
        let mut changed = before != self.column_views.len();
        for endpoint in wanted {
            if self
                .column_views
                .iter()
                .any(|view| view.active_endpoint.as_ref() == Some(&endpoint))
            {
                continue;
            }
            let socket = PathBuf::from(OsString::from_vec(endpoint.clone()));
            let mut view = TerminalView::new(None);
            view.connect(&self.transport_wake, socket);
            view.active_endpoint = Some(endpoint);
            view.active_endpoint_live = true;
            self.column_views.push(view);
            changed = true;
        }
        if changed {
            self.presentation.invalidate();
        }
        // Every caller may switch the selected endpoint just before, so this frees the images of
        // the terminals either change leaves, even while redraws are withheld (VEN-C31).
        self.sweep_images();
    }

    fn handle_column_transport(&mut self, index: usize, event: TransportEvent) {
        let retryable_busy = managed_busy_is_retryable(self.supervised, &event);
        let retryable_event = retryable_busy || matches!(&event, TransportEvent::RetryableLoss(_));
        let view = &mut self.column_views[index];
        let was_attached = view.model.is_attached();
        let image_attachment = view.model.image_attachment();
        let mut schedule_retry = false;
        let mut image_effect = None;
        match event {
            TransportEvent::Server(ServerMessage::Busy) if retryable_busy => {
                schedule_retry = apply_retryable_loss(
                    &mut view.model,
                    MANAGED_BUSY_RETRY_DETAIL.into(),
                    view.retry_suppressed,
                );
            }
            TransportEvent::Server(message) => {
                if server_failure_suppresses_retry(&message) {
                    view.retry_suppressed = true;
                }
                let result = view.model.apply(message);
                if result.is_ok() {
                    self.workspace_model.record_pane_background(
                        view.active_endpoint.as_deref(),
                        view.model.scene(),
                    );
                }
                match result {
                    Ok(Some(ModelEffect::Clipboard(effect))) => {
                        let host = (&self.events, &self.window);
                        write_clipboard_effect(host, &mut view.model, effect);
                    }
                    Ok(Some(effect)) => image_effect = Some(effect),
                    Ok(None) => {}
                    Err(error) => view.model.mark_lost(error.to_string()),
                }
            }
            TransportEvent::Incompatible { version } => view.model.mark_incompatible(version),
            TransportEvent::InvalidInput(detail) => view.model.set_venus_notice(
                LocalNoticeSource::Input,
                format!("Venus could not encode input: {detail}"),
            ),
            TransportEvent::RetryableLoss(detail) => {
                schedule_retry =
                    apply_retryable_loss(&mut view.model, detail, view.retry_suppressed);
            }
            TransportEvent::Lost(detail) => view.model.mark_lost(detail),
        }
        if retryable_event || view.model.is_terminal() {
            view.transport = None;
            if schedule_retry {
                view.orbit_retry.schedule(Instant::now());
            } else {
                view.orbit_retry.reset();
            }
        }
        let attached = !was_attached && view.model.is_attached();
        if attached {
            view.pin_endpoint();
            view.orbit_retry.reset();
            view.last_resize = None;
            // Orbit forwards focus to applications that request it; this column is unfocused.
            if let Some(transport) = &view.transport
                && let Err(error) = transport.send(ClientMessage::Focus(session::FocusEvent::Lost))
            {
                view.model
                    .set_venus_notice(LocalNoticeSource::Queue, error.to_string());
            }
        }
        // Column frames repaint through the renderer's per-column revisions; the selected
        // terminal's presentation identity, which pairs its input, stays unchanged.
        if attached {
            self.send_resize();
        }
        if let Some(effect) = image_effect {
            self.apply_image_effect(effect);
        }
        // Detach, `Exited`, loss and reconnect end the attachment's images (VEN-C31).
        if self.column_views[index].model.image_attachment() != image_attachment {
            self.sweep_images();
        }
        if self.window.is_some() {
            self.native_requests.redraw = true;
        }
    }

    fn retry_column_views(&mut self, now: Instant) {
        for view in &mut self.column_views {
            if !view.orbit_retry.take_due(now) {
                continue;
            }
            if view.transport.is_some() {
                view.orbit_retry.reset();
                continue;
            }
            view.model.prepare_reconnect();
            view.retry_suppressed = false;
            view.last_resize = None;
            let socket = view
                .orbit_socket
                .clone()
                .expect("a column view has an attachment socket");
            view.connect(&self.transport_wake, socket);
        }
    }

    /// Size every other column's attached terminal to its own column.
    fn send_column_resizes(&mut self) {
        let Some(state) = &self.window else {
            return;
        };
        let metrics = state.renderer.metrics();
        let Some(workspace) = self.workspace_scene() else {
            return;
        };
        let attachments = self.workspace_model.column_attachments();
        for column in &workspace.other_columns {
            let Some(view) = attachments
                .iter()
                .find(|&&(index, _, _)| index == column.index)
                .and_then(|&(_, endpoint, _)| {
                    self.column_views
                        .iter_mut()
                        .find(|view| view.active_endpoint.as_deref() == Some(endpoint))
                })
            else {
                continue;
            };
            let screen = rect_screen(column.terminal);
            #[cfg(feature = "candidate-rune")]
            let screen = if let NativeWindow::Rune(window) = &state.native {
                let layout = window.layout.borrow();
                let Some(slot) = layout.peer(column.index) else {
                    continue;
                };
                rect_screen(slot.viewport)
            } else {
                screen
            };
            let Some(size) = surface_size(screen, metrics) else {
                view.model.set_venus_notice(
                    LocalNoticeSource::Resize,
                    "Window dimensions are outside Orbit's accepted surface range",
                );
                continue;
            };
            if view.last_resize == Some(size) {
                view.model.clear_venus_notice(LocalNoticeSource::Resize);
                continue;
            }
            let Some(transport) = view.transport.as_ref().filter(|_| view.model.is_attached())
            else {
                continue;
            };
            match transport.send(ClientMessage::Resize(size)) {
                Ok(()) => {
                    view.last_resize = Some(size);
                    view.model.clear_venus_notice(LocalNoticeSource::Resize);
                    view.model.clear_venus_notice(LocalNoticeSource::Queue);
                }
                Err(error) => view
                    .model
                    .set_venus_notice(LocalNoticeSource::Queue, error.to_string()),
            }
        }
    }

    /// Drain on an Orbit wake, applying popup workspace changes before terminal events.
    fn drain_transport_events(&mut self, mut native: impl FnMut(&mut Self, NativeRequest)) {
        let events = self
            .terminal
            .transport
            .as_ref()
            .map_or_else(Vec::new, Transport::drain_events);
        // A shown popup that Eon hid before these frames were written stops showing
        // first, and they leave with its attachment (EON-C39).
        let attachment = self.attachments;
        if self
            .workspace_model
            .snapshot()
            .and_then(active_popup)
            .is_some()
            && let Some(workspace) = &self.workspace_transport
        {
            let events = workspace.catch_up();
            self.apply_workspace_events(events);
            // Creation/attachment must happen before testing the captured attachment identity.
            self.apply_native_requests(&mut native);
        }
        if self.attachments == attachment {
            for event in events {
                self.handle_transport(event);
            }
        }
        for index in 0..self.column_views.len() {
            let events = self.column_views[index]
                .transport
                .as_ref()
                .map_or_else(Vec::new, Transport::drain_events);
            for event in events {
                self.handle_column_transport(index, event);
            }
        }
        self.drive_terminal_scroll();
    }

    /// Collect workspace events for the shared lifecycle policy.
    fn drain_workspace_events(&self) -> Vec<WorkspaceEvent> {
        self.workspace_transport
            .as_ref()
            .map_or_else(Vec::new, WorkspaceTransport::drain_events)
    }

    fn confirm_turn_deadline(&self) -> Option<Instant> {
        self.close_prompt
            .as_ref()?
            .confirm_turn_deadline(self.turns)
    }

    #[cfg(feature = "candidate-rune")]
    fn pending_deadline(&self) -> Option<Instant> {
        [self.terminal.input_deadline(), self.confirm_turn_deadline()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Advance before sleep, then wait until the returned deadline or indefinitely on None.
    fn advance_deadlines(&mut self, now: Instant) -> Option<Instant> {
        let deferred = std::mem::replace(&mut self.defer_refresh, true);
        if let Some(result) = self
            .link_opener
            .as_mut()
            .and_then(|opener| opener.poll(now))
        {
            self.link_opener = None;
            self.links.show_notice(
                result.unwrap_or_else(|error| error),
                result.is_ok(),
                now,
                self.workspace_model.notice_serial(),
            );
            self.refresh_client_view();
        }
        if self.links.expire_notice(now) {
            self.refresh_client_view();
        }
        self.retry_orbit(now);
        self.retry_column_views(now);
        // Items Eon leaves out of the bar are never read and never wake Venus.
        let shown = |item| self.bar_items.contains(&item);
        let (show_clock, show_cpu, show_ram, show_disk, show_gpu) = (
            shown(BarItem::Clock),
            shown(BarItem::Cpu),
            shown(BarItem::Ram),
            shown(BarItem::Disk),
            shown(BarItem::Gpu),
        );
        if self.workspace_model.snapshot().is_some()
            && show_clock
            && self.next_clock.is_none_or(|due| now >= due)
        {
            let reading = read_local_clock();
            self.next_clock = Some(now + reading.as_ref().map_or(MINUTE, |(_, wait)| *wait));
            let clock = reading.map(|(clock, _)| clock);
            if clock != self.clock {
                // Showing or losing the clock gives or takes its room in the shortcut hints.
                let room = clock.is_some() != self.clock.is_some();
                self.clock = clock;
                self.workspace_update |= LAYOUT_WORKSPACE;
                if room {
                    self.presentation.content_changed();
                }
                self.refresh_client_view();
            }
        }
        if self.workspace_model.snapshot().is_some()
            && (show_cpu || show_ram)
            && self.next_reading.is_none_or(|due| now >= due)
        {
            self.next_reading = Some(now + READING_INTERVAL);
            // After a failed read or an event-loop stall, the next reading starts over.
            let cpu = self.cpu_readings.push(
                now,
                show_cpu.then(CpuTimes::read).flatten(),
                READING_INTERVAL * 3 / 2,
                self.load_levels,
            );
            let ram = show_ram
                .then(RamUse::read)
                .flatten()
                .map(|ram| ram.rated(self.load_levels));
            if cpu != self.cpu || ram != self.ram {
                self.cpu = cpu;
                self.ram = ram;
                self.workspace_update |= LAYOUT_WORKSPACE;
                self.refresh_client_view();
            }
        }
        if self.workspace_model.snapshot().is_some()
            && show_disk
            && self.disk_path.is_some()
            && self.next_disk.is_none_or(|due| now >= due)
        {
            self.next_disk = Some(now + DISK_INTERVAL);
            if !self.disk_reading {
                self.read_disk();
            }
        }
        if gpu_reading_due(
            self.workspace_model.snapshot().is_some() && cfg!(target_os = "linux") && show_gpu,
            self.window_occluded,
            &mut self.next_gpu,
            now,
        ) {
            // Only sysfs/cache are polled here; the shared query gate owns driver cadence.
            if self.gpu_reading {
                // A hung driver child cannot leave an old reading visible or start another child.
                if self.gpu.take().is_some() {
                    self.workspace_update |= LAYOUT_WORKSPACE;
                    self.refresh_client_view();
                }
            } else {
                self.read_gpu();
            }
        }
        if self.next_age.is_some_and(|due| now >= due) {
            self.workspace_update |= LAYOUT_WORKSPACE;
            self.presentation.content_changed();
            self.refresh_client_view();
        }
        if self.next_dialog_age.is_some_and(|due| now >= due) {
            self.dialog = None;
            self.presentation.content_changed();
            self.refresh_client_view();
        }
        self.drive_selection_autoscroll(now);
        if self.terminal.terminal_scroll.retry_preview(now) {
            self.drive_terminal_scroll();
        }
        let blinking = std::iter::once(&self.terminal)
            .chain(&self.column_views)
            .filter_map(|view| view.model.current_scene())
            .any(Scene::has_blinking_content);
        if update_blink(blinking, &mut self.blink_visible, &mut self.next_blink, now)
            && self.window.is_some()
        {
            self.native_requests.redraw = true;
        }
        let spinning = !self.window_occluded
            && self
                .window
                .as_ref()
                .is_some_and(|state| state.renderer.spinning());
        if update_spinner(spinning, &mut self.next_spinner, now)
            && let Some(state) = &mut self.window
        {
            state.renderer.turn_spinners();
            self.native_requests.redraw = true;
        }
        // A pending image entry's marker comes due without any other change (VEN-C31).
        let next_marker = self
            .window
            .as_ref()
            .and_then(|state| state.renderer.next_marker_deadline());
        if next_marker.is_some_and(|due| now >= due && self.marker_wake != Some(due))
            && self.window.is_some()
        {
            self.marker_wake = next_marker;
            self.native_requests.redraw = true;
        }
        let animation_active = self.window.as_ref().is_some_and(|state| {
            !state.native.is_rune() && state.renderer.cursor_animation_active()
        });
        if update_animation_deadline(
            animation_active,
            cursor_animation_allowed(self.window_focused, self.window_occluded),
            &mut self.next_animation,
            now,
        ) && self.window.is_some()
        {
            self.native_requests.redraw = true;
        }
        self.prepare_workspace();
        let quota_deadline = self
            .workspace
            .as_ref()
            .filter(|scene| !scene.quotas.is_empty())
            .and_then(|scene| {
                let local = local_now();
                if self
                    .workspace_model
                    .quota_pace()
                    .time_changed(local.as_ref())
                {
                    self.workspace_update |= LAYOUT_WORKSPACE;
                    self.refresh_pending = true;
                }
                now.checked_add(scene.quota_reset_wait(local.as_ref()?)?)
            });
        self.defer_refresh = deferred;
        self.settle_client_view();
        [
            self.next_blink,
            self.next_spinner,
            self.next_animation,
            self.next_clock,
            self.next_age,
            quota_deadline,
            self.next_dialog_age,
            self.confirm_turn_deadline(),
            self.next_reading,
            self.next_disk,
            self.next_gpu,
            next_marker.filter(|due| *due > now),
            self.terminal.input_deadline(),
            self.terminal.orbit_retry.deadline,
            self.column_views
                .iter()
                .filter_map(|view| view.orbit_retry.deadline)
                .min(),
            // winit may suppress output-enter wakeups. Poll only until
            // this window completes its initial native size admission.
            (self.initial_scale_pending && self.window.is_some())
                .then_some(now + ANIMATION_FRAME_INTERVAL),
            self.link_opener
                .as_ref()
                .map(|_| now + Duration::from_millis(50)),
            self.links.notice_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn apply_workspace_events(&mut self, events: Vec<WorkspaceEvent>) {
        for event in events {
            // A close that stopped the last terminal ended the
            // generation; exit as on control loss.
            if matches!(
                event,
                WorkspaceEvent::Response(eon_workspace_protocol::v51::Response::Ended(_))
            ) {
                self.presentation.popup_close = None;
                self.native_requests.exit = true;
                return;
            }
            self.handle_workspace(event);
        }
        if self.window.is_none() {
            if self.workspace_model.snapshot().is_some() {
                self.native_requests.resume = true;
            } else if let Some(notice) = self.workspace_model.notice() {
                self.fatal_error = Some(notice.to_owned());
                self.native_requests.exit = true;
            }
        }
    }

    fn handle_workspace(&mut self, event: WorkspaceEvent) {
        bench_trace("workspace_apply", "");
        let Some(event) = diagnose(event, |detail| report(detail)) else {
            return;
        };
        let event = match event {
            WorkspaceEvent::PopupClosed(seq) => {
                if self.presentation.terminal_presented && !self.workspace_model.unavailable() {
                    self.presentation.popup_close = Some(PopupClose::Waiting(Some(seq), None));
                }
                return;
            }
            WorkspaceEvent::PopupCloseInspected(seq) => {
                self.finish_popup_close(Some(seq));
                return;
            }
            WorkspaceEvent::NoWorker { detail } => WorkspaceEvent::Unavailable {
                notice: no_worker_notice(self.workspace_model.snapshot()),
                detail: Some(detail),
            },
            event => event,
        };
        if event == WorkspaceEvent::Slow {
            // Only the notice changes; a pending quit or jump waits for the answer (VEN-C8).
            // As below, the view waits for the window and its initial scale.
            if self.workspace_model.mark_slow()
                && self.window.is_some()
                && !self.initial_scale_pending
            {
                self.refresh_client_view();
            }
            return;
        }
        let ask = PendingClose::on_workspace(&mut self.pending_close, &event);
        let quit = self
            .quit
            .on_workspace(self.workspace_model.snapshot(), &event);
        if let WorkspaceEvent::AnswersLostThrough(through) = event {
            self.pending_picker
                .take_if(|p| p.ticket.is_some_and(|t| t <= through));
            self.pending_pane.take_if(|p| p.ticket <= through);
            let renewed = self.workspace_model.renew_notice();
            let lost = self
                .attention_jump
                .as_ref()
                .map(|j| j.ticket)
                .filter(|&t| t <= through);
            if let Some(ticket) = lost {
                self.settle_attention_jump(Some((ticket, false)));
            }
            if lost.is_some() || renewed {
                self.refresh_client_view();
            }
            return;
        }
        if let WorkspaceEvent::Answered {
            ticket,
            accepted,
            popup,
        } = event
        {
            self.answer_picker(ticket, popup);
            self.settle_pane_action(Some((ticket, accepted)));
            // A refused action's notice is new even when it repeats a poll's or an earlier one.
            // Runtime's question about a Stack close refuses nothing: it opens the prompt.
            let renewed = ask.is_none() && !accepted && self.workspace_model.renew_notice();
            if let Some((scope, changed)) = ask {
                self.ask_stack_close(scope, changed);
            }
            if self.attention_jump.is_some() {
                self.settle_attention_jump(Some((ticket, accepted)));
                self.refresh_client_view();
            } else if renewed {
                self.refresh_client_view();
            }
            return;
        }
        let current = self.workspace_model.snapshot();
        let next = match &event {
            WorkspaceEvent::Response(eon_workspace_protocol::v51::Response::Snapshot(next)) => {
                Some(next)
            }
            WorkspaceEvent::Unavailable { .. }
            | WorkspaceEvent::Response(WorkspaceResponse::Failure(_)) => {
                self.presentation.popup_close = None;
                None
            }
            _ => None,
        };
        if self.pending_picker.as_ref().is_some_and(|pending| {
            next.is_some_and(|snapshot| !pending.in_scope(snapshot))
                || matches!(event, WorkspaceEvent::Unavailable { .. })
        }) {
            self.pending_picker = None;
        }
        let received_snapshot = next.is_some();
        let snapshot_changed = received_snapshot && current != next;
        let changes = current.zip(next).filter(|(before, after)| before != after);
        let (metadata_only, quota_changed, badge_only, labels_only, sidebar_toggled, lock_changed) =
            changes
                .map(|(before, after)| {
                    let lock = before.input_locked != after.input_locked
                        || before.input_lock != after.input_lock;
                    let comparable = if lock {
                        Cow::Owned(Snapshot {
                            input_locked: before.input_locked,
                            input_lock: before.input_lock.clone(),
                            ..after.clone()
                        })
                    } else {
                        Cow::Borrowed(after)
                    };
                    let attention = attention_only_change(before, &comparable);
                    let (quota, quota_only) = quota_change(before, &comparable);
                    (
                        attention || quota_only || lock && before == comparable.as_ref(),
                        quota,
                        attention && before.tabs == after.tabs,
                        labels_only_change(before, &comparable),
                        before.sidebar != after.sidebar,
                        lock,
                    )
                })
                .unwrap_or_default();
        let running_toggled = changes
            .is_some_and(|(before, after)| before.running.is_some() != after.running.is_some());
        let dialog_changed = self.dialog_open()
            && changes.is_some_and(|(before, after)| self.dialog_snapshot_changed(before, after));
        let focus_lost = changes.is_some_and(|(before, after)| {
            workspace_focus_lost(self.workspace_focus, before, after)
        });
        let inbox_index = current
            .and_then(|snapshot| self.attention_inbox.index(snapshot))
            .unwrap_or(0);
        let unavailable = matches!(&event, WorkspaceEvent::Unavailable { .. });
        let quota_expired = unavailable && self.workspace_model.snapshot().is_some_and(has_quota);
        if let Some((before, after)) = changes {
            let old = active_popup(before).map(|popup| &popup.id);
            let shown = active_popup(after).map(|popup| &popup.id);
            let tab = after.tabs.iter().find(|tab| tab.id == after.active_tab);
            let retained = tab.is_some_and(|tab| tab.popups.iter().any(|p| Some(&p.id) == old));
            let switched = old != shown && shown.is_some() && (old.is_none() || retained);
            if switched
                || before.generation != after.generation
                || before.workspace != after.workspace
                || before.active_workspace != after.active_workspace
                || before.active_tab != after.active_tab
                || before.entries != after.entries
                || lock_changed
            {
                self.presentation.popup_close = None;
            } else if old != shown && self.presentation.terminal_presented {
                let close = if tab.is_some_and(|tab| tab.pending) {
                    PopupClose::Waiting(None, None)
                } else {
                    PopupClose::Ready
                };
                self.presentation.popup_close.get_or_insert(close);
            }
        }
        let (view_changed, workspace_changed) = match event {
            WorkspaceEvent::Response(eon_workspace_protocol::v51::Response::Failure(failure))
                if failure.code == "stop-incomplete" =>
            {
                let notice = stop_incomplete_notice(
                    self.workspace_model
                        .snapshot()
                        .map_or(&[], |snapshot| &snapshot.entries),
                    self.input_locked(),
                );
                (self.workspace_model.stop_incomplete(notice), false)
            }
            WorkspaceEvent::Response(response) => self.workspace_model.apply(response),
            WorkspaceEvent::Unavailable { notice, detail } => {
                let changed = self.workspace_model.mark_unavailable(notice, false);
                // Operating-system text goes to the diagnostics, once per new notice.
                if changed && let Some(detail) = detail {
                    report(detail);
                }
                (changed, false)
            }
            WorkspaceEvent::Answered { .. }
            | WorkspaceEvent::AnswersLostThrough(_)
            | WorkspaceEvent::Slow
            | WorkspaceEvent::Degraded { .. }
            | WorkspaceEvent::NoWorker { .. }
            | WorkspaceEvent::PopupClosed(..)
            | WorkspaceEvent::PopupCloseInspected(_) => {
                unreachable!("workspace notifications return above")
            }
        };
        if self.input_locked() {
            self.paste_target = None;
        }
        if dialog_changed {
            self.dialog = None;
            self.presentation.invalidate();
            if self.attention_inbox.open
                && !self.window_menu.open
                && let Some(snapshot) = self.workspace_model.snapshot()
            {
                self.attention_inbox.reconcile(snapshot, inbox_index);
                self.attention_inbox.reveal = true;
            }
        }
        // Accepted selection or layout changes end zoom; covering popups leave its target intact.
        if self.zoom.is_some() && !self.zoomed() {
            self.zoom = None;
        }
        if self.window.is_none() || self.initial_scale_pending {
            if snapshot_changed && (view_changed || running_toggled) {
                self.workspace_update |= REVEAL_SELECTION;
            }
            if self.workspace_update & LAYOUT_WORKSPACE != 0 || dialog_changed {
                self.refresh_client_view();
            }
            self.close_stale_prompt(unavailable);
            return;
        }
        if unavailable && quota_expired {
            self.workspace_update |= LAYOUT_WORKSPACE;
            self.presentation.invalidate();
        }
        // Showing or hiding the sidebar moves every column, as the hints and zoom toggles do.
        if sidebar_toggled {
            self.cancel_pointer_sequence();
        }
        if workspace_changed {
            self.cancel_terminal_scroll();
            self.workspace_update |= REVEAL_SELECTION;
            self.presentation.invalidate();
            let attachment = self.workspace_model.active_attachment();
            let popup_visible = self
                .workspace_model
                .snapshot()
                .and_then(active_popup)
                .is_some();
            if attachment
                != self
                    .terminal
                    .active_endpoint
                    .as_deref()
                    .map(|endpoint| (endpoint, self.terminal.active_endpoint_live))
            {
                let (endpoint, live) = attachment.map_or((None, false), |(endpoint, live)| {
                    (Some(endpoint.to_vec()), live)
                });
                self.set_orbit_attachment(endpoint, live);
                // A pending row jump decides focus itself, below.
                if popup_visible && self.attention_jump.is_none() {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
            }
            self.reconcile_column_views();
            self.workspace_update |= RESIZE_WORKSPACE;
        } else if snapshot_changed && (view_changed || running_toggled) {
            self.workspace_update |= ANCHOR_SIDEBAR;
            // Bar and sidebar controls wait for repaint; metadata never moves terminal links.
            if !running_toggled && (labels_only || badge_only || metadata_only) {
                self.presentation.content_changed();
                if quota_changed
                    || lock_changed
                    || !labels_only
                        && !badge_only
                        && self
                            .workspace_scene()
                            .is_some_and(|scene| scene.sidebar().is_some())
                {
                    self.presentation.unpublish();
                }
            } else {
                self.presentation.invalidate();
                // Showing or hiding the sidebar resizes the columns; other refreshes leave
                // every size as it was, so nothing is sent.
                self.workspace_update |= RESIZE_WORKSPACE;
            }
        }
        self.close_stale_prompt(unavailable);
        if focus_lost {
            self.change_workspace_focus(WorkspaceFocus::Terminal, true, false);
        }
        if received_snapshot {
            self.settle_pane_action(None);
            self.settle_attention_jump(None);
            self.finish_popup_close(None);
        } else if unavailable {
            self.pending_pane = None;
        }
        if view_changed || running_toggled || dialog_changed {
            self.refresh_client_view();
        }
        self.take_quit_step(quit);
    }

    /// Closes the prompt with its target or the workspace connection. Closing it refreshes the
    /// view, so it runs once the scene's texts are measured.
    fn close_stale_prompt(&mut self, unavailable: bool) {
        if self.close_prompt.as_ref().is_some_and(|prompt| {
            unavailable
                || !self
                    .workspace_model
                    .snapshot()
                    .is_some_and(|snapshot| prompt.names_live_target(snapshot))
        }) {
            self.change_dialog(|app| app.close_prompt = None);
        }
    }

    fn send_workspace(&mut self, action: CommonAction) -> bool {
        if !self.presentation.has_presented_geometry() {
            bench_trace("input_rejected", "unpublished-workspace-geometry");
            return false;
        }
        self.queue_workspace(WorkspaceAction::Workspace(action))
    }

    fn activate_workspace_header(&mut self, control: WorkspaceHeaderControl) {
        let Some(snapshot) = self.workspace_model.snapshot() else {
            return;
        };
        match workspace_header_action(control, &snapshot.active_tab) {
            WorkspaceHeaderAction::Workspace(action) => {
                self.request_workspace(WorkspaceAction::Workspace(action));
            }
            WorkspaceHeaderAction::ToggleWindowMenu => self.set_window_menu(!self.window_menu.open),
            WorkspaceHeaderAction::ToggleShortcuts => {
                self.set_shortcut_viewer(!self.shortcut_viewer.open);
            }
        }
    }

    /// Whether Venus lets a column request for the active tab reach Eon.
    fn fits_another_column(&self) -> bool {
        let (Some(state), Some(snapshot), Some(scene)) = (
            &self.window,
            self.workspace_model.snapshot(),
            self.workspace_scene(),
        ) else {
            return false;
        };
        let window = state.renderer.size();
        snapshot
            .tabs
            .iter()
            .find(|tab| tab.id == snapshot.active_tab)
            .is_some_and(|tab| {
                admits_column(
                    PhysicalSize::new(
                        scene.content_width(window.width as f32) as u32,
                        window.height,
                    ),
                    tab.columns.len(),
                    state.renderer.metrics(),
                )
            })
    }

    /// Queues a presented action, unless it would close the final tab while the warning is
    /// on: then the close prompt holds it, and nothing is queued yet.
    fn request_workspace(&mut self, action: WorkspaceAction) -> bool {
        self.forget_pending();
        if !self.presentation.has_presented_geometry() {
            bench_trace("input_rejected", "unpublished-request-geometry");
            return false;
        }
        self.request_workspace_action(action)
    }

    fn request_workspace_action(&mut self, action: WorkspaceAction) -> bool {
        if self.warning_close_last_tab
            && let Some(tab) = self
                .workspace_model
                .snapshot()
                .and_then(|snapshot| final_close_tab(snapshot, &action))
        {
            self.change_dialog(|app| {
                app.close_prompt = Some(ClosePrompt::new(PromptTarget::CloseTab { tab, action }))
            });
            return false;
        }
        self.queue_workspace(action)
    }

    fn queue_workspace(&mut self, action: WorkspaceAction) -> bool {
        self.queue_workspace_ticket(action).is_some()
    }

    /// Queues `action`, returning the ticket its answer carries.
    fn queue_workspace_ticket(&mut self, action: impl Into<Outgoing>) -> Option<u64> {
        self.forget_pending();
        let transport = self.workspace_transport.as_ref()?;
        bench_trace("workspace_queue", "attempt");
        match transport.send(action) {
            Ok(ticket) => {
                bench_trace("workspace_queued", ticket);
                Some(ticket)
            }
            Err(error) => {
                let quota_expired = self.workspace_model.snapshot().is_some_and(has_quota);
                if refuse_queued(&mut self.workspace_model, error) {
                    if quota_expired {
                        self.workspace_update |= LAYOUT_WORKSPACE;
                        self.presentation.invalidate();
                    }
                    self.refresh_client_view();
                }
                None
            }
        }
    }

    fn stop_other_window(&mut self, action: WindowMenuAction) {
        let Some(snapshot) = self.workspace_model.snapshot().cloned() else {
            return;
        };
        if let Err(failure) = peer_quit_id(&snapshot, &action) {
            self.terminal
                .model
                .set_venus_notice(LocalNoticeSource::Input, failure);
            self.refresh_client_view();
            return;
        }
        let Some(executable) = self.new_window_executable.clone() else {
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Input,
                "Cannot quit another window: no Eon executable was supplied.",
            );
            self.refresh_client_view();
            return;
        };
        let events = self.events.clone();
        if let Err(error) = thread::Builder::new()
            .name("venus-quit-eon-window".into())
            .spawn(move || {
                if let Err(failure) = stop_other_window(&executable, &snapshot, &action) {
                    events.send(UserEvent::WindowCommandFailed(failure));
                }
            })
        {
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Input,
                format!("Cannot start window Quit: {error}"),
            );
            self.refresh_client_view();
        }
    }

    fn open_new_window(&mut self) {
        let Some(executable) = self.new_window_executable.clone() else {
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Input,
                "Cannot open a new Eon window: no Eon executable was supplied.",
            );
            self.refresh_client_view();
            return;
        };
        let events = self.events.clone();
        let result = thread::Builder::new()
            .name("venus-new-eon-window".into())
            .spawn(move || {
                if let Err(failure) = run_new_window(&executable) {
                    events.send(UserEvent::WindowCommandFailed(failure));
                }
            });
        if let Err(error) = result {
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Input,
                format!("Cannot start a new Eon window request: {error}"),
            );
            self.refresh_client_view();
        }
    }

    /// Reads the disk on its own thread, so a slow or hung filesystem never freezes the window;
    /// the reading arrives as `UserEvent::Disk`. A thread that cannot start shows no label.
    fn read_disk(&mut self) {
        let Some(path) = self.disk_path.clone() else {
            return;
        };
        let events = self.events.clone();
        let result = thread::Builder::new()
            .name("venus-disk-reading".into())
            .spawn(move || {
                events.send(UserEvent::Disk(DiskUse::read(&path)));
            });
        self.disk_reading = result.is_ok();
        if result.is_err() {
            self.show_disk(None);
        }
    }

    fn read_gpu(&mut self) {
        let events = self.events.clone();
        let interval = self.gpu_interval;
        self.gpu_reading = thread::Builder::new()
            .name("venus-gpu-reading".into())
            .spawn(move || {
                events.send(UserEvent::Gpu(GpuUse::read(interval)));
            })
            .is_ok();
        if !self.gpu_reading && self.gpu.take().is_some() {
            self.workspace_update |= LAYOUT_WORKSPACE;
            self.refresh_client_view();
        }
    }

    fn show_disk(&mut self, disk: Option<DiskUse>) {
        let disk = disk.map(|disk| disk.rated(self.load_levels));
        if disk != self.disk {
            self.disk = disk;
            self.workspace_update |= LAYOUT_WORKSPACE;
            self.refresh_client_view();
        }
    }

    fn finish_popup_close(&mut self, refresh: Option<u64>) {
        let attached = self.workspace_model.active_attachment().is_some();
        let close = &mut self.presentation.popup_close;
        let waiting = |close: &mut PopupClose| {
            matches!(close, PopupClose::Waiting(seq, _) if *seq == refresh)
                && (refresh.is_some() || attached)
        };
        let Some(PopupClose::Waiting(_, entry)) = close.take_if(waiting) else {
            return;
        };
        self.presentation.popup_close =
            (!self.presentation.terminal_presented).then_some(PopupClose::Ready);
        let focused = attached && self.terminal_has_focus();
        if let Some(entry) = entry
            && let Some(snapshot) = self.workspace_model.snapshot()
            && let Some(action) = invoke_popup(snapshot, &entry, focused)
        {
            self.presentation.popup_close = None;
            self.popup_key(action, None, true);
        }
    }

    fn popup_key(&mut self, action: WorkspaceAction, pending: Option<PendingPicker>, closed: bool) {
        let Some(snapshot) = self.workspace_model.snapshot() else {
            return;
        };
        let WorkspaceAction::InvokePopup {
            tab, entry, intent, ..
        } = &action
        else {
            return;
        };
        let picker = entry == shortcuts::WORKSPACES_ENTRY;
        if picker
            && let Some(mut pending) = pending
            && pending.in_scope(snapshot)
            && self.terminal_has_focus()
        {
            if pending.ticket.is_some() {
                pending.confirm = true;
                self.pending_picker = Some(pending);
                return;
            }
            if *intent == InvokeIntent::Toggle {
                // The opening reply supplied this target even if its first frame is pending.
                self.queue_workspace(action);
                return;
            }
        }
        if !closed && !self.workspace_key_admitted(picker) {
            return;
        }
        let pending = picker.then(|| PendingPicker {
            workspace: snapshot.workspace.clone(),
            tab: tab.clone(),
            ticket: None,
            instance: active_popup(snapshot)
                .filter(|popup| popup.entry == *entry && *intent == InvokeIntent::Toggle)
                .map(|popup| popup.id.clone()),
            confirm: false,
        });
        if let Some(ticket) = self.queue_workspace_ticket(action) {
            self.set_workspace_focus(WorkspaceFocus::Terminal);
            self.pending_picker = pending.map(|mut pending| {
                pending.ticket = Some(ticket);
                pending
            });
        }
    }

    fn answer_picker(&mut self, ticket: u64, popup: Option<(String, PopupTarget)>) {
        let Some(mut pending) = self
            .pending_picker
            .take_if(|pending| pending.ticket == Some(ticket))
        else {
            return;
        };
        let Some((workspace, target)) = popup else {
            return;
        };
        if pending.workspace != workspace
            || pending.tab != target.tab
            || pending.instance.as_ref() == Some(&target.instance)
            || !self.terminal_has_focus()
            || !self.workspace_model.snapshot().is_some_and(|snapshot| {
                pending.in_scope(snapshot)
                    && active_popup(snapshot).is_some_and(|popup| {
                        popup.entry == shortcuts::WORKSPACES_ENTRY && popup.id == target.instance
                    })
            })
        {
            return;
        }
        if pending.confirm {
            self.queue_workspace(WorkspaceAction::InvokePopup {
                tab: target.tab,
                entry: shortcuts::WORKSPACES_ENTRY.into(),
                expected_instance: Some(target.instance),
                intent: InvokeIntent::Toggle,
            });
        } else {
            pending.ticket = None;
            pending.instance = Some(target.instance);
            self.pending_picker = Some(pending);
        }
    }

    fn workspace_key_admitted(&self, needs_geometry: bool) -> bool {
        self.presentation.has_presented_geometry()
            || !needs_geometry
                && self.window_focused
                && !self.window_occluded
                && !self.initial_scale_pending
                && !self.workspace_model.unavailable()
                && self.render_notice.is_none()
                && self.window.as_ref().is_some_and(|state| {
                    #[cfg(feature = "candidate-rune")]
                    if let NativeWindow::Rune(window) = &state.native
                        && (!window.output.get() || window.withdrawn.get() || window.covered.get())
                    {
                        return false;
                    }
                    !state.renderer.device_lost()
                })
    }

    fn handle_workspace_key(
        &mut self,
        event: &ShortcutKey,
        pending_picker: Option<PendingPicker>,
        popup_close: Option<PopupClose>,
    ) -> bool {
        let Some(snapshot) = self.workspace_model.snapshot() else {
            return false;
        };
        let focus = self.workspace_focus;
        let code = match event.physical_key {
            PhysicalKey::Code(code) => code,
            PhysicalKey::Unidentified(_) => {
                return focus != WorkspaceFocus::Terminal || self.attention_jump.is_some();
            }
        };
        let modifiers = self.input.modifiers();
        let fixed = native_key_shortcut(event.physical_key, modifiers, &snapshot.entries)
            .filter(|shortcut| !snapshot.released_shortcuts.includes(shortcut.action));
        let has_terminal = self.workspace_model.active_attachment().is_some();
        let cycles_focus =
            fixed.is_some_and(|shortcut| shortcut.action == NativeShortcutAction::CycleFocus);
        let opens_window =
            fixed.is_some_and(|shortcut| shortcut.action == NativeShortcutAction::NewWindow);
        let quits = fixed.is_some_and(|shortcut| {
            shortcut.action == NativeShortcutAction::Quit
                && shortcut.bound(snapshot.sidebar, snapshot.running.is_some())
        });
        let toggles_hints =
            fixed.is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ToggleHints);
        let toggles_zoom =
            fixed.is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ToggleZoom);
        // A bound Alt+W remains an Eon chord when there is no pane to close.
        let closes_pane =
            fixed.is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ClosePane);
        let returns_to_terminal = fixed
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ReturnToTerminal)
            && focus != WorkspaceFocus::Terminal;
        let active_tab = snapshot
            .tabs
            .iter()
            .find(|tab| tab.id == snapshot.active_tab);
        let position = if snapshot.input_locked {
            None
        } else {
            position_key_action(code, modifiers, snapshot, self.number_keys)
        };
        let positional = position.is_some();
        let action = if snapshot.input_locked {
            None
        } else {
            position.unwrap_or_else(|| {
                popup_shortcut(
                    code,
                    modifiers,
                    snapshot,
                    has_terminal && self.terminal_has_focus(),
                )
                .or_else(|| {
                    let selected_pane = active_tab.and_then(|tab| tab.selected_pane.as_deref());
                    workspace_shortcut(
                        code,
                        modifiers,
                        &snapshot.entries,
                        &snapshot.active_tab,
                        selected_pane,
                        snapshot.sidebar,
                        snapshot.released_shortcuts,
                    )
                })
            })
        };
        let opens_column = match &action {
            Some(WorkspaceAction::CreateColumn) => true,
            Some(WorkspaceAction::MovePaneSideways(side)) => {
                active_tab.is_some_and(|tab| sideways_move_opens_column(tab, *side))
            }
            _ => false,
        };
        let has_panes = active_popup(snapshot).is_none()
            && active_tab.is_some_and(|tab| !tab.columns.is_empty());
        let workspace_shortcut = returns_to_terminal
            || !snapshot.input_locked
                && (opens_window
                    || quits
                    || toggles_hints
                    || toggles_zoom
                    || cycles_focus
                    || positional
                    || closes_pane
                    || action.is_some());
        if self.input.consumes_shortcut(
            event.physical_key,
            event.state,
            event.repeat,
            workspace_shortcut || self.projected_focus().is_none(),
        ) {
            if event.state == ElementState::Pressed && workspace_shortcut {
                if opens_window && !event.repeat {
                    self.open_new_window();
                } else if quits && !event.repeat {
                    if self.workspace_key_admitted(false) {
                        self.begin_quit();
                    }
                } else if toggles_hints && !event.repeat {
                    self.toggle_hints();
                } else if toggles_zoom && !event.repeat {
                    self.toggle_zoom();
                } else if cycles_focus && !event.repeat {
                    // F6 visits the sidebar only while it shows rows to focus, returning to the
                    // row it last focused while that row remains.
                    let row = self.workspace_scene().and_then(|scene| {
                        self.sidebar_row
                            .as_deref()
                            .and_then(|row| scene.sidebar_row(row))
                            .or_else(|| scene.sidebar_rows().first())
                            .map(|row| row.target.clone())
                    });
                    match (cycle_focus(focus, row.is_some(), has_panes), row) {
                        (WorkspaceFocus::Sidebar, Some(row)) => self.focus_sidebar_row(row),
                        (next, _) => self.set_workspace_focus(next),
                    }
                } else if returns_to_terminal {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                } else if let Some(action) = action
                    .filter(|action| sends_workspace_shortcut(action, event.state, event.repeat))
                {
                    if let WorkspaceAction::InvokePopup { entry, .. } = &action {
                        if let Some(PopupClose::Waiting(seq, _)) = popup_close {
                            self.presentation.popup_close =
                                Some(PopupClose::Waiting(seq, Some(entry.clone())));
                        } else {
                            self.popup_key(action, pending_picker, popup_close.is_some());
                        }
                        return true;
                    }
                    if !self.workspace_key_admitted(matches!(
                        action,
                        WorkspaceAction::CreateColumn | WorkspaceAction::MovePaneSideways(_)
                    )) {
                        return true;
                    }
                    if opens_column && !self.fits_another_column() {
                        if self.workspace_model.reject_action(format!(
                            "No room for another column: each needs at least \
                             {MIN_COLUMN_CELLS} terminal columns."
                        )) {
                            self.refresh_client_view();
                        }
                        return true;
                    }
                    self.request_workspace_action(action);
                }
            }
            return true;
        }
        match self.projected_focus() {
            None => return true,
            Some(WorkspaceFocus::Terminal) => return false,
            Some(_) => {}
        }
        if event.state == ElementState::Pressed {
            let hide_sidebar = WorkspaceFocus::HeadingAction(HeadingAction::HideSidebar);
            if !event.repeat
                && code == KeyCode::Tab
                && (focus == WorkspaceFocus::Sidebar || focus == hide_sidebar)
                && (modifiers == session::Modifiers::empty()
                    || modifiers == session::Modifiers::SHIFT)
            {
                // The sidebar's two stops: its rows and its Hide button.
                if focus == WorkspaceFocus::Sidebar {
                    self.heading_button(HeadingAction::HideSidebar, false);
                } else {
                    self.focus_sidebar_rows();
                }
                return true;
            }
            if !event.repeat
                && code == KeyCode::Tab
                && matches!(
                    focus,
                    WorkspaceFocus::Panes
                        | WorkspaceFocus::PaneAction(_)
                        | WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(_))
                )
                && (modifiers == session::Modifiers::empty()
                    || modifiers == session::Modifiers::SHIFT)
            {
                // The selected pane's buttons while they fit, then its Stack's Close while it
                // shows. With neither, the key is still taken and focus rests on the title.
                if let Some(scene) = self.workspace_scene() {
                    let pane = scene
                        .panes
                        .iter()
                        .find(|pane| pane.selected && pane.actions.is_some());
                    let stack = scene.selected_column;
                    self.set_workspace_focus(cycle_pane_focus(
                        focus,
                        modifiers == session::Modifiers::SHIFT,
                        pane.is_some(),
                        pane.is_some_and(|pane| pane.zoom_enabled),
                        scene
                            .heading_action(HeadingAction::CloseStack(stack))
                            .map(|_| stack),
                    ));
                }
                return true;
            }
            if !event.repeat
                && code == KeyCode::Tab
                && (modifiers == session::Modifiers::empty()
                    || modifiers == session::Modifiers::SHIFT)
                && let Some(next) = {
                    let scene = self.workspace_scene();
                    let shows = |control| {
                        scene
                            .as_ref()
                            .is_some_and(|scene| scene.has_control(control))
                    };
                    cycle_header_focus(
                        focus,
                        modifiers == session::Modifiers::SHIFT,
                        shows(WorkspaceHeaderControl::Shortcuts),
                        shows(WorkspaceHeaderControl::WindowMenu),
                    )
                }
            {
                self.set_workspace_focus(next);
                return true;
            }
            if !event.repeat
                && matches!(code, KeyCode::Enter | KeyCode::Space)
                && modifiers == session::Modifiers::empty()
            {
                if matches!(
                    focus,
                    WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
                        | WorkspaceFocus::Header(WorkspaceHeaderControl::CloseTab)
                ) {
                    let _ =
                        self.input
                            .consumes_shortcut(event.physical_key, event.state, false, true);
                }
                if matches!(
                    focus,
                    WorkspaceFocus::PaneAction(_) | WorkspaceFocus::HeadingAction(_)
                ) && !self.heading_keys_admitted()
                {
                    return true;
                }
                if let WorkspaceFocus::PaneAction(action) = focus {
                    if let Some(id) = self.workspace_scene().and_then(|scene| {
                        scene
                            .panes
                            .iter()
                            .find(|pane| pane.selected)
                            .map(|pane| pane.id.clone())
                    }) {
                        self.pane_button(&id, action, true);
                    }
                    return true;
                }
                if let WorkspaceFocus::Header(control) = focus {
                    self.activate_workspace_header(control);
                    return true;
                }
                if let WorkspaceFocus::HeadingAction(action) = focus {
                    self.heading_button(action, true);
                    return true;
                }
                if focus == WorkspaceFocus::Sidebar
                    && let Some(row) = self.sidebar_row.clone()
                {
                    self.activate_sidebar_row(&row);
                    return true;
                }
            }
            if focus == hide_sidebar
                && matches!(
                    fixed.map(|shortcut| shortcut.action),
                    Some(NativeShortcutAction::TraverseChrome(
                        ShortcutDirection::Up | ShortcutDirection::Down
                    ))
                )
            {
                self.focus_sidebar_rows();
                return true;
            }
            if focus == WorkspaceFocus::Sidebar
                && let Some(NativeShortcutAction::TraverseChrome(
                    direction @ (ShortcutDirection::Up | ShortcutDirection::Down),
                )) = fixed.map(|shortcut| shortcut.action)
            {
                let down = direction == ShortcutDirection::Down;
                if let Some(row) = self.workspace_scene().and_then(|scene| {
                    step_sidebar_row(scene.sidebar_rows(), self.sidebar_row.as_deref(), down)
                        .map(str::to_owned)
                }) {
                    self.focus_sidebar_row(row);
                } else {
                    self.focus_sidebar_rows();
                }
                return true;
            }
            let direction = match (focus, fixed.map(|shortcut| shortcut.action)) {
                (
                    WorkspaceFocus::Tabs,
                    Some(NativeShortcutAction::TraverseChrome(
                        direction @ (ShortcutDirection::Left | ShortcutDirection::Right),
                    )),
                ) => Some(direction),
                (
                    WorkspaceFocus::Panes
                    | WorkspaceFocus::PaneAction(_)
                    | WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(_)),
                    Some(NativeShortcutAction::TraverseChrome(
                        direction @ (ShortcutDirection::Up | ShortcutDirection::Down),
                    )),
                ) => Some(direction),
                _ => None,
            };
            if let Some(direction) = direction {
                if matches!(
                    focus,
                    WorkspaceFocus::PaneAction(_)
                        | WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(_))
                ) {
                    self.set_workspace_focus(WorkspaceFocus::Panes);
                }
                if self.workspace_key_admitted(false) {
                    let action = CommonAction::Focus(shortcuts::workspace_direction(direction));
                    self.request_workspace_action(WorkspaceAction::Workspace(action));
                }
            }
        }
        true
    }

    fn scroll_workspace(&mut self, delta: MouseScrollDelta, tabs: bool, metrics: CellMetrics) {
        let (horizontal, vertical) = match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                (x * metrics.width * 3.0, y * metrics.height * 3.0)
            }
            MouseScrollDelta::PixelDelta(position) => (position.x as f32, position.y as f32),
        };
        if !horizontal.is_finite() || !vertical.is_finite() {
            return;
        }
        let Some(scene) = self.workspace_scene() else {
            return;
        };
        self.input.reset_scroll();
        let changed = if tabs {
            let movement = if horizontal == 0.0 {
                vertical
            } else {
                horizontal
            };
            let next = (scene.tab_scroll() - movement).clamp(0.0, scene.tab_scroll_limit());
            let changed = self.tab_scroll != next;
            self.tab_scroll = next;
            changed
        } else {
            let next = (scene.pane_scroll() - vertical).clamp(0.0, scene.pane_scroll_limit());
            let changed = self.pane_scroll != next;
            self.pane_scroll = next;
            changed
        };
        if changed {
            self.workspace_update |= LAYOUT_WORKSPACE;
            self.presentation.invalidate();
            self.refresh_client_view();
        }
    }

    fn handle_transport(&mut self, event: TransportEvent) {
        bench_trace("model_begin", "");
        let retryable_busy = managed_busy_is_retryable(self.supervised, &event);
        let retryable_event = retryable_busy || matches!(&event, TransportEvent::RetryableLoss(_));
        let image_attachment = self.terminal.model.image_attachment();
        let mut schedule_retry = false;
        match event {
            TransportEvent::Server(ServerMessage::Busy) if retryable_busy => {
                schedule_retry = apply_retryable_loss(
                    &mut self.terminal.model,
                    MANAGED_BUSY_RETRY_DETAIL.into(),
                    self.terminal.retry_suppressed,
                );
            }
            TransportEvent::Server(message) => {
                let selection_finished = match &message {
                    ServerMessage::SelectionFinished { frame_revision } => Some(*frame_revision),
                    _ => None,
                };
                let preview_response = match &message {
                    ServerMessage::VerticalPreview(preview) => Some(preview.direction),
                    _ => None,
                };
                let batch_response = match &message {
                    ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                        requested_rows,
                        applied_rows,
                        ..
                    }) => Some((*requested_rows, *applied_rows)),
                    ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned {
                        requested_rows,
                    }) => Some((*requested_rows, 0)),
                    _ => None,
                };
                let terminal_owned_batch = matches!(
                    &message,
                    ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned { .. })
                );
                let server_failure = matches!(&message, ServerMessage::Failure(failure)
                    if failure.code != FailureCode::PreviewSuperseded);
                let selection_tick_pending = matches!(
                    self.terminal.pending_viewport,
                    Some(PendingViewportRequest::SelectionTick(_))
                );
                let selection_scroll_failure = server_failure && selection_tick_pending;
                let expected_selection_rejection = selection_scroll_failure
                    && matches!(&message, ServerMessage::Failure(failure) if failure.code == FailureCode::InvalidInput);
                let plain_frame = matches!(&message, ServerMessage::Frame(_));
                if server_failure_suppresses_retry(&message) {
                    self.terminal.retry_suppressed = true;
                }
                let was_attached = self.terminal.model.is_attached();
                let awaiting_frame = self.terminal.model.awaiting_current_frame();
                let previous_geometry = self
                    .terminal
                    .model
                    .scene()
                    .map(|scene| (scene.columns, scene.rows, scene.screen));
                let frame = matches!(
                    &message,
                    ServerMessage::Frame(_)
                        | ServerMessage::WheelOutcome(WheelOutcome::Viewport { .. })
                        | ServerMessage::ScrollOutcome(ScrollOutcome::Viewport { .. })
                );
                let cell_height = self
                    .window
                    .as_ref()
                    .map_or(0.0, |state| f64::from(state.renderer.metrics().height));
                let batch_accepted = if selection_tick_pending {
                    match &message {
                        ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                            requested_rows,
                            applied_rows,
                            frame,
                            ..
                        }) => self.terminal.selection_scroll.accept(
                            &mut self.terminal.pending_viewport,
                            *requested_rows,
                            *applied_rows,
                            frame.revision,
                        ),
                        ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned { .. }) => false,
                        _ => true,
                    }
                } else {
                    batch_response.is_none_or(|(requested, applied)| {
                        self.terminal.terminal_scroll.accept_batch(
                            &mut self.terminal.pending_viewport,
                            requested,
                            applied,
                            cell_height,
                        )
                    })
                };
                let result = if !batch_accepted {
                    Err(ModelError::UnexpectedMessage)
                } else if expected_selection_rejection {
                    // Orbit rejects terminal-routed synthetic ticks as invalid input.
                    self.terminal.model.clear_viewport_preview();
                    Ok(None)
                } else {
                    self.terminal.model.apply(message)
                };
                let accepted_frame = frame && result.is_ok();
                let accepted = result.is_ok();
                match result {
                    Ok(Some(ModelEffect::Clipboard(effect))) => {
                        let host = (&self.events, &self.window);
                        write_clipboard_effect(host, &mut self.terminal.model, effect);
                    }
                    Ok(Some(effect)) => self.apply_image_effect(effect),
                    Ok(None) => {}
                    Err(error) => self.terminal.model.mark_lost(error.to_string()),
                }
                if accepted {
                    if let Some(frame_revision) = selection_finished {
                        self.terminal.selection_gate.finish_received(frame_revision);
                        if let Some(presented_revision) = self.presented_revision() {
                            self.flush_deferred_selection(presented_revision);
                        }
                    }
                    if server_failure {
                        finish_scroll_failure(
                            &mut self.terminal.pending_viewport,
                            &mut self.terminal.terminal_scroll,
                            &mut self.terminal.selection_scroll,
                            expected_selection_rejection,
                            Instant::now(),
                        );
                    } else if let Some(direction) = preview_response {
                        self.terminal.terminal_scroll.preview_arrived(direction);
                    }
                    if terminal_owned_batch {
                        self.cancel_terminal_scroll();
                    } else if frame {
                        self.terminal.terminal_scroll.frame_arrived(Instant::now());
                    }
                }
                if server_failure
                    && !selection_scroll_failure
                    && (self.has_pointer_sequence()
                        || !matches!(self.terminal.selection_gate, SelectionGate::Ready))
                {
                    self.cancel_pointer_sequence();
                    self.terminal.selection_gate = SelectionGate::Ready;
                }
                if accepted_frame {
                    self.workspace_model.record_pane_background(
                        self.terminal.active_endpoint.as_deref(),
                        self.terminal.model.scene(),
                    );
                    if awaiting_frame {
                        self.next_animation = None;
                        if let Some(state) = &mut self.window {
                            state.renderer.attach_cursor_animation();
                        }
                    }
                    let geometry = self
                        .terminal
                        .model
                        .scene()
                        .map(|scene| (scene.columns, scene.rows, scene.screen));
                    if plain_frame && geometry == previous_geometry {
                        // Output dirties the renderer, not the last presented input geometry.
                        self.presentation.content_changed();
                    } else {
                        self.presentation.invalidate();
                    }
                }
                if !was_attached && self.terminal.model.is_attached() {
                    self.terminal.pin_endpoint();
                    self.terminal.orbit_retry.reset();
                    self.reset_terminal_interaction();
                    self.send_resize();
                    if let Some(message) = self.input.latest_focus() {
                        self.send(message);
                    }
                }
            }
            TransportEvent::Incompatible { version } => {
                self.terminal.model.mark_incompatible(version)
            }
            TransportEvent::InvalidInput(detail) => {
                self.terminal.terminal_scroll.reset();
                if matches!(
                    self.terminal.pending_viewport,
                    Some(PendingViewportRequest::Scroll { .. })
                ) {
                    self.terminal.pending_viewport = None;
                }
                self.terminal.pending_return_to_live = false;
                self.terminal.model.set_venus_notice(
                    LocalNoticeSource::Input,
                    format!("Venus could not encode input: {detail}"),
                );
            }
            TransportEvent::RetryableLoss(detail) => {
                schedule_retry = apply_retryable_loss(
                    &mut self.terminal.model,
                    detail,
                    self.terminal.retry_suppressed,
                );
            }
            TransportEvent::Lost(detail) => self.terminal.model.mark_lost(detail),
        }
        if retryable_event || self.terminal.model.is_terminal() {
            self.reset_terminal_interaction();
            self.reset_cursor_animation();
            self.terminal.transport = None;
            self.presentation.invalidate();
            if schedule_retry && self.retry_allowed() {
                self.terminal.orbit_retry.schedule(Instant::now());
            } else {
                self.terminal.orbit_retry.reset();
            }
        }
        if self.terminal.pending_return_to_live
            && self.terminal.model.is_attached()
            && self.terminal.transport.is_some()
            && self.terminal.pending_viewport.is_none()
        {
            self.terminal.pending_return_to_live = false;
            self.send(ClientMessage::ReturnToLive);
        }
        // Detach, `Exited`, loss and reconnect end the attachment's images (VEN-C31).
        if self.terminal.model.image_attachment() != image_attachment {
            self.sweep_images();
        }
        self.refresh_client_view();
    }

    fn link_scene(&self, identity: PresentationIdentity) -> Option<&Scene> {
        (self.link_surface_available(self.links.unshifted)
            && self.presentation.is_current(identity))
        .then(|| {
            self.terminal
                .model
                .scene()
                .expect("presented revision has a scene")
        })
    }

    fn link_surface_available(&self, unshifted: bool) -> bool {
        self.terminal_has_focus()
            && !self.window_occluded
            && !self
                .terminal
                .terminal_scroll
                .active(self.terminal.pending_viewport)
            && unshifted
    }

    /// The latest scene with links on screen or due in the next frame, which output may replace.
    fn visible_link_scene(
        &self,
        unshifted: bool,
        identity: PresentationIdentity,
    ) -> Option<&Scene> {
        (self.link_surface_available(unshifted) && identity.revision.is_some())
            .then(|| self.terminal.model.scene())
            .flatten()
    }

    fn visible_link(
        &self,
        unshifted: bool,
        identity: PresentationIdentity,
    ) -> Option<Hyperlink<'_>> {
        let focus = self.links.focus.as_ref()?;
        let scene = self.visible_link_scene(unshifted, identity)?;
        focus.find(scene, self.presentation.epoch, self.detect_local_hosts)
    }

    #[cfg(all(test, target_os = "linux"))]
    fn focused_link(&self) -> Option<Hyperlink<'_>> {
        let workspace = self.workspace_scene();
        self.visible_link(
            self.links.unshifted,
            self.presentation_candidate(workspace.as_deref()),
        )
    }

    /// Whether a target the latest scene holds is on screen: that scene is presented, or the
    /// presented frame highlighted the target.
    fn presented(&self, target: &LinkFocus, identity: PresentationIdentity) -> bool {
        self.links.shown.as_ref() == Some(target) || self.link_scene(identity).is_some()
    }

    /// The focused target, while presented and still in the latest scene.
    fn current_link(&self) -> Option<Hyperlink<'_>> {
        let focus = self.links.focus.as_ref()?;
        if !self.link_surface_available(self.links.unshifted) {
            return None;
        }
        let workspace = self.workspace_scene();
        let identity = self.presentation_candidate(workspace.as_deref());
        self.visible_link(self.links.unshifted, identity)
            .filter(|_| self.presented(focus, identity))
    }

    fn link_viewport(&self, workspace: Option<&WorkspaceScene>) -> Option<(SceneRect, SceneRect)> {
        let state = self.window.as_ref()?;
        #[cfg(feature = "candidate-rune")]
        if let NativeWindow::Rune(window) = &state.native {
            let layout = window.layout.borrow();
            let slot = layout.selected()?;
            return (window.drawn.get() & (1 << slot.mark) != 0)
                .then_some((slot.viewport, slot.clip?));
        }
        if let Some(workspace) = workspace {
            Some((workspace.terminal, workspace.visible_terminal()?))
        } else {
            let rect = SceneRect {
                width: state.renderer.size().width as f32,
                height: state.renderer.size().height as f32,
                ..SceneRect::default()
            };
            Some((rect, rect))
        }
    }

    fn pointer_link(
        &self,
        unshifted: bool,
        workspace: Option<&WorkspaceScene>,
    ) -> Option<LinkFocus> {
        if !self.links.pointer_inside || self.input.pointer_busy() {
            return None;
        }
        let identity = self.presentation_candidate(workspace);
        let scene = self.visible_link_scene(unshifted, identity)?;
        let state = self.window.as_ref()?;
        let (origin, visible) = self.link_viewport(workspace)?;
        let x = self.cursor.x as f32;
        let y = self.cursor.y as f32;
        if !visible.contains(x, y) {
            return None;
        }
        let metrics = state.renderer.metrics();
        // The notice and a keycap's popup cover the terminal beneath them.
        if (!self.status_for(unshifted, identity).is_empty()
            && state.renderer.notice_rect(workspace).contains(x, y))
            || self.hint_popup_under(x, y).is_some()
        {
            return None;
        }
        let column = ((x - origin.left - metrics.padding) / metrics.width).floor();
        let row = ((y - origin.top - metrics.padding) / metrics.height).floor();
        if column < 0.0
            || row < 0.0
            || column >= f32::from(scene.columns)
            || row >= f32::from(scene.rows)
        {
            return None;
        }
        let link = scene.hyperlink_at(row as u16, column as u16, self.detect_local_hosts)?;
        Some(LinkFocus {
            epoch: self.presentation.epoch,
            row: link.row,
            column: link.column,
            columns: link.columns,
            uri: link.uri.into_owned(),
        })
    }

    /// The shown keycap popup at `x`, `y`: its group, and the row there. Once Escape or a press
    /// hides it, its last frame's place no longer counts.
    fn hint_popup_under(&self, x: f32, y: f32) -> Option<(usize, Option<usize>)> {
        self.window
            .as_ref()?
            .renderer
            .hint_popup_at(x, y)
            .filter(|(group, _)| self.hint_popup.shown() == Some(*group))
    }

    /// Re-derives the hovered target from the visible scene, returning whether it changed.
    fn hover_link(&mut self, unshifted: bool, workspace: Option<&WorkspaceScene>) -> bool {
        if matches!(self.links.pressed, Some(LinkPress::Live(_))) {
            return false;
        }
        let focus = self.pointer_link(unshifted, workspace);
        if self.links.focus == focus {
            return false;
        }
        self.links.focus = focus;
        self.links.notice = None;
        true
    }

    fn inspect_pointer_link(&mut self, workspace: Option<&WorkspaceScene>) {
        if self.hover_link(self.links.unshifted, workspace) {
            self.refresh_client_view();
        }
    }

    fn link_status(&self, link: Option<&Hyperlink<'_>>) -> Option<String> {
        if let Some(notice) = self.links.notice() {
            return Some(notice.to_owned());
        }
        let link = link?;
        if link.uri.len() > MAX_LINK_BYTES {
            return Some(format!(
                "Link target exceeds {MAX_LINK_BYTES} bytes; opening and copying are disabled."
            ));
        }
        Some(link_hint_for(
            NATIVE_PLATFORM,
            &link.uri,
            self.popup_entries(),
            self.input_locked(),
        ))
    }

    fn handle_link_copy(&mut self, key: PhysicalKey, state: ElementState, repeat: bool) -> bool {
        let modifiers = self.input.modifiers();
        let selected = self
            .terminal
            .model
            .scene()
            .is_some_and(Scene::has_selected_content);
        let recognized = shortcut_is_ready(state, repeat)
            && link_copy_shortcut(key, modifiers, self.popup_entries(), selected, true)
            && self.current_link().is_some();
        if !self.input.consumes_shortcut(key, state, repeat, recognized) {
            return false;
        }
        if shortcut_is_ready(state, repeat) {
            self.activate_link(true);
            self.refresh_client_view();
        }
        true
    }

    fn activate_link(&mut self, copy: bool) {
        let Some(uri) = self.current_link().map(|link| link.uri.into_owned()) else {
            return;
        };
        self.activate_uri(uri, copy);
    }

    fn activate_accessible_link(&mut self, row: u16, column: u16, copy: bool) {
        if !self.link_surface_available(self.links.unshifted) {
            return;
        }
        let workspace = self.workspace_scene();
        let Some(uri) = self
            .link_scene(self.presentation_candidate(workspace.as_deref()))
            .and_then(|scene| scene.hyperlink_at(row, column, self.detect_local_hosts))
            .map(|link| link.uri.into_owned())
        else {
            return;
        };
        self.activate_uri(uri, copy);
        self.refresh_client_view();
    }

    fn activate_uri(&mut self, uri: String, copy: bool) {
        let result = if copy {
            validate_copy_uri(&uri).and_then(|()| {
                write_native_clipboard(NativeClipboard::Standard, uri)
                    .map(|()| "Link copied.")
                    .map_err(|_| "Could not copy the link to the native clipboard.")
            })
        } else if self.link_opener.is_some() {
            Err("A link dispatch is already pending.")
        } else {
            LinkOpener::start(&uri).map(|opener| {
                self.link_opener = Some(opener);
                "Opening link…"
            })
        };
        let success = copy && result.is_ok();
        self.links.show_notice(
            result.unwrap_or_else(|error| error),
            success,
            Instant::now(),
            self.workspace_model.notice_serial(),
        );
    }

    fn handle_link_button(
        &mut self,
        state: ElementState,
        button: MouseButton,
        workspace: Option<&WorkspaceScene>,
    ) -> bool {
        let opens_link = native_pointer_shortcut(button, self.input.modifiers())
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::OpenLink);
        if button != MouseButton::Left {
            return false;
        }
        let identity = self.presentation_candidate(workspace);
        if state == ElementState::Released
            && let Some(pressed) = self.links.pressed.take()
        {
            let released = self.pointer_link(self.links.unshifted, workspace);
            let activate = opens_link
                && matches!(&pressed, LinkPress::Live(target)
                    if released.as_ref() == Some(target) && self.presented(target, identity));
            self.links.focus = released;
            if activate {
                self.activate_link(false);
            } else {
                self.links.notice = None;
            }
            self.refresh_client_view();
            return true;
        }
        if state == ElementState::Pressed {
            self.links.pressed = None;
            if opens_link
                && let Some(focus) = self
                    .pointer_link(self.links.unshifted, workspace)
                    .filter(|focus| self.presented(focus, identity))
            {
                self.links.focus = Some(focus.clone());
                self.links.pressed = Some(LinkPress::Live(focus));
                self.refresh_client_view();
                return true;
            }
        }
        false
    }

    fn pointer_icon(&self, dialog_open: bool, scrollback_rect: Option<SceneRect>) -> CursorIcon {
        let pointer = if dialog_open {
            self.links.pointer_inside
                && self.window_menu_hit_scene().is_some_and(|(dialog, _)| {
                    dialog
                        .menu_target_at(self.cursor.x as f32, self.cursor.y as f32)
                        .is_some()
                })
        } else {
            self.links.focus.is_some()
                && native_pointer_shortcut(MouseButton::Left, self.input.modifiers())
                    .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::OpenLink)
                || self.links.pointer_inside
                    && pill_takes_pointer(scrollback_rect, self.cursor, self.input.is_selecting())
        };
        if pointer {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }

    fn dispatch(&mut self, route: impl FnOnce(&mut Self)) {
        let deferred = std::mem::replace(&mut self.defer_refresh, true);
        route(self);
        self.defer_refresh = deferred;
        self.settle_client_view();
    }

    fn refresh_client_view(&mut self) {
        self.refresh_pending = true;
        self.settle_client_view();
    }

    fn settle_client_view(&mut self) {
        if self.defer_refresh || !std::mem::take(&mut self.refresh_pending) {
            return;
        }
        self.defer_refresh = true;
        self.prepare_workspace();
        if self.workspace_update & RESIZE_WORKSPACE != 0 {
            self.workspace_update &= !RESIZE_WORKSPACE;
            self.send_resize();
        }
        self.defer_refresh = false;
        self.refresh_pending = false;
        if let Some(reporter) = &self.focus_reporter {
            reporter.report(keyboard_focus_report(
                self.window_focused,
                self.workspace_focus,
                self.dialog_open() || self.attention_jump.is_some(),
                &self.workspace_model,
                &self.terminal,
            ));
        }
        let hosted = self
            .window
            .as_ref()
            .is_some_and(|state| state.native.is_rune());
        #[cfg(feature = "candidate-rune")]
        if hosted {
            self.prepare_rune_dialog();
        }
        // The compositor measures held Rune dialogs at draw.
        let dialog = (!hosted).then(|| self.prepare_dialog()).flatten();
        let workspace = self.workspace_scene();
        let candidate = self.presentation_candidate(workspace.as_deref());
        if !self.link_surface_available(self.links.unshifted) {
            self.links.pressed = None;
        }
        if self.links.focus.is_some()
            && self.visible_link(self.links.unshifted, candidate).is_none()
        {
            self.links.focus = None;
        }
        if let Some(LinkPress::Live(target)) = &self.links.pressed
            && self
                .visible_link_scene(self.links.unshifted, candidate)
                .and_then(|scene| {
                    target.find(scene, self.presentation.epoch, self.detect_local_hosts)
                })
                .is_none()
        {
            self.links.pressed = Some(LinkPress::Retired);
        }
        let link_generation = self.link_scene(candidate).map(|_| candidate.generation);
        let status = self.status_for(self.links.unshifted, candidate);
        let scrollback_label = self.scrollback_label(workspace.as_deref());
        let scrollback_rect = self.scrollback_rect(workspace.as_deref());
        let projected_focus = self.projected_focus();
        let ime_allowed = self.terminal_ime_allowed();
        if !ime_allowed || self.input_locked() || self.window.is_none() {
            self.paste_target = None;
        }
        let pointer_icon = self.pointer_icon(
            dialog.is_some() || hosted && self.dialog_open(),
            scrollback_rect,
        );
        let Some(state) = &mut self.window else {
            return;
        };
        state.set_title(window_title(
            self.terminal
                .model
                .current_scene()
                .map(|scene| scene.title.as_str()),
            self.render_notice.as_deref(),
        ));
        let caret_area = |origin: (f32, f32)| {
            self.terminal.model.current_scene()?.cursor.map(|cursor| {
                let metrics = state.renderer.metrics();
                let left =
                    origin.0 + metrics.padding + f32::from(cursor.leading_column()) * metrics.width;
                let top = origin.1 + metrics.padding + f32::from(cursor.row) * metrics.height;
                (
                    PhysicalPosition::new(f64::from(left), f64::from(top)),
                    PhysicalSize::new(f64::from(metrics.width * 2.0), f64::from(metrics.height)),
                )
            })
        };
        let caret = match &state.native {
            #[cfg(feature = "candidate-rune")]
            NativeWindow::Rune(window) => {
                let layout = window.layout.borrow();
                layout
                    .selected()
                    .filter(|slot| window.drawn.get() & (1 << slot.mark) != 0)
                    .and_then(|slot| {
                        let clip = slot.clip?;
                        Some(
                            caret_area((slot.viewport.left, slot.viewport.top))
                                .filter(|(at, _)| clip.contains(at.x as f32, at.y as f32))
                                .unwrap_or((
                                    PhysicalPosition::new(
                                        f64::from(clip.left),
                                        f64::from(clip.top),
                                    ),
                                    PhysicalSize::new(1.0, 1.0),
                                )),
                        )
                    })
            }
            _ => {
                let scene = workspace.as_deref().filter(|_| !state.native.is_rune());
                caret_area(terminal_origin(scene))
            }
        };
        state.sync_ime(ime_allowed, caret);
        state.set_cursor(pointer_icon);
        if let Some((accessibility, adapter)) = state.native.accessibility() {
            accessibility.update(
                adapter,
                self.terminal.model.current_scene(),
                workspace.as_deref(),
                dialog.as_deref(),
                projected_focus,
                &status,
                scrollback_label.as_deref(),
                scrollback_rect,
                state.renderer.size(),
                state.renderer.metrics(),
                link_generation,
            );
        }
        self.native_requests.redraw = true;
    }

    fn terminal_text_allowed(&self) -> bool {
        self.window.as_ref().is_none_or(|state| {
            #[cfg(feature = "candidate-rune")]
            if let NativeWindow::Rune(window) = &state.native
                && window.recovery.get() != RuneRecovery::Ready
            {
                return false;
            }
            !state.renderer.device_lost()
        })
    }

    fn terminal_ime_allowed(&self) -> bool {
        self.terminal_text_allowed()
            && !self.dialog_open()
            && self.attention_jump.is_none()
            && ime_allowed(
                self.window_focused,
                self.workspace_focus,
                self.terminal.model.is_attached(),
            )
    }

    fn send(&mut self, message: ClientMessage) -> bool {
        if matches!(message, ClientMessage::Key(_) | ClientMessage::Paste(_))
            && !self.terminal_text_allowed()
        {
            bench_trace("input_rejected", "device-lost");
            return false;
        }
        #[cfg(feature = "candidate-rune")]
        if let Some(WindowState {
            native: NativeWindow::Rune(window),
            ..
        }) = &self.window
            && matches!(
                &message,
                ClientMessage::Mouse(_)
                    | ClientMessage::ScrollVertical { .. }
                    | ClientMessage::Selection(
                        SelectionAction::Begin { .. }
                            | SelectionAction::Update { .. }
                            | SelectionAction::Finish { .. }
                            | SelectionAction::Autoscroll { .. }
                    )
            )
            && (self.presentation.presented_revision().is_none()
                || window.drawn.get() & (1 << rune_host::layout::SELECTED) == 0)
        {
            bench_trace("input_rejected", "unpublished-request-geometry");
            return false;
        }
        let pending = match &message {
            ClientMessage::ScrollVertical { rows, .. } => Some(PendingViewportRequest::Scroll {
                rows: *rows,
                cancelled: false,
            }),
            ClientMessage::Selection(SelectionAction::Autoscroll { direction, .. }) => {
                Some(PendingViewportRequest::SelectionTick(*direction))
            }
            _ => None,
        };
        if pending.is_some() && self.terminal.pending_viewport.is_some() {
            return false;
        }
        let resize = match &message {
            ClientMessage::Resize(size) => Some(*size),
            _ => None,
        };
        if matches!(
            &message,
            ClientMessage::Mouse(_)
                | ClientMessage::Selection(
                    SelectionAction::Begin { .. }
                        | SelectionAction::Update { .. }
                        | SelectionAction::Finish { .. }
                )
        ) && let Some(size) = self.terminal_size().and_then(|screen| {
            self.window
                .as_ref()
                .and_then(|state| surface_size(screen, state.renderer.metrics()))
        }) && self.terminal.last_resize != Some(size)
            && (!self.send(ClientMessage::Resize(size)) || !can_follow_implicit_resize(&message))
        {
            return false;
        }
        let notice_source = if resize.is_some() {
            LocalNoticeSource::Resize
        } else {
            LocalNoticeSource::Input
        };
        let dismisses_clipboard = dismisses_clipboard_notice(notice_source, &message);
        if !self.terminal.model.is_attached() {
            bench_trace("input_rejected", "not-attached");
            return false;
        }
        let Some(transport) = &self.terminal.transport else {
            return false;
        };
        if message == ClientMessage::ReturnToLive && self.terminal.pending_viewport.is_some() {
            self.terminal.pending_return_to_live = true;
            return true;
        }
        let trace_kind = if matches!(message, ClientMessage::Focus(_)) {
            "focus"
        } else {
            "attempt"
        };
        bench_trace("terminal_queue", trace_kind);
        if let Err(error) = transport.send(message) {
            bench_trace("input_rejected", error);
            let detail = error.to_string();
            let changed = self.terminal.model.notice() != Some(detail.as_str());
            self.terminal
                .model
                .set_venus_notice(LocalNoticeSource::Queue, detail);
            if changed {
                self.refresh_client_view();
            }
            return false;
        }
        bench_trace("terminal_queued", "");
        if let Some(pending) = pending {
            self.terminal.pending_viewport = Some(pending);
        }
        if let Some(size) = resize {
            self.terminal.last_resize = Some(size);
            self.terminal.deferred_selection.clear();
            self.input.cancel_selection();
            self.terminal.selection_scroll.cancel();
        }
        let queue_recovered = self
            .terminal
            .model
            .clear_venus_notice(LocalNoticeSource::Queue);
        let clipboard_cleared = dismisses_clipboard
            && self
                .terminal
                .model
                .clear_venus_notice(LocalNoticeSource::Clipboard);
        let attention_cleared = dismisses_clipboard && self.workspace_model.dismiss_no_attention();
        if self.terminal.model.clear_venus_notice(notice_source)
            || queue_recovered
            || clipboard_cleared
            || attention_cleared
        {
            self.refresh_client_view();
        }
        true
    }

    fn has_pointer_sequence(&self) -> bool {
        self.input.is_selecting()
            || self.terminal.deferred_selection.iter().any(|message| {
                matches!(
                    message,
                    ClientMessage::Selection(
                        SelectionAction::Begin { .. }
                            | SelectionAction::Update { .. }
                            | SelectionAction::Finish { .. }
                    )
                )
            })
    }

    fn cancel_pointer_sequence(&mut self) {
        let cancel_server = pointer_sequence_needs_cancel(
            &self.terminal.selection_gate,
            self.input.is_selecting(),
            &self.terminal.deferred_selection,
        );
        self.clear_pointer_sequence();
        if cancel_server {
            self.send(ClientMessage::Selection(SelectionAction::Cancel));
        }
    }

    fn clear_pointer_sequence(&mut self) {
        self.terminal.selection_scroll.cancel();
        self.window_menu.pressed = None;
        self.header_press = None;
        self.terminal.scrollback_press = None;
        self.terminal.deferred_selection.clear();
        self.input.cancel_selection();
    }

    fn cancel_native_pointer_sequence(&mut self, _withdraw_surface: bool) {
        #[cfg(feature = "candidate-rune")]
        if let Some(NativeWindow::Rune(window)) = self.window.as_ref().map(|state| &state.native)
            && (window.withdrawn.get() || _withdraw_surface && window.withdrawn.replace(true))
        {
            // New deferred input may have arrived while the surface was withdrawn.
            self.clear_pointer_sequence();
            return;
        }
        self.cancel_pointer_sequence();
    }

    fn send_selection(&mut self, message: ClientMessage) {
        if self.send(message.clone()) {
            self.input.commit_selection(&message);
            if matches!(
                message,
                ClientMessage::Selection(SelectionAction::Finish { .. })
            ) {
                self.terminal.selection_gate.finish_sent();
            }
        } else {
            self.cancel_pointer_sequence();
        }
    }

    fn send_or_defer_selection(&mut self, message: ClientMessage, presentation_current: bool) {
        if selection_presentation_is_ready(&message, presentation_current)
            && self.terminal.deferred_selection.is_empty()
            && matches!(self.terminal.selection_gate, SelectionGate::Ready)
        {
            self.send_selection(message);
        } else if queue_deferred_selection(&mut self.terminal.deferred_selection, message.clone()) {
            self.input.commit_selection(&message);
        } else {
            self.cancel_pointer_sequence();
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Input,
                "Venus selection input exceeded its bounded capacity",
            );
            self.refresh_client_view();
        }
    }

    fn flush_deferred_selection(&mut self, frame_revision: u64) {
        if !self.terminal.selection_gate.admits(frame_revision) {
            return;
        }
        let batch = take_deferred_selection(&mut self.terminal.deferred_selection, frame_revision);
        let mut server_gesture = matches!(
            batch.first(),
            Some(ClientMessage::Selection(
                SelectionAction::Update { .. } | SelectionAction::Finish { .. }
            ))
        );
        for message in batch {
            let begins = matches!(
                message,
                ClientMessage::Selection(SelectionAction::Begin { .. })
            );
            let finished = matches!(
                message,
                ClientMessage::Selection(SelectionAction::Finish { .. })
            );
            if !self.send(message) {
                self.terminal.deferred_selection.clear();
                self.input.cancel_selection();
                if server_gesture {
                    self.send(ClientMessage::Selection(SelectionAction::Cancel));
                }
                return;
            }
            if finished {
                self.terminal.selection_gate.finish_sent();
            }
            server_gesture |= begins;
        }
    }

    fn presented_revision(&self) -> Option<u64> {
        self.presentation.presented_revision()
    }

    fn handle_keyboard_shortcut(
        &mut self,
        event: &ShortcutKey,
        presentation_current: bool,
        paste: impl FnOnce(&mut Self),
    ) -> bool {
        let key = event.physical_key;
        let (state, repeat) = (event.state, event.repeat);
        let locked = self.input_locked();
        let shortcut = (!locked)
            .then(|| native_key_shortcut(key, self.input.modifiers(), self.popup_entries()))
            .flatten()
            .map(|shortcut| shortcut.action);
        let pastes = !locked
            && (key == PhysicalKey::Code(KeyCode::Paste)
                || shortcut == Some(NativeShortcutAction::Paste));
        let copies = shortcut == Some(NativeShortcutAction::Copy);
        if self.handle_shortcut_key(event) {
            bench_trace("input_consumed", "shortcut");
        } else if self.input.consumes_shortcut(key, state, repeat, pastes) {
            if shortcut_is_ready(state, repeat) {
                paste(self);
            }
        } else if self.input.consumes_shortcut(key, state, repeat, copies) {
            if copy_is_ready(self.input.is_selecting(), state, repeat) {
                self.send_or_defer_selection(
                    ClientMessage::Selection(SelectionAction::Copy),
                    presentation_current,
                );
            }
        } else {
            return false;
        }
        true
    }

    fn paste_clipboard(&mut self) {
        if !self.begin_paste() {
            return;
        }
        #[cfg(feature = "candidate-rune")]
        if self
            .window
            .as_ref()
            .is_some_and(|state| state.native.is_rune())
        {
            rune_host::read_clipboard(self.events.clone());
            return;
        }
        #[cfg(target_os = "linux")]
        self.read_winit_paste(|| read_native_clipboard().and_then(clipboard_paste_message));
        #[cfg(target_os = "macos")]
        self.finish_paste(read_native_clipboard().and_then(clipboard_paste_message));
    }

    fn paste_target(&self) -> Option<(u64, u64)> {
        self.window.as_ref()?;
        self.terminal.transport.as_ref()?;
        let attachment = self.terminal.model.image_attachment()?;
        (self.terminal_ime_allowed() && !self.input_locked())
            .then_some((self.attachments, attachment))
    }

    fn begin_paste(&mut self) -> bool {
        if !self.terminal_text_allowed() {
            return false;
        }
        let reason = match self.paste_target() {
            None => "no focused terminal is ready to receive paste.",
            Some(_) if self.reading_paste => "A native paste is already pending",
            Some(target) => {
                self.paste_target = Some(target);
                self.reading_paste = true;
                return true;
            }
        };
        self.refuse_paste(reason);
        false
    }

    #[cfg(target_os = "linux")]
    fn read_winit_paste(&mut self, read: impl FnOnce() -> PasteResult + Send + 'static) {
        let events = self.events.clone();
        let worker = thread::Builder::new().name("venus-paste".into());
        if let Err(error) = worker.spawn(move || {
            events.send(UserEvent::PasteRead(read()));
        }) {
            self.finish_paste(Err(error.to_string()));
        }
    }

    fn finish_paste(&mut self, result: PasteResult) {
        self.reading_paste = false;
        let target = self.paste_target.take();
        if target.is_none() || target != self.paste_target() {
            return;
        }
        match result {
            Ok(message) => {
                self.send(message);
            }
            Err(error) => self.refuse_paste(error),
        }
    }

    fn refuse_paste(&mut self, reason: impl std::fmt::Display) {
        self.terminal
            .model
            .set_venus_notice(LocalNoticeSource::Clipboard, clipboard_paste_notice(reason));
        self.refresh_client_view();
    }

    fn send_resize(&mut self) {
        self.prepare_workspace();
        self.send_column_resizes();
        let Some(state) = &self.window else {
            return;
        };
        let Some(screen) = self.terminal_size() else {
            return;
        };
        let Some(size) = surface_size(screen, state.renderer.metrics()) else {
            self.terminal.model.set_venus_notice(
                LocalNoticeSource::Resize,
                "Window dimensions are outside Orbit's accepted surface range",
            );
            return;
        };
        if self.terminal.last_resize == Some(size) {
            self.terminal
                .model
                .clear_venus_notice(LocalNoticeSource::Resize);
            return;
        }
        self.send(ClientMessage::Resize(size));
    }

    #[cfg(test)]
    fn status(&self) -> String {
        let workspace = self.workspace_scene();
        self.status_for(
            self.links.unshifted,
            self.presentation_candidate(workspace.as_deref()),
        )
    }

    fn status_for(&self, unshifted: bool, identity: PresentationIdentity) -> String {
        if let Some(notice) = &self.render_notice {
            return notice.clone();
        }
        let links_available =
            self.terminal.model.is_attached() && !self.terminal.model.awaiting_current_frame();
        let link = self.visible_link(unshifted, identity);
        // The newer of a link result and a workspace notice shows. With no result, a
        // hovered link's hint outranks the workspace notice, which returns when it leaves.
        let link_first = match &self.links.notice {
            Some(notice) => notice.outranks(self.workspace_model.notice_serial()),
            None => link.is_some(),
        };
        if links_available
            && link_first
            && self.terminal.model.notice().is_none()
            && let Some(status) = self.link_status(link.as_ref())
        {
            return status;
        }
        if let Some(notice) = self.workspace_model.notice() {
            return notice.to_owned();
        }
        if let Some(notice) = status_notice(
            self.terminal.model.notice(),
            links_available.then(|| self.links.notice()).flatten(),
        ) {
            return notice.to_owned();
        }
        if links_available && let Some(status) = self.link_status(link.as_ref()) {
            return status;
        }
        if self.initial_scale_pending {
            return "Opening terminal.".into();
        }
        if let Some(socket) = &self.workspace_socket
            && self.workspace_model.snapshot().is_none()
        {
            return format!("Connecting to Eon window at {}", socket.display());
        }
        match self.terminal.model.connection() {
            ConnectionState::Connecting | ConnectionState::Attached
                if self.workspace_model.snapshot().is_some() =>
            {
                String::new()
            }
            ConnectionState::Connecting => {
                format!(
                    "Connecting to Orbit at {}",
                    self.terminal
                        .orbit_socket
                        .as_ref()
                        .expect("connecting Orbit has an attachment socket")
                        .display()
                )
            }
            ConnectionState::Attached if self.terminal.model.awaiting_current_frame() => {
                "Attached to Orbit. Waiting for its current frame.".into()
            }
            ConnectionState::Attached => String::new(),
            ConnectionState::Busy => "Orbit already has an attached presentation client.".into(),
            ConnectionState::Incompatible { version } => format!(
                "Orbit uses local-session revision {version}; Venus requires revision {}.",
                session::VERSION
            ),
            ConnectionState::Lost { detail } => format!("Orbit connection lost: {detail}"),
            ConnectionState::Exited { code } => {
                format!("The authoritative Orbit process exited with status {code}.")
            }
        }
    }

    fn stop_covered_motion(&mut self) {
        self.terminal
            .terminal_scroll
            .cancel(&mut self.terminal.pending_viewport);
        self.links.unshifted = false;
    }

    fn advance_terminal_scroll(&mut self, now: Instant) -> bool {
        if self.window_focused && !self.window_occluded {
            self.terminal.terminal_scroll.advance(now);
            self.drive_terminal_scroll();
            return self.terminal.terminal_scroll.velocity != 0.0;
        }
        false
    }

    fn terminal_scroll_offset(&self) -> f32 {
        self.window.as_ref().map_or(0.0, |state| {
            self.terminal.terminal_scroll.offset(
                self.terminal.model.scroll_preview(),
                f64::from(state.renderer.metrics().height),
            )
        })
    }

    fn reset_cursor_animation_for_frame(&mut self) {
        if !cursor_animation_allowed(self.window_focused, self.window_occluded)
            || (self.terminal.model.scene().is_some()
                && self.terminal.model.current_scene().is_none())
        {
            self.reset_cursor_animation();
        }
    }

    fn update_chrome_interaction(
        &mut self,
        workspace: Option<&WorkspaceScene>,
        dialog_open: bool,
    ) -> bool {
        let hovering = !dialog_open
            && self.window_focused
            && self.links.pointer_inside
            && !self.input.pointer_busy();
        // A keycap's popup stays open while the pointer is over it, and covers what is beneath.
        let popup_hit = (hovering && workspace.is_some())
            .then(|| self.hint_popup_under(self.cursor.x as f32, self.cursor.y as f32))
            .flatten();
        let hovered_hit = (hovering && popup_hit.is_none())
            .then(|| {
                workspace.and_then(|scene| {
                    let native = &self.window.as_ref()?.native;
                    native.workspace_hit(scene, self.cursor.x as f32, self.cursor.y as f32)
                })
            })
            .flatten();
        let hovered_header = match hovered_hit {
            Some(WorkspaceHit::Tab(id)) => Some((WorkspaceFocus::Tabs, id.to_owned())),
            Some(WorkspaceHit::Pane(id)) => Some((WorkspaceFocus::Panes, id.to_owned())),
            Some(WorkspaceHit::PaneAction(id, action)) => {
                Some((WorkspaceFocus::PaneAction(action), id.to_owned()))
            }
            Some(WorkspaceHit::SidebarRow(id)) => Some((WorkspaceFocus::Sidebar, id.to_owned())),
            Some(WorkspaceHit::HeadingAction(action)) => {
                Some((WorkspaceFocus::HeadingAction(action), String::new()))
            }
            Some(WorkspaceHit::Control(control)) => {
                Some((WorkspaceFocus::Header(control), String::new()))
            }
            _ => None,
        };
        let quota_hovered = if let Some(WorkspaceHit::Quota(index)) = hovered_hit {
            Some(index)
        } else {
            None
        };
        let version_hovered = matches!(hovered_hit, Some(WorkspaceHit::Version));
        let hint_group_hovered = match (popup_hit, hovered_hit) {
            (Some((index, _)), _) | (None, Some(WorkspaceHit::HintGroup(index))) => Some(index),
            _ => None,
        };
        let hint_popup = self.hint_popup.popup(hint_group_hovered);
        let cpu_hovered = matches!(hovered_hit, Some(WorkspaceHit::Cpu));
        let ram_hovered = matches!(hovered_hit, Some(WorkspaceHit::Ram));
        let gpu_hovered = matches!(hovered_hit, Some(WorkspaceHit::Gpu));
        let disk_hovered = matches!(hovered_hit, Some(WorkspaceHit::Disk));
        let clock_hovered = matches!(hovered_hit, Some(WorkspaceHit::Clock));
        let overlay = hint_popup
            || hovered_hit.is_some_and(|hit| {
                !matches!(
                    hit,
                    WorkspaceHit::Terminal | WorkspaceHit::ColumnTerminal(_) | WorkspaceHit::Drag
                )
            });
        let Some(state) = &mut self.window else {
            return overlay;
        };
        state.renderer.set_hovered_header(hovered_header);
        state.renderer.set_quota_hovered(quota_hovered);
        state
            .renderer
            .set_workspace_label_hovered(matches!(hovered_hit, Some(WorkspaceHit::WorkspaceLabel)));
        state.renderer.set_version_hovered(version_hovered);
        state.renderer.set_hint_group_hovered(
            hint_group_hovered,
            hint_popup,
            popup_hit.and_then(|(_, row)| row),
        );
        state.renderer.set_cpu_hovered(cpu_hovered);
        state.renderer.set_ram_hovered(ram_hovered);
        state.renderer.set_gpu_hovered(gpu_hovered);
        state.renderer.set_disk_hovered(disk_hovered);
        state.renderer.set_clock_hovered(clock_hovered);
        state
            .renderer
            .set_pressed_pane_action(match &self.header_press {
                Some(HeaderPress::Pane(id, action)) => Some((id.clone(), *action)),
                _ => None,
            });
        state
            .renderer
            .set_pressed_heading(match &self.header_press {
                // A button whose heading now names another target is no longer held.
                Some(HeaderPress::Heading(action, pressed))
                    if self
                        .workspace_model
                        .snapshot()
                        .and_then(|snapshot| held_heading_request(snapshot, *action, pressed))
                        .is_some() =>
                {
                    Some(*action)
                }
                _ => None,
            });
        state.renderer.set_pressed_header(match &self.header_press {
            Some(HeaderPress::Control(control)) => Some(*control),
            _ => None,
        });
        overlay
    }

    fn draw_view(&mut self, unshifted: bool, scene_started: Option<u64>) -> DrawView {
        let workspace = self.workspace_scene();
        if let Some(workspace) = &workspace {
            workspace.column_backgrounds.replace(
                self.workspace_model
                    .column_backgrounds(workspace.popup_label().is_some() && self.zoomed()),
            );
        }
        let dialog = self.prepare_dialog();
        let scene_ns = crate::frame_elapsed(scene_started);
        let candidate = self.presentation_candidate(workspace.as_deref());
        // The frame drawn now carries its own hover, so output does not blink the highlight.
        let hover_changed = self.hover_link(unshifted, workspace.as_deref());
        let shown = self
            .visible_link(unshifted, candidate)
            .and(self.links.focus.clone());
        self.update_chrome_interaction(workspace.as_deref(), dialog.is_some());
        DrawView {
            workspace,
            dialog,
            candidate,
            shown,
            hover_changed,
            scene_ns,
        }
    }

    fn render(&mut self) {
        self.prepare_workspace();
        bench_trace("render_begin", "");
        self.sync_images();
        let kinetic_active = self.advance_terminal_scroll(Instant::now());
        self.reset_cursor_animation_for_frame();
        let scroll_offset = self.terminal_scroll_offset();
        let unshifted = scroll_offset == 0.0;
        let scene_started = crate::frame_time();
        let DrawView {
            workspace,
            dialog,
            candidate,
            shown,
            hover_changed,
            scene_ns,
            ..
        } = self.draw_view(unshifted, scene_started);
        let owned_status;
        let status = if let Some(notice) = self.render_notice.as_deref() {
            notice
        } else {
            owned_status = self.status_for(unshifted, candidate);
            owned_status.as_str()
        };
        let preedit = self.input.preedit();
        let projected_focus = self.projected_focus();
        let link_generation = (candidate.revision.is_some()
            && self.link_surface_available(unshifted))
        .then_some(candidate.generation);
        let scrollback_label = self.visible_scrollback_label(workspace.as_deref());
        let prior_scrollback_target = self.scrollback_rect(workspace.as_deref());
        let highlighted_link = shown.as_ref().map(|link| (link.row, link.column));
        let mut refresh = false;
        let mut presented = false;
        let Some(state) = &mut self.window else {
            return;
        };
        state.renderer.set_hyperlink(highlighted_link);
        state
            .renderer
            .set_scrollback_label(scrollback_label.clone());
        match state.renderer.render(
            self.terminal.model.current_scene(),
            self.terminal.model.scroll_preview(),
            scroll_offset,
            workspace.as_deref(),
            &column_scenes(
                &self.workspace_model,
                &self.column_views,
                workspace.as_deref(),
            ),
            dialog.as_deref(),
            projected_focus.unwrap_or(WorkspaceFocus::Terminal),
            status,
            self.blink_visible,
            preedit,
            candidate.generation,
        ) {
            Ok(outcome @ PresentOutcome::Presented(_)) => {
                state.native.ime_presented();
                if scene_started.is_some() {
                    let revision = self
                        .terminal
                        .model
                        .current_scene()
                        .map(|scene| scene.revision);
                    let receive_ns = revision.and_then(|revision| {
                        self.terminal
                            .transport
                            .as_ref()?
                            .frame_received_ns(revision)
                    });
                    self.frame_timings.record(
                        outcome,
                        revision,
                        receive_ns,
                        scene_ns + take_scene_build_ns(&mut self.terminal, &mut self.column_views),
                        || state.renderer.frame_adapter(),
                    );
                }
                // `dialog` is the scene this call built and drew, so its list is now on screen.
                if let Some(prompt) = &mut self.close_prompt {
                    prompt.presented(
                        dialog.as_deref().map(DialogScene::kind),
                        Instant::now(),
                        self.turns,
                    );
                }
                presented = true;
                refresh = self.render_notice.take().is_some()
                    || state.renderer.presented_scrollback_rect() != prior_scrollback_target;
                self.presentation.publish(candidate);
                if let Some(revision) = candidate.revision {
                    self.terminal.selection_presented(revision, Instant::now());
                }
                self.links.unshifted = unshifted;
                self.links.shown = shown;
                if let Some((accessibility, Some(adapter))) = state.native.accessibility() {
                    accessibility.present_links(
                        adapter,
                        self.terminal.model.current_scene(),
                        link_generation,
                    );
                }
                if kinetic_active {
                    state.native.request_redraw();
                }
                if let Some(revision) = candidate.revision {
                    self.flush_deferred_selection(revision);
                }
            }
            Ok(PresentOutcome::Deferred) => {}
            Ok(PresentOutcome::Occluded) => self.stop_covered_motion(),
            Ok(PresentOutcome::Recovered) => {
                self.links.unshifted = false;
                self.presentation.withdraw();
                state.native.request_redraw();
            }
            Err(error) => {
                if state.renderer.device_lost() {
                    self.paste_target = None;
                    state.sync_ime(false, None);
                    native_ime_message(&mut self.input, &mut self.terminal.model, Ime::Disabled);
                }
                self.terminal
                    .terminal_scroll
                    .cancel(&mut self.terminal.pending_viewport);
                if let Some(notice) = record_render_failure(
                    &mut self.render_notice,
                    &mut self.presentation,
                    error,
                    |title| state.set_title(title),
                    |message| report(message),
                ) && let Some((accessibility, adapter)) = state.native.accessibility()
                {
                    accessibility.update(
                        adapter,
                        self.terminal.model.current_scene(),
                        workspace.as_deref(),
                        dialog.as_deref(),
                        projected_focus,
                        notice,
                        scrollback_label.as_deref(),
                        None,
                        state.renderer.size(),
                        state.renderer.metrics(),
                        None,
                    );
                }
            }
        }
        if refresh || hover_changed {
            self.refresh_client_view();
        }
        if presented {
            self.trace_presented(candidate);
            self.inspect_pointer_link(workspace.as_deref());
        }
    }

    fn trace_presented(&self, candidate: PresentationIdentity) {
        bench_trace(
            "present_revision",
            format_args!("{} {:?}", candidate.generation, candidate.revision),
        );
        if bench_tracing()
            && let Some(snapshot) = self.workspace_model.snapshot()
        {
            let selected = snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == snapshot.active_tab);
            bench_trace(
                "present",
                format_args!(
                    "tab={} pane={} popup={} viewer={} inbox={} filter={:?}",
                    snapshot.active_tab,
                    selected
                        .and_then(|tab| tab.selected_pane.as_deref())
                        .unwrap_or("-"),
                    selected
                        .and_then(|tab| tab.selected_popup.as_deref())
                        .unwrap_or("-"),
                    self.shortcut_viewer.open,
                    self.attention_inbox.open,
                    self.attention_inbox.filter
                ),
            );
        }
    }
}

fn window_attributes(
    decorations: bool,
    background_opacity: f32,
    background_blur: bool,
) -> WindowAttributes {
    Window::default_attributes()
        .with_title("Venus")
        .with_visible(false)
        .with_inner_size(LogicalSize::new(960.0, 600.0))
        .with_decorations(decorations)
        .with_transparent(background_opacity < 1.0)
        .with_blur(background_blur)
}

impl Application {
    fn resume_window(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if self.workspace_socket.is_some() {
            release_command_q();
        }
        if self.prepare_resume()
            && let Err(error) = self.create_window(event_loop)
        {
            self.fatal_error = Some(error.to_string());
            self.native_requests.exit = true;
        }
    }

    fn prepare_resume(&mut self) -> bool {
        if self.window.is_none()
            && self.initial_scale_pending
            && self.workspace_model.snapshot().is_none()
            && let Some(socket) = self.workspace_socket.clone()
        {
            if self.workspace_transport.is_none() {
                self.start_workspace(socket);
            }
            return false;
        }
        self.window.is_none()
    }

    /// A native scale change. While the initial scale is pending, the host is first asked for
    /// the initial grid's size at the new scale; a refusal is fatal.
    fn change_scale(
        &mut self,
        scale_factor: f64,
        request_size: impl FnOnce(PhysicalSize<u32>) -> Result,
    ) {
        if self.apply_scale(scale_factor, request_size) {
            self.terminal
                .terminal_scroll
                .cancel(&mut self.terminal.pending_viewport);
            self.presentation.withdraw();
            self.cancel_pointer_sequence();
        }
    }

    /// Apply the native scale before a resize. When both arrive together, Resized
    /// already invalidates geometry and cancels the pointer sequence.
    fn apply_scale(
        &mut self,
        scale_factor: f64,
        request_size: impl FnOnce(PhysicalSize<u32>) -> Result,
    ) -> bool {
        let Some(state) = &mut self.window else {
            return false;
        };
        if self.initial_scale_pending {
            let initial = initial_window_size(
                self.columns,
                self.rows,
                state.renderer.metrics_at_scale(scale_factor),
                scale_factor,
                self.workspace_model.snapshot(),
            );
            if let Err(error) = initial.and_then(request_size) {
                self.fatal_error = Some(error.to_string());
                self.native_requests.exit = true;
                return false;
            }
        } else if state.scale_factor == scale_factor {
            return false;
        }
        state.scale_factor = scale_factor;
        report(format_args!("window scale factor {scale_factor}"));
        true
    }

    fn handle_window_event(&mut self, window_id: WindowId, event: WindowEvent) {
        let _bench_input = BenchInput::start(&event);
        let Some(state) = &mut self.window else {
            return;
        };
        if !state.native.is(window_id)
            || matches!(event, WindowEvent::Focused(focused) if focused == self.window_focused)
            || matches!(event, WindowEvent::Occluded(occluded) if occluded == self.window_occluded)
        {
            return;
        }
        state.native.process_event(&event);
        self.dispatch(|app| app.route_window_event(event));
    }

    fn route_window_event(&mut self, event: WindowEvent) {
        if local_input(&event) {
            self.pending_pane = None;
        }
        if local_input(&event) || matches!(event, WindowEvent::Focused(_)) {
            self.pending_picker = None;
            self.presentation.popup_close = None;
        }
        PendingClose::on_window(&mut self.pending_close, &event);
        let hosted = self
            .window
            .as_ref()
            .is_some_and(|state| state.native.is_rune());
        let dialog_open = self.dialog_open();
        let presentation_current = self.presentation.has_presented_geometry();
        let presented_revision = self.presentation.presented_revision();
        let chrome_drawn = self
            .window
            .as_ref()
            .is_some_and(|state| state.native.chrome_drawn());
        if let WindowEvent::MouseInput { state, button, .. } = &event {
            let window_menu_scene = self.window_menu_hit_scene();
            let outside_menu = window_menu_scene.as_ref().is_some_and(|(_, bounds)| {
                !bounds.contains(self.cursor.x as f32, self.cursor.y as f32)
            });
            let target = window_menu_scene
                .as_ref()
                .filter(|_| hosted || presentation_current)
                .and_then(|(dialog, _)| {
                    dialog
                        .menu_target_at(self.cursor.x as f32, self.cursor.y as f32)
                        .cloned()
                });
            if self.handle_window_menu_button(*button, *state, outside_menu, target) {
                return;
            }
        }
        let Some(state) = &mut self.window else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => self.request_close(),
            WindowEvent::Destroyed => {
                self.paste_target = None;
                self.native_requests.exit = true;
            }
            WindowEvent::Resized(size) => {
                if state.native.id().is_some()
                    && !self.initial_scale_pending
                    && size == state.renderer.size()
                    && state.renderer.metrics_at_scale(state.scale_factor)
                        == state.renderer.metrics()
                {
                    trace_resized(hosted, size, self.presentation.generation);
                    return;
                }
                self.next_animation = None;
                self.input.reset_scroll();
                self.terminal
                    .terminal_scroll
                    .cancel(&mut self.terminal.pending_viewport);
                state.renderer.resize(size, state.scale_factor);
                self.dialog = None;
                state.effects.ime = None;
                #[cfg(target_os = "linux")]
                state.native.ime_resized(state.scale_factor);
                self.cancel_native_pointer_sequence(true);
                self.reveal_workspace_selection();
                self.attention_inbox.reveal = self.attention_inbox.open;
                self.presentation.withdraw();
                trace_resized(hosted, size, self.presentation.generation);
                self.send_resize();
                self.refresh_client_view();
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                mut inner_size_writer,
            } => self.change_scale(scale_factor, |size| {
                inner_size_writer
                    .request_inner_size(size)
                    .map_err(Into::into)
            }),
            WindowEvent::Occluded(occluded) => {
                self.window_occluded = occluded;
                self.next_gpu = None;
                self.next_animation = None;
                self.terminal
                    .terminal_scroll
                    .cancel(&mut self.terminal.pending_viewport);
                state.renderer.reset_cursor_animation();
                if occluded {
                    self.presentation.withdraw();
                    self.cancel_native_pointer_sequence(true);
                } else {
                    state.native.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => self.render(),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.cancel_terminal_scroll();
                let previous = self.input.modifiers();
                self.input.set_modifiers(modifiers.state());
                if !dialog_open && previous != self.input.modifiers() {
                    let workspace = (self.links.pointer_inside
                        && !self.input.pointer_busy()
                        && self.link_surface_available(self.links.unshifted))
                    .then(|| self.workspace_scene())
                    .flatten();
                    self.hover_link(self.links.unshifted, workspace.as_deref());
                    self.refresh_client_view();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape)
                    && self.hint_popup.dismiss()
                {
                    state.native.request_redraw();
                }
                self.cancel_terminal_scroll();
                let Some(event) = self.input.resolve_key(event) else {
                    bench_trace("input_consumed", "retired-key");
                    return;
                };
                if !self.handle_keyboard_shortcut(
                    &ShortcutKey::of(&event),
                    presentation_current,
                    Self::paste_clipboard,
                ) && let Some(message) = self.input.key(&event)
                    && (self.send(message) || event.state == ElementState::Released)
                {
                    self.input.commit_key(event.physical_key, event.state);
                    if event.state == ElementState::Released {
                        let held = self.input.held_keys();
                        bench_trace("key_released", format_args!("held={held}"));
                    }
                }
            }
            WindowEvent::Ime(event) => {
                let allowed = self.terminal_ime_allowed();
                if allowed
                    && matches!(event, Ime::Enabled)
                    && let Some(state) = &mut self.window
                {
                    state.ime_enabled();
                }
                if !ime_reaches_terminal(allowed, &event) {
                    return;
                }
                let (message, changed) =
                    native_ime_message(&mut self.input, &mut self.terminal.model, event);
                if changed || message.is_some() {
                    self.cancel_terminal_scroll();
                }
                if let Some(message) = message {
                    self.send(message);
                }
                if changed {
                    self.refresh_client_view();
                }
            }
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                self.next_animation = None;
                self.terminal
                    .terminal_scroll
                    .cancel(&mut self.terminal.pending_viewport);
                state.renderer.reset_cursor_animation();
                if !focused {
                    self.paste_target = None;
                    self.links.focus = None;
                    self.cancel_pointer_sequence();
                }
                let message = self.input.native_focus(focused, self.terminal_has_focus());
                self.send(message);
                self.refresh_client_view();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if dialog_open {
                    self.terminal.selection_scroll.cancel();
                    self.cursor = position;
                    self.links.pointer_inside = true;
                    if self.window_menu.open {
                        let action = self.window_menu_hit_scene().and_then(|(dialog, _)| {
                            dialog
                                .menu_target_at(position.x as f32, position.y as f32)
                                .cloned()
                        });
                        let state = self.window.as_mut().expect("native event has a window");
                        state.set_cursor(if action.is_some() {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        });
                        if let Some(action) = action
                            && self.window_menu.highlighted.as_ref() != Some(&action)
                        {
                            self.hover_window_action(action);
                        }
                    }
                    return;
                }
                let workspace = self.workspace_scene();
                let scrollback_rect = self.scrollback_rect(workspace.as_deref());
                let state = self.window.as_ref().expect("native event has a window");
                let screen = state.grid_screen(workspace.as_deref());
                let chrome_at = |position: PhysicalPosition<f64>| {
                    workspace.as_deref().and_then(|scene| {
                        state
                            .native
                            .workspace_hit(scene, position.x as f32, position.y as f32)
                            .filter(|hit| {
                                !matches!(
                                    hit,
                                    WorkspaceHit::Terminal
                                        | WorkspaceHit::ColumnTerminal(_)
                                        | WorkspaceHit::Drag
                                )
                            })
                    })
                };
                let popup_at = |position: PhysicalPosition<f64>| {
                    state
                        .renderer
                        .hint_popup_at(position.x as f32, position.y as f32)
                };
                if chrome_at(self.cursor) != chrome_at(position)
                    || popup_at(self.cursor) != popup_at(position)
                    || (!self.links.pointer_inside && chrome_at(position).is_some())
                {
                    state.native.request_redraw();
                }
                let selecting = self.input.is_selecting();
                let was_scrollback = pill_takes_pointer(scrollback_rect, self.cursor, selecting);
                let over_scrollback = pill_takes_pointer(scrollback_rect, position, selecting);
                self.cursor = position;
                self.links.pointer_inside = true;
                if over_scrollback {
                    self.terminal.selection_scroll.cancel();
                    self.links.focus = None;
                    if was_scrollback != over_scrollback {
                        self.refresh_client_view();
                    }
                    return;
                }
                if self.links.pressed.is_some()
                    || self.header_press.is_some()
                    || self.terminal.scrollback_press.is_some()
                {
                    self.terminal.selection_scroll.cancel();
                    if was_scrollback != over_scrollback {
                        self.refresh_client_view();
                    }
                    return;
                }
                let motion = move_terminal_pointer(&mut self.input, position, workspace.as_deref());
                if self.input.is_selecting() {
                    let size =
                        screen.and_then(|screen| surface_size(screen, state.renderer.metrics()));
                    if let Some(message) = size.and_then(|size| self.input.selection_motion(size)) {
                        self.send_or_defer_selection(message, presentation_current);
                    }
                    self.terminal.selection_scroll.edge(
                        size.and_then(|size| {
                            self.input
                                .selection_edge(size, self.terminal.scrolled_back())
                        })
                        .map(|(direction, _)| direction),
                        Instant::now(),
                        self.terminal.pending_viewport,
                    );
                } else if presented_revision.is_some()
                    && state.native.terminal_pointer(position, screen)
                    && workspace.as_deref().is_none_or(|workspace| {
                        matches!(
                            state.native.workspace_hit(
                                workspace,
                                position.x as f32,
                                position.y as f32
                            ),
                            Some(WorkspaceHit::Terminal)
                        )
                    })
                    && let Some(message) = motion
                {
                    self.send(message);
                }
                if !self.input.is_selecting() {
                    self.terminal.selection_scroll.cancel();
                }
                self.inspect_pointer_link(workspace.as_deref());
                if was_scrollback != over_scrollback {
                    self.refresh_client_view();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                let inside = std::mem::take(&mut self.links.pointer_inside);
                let link = self.links.focus.take();
                self.cancel_terminal_scroll();
                self.cancel_pointer_sequence();
                if inside || link.is_some() {
                    self.refresh_client_view();
                }
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                if button == MouseButton::Left {
                    self.terminal.selection_scroll.cancel();
                }
                let outside_viewer =
                    button_state == ElementState::Pressed && self.pointer_outside_viewer();
                if button_state == ElementState::Pressed && self.hint_popup.dismiss() {
                    self.window
                        .as_ref()
                        .expect("native event has a window")
                        .native
                        .request_redraw();
                }
                match viewer_button(
                    &mut self.shortcut_viewer.dismissal,
                    button,
                    button_state,
                    outside_viewer,
                ) {
                    ViewerButton::Dismiss => {
                        self.set_shortcut_viewer(false);
                        return;
                    }
                    ViewerButton::Capture => {
                        bench_trace("input_consumed", "viewer-pointer");
                        return;
                    }
                    ViewerButton::Pass => {}
                }
                if dialog_open {
                    bench_trace("input_consumed", "dialog-pointer");
                    if self.attention_inbox.open
                        && chrome_drawn
                        && presentation_current
                        && button == MouseButton::Left
                        && button_state == ElementState::Pressed
                        && let Some(dialog) = self.dialog_scene()
                    {
                        let x = self.cursor.x as f32;
                        let y = self.cursor.y as f32;
                        if let Some(filter) = dialog.attention_filter_at(x, y) {
                            self.filter_attention_inbox(filter);
                        } else if let Some((tab, target)) = dialog.attention_target_at(x, y) {
                            self.activate_inbox_row(tab.to_owned(), target.to_owned());
                        }
                    }
                    return;
                }
                let workspace = self.workspace_scene();
                let candidate = self.presentation_candidate(workspace.as_deref());
                let scrollback_rect = self.scrollback_rect(workspace.as_deref());
                let state = self.window.as_mut().expect("native event has a window");
                let screen = state.grid_screen(workspace.as_deref());
                if button_state == ElementState::Pressed {
                    let scrolling = self
                        .terminal
                        .terminal_scroll
                        .active(self.terminal.pending_viewport);
                    self.terminal
                        .terminal_scroll
                        .cancel(&mut self.terminal.pending_viewport);
                    let navigation = matches!(
                        workspace.as_deref().and_then(|scene| {
                            state.native.workspace_hit(
                                scene,
                                self.cursor.x as f32,
                                self.cursor.y as f32,
                            )
                        }),
                        Some(
                            WorkspaceHit::Tab(_)
                                | WorkspaceHit::Pane(_)
                                | WorkspaceHit::PaneAction(..)
                                | WorkspaceHit::HeadingAction(_)
                                | WorkspaceHit::ColumnTerminal(_)
                                | WorkspaceHit::Control(_)
                        )
                    );
                    let animation = !navigation && state.renderer.cursor_animation_active();
                    if !navigation {
                        state.renderer.reset_cursor_animation();
                    }
                    if animation || scrolling {
                        state.native.request_redraw();
                    }
                }
                let metrics = state.renderer.metrics();
                let terminal_pointer = state.native.terminal_pointer(self.cursor, screen);
                if button == MouseButton::Left && button_state == ElementState::Pressed {
                    self.header_press = None;
                }
                let scrollback_target = scrollback_rect
                    .filter(|rect| {
                        self.links.pointer_inside
                            && rect.contains(self.cursor.x as f32, self.cursor.y as f32)
                    })
                    .map(|_| candidate);
                if let Some(activate) = scrollback_button(
                    &mut self.terminal.scrollback_press,
                    button_state,
                    button,
                    scrollback_target,
                ) {
                    if activate {
                        self.send(ClientMessage::ReturnToLive);
                    } else if button_state == ElementState::Pressed {
                        self.links.pressed = None;
                    }
                    self.refresh_client_view();
                    return;
                }
                if self.handle_link_button(button_state, button, workspace.as_deref()) {
                    return;
                }
                if button_state == ElementState::Pressed {
                    let focus = self.links.focus.take();
                    let notice = self.links.notice.take();
                    if focus.is_some() || notice.is_some() {
                        self.refresh_client_view();
                    }
                }
                bench_trace(
                    "hit",
                    format_args!("geometry={presentation_current} dialog={dialog_open}"),
                );
                let hit = workspace.as_deref().and_then(|workspace| {
                    self.window.as_ref()?.native.workspace_hit(
                        workspace,
                        self.cursor.x as f32,
                        self.cursor.y as f32,
                    )
                });
                if button == MouseButton::Left
                    && button_state == ElementState::Released
                    && let Some(press) = self.header_press.take()
                {
                    if let HeaderPress::Pane(id, action) = press {
                        let activate = presentation_current
                            && hit == Some(WorkspaceHit::PaneAction(&id, action));
                        if activate {
                            self.pane_button(&id, action, true);
                        }
                        self.refresh_client_view();
                        return;
                    }
                    if let HeaderPress::Heading(action, pressed) = press {
                        if presentation_current
                            && hit == Some(WorkspaceHit::HeadingAction(action))
                            && self
                                .workspace_model
                                .snapshot()
                                .and_then(|snapshot| {
                                    held_heading_request(snapshot, action, &pressed)
                                })
                                .is_some()
                        {
                            self.heading_button(action, true);
                        }
                        self.refresh_client_view();
                        return;
                    }
                    let activate = match press {
                        HeaderPress::Control(control)
                            if presentation_current
                                && hit == Some(WorkspaceHit::Control(control)) =>
                        {
                            Some(control)
                        }
                        HeaderPress::Control(_)
                        | HeaderPress::Drag
                        | HeaderPress::Pane(..)
                        | HeaderPress::Heading(..) => None,
                    };
                    self.refresh_client_view();
                    if let Some(control) = activate {
                        self.activate_workspace_header(control);
                    }
                    return;
                }
                if presentation_current
                    && button_state == ElementState::Pressed
                    && button == MouseButton::Left
                {
                    match hit {
                        Some(WorkspaceHit::Tab(id)) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            bench_trace("focus", id);
                            if let Some(action) = self
                                .workspace_model
                                .snapshot()
                                .and_then(|snapshot| tab_activation(snapshot, id))
                            {
                                self.send_workspace(action);
                            }
                            return;
                        }
                        Some(WorkspaceHit::Pane(id) | WorkspaceHit::ColumnTerminal(id)) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            bench_trace("focus", id);
                            self.send_workspace(CommonAction::FocusId(id.into()));
                            return;
                        }
                        Some(WorkspaceHit::SidebarRow(id)) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            self.activate_sidebar_row(id);
                            return;
                        }
                        Some(WorkspaceHit::PaneAction(id, action)) => {
                            let id = id.to_owned();
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            self.header_press = Some(HeaderPress::Pane(id, action));
                            self.refresh_client_view();
                            return;
                        }
                        Some(WorkspaceHit::HeadingAction(action)) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            // Hold what the button sends now: the release must still mean it.
                            self.header_press = self
                                .workspace_model
                                .snapshot()
                                .and_then(|snapshot| heading_request(snapshot, action))
                                .map(|pressed| HeaderPress::Heading(action, pressed));
                            self.refresh_client_view();
                            return;
                        }
                        Some(WorkspaceHit::Control(control)) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                            self.header_press = Some(HeaderPress::Control(control));
                            self.refresh_client_view();
                            return;
                        }
                        Some(WorkspaceHit::Terminal) => {
                            self.set_workspace_focus(WorkspaceFocus::Terminal);
                        }
                        Some(WorkspaceHit::Drag) => {
                            self.header_press = Some(HeaderPress::Drag);
                            let dragged = self
                                .window
                                .as_ref()
                                .map_or(Ok(()), |state| state.native.drag_window());
                            if let Err(error) = dragged {
                                report(format!("cannot drag window: {error}"));
                            }
                            return;
                        }
                        _ => {}
                    }
                }
                if !button_reaches_terminal(
                    workspace.is_some(),
                    matches!(hit, Some(WorkspaceHit::Terminal)),
                    button_state,
                    presentation_current
                        || !hosted && button == MouseButton::Left && candidate.revision.is_some(),
                ) {
                    if button_state == ElementState::Pressed {
                        bench_trace("input_rejected", "non-terminal-or-unpublished-geometry");
                    }
                    return;
                }
                if hosted
                    && (presented_revision.is_none() && !self.input.is_selecting()
                        || button_state == ElementState::Pressed && !terminal_pointer)
                {
                    if button_state == ElementState::Released {
                        self.input.commit_mouse_button(button_state, button);
                    }
                    return;
                }
                let _ = move_terminal_pointer(&mut self.input, self.cursor, workspace.as_deref());
                let size = screen.and_then(|screen| surface_size(screen, metrics));
                let selection = size.and_then(|size| {
                    self.input.selection_button(
                        button_state,
                        button,
                        size,
                        presented_revision.or(candidate.revision),
                        u64::try_from(self.input_epoch.elapsed().as_nanos()).unwrap_or(u64::MAX),
                    )
                });
                if let Some(message) = selection {
                    self.send_or_defer_selection(message, presentation_current);
                } else if let Some(message) =
                    self.input
                        .mouse_button(button_state, button, presented_revision.is_some())
                    && (self.send(message) || button_state == ElementState::Released)
                {
                    self.input.commit_mouse_button(button_state, button);
                }
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                if dialog_open {
                    let metrics = state.renderer.metrics();
                    let pixels = list_scroll_delta(delta, metrics.height);
                    self.scroll_dialog(pixels);
                    return;
                }
                if self.input.is_selecting() {
                    return;
                }
                self.links.pressed = None;
                self.header_press = None;
                self.terminal.scrollback_press = None;
                let workspace = self.workspace_scene();
                let state = self.window.as_mut().expect("native event has a window");
                let screen = state.grid_screen(workspace.as_deref());
                let metrics = state.renderer.metrics();
                let hit = workspace.as_deref().and_then(|workspace| {
                    state.native.workspace_hit(
                        workspace,
                        self.cursor.x as f32,
                        self.cursor.y as f32,
                    )
                });
                if !matches!(hit, Some(WorkspaceHit::Terminal)) && workspace.is_some() {
                    let scrolling = self
                        .terminal
                        .terminal_scroll
                        .active(self.terminal.pending_viewport);
                    self.terminal
                        .terminal_scroll
                        .cancel(&mut self.terminal.pending_viewport);
                    if scrolling {
                        state.renderer.reset_cursor_animation();
                        state.native.request_redraw();
                    }
                }
                if chrome_drawn
                    && (!hosted || presentation_current)
                    && let Some(scroll) = workspace
                        .as_ref()
                        .and_then(|scene| sidebar_wheel(scene, self.cursor, delta, metrics))
                {
                    if self.sidebar_scroll != scroll {
                        self.sidebar_scroll = scroll;
                        self.workspace_update |= LAYOUT_WORKSPACE;
                        self.presentation.invalidate();
                        self.refresh_client_view();
                    }
                    return;
                }
                if workspace.as_deref().is_some_and(|scene| {
                    scene
                        .tab_viewport
                        .contains(self.cursor.x as f32, self.cursor.y as f32)
                }) {
                    if presentation_current {
                        self.scroll_workspace(delta, true, metrics);
                    }
                    return;
                }
                // Header scrolling belongs to the selected column; other columns' headers ignore the wheel.
                if let (Some(WorkspaceHit::Pane(id) | WorkspaceHit::PaneAction(id, _)), Some(scene)) =
                    (hit, workspace.as_deref())
                    && scene.panes.iter().any(|pane| pane.id == id)
                {
                    if presentation_current {
                        self.scroll_workspace(delta, false, metrics);
                    }
                    return;
                }
                if workspace.is_some() && !matches!(hit, Some(WorkspaceHit::Terminal)) {
                    return;
                }
                if presented_revision.is_none()
                    || !state.native.terminal_pointer(self.cursor, screen)
                {
                    return;
                }
                let _ = move_terminal_pointer(&mut self.input, self.cursor, workspace.as_deref());
                let (horizontal, vertical) = match delta {
                    MouseScrollDelta::LineDelta(horizontal, vertical) => (
                        MouseScrollDelta::LineDelta(horizontal, 0.0),
                        f64::from(vertical),
                    ),
                    MouseScrollDelta::PixelDelta(position) => (
                        MouseScrollDelta::PixelDelta(PhysicalPosition::new(position.x, 0.0)),
                        position.y,
                    ),
                };
                for message in self.input.wheel(horizontal, metrics.width, metrics.height) {
                    if !self.send(message) {
                        break;
                    }
                }
                match delta {
                    MouseScrollDelta::LineDelta(_, _) => self
                        .terminal
                        .terminal_scroll
                        .push_lines(vertical, f64::from(metrics.height)),
                    MouseScrollDelta::PixelDelta(_) => self.terminal.terminal_scroll.push_pixels(
                        vertical,
                        phase,
                        Instant::now(),
                        f64::from(metrics.height),
                    ),
                }
                self.drive_terminal_scroll();
                if let Some(state) = &self.window {
                    state.native.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn handle_user_event(
        &mut self,
        event: UserEvent,
        native: impl FnMut(&mut Self, NativeRequest),
    ) {
        self.dispatch(|app| app.route_user_event(event, native));
    }

    fn route_user_event(
        &mut self,
        event: UserEvent,
        mut native: impl FnMut(&mut Self, NativeRequest),
    ) {
        match event {
            #[cfg(any(target_os = "linux", feature = "candidate-rune", test))]
            UserEvent::PasteRead(result) => self.finish_paste(result),
            #[cfg(feature = "candidate-rune")]
            UserEvent::RuneClipboardWritten(attachment, target, success) => {
                rune_host::clipboard_written(self, attachment, target, success);
            }
            UserEvent::WindowCommandFailed(detail) => {
                self.terminal
                    .model
                    .set_venus_notice(LocalNoticeSource::Input, detail);
                self.refresh_client_view();
            }
            UserEvent::Gpu(gpu) => {
                self.gpu_reading = false;
                if GpuUse::update(
                    &mut self.gpu,
                    &mut self.gpu_busy_since,
                    gpu,
                    Instant::now(),
                    READING_INTERVAL,
                ) {
                    self.workspace_update |= LAYOUT_WORKSPACE;
                    self.refresh_client_view();
                }
            }
            UserEvent::Disk(disk) => {
                self.disk_reading = false;
                self.show_disk(disk);
            }
            UserEvent::Exit => {
                self.native_requests.exit = true;
            }
            UserEvent::Present => {
                if present_admitted(self.window_focused, self.window.is_some()) {
                    self.native_requests.present = true;
                }
            }
            UserEvent::Transport => self.drain_transport_events(&mut native),
            UserEvent::Workspace => {
                let events = self.drain_workspace_events();
                self.apply_workspace_events(events);
            }
            UserEvent::AccessKit(event) => {
                let Some(state) = &mut self.window else {
                    return;
                };
                if state.native.id() != Some(event.window_id) {
                    return;
                }
                match event.window_event {
                    AccessKitWindowEvent::InitialTreeRequested => self.refresh_client_view(),
                    AccessKitWindowEvent::ActionRequested(request) => {
                        let target = state.native.accessibility().and_then(|(accessibility, _)| {
                            accessibility.action_target(request.target_node, request.action)
                        });
                        let click = request.action == accesskit::Action::Click;
                        self.accessibility_action(target, click);
                    }
                    AccessKitWindowEvent::AccessibilityDeactivated => {}
                }
            }
        }
    }

    /// Whether Enter or Space may press the focused heading button: on Rune, only one an
    /// attested frame drew (eon-yp6vg.12).
    fn heading_keys_admitted(&self) -> bool {
        #[cfg(feature = "candidate-rune")]
        if let Some(WindowState {
            native: NativeWindow::Rune(window),
            ..
        }) = &self.window
        {
            return self
                .focused_heading()
                .zip(window.attested_headings())
                .is_some_and(|(target, frame)| {
                    frame.state(&target) == Some(rune_host::headings::ControlState::Interactive)
                });
        }
        true
    }

    /// A Rune heading control's accessibility action, once the host admitted it.
    #[cfg(feature = "candidate-rune")]
    fn heading_accessibility(&mut self, target: &rune_host::headings::HeadingTarget, click: bool) {
        use rune_host::headings::HeadingTarget;
        let target = match target {
            HeadingTarget::Pane(id) => AccessibilityTarget::Pane(id.clone()),
            HeadingTarget::PaneAction(pane, action) => AccessibilityTarget::PaneAction {
                pane: pane.clone(),
                action: *action,
                activate: click,
            },
            HeadingTarget::Heading(action) => AccessibilityTarget::HeadingAction {
                action: *action,
                activate: click,
            },
            HeadingTarget::ReturnToLive => AccessibilityTarget::ReturnToLive,
            HeadingTarget::Title(_) => return,
        };
        self.accessibility_action(Some(target), click);
    }

    /// The heading control Venus's keyboard focus is on, for Rune's accessibility focus.
    #[cfg(feature = "candidate-rune")]
    fn focused_heading(&self) -> Option<rune_host::headings::HeadingTarget> {
        use rune_host::headings::HeadingTarget;
        let workspace = self.workspace_scene()?;
        let selected = || {
            workspace
                .panes
                .iter()
                .find(|pane| pane.selected)
                .map(|pane| pane.id.clone())
        };
        match self.projected_focus()? {
            WorkspaceFocus::Panes => selected().map(HeadingTarget::Pane),
            WorkspaceFocus::PaneAction(action) => {
                selected().map(|id| HeadingTarget::PaneAction(id, action))
            }
            WorkspaceFocus::HeadingAction(action) => Some(HeadingTarget::Heading(action)),
            _ => None,
        }
    }

    /// An accessibility action's effect, shared by the Winit adapter and the Rune host.
    fn accessibility_action(&mut self, target: Option<AccessibilityTarget>, click: bool) {
        self.forget_pending();
        self.presentation.popup_close = None;
        match target {
            Some(AccessibilityTarget::WindowMenu { action, activate }) => {
                if activate {
                    self.activate_window_action(action);
                } else {
                    self.select_window_action(action);
                }
            }
            Some(AccessibilityTarget::InboxFilter(filter)) => self.filter_attention_inbox(filter),
            Some(AccessibilityTarget::InboxRow {
                tab,
                target,
                activate,
            }) => {
                if activate {
                    self.activate_inbox_row(tab, target);
                } else {
                    self.attention_inbox.highlighted = Some((tab, target));
                    self.reveal_inbox_highlight();
                    self.refresh_client_view();
                }
            }
            Some(AccessibilityTarget::Link { row, column, copy }) => {
                self.activate_accessible_link(row, column, copy);
            }
            Some(AccessibilityTarget::ReturnToLive)
                if self
                    .scrollback_rect(self.workspace_scene().as_deref())
                    .is_some() =>
            {
                self.send(ClientMessage::ReturnToLive);
            }
            Some(AccessibilityTarget::ReturnToLive) => {}
            Some(AccessibilityTarget::PaneAction {
                pane,
                action,
                activate,
            }) => {
                if activate {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
                self.pane_button(&pane, action, activate);
            }
            Some(AccessibilityTarget::HeadingAction { action, activate }) => {
                if activate {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
                self.heading_button(action, activate);
            }
            Some(AccessibilityTarget::HeaderControl { control, activate }) => {
                if activate {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                    self.activate_workspace_header(control);
                } else {
                    self.set_workspace_focus(WorkspaceFocus::Header(control));
                }
            }
            Some(AccessibilityTarget::SidebarRow { target, activate }) => {
                if activate {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                    self.activate_sidebar_row(&target);
                } else {
                    self.focus_sidebar_row(target);
                }
            }
            Some(target) => {
                if click {
                    self.set_workspace_focus(WorkspaceFocus::Terminal);
                }
                let request =
                    accessibility_workspace_request(target, click, self.workspace_model.snapshot());
                if let Some(focus) = accessibility_workspace_focus(request, |action| {
                    self.queue_workspace(WorkspaceAction::Workspace(action))
                }) && !click
                {
                    self.set_workspace_focus(focus);
                }
            }
            None => {}
        }
    }

    fn admit_initial_scale(
        &mut self,
        output_admitted: bool,
        output: &mut (impl Write + AsFd),
    ) -> Result {
        if self.initial_scale_pending
            && self.fatal_error.is_none()
            && output_admitted
            && self.window.is_some()
        {
            self.initial_scale_pending = false;
            if self.startup_admission
                && (self.workspace_socket.is_none()
                    || self.workspace_model.active_attachment().is_some())
                && self
                    .terminal_size()
                    .and_then(|size| {
                        surface_size(size, self.window.as_ref().unwrap().renderer.metrics())
                    })
                    .is_none()
            {
                return Err("initial native window leaves no valid terminal grid".into());
            }
            if self.startup_admission {
                self.focus_reporter = admit_presentation(
                    output,
                    true,
                    self.workspace_socket.is_some(),
                    self.window_focused,
                )
                .map_err(|error| format!("Cannot report Venus startup readiness: {error}"))?;
            }
            self.start_initial_attachment();
            self.refresh_client_view();
        }
        Ok(())
    }

    /// The end of one native event-loop turn, on either host: admits the initial scale once the
    /// window has entered an output (sampled after this turn's scale and size events), then
    /// advances the deadlines. Returns the next deadline; none sleeps until an event. A failed
    /// admission is fatal and requests the exit.
    fn end_turn(&mut self) -> Option<Instant> {
        self.turns = self.turns.wrapping_add(1);
        let output_admitted = self
            .window
            .as_ref()
            .is_some_and(|state| state.native.has_output());
        if let Err(error) = self.admit_initial_scale(output_admitted, &mut io::stdout()) {
            self.fatal_error = Some(error.to_string());
            self.native_requests.exit = true;
            return None;
        }
        self.advance_deadlines(Instant::now())
    }

    fn apply_native_requests(&mut self, mut native: impl FnMut(&mut Self, NativeRequest)) {
        while let Some(request) = self.native_requests.take() {
            native(self, request);
        }
    }

    fn apply_winit_request(&mut self, event_loop: &ActiveEventLoop, request: NativeRequest) {
        match request {
            NativeRequest::Resume => self.resume_window(event_loop),
            NativeRequest::Present => {
                if let Some(NativeWindow::Winit { window, .. }) =
                    self.window.as_ref().map(|state| &state.native)
                {
                    window.request_user_attention(Some(UserAttentionType::Informational));
                }
            }
            NativeRequest::Redraw => {
                if let Some(state) = &self.window {
                    state.native.request_redraw();
                }
            }
            NativeRequest::Exit => event_loop.exit(),
        }
    }
}

impl ApplicationHandler<UserEvent> for Application {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.native_requests.resume = true;
        self.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.handle_window_event(id, event);
        self.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        self.handle_user_event(event, |app, request| {
            app.apply_winit_request(event_loop, request)
        });
        self.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let deadline = self.end_turn();
        self.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
        event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// Whether a control Present asks the native window for attention: only an existing window
/// that is not focused (VEN-C14). Both hosts decide by it.
fn present_admitted(window_focused: bool, has_window: bool) -> bool {
    !window_focused && has_window
}

/// The local wall-clock time, or none rather than UTC when the local time zone is unknown.
fn local_now() -> Option<jiff::Zoned> {
    #[cfg(test)]
    if let Some(now) = TEST_LOCAL_TIME.with(|time| time.borrow().clone()) {
        return Some(now);
    }
    Some(jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::try_system().ok()?))
}

fn gpu_reading_due(
    selected: bool,
    occluded: bool,
    next: &mut Option<Instant>,
    now: Instant,
) -> bool {
    if !selected || occluded {
        *next = None;
        return false;
    }
    if next.is_none_or(|due| now >= due) {
        *next = Some(now + READING_INTERVAL);
        true
    } else {
        false
    }
}

/// Reads the local wall clock and the wait until its next minute. An unknown local time zone
/// yields no clock rather than UTC.
fn read_local_clock() -> Option<(LocalClock, Duration)> {
    let now = local_now()?;
    let elapsed = Duration::from_secs(now.second().unsigned_abs().into())
        + Duration::from_nanos(now.subsec_nanosecond().unsigned_abs().into());
    Some((LocalClock::new(&now), MINUTE.saturating_sub(elapsed)))
}

fn update_blink(
    blinking: bool,
    visible: &mut bool,
    deadline: &mut Option<Instant>,
    now: Instant,
) -> bool {
    if !blinking {
        *visible = true;
        *deadline = None;
    } else if deadline.is_none() {
        *deadline = Some(now + BLINK_INTERVAL);
    } else if deadline.is_some_and(|next| now >= next) {
        *visible = !*visible;
        *deadline = Some(now + BLINK_INTERVAL);
        return true;
    }
    false
}

/// Whether the spinners turn now: once `SPINNER_INTERVAL` has passed since the previous turn
/// while a spinner shows. Ticking stops while none does.
fn update_spinner(spinning: bool, deadline: &mut Option<Instant>, now: Instant) -> bool {
    if !spinning {
        *deadline = None;
    } else if deadline.is_none() {
        *deadline = Some(now + SPINNER_INTERVAL);
    } else if deadline.is_some_and(|next| now >= next) {
        *deadline = Some(now + SPINNER_INTERVAL);
        return true;
    }
    false
}

fn cursor_animation_allowed(focused: bool, occluded: bool) -> bool {
    focused && !occluded
}

fn update_animation_deadline(
    active: bool,
    allowed: bool,
    deadline: &mut Option<Instant>,
    now: Instant,
) -> bool {
    if !active || !allowed {
        *deadline = None;
    } else if deadline.is_none() {
        *deadline = Some(now + ANIMATION_FRAME_INTERVAL);
    } else if deadline.is_some_and(|next| now >= next) {
        *deadline = Some(now + ANIMATION_FRAME_INTERVAL);
        return true;
    }
    false
}

fn retry_is_allowed(
    workspace: bool,
    selected: Option<(&[u8], bool)>,
    active: Option<&[u8]>,
) -> bool {
    !workspace || selected.is_some_and(|(endpoint, live)| live && active == Some(endpoint))
}

/// The selected pane and ordered layout; status and metadata changes do not end zoom.
#[derive(Debug, PartialEq, Eq)]
struct ZoomTarget {
    tab: String,
    pane: String,
    /// Each column's expanded pane and ordered pane IDs.
    columns: Vec<(String, Vec<String>)>,
}

fn zoom_target(snapshot: &eon_workspace_protocol::v51::Snapshot) -> Option<ZoomTarget> {
    let tab = snapshot
        .tabs
        .iter()
        .find(|tab| tab.id == snapshot.active_tab)?;
    let selected = tab.selected_pane.as_ref()?;
    if tab.panes().nth(1).is_none()
        || !tab
            .columns
            .iter()
            .any(|column| column.expanded == *selected)
    {
        return None;
    }
    Some(ZoomTarget {
        tab: tab.id.clone(),
        pane: selected.clone(),
        columns: tab
            .columns
            .iter()
            .map(|column| {
                (
                    column.expanded.clone(),
                    column.panes.iter().map(|pane| pane.id.clone()).collect(),
                )
            })
            .collect(),
    })
}

/// Live panes of the active tab, except endpoints whose presentation attachment is not
/// established; none while a popup covers the tab.
fn server_failure_suppresses_retry(message: &ServerMessage) -> bool {
    matches!(
        message,
        ServerMessage::Failure(failure)
            if matches!(failure.code, FailureCode::Protocol | FailureCode::Terminal)
    )
}

const MANAGED_BUSY_RETRY_DETAIL: &str =
    "An earlier client still holds this terminal, or this window is not admitted yet; retrying";

fn managed_busy_is_retryable(supervised: bool, event: &TransportEvent) -> bool {
    supervised && matches!(event, TransportEvent::Server(ServerMessage::Busy))
}

fn apply_retryable_loss(model: &mut SessionModel, detail: String, retry_suppressed: bool) -> bool {
    let schedule_retry = !model.is_terminal() && !retry_suppressed;
    model.mark_lost_preserving_constraining_notice(detail);
    schedule_retry
}

fn window_title<'a>(scene_title: Option<&'a str>, render_notice: Option<&'a str>) -> &'a str {
    render_notice
        .or_else(|| scene_title.filter(|title| !title.is_empty()))
        .unwrap_or("Venus")
}

fn report(message: impl std::fmt::Display) {
    let _ = writeln!(io::stderr().lock(), "venus: {message}");
}

/// Writes a diagnostics-only workspace event to `report` and consumes it; returns any other.
fn diagnose(event: WorkspaceEvent, report: impl FnOnce(&str)) -> Option<WorkspaceEvent> {
    if let WorkspaceEvent::Degraded { detail } = &event {
        report(detail);
        return None;
    }
    Some(event)
}

/// What a window whose workspace worker did not start shows: what failed and how to get back
/// to its terminals. Closing the window detaches it, so the supervisor keeps them, and attach
/// starts a fresh Venus. Without a snapshot Venus exits before its window opens, and knows
/// neither its namespace nor its window, so it says only what failed. Fixed error text, as
/// VEN-C8's notices are.
fn no_worker_notice(snapshot: Option<&eon_workspace_protocol::v51::Snapshot>) -> String {
    const FAILED: &str = "Venus could not start its link to Eon.";
    let Some(snapshot) = snapshot else {
        return FAILED.into();
    };
    // eonbase has no running-windows summary.
    let reopen = match &snapshot.running {
        None => "eonbase attach".to_owned(),
        Some(running) => match &running.this.window {
            None => "eon window attach".to_owned(),
            Some(window) => format!("eon window attach {window}"),
        },
    };
    format!(
        "{FAILED} Your terminals are safe: close this window, then run `{reopen}` to reopen it."
    )
}

/// Marks the workspace unavailable because `error` refused an action; true when the notice
/// changed. A closed channel means no worker reads actions (it never started); while Eon is
/// already unavailable, its notice already says why and how to get back, so it stays.
fn refuse_queued(model: &mut WorkspaceModel, error: SendError) -> bool {
    if error == SendError::Closed && model.unavailable() {
        return false;
    }
    model.mark_unavailable(format!("Cannot queue Eon workspace action: {error}"), true)
}

fn record_render_failure<'a>(
    render_notice: &'a mut Option<String>,
    presentation: &mut PresentationState,
    error: impl std::fmt::Display,
    set_title: impl FnOnce(&str),
    report: impl FnOnce(&str),
) -> Option<&'a str> {
    presentation.withdraw();
    if render_notice.is_some() {
        return None;
    }
    let notice = format!("Venus renderer failure: {error}");
    set_title(&notice);
    report(&notice);
    Some(render_notice.insert(notice).as_str())
}

/// Consume the window's scene work once, before any later selection swaps its models.
fn take_scene_build_ns(terminal: &mut TerminalView, columns: &mut [TerminalView]) -> u64 {
    std::iter::once(terminal)
        .chain(columns)
        .map(|view| view.model.take_scene_build_ns())
        .sum()
}

/// Each other column's latest scene, aligned with the workspace scene's `other_columns`.
fn column_scenes<'a>(
    workspace_model: &'a WorkspaceModel,
    views: &'a [TerminalView],
    workspace: Option<&WorkspaceScene>,
) -> Vec<Option<&'a Scene>> {
    let attachments = workspace_model.column_attachments();
    workspace.map_or_else(Vec::new, |workspace| {
        workspace
            .other_columns
            .iter()
            .map(|column| {
                let &(_, endpoint, _) = attachments
                    .iter()
                    .find(|&&(index, _, _)| index == column.index)?;
                views
                    .iter()
                    .find(|view| view.active_endpoint.as_deref() == Some(endpoint))?
                    .model
                    .current_scene()
            })
            .collect()
    })
}

/// Write a terminal's clipboard effect natively and report the result on that terminal.
fn write_clipboard_effect(
    _host: (&EventSink, &Option<WindowState>),
    model: &mut SessionModel,
    effect: ClipboardEffect,
) {
    let clipboard = native_clipboard(&effect);
    let text = match effect {
        ClipboardEffect::SelectionCopy { text, .. }
        | ClipboardEffect::TerminalWrite { text, .. } => text,
    };
    #[cfg(feature = "candidate-rune")]
    if let Some(NativeWindow::Rune(window)) = _host.1.as_ref().map(|state| &state.native) {
        window.write_clipboard(_host.0, model, clipboard, text);
        return;
    }
    let result = write_native_clipboard(clipboard, text);
    model.set_venus_notice(
        LocalNoticeSource::Clipboard,
        clipboard_notice(clipboard, result),
    );
}

fn can_follow_implicit_resize(message: &ClientMessage) -> bool {
    matches!(message, ClientMessage::Mouse(_))
}

fn shortcut_is_ready(state: ElementState, repeat: bool) -> bool {
    state == ElementState::Pressed && !repeat
}

fn copy_is_ready(selecting: bool, state: ElementState, repeat: bool) -> bool {
    !selecting && shortcut_is_ready(state, repeat)
}

fn selection_presentation_is_ready(message: &ClientMessage, current: bool) -> bool {
    current || matches!(message, ClientMessage::Selection(SelectionAction::Copy))
}

fn dismisses_clipboard_notice(source: LocalNoticeSource, message: &ClientMessage) -> bool {
    source == LocalNoticeSource::Input
        && !matches!(
            message,
            ClientMessage::Key(session::KeyEvent {
                action: session::KeyAction::Release,
                ..
            })
        )
}

fn status_notice<'a>(model: Option<&'a str>, link: Option<&'a str>) -> Option<&'a str> {
    model.or(link)
}

fn move_terminal_pointer(
    input: &mut InputState,
    position: PhysicalPosition<f64>,
    workspace: Option<&WorkspaceScene>,
) -> Option<ClientMessage> {
    let (x, y) = terminal_origin(workspace);
    input.move_pointer(position.x - f64::from(x), position.y - f64::from(y))
}

fn terminal_origin(workspace: Option<&WorkspaceScene>) -> (f32, f32) {
    workspace.map_or((0.0, 0.0), |scene| {
        (scene.terminal.left, scene.terminal.top)
    })
}

fn within_screen(position: PhysicalPosition<f64>, screen: PhysicalSize<u32>) -> bool {
    (0.0..f64::from(screen.width)).contains(&position.x)
        && (0.0..f64::from(screen.height)).contains(&position.y)
}

/// Whether the scrollback pill takes pointer motion at `position`. A held
/// selection keeps extending over the header's pill (VEN-C7).
fn pill_takes_pointer(
    pill: Option<SceneRect>,
    position: PhysicalPosition<f64>,
    selecting: bool,
) -> bool {
    !selecting && pill.is_some_and(|rect| rect.contains(position.x as f32, position.y as f32))
}

fn button_reaches_terminal(
    workspace: bool,
    terminal_hit: bool,
    state: ElementState,
    presentation_current: bool,
) -> bool {
    state == ElementState::Released || presentation_current && (!workspace || terminal_hit)
}

/// What a pointer button does around the shortcut viewer (VEN-C20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewerButton {
    /// A press outside the viewer's dialog closes it and reaches no other target.
    Dismiss,
    /// The release of the press that closed the viewer reaches nothing either.
    Capture,
    /// Every other button event keeps its route.
    Pass,
}

/// Routes `button` around the shortcut viewer; `outside` is whether the viewer is the dialog
/// shown and the pointer is outside it. `dismissal` holds the closing button until its
/// release, and another press of that button ends a hold whose release never came.
fn viewer_button(
    dismissal: &mut Option<MouseButton>,
    button: MouseButton,
    state: ElementState,
    outside: bool,
) -> ViewerButton {
    if *dismissal == Some(button) {
        *dismissal = None;
        if state == ElementState::Released {
            return ViewerButton::Capture;
        }
    }
    if outside && state == ElementState::Pressed {
        *dismissal = Some(button);
        return ViewerButton::Dismiss;
    }
    ViewerButton::Pass
}

fn scrollback_button(
    pressed: &mut Option<PresentationIdentity>,
    state: ElementState,
    button: MouseButton,
    target: Option<PresentationIdentity>,
) -> Option<bool> {
    if button != MouseButton::Left {
        return None;
    }
    if state == ElementState::Released {
        return pressed.take().map(|press| Some(press) == target);
    }
    if state == ElementState::Pressed {
        *pressed = target;
        return target.map(|_| false);
    }
    None
}

fn ime_allowed(
    window_focused: bool,
    workspace_focus: WorkspaceFocus,
    orbit_attached: bool,
) -> bool {
    orbit_attached && terminal_focused(window_focused, workspace_focus)
}

fn ime_reaches_terminal(allowed: bool, event: &Ime) -> bool {
    allowed || matches!(event, Ime::Disabled)
}

fn native_ime_message(
    input: &mut InputState,
    model: &mut SessionModel,
    event: Ime,
) -> (Option<ClientMessage>, bool) {
    let composition_changed = match &event {
        Ime::Enabled => false,
        Ime::Disabled | Ime::Commit(_) => !input.preedit().is_empty(),
        Ime::Preedit(text, _) => input.preedit() != text,
    };
    match input.ime(event) {
        Ok(message) => (message, composition_changed),
        Err(detail) => {
            let notice = format!("Venus could not encode input: {detail}");
            let changed = !model.is_terminal() && model.notice() != Some(notice.as_str());
            model.set_venus_notice(LocalNoticeSource::Input, notice);
            (None, composition_changed || changed)
        }
    }
}

/// The rows' age clock, focused target and retained vertical scroll offset.
fn sidebar_view(focus: Option<WorkspaceFocus>, row: Option<&str>, scroll: f32) -> SidebarView<'_> {
    SidebarView {
        scroll,
        now: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            }),
        focused: row.filter(|_| focus == Some(WorkspaceFocus::Sidebar)),
    }
}

/// F6's next region: Terminal, Sidebar while it has rows, Tabs, then Panes while the active tab
/// shows any.
fn cycle_focus(focus: WorkspaceFocus, sidebar_rows: bool, has_panes: bool) -> WorkspaceFocus {
    match focus {
        WorkspaceFocus::Terminal if sidebar_rows => WorkspaceFocus::Sidebar,
        WorkspaceFocus::Terminal
        | WorkspaceFocus::Sidebar
        | WorkspaceFocus::HeadingAction(HeadingAction::HideSidebar) => WorkspaceFocus::Tabs,
        WorkspaceFocus::Tabs if has_panes => WorkspaceFocus::Panes,
        _ => WorkspaceFocus::Terminal,
    }
}

/// The sidebar row one below or above `current`; none past either end or without a current row.
fn step_sidebar_row<'a>(
    rows: &'a [crate::SidebarRow],
    current: Option<&str>,
    down: bool,
) -> Option<&'a str> {
    let index = rows
        .iter()
        .position(|row| Some(row.target.as_str()) == current)?;
    let next = if down {
        index + 1
    } else {
        index.checked_sub(1)?
    };
    rows.get(next).map(|row| row.target.as_str())
}

/// A row jump reaches terminal focus on its exact target or its own accepted covered-tab answer.
fn attention_jump_reached(jump: &AttentionJump, snapshot: &Snapshot, answer: bool) -> bool {
    focused_terminal(snapshot) == Some(jump.target.as_str())
        || answer && snapshot.active_tab == jump.tab
}

fn keyboard_focus_report(
    window_focused: bool,
    workspace_focus: WorkspaceFocus,
    dialog_open: bool,
    workspace: &WorkspaceModel,
    view: &TerminalView,
) -> FocusReport {
    let terminal = (|| {
        if !terminal_focused(window_focused, workspace_focus)
            || dialog_open
            || workspace.unavailable()
            || !view.model.is_attached()
        {
            return None;
        }
        let (endpoint, live) = workspace.active_attachment()?;
        if !live || view.active_endpoint.as_deref() != Some(endpoint) {
            return None;
        }
        let snapshot = workspace.snapshot()?;
        if let Some(popup) = active_popup(snapshot) {
            return Some(popup.session.clone());
        }
        let tab = snapshot
            .tabs
            .iter()
            .find(|tab| tab.id == snapshot.active_tab)?;
        tab.panes()
            .find(|pane| Some(&pane.id) == tab.selected_pane.as_ref())
            .map(|pane| pane.session.clone())
    })();
    FocusReport {
        window_focused,
        terminal,
    }
}

fn terminal_focused(window_focused: bool, workspace_focus: WorkspaceFocus) -> bool {
    window_focused && workspace_focus == WorkspaceFocus::Terminal
}

fn tab_activation(snapshot: &Snapshot, id: &str) -> Option<CommonAction> {
    if id == snapshot.active_tab
        && let Some(tab) = snapshot.tabs.iter().find(|tab| tab.id == id)
        && tab.selected_popup.is_some()
    {
        return tab.selected_pane.clone().map(CommonAction::FocusId);
    }
    Some(CommonAction::FocusId(id.into()))
}

fn accessibility_workspace_request(
    target: AccessibilityTarget,
    click: bool,
    snapshot: Option<&Snapshot>,
) -> Option<(WorkspaceFocus, Option<CommonAction>)> {
    Some(match target {
        AccessibilityTarget::Terminal => (WorkspaceFocus::Terminal, None),
        AccessibilityTarget::Tab(id) if click => (
            WorkspaceFocus::Terminal,
            snapshot.and_then(|snapshot| tab_activation(snapshot, &id)),
        ),
        AccessibilityTarget::Tab(id) => (WorkspaceFocus::Tabs, Some(CommonAction::FocusId(id))),
        AccessibilityTarget::Pane(id) => (WorkspaceFocus::Panes, Some(CommonAction::FocusId(id))),
        _ => return None,
    })
}

fn accessibility_workspace_focus(
    request: Option<(WorkspaceFocus, Option<CommonAction>)>,
    queue: impl FnOnce(CommonAction) -> bool,
) -> Option<WorkspaceFocus> {
    let (focus, action) = request?;
    action.is_none_or(queue).then_some(focus)
}

/// What a heading's button sends: the popup's dismissal that `eon popup hide` sends, the
/// sidebar's closing while the sidebar is open, or a Stack's first, unconsented close.
fn heading_request(
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    action: HeadingAction,
) -> Option<WorkspaceAction> {
    match action {
        HeadingAction::HidePopup => active_popup(snapshot).map(|popup| {
            WorkspaceAction::DismissPopup(eon_workspace_protocol::v51::PopupTarget {
                tab: snapshot.active_tab.clone(),
                instance: popup.id.clone(),
            })
        }),
        HeadingAction::HideSidebar => (snapshot.sidebar == Sidebar::Open)
            .then_some(WorkspaceAction::SetSidebar { open: false }),
        HeadingAction::CloseStack(index) => stack_close_request(snapshot, index),
    }
}

/// What a Stack's Close button sends: a column close naming that column's expanded pane, with
/// no consent, which stops nothing (EON-C8). Every Stack asks this way, one pane or many.
fn stack_close_request(
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    index: usize,
) -> Option<WorkspaceAction> {
    Some(WorkspaceAction::CloseColumn {
        pane: stack_close_pane(snapshot, index)?.into(),
        consent: None,
    })
}

fn stack_close_pane(snapshot: &Snapshot, index: usize) -> Option<&str> {
    if active_popup(snapshot).is_some() {
        return None;
    }
    snapshot
        .tabs
        .iter()
        .find(|tab| tab.id == snapshot.active_tab)?
        .columns
        .get(index)
        .map(|column| column.expanded.as_str())
}

/// A replacement pane or Stack can occupy the same spot as the focused item.
fn workspace_focus_lost(focus: WorkspaceFocus, before: &Snapshot, after: &Snapshot) -> bool {
    let switched_workspace = before.workspace != after.workspace;
    let switched_tab = switched_workspace || before.active_tab != after.active_tab;
    match focus {
        WorkspaceFocus::Tabs => {
            switched_workspace || !after.tabs.iter().any(|tab| tab.id == before.active_tab)
        }
        WorkspaceFocus::Panes => {
            switched_tab
                || focused_terminal(before).is_some_and(|pane| {
                    after
                        .tabs
                        .iter()
                        .find(|tab| tab.id == after.active_tab)
                        .is_none_or(|tab| !tab.panes().any(|current| current.id == pane))
                })
        }
        WorkspaceFocus::PaneAction(_) => {
            switched_tab || focused_terminal(before) != focused_terminal(after)
        }
        WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(index)) => {
            switched_tab || stack_close_pane(before, index) != stack_close_pane(after, index)
        }
        WorkspaceFocus::HeadingAction(HeadingAction::HidePopup) => {
            switched_tab
                || active_popup(before).map(|popup| popup.id.as_str())
                    != active_popup(after).map(|popup| popup.id.as_str())
        }
        WorkspaceFocus::Sidebar => switched_workspace,
        _ => false,
    }
}

/// What releasing a held heading button sends: what it sent when `pressed`, while the heading
/// still sends that. A popup shown in place of the pressed one is not dismissed for it.
fn held_heading_request(
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    action: HeadingAction,
    pressed: &WorkspaceAction,
) -> Option<WorkspaceAction> {
    heading_request(snapshot, action).filter(|request| request == pressed)
}

/// The tab a final close names: the shown workspace's only tab, closed whole or through its
/// last pane. Without a surviving popup it removes the workspace or ends the window
/// (EON-C33). Runtime refuses a native pane close under a shown popup.
fn final_close_tab(
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    action: &WorkspaceAction,
) -> Option<String> {
    let [tab] = snapshot.tabs.as_slice() else {
        return None;
    };
    let last = match action {
        WorkspaceAction::Workspace(CommonAction::CloseTab { tab: id }) => *id == tab.id,
        WorkspaceAction::ClosePane { pane } => {
            let mut panes = tab.panes();
            tab.selected_popup.is_none()
                && panes.next().is_some_and(|only| only.id == *pane)
                && panes.next().is_none()
        }
        _ => false,
    };
    last.then(|| tab.id.clone())
}

/// The shown workspace's name or `sN`, which a final close removes while other workspaces
/// remain; `None` while that close ends the window.
fn close_prompt_workspace(snapshot: &eon_workspace_protocol::v51::Snapshot) -> Option<String> {
    shown_workspace(snapshot)
        .filter(|&(_, _, count)| count >= 2)
        .map(|(name, _, _)| name.to_owned())
}

/// The close prompt's answer to a key: Enter quits, Escape cancels.
fn close_prompt_answer(code: KeyCode, modifiers: session::Modifiers) -> Option<bool> {
    match code {
        _ if modifiers != session::Modifiers::empty() => None,
        KeyCode::Enter => Some(true),
        KeyCode::Escape => Some(false),
        _ => None,
    }
}

fn attention_inbox_command(
    open: bool,
    code: KeyCode,
    modifiers: session::Modifiers,
    repeat: bool,
    entries: &[PopupEntry],
    released: ReleasedShortcuts,
) -> Option<AttentionInboxCommand> {
    if !repeat
        && !released.includes(NativeShortcutAction::ToggleInbox)
        && native_key_shortcut(PhysicalKey::Code(code), modifiers, entries)
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ToggleInbox)
    {
        return Some(AttentionInboxCommand::Toggle);
    }
    if !open || modifiers != session::Modifiers::empty() {
        return None;
    }
    Some(match code {
        KeyCode::Escape if !repeat => AttentionInboxCommand::Close,
        KeyCode::ArrowLeft => AttentionInboxCommand::Filter(true),
        KeyCode::ArrowRight => AttentionInboxCommand::Filter(false),
        KeyCode::ArrowUp => AttentionInboxCommand::Move(true),
        KeyCode::ArrowDown => AttentionInboxCommand::Move(false),
        KeyCode::Enter | KeyCode::Space if !repeat => AttentionInboxCommand::Activate,
        _ => AttentionInboxCommand::Scroll(shortcut_viewer_command(true, code, modifiers, repeat)?),
    })
}

fn shortcut_viewer_command(
    open: bool,
    code: KeyCode,
    modifiers: session::Modifiers,
    repeat: bool,
) -> Option<ShortcutViewerCommand> {
    // Eon reserves the viewer toggle, so no popup takes it.
    if !repeat
        && native_key_shortcut(PhysicalKey::Code(code), modifiers, &[])
            .is_some_and(|shortcut| shortcut.action == NativeShortcutAction::ToggleViewer)
    {
        return Some(ShortcutViewerCommand::Toggle);
    }
    if !open || modifiers != session::Modifiers::empty() {
        return None;
    }
    Some(match code {
        KeyCode::Escape if !repeat => ShortcutViewerCommand::Close,
        KeyCode::ArrowUp => ShortcutViewerCommand::ScrollLines(-1.0),
        KeyCode::ArrowDown => ShortcutViewerCommand::ScrollLines(1.0),
        KeyCode::PageUp => ShortcutViewerCommand::ScrollPages(-1.0),
        KeyCode::PageDown => ShortcutViewerCommand::ScrollPages(1.0),
        KeyCode::Home => ShortcutViewerCommand::Start,
        KeyCode::End => ShortcutViewerCommand::End,
        _ => return None,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum WorkspaceHeaderAction {
    Workspace(CommonAction),
    ToggleShortcuts,
    ToggleWindowMenu,
}

fn workspace_header_action(
    control: WorkspaceHeaderControl,
    active_tab: &str,
) -> WorkspaceHeaderAction {
    match control {
        WorkspaceHeaderControl::WindowMenu => WorkspaceHeaderAction::ToggleWindowMenu,
        WorkspaceHeaderControl::NewTab => WorkspaceHeaderAction::Workspace(CommonAction::CreateTab),
        WorkspaceHeaderControl::Shortcuts => WorkspaceHeaderAction::ToggleShortcuts,
        WorkspaceHeaderControl::CloseTab => {
            WorkspaceHeaderAction::Workspace(CommonAction::CloseTab {
                tab: active_tab.into(),
            })
        }
    }
}

/// Tab's next stop in the Panes region: the selected pane's title, its Zoom and Close while
/// its `actions` fit, then its Stack's Close while that shows. A focus outside this order,
/// such as an unselected Stack's Close, steps as the title does.
fn cycle_pane_focus(
    focus: WorkspaceFocus,
    backwards: bool,
    actions: bool,
    zoom_enabled: bool,
    stack_close: Option<usize>,
) -> WorkspaceFocus {
    let mut order = vec![WorkspaceFocus::Panes];
    if actions && zoom_enabled {
        order.push(WorkspaceFocus::PaneAction(PaneHeaderAction::Zoom));
    }
    if actions {
        order.push(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    }
    if let Some(stack) = stack_close {
        order.push(WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(
            stack,
        )));
    }
    let index = order.iter().position(|item| *item == focus).unwrap_or(0);
    order[if backwards {
        (index + order.len() - 1) % order.len()
    } else {
        (index + 1) % order.len()
    }]
}

/// Tab and Shift+Tab traverse the visible header controls, including the icon menu.
fn cycle_header_focus(
    focus: WorkspaceFocus,
    backwards: bool,
    shortcuts_visible: bool,
    window_menu: bool,
) -> Option<WorkspaceFocus> {
    use WorkspaceHeaderControl::{CloseTab, NewTab, Shortcuts, WindowMenu};
    let controls = [
        Some(WorkspaceFocus::Tabs),
        window_menu.then_some(WorkspaceFocus::Header(WindowMenu)),
        Some(WorkspaceFocus::Header(NewTab)),
        shortcuts_visible.then_some(WorkspaceFocus::Header(Shortcuts)),
        Some(WorkspaceFocus::Header(CloseTab)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let index = controls.iter().position(|candidate| *candidate == focus)?;
    Some(
        controls[if backwards {
            (index + controls.len() - 1) % controls.len()
        } else {
            (index + 1) % controls.len()
        }],
    )
}

fn next_window_action(
    actions: &[WindowMenuAction],
    current: Option<&WindowMenuAction>,
    backwards: bool,
) -> Option<WindowMenuAction> {
    if actions.is_empty() {
        return None;
    }
    let next = actions
        .iter()
        .position(|action| Some(action) == current)
        .map_or(0, |index| {
            if backwards {
                (index + actions.len() - 1) % actions.len()
            } else {
                (index + 1) % actions.len()
            }
        });
    Some(actions[next].clone())
}

fn peer_window<'a>(
    snapshot: &'a eon_workspace_protocol::v51::Snapshot,
    action: &WindowMenuAction,
) -> Option<&'a eon_workspace_protocol::v51::WindowEntry> {
    snapshot
        .running
        .as_ref()?
        .others
        .as_ref()?
        .iter()
        .find(|window| WindowMenuAction::peer(window) == *action)
}

fn peer_quit_id<'a>(
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    action: &'a WindowMenuAction,
) -> std::result::Result<&'a str, String> {
    let Some(peer) = peer_window(snapshot, action) else {
        return Err("Cannot quit that window: its confirmed generation is no longer listed. Use eon window ls.".into());
    };
    let WindowMenuAction::QuitOther { id, .. } = action else {
        unreachable!("peer_window only matches peer actions")
    };
    if peer.window.is_some() {
        let running = snapshot
            .running
            .as_ref()
            .expect("peer has a running summary");
        // The CLI stops an independent namespace in full, not only the confirmed generation.
        let reason = if running.this.window == peer.window {
            Some("its namespace includes this window")
        } else if running.others.as_ref().is_some_and(|others| {
            others
                .iter()
                .any(|other| other.window == peer.window && other.generation != peer.generation)
        }) {
            Some("its namespace has more than one generation")
        } else if running.omitted > 0 {
            Some("the omitted windows leave its namespace scope unknown")
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(format!(
                "Cannot quit only that window: {reason}. Inspect with eon window ls; eon window stop {id} stops the whole namespace."
            ));
        }
    }
    Ok(id)
}

fn stop_other_window(
    executable: &WindowCommand,
    snapshot: &eon_workspace_protocol::v51::Snapshot,
    action: &WindowMenuAction,
) -> std::result::Result<(), String> {
    let id = peer_quit_id(snapshot, action)?;
    let peer = peer_window(snapshot, action).expect("peer_quit_id validated the target");
    let refuse = || {
        format!(
            "Cannot quit that window: the fresh inventory cannot verify exactly its confirmed generation. Inspect with eon window ls before using eon window stop {id}."
        )
    };
    let inventory = run_window_command(
        executable,
        &["window", "ls", "--json"],
        "inspect running Eon windows",
    )
    .map_err(|error| format!("{} {error}", refuse()))?;
    let inventory: serde_json::Value = serde_json::from_slice(&inventory).map_err(|_| refuse())?;
    let windows = inventory["windows"].as_array().ok_or_else(refuse)?;
    let mut matching = 0;
    for window in windows {
        let listed_id = window["id"].as_str().ok_or_else(refuse)?;
        let generation = window["generation"].as_str().ok_or_else(refuse)?;
        if listed_id == id
            || (peer.window.is_none() && listed_id == "default" && generation == peer.generation)
        {
            matching += 1;
            if generation != peer.generation {
                return Err(refuse());
            }
        }
    }
    if matching != 1 {
        return Err(refuse());
    }
    // shortcut: read and Stop are not atomic; use generation-bound CLI Stop when available.
    run_window_command(
        executable,
        &["window", "stop", id, "--json"],
        "quit another Eon window",
    )
    .map(|_| ())
}

fn sends_workspace_shortcut(action: &WorkspaceAction, state: ElementState, repeat: bool) -> bool {
    state == ElementState::Pressed
        && (!repeat || matches!(action, WorkspaceAction::Workspace(CommonAction::Focus(_))))
}

fn clipboard_notice<E: std::fmt::Display>(
    clipboard: NativeClipboard,
    result: std::result::Result<(), E>,
) -> String {
    result.map_or_else(
        |error| format!("Venus could not write the native clipboard: {error}"),
        |()| match clipboard {
            NativeClipboard::Standard => "Text copied to the native clipboard.".into(),
            NativeClipboard::Primary => "Text copied to the native primary selection.".into(),
            NativeClipboard::Both => {
                "Text copied to the native clipboard and primary selection.".into()
            }
        },
    )
}

fn take_deferred_selection(
    pending: &mut VecDeque<ClientMessage>,
    frame_revision: u64,
) -> Vec<ClientMessage> {
    let mut batch = Vec::new();
    while let Some(mut message) = pending.pop_front() {
        if let ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: revision,
            ..
        }) = &mut message
        {
            if !batch.is_empty() {
                pending.push_front(message);
                break;
            }
            *revision = frame_revision;
        }
        let finished = matches!(
            message,
            ClientMessage::Selection(SelectionAction::Finish { .. } | SelectionAction::Copy)
        );
        batch.push(message);
        if finished {
            break;
        }
    }
    batch
}

fn queue_deferred_selection(pending: &mut VecDeque<ClientMessage>, message: ClientMessage) -> bool {
    if pending.len() >= MAX_DEFERRED_SELECTION_MESSAGES {
        return false;
    }
    pending.push_back(message);
    true
}

fn pointer_sequence_needs_cancel(
    gate: &SelectionGate,
    selecting: bool,
    pending: &VecDeque<ClientMessage>,
) -> bool {
    if matches!(gate, SelectionGate::AwaitingFinish) {
        return true;
    }
    for message in pending {
        match message {
            ClientMessage::Selection(SelectionAction::Begin { .. }) => return false,
            ClientMessage::Selection(
                SelectionAction::Update { .. } | SelectionAction::Finish { .. },
            ) => return true,
            _ => {}
        }
    }
    selecting
}

type PasteResult = std::result::Result<ClientMessage, String>;

fn clipboard_paste_message(input: impl Read) -> PasteResult {
    let mut text = Vec::new();
    input
        .take(session::MAX_PASTE_BYTES as u64 + 1)
        .read_to_end(&mut text)
        .map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => CLIPBOARD_UNAVAILABLE.into(),
            _ => error.to_string(),
        })?;
    check_clipboard_paste_size(text.len())?;
    std::str::from_utf8(&text).map_err(|_| CLIPBOARD_INVALID_UTF8.to_string())?;
    Ok(ClientMessage::Paste(text))
}

fn check_clipboard_paste_size(size: usize) -> std::result::Result<(), String> {
    if size == 0 {
        return Err(CLIPBOARD_EMPTY.into());
    }
    if size > session::MAX_PASTE_BYTES {
        return Err(clipboard_paste_limit());
    }
    Ok(())
}

const CLIPBOARD_EMPTY: &str = "The native clipboard contains no text";
const CLIPBOARD_INVALID_UTF8: &str = "stream did not contain valid UTF-8";
const CLIPBOARD_UNAVAILABLE: &str = "Native clipboard text is unavailable";

fn clipboard_paste_limit() -> String {
    format!(
        "Native clipboard text exceeds the {} byte paste limit",
        session::MAX_PASTE_BYTES
    )
}

fn clipboard_paste_notice(error: impl std::fmt::Display) -> String {
    format!("Venus could not paste from the native clipboard: {error}")
}

#[cfg(target_os = "linux")]
fn write_native_clipboard(
    clipboard: NativeClipboard,
    text: String,
) -> std::result::Result<(), wl_clipboard_rs::copy::Error> {
    use wl_clipboard_rs::copy::{ClipboardType, MimeType, Options, Source};

    let mut options = Options::new();
    options.clipboard(match clipboard {
        NativeClipboard::Standard => ClipboardType::Regular,
        NativeClipboard::Primary => ClipboardType::Primary,
        NativeClipboard::Both => ClipboardType::Both,
    });
    options.copy(Source::Bytes(text.into_bytes().into()), MimeType::Text)
}

#[cfg(target_os = "macos")]
fn write_native_clipboard(
    _: NativeClipboard,
    text: String,
) -> std::result::Result<(), arboard::Error> {
    arboard::Clipboard::new()?.set_text(text)
}

/// Takes Command+Q off winit's default app menu, whose Quit item exits Venus through AppKit, so
/// the key reaches Venus as the window's close request (VEN-C8). The item stays, without its
/// key; winit builds the menu before the first `resumed`.
#[cfg(target_os = "macos")]
fn release_command_q() {
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::NSString;

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let Some(menu) = NSApplication::sharedApplication(main_thread).mainMenu() else {
        return;
    };
    for submenu in menu.itemArray().iter().filter_map(|item| item.submenu()) {
        for item in &submenu.itemArray() {
            if item.action() == Some(sel!(terminate:)) {
                item.setKeyEquivalent(&NSString::new());
            }
        }
    }
}

#[cfg(target_os = "linux")]
struct ClipboardPipe<R> {
    pipe: R,
    deadline: Instant,
}

#[cfg(target_os = "linux")]
impl<R: Read + AsFd> Read for ClipboardPipe<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};

        let mut ready = [PollFd::new(&self.pipe, PollFlags::IN)];
        loop {
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let timeout = Timespec::try_from(left).expect("paste deadline fits a timespec");
            match poll(&mut ready, Some(&timeout)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => {}
                Ok(_) if Instant::now() < self.deadline => return self.pipe.read(bytes),
                Ok(_) => return Err(io::ErrorKind::TimedOut.into()),
                Err(error) => return Err(error.into()),
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn read_native_clipboard() -> std::result::Result<impl Read, String> {
    use wl_clipboard_rs::paste::{self, ClipboardType, MimeType, Seat};

    let (pipe, _) = paste::get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text)
        .map_err(|error| error.to_string())?;
    Ok(ClipboardPipe {
        pipe,
        deadline: Instant::now() + Duration::from_secs(5),
    })
}

#[cfg(target_os = "macos")]
fn read_native_clipboard() -> std::result::Result<io::Cursor<String>, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    clipboard
        .get_text()
        .map(io::Cursor::new)
        .map_err(|error| error.to_string())
}

fn native_clipboard(effect: &ClipboardEffect) -> NativeClipboard {
    native_clipboard_for(NATIVE_PLATFORM, effect)
}

fn native_clipboard_for(platform: NativePlatform, effect: &ClipboardEffect) -> NativeClipboard {
    if platform == NativePlatform::Macos {
        return NativeClipboard::Standard;
    }
    match effect {
        ClipboardEffect::SelectionCopy {
            location: ClipboardLocation::Selection,
            ..
        } => NativeClipboard::Both,
        ClipboardEffect::SelectionCopy {
            location: ClipboardLocation::Standard,
            ..
        }
        | ClipboardEffect::TerminalWrite {
            location: ClipboardLocation::Standard,
            ..
        } => NativeClipboard::Standard,
        ClipboardEffect::SelectionCopy {
            location: ClipboardLocation::Primary,
            ..
        }
        | ClipboardEffect::TerminalWrite {
            location: ClipboardLocation::Selection | ClipboardLocation::Primary,
            ..
        } => NativeClipboard::Primary,
    }
}

pub(super) fn run(arguments: LaunchArguments) -> Result {
    let _trace = BenchTrace::start();
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|_| io::Error::other("Venus requires a native display"))?;
    let mut application = Application::new(arguments, EventSink::Winit(event_loop.create_proxy()));
    if application.startup_admission && application.workspace_socket.is_some() {
        let response = crate::read_workspace_response(&mut io::stdin().lock())?;
        if !matches!(response, eon_workspace_protocol::v51::Response::Snapshot(_)) {
            return Err("Venus startup admission requires an Eon workspace snapshot".into());
        }
        application.workspace_model.apply(response);
    }
    if application.supervised {
        start_presentation_control(EventSink::Winit(event_loop.create_proxy()))?;
        if !application.startup_admission {
            application.focus_reporter = admit_presentation(
                &mut io::stdout(),
                false,
                application.workspace_socket.is_some(),
                application.window_focused,
            )?;
        }
    }
    event_loop.run_app(&mut application)?;
    if let Some(error) = application.fatal_error {
        return Err(error.into());
    }
    Ok(())
}

fn start_presentation_control(events: EventSink) -> Result {
    thread::Builder::new()
        .name("venus-presentation-control".into())
        .spawn(move || {
            run_presentation_control(io::stdin().lock(), |event| events.send(event));
        })?;
    Ok(())
}

fn run_presentation_control(mut input: impl Read, mut send: impl FnMut(UserEvent) -> bool) {
    let mut message = [0; 8];
    while input.read_exact(&mut message).is_ok() {
        if message == *b"present\n" && !send(UserEvent::Present) {
            return;
        }
    }
    let _ = send(UserEvent::Exit);
}

/// Admits a supervised Venus's window on `output`, its stdout: reports
/// startup readiness when `admission` asks for it, then, in a workspace,
/// starts reporting native window focus, from `focused`. Only readiness
/// can fail; without focus reports Eon treats the window as unfocused
/// (VEN-C14).
fn admit_presentation(
    output: &mut (impl Write + AsFd),
    admission: bool,
    workspace: bool,
    focused: bool,
) -> io::Result<Option<FocusReporter>> {
    if admission {
        output.write_all(b"ready-v1")?;
        output.flush()?;
    }
    if !workspace {
        return Ok(None);
    }
    let reporter = output
        .as_fd()
        .try_clone_to_owned()
        .and_then(|output| FocusReporter::start(UnixStream::from(output)))
        .inspect_err(|error| eprintln!("Cannot report Venus window focus: {error}"))
        .ok();
    if let Some(reporter) = &reporter {
        reporter.report(FocusReport {
            window_focused: focused,
            terminal: None,
        });
    }
    Ok(reporter)
}

/// Reports native window focus to the supervisor from a worker thread, so a
/// slow supervisor never holds up the event loop. It keeps only the latest
/// focus not yet sent.
struct FocusReporter {
    mailbox: Arc<FocusMailbox>,
}

#[derive(Default)]
struct FocusMailbox {
    pending: Mutex<PendingFocus>,
    changed: Condvar,
}

#[derive(Default)]
struct PendingFocus {
    focused: Option<FocusReport>,
    last: Option<FocusReport>,
    closed: bool,
}

impl FocusReporter {
    fn start(output: UnixStream) -> io::Result<Self> {
        let mailbox = Arc::new(FocusMailbox::default());
        let worker = Arc::clone(&mailbox);
        thread::Builder::new()
            .name("venus-window-focus".into())
            .spawn(move || report_focus(&worker, output))?;
        Ok(Self { mailbox })
    }

    fn report(&self, focused: FocusReport) {
        let mut pending = self.mailbox.lock();
        if pending.last.as_ref() == Some(&focused) {
            return;
        }
        pending.last = Some(focused.clone());
        pending.focused = Some(focused);
        self.mailbox.changed.notify_one();
    }
}

impl Drop for FocusReporter {
    fn drop(&mut self) {
        self.mailbox.lock().closed = true;
        self.mailbox.changed.notify_one();
    }
}

impl FocusMailbox {
    fn lock(&self) -> MutexGuard<'_, PendingFocus> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for the next focus to send; none once the reporter is gone.
    fn take(&self) -> Option<FocusReport> {
        let mut pending = self.lock();
        loop {
            if pending.closed {
                return None;
            }
            if let Some(focused) = pending.focused.take() {
                return Some(focused);
            }
            pending = self
                .changed
                .wait(pending)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The reporter's worker. A failed report ends reports and closes only their
/// direction, so Eon reads its end while presentation control continues.
fn report_focus(mailbox: &FocusMailbox, output: UnixStream) {
    if let Err(error) = send_focus(mailbox, &output) {
        eprintln!("Cannot report Venus window focus: {error}");
        let _ = output.shutdown(Shutdown::Write);
    }
}

/// Writes each focus taken that differs from the last one written, as one
/// complete frame, without holding the mailbox.
fn send_focus(mailbox: &FocusMailbox, mut output: impl Write) -> io::Result<()> {
    let mut sent = None;
    while let Some(focused) = mailbox.take() {
        if sent.as_ref() != Some(&focused) {
            let bytes = eon_workspace_protocol::v51::encode_focus_report(&focused)
                .map_err(io::Error::other)?;
            output.write_all(&bytes)?;
            sent = Some(focused);
        }
    }
    Ok(())
}

/// Dialog texts the renderer measured at `metrics`: widths, and line counts by text and wrap
/// width bits.
#[derive(Debug, Default)]
struct DialogTexts {
    metrics: Option<CellMetrics>,
    widths: HashMap<String, f32>,
    lines: HashMap<(String, u32), usize>,
}

impl DialogTexts {
    /// These measurements for a layout at `metrics`; measurements taken at other metrics give
    /// way to the cell estimate until they are taken again.
    fn at(&self, metrics: CellMetrics) -> MeasuredText<'_> {
        MeasuredText {
            texts: (self.metrics == Some(metrics)).then_some(self),
            estimate: CellText(metrics),
            asked: None,
        }
    }
}

/// The measured dialog texts, estimating any not measured yet and, with `asked`, noting every
/// width and wrap a layout asks for.
struct MeasuredText<'a> {
    texts: Option<&'a DialogTexts>,
    estimate: CellText,
    asked: Option<&'a RefCell<Asked>>,
}

/// The widths and wraps a dialog layout asked for.
#[derive(Default)]
struct Asked {
    widths: HashSet<String>,
    lines: HashSet<(String, u32)>,
}

impl MeasuredText<'_> {
    fn known_width(&self, text: &str) -> f32 {
        self.texts
            .and_then(|texts| texts.widths.get(text).copied())
            .unwrap_or_else(|| self.estimate.width(text))
    }
}

impl DialogText for MeasuredText<'_> {
    fn width(&self, text: &str) -> f32 {
        if let Some(asked) = self.asked {
            asked.borrow_mut().widths.insert(text.to_owned());
        }
        self.known_width(text)
    }

    fn lines(&self, text: &str, width: f32) -> usize {
        let key = (text.to_owned(), width.to_bits());
        let lines = self.texts.and_then(|texts| texts.lines.get(&key).copied());
        if let Some(asked) = self.asked {
            asked.borrow_mut().lines.insert(key);
        }
        lines.unwrap_or_else(|| wrapped_lines(text, width, |text| self.known_width(text)))
    }
}
#[cfg(test)]
mod tests;
