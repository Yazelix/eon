use crate::scene::{
    Color, DrawRow, QuotaPaceHistory, Scene, ScenePreview, bar_workspace, hidden_needs_input,
};
use eon_workspace_protocol::v53::{
    AttentionState, Column, Pane, Popup, Response as WorkspaceResponse, Snapshot, Tab,
};
use orbit_protocol::FrameReducer;
use orbit_protocol::session::{
    ClipboardLocation, FailureCode, PixelFormat, PreviewOutcome, RESOURCE_CHUNK_BYTES,
    ResourceAnnounce, ResourceChunk, ScrollOutcome, ServerMessage, WheelOutcome,
};
use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

/// ORB-C16's cap on resources announced and not retired in one attachment.
const MAX_UNRETIRED_RESOURCES: usize = 1024;

/// Numbers every attachment in this process, so resources and scenes name theirs.
static NEXT_ATTACHMENT: AtomicU64 = AtomicU64::new(1);

/// Bounded lifecycle state for one local Orbit attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Attached,
    Busy,
    Incompatible { version: u16 },
    Lost { detail: String },
    Replaced { detail: String },
    Exited { code: i32 },
}

/// A message violated the accepted local-session order or frame sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    UnexpectedMessage,
    Frame(orbit_protocol::Error),
    /// A resource message broke VEN-C31's order or size rules.
    Resource(&'static str),
}

/// One effect of an accepted Orbit message that the caller carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelEffect {
    Clipboard(ClipboardEffect),
    /// A completely received resource, which the caller uploads or refuses before it handles the
    /// next message (VEN-C31).
    Resource(ImageResource),
    /// Orbit retired a completely received resource (VEN-C31).
    Retired(ImageKey),
}

/// One resource of one attachment, as frames of that attachment name it (VEN-C31).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageKey {
    pub attachment: u64,
    /// Orbit's identity for the resource in this attachment.
    pub resource: u64,
}

/// One completely received image resource of one attachment.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageResource {
    pub attachment: u64,
    /// Orbit's identity for the resource in this attachment.
    pub resource: u64,
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl fmt::Debug for ImageResource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImageResource")
            .field("attachment", &self.attachment)
            .field("resource", &self.resource)
            .field("format", &self.format)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("pixels", &self.pixels.len())
            .finish()
    }
}

/// One transient native clipboard effect from Orbit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardEffect {
    SelectionCopy {
        location: ClipboardLocation,
        text: String,
    },
    TerminalWrite {
        location: ClipboardLocation,
        text: String,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedMessage => {
                formatter.write_str("Orbit sent a local-session message out of order")
            }
            Self::Frame(error) => write!(formatter, "Orbit frame rejected: {error}"),
            Self::Resource(detail) => write!(formatter, "Orbit image resource rejected: {detail}"),
        }
    }
}

impl Error for ModelError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug)]
enum Notice {
    Orbit(FailureCode, String),
    Venus(LocalNoticeSource, String),
}

/// Venus path allowed to resolve its own client-visible notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalNoticeSource {
    Input,
    Queue,
    Resize,
    Clipboard,
    /// A frame left out placements past Orbit's caps (VEN-C31).
    Images,
}

/// The bounded notice for a frame that left out placements (VEN-C31).
const OMITTED_IMAGES: &str =
    "Some images are not shown: the program placed more than a frame can carry";

/// The sole persistent owner of accepted presentation state in one client process.
#[derive(Debug)]
pub struct SessionModel {
    reducer: FrameReducer,
    scene: Option<Scene>,
    scroll_preview: Option<ScenePreview>,
    connection: ConnectionState,
    awaiting_current_frame: bool,
    notices: Vec<Notice>,
    attachment: u64,
    resources: Resources,
    scene_build_ns: u64,
}

/// One attachment's resource order state (VEN-C31).
#[derive(Debug, Default)]
struct Resources {
    last_announced: Option<u64>,
    assembly: Option<Assembly>,
    /// Completely received resources not yet retired, including ones Venus freed.
    complete: HashSet<u64>,
}

struct Assembly {
    announce: ResourceAnnounce,
    next_chunk: u32,
    pixels: Vec<u8>,
}

impl fmt::Debug for Assembly {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Assembly")
            .field("announce", &self.announce)
            .field("next_chunk", &self.next_chunk)
            .finish_non_exhaustive()
    }
}

impl Resources {
    fn announce(&mut self, announce: ResourceAnnounce) -> Result<(), ModelError> {
        if self
            .last_announced
            .is_some_and(|last| announce.resource <= last)
        {
            return Err(ModelError::Resource(
                "identity is not greater than every earlier one",
            ));
        }
        if self.assembly.is_some() {
            return Err(ModelError::Resource("another resource is still incomplete"));
        }
        if self.complete.len() >= MAX_UNRETIRED_RESOURCES {
            return Err(ModelError::Resource("too many resources are not retired"));
        }
        let derived = ResourceAnnounce::new(
            announce.resource,
            announce.generation,
            announce.format,
            announce.width,
            announce.height,
        );
        if derived != Some(announce) {
            return Err(ModelError::Resource("metadata is outside the limits"));
        }
        self.last_announced = Some(announce.resource);
        self.assembly = Some(Assembly {
            announce,
            next_chunk: 0,
            pixels: Vec::with_capacity(announce.byte_length as usize),
        });
        Ok(())
    }

    fn chunk(&mut self, chunk: ResourceChunk) -> Result<Option<Assembly>, ModelError> {
        let assembly = self
            .assembly
            .as_mut()
            .ok_or(ModelError::Resource("chunk of no incomplete resource"))?;
        if chunk.resource != assembly.announce.resource || chunk.index != assembly.next_chunk {
            return Err(ModelError::Resource("chunk is out of order"));
        }
        let last = chunk.index + 1 == assembly.announce.chunk_count;
        let expected = if last {
            assembly.announce.byte_length - chunk.index * RESOURCE_CHUNK_BYTES
        } else {
            RESOURCE_CHUNK_BYTES
        };
        if chunk.bytes.len() != expected as usize {
            return Err(ModelError::Resource("chunk has the wrong size"));
        }
        assembly.pixels.extend_from_slice(&chunk.bytes);
        assembly.next_chunk += 1;
        if !last {
            return Ok(None);
        }
        let assembly = self.assembly.take();
        self.complete.insert(chunk.resource);
        Ok(assembly)
    }

    fn retire(&mut self, resource: u64) -> Result<(), ModelError> {
        if self.complete.remove(&resource) {
            Ok(())
        } else {
            Err(ModelError::Resource(
                "retirement names no complete, unretired resource",
            ))
        }
    }
}

/// The last complete Eon-authored workspace accepted by Venus.
#[derive(Debug, Default)]
pub struct WorkspaceModel {
    snapshot: Option<Snapshot>,
    // Keep the last frame color when a popup covers its column.
    pane_backgrounds: HashMap<Vec<u8>, Option<Color>>,
    // Keep the former leftmost color when a popup prevents the new pane from rendering.
    leftmost_backgrounds: HashMap<String, Color>,
    notice: Option<WorkspaceNotice>,
    /// The serial the shown notice was given, so a newer notice can outrank older client
    /// notices and a client notice can outrank older ones.
    notice_serial: u64,
    /// The last serial given; every new notice takes the next, so none is reused.
    last_serial: u64,
    /// The serial given when the current registration error was last set.
    registration_serial: u64,
    /// Whether Eon was last unreachable, or refused every refresh after a failed Stop; a
    /// snapshot clears it.
    unavailable: bool,
    /// Per-window quota reset anchors tracked across snapshots to drop carried usage after
    /// mid-window reset moves.
    quota_pace: QuotaPaceHistory,
}

#[derive(Debug, PartialEq, Eq)]
enum WorkspaceNotice {
    Action(String),
    /// Eon's answer to a queue jump with no agent needing attention (EON-C31).
    NoAttention(String),
    Unavailable(String),
    /// A workspace request has waited past its slow threshold (VEN-C8). `under` is the notice
    /// it covers, which shows again when the slow notice clears if its own lifetime keeps it.
    Slow {
        under: Option<Box<WorkspaceNotice>>,
        /// The serial `under` was given.
        serial: u64,
        /// Armed by the first timed snapshot after a slow report; cleared once reached.
        clear_at: Option<Instant>,
    },
}

/// What the window shows while Eon is slow to answer a workspace request (VEN-C8).
pub(crate) const SLOW_NOTICE: &str = "Eon is slow to answer.";

/// How long answers must stay fast before the slow notice clears (VEN-C8).
pub(crate) const SLOW_NOTICE_HOLD: Duration = Duration::from_secs(5);
const _: () = assert!(
    SLOW_NOTICE_HOLD.as_nanos()
        > 2 * (crate::transport::WORKSPACE_REFRESH_INTERVAL.as_nanos()
            + crate::transport::WORKSPACE_SLOW_THRESHOLD.as_nanos())
);

/// The selected column's panes, which size the initial window.
#[must_use]
pub(crate) fn presented_panes(tab: &Tab) -> &[Pane] {
    tab.columns
        .iter()
        .find(|column| tab.selected_pane.as_ref() == Some(&column.expanded))
        .or(tab.columns.first())
        .map_or(&[], |column| &column.panes)
}

/// Each terminal's attention state, without the record text a working agent keeps changing.
fn attention_states(tabs: &[Tab]) -> Vec<Option<AttentionState>> {
    tabs.iter()
        .flat_map(|tab| {
            tab.columns
                .iter()
                .flat_map(|column| &column.panes)
                .map(|pane| pane.attention.as_ref())
                .chain(tab.popups.iter().map(|popup| popup.attention.as_ref()))
        })
        .map(|attention| attention.map(|attention| attention.state))
        .collect()
}

/// Topology comparison excludes pane labels, pins, tags and EON-C31 attention. Text-only
/// refreshes keep notices and disturb no navigation, scroll or attachment.
fn without_attention(tabs: &[Tab]) -> Vec<Tab> {
    tabs.iter()
        .cloned()
        .map(|mut tab| {
            tab.attention_rollup = None;
            for pane in tab.columns.iter_mut().flat_map(|column| &mut column.panes) {
                pane.attention = None;
                pane.label.clear();
                pane.pinned_name = None;
                pane.tag = None;
            }
            for popup in &mut tab.popups {
                popup.attention = None;
            }
            tab
        })
        .collect()
}

/// Whether the view differs only in labels, pins, tags or attention, the bar label's badge included,
/// ignoring busy terminals and workspace metadata the Eon Bar's workspace label does not show.
/// The caller separately checks pure label changes and moving sidebar rows.
#[must_use]
pub fn attention_only_change(current: &Snapshot, next: &Snapshot) -> bool {
    let plain = |snapshot: &Snapshot| Snapshot {
        tabs: without_attention(&snapshot.tabs),
        workspaces: Vec::new(),
        active_workspace: String::new(),
        attention_queue: Vec::new(),
        busy: None,
        ..snapshot.clone()
    };
    (current.tabs != next.tabs || hidden_needs_input(current) != hidden_needs_input(next))
        && plain(current) == plain(next)
        && bar_workspace(current) == bar_workspace(next)
}

/// Label/pin/tag updates change painted text without changing any input geometry; the workspace
/// label's text sizes it, so it is geometry. Busy terminals repeat pane labels, but
/// only the quit prompt shows them, so they are left out.
#[must_use]
pub fn labels_only_change(current: &Snapshot, next: &Snapshot) -> bool {
    let plain = |snapshot: &Snapshot| {
        let mut snapshot = snapshot.clone();
        snapshot.workspaces.clear();
        snapshot.active_workspace.clear();
        snapshot.attention_queue.clear();
        snapshot.busy = None;
        for pane in snapshot
            .tabs
            .iter_mut()
            .flat_map(|tab| &mut tab.columns)
            .flat_map(|column| &mut column.panes)
        {
            pane.label.clear();
            pane.pinned_name = None;
            pane.tag = None;
        }
        snapshot
    };
    current.tabs != next.tabs
        && plain(current) == plain(next)
        && bar_workspace(current) == bar_workspace(next)
}

#[must_use]
pub fn active_popup(snapshot: &Snapshot) -> Option<&Popup> {
    let tab = snapshot
        .tabs
        .iter()
        .find(|tab| tab.id == snapshot.active_tab)?;
    let selected = tab.selected_popup.as_ref()?;
    tab.popups.iter().find(|popup| popup.id == *selected)
}

/// The terminal a snapshot focuses: the active tab's shown popup, or else its selected pane.
#[must_use]
pub fn focused_terminal(snapshot: &Snapshot) -> Option<&str> {
    active_popup(snapshot)
        .map(|popup| popup.id.as_str())
        .or_else(|| {
            snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == snapshot.active_tab)?
                .selected_pane
                .as_deref()
        })
}

impl WorkspaceModel {
    #[must_use]
    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    #[must_use]
    pub fn quota_pace(&self) -> &QuotaPaceHistory {
        &self.quota_pace
    }

    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|notice| match notice {
            WorkspaceNotice::Action(text)
            | WorkspaceNotice::NoAttention(text)
            | WorkspaceNotice::Unavailable(text) => text.as_str(),
            WorkspaceNotice::Slow { .. } => SLOW_NOTICE,
        })
    }

    /// Apply a response and report `(view changed, workspace changed)`; untimed snapshots never
    /// arm or clear the slow-notice hold.
    pub fn apply(&mut self, response: WorkspaceResponse) -> (bool, bool) {
        self.apply_inner(response, None)
    }

    pub(crate) fn apply_at(&mut self, response: WorkspaceResponse, now: Instant) -> (bool, bool) {
        self.apply_inner(response, Some(now))
    }

    fn apply_inner(&mut self, response: WorkspaceResponse, now: Option<Instant>) -> (bool, bool) {
        match response {
            WorkspaceResponse::Snapshot(snapshot) => {
                let recovery_notice = |snapshot: &Snapshot| {
                    snapshot
                        .workspaces
                        .iter()
                        .find(|member| member.id == snapshot.workspace)
                        .and_then(|member| member.registration_error.as_ref())
                        .or(snapshot.checkpoint_failure.as_ref())
                        .map(|error| bounded(format!("Eon {}: {}", error.code, error.detail)))
                        .or_else(|| {
                            snapshot
                                .recovery
                                .as_ref()
                                .filter(|r| {
                                    r.state == eon_workspace_protocol::v53::RecoveryState::Degraded
                                })
                                .map(|r| bounded(format!("Eon {}: {}", r.code, r.detail)))
                        })
                };
                let previous_registration = self.snapshot.as_ref().and_then(recovery_notice);
                let registration = recovery_notice(&snapshot);
                let workspace_changed = self.snapshot.as_ref().is_none_or(|current| {
                    current.workspace != snapshot.workspace
                        || current.active_tab != snapshot.active_tab
                        || current.geometry != snapshot.geometry
                        || current.entries != snapshot.entries
                        || (current.tabs != snapshot.tabs
                            && without_attention(&current.tabs)
                                != without_attention(&snapshot.tabs))
                });
                // The workspace label's inputs, its badge included, repaint the bar; other
                // workspaces' names, tab counts and other attention show nowhere. Neither
                // disturbs the shown workspace (EON-C33).
                let snapshot_changed = workspace_changed
                    || self.snapshot.as_ref().is_some_and(|current| {
                        current.tabs != snapshot.tabs
                            || current.codex_quota != snapshot.codex_quota
                            || current.claude_quota != snapshot.claude_quota
                            || current.google_quota != snapshot.google_quota
                            || current.sidebar != snapshot.sidebar
                            || current.released_shortcuts != snapshot.released_shortcuts
                            || current.input_locked != snapshot.input_locked
                            || current.input_lock != snapshot.input_lock
                            || bar_workspace(current) != bar_workspace(&snapshot)
                            || hidden_needs_input(current) != hidden_needs_input(&snapshot)
                    });
                let kept = |notice: &WorkspaceNotice, keep_reg: bool| match notice {
                    WorkspaceNotice::Action(t) => {
                        let cur = registration.as_deref() == Some(t.as_str());
                        (cur || previous_registration.as_deref() != Some(t.as_str()))
                            && (!workspace_changed || (keep_reg && cur))
                    }
                    WorkspaceNotice::NoAttention(_) => {
                        !workspace_changed
                            && self.snapshot.as_ref().is_none_or(|c| {
                                attention_states(&c.tabs) == attention_states(&snapshot.tabs)
                            })
                    }
                    WorkspaceNotice::Unavailable(_) | WorkspaceNotice::Slow { .. } => false,
                };
                let notice_cleared = match self.notice.take() {
                    // The covered notice returns as it was, with its own serial, once the hold expires.
                    Some(WorkspaceNotice::Slow {
                        under,
                        serial,
                        clear_at,
                    }) => {
                        let clearing = clear_at.zip(now).is_some_and(|(d, t)| t >= d);
                        let under = under.filter(|u| kept(u, !clearing));
                        if clearing {
                            if let Some(under) = under {
                                (self.notice, self.notice_serial) = (Some(*under), serial);
                            }
                        } else {
                            let clear_at = clear_at.or_else(|| now.map(|t| t + SLOW_NOTICE_HOLD));
                            self.notice = Some(WorkspaceNotice::Slow {
                                under,
                                serial,
                                clear_at,
                            });
                        }
                        clearing
                    }
                    Some(notice) if kept(&notice, false) => {
                        self.notice = Some(notice);
                        false
                    }
                    notice => notice.is_some(),
                };
                let registration_changed = previous_registration != registration;
                if let Some(text) = registration
                    && (registration_changed || workspace_changed)
                {
                    if let Some(WorkspaceNotice::Slow { under, serial, .. }) = &mut self.notice
                        && !registration_changed
                    {
                        if under.is_none() {
                            *under = Some(Box::new(WorkspaceNotice::Action(text)));
                            *serial = self.registration_serial;
                        }
                    } else {
                        self.set_notice(WorkspaceNotice::Action(text), false);
                        self.registration_serial = self.notice_serial;
                    }
                }
                if workspace_changed {
                    for tab in self.snapshot.iter().flat_map(|current| &current.tabs) {
                        if let Some(color) = tab
                            .columns
                            .first()
                            .and_then(|column| self.pane_background(column))
                        {
                            self.leftmost_backgrounds.insert(tab.id.clone(), color);
                        }
                    }
                    self.leftmost_backgrounds.retain(|id, _| {
                        snapshot
                            .tabs
                            .iter()
                            .any(|tab| tab.id == *id && !tab.columns.is_empty())
                    });
                    let panes: HashSet<_> = snapshot
                        .tabs
                        .iter()
                        .flat_map(|tab| {
                            tab.panes().filter(move |pane| {
                                pane.stopped_reason.is_none()
                                    && (pane.live || tab.selected_pane.as_ref() == Some(&pane.id))
                            })
                        })
                        .map(|pane| pane.endpoint.as_slice())
                        .collect();
                    self.pane_backgrounds
                        .retain(|endpoint, _| panes.contains(endpoint.as_slice()));
                    for endpoint in panes {
                        self.pane_backgrounds.entry(endpoint.to_vec()).or_default();
                    }
                }
                self.quota_pace.observe(&snapshot);
                self.snapshot = Some(snapshot);
                self.unavailable = false;
                (
                    snapshot_changed || notice_cleared || registration_changed,
                    workspace_changed,
                )
            }
            WorkspaceResponse::Failure(failure) => {
                let notice = if failure.code == "no-attention" {
                    WorkspaceNotice::NoAttention(bounded(failure.detail))
                } else {
                    WorkspaceNotice::Action(bounded(format!(
                        "Eon {}: {}",
                        failure.code, failure.detail
                    )))
                };
                (self.set_notice(notice, false), false)
            }
            // The client exits on an ended generation before applying it.
            WorkspaceResponse::Ended(_) | WorkspaceResponse::Confirm(_) => (false, false),
            // Venus never reads, edits or sends to a terminal over EONW.
            WorkspaceResponse::Text(_)
            | WorkspaceResponse::Sent(_)
            | WorkspaceResponse::History(_)
            | WorkspaceResponse::Editing(_) => (false, false),
        }
    }

    /// Whether Eon was last unreachable, or refused every refresh after a failed Stop.
    #[must_use]
    pub fn unavailable(&self) -> bool {
        self.unavailable
    }

    #[must_use]
    pub fn notice_serial(&self) -> u64 {
        self.notice_serial
    }

    /// Mark the current notice as a refused action's answer, so it outranks older client notices.
    pub fn renew_notice(&mut self) -> bool {
        self.notice.is_some() && {
            self.next_serial();
            true
        }
    }

    /// Clear the empty-queue notice, which the next terminal input retires (VEN-C30).
    pub fn dismiss_no_attention(&mut self) -> bool {
        match &mut self.notice {
            Some(WorkspaceNotice::NoAttention(_)) => {
                self.notice = None;
                true
            }
            // Under the slow notice it no longer returns; what shows is unchanged.
            Some(WorkspaceNotice::Slow { under, .. })
                if matches!(under.as_deref(), Some(WorkspaceNotice::NoAttention(_))) =>
            {
                *under = None;
                false
            }
            _ => false,
        }
    }

    /// Refuse an action locally with the same lifetime as an Eon rejection.
    pub fn reject_action(&mut self, detail: impl Into<String>) -> bool {
        self.set_notice(WorkspaceNotice::Action(bounded(detail.into())), true)
    }

    /// After a failed Stop, Eon refuses every refresh until a Stop completes; `notice` says
    /// how to retry.
    pub fn stop_incomplete(&mut self, notice: String) -> bool {
        self.unavailable = true;
        self.set_notice(WorkspaceNotice::Action(bounded(notice)), false)
    }

    /// Mark Eon unavailable; `answers_action` when the failure itself answers a user action.
    pub fn mark_unavailable(&mut self, detail: impl Into<String>, answers_action: bool) -> bool {
        self.unavailable = true;
        let expired_quota = self.snapshot.as_mut().is_some_and(|snapshot| {
            let codex = snapshot.codex_quota.take().is_some();
            let claude = snapshot.claude_quota.take().is_some();
            let google = snapshot.google_quota.take().is_some();
            codex || claude || google
        });
        self.set_notice(
            WorkspaceNotice::Unavailable(bounded(detail.into())),
            answers_action,
        ) || expired_quota
    }

    /// Show that Eon is slow to answer, changing nothing else (VEN-C8); true when the notice is
    /// new. Before the first snapshot no window shows it, and while Eon is unavailable its
    /// notice says more, so either keeps what it has. The notice it covers is kept under it.
    pub fn mark_slow(&mut self) -> bool {
        if self.snapshot.is_none() || self.unavailable {
            return false;
        }
        if let Some(WorkspaceNotice::Slow { clear_at, .. }) = &mut self.notice {
            *clear_at = None;
            return false;
        }
        let notice = WorkspaceNotice::Slow {
            under: self.notice.take().map(Box::new),
            serial: self.notice_serial,
            clear_at: None,
        };
        self.set_notice(notice, true)
    }

    fn active_tab(&self) -> Option<&Tab> {
        let snapshot = self.snapshot()?;
        let id = &snapshot.active_tab;
        snapshot.tabs.iter().find(|tab| &tab.id == id)
    }

    #[must_use]
    pub fn active_attachment(&self) -> Option<(&[u8], bool)> {
        let snapshot = self.snapshot.as_ref()?;
        if let Some(popup) = active_popup(snapshot) {
            return popup
                .stopped_reason
                .is_none()
                .then_some((popup.endpoint.as_slice(), true));
        }
        let tab = self.active_tab()?;
        let selected = tab.selected_pane.as_ref()?;
        tab.panes()
            .find(|pane| pane.id == *selected && pane.stopped_reason.is_none())
            .map(|pane| (pane.endpoint.as_slice(), pane.live))
    }

    pub(crate) fn record_pane_background(
        &mut self,
        endpoint: Option<&[u8]>,
        scene: Option<&Scene>,
    ) {
        if let Some(scene) = scene
            && let Some(color) =
                endpoint.and_then(|endpoint| self.pane_backgrounds.get_mut(endpoint))
        {
            *color = Some(scene.background);
        }
    }

    fn pane_background(&self, column: &Column) -> Option<Color> {
        let pane = column
            .panes
            .iter()
            .find(|pane| pane.id == column.expanded)?;
        self.pane_backgrounds.get(&pane.endpoint).copied().flatten()
    }

    /// Colors in active-tab column order, including while a popup covers the columns.
    pub(crate) fn column_backgrounds(
        &self,
        covered_zoom: bool,
        sidebar_default: Option<Color>,
    ) -> Vec<Option<Color>> {
        let Some(tab) = self.active_tab() else {
            return Vec::new();
        };
        let covered_default = tab.selected_popup.as_ref().and(sidebar_default);
        let leftmost = tab
            .selected_popup
            .as_ref()
            .and_then(|_| self.leftmost_backgrounds.get(&tab.id).copied());
        let mut backgrounds: Vec<_> = tab
            .columns
            .iter()
            .enumerate()
            .filter(|(_, column)| {
                !covered_zoom || tab.selected_pane.as_ref() == Some(&column.expanded)
            })
            .map(|(index, column)| {
                self.pane_background(column)
                    .or(leftmost.filter(|_| index == 0))
                    .or(sidebar_default)
            })
            .collect();
        if backgrounds.is_empty()
            && let Some(default) = covered_default
        {
            backgrounds.push(Some(default));
        }
        backgrounds
    }

    /// The expanded pane of each visible column other than the selected one, as
    /// `(column index, endpoint, live)`; none while a popup covers the tab.
    #[must_use]
    pub fn column_attachments(&self) -> Vec<(usize, &[u8], bool)> {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Vec::new();
        };
        if active_popup(snapshot).is_some() {
            return Vec::new();
        }
        let Some(tab) = self.active_tab() else {
            return Vec::new();
        };
        tab.columns
            .iter()
            .enumerate()
            .filter(|(_, column)| tab.selected_pane.as_ref() != Some(&column.expanded))
            .filter_map(|(index, column)| {
                column
                    .panes
                    .iter()
                    .find(|pane| pane.id == column.expanded)
                    .filter(|pane| pane.stopped_reason.is_none())
                    .map(|pane| (index, pane.endpoint.as_slice(), pane.live))
            })
            .collect()
    }

    /// A notice that answers an action is new even when it repeats; a repeated poll result is not.
    fn set_notice(&mut self, notice: WorkspaceNotice, answers_action: bool) -> bool {
        let fresh = answers_action || self.notice.as_ref() != Some(&notice);
        self.notice = Some(notice);
        if fresh {
            self.next_serial();
        }
        fresh
    }

    fn next_serial(&mut self) {
        self.last_serial += 1;
        self.notice_serial = self.last_serial;
    }
}

impl Default for SessionModel {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionModel {
    #[must_use]
    pub fn new() -> Self {
        Self {
            reducer: FrameReducer::default(),
            scene: None,
            scroll_preview: None,
            connection: ConnectionState::Connecting,
            awaiting_current_frame: true,
            notices: Vec::with_capacity(4),
            attachment: next_attachment(),
            resources: Resources::default(),
            scene_build_ns: 0,
        }
    }

    #[must_use]
    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// The scene published by the current attachment, or `None` while detached or awaiting
    /// this attachment's first frame (VEN-C1).
    #[must_use]
    pub fn current_scene(&self) -> Option<&Scene> {
        self.scene
            .as_ref()
            .filter(|_| self.is_attached() && !self.awaiting_current_frame)
    }

    /// Charge measured scene construction to this model's next presentation.
    #[doc(hidden)]
    pub fn record_scene_build_ns(&mut self, ns: u64) {
        self.scene_build_ns += ns;
    }

    /// Scene work since the last successful presentation, consumed once by the diagnostic.
    #[doc(hidden)]
    pub fn take_scene_build_ns(&mut self) -> u64 {
        std::mem::take(&mut self.scene_build_ns)
    }

    /// Distance from live in the accepted viewport, independent of preview routing.
    #[must_use]
    pub fn rows_from_live(&self) -> Option<u64> {
        if !self.is_attached() || self.awaiting_current_frame {
            return None;
        }
        Some(self.reducer.current()?.scroll_position.rows_from_live)
    }

    #[must_use]
    pub fn scrollback_label(&self) -> Option<String> {
        if matches!(
            self.scroll_preview,
            Some(ScenePreview::TerminalOwned { .. })
        ) {
            return None;
        }
        let rows = self.rows_from_live()?;
        (rows > 0).then(|| format!("↓ {rows} row{}", if rows == 1 { "" } else { "s" }))
    }

    #[must_use]
    pub fn scroll_preview(&self) -> Option<&ScenePreview> {
        self.scroll_preview.as_ref()
    }

    /// Whether output may change the rows beside the accepted viewport. At live, output
    /// moves the history above it. Away from live, Orbit keeps the viewport pinned until
    /// its scrollback budget prunes the rows it shows, which moves it to the oldest
    /// retained row; there, each later prune replaces the rows it shows.
    #[must_use]
    pub fn preview_may_be_stale(&self) -> bool {
        self.reducer.current().is_some_and(|frame| {
            let position = frame.scroll_position;
            position.rows_from_live == 0 || position.rows_from_live == position.history_rows
        })
    }

    /// Release preview rows while keeping routing evidence until the next frame.
    pub fn clear_viewport_preview(&mut self) {
        if matches!(self.scroll_preview, Some(ScenePreview::Viewport { .. })) {
            self.scroll_preview = None;
        }
    }

    #[must_use]
    pub fn connection(&self) -> &ConnectionState {
        &self.connection
    }

    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notices.last().map(|notice| match notice {
            Notice::Orbit(_, detail) | Notice::Venus(_, detail) => detail.as_str(),
        })
    }

    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.connection == ConnectionState::Attached
    }

    /// The attachment whose resources this terminal holds: its current one while attached, and
    /// none once it detaches, exits or starts reconnecting (VEN-C31).
    #[must_use]
    pub fn image_attachment(&self) -> Option<u64> {
        self.is_attached().then_some(self.attachment)
    }

    pub(crate) fn holds_images(&self) -> bool {
        self.is_attached()
            && (self.resources.assembly.is_some()
                || !self.resources.complete.is_empty()
                || self.scene.as_ref().is_some_and(|scene| {
                    scene.graphics.attachment == self.attachment
                        && !scene.graphics.placements.is_empty()
                }))
    }

    #[must_use]
    pub fn awaiting_current_frame(&self) -> bool {
        self.awaiting_current_frame
    }

    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(
            self.connection,
            ConnectionState::Busy
                | ConnectionState::Incompatible { .. }
                | ConnectionState::Lost { .. }
                | ConnectionState::Replaced { .. }
                | ConnectionState::Exited { .. }
        )
    }

    pub fn apply(&mut self, message: ServerMessage) -> Result<Option<ModelEffect>, ModelError> {
        let connecting = matches!(self.connection, ConnectionState::Connecting);
        let attached = self.is_attached();
        match message {
            ServerMessage::Attached if connecting => {
                self.connection = ConnectionState::Attached;
                self.notices.clear();
            }
            ServerMessage::Frame(frame) if attached => {
                let preview_compatible = matches!(
                    self.scroll_preview.as_ref(),
                    Some(ScenePreview::Viewport { .. })
                ) && self.reducer.current().is_some_and(|current| {
                    current.dimensions == frame.dimensions
                        && current.screen == frame.screen
                        && current.colors.background == frame.colors.background
                        && current.colors.foreground == frame.colors.foreground
                        && current.colors.palette == frame.colors.palette
                });
                let frame = self.reducer.push(*frame).map_err(ModelError::Frame)?;
                let started = crate::transport::frame_time();
                let scene = Scene::from_frame(frame, self.attachment);
                self.record_scene_build_ns(crate::transport::frame_elapsed(started));
                self.accept_scene(scene);
                if !preview_compatible {
                    self.scroll_preview = None;
                }
                self.awaiting_current_frame = false;
            }
            ServerMessage::WheelOutcome(WheelOutcome::Viewport { frame, .. }) if attached => {
                let frame = self.reducer.push(*frame).map_err(ModelError::Frame)?;
                let started = crate::transport::frame_time();
                let scene = Scene::from_frame(frame, self.attachment);
                self.record_scene_build_ns(crate::transport::frame_elapsed(started));
                self.accept_scene(scene);
                self.scroll_preview = None;
                self.awaiting_current_frame = false;
            }
            ServerMessage::VerticalPreview(preview) if attached => {
                let frame = self
                    .reducer
                    .current()
                    .ok_or(ModelError::UnexpectedMessage)?;
                if preview.frame_revision != frame.revision {
                    return Ok(None);
                }
                self.scroll_preview =
                    Some(scene_preview(frame, preview.direction, preview.outcome)?);
            }
            ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned { requested_rows })
                if attached =>
            {
                let frame_revision = self
                    .reducer
                    .current()
                    .ok_or(ModelError::UnexpectedMessage)?
                    .revision;
                self.scroll_preview = Some(ScenePreview::TerminalOwned {
                    frame_revision,
                    direction: scroll_direction(requested_rows),
                });
            }
            ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                requested_rows,
                frame,
                next,
                ..
            }) if attached => {
                let preview =
                    scene_preview(frame.as_ref(), scroll_direction(requested_rows), next)?;
                let frame = self.reducer.push(*frame).map_err(ModelError::Frame)?;
                let started = crate::transport::frame_time();
                let scene = Scene::from_frame(frame, self.attachment);
                self.record_scene_build_ns(crate::transport::frame_elapsed(started));
                self.accept_scene(scene);
                self.scroll_preview = Some(preview);
                self.awaiting_current_frame = false;
            }
            ServerMessage::Accepted
            | ServerMessage::SelectionFinished { .. }
            | ServerMessage::WheelOutcome(WheelOutcome::TerminalRouted)
                if attached =>
            {
                self.clear_orbit_notice();
            }
            ServerMessage::Failure(failure) if connecting || attached => {
                let label = match failure.code {
                    FailureCode::InvalidInput => "rejected input",
                    FailureCode::Protocol => "protocol failure",
                    FailureCode::Terminal => "terminal failure",
                    FailureCode::PreviewSuperseded => return Ok(None),
                };
                self.clear_viewport_preview();
                self.clear_orbit_notice();
                self.notices.push(Notice::Orbit(
                    failure.code,
                    bounded(format!("Orbit {label}: {}", failure.detail)),
                ));
            }
            ServerMessage::Busy if connecting => {
                self.connection = ConnectionState::Busy;
                self.scroll_preview = None;
                self.notices.clear();
            }
            ServerMessage::Exited { code } if attached => {
                self.connection = ConnectionState::Exited { code };
                self.scroll_preview = None;
                self.notices.clear();
                self.resources = Resources::default();
            }
            ServerMessage::CopiedText { location, text } if attached => {
                self.clear_orbit_notice();
                return Ok(Some(ModelEffect::Clipboard(
                    ClipboardEffect::SelectionCopy { location, text },
                )));
            }
            ServerMessage::ClipboardWrite { location, text } if attached => {
                return Ok(Some(ModelEffect::Clipboard(
                    ClipboardEffect::TerminalWrite { location, text },
                )));
            }
            ServerMessage::ResourceAnnounce(_)
            | ServerMessage::ResourceChunk(_)
            | ServerMessage::ResourceRetire { .. }
                if attached =>
            {
                return self.apply_resource(message).inspect_err(|_| {
                    self.resources.assembly = None;
                });
            }
            _ => return Err(ModelError::UnexpectedMessage),
        }
        Ok(None)
    }

    fn apply_resource(
        &mut self,
        message: ServerMessage,
    ) -> Result<Option<ModelEffect>, ModelError> {
        if self.reducer.current().is_none() {
            return Err(ModelError::Resource(
                "resource message before the first frame",
            ));
        }
        match message {
            ServerMessage::ResourceAnnounce(announce) => self.resources.announce(announce)?,
            ServerMessage::ResourceChunk(chunk) => {
                if let Some(assembly) = self.resources.chunk(chunk)? {
                    let announce = assembly.announce;
                    return Ok(Some(ModelEffect::Resource(ImageResource {
                        attachment: self.attachment,
                        resource: announce.resource,
                        format: announce.format,
                        width: announce.width,
                        height: announce.height,
                        pixels: assembly.pixels,
                    })));
                }
            }
            ServerMessage::ResourceRetire { resource } => {
                self.resources.retire(resource)?;
                return Ok(Some(ModelEffect::Retired(ImageKey {
                    attachment: self.attachment,
                    resource,
                })));
            }
            _ => return Err(ModelError::UnexpectedMessage),
        }
        Ok(None)
    }

    /// Show a frame's scene, with the notice for placements it left out while it leaves them out.
    fn accept_scene(&mut self, scene: Scene) {
        let omitted = scene.graphics.placements_omitted;
        self.scene = Some(scene);
        let shown = self
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::Venus(LocalNoticeSource::Images, _)));
        if omitted && !shown {
            self.set_venus_notice(LocalNoticeSource::Images, OMITTED_IMAGES);
        } else if !omitted {
            self.clear_venus_notice(LocalNoticeSource::Images);
        }
    }

    pub fn mark_incompatible(&mut self, version: u16) {
        self.end(ConnectionState::Incompatible { version });
    }

    pub fn mark_lost(&mut self, detail: impl Into<String>) {
        let detail = bounded(detail.into());
        self.end(ConnectionState::Lost { detail });
    }

    /// Another process took the endpoint. The way back depends on the window, which words it.
    pub fn mark_replaced(&mut self, detail: impl Into<String>) {
        let detail = bounded(detail.into());
        self.end(ConnectionState::Replaced { detail });
    }

    fn end(&mut self, connection: ConnectionState) {
        if self.is_terminal() {
            return;
        }
        self.connection = connection;
        self.scroll_preview = None;
        self.notices.clear();
        self.resources = Resources::default();
    }

    pub fn mark_lost_preserving_constraining_notice(&mut self, detail: impl Into<String>) {
        if self.is_terminal() {
            return;
        }
        self.connection = ConnectionState::Lost {
            detail: bounded(detail.into()),
        };
        self.scroll_preview = None;
        self.notices.retain(|notice| {
            matches!(
                notice,
                Notice::Orbit(FailureCode::Protocol | FailureCode::Terminal, _)
            )
        });
        self.resources = Resources::default();
    }

    /// Start a new attachment, which discards the old one's resources and identities.
    pub fn prepare_reconnect(&mut self) {
        self.scene_build_ns = 0;
        self.reducer = FrameReducer::default();
        self.connection = ConnectionState::Connecting;
        self.awaiting_current_frame = true;
        self.scroll_preview = None;
        self.notices.clear();
        self.attachment = next_attachment();
        self.resources = Resources::default();
    }

    pub fn set_venus_notice(&mut self, source: LocalNoticeSource, detail: impl Into<String>) {
        if self.is_terminal() {
            return;
        }
        self.clear_venus_notice(source);
        self.notices
            .push(Notice::Venus(source, bounded(detail.into())));
    }

    pub fn clear_venus_notice(&mut self, source: LocalNoticeSource) -> bool {
        let previous_len = self.notices.len();
        self.notices
            .retain(|notice| !matches!(notice, Notice::Venus(owner, _) if *owner == source));
        self.notices.len() != previous_len
    }

    fn clear_orbit_notice(&mut self) {
        self.notices
            .retain(|notice| !matches!(notice, Notice::Orbit(_, _)));
    }
}

fn scroll_direction(rows: i16) -> orbit_protocol::session::VerticalDirection {
    if rows < 0 {
        orbit_protocol::session::VerticalDirection::Up
    } else {
        orbit_protocol::session::VerticalDirection::Down
    }
}

fn scene_preview(
    frame: &orbit_protocol::Frame,
    direction: orbit_protocol::session::VerticalDirection,
    outcome: PreviewOutcome,
) -> Result<ScenePreview, ModelError> {
    Ok(match outcome {
        PreviewOutcome::TerminalRouted => ScenePreview::TerminalOwned {
            frame_revision: frame.revision,
            direction,
        },
        PreviewOutcome::Viewport {
            cols,
            edge_reached,
            rows,
        } => {
            if cols != frame.dimensions.cols || rows.len() > usize::from(frame.dimensions.rows) {
                return Err(ModelError::UnexpectedMessage);
            }
            ScenePreview::Viewport {
                frame_revision: frame.revision,
                direction,
                edge_reached,
                rows: rows
                    .iter()
                    .map(|row| DrawRow::from_protocol(row, frame))
                    .collect(),
            }
        }
    })
}

fn next_attachment() -> u64 {
    NEXT_ATTACHMENT.fetch_add(1, Ordering::Relaxed)
}

fn bounded(mut detail: String) -> String {
    const MAX_CHARS: usize = 1024;
    if let Some((index, _)) = detail.char_indices().nth(MAX_CHARS) {
        detail.truncate(index);
        detail.push('…');
    }
    detail
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eon_workspace_protocol::v53::{
        self as workspace, CodexQuota, CodexQuotaState, Failure, Pane, PopupEntry, PopupKey,
        Shortcut, Tab,
    };

    #[test]
    fn pane_label_updates_keep_notices_and_attachment_identity() {
        let mut snapshot = Snapshot {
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
            workspaces: vec![workspace::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                pending: false,
                selected_pane: Some("p1".into()),
                selected_popup: None,
                columns: vec![workspace::Column {
                    expanded: "p1".into(),
                    panes: vec![Pane {
                        stopped_reason: None,
                        id: "p1".into(),
                        label: "p1  shell".into(),
                        pinned_name: None,
                        tag: None,
                        session: "terminal-1".into(),
                        endpoint: b"/tmp/p1.sock".to_vec(),
                        live: true,
                        attention: None,
                    }],
                }],
                popups: vec![],
                attention_rollup: None,
            }],
            geometry: workspace::PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![],
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: workspace::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        model.reject_action("keep this notice");
        let attachment = model
            .active_attachment()
            .map(|(endpoint, live)| (endpoint.to_vec(), live));
        let before = snapshot.clone();
        snapshot.tabs[0].columns[0].panes[0].tag = Some("work".into());
        assert!(labels_only_change(&before, &snapshot));
        assert!(attention_only_change(&before, &snapshot));
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (true, false)
        );
        assert_eq!(model.notice(), Some("keep this notice"));
        snapshot.tabs[0].columns[0].panes[0].label = "p1  Review · ../repo".into();
        snapshot.tabs[0].columns[0].panes[0].pinned_name = Some("Review".into());
        snapshot.busy = Some(workspace::BusyTerminals {
            terminals: vec![],
            omitted: 1,
        });
        assert!(labels_only_change(&before, &snapshot), "busy moves nothing");
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot)),
            (true, false)
        );
        assert_eq!(model.notice(), Some("keep this notice"));
        assert_eq!(
            model
                .active_attachment()
                .map(|(endpoint, live)| (endpoint.to_vec(), live)),
            attachment
        );
    }

    #[test]
    fn refused_actions_are_new_notices_but_repeated_polls_are_not() {
        let mut model = WorkspaceModel::default();
        model.reject_action("refused");
        let first = model.notice_serial();
        assert!(model.reject_action("refused"), "a repeated refusal is new");
        assert!(model.notice_serial() > first);
        model.mark_unavailable("full", true);
        let queued = model.notice_serial();
        assert!(
            model.mark_unavailable("full", true),
            "so is a queue refusal"
        );
        assert!(model.notice_serial() > queued);
        model.mark_unavailable("gone", false);
        let unavailable = model.notice_serial();
        model.mark_unavailable("gone", false);
        assert_eq!(
            model.notice_serial(),
            unavailable,
            "a retry poll is no new notice"
        );
        model.stop_incomplete("Quit did not finish.".into());
        let polled = model.notice_serial();
        assert!(!model.stop_incomplete("Quit did not finish.".into()));
        assert_eq!(
            model.notice_serial(),
            polled,
            "nor is a repeated poll failure"
        );
        assert!(model.renew_notice(), "an action's refusal renews it");
        assert!(model.notice_serial() > polled);
    }

    #[test]
    fn unavailable_follows_lost_connections_and_refused_refreshes() {
        let failure = |code: &str| {
            WorkspaceResponse::Failure(Failure {
                checkpoint: None,
                code: code.into(),
                detail: "failed".into(),
            })
        };
        let mut model = WorkspaceModel::default();
        model.apply(failure("edge"));
        assert!(!model.unavailable(), "a refused action says nothing of Eon");
        model.mark_unavailable("gone", false);
        assert!(model.unavailable());
        model.reject_action("refused");
        assert!(model.unavailable(), "a later notice keeps Eon unavailable");
        let mut model = WorkspaceModel::default();
        model.stop_incomplete("Quit did not finish.".into());
        assert!(
            model.unavailable(),
            "after a failed Stop, Eon refuses every refresh"
        );
        assert_eq!(model.notice(), Some("Quit did not finish."));
    }

    /// A workspace of two tabs whose snapshot carries both quotas.
    #[test]
    fn recovered_registration_notice_keeps_the_terminal_available() {
        let mut snapshot = quota_snapshot();
        snapshot.workspaces[0].persistent_id = None;
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        assert!(!model.unavailable());
        snapshot.workspaces[0].registration_error = Some(Failure {
            checkpoint: None,
            code: "registry-busy".into(),
            detail: "registry held".into(),
        });
        assert!(model.apply(WorkspaceResponse::Snapshot(snapshot.clone())).0);
        assert_eq!(model.notice(), Some("Eon registry-busy: registry held"));
        assert!(!model.unavailable());
        assert_eq!(focused_terminal(model.snapshot().unwrap()), Some("pane-1"));
        snapshot.workspaces[0].persistent_id = Some("confirmed".into());
        snapshot.workspaces[0].registration_error = None;
        assert!(model.apply(WorkspaceResponse::Snapshot(snapshot)).0);
        assert_eq!(model.notice(), None);
        assert!(!model.unavailable());
    }

    #[test]
    fn focus_echo_changes_no_local_selection_or_presentation() {
        let mut snapshot = quota_snapshot();
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        let attachment = model
            .active_attachment()
            .map(|(endpoint, live)| (endpoint.to_vec(), live));
        snapshot.focus = Some(eon_workspace_protocol::v53::Focus {
            window_focused: Some(true),
            target: None,
        });
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot)),
            (false, false)
        );
        assert_eq!(
            model
                .active_attachment()
                .map(|(endpoint, live)| (endpoint.to_vec(), live)),
            attachment
        );
    }

    #[test]
    fn release_only_snapshot_refreshes_the_view() {
        let mut snapshot = quota_snapshot();
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        model.reject_action("keep this notice");

        snapshot.released_shortcuts.insert("Alt+M").unwrap();
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (true, false)
        );
        assert_eq!(model.notice(), Some("keep this notice"));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/orbit.sock"[..], true))
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot)),
            (false, false)
        );
    }

    /// A workspace of two tabs whose snapshot carries both quotas.
    pub(crate) fn reg_error(detail: &str) -> Option<Failure> {
        let (code, detail) = ("reg".into(), detail.into());
        Some(Failure {
            checkpoint: None,
            code,
            detail,
        })
    }

    pub(crate) fn quota_snapshot() -> Snapshot {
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
                tab_count: 2,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            tabs: vec![
                Tab {
                    inert: false,
                    pending: false,
                    selected_popup: None,
                    popups: Vec::new(),
                    id: "t1".into(),
                    directory: b"/tmp/eon".to_vec(),
                    selected_pane: Some("pane-1".into()),
                    columns: vec![eon_workspace_protocol::v53::Column {
                        panes: vec![Pane {
                            stopped_reason: None,
                            label: "pane-1".into(),
                            pinned_name: None,
                            tag: None,
                            id: "pane-1".into(),
                            session: "terminal-1".into(),
                            endpoint: b"/run/eon/orbit.sock".to_vec(),
                            live: true,
                            attention: None,
                        }],
                        expanded: "pane-1".into(),
                    }],
                    attention_rollup: None,
                },
                Tab {
                    inert: false,
                    pending: false,
                    selected_popup: None,
                    popups: Vec::new(),
                    id: "t2".into(),
                    directory: b"/tmp/nova".to_vec(),
                    selected_pane: Some("pane-2".into()),
                    columns: vec![eon_workspace_protocol::v53::Column {
                        panes: vec![Pane {
                            stopped_reason: None,
                            label: "pane-2".into(),
                            pinned_name: None,
                            tag: None,
                            id: "pane-2".into(),
                            session: "terminal-2".into(),
                            endpoint: b"/run/eon/nova.sock".to_vec(),
                            live: true,
                            attention: None,
                        }],
                        expanded: "pane-2".into(),
                    }],
                    attention_rollup: None,
                },
            ],
            geometry: eon_workspace_protocol::v53::PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            codex_quota: Some(CodexQuota {
                state: CodexQuotaState::Blocked,
                observed_at: 1_800_000_000,
                windows: Vec::new(),
            }),
            claude_quota: Some(workspace::ClaudeQuota {
                state: workspace::ClaudeQuotaState::Fresh,
                observed_at: 1_800_000_000,
                windows: vec![workspace::QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 98,
                    resets_at: Some(1_800_001_000),
                    scope: None,
                }],
            }),
            sidebar: workspace::Sidebar::Open,
            attention_queue: Vec::new(),
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
        }
    }

    #[test]
    fn a_slow_answer_shows_its_notice_and_changes_nothing_else() {
        let snapshot = quota_snapshot();
        let mut model = WorkspaceModel::default();
        assert!(
            !model.mark_slow(),
            "no window shows it before the first snapshot"
        );
        assert_eq!(model.notice(), None);

        let snap = || WorkspaceResponse::Snapshot(snapshot.clone());
        model.apply(snap());
        let before = model.notice_serial();
        assert!(model.mark_slow());
        assert_eq!(model.notice(), Some(SLOW_NOTICE));
        assert!(
            model.notice_serial() > before,
            "the first report is a new notice"
        );
        assert!(!model.unavailable(), "the workspace stays available");
        assert_eq!(
            model.snapshot(),
            Some(&snapshot),
            "quotas and the rest of the snapshot stay"
        );
        let slow = model.notice_serial();
        assert!(!model.mark_slow(), "a repeated report is no new notice");
        assert_eq!(model.notice_serial(), slow);

        let t0 = Instant::now();
        assert!(
            model.apply_at(snap(), t0) == (false, false) && model.notice() == Some(SLOW_NOTICE)
        );
        assert_eq!(model.apply_at(snap(), t0 + SLOW_NOTICE_HOLD), (true, false));
        assert_eq!(model.notice(), None);

        model.mark_unavailable("Eon is not answering.", false);
        let unavailable = model.notice_serial();
        assert!(
            !model.mark_slow(),
            "an unavailable workspace keeps its notice"
        );
        assert_eq!(model.notice(), Some("Eon is not answering."));
        assert_eq!(model.notice_serial(), unavailable);
        assert!(model.unavailable());
    }

    #[test]
    fn the_slow_notice_keeps_the_notice_it_covers() {
        let snapshot = quota_snapshot();
        let mut changed = snapshot.clone();
        changed.active_tab = "t2".into();
        let empty_queue = || {
            WorkspaceResponse::Failure(Failure {
                checkpoint: None,
                code: "no-attention".into(),
                detail: "No agent needs attention".into(),
            })
        };
        let snap = |s: &Snapshot| WorkspaceResponse::Snapshot(s.clone());
        let t0 = Instant::now();
        let clear = |m: &mut WorkspaceModel, s: &Snapshot, first: (bool, bool)| {
            let slow = m.notice_serial();
            assert_eq!(m.apply_at(snap(s), t0), first);
            assert_eq!((m.notice(), m.notice_serial()), (Some(SLOW_NOTICE), slow));
            assert_eq!(m.apply_at(snap(s), t0 + SLOW_NOTICE_HOLD), (true, false));
        };
        let mut model = WorkspaceModel::default();
        model.apply(snap(&snapshot));

        for refused in [true, false] {
            if refused {
                model.reject_action("refused");
            } else {
                model.apply(empty_queue());
            }
            let shown = model.notice().unwrap().to_owned();
            let own = model.notice_serial();
            assert!(model.mark_slow());
            let slow = model.notice_serial();
            assert!(slow > own, "the slow notice is newer");
            clear(&mut model, &snapshot, (false, false));
            assert_eq!(
                model.notice(),
                Some(shown.as_str()),
                "an unchanged snapshot shows the covered notice again"
            );
            assert_eq!(
                model.notice_serial(),
                own,
                "with its own serial, as no new notice"
            );
            model.reject_action("later");
            assert!(
                model.notice_serial() > slow,
                "a later notice takes a serial never given before"
            );
            model.apply(snap(&changed));
            model.apply(snap(&snapshot));
            if refused {
                model.reject_action("refused");
            } else {
                model.apply(empty_queue());
            }

            assert!(model.mark_slow());
            clear(&mut model, &changed, (true, true));
            assert_eq!(model.notice(), None, "a structure change retires covered");
            model.apply(snap(&snapshot));
        }

        model.apply(empty_queue());
        model.mark_slow();
        assert!(!model.dismiss_no_attention(), "the slow notice still shows");
        assert_eq!(model.notice(), Some(SLOW_NOTICE));
        clear(&mut model, &snapshot, (false, false));
        assert_eq!(
            model.notice(),
            None,
            "terminal input retired the covered notice"
        );
        let mut reg = snapshot.clone();
        reg.workspaces[0].registration_error = reg_error("bad");
        model.apply(snap(&reg));
        let own = model.notice_serial();
        assert!(model.mark_slow());
        reg.active_tab = "t2".into();
        clear(&mut model, &reg, (true, true));
        assert!(model.notice() == Some("Eon reg: bad") && model.notice_serial() == own);
        assert!(model.mark_slow());
        reg.workspaces[0].registration_error = reg_error("worse");
        assert_eq!(model.apply_at(snap(&reg), t0), (true, false));
        assert_eq!(model.notice(), Some("Eon reg: worse"));
        assert!(model.mark_slow());
        clear(&mut model, &changed, (true, false));
        assert_eq!(model.notice(), None, "resolved registration stays retired");
    }

    #[test]
    fn quota_refresh_and_workspace_failures_preserve_structure() {
        let snapshot = quota_snapshot();
        let mut model = WorkspaceModel::default();

        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (true, true)
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (false, false)
        );
        let mut refreshed_quota = snapshot.clone();
        refreshed_quota.codex_quota.as_mut().unwrap().observed_at += 1;
        refreshed_quota.claude_quota.as_mut().unwrap().observed_at += 1;
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(refreshed_quota.clone())),
            (true, false),
            "quota-only refreshes are not structural workspace changes"
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Failure(Failure {
                checkpoint: None,
                code: "edge".into(),
                detail: "there is no pane above the selected pane".into(),
            })),
            (true, false)
        );

        assert_eq!(model.snapshot(), Some(&refreshed_quota));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/orbit.sock"[..], true))
        );
        assert_eq!(
            model.notice(),
            Some("Eon edge: there is no pane above the selected pane")
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(refreshed_quota.clone())),
            (false, false),
            "an unchanged poll must not dismiss an action failure"
        );
        assert!(model.notice().is_some());
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (true, false)
        );
        assert!(model.notice().is_some(), "quota updates retain the failure");
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (false, false)
        );
        // The workspace label's name and count repaint the bar, and leave the shown
        // workspace's navigation, attachments and notice as they were (EON-C33).
        let mut summaries = snapshot.clone();
        summaries.workspaces[0].name = Some("renamed".into());
        summaries.workspaces.push(workspace::WorkspaceInfo {
            id: "s2".into(),
            persistent_id: Some(format!("ps-{:048x}", 2)),
            registration_error: None,
            name: None,
            tab_count: 3,
            attention: None,
            recency: 0,
        });
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(summaries.clone())),
            (true, false),
            "the workspace label's inputs repaint the bar"
        );
        assert_eq!(model.snapshot(), Some(&summaries));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/orbit.sock"[..], true))
        );
        assert!(
            model.notice().is_some(),
            "workspace label edits retain the action failure"
        );
        let mut hidden = summaries.clone();
        hidden.workspaces[1].name = Some("notes".into());
        hidden.workspaces[1].tab_count = 1;
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(hidden.clone())),
            (false, false),
            "hidden workspace edits do not invalidate the shown view"
        );
        assert_eq!(model.snapshot(), Some(&hidden));
        assert!(
            model.notice().is_some(),
            "hidden workspace edits retain the action failure"
        );
        // A hidden workspace's attention repaints only the bar, when the label's badge flips.
        let mut working = hidden.clone();
        working.workspaces[1].attention = Some(workspace::AttentionState::Working);
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(working.clone())),
            (false, false),
            "attention short of needs input shows nowhere"
        );
        let mut waiting = working.clone();
        waiting.workspaces[1].attention = Some(workspace::AttentionState::NeedsInput);
        assert!(attention_only_change(&working, &waiting));
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(waiting)),
            (true, false),
            "the badge repaints the bar"
        );
        assert!(
            model.notice().is_some(),
            "a hidden workspace's attention retains the action failure"
        );
        let mut attention = snapshot.clone();
        attention.tabs[1].columns[0].panes[0].attention = Some(workspace::Attention {
            state: workspace::AttentionState::Unavailable,
            record: None,
        });
        attention.tabs[1].attention_rollup = Some(workspace::AttentionState::Unavailable);
        assert!(attention_only_change(&snapshot, &attention));
        let mut combined = attention.clone();
        combined.workspaces[0].tab_count = 5;
        assert!(
            attention_only_change(&snapshot, &combined),
            "unpainted workspace metadata must not retire a held link during an attention refresh"
        );
        combined.workspaces = summaries.workspaces.clone();
        assert!(
            !attention_only_change(&snapshot, &combined),
            "the workspace label's width moves the tabs"
        );
        assert!(!attention_only_change(&snapshot, &snapshot));
        attention.sidebar = workspace::Sidebar::Closed;
        assert!(
            !attention_only_change(&snapshot, &attention),
            "the sidebar moves the content area"
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(attention)),
            (true, false),
            "attention and sidebar refreshes are not structural workspace changes"
        );
        assert!(
            model.notice().is_some(),
            "attention updates retain the failure"
        );

        let agent = |state, message: &str| {
            let mut next = snapshot.clone();
            next.tabs[1].columns[0].panes[0].attention = Some(workspace::Attention {
                state,
                record: Some(workspace::AttentionRecord {
                    kind: None,
                    progress: None,
                    app: "claude-code".into(),
                    name: String::new(),
                    title: String::new(),
                    message: message.into(),
                    changed_at: 0,
                    stale: false,
                    others: 0,
                }),
            });
            if state == workspace::AttentionState::NeedsInput {
                next.attention_queue.push(workspace::QueueEntry {
                    workspace: next.workspace.clone(),
                    tab: next.tabs[1].id.clone(),
                    target: next.tabs[1].columns[0].panes[0].id.clone(),
                    attention: next.tabs[1].columns[0].panes[0].attention.clone().unwrap(),
                });
            }
            next
        };
        let mut working = agent(workspace::AttentionState::Working, "Reading");
        let mut waiting = agent(workspace::AttentionState::NeedsInput, "Allow?");
        for sidebar in [
            workspace::Sidebar::Open,
            workspace::Sidebar::Closed,
            workspace::Sidebar::Off,
        ] {
            working.sidebar = sidebar;
            waiting.sidebar = sidebar;
            assert!(
                attention_only_change(&working, &waiting),
                "queue updates move no geometry"
            );
        }
        // An agent's title also names its attention record.
        let mut titled = working.clone();
        titled.busy = Some(workspace::BusyTerminals {
            terminals: vec![],
            omitted: 1,
        });
        let pane = &mut titled.tabs[1].columns[0].panes[0];
        pane.label = "pane-2  Review".into();
        let record = pane.attention.as_mut().unwrap().record.as_mut();
        record.unwrap().name = "Review".into();
        assert!(
            attention_only_change(&working, &titled),
            "busy moves nothing"
        );
        working.workspaces.push(workspace::WorkspaceInfo {
            id: "s2".into(),
            persistent_id: Some(format!("ps-{:048x}", 2)),
            registration_error: None,
            name: None,
            tab_count: 1,
            attention: None,
            recency: 1,
        });
        let mut hidden = working.clone();
        hidden.workspaces[1].attention = Some(workspace::AttentionState::NeedsInput);
        hidden.attention_queue = waiting.attention_queue.clone();
        hidden.attention_queue[0].workspace = "s2".into();
        assert!(
            attention_only_change(&working, &hidden),
            "a hidden queue entry moves no geometry"
        );
        let mut labels = hidden.clone();
        labels.tabs[0].columns[0].panes[0].label = "pane-1  Review".into();
        assert!(
            labels_only_change(&working, &labels),
            "a hidden queue entry does not change label geometry"
        );
        model.apply(WorkspaceResponse::Snapshot(agent(
            workspace::AttentionState::Working,
            "Reading",
        )));
        assert_eq!(
            model.apply(WorkspaceResponse::Failure(Failure {
                checkpoint: None,
                code: "no-attention".into(),
                detail: "No agent needs attention".into(),
            })),
            (true, false)
        );
        assert_eq!(model.notice(), Some("No agent needs attention"));
        assert!(model.dismiss_no_attention(), "terminal input retires it");
        assert!(!model.dismiss_no_attention());
        model.apply(WorkspaceResponse::Failure(Failure {
            checkpoint: None,
            code: "no-attention".into(),
            detail: "No agent needs attention".into(),
        }));
        model.apply(WorkspaceResponse::Snapshot(agent(
            workspace::AttentionState::Working,
            "Editing",
        )));
        assert_eq!(
            model.notice(),
            Some("No agent needs attention"),
            "a working agent's new message keeps the empty-queue notice"
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(agent(
                workspace::AttentionState::NeedsInput,
                "Editing",
            ))),
            (true, false)
        );
        assert_eq!(
            model.notice(),
            None,
            "an attention state change retires the empty-queue notice"
        );
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
            (true, false)
        );
        model.apply(WorkspaceResponse::Failure(Failure {
            checkpoint: None,
            code: "edge".into(),
            detail: "there is no pane above the selected pane".into(),
        }));
        assert!(
            !model.dismiss_no_attention(),
            "terminal input keeps other rejections"
        );

        let mut selected = snapshot.clone();
        selected.active_tab = "t2".into();
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(selected)),
            (true, true)
        );
        assert_eq!(
            model.notice(),
            None,
            "a changed workspace retires the failure"
        );

        assert!(model.mark_unavailable("Cannot connect to Eon", false));
        assert!(model.unavailable());
        assert!(model.snapshot().unwrap().codex_quota.is_none());
        assert!(model.snapshot().unwrap().claude_quota.is_none());
        assert!(!model.mark_unavailable("Cannot connect to Eon", false));
        let recovered = model.snapshot().unwrap().clone();
        assert_eq!(
            model.apply(WorkspaceResponse::Snapshot(recovered)),
            (true, false)
        );
        assert_eq!(
            model.notice(),
            None,
            "an identical snapshot proves reconnection"
        );
        assert!(!model.unavailable());

        let mut offline = snapshot.clone();
        offline.tabs[0].columns[0].panes[0].live = false;
        model.apply(WorkspaceResponse::Snapshot(offline));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/orbit.sock"[..], false))
        );
    }

    #[test]
    fn independent_pending_pair_tabs_attach_only_the_active_endpoint() {
        let pending = |number: usize| Tab {
            inert: false,
            id: format!("t{number}"),
            directory: b"/tmp".to_vec(),
            pending: true,
            selected_pane: None,
            selected_popup: Some(format!("u{number}")),
            columns: Vec::new(),
            popups: vec![Popup {
                stopped_reason: None,
                catalog_missing: false,
                launch_directory: None,
                saved_label: None,
                id: format!("u{number}"),
                entry: "files".into(),
                session: format!("terminal-{number}"),
                endpoint: format!("/run/eon/terminal-{number}.sock").into_bytes(),
                attention: None,
            }],
            attention_rollup: None,
        };
        let mut snapshot = Snapshot {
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
                tab_count: 2,
                attention: None,
                recency: 0,
            }],
            active_tab: "t2".into(),
            geometry: workspace::PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![
                PopupEntry {
                    id: "project".into(),
                    label: "Quick search".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: workspace::ALT,
                        key: "KeyZ".into(),
                    }),
                },
                PopupEntry {
                    id: "files".into(),
                    label: "Files".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: workspace::ALT | workspace::SHIFT,
                        key: "KeyY".into(),
                    }),
                },
            ],
            tabs: vec![pending(1), pending(2)],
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
        let wire =
            workspace::encode_response(&WorkspaceResponse::Snapshot(snapshot.clone())).unwrap();
        let mut model = WorkspaceModel::default();
        model.apply(workspace::decode_response(&wire).unwrap());
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/terminal-2.sock"[..], true))
        );

        snapshot.active_tab = "t1".into();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/terminal-1.sock"[..], true))
        );

        snapshot.tabs.remove(0);
        snapshot.workspaces[0].tab_count = snapshot.tabs.len();
        snapshot.active_tab = "t2".into();
        model.apply(WorkspaceResponse::Snapshot(snapshot));
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/terminal-2.sock"[..], true))
        );
    }

    #[test]
    fn other_columns_attach_their_expanded_panes_until_a_popup_covers_the_tab() {
        let pane = |id: &str, live| Pane {
            stopped_reason: None,
            label: id.into(),
            pinned_name: None,
            tag: None,
            id: id.into(),
            session: format!("terminal-{id}"),
            endpoint: format!("/run/eon/{id}.sock").into_bytes(),
            live,
            attention: None,
        };
        let column = |panes: Vec<Pane>, expanded: &str| workspace::Column {
            panes,
            expanded: expanded.into(),
        };
        let mut snapshot = Snapshot {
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
            active_tab: "t1".into(),
            geometry: workspace::PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                pending: false,
                selected_pane: Some("x".into()),
                selected_popup: None,
                columns: vec![
                    column(vec![pane("a", true)], "a"),
                    column(vec![pane("x", true), pane("y", true)], "x"),
                    column(vec![pane("c", true), pane("d", false)], "d"),
                ],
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
            sidebar: eon_workspace_protocol::v53::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        assert_eq!(
            model.column_attachments(),
            [
                (0, &b"/run/eon/a.sock"[..], true),
                (2, &b"/run/eon/d.sock"[..], false),
            ]
        );
        assert_eq!(
            model.active_attachment(),
            Some((&b"/run/eon/x.sock"[..], true))
        );

        snapshot.tabs[0].popups = vec![Popup {
            stopped_reason: None,
            catalog_missing: false,
            launch_directory: None,
            saved_label: None,
            id: "u1".into(),
            entry: "files".into(),
            session: "popup".into(),
            endpoint: b"/run/eon/popup.sock".to_vec(),
            attention: None,
        }];
        snapshot.tabs[0].selected_popup = Some("u1".into());
        model.apply(WorkspaceResponse::Snapshot(snapshot));
        assert!(model.column_attachments().is_empty());
    }
}

#[cfg(test)]
mod google_quota_tests {
    use super::*;
    use crate::scene::tests::bar::google_snapshot;
    use eon_workspace_protocol::v53 as workspace;

    #[test]
    fn google_only_refresh_preserves_workspace_structure_and_notice() {
        let mut snapshot = google_snapshot();
        snapshot.google_quota = None;
        let mut model = WorkspaceModel::default();
        model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
        model.reject_action("kept refusal");
        let attachment = model.active_attachment().map(|(e, l)| (e.to_vec(), l));
        let mut refreshed = google_snapshot().google_quota;
        refreshed.as_mut().unwrap().observed_at += 1;
        refreshed.as_mut().unwrap().windows[0].remaining_percent = 61;
        for quota in [google_snapshot().google_quota, refreshed, None] {
            snapshot.google_quota = quota;
            assert_eq!(
                model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
                (true, false)
            );
            assert_eq!(
                model.apply(WorkspaceResponse::Snapshot(snapshot.clone())),
                (false, false)
            );
            assert_eq!(model.notice(), Some("kept refusal"));
            assert_eq!(
                model.active_attachment().map(|(e, l)| (e.to_vec(), l)),
                attachment
            );
        }
    }

    #[test]
    fn workspace_loss_clears_google_quota_with_other_providers() {
        for mixed in [false, true] {
            let mut snapshot = google_snapshot();
            if mixed {
                let mut window = snapshot.google_quota.as_ref().unwrap().windows[0].clone();
                window.scope = None;
                snapshot.codex_quota = Some(workspace::CodexQuota {
                    state: workspace::CodexQuotaState::Fresh,
                    observed_at: 1_000_000,
                    windows: vec![window.clone()],
                });
                snapshot.claude_quota = Some(workspace::ClaudeQuota {
                    state: workspace::ClaudeQuotaState::Fresh,
                    observed_at: 1_000_000,
                    windows: vec![window],
                });
            }
            let mut model = WorkspaceModel::default();
            model.apply(WorkspaceResponse::Snapshot(snapshot.clone()));
            assert!(model.mark_unavailable("lost", false));
            let lost = model.snapshot().unwrap();
            assert!(
                lost.google_quota.is_none()
                    && lost.codex_quota.is_none()
                    && lost.claude_quota.is_none()
            );
            assert_eq!(lost.tabs, snapshot.tabs);
            assert!(!model.mark_unavailable("lost", false));
        }
    }
}
