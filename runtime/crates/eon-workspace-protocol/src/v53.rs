//! Eon-owned values and bounded EONW v53 codec for local workspace clients.
//!
//! Every message is a 12-byte header (`EONW`, little-endian version, kind,
//! zero flags, little-endian payload length) followed by its payload.
//! Strings and byte fields carry a little-endian `u16` length prefix, except
//! pasted, visible and history terminal text, which carry a `u32` one. Every
//! message is at most 2 MiB, except a `History` response.
//! The checked cursor and explicit little-endian fields follow Orbit's
//! codec in `orbit/crates/protocol/src/lib.rs`.
//!
//! Snapshot's optional Google quota/failure records are independent of Codex
//! and Claude. Google permits only fresh/stale readings with one to six
//! scoped windows, 300/10080-minute periods and unique scope/period pairs.
//! Scopes are nonempty, control-free and at most 32 UTF-8 bytes; percentages
//! are 0–100 and supplied resets strictly follow the nonzero observation.
//! Times remain Unix seconds. Older versions are rejected, not reinterpreted;
//! adopting this wire never stops a live generation.

use crate::ids;
pub use crate::ids::valid_generation;
use std::{collections::HashSet, fmt, str};

use crate::shortcuts::ReleasedShortcuts;

// These are wire values, independent of the enum's Rust discriminants.
macro_rules! wire_tags {
    ($ty:ident: $($variant:ident = $tag:literal),+ $(,)?) => {
        impl $ty {
            fn wire_tag(self) -> u8 {
                match self {
                    $(Self::$variant => $tag,)+
                }
            }

            fn from_wire_tag(value: u8, field: &'static str) -> Result<Self> {
                match value {
                    $($tag => Ok(Self::$variant),)+
                    value => Err(Error::InvalidTag { field, value }),
                }
            }
        }
    };
}

mod subscription;

pub use subscription::{
    Change, ColumnOrder, End, Event, EventKind, Filter, Gap, GapReason, MAX_FILTER_TABS,
    MAX_FILTER_TARGETS, PaneChange, PopupChange, QueueItem, Resume, Subscribed,
    SubscriptionMessage, TabChange, Tabs, WindowSnapshot, WorkspaceChange, WorkspaceEntry,
    decode_subscription_message, encode_subscription_message,
};

wire_tags!(InvokeIntent: Toggle = 0, Focus = 1, Show = 2);
wire_tags!(InputLock: Unlock = 0, Lock = 1, Toggle = 2);
wire_tags!(CloseEnd: Column = 0, Session = 1, Window = 2);
wire_tags!(Screen: Primary = 0, Alternate = 1);
wire_tags!(Sidebar: Open = 0, Closed = 1, Off = 2);
wire_tags!(CodexQuotaState: Fresh = 0, Stale = 1, Blocked = 2, Unknown = 3);
wire_tags!(QuotaFailureReason: Start = 0, Deadline = 1, OutputLimit = 2, ExitStatus = 3,
    Malformed = 4, ProviderError = 5, Estimated = 6, ObservationTime = 7, InvalidWindow = 8);
wire_tags!(WindowState: Live = 0, Incompatible = 1, Unreachable = 2);
wire_tags!(AttentionKind: Permission = 1, Question = 2, Auth = 3);
wire_tags!(AttentionState: NeedsInput = 1, Error = 2, Finished = 3, Working = 4,
    Idle = 5, Unavailable = 6, Background = 7);

pub const VERSION: u16 = 53;
pub const HEADER_BYTES: usize = 12;
const MAGIC: &[u8; 4] = b"EONW";
const MAX_MESSAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ID_BYTES: usize = 128;
const MAX_ENDPOINT_BYTES: usize = 4096;
// A recovered popup's endpoint is a local Unix socket (108 bytes including
// the terminator on Linux, 104 on macOS). Charge the whole path budget to its
// saved launch directory without doubling the per-popup frame allocation.
const MAX_RECOVERED_SOCKET_BYTES: usize = 108;
const MAX_RECOVERY_TERMINAL_BYTES: usize = "terminal-".len() + 20; // decimal u64
const MAX_VERSION_BYTES: usize = 128;
const MAX_COMPONENT_REPORT_BYTES: usize = 32 * 1024;
pub const MAX_DETAIL_BYTES: usize = 1024;
pub const MAX_TABS: usize = 64;
pub const MAX_WORKSPACES: usize = 32;
pub const MAX_RUNNING_WINDOWS: usize = 32;
pub const MAX_WINDOW_NAME_CHARS: usize = 64;
const MAX_WINDOW_NAME_BYTES: usize = MAX_WINDOW_NAME_CHARS * 4;
pub const MAX_BUSY_TERMINALS: usize = 32;
pub const MAX_WORKSPACE_NAME_CHARS: usize = 64;
const MAX_WORKSPACE_NAME_BYTES: usize = MAX_WORKSPACE_NAME_CHARS * 4;
pub const MAX_SESSIONS: usize = 256;
pub const MAX_DIRECTORY_BYTES: usize = 4096;
pub const MAX_COLUMNS: usize = 4;
pub const MAX_ENTRIES: usize = 32;
pub const MAX_ENTRY_ID_BYTES: usize = 64;
pub const MAX_LABEL_BYTES: usize = 128;
pub const MAX_PANE_LABEL_BYTES: usize = 450;
pub const MAX_PANE_NAME_CHARS: usize = 80;
pub const MAX_PANE_NAME_BYTES: usize = 320;
pub const MAX_KEY_BYTES: usize = 16;
pub const MAX_CODEX_QUOTA_WINDOWS: usize = 2;
/// Claude's model-scoped weekly windows, after its unscoped five-hour and seven-day ones.
pub const MAX_SCOPED_QUOTA_WINDOWS: usize = 4;
pub const MAX_QUOTA_WINDOWS: usize = 2 + MAX_SCOPED_QUOTA_WINDOWS;
pub const MAX_QUOTA_SCOPE_BYTES: usize = 32;
pub const MAX_GOOGLE_QUOTA_WINDOWS: usize = 6;
const _: () = assert!(MAX_GOOGLE_QUOTA_WINDOWS <= MAX_QUOTA_WINDOWS);
pub const MAX_COMMAND_ARGUMENTS: usize = 256;
pub const MAX_COMMAND_ARGUMENT_BYTES: usize = 32 * 1024;
/// The bounds of a status record and the terminal title in Orbit's
/// ProgramStatus reply (ORB-C15).
pub const MAX_APP_BYTES: usize = 32;
pub const MAX_NAME_BYTES: usize = 64;
pub const MAX_TITLE_BYTES: usize = 96;
pub const MAX_STATUS_MESSAGE_BYTES: usize = 256;
/// Orbit keeps at most 256 records per terminal.
pub const MAX_OTHER_RECORDS: u16 = 255;
/// The bound on a terminal's visible text (EON-C35, ORB-C17).
pub const MAX_TERMINAL_TEXT_BYTES: usize = 1024 * 1024;
/// The bound on a terminal's history text (EON-C35, ORB-C17).
pub const MAX_HISTORY_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// The bound on one paste (EON-C36, ORB-C5).
pub const MAX_PASTE_BYTES: usize = 64 * 1024;
/// The bound on a terminal's title and working directory together, as ORBS
/// bounds its metadata.
pub const MAX_TERMINAL_METADATA_BYTES: usize = 8 * 1024;
/// The longest `[agents] send_enter_delay_ms`.
pub const MAX_ENTER_DELAY_MS: u16 = 5000;
/// The largest encoded terminal target: four strings and the pane or popup tag.
const MAX_TARGET_BYTES: usize = 4 * (2 + MAX_ID_BYTES) + 1;
/// The largest `History` response, the one message over `MAX_MESSAGE_BYTES`:
/// the target, the caller, revision, screen, rows, columns, title,
/// directory, omitted lines, cut bytes and the text with their prefixes.
const MAX_HISTORY_MESSAGE_BYTES: usize = HEADER_BYTES
    + MAX_TARGET_BYTES
    + 1
    + MAX_TARGET_BYTES
    + 8
    + 1
    + 2
    + 2
    + 2
    + 2
    + MAX_TERMINAL_METADATA_BYTES
    + 4
    + 4
    + 4
    + MAX_HISTORY_TEXT_BYTES;
/// Project's entry: it has no popup of its own and invokes its tab's Files pair.
pub const PROJECT_ENTRY: &str = "project";
/// The Files pair's entry, the one popup a pending tab holds (EON-C18).
pub const FILES_ENTRY: &str = "files";
pub const SHIFT: u8 = 1;
pub const CTRL: u8 = 2;
pub const ALT: u8 = 4;
pub const SUPER: u8 = 8;

const REQUEST: u8 = 1;
const SNAPSHOT: u8 = 129;
const FAILURE: u8 = 130;
const RUNTIME: u8 = 131;
const ENDED: u8 = 133;
const TEXT: u8 = 134;
const SENT: u8 = 135;
const HISTORY: u8 = 141;
const EDITING: u8 = 142;
const CONFIRM: u8 = 143;
const FOCUS_REPORT: u8 = 144;
/// Maximum native focus frame, checked before allocating its payload.
pub const MAX_FOCUS_REPORT_BYTES: usize = HEADER_BYTES + 1 + 1 + 2 + MAX_ID_BYTES;

/// The native client's keyboard focus, on its supervised return stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusReport {
    pub window_focused: bool,
    pub terminal: Option<String>,
}

/// Window-scoped focus for ordinary session inspection (EON-C10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    pub window_focused: Option<bool>,
    pub target: Option<TerminalTarget>,
}

/// An explicit terminal or the person's focused terminal (EON-C36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendTarget {
    Id(String),
    Focused { expected_terminal: Option<String> },
}

impl From<&str> for SendTarget {
    fn from(id: &str) -> Self {
        Self::Id(id.into())
    }
}

const INVOKE_POPUP: u8 = 19;
const DISMISS_POPUP: u8 = 20;
const CREATE_COLUMN: u8 = 22;
const CLOSE_PANE: u8 = 23;
const CLOSE_COLUMN: u8 = 44;
const SET_SIDEBAR: u8 = 45;
const INPUT_LOCK: u8 = 47;
const REVEAL_FILES: u8 = 48;
const RENAME_PANE: u8 = 36;
const LAUNCH_TAB: u8 = 37;
const MOVE_PANE_LEFT: u8 = 24;
const MOVE_PANE_RIGHT: u8 = 25;
const EDIT: u8 = 26;
const CREATE_PANE: u8 = 27;
const TOGGLE_SIDEBAR: u8 = 28;
const FOCUS_ATTENTION: u8 = 29;
const NEXT_ATTENTION: u8 = 30;
const PREVIOUS_ATTENTION: u8 = 31;
const READ_TERMINAL: u8 = 38;
const SEND_TERMINAL: u8 = 39;
const READ_TERMINAL_HISTORY: u8 = 41;
const EDIT_TERMINAL_HISTORY: u8 = 42;
const NO_PROGRESS: u8 = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceTarget {
    /// An exact display name within the selected window.
    Name(String),
    PersistentId(String),
    LocalId(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceAction {
    Inspect,
    InspectWorkspace {
        workspace: WorkspaceTarget,
    },
    InspectRuntime,
    InspectPresentation,
    Present {
        workspace: bool,
    },
    ReloadPresentation {
        venus: String,
        eonw: u16,
        orbs: u16,
        orbf: u16,
    },
    CreateTab,
    NewWorkspace {
        name: Option<String>,
        focus: bool,
    },
    SwitchWorkspace {
        workspace: WorkspaceTarget,
    },
    RenameWorkspace {
        workspace: Option<WorkspaceTarget>,
        name: String,
    },
    CloseWorkspace {
        workspace: WorkspaceTarget,
    },
    FocusId(String),
    Focus(Direction),
    Move(Direction),
    CloseTab {
        tab: String,
    },
    /// A pick on a pending tab (EON-C18); explicit retargeting on an established one.
    SetTabDirectory {
        tab: String,
        directory: Vec<u8>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupTarget {
    pub tab: String,
    pub instance: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvokeIntent {
    Toggle,
    /// A visible but unfocused popup receives focus instead of being hidden.
    Focus,
    /// Start only an absent entry, without toggling or retargeting a popup.
    Show,
}

/// The column a sideways pane move goes towards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A window-wide input lock operation (EON-C10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputLock {
    Unlock,
    Lock,
    Toggle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Workspace(WorkspaceAction),
    InputLock(InputLock),
    InvokePopup {
        tab: String,
        entry: String,
        /// The tab-scoped instance the requester last observed.
        expected_instance: Option<String>,
        intent: InvokeIntent,
    },
    DismissPopup(PopupTarget),
    /// Add a column right of the selected column with one new pane.
    CreateColumn,
    /// Stop the terminal of one named pane in the addressed workspace.
    ClosePane {
        pane: String,
    },
    /// Close the column holding `pane`, only with consent to its current scope.
    CloseColumn {
        pane: String,
        consent: Option<CloseConsent>,
    },
    RenamePane {
        pane: String,
        name: Option<String>,
        /// Omitted preserves the tag; an empty value clears it.
        tag: Option<String>,
    },
    /// Move the selected pane into the neighbouring column on `Side`.
    MovePaneSideways(Side),
    /// Open an absolute file path in the Editor popup or a new pane;
    /// the configured editor and route are runtime policy.
    Edit {
        file: Vec<u8>,
    },
    /// Navigate the target tab's keep-alive Files pair (EON-C10).
    RevealFiles {
        tab: Option<String>,
        path: String,
    },
    /// Add a pane to `tab`, or without one to the caller's or the active
    /// tab. Empty `argv` starts the default pane; otherwise it runs as an
    /// exact argv, with no shell, and only for a calling terminal. `focus:
    /// false` adds the pane without selecting it or dismissing the tab's
    /// popup.
    CreatePane {
        tab: Option<String>,
        argv: Vec<Vec<u8>>,
        focus: bool,
    },
    /// Start a tab at an absolute directory without a picker. Empty `argv`
    /// starts the default pane; a command requires a calling terminal.
    LaunchTab {
        directory: Vec<u8>,
        argv: Vec<Vec<u8>>,
        focus: bool,
    },
    /// Flip the window's agent sidebar between open and closed (EON-C31).
    ToggleSidebar,
    /// Set the window's agent sidebar open or closed (EON-C31).
    SetSidebar {
        open: bool,
    },
    /// Focus the exact pane id or popup instance `target` of `tab` under
    /// EON-C31's covered-target rule.
    FocusAttention {
        tab: String,
        target: String,
    },
    /// Jump along EON-C31's attention queue.
    NextAttention,
    PreviousAttention,
    /// Read the visible text of the pane or popup `target`, in any workspace
    /// of the window (EON-C35).
    ReadTerminal {
        target: String,
    },
    /// Read the retained history and live area of the pane or popup
    /// `target`, in any workspace of the window (EON-C35).
    ReadTerminalHistory {
        target: String,
    },
    /// Open the retained history and live area of the pane or popup `target`
    /// in the configured editor, in a Scrollback popup over its tab, which
    /// must be the active tab of the shown workspace (EON-C35, EON-C10).
    EditTerminalHistory {
        target: String,
    },
    /// Send `input` to the pane or popup `target`, in any workspace of the
    /// window (EON-C36).
    SendTerminal {
        target: SendTarget,
        input: TerminalInput,
        force: bool,
    },
    /// Subscribe to the window's events (EON-C39). The connection then
    /// carries [`SubscriptionMessage`]s instead of one [`Response`].
    Subscribe {
        filter: Filter,
        after: Option<Resume>,
    },
}

/// One input for a terminal (EON-C36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalInput {
    /// Text that [`validate_paste`] accepts.
    Paste(String),
    Enter,
    /// One key that [`TerminalKey::validate`] accepts.
    Key(TerminalKey),
}

/// One canonical physical key for a terminal (EON-C36): KeyA..KeyZ,
/// Digit0..Digit9, F1..F12 or a named key of [`Shortcut::validate`], with only
/// Shift, Ctrl, Alt and Super among its modifiers, none required.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalKey {
    pub modifiers: u8,
    pub key: String,
}

impl TerminalKey {
    pub fn validate(&self) -> Result<()> {
        if self.modifiers & !(SHIFT | CTRL | ALT | SUPER) != 0 || !canonical_key(&self.key, 12) {
            return Err(Error::InvalidValue {
                field: "terminal key",
            });
        }
        Ok(())
    }
}

/// Whether `key` names a canonical physical key, with function keys up to
/// `F{max_function}`.
fn canonical_key(key: &str, max_function: u8) -> bool {
    match key.as_bytes() {
        [b'K', b'e', b'y', b'A'..=b'Z'] | [b'D', b'i', b'g', b'i', b't', b'0'..=b'9'] => true,
        _ => {
            key.strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=max_function).contains(&n) && key == format!("F{n}"))
                || matches!(
                    key,
                    "Escape"
                        | "Tab"
                        | "Enter"
                        | "Backspace"
                        | "Space"
                        | "Insert"
                        | "Delete"
                        | "Home"
                        | "End"
                        | "PageUp"
                        | "PageDown"
                        | "ArrowLeft"
                        | "ArrowRight"
                        | "ArrowUp"
                        | "ArrowDown"
                        | "Backquote"
                        | "Backslash"
                        | "BracketLeft"
                        | "BracketRight"
                        | "Comma"
                        | "Equal"
                        | "Minus"
                        | "Period"
                        | "Quote"
                        | "Semicolon"
                        | "Slash"
                )
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    /// The opaque `EON_TERMINAL` of the terminal that issued the request.
    /// It selects the caller's workspace; pane creation and moves and tab moves
    /// retain their calling-tab, column and pane rules. Close targets are explicit.
    pub caller: Option<String>,
    pub action: Action,
}

/// A terminal's normalized agent attention (EON-C31), most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttentionState {
    NeedsInput,
    Error,
    Finished,
    Working,
    /// A `done` or `idle` record while its terminal runs background
    /// processes (ORB-C15).
    Background,
    Idle,
    /// An Agent popup with no records.
    Unavailable,
}

/// What a program that needs input asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionKind {
    Permission,
    Question,
    Auth,
}

/// The terminal's most urgent program status record, as the program
/// reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttentionRecord {
    /// Only needs input has a kind.
    pub kind: Option<AttentionKind>,
    /// From 0 through 100.
    pub progress: Option<u8>,
    /// Empty when the program reports none.
    pub app: String,
    /// The terminal's window title, such as Claude Code's session name;
    /// empty when it has none.
    pub name: String,
    pub title: String,
    pub message: String,
    /// The record's fixed change time, in wall-clock Unix milliseconds.
    pub changed_at: u64,
    /// No good status reply for more than 3 s.
    pub stale: bool,
    /// The terminal's other records.
    pub others: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attention {
    pub state: AttentionState,
    /// Present for every state but unavailable.
    pub record: Option<AttentionRecord>,
}

/// One entry of the EON-C31 queue; `target` is the pane id or popup
/// instance that `FocusAttention` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueEntry {
    pub workspace: String,
    pub tab: String,
    pub target: String,
    pub attention: Attention,
}

/// The window's agent sidebar visibility (EON-C31).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sidebar {
    Open,
    Closed,
    /// `[sidebar] enabled = false`, and eonbase.
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedReason {
    Ended,
    StartUnconfirmed,
}

impl StoppedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::StartUnconfirmed => "start-unconfirmed",
        }
    }
}

wire_tags!(StoppedReason: Ended = 0, StartUnconfirmed = 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    Restored,
    Degraded,
}

wire_tags!(RecoveryState: Restored = 0, Degraded = 1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub state: RecoveryState,
    pub code: String,
    pub detail: String,
    pub preserved_path: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    pub stopped_reason: Option<StoppedReason>,
    pub id: String,
    pub label: String,
    pub pinned_name: Option<String>,
    pub tag: Option<String>,
    pub session: String,
    pub endpoint: Vec<u8>,
    pub live: bool,
    pub attention: Option<Attention>,
}

/// One accordion of panes; `expanded` names the pane it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub panes: Vec<Pane>,
    pub expanded: String,
}

/// Canonical physical key names, independent of keyboard layout or display text.
/// KeyA..KeyZ, Digit0..Digit9, F1..F24 and the named keys in `validate` are supported.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub modifiers: u8,
    pub key: String,
}

#[cfg(test)]
pub(crate) fn fixture_input_lock() -> Shortcut {
    Shortcut {
        modifiers: ALT | SHIFT,
        key: "KeyI".into(),
    }
}

impl Shortcut {
    /// Validate normalized wire syntax. The config owner also checks collisions
    /// against fixed workspace/native bindings before publishing the catalog.
    pub fn validate(&self) -> Result<()> {
        let key = self.key.as_str();
        let valid_key = canonical_key(key, 24);
        if self.modifiers == 0
            || self.modifiers & !(SHIFT | CTRL | ALT | SUPER) != 0
            || !valid_key
            || (self.modifiers == CTRL && matches!(key, "KeyC" | "Backslash"))
        {
            return Err(Error::InvalidValue { field: "shortcut" });
        }
        Ok(())
    }
}

/// An entry's key: its shortcut, none because the configuration unbound it,
/// or none because the entry `by` holds its `default` shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupKey {
    Bound(Shortcut),
    Unbound,
    Overridden { default: Shortcut, by: String },
}

impl PopupKey {
    /// The shortcut that opens the entry, if any.
    pub fn bound(&self) -> Option<&Shortcut> {
        match self {
            Self::Bound(shortcut) => Some(shortcut),
            Self::Unbound | Self::Overridden { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupEntry {
    pub id: String,
    pub label: String,
    pub shortcut: PopupKey,
}

/// One live instance. A replacement receives a fresh id and endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popup {
    pub stopped_reason: Option<StoppedReason>,
    pub catalog_missing: bool,
    pub saved_label: Option<String>,
    pub launch_directory: Option<Vec<u8>>,
    pub id: String,
    pub entry: String,
    pub session: String,
    pub endpoint: Vec<u8>,
    pub attention: Option<Attention>,
}

impl Popup {
    pub fn display_label<'a>(&'a self, entries: &'a [PopupEntry]) -> &'a str {
        entries
            .iter()
            .find(|entry| entry.id == self.entry)
            .map(|entry| entry.label.as_str())
            .or(self.saved_label.as_deref())
            .unwrap_or(&self.entry)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupGeometry {
    pub side_margin: f32,
    pub vertical_margin: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub inert: bool,
    pub id: String,
    pub directory: Vec<u8>,
    pub pending: bool,
    /// The focused pane: one column's expanded pane.
    pub selected_pane: Option<String>,
    /// Retained when another tab is active; not native keyboard-focus state.
    pub selected_popup: Option<String>,
    pub columns: Vec<Column>,
    pub popups: Vec<Popup>,
    /// The most urgent attention among the tab's terminals.
    pub attention_rollup: Option<AttentionState>,
}

impl Tab {
    pub fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.columns.iter().flat_map(|column| &column.panes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexQuotaState {
    Fresh,
    Stale,
    Blocked,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexQuotaWindow {
    pub duration_minutes: u32,
    pub remaining_percent: u8,
    pub resets_at: Option<u64>,
    /// The provider's name for what a scoped window limits, such as a model (`Fable`); none for
    /// a window that limits all use.
    pub scope: Option<String>,
}

pub use self::CodexQuotaWindow as QuotaWindow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexQuota {
    pub state: CodexQuotaState,
    pub observed_at: u64,
    pub windows: Vec<CodexQuotaWindow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaudeQuotaState {
    Fresh,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeQuota {
    pub state: ClaudeQuotaState,
    pub observed_at: u64,
    pub windows: Vec<QuotaWindow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoogleQuotaState {
    Fresh,
    Stale,
}

/// Google subscription model-group windows; every window must carry a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoogleQuota {
    pub state: GoogleQuotaState,
    pub observed_at: u64,
    pub windows: Vec<QuotaWindow>,
}

/// Why a provider's last quota read failed (EON-C27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaFailureReason {
    /// The collector could not be started or its output could not be read.
    Start,
    Deadline,
    OutputLimit,
    ExitStatus,
    /// The output is not one result of the expected JSON shape.
    Malformed,
    /// The result names another provider or source, or carries an error.
    ProviderError,
    Estimated,
    /// The observation time is missing, invalid, in the future or over an hour old.
    ObservationTime,
    /// A window is invalid, unsupported, repeated with other values, or one too many.
    InvalidWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaFailure {
    /// Wall-clock seconds at the end of the failed read.
    pub at: u64,
    pub reason: QuotaFailureReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    /// The window-local handle.
    pub id: String,
    /// Runtime-owned opaque persistent identity; names and directories never derive it.
    pub persistent_id: Option<String>,
    pub registration_error: Option<Failure>,
    pub name: Option<String>,
    pub tab_count: usize,
    /// The most urgent attention among the workspace's terminals (EON-C33).
    pub attention: Option<AttentionState>,
    /// 0 for the shown workspace, then 1, 2, ... from the most recently shown.
    pub recency: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Live,
    Incompatible,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowEntry {
    /// Null for the default namespace.
    pub window: Option<String>,
    pub generation: String,
    pub created_build: Option<String>,
    pub active_build: Option<String>,
    pub name: Option<String>,
    /// Unix milliseconds at supervisor start; recovery restarts the clock.
    pub started_at: Option<u64>,
    pub live_terminals: Option<u16>,
    pub state: WindowState,
}

impl WindowEntry {
    /// The ID that `eon window` commands take. The default namespace has none, so the
    /// generation names its lifetime, also across upgrades.
    #[must_use]
    pub fn id(&self) -> String {
        let window = self.window.clone();
        window.unwrap_or_else(|| format!("w-{}", self.generation))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningWindows {
    pub this: WindowEntry,
    /// Unknown until the first inspection completes, then at most 32 peers.
    pub others: Option<Vec<WindowEntry>>,
    pub omitted: u16,
}

/// A terminal that runs something other than its idle default shell (EON-C11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyTerminal {
    pub target: TerminalTarget,
    /// What the person sees: a pane's label or a popup's entry label.
    pub name: String,
}

/// A window's busy terminals in window order, at most 32 named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyTerminals {
    pub terminals: Vec<BusyTerminal>,
    /// Busy terminals past the named ones.
    pub omitted: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub recovery: Option<Recovery>,
    pub checkpoint_failure: Option<Failure>,
    pub focus: Option<Focus>,
    /// Window-wide fixed shortcuts released to ordinary terminal input.
    pub released_shortcuts: ReleasedShortcuts,
    pub input_locked: bool,
    pub input_lock: Shortcut,
    pub generation: String,
    pub created_build: String,
    pub active_build: String,
    /// The workspace described by tabs/active_tab; caller replies may project a hidden one.
    pub workspace: String,
    pub active_workspace: String,
    pub workspaces: Vec<WorkspaceInfo>,
    pub active_tab: String,
    pub geometry: PopupGeometry,
    pub entries: Vec<PopupEntry>,
    pub tabs: Vec<Tab>,
    pub codex_quota: Option<CodexQuota>,
    pub claude_quota: Option<ClaudeQuota>,
    /// Each provider's last failed read, until a read succeeds (EON-C27).
    pub codex_quota_failure: Option<QuotaFailure>,
    pub claude_quota_failure: Option<QuotaFailure>,
    pub google_quota: Option<GoogleQuota>,
    pub google_quota_failure: Option<QuotaFailure>,
    pub sidebar: Sidebar,
    /// The window-wide queue in EON-C31's total order; consumers never sort it.
    pub attention_queue: Vec<QueueEntry>,
    pub running: Option<RunningWindows>,
    /// Window-wide; None in eonbase, which consumers read as every live
    /// terminal busy.
    pub busy: Option<BusyTerminals>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "snapshot payloads are already heap-owned"
)]
#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    Snapshot(Snapshot),
    Failure(Failure),
    /// A tab or pane close stopped the window's last terminal and ended its
    /// generation, so no workspace remains to snapshot.
    Ended(Ended),
    Confirm(CloseScope),
    Text(TerminalText),
    Sent(Sent),
    History(TerminalHistory),
    Editing(Editing),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub generation: String,
}

/// How far a column close reaches (EON-C8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseEnd {
    Column,
    Session,
    Window,
}

/// The exact runs a client consents to stop, in one generation (EON-C8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseConsent {
    pub generation: String,
    pub runs: Vec<String>,
    pub end: CloseEnd,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseTerminal {
    pub target: TerminalTarget,
    pub run: String,
    pub name: String,
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrackedRun {
    pub terminal: String,
    pub run: String,
}

/// What a column close would stop, in window order (EON-C8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseScope {
    pub generation: String,
    pub pane: String,
    pub end: CloseEnd,
    pub session: String,
    pub terminals: Vec<CloseTerminal>,
    pub untracked: Vec<UntrackedRun>,
}

/// Which of a tab's terminals a target is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetId {
    Pane(String),
    Popup(String),
}

/// A pane or popup terminal of the window, named as `eon session` names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTarget {
    pub workspace: String,
    pub tab: String,
    pub id: TargetId,
    pub terminal: String,
}

/// Which screen of a terminal is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Primary,
    Alternate,
}

/// One read of a terminal's live area as lossy plain text (EON-C35, ORB-C17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalText {
    pub target: TerminalTarget,
    /// The calling terminal, when the request named one.
    pub caller: Option<TerminalTarget>,
    pub revision: u64,
    pub screen: Screen,
    pub rows: u16,
    pub columns: u16,
    pub title: String,
    /// The raw working directory.
    pub directory: Vec<u8>,
    /// How many leading rows the text bound left out.
    pub omitted_rows: u32,
    /// One line per display row joined by line feeds, with no other control
    /// character.
    pub text: String,
}

/// One read of a terminal's retained history and live area as lossy plain
/// text (EON-C35, ORB-C17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalHistory {
    pub target: TerminalTarget,
    /// The calling terminal, when the request named one.
    pub caller: Option<TerminalTarget>,
    pub revision: u64,
    pub screen: Screen,
    pub rows: u16,
    pub columns: u16,
    pub title: String,
    /// The raw working directory.
    pub directory: Vec<u8>,
    /// How many leading lines the text bound left out.
    pub omitted_lines: u32,
    /// How many leading bytes the bound cut from the newest line when that
    /// line alone exceeds it, else 0.
    pub cut_bytes: u32,
    /// One line per logical line, oldest first, joined by line feeds, with no
    /// other control character.
    pub text: String,
}

/// The Scrollback popup that opened a terminal's history in the editor
/// (EON-C35, EON-C10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    pub target: TerminalTarget,
    /// The calling terminal, when the request named one.
    pub caller: Option<TerminalTarget>,
    /// The Scrollback popup whose editor shows the snapshot.
    pub popup: TerminalTarget,
}

/// An input the target's terminal took (EON-C36).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub target: TerminalTarget,
    /// The calling terminal, when the request named one.
    pub caller: Option<TerminalTarget>,
    /// Whether the paste was bracketed; false for Enter.
    pub bracketed: bool,
    /// The window's `[agents] send_enter_delay_ms`: how long a sender waits
    /// after a paste before its Enter.
    pub enter_delay_ms: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub checkpoint: Option<Box<CheckpointEffect>>,
    pub code: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability {
    Failed,
    Uncertain,
}
impl Durability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
}

wire_tags!(Durability: Failed = 0, Uncertain = 1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointEffect {
    pub durability: Durability,
    pub started: Vec<String>,
    pub stopped: Vec<String>,
    pub registrations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    pub available: bool,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub generation: String,
    pub created_build: String,
    pub active_build: String,
    pub terminal_inventory: Vec<TerminalInventory>,
    /// The executable of the presenting Venus, or none while detached.
    pub venus: Option<String>,
    pub name: Option<String>,
    pub started_at: u64,
    pub eon_version: String,
    pub workspace_protocol: u16,
    pub component_report: String,
    pub sessions: Vec<String>,
    pub attach: Availability,
    pub stop: Availability,
    /// The snapshot's list, without the caller of an inspection that names
    /// one; None in eonbase.
    pub busy: Option<BusyTerminals>,
}

/// Launch facts for a retained Orbit run, never management authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInventory {
    pub terminal: String,
    pub run: String,
    pub origin_build: Option<String>,
    pub management_version: u16,
    pub record_generation: u16,
    /// Validated assembly facts at launch; unknown after supervisor loss.
    pub orbs: Option<u16>,
    pub orbf: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "the decoded lifecycle response is returned by value"
)]
pub enum LifecycleResponse {
    Runtime(Runtime),
    Failure(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    InvalidMagic,
    UnsupportedVersion { version: u16 },
    InvalidFlags { value: u8 },
    MessageTooLarge { size: usize, maximum: usize },
    Truncated,
    TrailingBytes { count: usize },
    InvalidKind { value: u8 },
    InvalidTag { field: &'static str, value: u8 },
    InvalidUtf8 { field: &'static str },
    InvalidValue { field: &'static str },
    FieldTooLong { field: &'static str, length: usize },
    InvalidSnapshot { field: &'static str },
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic => formatter.write_str("invalid EONW message magic"),
            Self::UnsupportedVersion { version } => {
                write!(formatter, "unsupported EONW version {version}")
            }
            Self::InvalidFlags { value } => write!(formatter, "invalid EONW flags {value:#x}"),
            Self::MessageTooLarge { size, maximum } => write!(
                formatter,
                "EONW message is {size} bytes; maximum is {maximum}"
            ),
            Self::Truncated => formatter.write_str("truncated EONW message"),
            Self::TrailingBytes { count } => {
                write!(formatter, "EONW message has {count} trailing bytes")
            }
            Self::InvalidKind { value } => write!(formatter, "invalid EONW message kind {value}"),
            Self::InvalidTag { field, value } => {
                write!(formatter, "invalid EONW {field} tag {value}")
            }
            Self::InvalidUtf8 { field } => write!(formatter, "EONW {field} is not UTF-8"),
            Self::InvalidValue { field } => write!(formatter, "invalid EONW {field}"),
            Self::FieldTooLong { field, length } => {
                write!(formatter, "EONW {field} is too long: {length} bytes")
            }
            Self::InvalidSnapshot { field } => {
                write!(formatter, "invalid EONW snapshot {field}")
            }
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// The popup of `tab` that invoking `entry` acts on: Project invokes the tab's
/// Files pair, and every other entry its own popup.
pub fn entry_popup<'a>(tab: &'a Tab, entry: &str) -> Option<&'a Popup> {
    let entry = if entry == PROJECT_ENTRY {
        FILES_ENTRY
    } else {
        entry
    };
    tab.popups.iter().find(|popup| popup.entry == entry)
}

/// Check popup preconditions against the owner's current, valid snapshot
/// immediately before mutation. This does not execute lifecycle policy or
/// validate ordinary workspace actions. Decoding alone cannot detect staleness.
pub fn check_popup_action(snapshot: &Snapshot, action: &Action) -> Result<()> {
    validate_popup_action(action)?;
    let matches = match action {
        Action::InvokePopup {
            tab,
            entry,
            expected_instance,
            ..
        } => {
            snapshot.entries.iter().any(|item| item.id == *entry)
                && snapshot
                    .tabs
                    .iter()
                    .find(|item| item.id == *tab)
                    .is_some_and(|tab| {
                        entry_popup(tab, entry).map(|popup| &popup.id) == expected_instance.as_ref()
                    })
        }
        Action::DismissPopup(target) => snapshot
            .tabs
            .iter()
            .find(|tab| tab.id == target.tab)
            .is_some_and(|tab| tab.popups.iter().any(|popup| popup.id == target.instance)),
        _ => return Ok(()),
    };
    if matches {
        Ok(())
    } else {
        Err(Error::InvalidValue {
            field: "popup target",
        })
    }
}

pub fn encode_request(request: &Request) -> Result<Vec<u8>> {
    validate_popup_action(&request.action)?;
    identity("request id", &request.id)?;
    if let Some(caller) = &request.caller {
        identity("caller", caller)?;
    }
    validate_direct_action(&request.action)?;
    let mut payload = Encoder::default();
    payload.string(&request.id);
    payload.optional_string(request.caller.as_deref());
    match &request.action {
        Action::Workspace(action) => encode_workspace_action(&mut payload, action)?,
        Action::InvokePopup {
            tab,
            entry,
            expected_instance,
            intent,
        } => {
            payload.byte(INVOKE_POPUP);
            payload.string(tab);
            payload.string(entry);
            payload.optional_string(expected_instance.as_deref());
            payload.byte(intent.wire_tag());
        }
        Action::DismissPopup(target) => {
            payload.byte(DISMISS_POPUP);
            payload.string(&target.tab);
            payload.string(&target.instance);
        }
        Action::CreateColumn => payload.byte(CREATE_COLUMN),
        Action::ClosePane { pane } => {
            payload.byte(CLOSE_PANE);
            payload.string(pane);
        }
        Action::CloseColumn { pane, consent } => {
            payload.byte(CLOSE_COLUMN);
            payload.string(pane);
            payload.optional(consent.as_ref(), |encoder, consent| {
                encoder.string(&consent.generation);
                encoder.strings(&consent.runs);
                encoder.byte(consent.end.wire_tag());
            });
        }
        Action::RenamePane { pane, name, tag } => {
            payload.byte(RENAME_PANE);
            payload.string(pane);
            payload.optional_string(name.as_deref());
            payload.optional_string(tag.as_deref());
        }
        Action::MovePaneSideways(side) => payload.byte(match side {
            Side::Left => MOVE_PANE_LEFT,
            Side::Right => MOVE_PANE_RIGHT,
        }),
        Action::Edit { file } => {
            payload.byte(EDIT);
            payload.raw(file);
        }
        Action::RevealFiles { tab, path } => {
            payload.byte(REVEAL_FILES);
            payload.optional_string(tab.as_deref());
            payload.string(path);
        }
        Action::CreatePane { tab, argv, focus } => {
            payload.byte(CREATE_PANE);
            payload.boolean(*focus);
            payload.optional_string(tab.as_deref());
            payload.items(argv, |encoder, value| encoder.raw(value));
        }
        Action::LaunchTab {
            directory,
            argv,
            focus,
        } => {
            payload.byte(LAUNCH_TAB);
            payload.raw(directory);
            payload.items(argv, |encoder, value| encoder.raw(value));
            payload.boolean(*focus);
        }
        Action::InputLock(operation) => {
            payload.byte(INPUT_LOCK);
            payload.byte(operation.wire_tag());
        }
        Action::ToggleSidebar => payload.byte(TOGGLE_SIDEBAR),
        Action::SetSidebar { open } => {
            payload.byte(SET_SIDEBAR);
            payload.boolean(*open);
        }
        Action::FocusAttention { tab, target } => {
            payload.byte(FOCUS_ATTENTION);
            payload.string(tab);
            payload.string(target);
        }
        Action::NextAttention => payload.byte(NEXT_ATTENTION),
        Action::PreviousAttention => payload.byte(PREVIOUS_ATTENTION),
        Action::ReadTerminal { target } => {
            payload.byte(READ_TERMINAL);
            payload.string(target);
        }
        Action::ReadTerminalHistory { target } => {
            payload.byte(READ_TERMINAL_HISTORY);
            payload.string(target);
        }
        Action::EditTerminalHistory { target } => {
            payload.byte(EDIT_TERMINAL_HISTORY);
            payload.string(target);
        }
        Action::SendTerminal {
            target,
            input,
            force,
        } => {
            payload.byte(SEND_TERMINAL);
            match target {
                SendTarget::Id(id) => {
                    payload.byte(0);
                    payload.string(id);
                }
                SendTarget::Focused { expected_terminal } => {
                    payload.byte(1);
                    payload.optional_string(expected_terminal.as_deref());
                }
            }
            payload.boolean(*force);
            match input {
                TerminalInput::Paste(text) => {
                    payload.byte(0);
                    payload.long_raw(text.as_bytes());
                }
                TerminalInput::Enter => payload.byte(1),
                TerminalInput::Key(key) => {
                    payload.byte(2);
                    payload.byte(key.modifiers);
                    payload.string(&key.key);
                }
            }
        }
        Action::Subscribe { filter, after } => {
            subscription::encode_subscribe(&mut payload, filter, after.as_ref());
        }
    }
    frame(REQUEST, payload.bytes)
}

fn encode_workspace_action(payload: &mut Encoder, action: &WorkspaceAction) -> Result<()> {
    validate_workspace_request(action)?;
    match action {
        WorkspaceAction::NewWorkspace { name, focus } => {
            payload.byte(32);
            payload.optional_string(name.as_deref());
            payload.boolean(*focus);
        }
        WorkspaceAction::SwitchWorkspace { workspace } => {
            payload.byte(33);
            encode_workspace_target(payload, workspace);
        }
        WorkspaceAction::RenameWorkspace { workspace, name } => {
            payload.byte(34);
            payload.optional(workspace.as_ref(), encode_workspace_target);
            payload.string(name);
        }
        WorkspaceAction::CloseWorkspace { workspace } => {
            payload.byte(35);
            encode_workspace_target(payload, workspace);
        }
        WorkspaceAction::InspectWorkspace { workspace } => {
            payload.byte(43);
            encode_workspace_target(payload, workspace);
        }
        WorkspaceAction::Inspect => payload.byte(0),
        WorkspaceAction::CreateTab => payload.byte(1),
        WorkspaceAction::FocusId(id) => {
            typed_id("focus id", id, "tpu")?;
            payload.byte(3);
            payload.string(id);
        }
        WorkspaceAction::Focus(direction) => payload.byte(4 + direction_offset(*direction)),
        WorkspaceAction::InspectRuntime => payload.byte(8),
        WorkspaceAction::Present { workspace } => {
            payload.byte(10);
            payload.boolean(*workspace);
        }
        WorkspaceAction::ReloadPresentation {
            venus,
            eonw,
            orbs,
            orbf,
        } => {
            payload.byte(46);
            payload.string(venus);
            payload.number(*eonw);
            payload.number(*orbs);
            payload.number(*orbf);
        }
        WorkspaceAction::InspectPresentation => payload.byte(11),
        WorkspaceAction::SetTabDirectory { tab, directory } => {
            typed_id("tab id", tab, "t")?;
            validate_directory(directory)?;
            payload.byte(12);
            payload.string(tab);
            payload.raw(directory);
        }
        WorkspaceAction::Move(direction) => payload.byte(14 + direction_offset(*direction)),
        WorkspaceAction::CloseTab { tab } => {
            typed_id("tab id", tab, "t")?;
            payload.byte(18);
            payload.string(tab);
        }
    }
    Ok(())
}

fn direction_offset(direction: Direction) -> u8 {
    match direction {
        Direction::Left => 0,
        Direction::Right => 1,
        Direction::Up => 2,
        Direction::Down => 3,
    }
}

fn encode_workspace_target(encoder: &mut Encoder, target: &WorkspaceTarget) {
    let (tag, value) = match target {
        WorkspaceTarget::Name(value) => (0, value),
        WorkspaceTarget::PersistentId(value) => (1, value),
        WorkspaceTarget::LocalId(value) => (2, value),
    };
    encoder.byte(tag);
    encoder.string(value);
}

fn decode_workspace_target(decoder: &mut Decoder<'_>) -> Result<WorkspaceTarget> {
    match decoder.byte()? {
        0 => Ok(WorkspaceTarget::Name(
            decoder.string("workspace", MAX_WORKSPACE_NAME_BYTES)?,
        )),
        1 => Ok(WorkspaceTarget::PersistentId(
            decoder.string("persistent id", MAX_ID_BYTES)?,
        )),
        2 => Ok(WorkspaceTarget::LocalId(
            decoder.string("workspace id", MAX_ID_BYTES)?,
        )),
        value => Err(Error::InvalidTag {
            field: "workspace target",
            value,
        }),
    }
}

pub fn decode_request(bytes: &[u8]) -> Result<Request> {
    let (kind, payload) = unframe(bytes)?;
    if kind != REQUEST {
        return Err(Error::InvalidKind { value: kind });
    }
    let mut decoder = Decoder::new(payload);
    let id = decoder.string("request id", MAX_ID_BYTES)?;
    let caller = decoder.optional_id("caller")?;
    if let Some(caller) = &caller {
        identity("caller", caller)?;
    }
    let tag = decoder.byte()?;
    let action = match tag {
        CREATE_COLUMN => Some(Action::CreateColumn),
        CLOSE_PANE => {
            let pane = decoder.string("pane id", MAX_ID_BYTES)?;
            Some(Action::ClosePane { pane })
        }
        CLOSE_COLUMN => Some(Action::CloseColumn {
            pane: decoder.string("pane id", MAX_ID_BYTES)?,
            consent: decoder.optional("close consent", |decoder| {
                Ok(CloseConsent {
                    generation: decoder.string("generation", MAX_ID_BYTES)?,
                    runs: decoder.items("close runs", MAX_SESSIONS + 1, |decoder| {
                        decoder.string("run id", MAX_ID_BYTES)
                    })?,
                    end: CloseEnd::from_wire_tag(decoder.byte()?, "close end")?,
                })
            })?,
        }),
        RENAME_PANE => Some(Action::RenamePane {
            pane: decoder.string("pane id", MAX_ID_BYTES)?,
            name: decoder.optional_string("pane name", MAX_PANE_NAME_BYTES)?,
            tag: decoder.optional_string("pane tag", MAX_PANE_NAME_BYTES)?,
        }),
        MOVE_PANE_LEFT => Some(Action::MovePaneSideways(Side::Left)),
        MOVE_PANE_RIGHT => Some(Action::MovePaneSideways(Side::Right)),
        EDIT => Some(Action::Edit {
            file: decoder.raw("file", MAX_DIRECTORY_BYTES)?.to_vec(),
        }),
        REVEAL_FILES => Some(Action::RevealFiles {
            tab: decoder.optional_id("tab id")?,
            path: decoder.string("path", MAX_DIRECTORY_BYTES)?,
        }),
        CREATE_PANE => {
            let focus = decoder.boolean("pane focus")?;
            let tab = decoder.optional_id("tab id")?;
            let argv = decode_argv(&mut decoder)?;
            Some(Action::CreatePane { tab, argv, focus })
        }
        LAUNCH_TAB => {
            let directory = decoder.raw("directory", MAX_DIRECTORY_BYTES)?.to_vec();
            let argv = decode_argv(&mut decoder)?;
            let focus = decoder.boolean("tab focus")?;
            Some(Action::LaunchTab {
                directory,
                argv,
                focus,
            })
        }
        INPUT_LOCK => Some(Action::InputLock(InputLock::from_wire_tag(
            decoder.byte()?,
            "input lock operation",
        )?)),
        TOGGLE_SIDEBAR => Some(Action::ToggleSidebar),
        SET_SIDEBAR => Some(Action::SetSidebar {
            open: decoder.boolean("sidebar open")?,
        }),
        FOCUS_ATTENTION => Some(Action::FocusAttention {
            tab: decoder.string("tab id", MAX_ID_BYTES)?,
            target: decoder.string("attention target", MAX_ID_BYTES)?,
        }),
        NEXT_ATTENTION => Some(Action::NextAttention),
        PREVIOUS_ATTENTION => Some(Action::PreviousAttention),
        READ_TERMINAL => Some(Action::ReadTerminal {
            target: decoder.string("terminal target", MAX_ID_BYTES)?,
        }),
        READ_TERMINAL_HISTORY => Some(Action::ReadTerminalHistory {
            target: decoder.string("terminal target", MAX_ID_BYTES)?,
        }),
        EDIT_TERMINAL_HISTORY => Some(Action::EditTerminalHistory {
            target: decoder.string("terminal target", MAX_ID_BYTES)?,
        }),
        SEND_TERMINAL => Some(Action::SendTerminal {
            target: match decoder.byte()? {
                0 => SendTarget::Id(decoder.string("terminal target", MAX_ID_BYTES)?),
                1 => SendTarget::Focused {
                    expected_terminal: decoder.optional_id("expected terminal")?,
                },
                value => {
                    return Err(Error::InvalidTag {
                        field: "send target",
                        value,
                    });
                }
            },
            force: decoder.boolean("force")?,
            input: match decoder.byte()? {
                0 => TerminalInput::Paste(decoder.long_string("paste", MAX_PASTE_BYTES)?),
                1 => TerminalInput::Enter,
                2 => TerminalInput::Key(TerminalKey {
                    modifiers: decoder.byte()?,
                    key: decoder.string("terminal key", MAX_KEY_BYTES)?,
                }),
                value => {
                    return Err(Error::InvalidTag {
                        field: "terminal input",
                        value,
                    });
                }
            },
        }),
        subscription::SUBSCRIBE => {
            let (filter, after) = subscription::decode_subscribe(&mut decoder)?;
            Some(Action::Subscribe { filter, after })
        }
        _ => None,
    };
    if let Some(action) = action {
        decoder.finish()?;
        identity("request id", &id)?;
        validate_direct_action(&action)?;
        return Ok(Request { id, caller, action });
    }
    identity("request id", &id)?;
    let action = match tag {
        INVOKE_POPUP => Action::InvokePopup {
            tab: decoder.string("tab id", MAX_ID_BYTES)?,
            entry: decoder.string("entry id", MAX_ENTRY_ID_BYTES)?,
            expected_instance: decoder.optional_id("expected instance")?,
            intent: InvokeIntent::from_wire_tag(decoder.byte()?, "popup intent")?,
        },
        DISMISS_POPUP => Action::DismissPopup(PopupTarget {
            tab: decoder.string("tab id", MAX_ID_BYTES)?,
            instance: decoder.string("popup id", MAX_ID_BYTES)?,
        }),
        tag => Action::Workspace(decode_workspace_action(&mut decoder, tag)?),
    };
    decoder.finish()?;
    validate_popup_action(&action)?;
    Ok(Request { id, caller, action })
}

fn validate_direct_action(action: &Action) -> Result<()> {
    match action {
        Action::ClosePane { pane } => typed_id("pane id", pane, "p")?,
        Action::CloseColumn { pane, consent } => {
            typed_id("pane id", pane, "p")?;
            if let Some(consent) = consent {
                validate_close_consent(consent)?;
            }
        }
        Action::RenamePane { pane, name, tag } => {
            typed_id("pane id", pane, "p")?;
            validate_pane_rename(name.as_deref(), tag.as_deref())?;
        }
        Action::Edit { file } => validate_file(file)?,
        Action::RevealFiles { tab, path } => validate_reveal(tab.as_deref(), path)?,
        Action::CreatePane { tab, argv, .. } => validate_pane_creation(tab.as_deref(), argv)?,
        Action::LaunchTab {
            directory, argv, ..
        } => {
            validate_directory(directory)?;
            if !argv.is_empty() {
                validate_command(argv)?;
            }
        }
        Action::FocusAttention { tab, target } => {
            typed_id("tab id", tab, "t")?;
            typed_id("attention target", target, "pu")?;
        }
        Action::ReadTerminal { target }
        | Action::ReadTerminalHistory { target }
        | Action::EditTerminalHistory { target } => typed_id("terminal target", target, "pu")?,
        Action::SendTerminal { target, input, .. } => {
            validate_send_target(target)?;
            match input {
                TerminalInput::Paste(text) => validate_paste(text)?,
                TerminalInput::Key(key) => key.validate()?,
                TerminalInput::Enter => (),
            }
        }
        Action::Subscribe { filter, after } => {
            subscription::validate_subscribe(filter, after.as_ref())?
        }
        _ => (),
    }
    Ok(())
}

fn decode_argv(decoder: &mut Decoder<'_>) -> Result<Vec<Vec<u8>>> {
    decoder.items("command", MAX_COMMAND_ARGUMENTS, |decoder| {
        Ok(decoder
            .raw("command argument", MAX_COMMAND_ARGUMENT_BYTES)?
            .to_vec())
    })
}

fn decode_workspace_action(decoder: &mut Decoder<'_>, tag: u8) -> Result<WorkspaceAction> {
    let direction = |offset| match offset {
        0 => Direction::Left,
        1 => Direction::Right,
        2 => Direction::Up,
        _ => Direction::Down,
    };
    let action = match tag {
        32 => WorkspaceAction::NewWorkspace {
            name: decoder.optional_string("workspace name", MAX_WORKSPACE_NAME_BYTES)?,
            focus: decoder.boolean("workspace focus")?,
        },
        33 => WorkspaceAction::SwitchWorkspace {
            workspace: decode_workspace_target(decoder)?,
        },
        34 => WorkspaceAction::RenameWorkspace {
            workspace: decoder.optional("workspace target", decode_workspace_target)?,
            name: decoder.string("workspace name", MAX_WORKSPACE_NAME_BYTES)?,
        },
        35 => WorkspaceAction::CloseWorkspace {
            workspace: decode_workspace_target(decoder)?,
        },
        43 => WorkspaceAction::InspectWorkspace {
            workspace: decode_workspace_target(decoder)?,
        },
        0 => WorkspaceAction::Inspect,
        1 => WorkspaceAction::CreateTab,
        3 => {
            let id = decoder.string("focus id", MAX_ID_BYTES)?;
            typed_id("focus id", &id, "tpu")?;
            WorkspaceAction::FocusId(id)
        }
        4..=7 => WorkspaceAction::Focus(direction(tag - 4)),
        8 => WorkspaceAction::InspectRuntime,
        10 => WorkspaceAction::Present {
            workspace: decoder.boolean("presentation mode")?,
        },
        11 => WorkspaceAction::InspectPresentation,
        46 => WorkspaceAction::ReloadPresentation {
            venus: decoder.string("Venus path", MAX_DIRECTORY_BYTES)?,
            eonw: decoder.number()?,
            orbs: decoder.number()?,
            orbf: decoder.number()?,
        },
        12 => {
            let tab = decoder.string("tab id", MAX_ID_BYTES)?;
            typed_id("tab id", &tab, "t")?;
            let directory = decoder.raw("directory", MAX_DIRECTORY_BYTES)?.to_vec();
            validate_directory(&directory)?;
            WorkspaceAction::SetTabDirectory { tab, directory }
        }
        14..=17 => WorkspaceAction::Move(direction(tag - 14)),
        18 => {
            let tab = decoder.string("tab id", MAX_ID_BYTES)?;
            typed_id("tab id", &tab, "t")?;
            WorkspaceAction::CloseTab { tab }
        }
        value => {
            return Err(Error::InvalidTag {
                field: "action",
                value,
            });
        }
    };
    validate_workspace_request(&action)?;
    Ok(action)
}

/// Display characters accepted for pane labels and user pins, matching ORB-C15's cleaner.
pub fn pane_label_character(character: char) -> bool {
    !character.is_control()
        && !matches!(character,
        '\u{00ad}' | '\u{0600}'..='\u{0605}' | '\u{061c}' | '\u{06dd}' | '\u{070f}'
        | '\u{0890}'..='\u{0891}' | '\u{08e2}' | '\u{17b4}'..='\u{17b5}' | '\u{180e}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
}

/// Validate a bounded plain-text pin; Runtime trims it and clears an empty result.
pub fn validate_pane_name(name: &str) -> Result<()> {
    validate_pane_text("pane name", name)
}

/// Validate both fields before Runtime normalizes or changes either one.
pub fn validate_pane_rename(name: Option<&str>, tag: Option<&str>) -> Result<()> {
    if name.is_none() && tag.is_some() {
        return Err(Error::InvalidValue {
            field: "pane rename",
        });
    }
    if let Some(name) = name {
        validate_pane_name(name)?;
    }
    if let Some(tag) = tag {
        validate_pane_text("pane tag", tag)?;
    }
    Ok(())
}

fn validate_pane_text(field: &'static str, name: &str) -> Result<()> {
    if name.len() > MAX_PANE_NAME_BYTES {
        return Err(Error::FieldTooLong {
            field,
            length: name.len(),
        });
    }
    if name.chars().count() > MAX_PANE_NAME_CHARS || !name.chars().all(pane_label_character) {
        return Err(Error::InvalidValue { field });
    }
    Ok(())
}

fn validate_pane_label(pane: &Pane) -> Result<()> {
    if pane.label.len() > MAX_PANE_LABEL_BYTES {
        return Err(Error::FieldTooLong {
            field: "pane label",
            length: pane.label.len(),
        });
    }
    if let Some(pin) = &pane.pinned_name {
        validate_pane_name(pin)?;
        if pin.is_empty() || pin != pin.trim() {
            return Err(Error::InvalidValue { field: "pane name" });
        }
    }
    if let Some(tag) = &pane.tag {
        validate_pane_text("pane tag", tag)?;
        if tag.is_empty() || tag != tag.trim() {
            return Err(Error::InvalidValue { field: "pane tag" });
        }
    }
    if pane.label == pane.id
        || ["offline", "connecting", "unavailable"]
            .iter()
            .any(|state| pane.label == format!("{} {state}", pane.id))
    {
        return Ok(());
    }
    let Some(body) = pane
        .label
        .strip_prefix(&pane.id)
        .and_then(|rest| rest.strip_prefix("  "))
    else {
        return Err(Error::InvalidValue {
            field: "pane label",
        });
    };
    validate_pane_name(body).map_err(|_| Error::InvalidValue {
        field: "pane label",
    })?;
    if body.is_empty() {
        return Err(Error::InvalidValue {
            field: "pane label",
        });
    }
    Ok(())
}

/// Validate a workspace display name or selector, in Unicode characters rather than bytes.
pub fn validate_workspace_name(name: &str) -> Result<()> {
    nonempty("workspace name", name, MAX_WORKSPACE_NAME_BYTES)?;
    if name.chars().count() > MAX_WORKSPACE_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(Error::InvalidValue {
            field: "workspace name",
        });
    }
    Ok(())
}

fn validate_workspace_request(action: &WorkspaceAction) -> Result<()> {
    match action {
        WorkspaceAction::ReloadPresentation {
            venus,
            eonw,
            orbs,
            orbf,
        } => {
            nonempty("Venus path", venus, MAX_DIRECTORY_BYTES)?;
            if venus.as_bytes().contains(&0) || [*eonw, *orbs, *orbf].contains(&0) {
                return Err(Error::InvalidValue {
                    field: "reload presentation",
                });
            }
        }
        WorkspaceAction::NewWorkspace {
            name: Some(name), ..
        } => validate_workspace_name(name)?,
        WorkspaceAction::InspectWorkspace { workspace }
        | WorkspaceAction::SwitchWorkspace { workspace }
        | WorkspaceAction::CloseWorkspace { workspace } => validate_workspace_target(workspace)?,
        WorkspaceAction::RenameWorkspace { workspace, name } => {
            if let Some(workspace) = workspace {
                validate_workspace_target(workspace)?;
            }
            if !name.is_empty() {
                validate_workspace_name(name)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_workspace_target(target: &WorkspaceTarget) -> Result<()> {
    match target {
        WorkspaceTarget::Name(value) => validate_workspace_name(value),
        WorkspaceTarget::PersistentId(value) => persistent_identity(value),
        WorkspaceTarget::LocalId(value) => typed_id("workspace id", value, "s"),
    }
}

fn validate_popup_action(action: &Action) -> Result<()> {
    match action {
        Action::InvokePopup {
            tab,
            entry,
            expected_instance,
            intent,
        } => {
            typed_id("tab id", tab, "t")?;
            entry_id(entry)?;
            if let Some(id) = expected_instance {
                typed_id("popup id", id, "u")?;
                if *intent == InvokeIntent::Show {
                    return Err(Error::InvalidValue {
                        field: "show instance",
                    });
                }
            }
        }
        Action::DismissPopup(target) => {
            typed_id("tab id", &target.tab, "t")?;
            typed_id("popup id", &target.instance, "u")?;
        }
        Action::Workspace(_)
        | Action::CreateColumn
        | Action::CloseColumn { .. }
        | Action::ClosePane { .. }
        | Action::RenamePane { .. }
        | Action::MovePaneSideways(_)
        | Action::Edit { .. }
        | Action::RevealFiles { .. }
        | Action::CreatePane { .. }
        | Action::LaunchTab { .. }
        | Action::InputLock(_)
        | Action::ToggleSidebar
        | Action::SetSidebar { .. }
        | Action::FocusAttention { .. }
        | Action::NextAttention
        | Action::PreviousAttention
        | Action::ReadTerminal { .. }
        | Action::ReadTerminalHistory { .. }
        | Action::EditTerminalHistory { .. }
        | Action::SendTerminal { .. }
        | Action::Subscribe { .. } => (),
    }
    Ok(())
}

/// Accepts a paste for [`TerminalInput::Paste`] (EON-C36): nonempty text of
/// at most [`MAX_PASTE_BYTES`] with no control character other than tab, line
/// feed and carriage return. Too long text is `FieldTooLong`; anything else
/// it refuses is `InvalidValue`.
pub fn validate_paste(text: &str) -> Result<()> {
    if text.len() > MAX_PASTE_BYTES {
        return Err(Error::FieldTooLong {
            field: "paste",
            length: text.len(),
        });
    }
    if text.is_empty()
        || text
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r'))
    {
        return Err(Error::InvalidValue { field: "paste" });
    }
    Ok(())
}

/// A received tab's panes are flat until its independently carried layout is applied.
struct WireTab {
    tab: Tab,
    panes: Vec<Pane>,
}

#[derive(Clone, Copy)]
struct TabRef<'a> {
    tab: &'a Tab,
    flat_panes: &'a [Pane],
}

impl<'a> From<&'a Tab> for TabRef<'a> {
    fn from(tab: &'a Tab) -> Self {
        Self {
            tab,
            flat_panes: &[],
        }
    }
}

impl<'a> From<&'a WireTab> for TabRef<'a> {
    fn from(wire: &'a WireTab) -> Self {
        Self {
            tab: &wire.tab,
            flat_panes: &wire.panes,
        }
    }
}

impl<'a> TabRef<'a> {
    fn panes(self) -> impl Iterator<Item = &'a Pane> {
        self.tab.panes().chain(self.flat_panes)
    }
}

/// A snapshot payload is the column layout, the workspace with flattened
/// panes, then the Codex and Claude quotas and their last failures, Google's
/// quota and last failure, sidebar,
/// workspace summaries, the window-wide attention queue and running windows.
pub fn encode_response(response: &Response) -> Result<Vec<u8>> {
    macro_rules! terminal_read_prefix {
        ($payload:ident, $read:ident) => {
            encode_target(&mut $payload, &$read.target);
            encode_caller(&mut $payload, $read.caller.as_ref());
            $payload.u64($read.revision);
            $payload.byte($read.screen.wire_tag());
            $payload.number($read.rows);
            $payload.number($read.columns);
            $payload.string(&$read.title);
            $payload.raw(&$read.directory);
        };
    }
    let mut payload = Encoder::default();
    let kind = match response {
        Response::Snapshot(snapshot) => {
            let claude = snapshot.claude_quota.as_ref().map(QuotaRef::from);
            validate_snapshot_identity(snapshot)?;
            validate_focus(snapshot.focus.as_ref())?;
            let google = snapshot.google_quota.as_ref().map(QuotaRef::from);
            validate_workspace(snapshot, snapshot.tabs.iter().map(TabRef::from))?;
            validate_running(snapshot.running.as_ref())?;
            validate_busy(snapshot.busy.as_ref())?;
            validate_codex(snapshot.codex_quota.as_ref().map(QuotaRef::from))?;
            validate_claude(claude)?;
            validate_google(google)?;
            validate_failure(snapshot.google_quota_failure)?;
            validate_failure(snapshot.codex_quota_failure)?;
            validate_failure(snapshot.claude_quota_failure)?;
            payload.count(snapshot.tabs.len());
            for tab in &snapshot.tabs {
                encode_layout(&mut payload, tab)?;
            }
            encode_workspace(&mut payload, snapshot);
            encode_quota(
                &mut payload,
                snapshot.codex_quota.as_ref().map(QuotaRef::from),
            );
            encode_quota(&mut payload, claude);
            encode_failure_record(&mut payload, snapshot.codex_quota_failure);
            encode_failure_record(&mut payload, snapshot.claude_quota_failure);
            encode_quota(&mut payload, google);
            encode_failure_record(&mut payload, snapshot.google_quota_failure);
            payload.byte(snapshot.sidebar.wire_tag());
            encode_workspace_set(&mut payload, snapshot);
            encode_attention_queue(&mut payload, &snapshot.attention_queue);
            encode_running(&mut payload, snapshot.running.as_ref());
            encode_busy(&mut payload, snapshot.busy.as_ref());
            payload.string(&snapshot.generation);
            payload.string(&snapshot.created_build);
            payload.string(&snapshot.active_build);
            payload.optional(snapshot.focus.as_ref(), |encoder, focus| {
                encoder.byte(match focus.window_focused {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                });
                encode_caller(encoder, focus.target.as_ref());
            });
            encode_window_keys(&mut payload, snapshot);
            encode_recovery(&mut payload, snapshot.recovery.as_ref());
            payload.optional(snapshot.checkpoint_failure.as_ref(), write_failure);
            SNAPSHOT
        }
        Response::Failure(failure) => {
            encode_failure(&mut payload, failure)?;
            FAILURE
        }
        Response::Confirm(scope) => {
            validate_close_scope(scope)?;
            payload.string(&scope.generation);
            payload.string(&scope.pane);
            payload.byte(scope.end.wire_tag());
            payload.string(&scope.session);
            payload.count(scope.terminals.len());
            for terminal in &scope.terminals {
                encode_target(&mut payload, &terminal.target);
                payload.string(&terminal.run);
                payload.string(&terminal.name);
                payload.boolean(terminal.busy);
            }
            payload.count(scope.untracked.len());
            for run in &scope.untracked {
                payload.string(&run.terminal);
                payload.string(&run.run);
            }
            CONFIRM
        }
        Response::Ended(ended) => {
            generation_identity("generation", &ended.generation)?;
            payload.string(&ended.generation);
            ENDED
        }
        Response::Text(text) => {
            validate_terminal_text(text)?;
            terminal_read_prefix!(payload, text);
            payload.u32(text.omitted_rows);
            payload.long_raw(text.text.as_bytes());
            TEXT
        }
        Response::History(history) => {
            validate_terminal_history(history)?;
            terminal_read_prefix!(payload, history);
            payload.u32(history.omitted_lines);
            payload.u32(history.cut_bytes);
            payload.long_raw(history.text.as_bytes());
            HISTORY
        }
        Response::Sent(sent) => {
            validate_target(&sent.target)?;
            if let Some(caller) = &sent.caller {
                validate_target(caller)?;
            }
            validate_enter_delay(sent.enter_delay_ms)?;
            encode_target(&mut payload, &sent.target);
            encode_caller(&mut payload, sent.caller.as_ref());
            payload.boolean(sent.bracketed);
            payload.number(sent.enter_delay_ms);
            SENT
        }
        Response::Editing(editing) => {
            validate_editing(editing)?;
            encode_target(&mut payload, &editing.target);
            encode_caller(&mut payload, editing.caller.as_ref());
            encode_target(&mut payload, &editing.popup);
            EDITING
        }
    };
    frame(kind, payload.bytes)
}

fn validate_target(target: &TerminalTarget) -> Result<()> {
    typed_id("target workspace", &target.workspace, "s")?;
    typed_id("target tab", &target.tab, "t")?;
    match &target.id {
        TargetId::Pane(id) => typed_id("target pane", id, "p")?,
        TargetId::Popup(id) => typed_id("target popup", id, "u")?,
    }
    identity("target terminal", &target.terminal)
}

fn validate_close_runs<'a>(runs: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = HashSet::new();
    for run in runs {
        identity("run id", run)?;
        if !seen.insert(run) || seen.len() > MAX_SESSIONS + 1 {
            return Err(Error::InvalidValue {
                field: "close runs",
            });
        }
    }
    Ok(())
}

fn validate_close_consent(consent: &CloseConsent) -> Result<()> {
    generation_identity("generation", &consent.generation)?;
    validate_close_runs(consent.runs.iter().map(String::as_str))
}

fn validate_close_scope(scope: &CloseScope) -> Result<()> {
    generation_identity("generation", &scope.generation)?;
    typed_id("pane id", &scope.pane, "p")?;
    validate_workspace_name(&scope.session)?;
    if scope.terminals.len() > MAX_SESSIONS
        || (scope.end != CloseEnd::Window && !scope.untracked.is_empty())
    {
        return Err(Error::InvalidValue {
            field: "close scope",
        });
    }
    for terminal in &scope.terminals {
        validate_busy_terminal(&terminal.target, &terminal.name)?;
    }
    for run in &scope.untracked {
        identity("terminal id", &run.terminal)?;
    }
    validate_close_runs(
        scope
            .terminals
            .iter()
            .map(|terminal| terminal.run.as_str())
            .chain(scope.untracked.iter().map(|run| run.run.as_str())),
    )
}

fn encode_target(encoder: &mut Encoder, target: &TerminalTarget) {
    encoder.string(&target.workspace);
    encoder.string(&target.tab);
    let (tag, id) = match &target.id {
        TargetId::Pane(id) => (0, id),
        TargetId::Popup(id) => (1, id),
    };
    encoder.byte(tag);
    encoder.string(id);
    encoder.string(&target.terminal);
}

/// Accepts an [`Editing`] reply whose popup is a popup.
fn validate_editing(editing: &Editing) -> Result<()> {
    validate_target(&editing.target)?;
    if let Some(caller) = &editing.caller {
        validate_target(caller)?;
    }
    validate_target(&editing.popup)?;
    if !matches!(editing.popup.id, TargetId::Popup(_)) {
        return Err(Error::InvalidValue {
            field: "editing popup",
        });
    }
    Ok(())
}

fn decode_target(decoder: &mut Decoder<'_>) -> Result<TerminalTarget> {
    let workspace = decoder.string("target workspace", MAX_ID_BYTES)?;
    let tab = decoder.string("target tab", MAX_ID_BYTES)?;
    let id = match decoder.byte()? {
        0 => TargetId::Pane(decoder.string("target pane", MAX_ID_BYTES)?),
        1 => TargetId::Popup(decoder.string("target popup", MAX_ID_BYTES)?),
        value => {
            return Err(Error::InvalidTag {
                field: "target",
                value,
            });
        }
    };
    let target = TerminalTarget {
        workspace,
        tab,
        id,
        terminal: decoder.string("target terminal", MAX_ID_BYTES)?,
    };
    validate_target(&target)?;
    Ok(target)
}

fn encode_caller(encoder: &mut Encoder, caller: Option<&TerminalTarget>) {
    encoder.optional(caller, encode_target);
}

fn decode_caller(decoder: &mut Decoder<'_>) -> Result<Option<TerminalTarget>> {
    decoder.optional("caller", decode_target)
}

fn validate_terminal_text(text: &TerminalText) -> Result<()> {
    validate_terminal_read(
        &text.target,
        text.caller.as_ref(),
        text.title.len() + text.directory.len(),
        ("terminal text", &text.text, MAX_TERMINAL_TEXT_BYTES),
    )
}

fn validate_terminal_history(history: &TerminalHistory) -> Result<()> {
    validate_terminal_read(
        &history.target,
        history.caller.as_ref(),
        history.title.len() + history.directory.len(),
        ("history text", &history.text, MAX_HISTORY_TEXT_BYTES),
    )
}

fn validate_terminal_read(
    target: &TerminalTarget,
    caller: Option<&TerminalTarget>,
    metadata: usize,
    (field, text, bound): (&'static str, &str, usize),
) -> Result<()> {
    validate_target(target)?;
    if let Some(caller) = caller {
        validate_target(caller)?;
    }
    if metadata > MAX_TERMINAL_METADATA_BYTES {
        return Err(Error::FieldTooLong {
            field: "terminal title and directory",
            length: metadata,
        });
    }
    if text.len() > bound {
        return Err(Error::FieldTooLong {
            field,
            length: text.len(),
        });
    }
    if text
        .chars()
        .any(|character| character.is_control() && character != '\n')
    {
        return Err(Error::InvalidValue { field });
    }
    Ok(())
}

fn validate_enter_delay(delay: u16) -> Result<()> {
    if delay > MAX_ENTER_DELAY_MS {
        return Err(Error::InvalidValue {
            field: "enter delay",
        });
    }
    Ok(())
}

pub fn decode_response(bytes: &[u8]) -> Result<Response> {
    let (kind, payload) = unframe(bytes)?;
    let mut decoder = Decoder::new(payload);
    if kind == FAILURE {
        let failure = decode_failure(&mut decoder)?;
        decoder.finish()?;
        return Ok(Response::Failure(failure));
    }
    if kind == CONFIRM {
        let generation = decoder.string("generation", MAX_ID_BYTES)?;
        let pane = decoder.string("pane id", MAX_ID_BYTES)?;
        let end = CloseEnd::from_wire_tag(decoder.byte()?, "close end")?;
        let session = decoder.string("session name", MAX_WORKSPACE_NAME_BYTES)?;
        let terminals = decoder.items("close terminals", MAX_SESSIONS, |decoder| {
            Ok(CloseTerminal {
                target: decode_target(decoder)?,
                run: decoder.string("run id", MAX_ID_BYTES)?,
                name: decoder.string("busy name", MAX_PANE_LABEL_BYTES)?,
                busy: decoder.boolean("close busy")?,
            })
        })?;
        let untracked = decoder.items("untracked runs", MAX_SESSIONS + 1, |decoder| {
            Ok(UntrackedRun {
                terminal: decoder.string("terminal id", MAX_ID_BYTES)?,
                run: decoder.string("run id", MAX_ID_BYTES)?,
            })
        })?;
        let scope = CloseScope {
            generation,
            pane,
            end,
            session,
            terminals,
            untracked,
        };
        decoder.finish()?;
        validate_close_scope(&scope)?;
        return Ok(Response::Confirm(scope));
    }
    if kind == ENDED {
        let ended = Ended {
            generation: decoder.string("generation", MAX_ID_BYTES)?,
        };
        generation_identity("generation", &ended.generation)?;
        decoder.finish()?;
        return Ok(Response::Ended(ended));
    }
    if kind == TEXT {
        let text = TerminalText {
            target: decode_target(&mut decoder)?,
            caller: decode_caller(&mut decoder)?,
            revision: decoder.u64()?,
            screen: Screen::from_wire_tag(decoder.byte()?, "screen")?,
            rows: decoder.number()?,
            columns: decoder.number()?,
            title: decoder.string("terminal title", MAX_TERMINAL_METADATA_BYTES)?,
            directory: decoder
                .raw("terminal directory", MAX_TERMINAL_METADATA_BYTES)?
                .to_vec(),
            omitted_rows: decoder.u32()?,
            text: decoder.long_string("terminal text", MAX_TERMINAL_TEXT_BYTES)?,
        };
        decoder.finish()?;
        validate_terminal_text(&text)?;
        return Ok(Response::Text(text));
    }
    if kind == HISTORY {
        let history = TerminalHistory {
            target: decode_target(&mut decoder)?,
            caller: decode_caller(&mut decoder)?,
            revision: decoder.u64()?,
            screen: Screen::from_wire_tag(decoder.byte()?, "screen")?,
            rows: decoder.number()?,
            columns: decoder.number()?,
            title: decoder.string("terminal title", MAX_TERMINAL_METADATA_BYTES)?,
            directory: decoder
                .raw("terminal directory", MAX_TERMINAL_METADATA_BYTES)?
                .to_vec(),
            omitted_lines: decoder.u32()?,
            cut_bytes: decoder.u32()?,
            text: decoder.long_string("history text", MAX_HISTORY_TEXT_BYTES)?,
        };
        decoder.finish()?;
        validate_terminal_history(&history)?;
        return Ok(Response::History(history));
    }
    if kind == SENT {
        let sent = Sent {
            target: decode_target(&mut decoder)?,
            caller: decode_caller(&mut decoder)?,
            bracketed: decoder.boolean("bracketed")?,
            enter_delay_ms: decoder.number()?,
        };
        decoder.finish()?;
        validate_enter_delay(sent.enter_delay_ms)?;
        return Ok(Response::Sent(sent));
    }
    if kind == EDITING {
        let editing = Editing {
            target: decode_target(&mut decoder)?,
            caller: decode_caller(&mut decoder)?,
            popup: decode_target(&mut decoder)?,
        };
        decoder.finish()?;
        validate_editing(&editing)?;
        return Ok(Response::Editing(editing));
    }
    if kind != SNAPSHOT {
        return Err(Error::InvalidKind { value: kind });
    }
    let layouts = decoder.items("tabs", MAX_TABS, decode_layout)?;
    let WorkspaceBody {
        active_tab,
        geometry,
        entries,
        tabs: wire_tabs,
    } = decode_workspace(&mut decoder)?;
    let tabs = Vec::with_capacity(wire_tabs.len());
    let codex_quota = decode_quota(&mut decoder)?;
    let claude = decode_quota(&mut decoder)?;
    let codex_quota_failure = decode_failure_record(&mut decoder)?;
    let claude_quota_failure = decode_failure_record(&mut decoder)?;
    let google = decode_quota(&mut decoder)?;
    validate_google(google.as_ref().map(QuotaRef::from))?;
    let google_quota = google.map(|quota| GoogleQuota {
        state: if quota.state == CodexQuotaState::Stale {
            GoogleQuotaState::Stale
        } else {
            GoogleQuotaState::Fresh
        },
        observed_at: quota.observed_at,
        windows: quota.windows,
    });
    let google_quota_failure = decode_failure_record(&mut decoder)?;
    validate_failure(google_quota_failure)?;
    let sidebar = Sidebar::from_wire_tag(decoder.byte()?, "sidebar")?;
    let workspace = decoder.string("workspace", MAX_ID_BYTES)?;
    let active_workspace = decoder.string("active workspace", MAX_ID_BYTES)?;
    let workspaces = decoder.items("workspaces", MAX_WORKSPACES, decode_workspace_info)?;
    let attention_queue = decoder.items("attention queue", MAX_SESSIONS, |decoder| {
        Ok(QueueEntry {
            workspace: decoder.string("queue workspace", MAX_ID_BYTES)?,
            tab: decoder.string("queue tab", MAX_ID_BYTES)?,
            target: decoder.string("queue target", MAX_ID_BYTES)?,
            attention: decode_attention(decoder)?.ok_or(Error::InvalidSnapshot {
                field: "attention queue",
            })?,
        })
    })?;
    let running = decode_running(&mut decoder)?;
    validate_running(running.as_ref())?;
    let busy = decode_busy(&mut decoder)?;
    let generation = decoder.string("generation", 35)?;
    let created_build = decoder.string("created build", 35)?;
    let active_build = decoder.string("active build", 35)?;
    let focus = decoder.optional("window focus", |decoder| {
        Ok(Focus {
            window_focused: match decoder.byte()? {
                0 => None,
                1 => Some(false),
                2 => Some(true),
                value => {
                    return Err(Error::InvalidTag {
                        field: "native focus",
                        value,
                    });
                }
            },
            target: decode_caller(decoder)?,
        })
    })?;
    let released_shortcuts = ReleasedShortcuts(decoder.byte()?);
    let input_locked = decoder.boolean("input locked")?;
    let input_lock = decode_shortcut(&mut decoder)?;
    let mut snapshot = Snapshot {
        recovery: decode_recovery(&mut decoder)?,
        checkpoint_failure: decoder.optional("checkpoint failure", decode_failure)?,
        focus,
        released_shortcuts,
        input_locked,
        input_lock,
        generation,
        created_build,
        active_build,
        workspace,
        active_workspace,
        workspaces,
        active_tab,
        geometry,
        entries,
        tabs,
        codex_quota,
        claude_quota: None,
        google_quota,
        google_quota_failure,
        codex_quota_failure,
        claude_quota_failure,
        sidebar,
        attention_queue,
        running,
        busy,
    };
    validate_focus(snapshot.focus.as_ref())?;
    validate_snapshot_identity(&snapshot)?;
    validate_busy(snapshot.busy.as_ref())?;
    validate_workspace(&snapshot, wire_tabs.iter().map(TabRef::from))?;
    validate_codex(snapshot.codex_quota.as_ref().map(QuotaRef::from))?;
    validate_claude(claude.as_ref().map(QuotaRef::from))?;
    validate_failure(snapshot.codex_quota_failure)?;
    validate_failure(snapshot.claude_quota_failure)?;
    snapshot.claude_quota = claude.map(|quota| ClaudeQuota {
        state: if quota.state == CodexQuotaState::Stale {
            ClaudeQuotaState::Stale
        } else {
            ClaudeQuotaState::Fresh
        },
        observed_at: quota.observed_at,
        windows: quota.windows,
    });
    decoder.finish()?;

    if wire_tabs.len() != layouts.len() {
        return Err(Error::InvalidSnapshot { field: "columns" });
    }
    for (tab, layout) in wire_tabs.into_iter().zip(layouts) {
        snapshot.tabs.push(assemble_tab(tab, layout)?);
    }
    Ok(Response::Snapshot(snapshot))
}

fn encode_attention_queue(encoder: &mut Encoder, queue: &[QueueEntry]) {
    encoder.items(queue, |encoder, entry| {
        encoder.string(&entry.workspace);
        encoder.string(&entry.tab);
        encoder.string(&entry.target);
        encode_attention(encoder, Some(&entry.attention));
    });
}

fn encode_workspace_set(encoder: &mut Encoder, snapshot: &Snapshot) {
    encoder.string(&snapshot.workspace);
    encoder.string(&snapshot.active_workspace);
    encoder.items(&snapshot.workspaces, encode_workspace_info);
}

fn encode_workspace_info(encoder: &mut Encoder, workspace: &WorkspaceInfo) {
    encoder.string(&workspace.id);
    encoder.optional_string(workspace.persistent_id.as_deref());
    encoder.optional(workspace.registration_error.as_ref(), |encoder, failure| {
        encoder.string(&failure.code);
        encoder.string(&failure.detail);
    });
    encoder.optional_string(workspace.name.as_deref());
    encoder.count(workspace.tab_count);
    encode_state(encoder, workspace.attention);
    encoder.byte(workspace.recency);
}

fn decode_workspace_info(decoder: &mut Decoder<'_>) -> Result<WorkspaceInfo> {
    Ok(WorkspaceInfo {
        id: decoder.string("workspace id", MAX_ID_BYTES)?,
        persistent_id: decoder.optional_id("persistent id")?,
        registration_error: decoder.optional("registration error", |decoder| {
            Ok(Failure {
                code: decoder.string("failure code", MAX_ID_BYTES)?,
                detail: decoder.string("failure detail", MAX_DETAIL_BYTES)?,
                checkpoint: None,
            })
        })?,
        name: decoder.optional_string("workspace name", MAX_WORKSPACE_NAME_BYTES)?,
        tab_count: decoder.count("workspace tabs", MAX_TABS)?,
        attention: decode_state(decoder, "workspace attention")?,
        recency: decoder.byte()?,
    })
}

fn encode_workspace(encoder: &mut Encoder, snapshot: &Snapshot) {
    encoder.string(&snapshot.active_tab);
    for margin in [
        snapshot.geometry.side_margin,
        snapshot.geometry.vertical_margin,
    ] {
        encoder.u32(margin.to_bits());
    }
    encoder.count(snapshot.entries.len());
    for entry in &snapshot.entries {
        encoder.string(&entry.id);
        encoder.string(&entry.label);
        encode_popup_key(encoder, &entry.shortcut);
    }
    encoder.items(&snapshot.tabs, encode_wire_tab);
}

fn encode_wire_tab(encoder: &mut Encoder, tab: &Tab) {
    encoder.string(&tab.id);
    encoder.raw(&tab.directory);
    encoder.boolean(tab.pending);
    encoder.boolean(tab.inert);
    encoder.optional_string(tab.selected_pane.as_deref());
    encoder.optional_string(tab.selected_popup.as_deref());
    encoder.count(tab.panes().count());
    for pane in tab.panes() {
        encode_pane(encoder, pane);
    }
    encoder.items(&tab.popups, encode_popup);
    encode_state(encoder, tab.attention_rollup);
}

fn encode_pane(encoder: &mut Encoder, pane: &Pane) {
    encoder.string(&pane.id);
    encoder.string(&pane.session);
    encoder.raw(&pane.endpoint);
    encoder.boolean(pane.live);
    encoder.string(&pane.label);
    encoder.optional_string(pane.pinned_name.as_deref());
    encoder.optional_string(pane.tag.as_deref());
    encode_attention(encoder, pane.attention.as_ref());
    encoder.optional(pane.stopped_reason, |encoder, reason| {
        encoder.byte(reason.wire_tag())
    });
}

fn encode_popup(encoder: &mut Encoder, popup: &Popup) {
    encoder.string(&popup.id);
    encoder.string(&popup.entry);
    encoder.string(&popup.session);
    encoder.raw(&popup.endpoint);
    encode_attention(encoder, popup.attention.as_ref());
    encoder.optional(popup.stopped_reason, |encoder, reason| {
        encoder.byte(reason.wire_tag())
    });
    encoder.boolean(popup.catalog_missing);
    encoder.optional_string(popup.saved_label.as_deref());
    encoder.optional(popup.launch_directory.as_deref(), |e, dir| e.raw(dir));
}

/// A tab's column layout: the column count, then each column's pane count
/// and expanded pane index.
fn encode_layout(encoder: &mut Encoder, tab: &Tab) -> Result<()> {
    validate_columns(tab)?;
    encoder.count(tab.columns.len());
    for column in &tab.columns {
        encoder.count(column.panes.len());
        let expanded = column
            .panes
            .iter()
            .position(|pane| pane.id == column.expanded)
            .expect("validated expanded pane");
        encoder.count(expanded);
    }
    Ok(())
}

type Layout = Vec<(usize, usize)>;

fn decode_layout(decoder: &mut Decoder<'_>) -> Result<Layout> {
    let columns = decoder.count("columns", MAX_COLUMNS)?;
    let mut layout = Vec::with_capacity(columns);
    for _ in 0..columns {
        let panes = decoder.count("column panes", MAX_SESSIONS)?;
        layout.push((panes, decoder.count("expanded pane", MAX_SESSIONS)?));
    }
    Ok(layout)
}

/// Rebuilds a carried tab's columns from its layout.
fn assemble_tab(WireTab { mut tab, panes }: WireTab, layout: Layout) -> Result<Tab> {
    if layout.iter().map(|(panes, _)| panes).sum::<usize>() != panes.len() {
        return Err(Error::InvalidSnapshot { field: "columns" });
    }
    let mut panes = panes.into_iter();
    let mut columns = Vec::with_capacity(layout.len());
    for (count, expanded) in layout {
        let panes: Vec<_> = panes.by_ref().take(count).collect();
        let Some(pane) = panes.get(expanded) else {
            return Err(Error::InvalidSnapshot {
                field: "expanded pane",
            });
        };
        columns.push(Column {
            expanded: pane.id.clone(),
            panes,
        });
    }
    tab.columns = columns;
    validate_columns(&tab)?;
    Ok(tab)
}

struct WorkspaceBody {
    active_tab: String,
    geometry: PopupGeometry,
    entries: Vec<PopupEntry>,
    tabs: Vec<WireTab>,
}

fn decode_workspace(decoder: &mut Decoder<'_>) -> Result<WorkspaceBody> {
    let active_tab = decoder.string("active tab", MAX_ID_BYTES)?;
    let geometry = PopupGeometry {
        side_margin: f32::from_bits(decoder.u32()?),
        vertical_margin: f32::from_bits(decoder.u32()?),
    };
    let count = decoder.count("entries", MAX_ENTRIES)?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(PopupEntry {
            id: decoder.string("entry id", MAX_ENTRY_ID_BYTES)?,
            label: decoder.string("entry label", MAX_LABEL_BYTES)?,
            shortcut: decode_popup_key(decoder)?,
        });
    }
    let count = decoder.count("tabs", MAX_TABS)?;
    let mut tabs = Vec::with_capacity(count);
    let mut sessions = 0;
    for _ in 0..count {
        tabs.push(decode_wire_tab(decoder, &mut sessions)?);
    }
    Ok(WorkspaceBody {
        active_tab,
        geometry,
        entries,
        tabs,
    })
}

/// Decodes one carried tab; `sessions` counts the terminals already decoded
/// against the shared session bound.
fn decode_wire_tab(decoder: &mut Decoder<'_>, sessions: &mut usize) -> Result<WireTab> {
    let id = decoder.string("tab id", MAX_ID_BYTES)?;
    let directory = decoder.raw("directory", MAX_DIRECTORY_BYTES)?.to_vec();
    let pending = decoder.boolean("pending tab")?;
    let inert = decoder.boolean("inert tab")?;
    let selected_pane = decoder.optional_id("selected pane")?;
    let selected_popup = decoder.optional_id("selected popup")?;
    let count = decoder.count("sessions", MAX_SESSIONS - *sessions)?;
    *sessions += count;
    let mut panes = Vec::with_capacity(count);
    for _ in 0..count {
        panes.push(decode_pane(decoder)?);
    }
    let count = decoder.count("sessions", (MAX_SESSIONS - *sessions).min(MAX_ENTRIES))?;
    *sessions += count;
    let mut popups = Vec::with_capacity(count);
    for _ in 0..count {
        popups.push(decode_popup(decoder)?);
    }
    Ok(WireTab {
        tab: Tab {
            id,
            directory,
            pending,
            inert,
            selected_pane,
            selected_popup,
            columns: Vec::new(),
            popups,
            attention_rollup: decode_state(decoder, "attention rollup")?,
        },
        panes,
    })
}

fn decode_pane(decoder: &mut Decoder<'_>) -> Result<Pane> {
    Ok(Pane {
        id: decoder.string("pane id", MAX_ID_BYTES)?,
        session: decoder.string("session id", MAX_ID_BYTES)?,
        endpoint: decoder.raw("endpoint", MAX_ENDPOINT_BYTES)?.to_vec(),
        live: decoder.boolean("liveness")?,
        label: decoder.string("pane label", MAX_PANE_LABEL_BYTES)?,
        pinned_name: decoder.optional_string("pane name", MAX_PANE_NAME_BYTES)?,
        tag: decoder.optional_string("pane tag", MAX_PANE_NAME_BYTES)?,
        attention: decode_attention(decoder)?,
        stopped_reason: decoder.optional("stopped reason", |decoder| {
            StoppedReason::from_wire_tag(decoder.byte()?, "stopped reason")
        })?,
    })
}

fn decode_popup(decoder: &mut Decoder<'_>) -> Result<Popup> {
    Ok(Popup {
        id: decoder.string("popup id", MAX_ID_BYTES)?,
        entry: decoder.string("entry id", MAX_ENTRY_ID_BYTES)?,
        session: decoder.string("session id", MAX_ID_BYTES)?,
        endpoint: decoder.raw("endpoint", MAX_ENDPOINT_BYTES)?.to_vec(),
        attention: decode_attention(decoder)?,
        stopped_reason: decoder.optional("stopped reason", |decoder| {
            StoppedReason::from_wire_tag(decoder.byte()?, "stopped reason")
        })?,
        catalog_missing: decoder.boolean("catalog missing")?,
        saved_label: decoder.optional_string("saved popup label", MAX_LABEL_BYTES)?,
        launch_directory: decoder.optional("popup directory", |d| {
            Ok(d.raw("popup directory", MAX_DIRECTORY_BYTES)?.to_vec())
        })?,
    })
}

fn validate_recovery(recovery: &Recovery) -> Result<()> {
    nonempty("recovery code", &recovery.code, MAX_ID_BYTES)?;
    if recovery.detail.len() > MAX_DETAIL_BYTES {
        return Err(Error::FieldTooLong {
            field: "recovery detail",
            length: recovery.detail.len(),
        });
    }
    if let Some(path) = &recovery.preserved_path {
        validate_absolute_path("preserved path", path)?;
    }
    Ok(())
}

fn encode_recovery(encoder: &mut Encoder, recovery: Option<&Recovery>) {
    encoder.optional(recovery, |encoder, recovery| {
        encoder.byte(recovery.state.wire_tag());
        write_recovery_detail(encoder, recovery);
    });
}

fn write_recovery_detail(encoder: &mut Encoder, recovery: &Recovery) {
    encoder.string(&recovery.code);
    encoder.string(&recovery.detail);
    encoder.optional(recovery.preserved_path.as_deref(), |e, path| e.raw(path));
}

fn decode_recovery(decoder: &mut Decoder<'_>) -> Result<Option<Recovery>> {
    decoder.optional("recovery", |decoder| {
        let state = RecoveryState::from_wire_tag(decoder.byte()?, "recovery state")?;
        read_recovery_detail(decoder, state)
    })
}

fn read_recovery_detail(decoder: &mut Decoder<'_>, state: RecoveryState) -> Result<Recovery> {
    let recovery = Recovery {
        state,
        code: decoder.string("recovery code", MAX_ID_BYTES)?,
        detail: decoder.string("recovery detail", MAX_DETAIL_BYTES)?,
        preserved_path: decoder.optional("preserved path", |decoder| {
            Ok(decoder.raw("preserved path", MAX_DIRECTORY_BYTES)?.to_vec())
        })?,
    };
    validate_recovery(&recovery)?;
    Ok(recovery)
}

fn encode_window_keys(encoder: &mut Encoder, snapshot: &Snapshot) {
    encoder.byte(snapshot.released_shortcuts.0);
    encoder.boolean(snapshot.input_locked);
    encode_shortcut(encoder, &snapshot.input_lock);
}

fn encode_shortcut(encoder: &mut Encoder, shortcut: &Shortcut) {
    encoder.byte(shortcut.modifiers);
    encoder.string(&shortcut.key);
}

fn decode_shortcut(decoder: &mut Decoder<'_>) -> Result<Shortcut> {
    Ok(Shortcut {
        modifiers: decoder.byte()?,
        key: decoder.string("shortcut key", MAX_KEY_BYTES)?,
    })
}

/// A tag (0 bound, 1 unbound, 2 overridden), then a bound or default
/// shortcut as modifiers and key, then an overriding entry's id.
fn encode_popup_key(encoder: &mut Encoder, key: &PopupKey) {
    match key {
        PopupKey::Bound(bound) => {
            encoder.byte(0);
            encode_shortcut(encoder, bound);
        }
        PopupKey::Unbound => encoder.byte(1),
        PopupKey::Overridden { default, by } => {
            encoder.byte(2);
            encode_shortcut(encoder, default);
            encoder.string(by);
        }
    }
}

fn decode_popup_key(decoder: &mut Decoder<'_>) -> Result<PopupKey> {
    Ok(match decoder.byte()? {
        0 => PopupKey::Bound(decode_shortcut(decoder)?),
        1 => PopupKey::Unbound,
        2 => PopupKey::Overridden {
            default: decode_shortcut(decoder)?,
            by: decoder.string("entry id", MAX_ENTRY_ID_BYTES)?,
        },
        value => {
            return Err(Error::InvalidTag {
                field: "popup key",
                value,
            });
        }
    })
}

fn entry_id(id: &str) -> Result<()> {
    nonempty("entry id", id, MAX_ENTRY_ID_BYTES)?;
    identity("entry id", id)
}

/// Checks everything but the column layout, over the tabs as carried; the
/// snapshot's own tabs are not read.
fn validate_workspace<'a>(
    snapshot: &Snapshot,
    tabs: impl ExactSizeIterator<Item = TabRef<'a>> + Clone,
) -> Result<()> {
    if tabs.len() == 0 || tabs.len() > MAX_TABS {
        return Err(Error::InvalidSnapshot { field: "tabs" });
    }
    if snapshot.entries.len() > MAX_ENTRIES {
        return Err(Error::InvalidSnapshot { field: "entries" });
    }
    for margin in [
        snapshot.geometry.side_margin,
        snapshot.geometry.vertical_margin,
    ] {
        if !margin.is_finite() || !(0.0..=128.0).contains(&margin) {
            return Err(Error::InvalidValue {
                field: "popup margin",
            });
        }
    }
    if snapshot.released_shortcuts.0 >> crate::shortcuts::RELEASE_CHOICES.len() != 0 {
        return Err(Error::InvalidSnapshot {
            field: "released shortcuts",
        });
    }
    crate::shortcuts::validate_input_lock(&snapshot.input_lock)?;
    let mut entries = HashSet::new();
    let mut shortcuts = HashSet::new();
    for entry in &snapshot.entries {
        entry_id(&entry.id)?;
        nonempty("entry label", &entry.label, MAX_LABEL_BYTES)?;
        if entry.label.chars().any(char::is_control) {
            return Err(Error::InvalidValue {
                field: "entry label",
            });
        }
        let unique = match &entry.shortcut {
            PopupKey::Bound(shortcut) => {
                shortcut.validate()?;
                if snapshot.released_shortcuts.includes_chord(shortcut) {
                    return Err(Error::InvalidSnapshot {
                        field: "released shortcuts",
                    });
                }
                if shortcut == &snapshot.input_lock {
                    return Err(Error::InvalidSnapshot {
                        field: "input lock shortcut",
                    });
                }
                shortcuts.insert(shortcut)
            }
            PopupKey::Unbound => true,
            PopupKey::Overridden { default, by } => {
                default.validate()?;
                entry_id(by)?;
                // The overriding entry is another listed one bound to the default.
                snapshot
                    .entries
                    .iter()
                    .any(|other| &other.id == by && other.shortcut.bound() == Some(default))
            }
        };
        if !entries.insert(entry.id.as_str()) || !unique {
            return Err(Error::InvalidSnapshot { field: "entries" });
        }
    }
    validate_tabs(tabs.clone(), Some(&entries))?;
    if snapshot.recovery.is_some() || snapshot.checkpoint_failure.is_some() {
        for view in tabs.clone() {
            if view
                .panes()
                .any(|pane| !recovery_terminal_id(&pane.session))
                || view
                    .tab
                    .popups
                    .iter()
                    .any(|popup| !recovery_terminal_id(&popup.session))
            {
                return Err(Error::InvalidSnapshot {
                    field: "checkpoint terminal",
                });
            }
        }
    }
    if !tabs.clone().any(|view| view.tab.id == snapshot.active_tab) {
        return Err(Error::InvalidSnapshot {
            field: "active tab",
        });
    }
    if snapshot.workspaces.is_empty() || snapshot.workspaces.len() > MAX_WORKSPACES {
        return Err(Error::InvalidSnapshot {
            field: "workspaces",
        });
    }
    let mut workspace_ids = HashSet::new();
    let mut persistent_ids = HashSet::new();
    for workspace in &snapshot.workspaces {
        validate_workspace_info(workspace)?;
        if !workspace_ids.insert(workspace.id.as_str()) {
            return Err(Error::InvalidSnapshot {
                field: "workspace id",
            });
        }
        if let Some(id) = &workspace.persistent_id
            && !persistent_ids.insert(id.as_str())
        {
            return Err(Error::InvalidSnapshot {
                field: "persistent id",
            });
        }
    }
    if !workspace_ids.contains(snapshot.active_workspace.as_str()) {
        return Err(Error::InvalidSnapshot {
            field: "active workspace",
        });
    }
    // The ranks are 0 to M-1 once each, with 0 on the shown workspace.
    let mut ranks: Vec<_> = snapshot.workspaces.iter().map(|w| w.recency).collect();
    ranks.sort_unstable();
    if ranks
        .iter()
        .enumerate()
        .any(|(index, rank)| usize::from(*rank) != index)
        || snapshot.workspaces.iter().any(|workspace| {
            (workspace.recency == 0) != (workspace.id == snapshot.active_workspace)
        })
    {
        return Err(Error::InvalidSnapshot {
            field: "workspace recency",
        });
    }
    if snapshot
        .workspaces
        .iter()
        .find(|workspace| workspace.id == snapshot.workspace)
        .is_none_or(|workspace| {
            workspace.tab_count != tabs.len()
                || workspace.attention
                    != tabs
                        .clone()
                        .filter_map(|view| view.tab.attention_rollup)
                        .min()
        })
    {
        return Err(Error::InvalidSnapshot {
            field: "workspace projection",
        });
    }
    if snapshot.attention_queue.len() > MAX_SESSIONS {
        return Err(Error::InvalidSnapshot {
            field: "attention queue",
        });
    }
    for entry in &snapshot.attention_queue {
        typed_id("queue workspace", &entry.workspace, "s")?;
        typed_id("queue tab", &entry.tab, "t")?;
        typed_id("queue target", &entry.target, "pu")?;
        if !workspace_ids.contains(entry.workspace.as_str())
            || !queued(entry.attention.state)
            || entry.attention.record.is_none()
        {
            return Err(Error::InvalidSnapshot {
                field: "attention queue",
            });
        }
        validate_attention(&entry.attention)?;
    }
    Ok(())
}

/// The states EON-C31's attention queue holds.
fn queued(state: AttentionState) -> bool {
    matches!(
        state,
        AttentionState::NeedsInput | AttentionState::Error | AttentionState::Finished
    )
}

/// A session id is `s` and a positive number without leading zeros.
fn validate_workspace_id(id: &str) -> Result<()> {
    if !ids::local_id(id, "s") {
        return Err(Error::InvalidSnapshot {
            field: "workspace id",
        });
    }
    Ok(())
}

/// Checks one workspace summary on its own; set rules stay with the caller.
fn validate_workspace_info(workspace: &WorkspaceInfo) -> Result<()> {
    validate_workspace_id(&workspace.id)?;
    if let Some(id) = &workspace.persistent_id {
        persistent_identity(id)?;
    }
    if let Some(error) = &workspace.registration_error {
        if error.checkpoint.is_some() {
            return Err(Error::InvalidSnapshot {
                field: "registration error",
            });
        }
        identity("failure code", &error.code)?;
        nonempty("failure detail", &error.detail, MAX_DETAIL_BYTES)?;
    }
    if let Some(name) = &workspace.name {
        validate_workspace_name(name)?;
    }
    if workspace.tab_count == 0 || workspace.tab_count > MAX_TABS {
        return Err(Error::InvalidSnapshot {
            field: "workspace tabs",
        });
    }
    Ok(())
}

/// Checks a run of one workspace's tabs as carried: identities, selections,
/// surfaces, rollups and pane labels. `entries` is the popup catalog when the
/// message carries one.
fn validate_tabs<'a>(
    tabs: impl Iterator<Item = TabRef<'a>> + Clone,
    entries: Option<&HashSet<&str>>,
) -> Result<()> {
    let mut identities = HashSet::new();
    let mut sessions = HashSet::new();
    let mut endpoints = HashSet::new();
    for view in tabs.clone() {
        let tab = view.tab;
        let has_panes = view.panes().next().is_some();
        typed_id("tab id", &tab.id, "t")?;
        validate_directory(&tab.directory)?;
        if !identities.insert(tab.id.as_str()) {
            return Err(Error::InvalidSnapshot { field: "tab id" });
        }
        if !has_panes && tab.popups.is_empty() && !tab.inert {
            return Err(Error::InvalidSnapshot { field: "empty tab" });
        }
        if tab.inert
            && (tab.pending || has_panes || tab.popups.iter().any(|p| p.stopped_reason.is_none()))
        {
            return Err(Error::InvalidSnapshot { field: "inert tab" });
        }
        if tab.popups.len() > MAX_ENTRIES {
            return Err(Error::InvalidSnapshot { field: "sessions" });
        }
        if tab
            .selected_pane
            .as_ref()
            .is_some_and(|id| !view.panes().any(|pane| pane.id == *id))
            || (tab.selected_pane.is_none() && has_panes)
        {
            return Err(Error::InvalidSnapshot {
                field: "selected pane",
            });
        }
        if tab
            .selected_popup
            .as_ref()
            .is_some_and(|id| !tab.popups.iter().any(|popup| popup.id == *id))
        {
            return Err(Error::InvalidSnapshot {
                field: "selected popup",
            });
        }
        if tab.pending
            && (has_panes
                || tab.popups.len() != 1
                || tab.popups[0].entry != FILES_ENTRY
                || tab.selected_popup.as_ref() != Some(&tab.popups[0].id))
        {
            return Err(Error::InvalidSnapshot {
                field: "pending tab",
            });
        }
        let mut tab_entries = HashSet::new();
        for popup in &tab.popups {
            validate_saved_popup(popup)?;
            entry_id(&popup.entry)?;
            // Project shows the tab's Files pair and never has a popup of its own.
            if entries.is_some_and(|entries| {
                entries.contains(popup.entry.as_str()) == popup.catalog_missing
            }) || popup.entry == PROJECT_ENTRY
                || !tab_entries.insert(popup.entry.as_str())
            {
                return Err(Error::InvalidSnapshot {
                    field: "popup entry",
                });
            }
        }
        let surfaces = view
            .panes()
            .map(|p| {
                (
                    &p.id,
                    &p.session,
                    &p.endpoint,
                    &p.attention,
                    p.stopped_reason,
                    "p",
                )
            })
            .chain(tab.popups.iter().map(|p| {
                (
                    &p.id,
                    &p.session,
                    &p.endpoint,
                    &p.attention,
                    p.stopped_reason,
                    "u",
                )
            }));
        let mut rollup = None;
        for (id, session, endpoint, attention, stopped, kind) in surfaces {
            typed_id("surface id", id, kind)?;
            validate_surface_payload(session, endpoint, attention.as_ref(), stopped)?;
            if let Some(attention) = attention {
                rollup = Some(rollup.map_or(attention.state, |state: AttentionState| {
                    state.min(attention.state)
                }));
            }
            if !identities.insert(id.as_str())
                || !sessions.insert(session.as_str())
                || (!endpoint.is_empty() && !endpoints.insert(endpoint.as_slice()))
            {
                return Err(Error::InvalidSnapshot {
                    field: "surface identity",
                });
            }
            if sessions.len() > MAX_SESSIONS {
                return Err(Error::InvalidSnapshot { field: "sessions" });
            }
        }
        if tab.attention_rollup != rollup {
            return Err(Error::InvalidSnapshot {
                field: "attention rollup",
            });
        }
    }
    for pane in tabs.flat_map(TabRef::panes) {
        if pane.live && pane.stopped_reason.is_some() {
            return Err(Error::InvalidSnapshot {
                field: "stopped pane",
            });
        }
        validate_pane_label(pane)?;
    }
    Ok(())
}

fn validate_saved_popup(popup: &Popup) -> Result<()> {
    if let Some(label) = &popup.saved_label {
        nonempty("saved popup label", label, MAX_LABEL_BYTES)?;
    }
    if let Some(dir) = &popup.launch_directory {
        validate_absolute_path("popup directory", dir)?;
        if popup.endpoint.len() > MAX_RECOVERED_SOCKET_BYTES {
            return Err(Error::FieldTooLong {
                field: "recovered socket",
                length: popup.endpoint.len(),
            });
        }
    }
    if popup.catalog_missing && (popup.saved_label.is_none() || popup.launch_directory.is_none()) {
        return Err(Error::InvalidSnapshot {
            field: "missing catalog entry",
        });
    }
    Ok(())
}

fn validate_surface_payload(
    session: &str,
    endpoint: &[u8],
    attention: Option<&Attention>,
    stopped: Option<StoppedReason>,
) -> Result<()> {
    identity("session id", session)?;
    if stopped.is_some() {
        if !endpoint.is_empty() || attention.is_some() {
            return Err(Error::InvalidSnapshot {
                field: "stopped endpoint",
            });
        }
    } else {
        validate_endpoint(endpoint)?;
    }
    if let Some(attention) = attention {
        validate_attention(attention)?;
    }
    Ok(())
}

/// Checks the column rules; workspace validation of the flattened panes covers the rest.
fn validate_columns(tab: &Tab) -> Result<()> {
    let invalid = |field| Err(Error::InvalidSnapshot { field });
    if tab.columns.len() > MAX_COLUMNS {
        return invalid("columns");
    }
    for column in &tab.columns {
        if column.panes.is_empty() {
            return invalid("empty column");
        }
        if !column.panes.iter().any(|pane| pane.id == column.expanded) {
            return invalid("expanded pane");
        }
    }
    if tab.selected_pane.as_ref().is_some_and(|selected| {
        !tab.columns
            .iter()
            .any(|column| column.expanded == *selected)
    }) {
        return invalid("selected pane");
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct QuotaRef<'a> {
    state: CodexQuotaState,
    observed_at: u64,
    windows: &'a [QuotaWindow],
}

impl<'a> From<&'a CodexQuota> for QuotaRef<'a> {
    fn from(quota: &'a CodexQuota) -> Self {
        Self {
            state: quota.state,
            observed_at: quota.observed_at,
            windows: &quota.windows,
        }
    }
}

impl<'a> From<&'a ClaudeQuota> for QuotaRef<'a> {
    fn from(quota: &'a ClaudeQuota) -> Self {
        Self::scoped(
            match quota.state {
                ClaudeQuotaState::Fresh => CodexQuotaState::Fresh,
                ClaudeQuotaState::Stale => CodexQuotaState::Stale,
            },
            quota.observed_at,
            &quota.windows,
        )
    }
}

impl<'a> From<&'a GoogleQuota> for QuotaRef<'a> {
    fn from(quota: &'a GoogleQuota) -> Self {
        Self::scoped(
            match quota.state {
                GoogleQuotaState::Fresh => CodexQuotaState::Fresh,
                GoogleQuotaState::Stale => CodexQuotaState::Stale,
            },
            quota.observed_at,
            &quota.windows,
        )
    }
}

impl<'a> QuotaRef<'a> {
    fn scoped(state: CodexQuotaState, observed_at: u64, windows: &'a [QuotaWindow]) -> Self {
        Self {
            state,
            observed_at,
            windows,
        }
    }
}

fn valid_scoped_windows(windows: &[QuotaWindow], require_scope: bool) -> bool {
    windows.iter().enumerate().all(|(index, window)| {
        (!require_scope || window.scope.is_some())
            && matches!(window.duration_minutes, 300 | 10080)
            && !windows[..index].iter().any(|previous| {
                previous.duration_minutes == window.duration_minutes
                    && previous.scope == window.scope
            })
    })
}

fn validate_google(quota: Option<QuotaRef<'_>>) -> Result<()> {
    validate_quota(quota)?;
    let Some(quota) = quota else { return Ok(()) };
    if !matches!(quota.state, CodexQuotaState::Fresh | CodexQuotaState::Stale)
        || quota.windows.len() > MAX_GOOGLE_QUOTA_WINDOWS
        || !valid_scoped_windows(quota.windows, true)
    {
        return Err(Error::InvalidSnapshot {
            field: "Google quota",
        });
    }
    Ok(())
}

fn validate_quota(quota: Option<QuotaRef<'_>>) -> Result<()> {
    let Some(quota) = quota else {
        return Ok(());
    };
    if quota.observed_at == 0 || quota.windows.len() > MAX_QUOTA_WINDOWS {
        return Err(Error::InvalidSnapshot {
            field: "Codex quota",
        });
    }
    let carries_windows = matches!(quota.state, CodexQuotaState::Fresh | CodexQuotaState::Stale);
    if carries_windows == quota.windows.is_empty() {
        return Err(Error::InvalidSnapshot {
            field: "Codex quota state",
        });
    }
    // A window need not carry a reset time: not every provider reports one.
    for window in quota.windows {
        if window.duration_minutes == 0
            || window.remaining_percent > 100
            || window
                .resets_at
                .is_some_and(|reset| reset <= quota.observed_at)
            || window.scope.as_deref().is_some_and(|scope| {
                scope.is_empty()
                    || scope.len() > MAX_QUOTA_SCOPE_BYTES
                    || scope.chars().any(char::is_control)
            })
        {
            return Err(Error::InvalidSnapshot {
                field: "Codex quota window",
            });
        }
    }
    Ok(())
}

fn validate_codex(quota: Option<QuotaRef<'_>>) -> Result<()> {
    validate_quota(quota)?;
    if quota.is_some_and(|quota| {
        quota.windows.len() > MAX_CODEX_QUOTA_WINDOWS
            || quota.windows.iter().any(|w| w.scope.is_some())
    }) {
        return Err(Error::InvalidSnapshot {
            field: "Codex quota",
        });
    }
    Ok(())
}

fn validate_claude(quota: Option<QuotaRef<'_>>) -> Result<()> {
    validate_quota(quota)?;
    let Some(quota) = quota else { return Ok(()) };
    let scoped = quota.windows.iter().filter(|w| w.scope.is_some()).count();
    if !matches!(quota.state, CodexQuotaState::Fresh | CodexQuotaState::Stale)
        || quota.windows.len() - scoped > 2
        || scoped > MAX_SCOPED_QUOTA_WINDOWS
        || !valid_scoped_windows(quota.windows, false)
    {
        return Err(Error::InvalidSnapshot {
            field: "Claude quota",
        });
    }
    Ok(())
}

fn encode_quota(encoder: &mut Encoder, quota: Option<QuotaRef<'_>>) {
    encoder.optional(quota, |encoder, quota| {
        encoder.byte(quota.state.wire_tag());
        encoder.u64(quota.observed_at);
        encoder.items(quota.windows, |encoder, window| {
            encoder.u32(window.duration_minutes);
            encoder.byte(window.remaining_percent);
            encoder.optional(window.resets_at, Encoder::u64);
            encoder.optional_string(window.scope.as_deref());
        });
    });
}

fn validate_failure(failure: Option<QuotaFailure>) -> Result<()> {
    if failure.is_some_and(|failure| failure.at == 0) {
        return Err(Error::InvalidSnapshot {
            field: "quota failure",
        });
    }
    Ok(())
}

fn encode_failure_record(encoder: &mut Encoder, failure: Option<QuotaFailure>) {
    encoder.optional(failure, |encoder, failure| {
        encoder.u64(failure.at);
        encoder.byte(failure.reason.wire_tag());
    });
}

fn decode_failure_record(decoder: &mut Decoder<'_>) -> Result<Option<QuotaFailure>> {
    decoder.optional("quota failure presence", |decoder| {
        Ok(QuotaFailure {
            at: decoder.u64()?,
            reason: QuotaFailureReason::from_wire_tag(decoder.byte()?, "quota failure reason")?,
        })
    })
}

fn decode_quota(decoder: &mut Decoder<'_>) -> Result<Option<CodexQuota>> {
    decoder.optional("Codex quota presence", |decoder| {
        let state = CodexQuotaState::from_wire_tag(decoder.byte()?, "Codex quota state")?;
        let observed_at = decoder.u64()?;
        let count = decoder.count("quota windows", MAX_QUOTA_WINDOWS)?;
        let mut windows = Vec::with_capacity(count);
        for _ in 0..count {
            windows.push(CodexQuotaWindow {
                duration_minutes: decoder.u32()?,
                remaining_percent: decoder.byte()?,
                resets_at: decoder.optional("Codex quota reset", Decoder::u64)?,
                scope: decoder.optional_string("quota scope", MAX_QUOTA_SCOPE_BYTES)?,
            });
        }
        Ok(CodexQuota {
            state,
            observed_at,
            windows,
        })
    })
}

fn validate_attention(attention: &Attention) -> Result<()> {
    let invalid = || Err(Error::InvalidSnapshot { field: "attention" });
    let Some(record) = &attention.record else {
        return if attention.state == AttentionState::Unavailable {
            Ok(())
        } else {
            invalid()
        };
    };
    if attention.state == AttentionState::Unavailable
        || (record.kind.is_some() && attention.state != AttentionState::NeedsInput)
        || record.progress.is_some_and(|progress| progress > 100)
        || record.others > MAX_OTHER_RECORDS
    {
        return invalid();
    }
    for (field, value, maximum) in [
        ("attention app", &record.app, MAX_APP_BYTES),
        ("attention name", &record.name, MAX_NAME_BYTES),
        ("attention title", &record.title, MAX_TITLE_BYTES),
        (
            "attention message",
            &record.message,
            MAX_STATUS_MESSAGE_BYTES,
        ),
    ] {
        if value.len() > maximum {
            return Err(Error::FieldTooLong {
                field,
                length: value.len(),
            });
        }
        if value.chars().any(char::is_control) {
            return Err(Error::InvalidValue { field });
        }
    }
    Ok(())
}

fn encode_state(encoder: &mut Encoder, state: Option<AttentionState>) {
    encoder.byte(state.map_or(0, AttentionState::wire_tag));
}

fn decode_state(decoder: &mut Decoder<'_>, field: &'static str) -> Result<Option<AttentionState>> {
    let value = decoder.byte()?;
    (value != 0)
        .then(|| AttentionState::from_wire_tag(value, field))
        .transpose()
}

/// The state, then, for every state but unavailable, the record.
fn encode_attention(encoder: &mut Encoder, attention: Option<&Attention>) {
    encode_state(encoder, attention.map(|attention| attention.state));
    let Some(record) = attention.and_then(|attention| attention.record.as_ref()) else {
        return;
    };
    encoder.byte(record.kind.map_or(0, AttentionKind::wire_tag));
    encoder.byte(record.progress.unwrap_or(NO_PROGRESS));
    encoder.string(&record.app);
    encoder.string(&record.name);
    encoder.string(&record.title);
    encoder.string(&record.message);
    encoder.u64(record.changed_at);
    encoder.boolean(record.stale);
    encoder.number(record.others);
}

fn decode_attention(decoder: &mut Decoder<'_>) -> Result<Option<Attention>> {
    let Some(state) = decode_state(decoder, "attention state")? else {
        return Ok(None);
    };
    if state == AttentionState::Unavailable {
        return Ok(Some(Attention {
            state,
            record: None,
        }));
    }
    let value = decoder.byte()?;
    let kind = (value != 0)
        .then(|| AttentionKind::from_wire_tag(value, "attention kind"))
        .transpose()?;
    let progress = Some(decoder.byte()?).filter(|progress| *progress != NO_PROGRESS);
    let record = AttentionRecord {
        kind,
        progress,
        app: decoder.string("attention app", MAX_APP_BYTES)?,
        name: decoder.string("attention name", MAX_NAME_BYTES)?,
        title: decoder.string("attention title", MAX_TITLE_BYTES)?,
        message: decoder.string("attention message", MAX_STATUS_MESSAGE_BYTES)?,
        changed_at: decoder.u64()?,
        stale: decoder.boolean("attention stale")?,
        others: decoder.number()?,
    };
    Ok(Some(Attention {
        state,
        record: Some(record),
    }))
}

fn validate_window_name(name: Option<&str>) -> Result<()> {
    if name.is_some_and(|name| {
        name.chars().count() > MAX_WINDOW_NAME_CHARS || !name.chars().all(pane_label_character)
    }) {
        return Err(Error::InvalidValue {
            field: "window name",
        });
    }
    Ok(())
}

/// None names the default namespace.
fn validate_window_id(window: Option<&str>) -> Result<()> {
    if window.is_some_and(|id| ids::independent_window(id).is_none()) {
        return Err(Error::InvalidValue { field: "window id" });
    }
    Ok(())
}

fn validate_window(entry: &WindowEntry) -> Result<()> {
    validate_window_id(entry.window.as_deref())?;
    generation_identity("generation", &entry.generation)?;
    for (field, build) in [
        ("created build", &entry.created_build),
        ("active build", &entry.active_build),
    ] {
        if let Some(build) = build {
            generation_identity(field, build)?;
        }
    }
    validate_window_name(entry.name.as_deref())?;
    if entry
        .live_terminals
        .is_some_and(|count| usize::from(count) > MAX_SESSIONS)
    {
        return Err(Error::InvalidValue {
            field: "live terminals",
        });
    }
    let known = entry.name.is_some()
        && entry.started_at.is_some()
        && entry.live_terminals.is_some()
        && entry.created_build.is_some()
        && entry.active_build.is_some();
    let unknown = entry.name.is_none()
        && entry.started_at.is_none()
        && entry.live_terminals.is_none()
        && entry.created_build.is_none()
        && entry.active_build.is_none();
    if !(if entry.state == WindowState::Live {
        known
    } else {
        unknown
    }) {
        return Err(Error::InvalidValue {
            field: "window state",
        });
    }
    Ok(())
}

fn validate_running(running: Option<&RunningWindows>) -> Result<()> {
    let Some(running) = running else {
        return Ok(());
    };
    validate_window(&running.this)?;
    if running.this.state != WindowState::Live {
        return Err(Error::InvalidValue {
            field: "this window",
        });
    }
    if let Some(others) = &running.others {
        if others.len() > MAX_RUNNING_WINDOWS {
            return Err(Error::InvalidValue {
                field: "running windows",
            });
        }
        for entry in others {
            validate_window(entry)?;
        }
    }
    Ok(())
}

fn encode_window(encoder: &mut Encoder, entry: &WindowEntry) {
    encoder.optional_string(entry.window.as_deref());
    encoder.string(&entry.generation);
    encoder.optional_string(entry.name.as_deref());
    encoder.optional(entry.started_at, Encoder::u64);
    encoder.optional(entry.live_terminals, Encoder::number);
    encoder.byte(entry.state.wire_tag());
    encoder.boolean(entry.created_build.is_some());
    if let (Some(created), Some(active)) = (&entry.created_build, &entry.active_build) {
        encoder.string(created);
        encoder.string(active);
    }
}

fn decode_window(decoder: &mut Decoder<'_>) -> Result<WindowEntry> {
    let window = decoder.optional_string("window id", 10)?;
    let generation = decoder.string("generation", MAX_ID_BYTES)?;
    let name = decoder.optional_string("window name", MAX_WINDOW_NAME_BYTES)?;
    let started_at = decoder.optional("started at", Decoder::u64)?;
    let live_terminals = decoder.optional("live terminals", Decoder::number)?;
    let state = WindowState::from_wire_tag(decoder.byte()?, "window state")?;
    let builds = decoder.boolean("window builds")?;
    let created_build = builds
        .then(|| decoder.string("created build", 35))
        .transpose()?;
    let active_build = builds
        .then(|| decoder.string("active build", 35))
        .transpose()?;
    Ok(WindowEntry {
        window,
        generation,
        name,
        started_at,
        live_terminals,
        state,
        created_build,
        active_build,
    })
}

fn encode_running(encoder: &mut Encoder, running: Option<&RunningWindows>) {
    encoder.optional(running, |encoder, running| {
        encode_window(encoder, &running.this);
        encoder.optional(running.others.as_deref(), |encoder, others| {
            encoder.items(others, encode_window);
        });
        encoder.number(running.omitted);
    });
}

fn decode_running(decoder: &mut Decoder<'_>) -> Result<Option<RunningWindows>> {
    decoder.optional("running windows", |decoder| {
        Ok(RunningWindows {
            this: decode_window(decoder)?,
            others: decoder.optional("other windows", |decoder| {
                decoder.items("running windows", MAX_RUNNING_WINDOWS, decode_window)
            })?,
            omitted: decoder.number()?,
        })
    })
}

fn validate_busy(busy: Option<&BusyTerminals>) -> Result<()> {
    let Some(busy) = busy else {
        return Ok(());
    };
    let invalid = Error::InvalidValue {
        field: "busy terminals",
    };
    if busy.terminals.len() > MAX_BUSY_TERMINALS
        || (busy.omitted > 0 && busy.terminals.len() < MAX_BUSY_TERMINALS)
        || busy.terminals.len() + usize::from(busy.omitted) > MAX_SESSIONS
    {
        return Err(invalid);
    }
    for (index, busy_terminal) in busy.terminals.iter().enumerate() {
        validate_busy_terminal(&busy_terminal.target, &busy_terminal.name)?;
        if busy.terminals[..index]
            .iter()
            .any(|earlier| earlier.target.terminal == busy_terminal.target.terminal)
        {
            return Err(invalid);
        }
    }
    Ok(())
}

fn validate_busy_terminal(target: &TerminalTarget, name: &str) -> Result<()> {
    validate_target(target)?;
    nonempty("busy name", name, MAX_PANE_LABEL_BYTES)?;
    // Pane labels and popup entry labels both hold no control character.
    if name.chars().any(char::is_control) {
        return Err(Error::InvalidValue { field: "busy name" });
    }
    Ok(())
}

fn encode_busy(encoder: &mut Encoder, busy: Option<&BusyTerminals>) {
    encoder.optional(busy, |encoder, busy| {
        encoder.items(&busy.terminals, encode_busy_terminal);
        encoder.number(busy.omitted);
    });
}

fn decode_busy(decoder: &mut Decoder<'_>) -> Result<Option<BusyTerminals>> {
    decoder.optional("busy terminals", |decoder| {
        Ok(BusyTerminals {
            terminals: decoder.items("busy terminals", MAX_BUSY_TERMINALS, decode_busy_terminal)?,
            omitted: decoder.number()?,
        })
    })
}

fn encode_busy_terminal(encoder: &mut Encoder, busy: &BusyTerminal) {
    encode_target(encoder, &busy.target);
    encoder.string(&busy.name);
}

fn decode_busy_terminal(decoder: &mut Decoder<'_>) -> Result<BusyTerminal> {
    Ok(BusyTerminal {
        target: decode_target(decoder)?,
        name: decoder.string("busy name", MAX_PANE_LABEL_BYTES)?,
    })
}

pub fn encode_lifecycle_response(response: &LifecycleResponse) -> Result<Vec<u8>> {
    let mut payload = Encoder::default();
    let kind = match response {
        LifecycleResponse::Runtime(runtime) => {
            validate_runtime(runtime)?;
            payload.string(&runtime.generation);
            payload.string(&runtime.eon_version);
            payload.number(runtime.workspace_protocol);
            payload.string(&runtime.component_report);
            payload.strings(&runtime.sessions);
            encode_availability(&mut payload, &runtime.attach);
            encode_availability(&mut payload, &runtime.stop);
            payload.optional_string(runtime.name.as_deref());
            payload.u64(runtime.started_at);
            encode_busy(&mut payload, runtime.busy.as_ref());
            payload.optional_string(runtime.venus.as_deref());
            payload.string(&runtime.created_build);
            payload.string(&runtime.active_build);
            encode_inventory(&mut payload, &runtime.terminal_inventory);
            RUNTIME
        }
        LifecycleResponse::Failure(failure) => {
            encode_failure(&mut payload, failure)?;
            FAILURE
        }
    };
    frame(kind, payload.bytes)
}

pub fn decode_lifecycle_response(bytes: &[u8]) -> Result<LifecycleResponse> {
    let (kind, payload) = unframe(bytes)?;
    let mut decoder = Decoder::new(payload);
    let response = match kind {
        RUNTIME => {
            let runtime = Runtime {
                generation: decoder.string("generation", 35)?,
                eon_version: decoder.string("Eon version", MAX_VERSION_BYTES)?,
                workspace_protocol: decoder.number()?,
                component_report: decoder.string("component report", MAX_COMPONENT_REPORT_BYTES)?,
                sessions: decoder.items("sessions", MAX_SESSIONS, |decoder| {
                    decoder.string("session id", MAX_ID_BYTES)
                })?,
                attach: decode_availability(&mut decoder, "attach reason")?,
                stop: decode_availability(&mut decoder, "stop reason")?,
                name: decoder.optional_string("window name", MAX_WINDOW_NAME_BYTES)?,
                started_at: decoder.u64()?,
                busy: decode_busy(&mut decoder)?,
                venus: decoder.optional_string("Venus path", MAX_DIRECTORY_BYTES)?,
                created_build: decoder.string("created build", 35)?,
                active_build: decoder.string("active build", 35)?,
                terminal_inventory: decode_inventory(&mut decoder)?,
            };
            validate_runtime(&runtime)?;
            LifecycleResponse::Runtime(runtime)
        }
        FAILURE => LifecycleResponse::Failure(decode_failure(&mut decoder)?),
        value => return Err(Error::InvalidKind { value }),
    };
    decoder.finish()?;
    Ok(response)
}

fn validate_runtime(runtime: &Runtime) -> Result<()> {
    if let Some(venus) = &runtime.venus {
        nonempty("Venus path", venus, MAX_DIRECTORY_BYTES)?;
    }
    validate_window_name(runtime.name.as_deref())?;
    validate_busy(runtime.busy.as_ref())?;
    generation_identity("generation", &runtime.generation)?;
    generation_identity("created build", &runtime.created_build)?;
    generation_identity("active build", &runtime.active_build)?;
    validate_sessions(&runtime.sessions)?;
    if runtime.terminal_inventory.len() != runtime.sessions.len() {
        return Err(Error::InvalidValue {
            field: "terminal inventory",
        });
    }
    let mut runs = HashSet::new();
    for (terminal, host) in runtime.sessions.iter().zip(&runtime.terminal_inventory) {
        identity("run", &host.run)?;
        if terminal != &host.terminal
            || !runs.insert(&host.run)
            || host.management_version == 0
            || host.record_generation == 0
            || host.orbs == Some(0)
            || host.orbf == Some(0)
        {
            return Err(Error::InvalidValue {
                field: "terminal inventory",
            });
        }
        if let Some(build) = &host.origin_build {
            generation_identity("origin build", build)?;
        }
    }
    nonempty("Eon version", &runtime.eon_version, MAX_VERSION_BYTES)?;
    if runtime.workspace_protocol == 0 {
        return Err(Error::InvalidValue {
            field: "workspace protocol",
        });
    }
    nonempty(
        "component report",
        &runtime.component_report,
        MAX_COMPONENT_REPORT_BYTES,
    )?;
    nonempty("attach reason", &runtime.attach.reason, MAX_DETAIL_BYTES)?;
    nonempty("stop reason", &runtime.stop.reason, MAX_DETAIL_BYTES)
}

/// A generation may report no sessions.
fn validate_sessions(sessions: &[String]) -> Result<()> {
    if sessions.len() > MAX_SESSIONS {
        return Err(Error::InvalidValue { field: "sessions" });
    }
    let mut identities = HashSet::new();
    for session in sessions {
        identity("session id", session)?;
        if !identities.insert(session) {
            return Err(Error::InvalidValue { field: "sessions" });
        }
    }
    Ok(())
}

fn encode_availability(encoder: &mut Encoder, availability: &Availability) {
    encoder.boolean(availability.available);
    encoder.string(&availability.reason);
}

fn decode_availability(decoder: &mut Decoder<'_>, field: &'static str) -> Result<Availability> {
    Ok(Availability {
        available: decoder.boolean("availability")?,
        reason: decoder.string(field, MAX_DETAIL_BYTES)?,
    })
}

fn recovery_terminal_id(id: &str) -> bool {
    id.len() <= MAX_RECOVERY_TERMINAL_BYTES
        && id.strip_prefix("terminal-").is_some_and(|number| {
            !number.starts_with('0')
                && number.bytes().all(|b| b.is_ascii_digit())
                && number.parse::<u64>().is_ok()
        })
}

fn validate_error(failure: &Failure) -> Result<()> {
    identity("failure code", &failure.code)?;
    nonempty("failure detail", &failure.detail, MAX_DETAIL_BYTES)?;
    if let Some(effect) = &failure.checkpoint {
        for ids in [&effect.started, &effect.stopped] {
            validate_sessions(ids)?;
            if ids.iter().any(|id| !recovery_terminal_id(id)) {
                return Err(Error::InvalidValue {
                    field: "checkpoint terminal",
                });
            }
        }
        validate_sessions(&effect.registrations)?;
        if effect.registrations.len() > MAX_WORKSPACES
            || effect.registrations.iter().any(|id| {
                id.len() != 48
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(Error::InvalidValue {
                field: "checkpoint registration",
            });
        }
    }
    Ok(())
}

fn write_failure(encoder: &mut Encoder, failure: &Failure) {
    encoder.string(&failure.code);
    encoder.string(&failure.detail);
    encoder.optional(failure.checkpoint.as_deref(), |encoder, effect| {
        encoder.byte(effect.durability.wire_tag());
        for list in [&effect.started, &effect.stopped, &effect.registrations] {
            encoder.items(list, |encoder, id| encoder.string(id));
        }
    });
}

fn encode_failure(encoder: &mut Encoder, failure: &Failure) -> Result<()> {
    validate_error(failure)?;
    write_failure(encoder, failure);
    Ok(())
}

fn decode_failure(decoder: &mut Decoder<'_>) -> Result<Failure> {
    let code = decoder.string("failure code", MAX_ID_BYTES)?;
    let detail = decoder.string("failure detail", MAX_DETAIL_BYTES)?;
    let checkpoint = decoder.optional("checkpoint effect", |d| {
        let durability = Durability::from_wire_tag(d.byte()?, "durability")?;
        let mut ids = || {
            d.items("effect targets", MAX_SESSIONS, |d| {
                d.string("effect target", MAX_ID_BYTES)
            })
        };
        Ok(Box::new(CheckpointEffect {
            durability,
            started: ids()?,
            stopped: ids()?,
            registrations: ids()?,
        }))
    })?;
    let failure = Failure {
        code,
        detail,
        checkpoint,
    };
    validate_error(&failure)?;
    Ok(failure)
}

/// A file to edit is an absolute path within the directory bounds.
fn validate_file(file: &[u8]) -> Result<()> {
    validate_absolute_path("file", file)
}

fn validate_reveal(tab: Option<&str>, path: &str) -> Result<()> {
    if let Some(tab) = tab {
        typed_id("tab id", tab, "t")?;
    }
    validate_absolute_path("path", path.as_bytes())
}

fn validate_absolute_path(field: &'static str, file: &[u8]) -> Result<()> {
    if file.first() != Some(&b'/') || file.contains(&0) {
        return Err(Error::InvalidValue { field });
    }
    if file.len() > MAX_DIRECTORY_BYTES {
        return Err(Error::FieldTooLong {
            field,
            length: file.len(),
        });
    }
    Ok(())
}

fn validate_command(argv: &[Vec<u8>]) -> Result<()> {
    if argv.len() > MAX_COMMAND_ARGUMENTS {
        return Err(Error::InvalidValue { field: "command" });
    }
    if argv.first().is_none_or(|program| program.is_empty()) {
        return Err(Error::InvalidValue { field: "command" });
    }
    for argument in argv {
        if argument.contains(&0) {
            return Err(Error::InvalidValue {
                field: "command argument",
            });
        }
        if argument.len() > MAX_COMMAND_ARGUMENT_BYTES {
            return Err(Error::FieldTooLong {
                field: "command argument",
                length: argument.len(),
            });
        }
    }
    Ok(())
}

fn validate_directory(directory: &[u8]) -> Result<()> {
    if directory.is_empty() || directory.contains(&0) {
        return Err(Error::InvalidValue { field: "directory" });
    }
    if directory.len() > MAX_DIRECTORY_BYTES {
        return Err(Error::FieldTooLong {
            field: "directory",
            length: directory.len(),
        });
    }
    Ok(())
}

fn validate_endpoint(endpoint: &[u8]) -> Result<()> {
    if endpoint.is_empty() {
        return Err(Error::InvalidSnapshot { field: "endpoint" });
    }
    if endpoint.len() > MAX_ENDPOINT_BYTES {
        return Err(Error::FieldTooLong {
            field: "endpoint",
            length: endpoint.len(),
        });
    }
    Ok(())
}

/// Whether a request may carry `caller` as its calling terminal.
pub fn valid_caller(caller: &str) -> bool {
    identity("caller", caller).is_ok()
}

fn generation_identity(field: &'static str, value: &str) -> Result<()> {
    if valid_generation(value) {
        Ok(())
    } else {
        Err(Error::InvalidValue { field })
    }
}

fn validate_snapshot_identity(snapshot: &Snapshot) -> Result<()> {
    if let Some(recovery) = &snapshot.recovery {
        validate_recovery(recovery)?;
    }
    if let Some(error) = &snapshot.checkpoint_failure {
        validate_error(error)?;
    }
    generation_identity("generation", &snapshot.generation)?;
    generation_identity("created build", &snapshot.created_build)?;
    generation_identity("active build", &snapshot.active_build)?;
    if let Some(running) = &snapshot.running
        && (running.this.generation != snapshot.generation
            || running.this.created_build.as_ref() != Some(&snapshot.created_build)
            || running.this.active_build.as_ref() != Some(&snapshot.active_build))
    {
        return Err(Error::InvalidValue {
            field: "snapshot builds",
        });
    }
    Ok(())
}

fn encode_inventory(encoder: &mut Encoder, hosts: &[TerminalInventory]) {
    encoder.items(hosts, |encoder, host| {
        encoder.string(&host.terminal);
        encoder.string(&host.run);
        encoder.optional_string(host.origin_build.as_deref());
        encoder.number(host.management_version);
        encoder.number(host.record_generation);
        encoder.optional(host.orbs, Encoder::number);
        encoder.optional(host.orbf, Encoder::number);
    });
}

fn decode_inventory(decoder: &mut Decoder<'_>) -> Result<Vec<TerminalInventory>> {
    decoder.items("terminal inventory", MAX_SESSIONS, |decoder| {
        Ok(TerminalInventory {
            terminal: decoder.string("terminal", MAX_ID_BYTES)?,
            run: decoder.string("run", MAX_ID_BYTES)?,
            origin_build: decoder.optional_string("origin build", 35)?,
            management_version: decoder.number()?,
            record_generation: decoder.number()?,
            orbs: decoder.optional("ORBS", Decoder::number)?,
            orbf: decoder.optional("ORBF", Decoder::number)?,
        })
    })
}

/// A pane creation names an optional tab identity and an empty or valid argv.
fn validate_pane_creation(tab: Option<&str>, argv: &[Vec<u8>]) -> Result<()> {
    if let Some(tab) = tab {
        typed_id("tab id", tab, "t")?;
    }
    if !argv.is_empty() {
        validate_command(argv)?;
    }
    Ok(())
}

fn typed_id(field: &'static str, value: &str, kinds: &str) -> Result<()> {
    nonempty(field, value, MAX_ID_BYTES)?;
    ids::local_id(value, kinds)
        .then_some(())
        .ok_or(Error::InvalidValue { field })
}

fn persistent_identity(value: &str) -> Result<()> {
    let field = "persistent id";
    nonempty(field, value, MAX_ID_BYTES)?;
    ids::persistent_session(value)
        .map(|_| ())
        .ok_or(Error::InvalidValue { field })
}

fn identity(field: &'static str, value: &str) -> Result<()> {
    nonempty(field, value, MAX_ID_BYTES)?;
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(Error::InvalidValue { field });
    }
    Ok(())
}

fn nonempty(field: &'static str, value: &str, maximum: usize) -> Result<()> {
    if value.len() > maximum {
        return Err(Error::FieldTooLong {
            field,
            length: value.len(),
        });
    }
    if value.is_empty() {
        return Err(Error::InvalidValue { field });
    }
    Ok(())
}

/// Returns the bounded length declared by a complete EONW header, at most
/// 2 MiB whatever its kind.
pub fn declared_message_len(header: &[u8]) -> Result<usize> {
    declared_len(header, MAX_MESSAGE_BYTES)
}

fn validate_send_target(target: &SendTarget) -> Result<()> {
    match target {
        SendTarget::Id(id) => typed_id("terminal target", id, "pu"),
        SendTarget::Focused {
            expected_terminal: Some(id),
        } => identity("expected terminal", id),
        SendTarget::Focused {
            expected_terminal: None,
        } => Ok(()),
    }
}

fn validate_focus(focus: Option<&Focus>) -> Result<()> {
    if let Some(focus) = focus
        && let Some(target) = &focus.target
    {
        if focus.window_focused != Some(true) {
            return Err(Error::InvalidValue {
                field: "focus target",
            });
        }
        validate_target(target)?;
    }
    Ok(())
}

/// Length of a native focus frame, bounded before reading its payload.
pub fn declared_focus_report_len(header: &[u8]) -> Result<usize> {
    let size = declared_len(header, MAX_FOCUS_REPORT_BYTES)?;
    if &header[..4] != MAGIC {
        return Err(Error::InvalidMagic);
    }
    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != VERSION {
        return Err(Error::UnsupportedVersion { version });
    }
    if header[6] != FOCUS_REPORT {
        return Err(Error::InvalidTag {
            field: "focus report",
            value: header[6],
        });
    }
    if header[7] != 0 {
        return Err(Error::InvalidFlags { value: header[7] });
    }
    Ok(size)
}

fn validate_focus_report(report: &FocusReport) -> Result<()> {
    if let Some(terminal) = &report.terminal {
        identity("focused terminal", terminal)?;
        if !report.window_focused {
            return Err(Error::InvalidValue {
                field: "focused terminal",
            });
        }
    }
    Ok(())
}

/// Encode Venus's native focus without a second private schema.
pub fn encode_focus_report(report: &FocusReport) -> Result<Vec<u8>> {
    validate_focus_report(report)?;
    let mut payload = Encoder::default();
    payload.boolean(report.window_focused);
    payload.optional_string(report.terminal.as_deref());
    frame(FOCUS_REPORT, payload.bytes)
}

/// Decode one complete native focus report.
pub fn decode_focus_report(bytes: &[u8]) -> Result<FocusReport> {
    declared_focus_report_len(bytes)?;
    let (_, payload) = unframe(bytes)?;
    let mut decoder = Decoder::new(payload);
    let report = FocusReport {
        window_focused: decoder.boolean("native focus")?,
        terminal: decoder.optional_id("focused terminal")?,
    };
    decoder.finish()?;
    validate_focus_report(&report)?;
    Ok(report)
}

/// Returns the bounded length declared by a complete EONW response header.
/// Unlike [`declared_message_len`], it admits a `History` response up to its
/// own bound; only the CLI's reply reader uses it.
pub fn declared_response_len(header: &[u8]) -> Result<usize> {
    declared_len(
        header,
        message_bound(*header.get(6).ok_or(Error::Truncated)?),
    )
}

fn declared_len(header: &[u8], maximum: usize) -> Result<usize> {
    if header.len() < HEADER_BYTES {
        return Err(Error::Truncated);
    }
    let payload_len = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
    let size = HEADER_BYTES
        .checked_add(payload_len)
        .ok_or(Error::MessageTooLarge {
            size: usize::MAX,
            maximum,
        })?;
    if size > maximum {
        return Err(Error::MessageTooLarge { size, maximum });
    }
    Ok(size)
}

/// The longest message of `kind`: 2 MiB for all but a `History` response.
fn message_bound(kind: u8) -> usize {
    if kind == FOCUS_REPORT {
        MAX_FOCUS_REPORT_BYTES
    } else if kind == HISTORY {
        MAX_HISTORY_MESSAGE_BYTES
    } else {
        MAX_MESSAGE_BYTES
    }
}

fn frame(kind: u8, payload: Vec<u8>) -> Result<Vec<u8>> {
    let size = HEADER_BYTES + payload.len();
    let maximum = message_bound(kind);
    if size > maximum {
        return Err(Error::MessageTooLarge { size, maximum });
    }
    let mut message = Vec::with_capacity(size);
    message.extend_from_slice(MAGIC);
    message.extend_from_slice(&VERSION.to_le_bytes());
    message.push(kind);
    message.push(0);
    message.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    message.extend_from_slice(&payload);
    Ok(message)
}

fn unframe(bytes: &[u8]) -> Result<(u8, &[u8])> {
    if bytes.len() < HEADER_BYTES {
        return Err(Error::Truncated);
    }
    let maximum = message_bound(bytes[6]);
    if bytes.len() > maximum {
        return Err(Error::MessageTooLarge {
            size: bytes.len(),
            maximum,
        });
    }
    if &bytes[..4] != MAGIC {
        return Err(Error::InvalidMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != VERSION {
        return Err(Error::UnsupportedVersion { version });
    }
    if bytes[7] != 0 {
        return Err(Error::InvalidFlags { value: bytes[7] });
    }
    let declared = declared_len(bytes, maximum)?;
    if bytes.len() < declared {
        return Err(Error::Truncated);
    }
    if bytes.len() > declared {
        return Err(Error::TrailingBytes {
            count: bytes.len() - declared,
        });
    }
    Ok((bytes[6], &bytes[HEADER_BYTES..]))
}

#[derive(Default)]
struct Encoder {
    bytes: Vec<u8>,
}

impl Encoder {
    fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn boolean(&mut self, value: bool) {
        self.byte(u8::from(value));
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn optional<T>(&mut self, value: Option<T>, write: impl FnOnce(&mut Self, T)) {
        self.boolean(value.is_some());
        if let Some(value) = value {
            write(self, value);
        }
    }

    fn optional_string(&mut self, value: Option<&str>) {
        self.optional(value, Self::string);
    }

    fn items<T>(&mut self, items: &[T], mut write: impl FnMut(&mut Self, &T)) {
        self.count(items.len());
        for item in items {
            write(self, item);
        }
    }

    fn strings(&mut self, items: &[String]) {
        self.items(items, |encoder, item| encoder.string(item));
    }

    fn count(&mut self, value: usize) {
        let value = u16::try_from(value).expect("validated EONW count");
        self.number(value);
    }

    fn number(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn string(&mut self, value: &str) {
        self.raw(value.as_bytes());
    }

    fn raw(&mut self, value: &[u8]) {
        let length = u16::try_from(value.len()).expect("validated EONW field length");
        self.bytes.extend_from_slice(&length.to_le_bytes());
        self.bytes.extend_from_slice(value);
    }

    /// A field whose bound exceeds a `u16` length: a `u32` length prefix.
    fn long_raw(&mut self, value: &[u8]) {
        let length = u32::try_from(value.len()).expect("validated EONW field length");
        self.bytes.extend_from_slice(&length.to_le_bytes());
        self.bytes.extend_from_slice(value);
    }
}

struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn boolean(&mut self, field: &'static str) -> Result<bool> {
        match self.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::InvalidValue { field }),
        }
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from(self.number()?) | (u32::from(self.number()?) << 16))
    }

    fn u64(&mut self) -> Result<u64> {
        let mut value = 0;
        for shift in [0, 16, 32, 48] {
            value |= u64::from(self.number()?) << shift;
        }
        Ok(value)
    }

    fn optional<T>(
        &mut self,
        field: &'static str,
        read: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<Option<T>> {
        self.boolean(field)?.then(|| read(self)).transpose()
    }

    fn optional_id(&mut self, field: &'static str) -> Result<Option<String>> {
        self.optional_string(field, MAX_ID_BYTES)
    }

    fn optional_string(&mut self, field: &'static str, maximum: usize) -> Result<Option<String>> {
        self.optional(field, |decoder| decoder.string(field, maximum))
    }

    fn items<T>(
        &mut self,
        field: &'static str,
        maximum: usize,
        mut read: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        let count = self.count(field, maximum)?;
        (0..count).map(|_| read(self)).collect()
    }

    fn count(&mut self, field: &'static str, maximum: usize) -> Result<usize> {
        let value = self.number()? as usize;
        if value > maximum {
            return Err(Error::InvalidSnapshot { field });
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn string(&mut self, field: &'static str, maximum: usize) -> Result<String> {
        str::from_utf8(self.raw(field, maximum)?)
            .map(str::to_owned)
            .map_err(|_| Error::InvalidUtf8 { field })
    }

    fn raw(&mut self, field: &'static str, maximum: usize) -> Result<&'a [u8]> {
        let bytes = self.take(2)?;
        let length = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
        if length > maximum {
            return Err(Error::FieldTooLong { field, length });
        }
        self.take(length)
    }

    fn long_string(&mut self, field: &'static str, maximum: usize) -> Result<String> {
        let bytes = self.take(4)?;
        let length = u32::from_le_bytes(bytes.try_into().unwrap()) as usize;
        if length > maximum {
            return Err(Error::FieldTooLong { field, length });
        }
        str::from_utf8(self.take(length)?)
            .map(str::to_owned)
            .map_err(|_| Error::InvalidUtf8 { field })
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self.offset.checked_add(length).ok_or(Error::Truncated)?;
        let value = self.bytes.get(self.offset..end).ok_or(Error::Truncated)?;
        self.offset = end;
        Ok(value)
    }

    fn finish(self) -> Result<()> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(Error::TrailingBytes {
                count: self.bytes.len() - self.offset,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod laws;

    // Keep these expected tags independent of the production mapping.
    macro_rules! assert_wire_tags {
        ($ty:ident: $first:literal; $($variant:ident),+ $(,)?) => {{
            let variants = [$($ty::$variant),+];
            let field = "wire tag";
            for value in 0..=u8::MAX {
                let expected = value.checked_sub($first)
                    .and_then(|index| variants.get(usize::from(index))).copied();
                assert_eq!(
                    $ty::from_wire_tag(value, field),
                    expected.ok_or(Error::InvalidTag { field, value }),
                );
                if let Some(variant) = expected {
                    assert_eq!(variant.wire_tag(), value);
                }
            }
        }};
    }
    pub(super) use assert_wire_tags;

    #[test]
    fn unit_enums_keep_their_wire_tags() {
        assert_wire_tags!(InvokeIntent: 0; Toggle, Focus, Show);
        assert_wire_tags!(InputLock: 0; Unlock, Lock, Toggle);
        assert_wire_tags!(CloseEnd: 0; Column, Session, Window);
        assert_wire_tags!(Screen: 0; Primary, Alternate);
        assert_wire_tags!(Sidebar: 0; Open, Closed, Off);
        assert_wire_tags!(CodexQuotaState: 0; Fresh, Stale, Blocked, Unknown);
        assert_wire_tags!(QuotaFailureReason: 0; Start, Deadline, OutputLimit, ExitStatus,
            Malformed, ProviderError, Estimated, ObservationTime, InvalidWindow);
        assert_wire_tags!(WindowState: 0; Live, Incompatible, Unreachable);
        assert_wire_tags!(AttentionKind: 1; Permission, Question, Auth);
        assert_wire_tags!(AttentionState: 1; NeedsInput, Error, Finished, Working, Idle, Unavailable, Background);
    }

    pub(super) fn round_trip<T: std::fmt::Debug + PartialEq>(
        value: &T,
        encode: impl FnOnce(&T) -> Result<Vec<u8>>,
        decode: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Vec<u8> {
        let bytes = encode(value).unwrap();
        let decoded = decode(&bytes).unwrap_or_else(|error| panic!("{value:?}: {error}"));
        assert_eq!(&decoded, value);
        bytes
    }

    fn fix_payload_length(bytes: &mut [u8]) {
        let length = (bytes.len() - HEADER_BYTES) as u32;
        bytes[8..12].copy_from_slice(&length.to_le_bytes());
    }

    fn assert_snapshot_rejected(snapshot: &Snapshot) {
        assert!(encode_response(&Response::Snapshot(snapshot.clone())).is_err());
        assert!(decode_response(&forge(snapshot)).is_err());
    }

    fn request_fixture(id: &str, action: Action) -> Request {
        Request {
            id: id.into(),
            caller: None,
            action,
        }
    }

    #[test]
    fn codec_keeps_first_error() {
        let invoke = Action::InvokePopup {
            tab: String::new(),
            entry: FILES_ENTRY.into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        };
        let close = Action::ClosePane {
            pane: String::new(),
        };
        for (action, field) in [(invoke, "tab id"), (close, "request id")] {
            let request = request_fixture("", action);
            assert_eq!(encode_request(&request), Err(Error::InvalidValue { field }));
        }
        let trailing = Error::TrailingBytes { count: 1 };
        let bad_id = Error::InvalidValue {
            field: "request id",
        };
        for (payload, error) in [
            (vec![0, 0, 0, CREATE_COLUMN, 0], trailing),
            (vec![0, 0, 0, 255], bad_id),
        ] {
            let bytes = frame(REQUEST, payload).unwrap();
            assert_eq!(decode_request(&bytes), Err(error));
        }
        let ended = frame(ENDED, vec![0, 0, 0]).unwrap();
        let field = "generation";
        assert_eq!(decode_response(&ended), Err(Error::InvalidValue { field }));
    }

    #[test]
    fn reveal_files_round_trips_and_rejects_invalid_wire_paths() {
        let request = |tab: Option<&str>, path: &str| {
            request_fixture(
                "reveal",
                Action::RevealFiles {
                    tab: tab.map(str::to_owned),
                    path: path.into(),
                },
            )
        };
        let original = request(Some("t2"), "/tmp/-hé ' \"\n");
        round_trip(&original, encode_request, decode_request);
        let plain = request(None, "/foo");
        let mut bytes = encode_request(&plain).unwrap();
        assert_eq!(decode_request(&bytes).unwrap(), plain);
        assert!(bytes.ends_with(&[48, 0, 4, 0, b'/', b'f', b'o', b'o']));
        let last = bytes.len() - 1;
        bytes[last] = 0xff;
        assert!(decode_request(&bytes).is_err());
        bytes[last] = 0;
        assert!(decode_request(&bytes).is_err());
        bytes[last] = b'o';
        bytes[4..6].copy_from_slice(&49u16.to_le_bytes());
        assert!(decode_request(&bytes).is_err());

        for bad in [
            request(None, ""),
            request(None, "relative"),
            request(None, "/nul\0"),
            request(None, &format!("/{}", "x".repeat(MAX_DIRECTORY_BYTES))),
            request(Some("tab with spaces"), "/"),
        ] {
            assert!(encode_request(&bad).is_err());
        }
    }

    fn close_scope() -> CloseScope {
        CloseScope {
            generation: "g1-00000000000000000000000000000001".into(),
            pane: "p2".into(),
            end: CloseEnd::Window,
            session: "s1".into(),
            terminals: vec![CloseTerminal {
                target: TerminalTarget {
                    workspace: "s1".into(),
                    tab: "t1".into(),
                    id: TargetId::Pane("p2".into()),
                    terminal: "terminal-2".into(),
                },
                run: "run-a".into(),
                name: "fish".into(),
                busy: false,
            }],
            untracked: vec![UntrackedRun {
                terminal: "terminal-9".into(),
                run: "run-b".into(),
            }],
        }
    }

    #[test]
    fn reload_presentation_roundtrips_and_rejects_invalid_bounds() {
        let request = |venus: String, eonw| {
            request_fixture(
                "reload-1",
                Action::Workspace(WorkspaceAction::ReloadPresentation {
                    venus,
                    eonw,
                    orbs: 14,
                    orbf: 3,
                }),
            )
        };
        let valid = request("/nix/store/build/bin/venus".into(), VERSION);
        let bytes = round_trip(&valid, encode_request, decode_request);
        for invalid in [
            request(String::new(), VERSION),
            request("x".repeat(MAX_DIRECTORY_BYTES + 1), VERSION),
            request("a\0b".into(), VERSION),
            request("/venus".into(), 0),
        ] {
            assert!(encode_request(&invalid).is_err());
        }
        let mut forged = bytes;
        let eonw_offset = forged.len() - 6;
        forged[eonw_offset..eonw_offset + 2].copy_from_slice(&0u16.to_le_bytes());
        assert!(decode_request(&forged).is_err());
    }

    #[test]
    fn column_close_wire_binds_unique_bounded_runs() {
        for (action, golden) in [
            (
                Action::SetSidebar { open: false },
                "454f4e57350001000700000002007231002d00",
            ),
            (
                Action::SetSidebar { open: true },
                "454f4e57350001000700000002007231002d01",
            ),
            (
                Action::CloseColumn {
                    pane: "p2".into(),
                    consent: None,
                },
                "454f4e57350001000b00000002007231002c0200703200",
            ),
        ] {
            let request = Request {
                id: "r1".into(),
                caller: None,
                action,
            };
            let bytes = encode_request(&request).unwrap();
            assert_eq!(
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                golden
            );
            assert_eq!(decode_request(&bytes).unwrap(), request);
        }
        let scope = close_scope();
        let runs = |count| {
            (0..count)
                .map(|n| UntrackedRun {
                    terminal: format!("terminal-{n}"),
                    run: format!("run-{n}"),
                })
                .collect::<Vec<_>>()
        };
        for (tracked, untracked) in [(256, 1), (1, 256)] {
            let boundary = Response::Confirm(CloseScope {
                terminals: (0..tracked)
                    .map(|n| CloseTerminal {
                        target: terminal_target(
                            TargetId::Pane(format!("p{}", n + 1)),
                            &format!("tracked-{n}"),
                        ),
                        run: format!("tracked-{n}"),
                        ..scope.terminals[0].clone()
                    })
                    .collect(),
                untracked: runs(untracked),
                ..scope.clone()
            });
            round_trip(&boundary, encode_response, decode_response);
        }
        let consent = CloseConsent {
            generation: scope.generation.clone(),
            runs: vec!["run-a".into(), "run-b".into()],
            end: scope.end,
        };
        let request = |consent| {
            request_fixture(
                "r1",
                Action::CloseColumn {
                    pane: "p2".into(),
                    consent: Some(consent),
                },
            )
        };
        let valid = request(consent.clone());
        let bytes = encode_request(&valid).unwrap();
        assert_eq!(
            hex(&bytes),
            "454f4e57350001004100000002007231002c0200703201230067312d30303030303030303030303030303030303030303030303030303030303030310200050072756e2d61050072756e2d6202"
        );
        assert_eq!(decode_request(&bytes).unwrap(), valid);
        let response = Response::Confirm(scope.clone());
        let bytes = encode_response(&response).unwrap();
        assert_eq!(
            hex(&bytes),
            "454f4e5735008f006c000000230067312d30303030303030303030303030303030303030303030303030303030303030310200703202020073310100020073310200743100020070320a007465726d696e616c2d32050072756e2d610400666973680001000a007465726d696e616c2d39050072756e2d62"
        );
        assert_eq!(decode_response(&bytes).unwrap(), response);
        // Keep the golden Confirm prefix through the session, then write two empty lists.
        let mut empty_scope = bytes[..58].to_vec();
        empty_scope.extend([0; 4]);
        fix_payload_length(&mut empty_scope);
        let empty = Response::Confirm(CloseScope {
            terminals: Vec::new(),
            untracked: Vec::new(),
            ..scope.clone()
        });
        assert_eq!(decode_response(&empty_scope).unwrap(), empty);
        assert_eq!(encode_response(&empty).unwrap(), empty_scope);
        // A second run replaced with the first is rejected at the wire boundary too.
        let duplicate = |mut bytes: Vec<u8>| {
            let offset = bytes.windows(5).position(|part| part == b"run-b").unwrap();
            bytes[offset..offset + 5].copy_from_slice(b"run-a");
            bytes
        };
        assert!(decode_response(&duplicate(bytes.clone())).is_err());
        let mut wrong_end = bytes.clone();
        wrong_end[20] = 0;
        assert!(
            decode_response(&wrong_end).is_err(),
            "untracked runs require window end"
        );
        let mut empty_run = bytes;
        let offset = empty_run
            .windows(7)
            .position(|part| part == b"\x05\x00run-a")
            .unwrap();
        empty_run.splice(offset..offset + 7, [0, 0]);
        fix_payload_length(&mut empty_run);
        assert!(decode_response(&empty_run).is_err());
        let mut oversized = encode_request(&valid).unwrap();
        oversized[27..29].copy_from_slice(&((MAX_SESSIONS + 2) as u16).to_le_bytes());
        assert!(decode_request(&oversized).is_err());
        assert!(decode_request(&duplicate(encode_request(&valid).unwrap())).is_err());
        for runs in [
            vec!["".into()],
            vec!["run-a".into(), "run-a".into()],
            vec!["x".repeat(MAX_ID_BYTES + 1)],
            (0..MAX_SESSIONS + 2).map(|n| format!("run-{n}")).collect(),
        ] {
            assert!(
                encode_request(&request(CloseConsent {
                    runs,
                    ..consent.clone()
                }))
                .is_err()
            );
        }
        let boundary = request(CloseConsent {
            runs: (0..MAX_SESSIONS + 1).map(|n| format!("run-{n}")).collect(),
            ..consent
        });
        round_trip(&boundary, encode_request, decode_request);
        for broken in [
            CloseScope {
                pane: String::new(),
                ..scope.clone()
            },
            CloseScope {
                generation: String::new(),
                ..scope.clone()
            },
            CloseScope {
                end: CloseEnd::Column,
                ..scope.clone()
            },
            CloseScope {
                end: CloseEnd::Session,
                ..scope.clone()
            },
            CloseScope {
                untracked: vec![UntrackedRun {
                    terminal: "terminal-9".into(),
                    run: "run-a".into(),
                }],
                ..scope.clone()
            },
            CloseScope {
                untracked: runs(257),
                ..scope.clone()
            },
            CloseScope {
                terminals: vec![scope.terminals[0].clone(); MAX_SESSIONS + 1],
                ..scope.clone()
            },
        ] {
            assert!(encode_response(&Response::Confirm(broken)).is_err());
        }
        for end in [CloseEnd::Column, CloseEnd::Session, CloseEnd::Window] {
            let response = Response::Confirm(CloseScope {
                end,
                untracked: Vec::new(),
                ..scope.clone()
            });
            round_trip(&response, encode_response, decode_response);
        }
        let mut payload = Encoder::default();
        payload.string("r1");
        payload.byte(0);
        payload.byte(SET_SIDEBAR);
        payload.byte(2);
        assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
    }

    #[test]
    fn c38_recovered_registration_state_is_optional_bounded_and_round_trips() {
        let mut state = snapshot();
        state.workspaces[0].persistent_id = None;
        state.workspaces[0].registration_error = Some(Failure {
            checkpoint: None,
            code: "registry-busy".into(),
            detail: "registration unavailable; recovered terminals remain usable".into(),
        });
        let response = Response::Snapshot(state.clone());
        round_trip(&response, encode_response, decode_response);
        assert!(decode_response(&forge(&state)).is_ok());
        state.workspaces[0]
            .registration_error
            .as_mut()
            .unwrap()
            .detail = "x".repeat(MAX_DETAIL_BYTES + 1);
        assert_snapshot_rejected(&state);
    }

    #[test]
    fn c38_workspace_targets_keep_their_wire_discriminant() {
        let persistent = "ps-0123456789abcdef0123456789abcdef0000000000000001";
        for action in [43, 33, 34, 35] {
            // The same spelling stays a selector or an exact ID as requested.
            for (target, value) in [(0, persistent), (1, persistent), (2, "s1")] {
                let mut payload = Encoder::default();
                payload.string("r1");
                payload.optional_string(None);
                payload.byte(action);
                if action == 34 {
                    payload.byte(1);
                }
                payload.byte(target);
                payload.string(value);
                if action == 34 {
                    payload.string("");
                }
                let bytes = frame(REQUEST, payload.bytes).unwrap();
                let request = decode_request(&bytes).expect("typed workspace target must decode");
                let workspace = match target {
                    0 => WorkspaceTarget::Name(value.into()),
                    1 => WorkspaceTarget::PersistentId(value.into()),
                    _ => WorkspaceTarget::LocalId(value.into()),
                };
                let expected = match action {
                    43 => WorkspaceAction::InspectWorkspace { workspace },
                    33 => WorkspaceAction::SwitchWorkspace { workspace },
                    34 => WorkspaceAction::RenameWorkspace {
                        workspace: Some(workspace),
                        name: String::new(),
                    },
                    _ => WorkspaceAction::CloseWorkspace { workspace },
                };
                assert_eq!(request.action, Action::Workspace(expected));
                assert_eq!(encode_request(&request).unwrap(), bytes);
            }
        }
    }

    #[test]
    fn c38_workspace_targets_validate_on_both_sides() {
        for target in [
            WorkspaceTarget::Name("bad\nselector".into()),
            WorkspaceTarget::PersistentId(String::new()),
            WorkspaceTarget::PersistentId("invalid id".into()),
            WorkspaceTarget::PersistentId("a".repeat(MAX_ID_BYTES + 1)),
        ] {
            let mut payload = Encoder::default();
            payload.string("r1");
            payload.optional_string(None);
            payload.byte(33);
            encode_workspace_target(&mut payload, &target);
            let request = request_fixture(
                "r1",
                Action::Workspace(WorkspaceAction::SwitchWorkspace { workspace: target }),
            );
            assert!(encode_request(&request).is_err());
            assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
        }
        // A peer cannot introduce another interpretation of the target string.
        let bytes = frame(REQUEST, vec![2, 0, b'r', b'1', 0, 33, 3]).unwrap();
        assert_eq!(
            decode_request(&bytes),
            Err(Error::InvalidTag {
                field: "workspace target",
                value: 3
            })
        );
        let bytes = frame(REQUEST, vec![2, 0, b'r', b'1', 0, 34, 2]).unwrap();
        assert_eq!(
            decode_request(&bytes),
            Err(Error::InvalidValue {
                field: "workspace target"
            })
        );
    }

    #[test]
    fn c38_snapshot_mapping_round_trips_and_rejects_invalid_identities() {
        let mut state = snapshot();
        state.workspaces.push(WorkspaceInfo {
            id: "s2".into(),
            persistent_id: Some("ps-fedcba9876543210fedcba98765432100000000000000001".into()),
            registration_error: None,
            recency: 1,
            ..state.workspaces[0].clone()
        });
        let response = Response::Snapshot(state.clone());
        round_trip(&response, encode_response, decode_response);

        for invalid in [
            String::new(),
            "invalid id".into(),
            "a".repeat(MAX_ID_BYTES + 1),
            state.workspaces[1].persistent_id.clone().unwrap(),
        ] {
            let mut bad = state.clone();
            bad.workspaces[0].persistent_id = Some(invalid);
            assert_snapshot_rejected(&bad);
        }
    }

    pub(super) fn maximal_attention() -> Option<Attention> {
        Some(Attention {
            state: AttentionState::NeedsInput,
            record: Some(AttentionRecord {
                kind: Some(AttentionKind::Permission),
                progress: Some(100),
                app: "a".repeat(MAX_APP_BYTES),
                name: "n".repeat(MAX_NAME_BYTES),
                title: "t".repeat(MAX_TITLE_BYTES),
                message: "m".repeat(MAX_STATUS_MESSAGE_BYTES),
                changed_at: u64::MAX,
                stale: true,
                others: MAX_OTHER_RECORDS,
            }),
        })
    }

    pub(super) fn maximal_pane(n: usize, attention: Option<Attention>) -> Pane {
        let id = largest_local("p", n);
        Pane {
            stopped_reason: None,
            label: format!("{id}  {}", "🦀".repeat(MAX_PANE_NAME_CHARS)),
            pinned_name: Some("🦀".repeat(MAX_PANE_NAME_CHARS)),
            tag: Some("🦀".repeat(MAX_PANE_NAME_CHARS)),
            id,
            session: padded_name("s", n, MAX_ID_BYTES),
            endpoint: padded_name("/", n, MAX_ENDPOINT_BYTES).into_bytes(),
            live: true,
            attention,
        }
    }

    pub(super) fn maximal_workspace_info(index: usize) -> WorkspaceInfo {
        WorkspaceInfo {
            // The largest valid workspace ID is shorter than MAX_ID_BYTES.
            id: format!(
                "s{}",
                if index == MAX_WORKSPACES {
                    u64::MAX
                } else {
                    index as u64
                }
            ),
            persistent_id: Some(format!("ps-{index:048x}")),
            registration_error: Some(Failure {
                checkpoint: None,
                code: "e".repeat(MAX_ID_BYTES),
                detail: "e".repeat(MAX_DETAIL_BYTES),
            }),
            name: Some("🦀".repeat(MAX_WORKSPACE_NAME_CHARS)),
            tab_count: MAX_TABS,
            attention: Some(AttentionState::NeedsInput),
            recency: (index - 1) as u8,
        }
    }

    pub(super) fn largest_local(prefix: &str, offset: usize) -> String {
        format!("{prefix}{}", u64::MAX - offset as u64)
    }

    pub(super) fn padded_name(prefix: &str, n: usize, length: usize) -> String {
        let name = format!("{prefix}{n}");
        format!("{name}{}", "x".repeat(length - name.len()))
    }

    pub(super) fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub(super) fn pane(id: &str) -> Pane {
        Pane {
            stopped_reason: None,
            label: id.into(),
            pinned_name: None,
            tag: None,
            id: id.into(),
            session: format!("s{id}"),
            endpoint: format!("/{id}").into_bytes(),
            live: true,
            attention: None,
        }
    }

    pub(super) fn popup(id: &str, entry: &str) -> Popup {
        Popup {
            launch_directory: None,
            saved_label: None,
            catalog_missing: false,
            stopped_reason: None,
            id: id.into(),
            entry: entry.into(),
            session: format!("s{id}"),
            endpoint: format!("/{id}").into_bytes(),
            attention: None,
        }
    }

    fn window(duration_minutes: u32, resets_at: Option<u64>) -> QuotaWindow {
        QuotaWindow {
            duration_minutes,
            remaining_percent: 50,
            resets_at,
            scope: None,
        }
    }

    fn attention(state: AttentionState) -> Option<Attention> {
        Some(Attention {
            state,
            record: Some(AttentionRecord {
                kind: None,
                progress: None,
                app: "codex".into(),
                name: String::new(),
                title: String::new(),
                message: String::new(),
                changed_at: 1,
                stale: false,
                others: 0,
            }),
        })
    }

    /// Hidden and inactive popups, a popup-only tab, two pending tabs, columns,
    /// attention of every shape and both quotas.
    #[test]
    fn workspace_set_requests_are_supported() {
        let mut payload = Encoder::default();
        payload.string("new-workspace");
        payload.optional_string(None);
        payload.byte(32);
        payload.optional_string(None);
        payload.byte(0);
        let bytes = frame(REQUEST, payload.bytes).unwrap();
        assert!(
            decode_request(&bytes).is_ok(),
            "the new-workspace action must decode"
        );
    }

    #[test]
    fn workspace_set_fields_and_requests_round_trip_with_bounds() {
        let name = "🦀".repeat(MAX_WORKSPACE_NAME_CHARS);
        for action in [
            WorkspaceAction::NewWorkspace {
                name: None,
                focus: false,
            },
            WorkspaceAction::NewWorkspace {
                name: Some(name.clone()),
                focus: true,
            },
            WorkspaceAction::SwitchWorkspace {
                workspace: WorkspaceTarget::Name(name.clone()),
            },
            WorkspaceAction::RenameWorkspace {
                workspace: None,
                name: name.clone(),
            },
            WorkspaceAction::RenameWorkspace {
                workspace: Some(WorkspaceTarget::LocalId("s1".into())),
                name: String::new(),
            },
            WorkspaceAction::CloseWorkspace {
                workspace: WorkspaceTarget::LocalId("s1".into()),
            },
        ] {
            let request = Request {
                id: "workspaces".into(),
                caller: Some("terminal-1".into()),
                action: Action::Workspace(action),
            };
            let bytes = round_trip(&request, encode_request, decode_request);
            let mut old = bytes;
            old[4..6].copy_from_slice(&(VERSION - 1).to_le_bytes());
            assert!(decode_request(&old).is_err());
        }
        for name in [String::new(), "a".repeat(65), "🦀".repeat(65), "a\n".into()] {
            let request = request_fixture(
                "bad",
                Action::Workspace(WorkspaceAction::NewWorkspace {
                    name: Some(name.clone()),
                    focus: false,
                }),
            );
            assert!(encode_request(&request).is_err());
            let mut payload = Encoder::default();
            payload.string("bad");
            payload.optional_string(None);
            payload.byte(32);
            payload.optional_string(Some(&name));
            payload.byte(0);
            assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
        }
        let mut state = snapshot();
        state.workspaces = (1..=MAX_WORKSPACES)
            .map(|index| WorkspaceInfo {
                id: format!("s{index}"),
                persistent_id: Some(format!("ps-{index:048x}")),
                registration_error: None,
                name: Some(name.clone()),
                tab_count: 4,
                attention: (index % 3 == 0).then_some(AttentionState::Working),
                recency: (index - 1) as u8,
            })
            .collect();
        state.workspace = "s2".into();
        state.active_workspace = "s1".into();
        state.workspaces[1].attention = Some(AttentionState::NeedsInput);
        let response = Response::Snapshot(state.clone());
        let bytes = round_trip(&response, encode_response, decode_response);
        for mutate in [
            (|s: &mut Snapshot| s.workspaces.clear()) as fn(&mut Snapshot),
            |s| {
                s.workspaces.push(s.workspaces[0].clone());
            },
            |s| s.workspaces[0].id = "s0".into(),
            |s| s.workspaces[0].id = "s01".into(),
            |s| s.workspaces[0].name = Some("a".repeat(65)),
            |s| s.workspaces[0].name = Some("a\n".into()),
            |s| s.workspaces[0].name = Some(String::new()),
            |s| s.workspaces[0].tab_count = 0,
            |s| s.workspaces[0].tab_count = MAX_TABS + 1,
            |s| s.workspaces[1].tab_count = 3,
            |s| s.active_workspace = "s100".into(),
            |s| s.workspace = "s100".into(),
            // A rank twice, a rank past M-1, and a shown workspace not ranked 0.
            |s| s.workspaces[2].recency = 1,
            |s| s.workspaces[31].recency = 32,
            |s| s.active_workspace = "s3".into(),
            // The projected workspace's rollup is its tabs' most urgent one.
            |s| s.workspaces[1].attention = Some(AttentionState::Error),
            |s| s.workspaces[1].attention = None,
        ] {
            let mut bad = state.clone();
            mutate(&mut bad);
            assert_snapshot_rejected(&bad);
        }
        let mut old = bytes;
        old[4..6].copy_from_slice(&(VERSION - 1).to_le_bytes());
        assert!(decode_response(&old).is_err());
    }

    fn snapshot() -> Snapshot {
        let entry = |id: &str, key: &str| PopupEntry {
            id: id.into(),
            label: id.into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: ALT | SHIFT,
                key: key.into(),
            }),
        };
        let tab = |id: &str, columns, popups: Vec<Popup>| Tab {
            inert: false,
            id: id.into(),
            directory: b"/tmp/\xff".to_vec(),
            pending: false,
            selected_pane: None,
            selected_popup: None,
            columns,
            popups,
            attention_rollup: None,
        };
        let pending = |id: &str, popup_id: &str| Tab {
            pending: true,
            selected_popup: Some(popup_id.into()),
            ..tab(id, vec![], vec![popup(popup_id, FILES_ENTRY)])
        };
        let mut asking = attention(AttentionState::NeedsInput);
        let record = asking.as_mut().unwrap().record.as_mut().unwrap();
        record.kind = Some(AttentionKind::Question);
        record.name = "eon-9a".into();
        record.title = "Allow?".into();
        record.message = "Run make".into();
        record.others = 2;
        let mut working = attention(AttentionState::Working);
        working.as_mut().unwrap().record.as_mut().unwrap().progress = Some(40);
        let mut finished = attention(AttentionState::Finished);
        finished.as_mut().unwrap().record.as_mut().unwrap().stale = true;
        let columns = vec![
            Column {
                panes: vec![
                    pane("p1"),
                    Pane {
                        attention: asking,
                        ..pane("p2")
                    },
                ],
                expanded: "p2".into(),
            },
            Column {
                panes: vec![Pane {
                    attention: working,
                    ..pane("p3")
                }],
                expanded: "p3".into(),
            },
        ];
        let agent = |id: &str, attention| Popup {
            attention,
            ..popup(id, "agent")
        };
        let unavailable = Some(Attention {
            state: AttentionState::Unavailable,
            record: None,
        });
        Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some("ps-0123456789abcdef0123456789abcdef0000000000000001".into()),
                registration_error: None,
                name: None,
                tab_count: 4,
                attention: Some(AttentionState::NeedsInput),
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.5,
                vertical_margin: 4.0,
            },
            entries: vec![
                entry(PROJECT_ENTRY, "KeyZ"),
                entry("agent", "KeyL"),
                entry(FILES_ENTRY, "KeyY"),
            ],
            tabs: vec![
                Tab {
                    selected_pane: Some("p3".into()),
                    attention_rollup: Some(AttentionState::NeedsInput),
                    ..tab("t1", columns, vec![agent("u1", unavailable)])
                },
                pending("t2", "u2"),
                Tab {
                    attention_rollup: Some(AttentionState::Finished),
                    ..tab("t3", vec![], vec![agent("u3", finished)])
                },
                pending("t4", "u4"),
            ],
            codex_quota: Some(CodexQuota {
                state: CodexQuotaState::Fresh,
                observed_at: 100,
                windows: vec![window(300, Some(200)), window(10080, None)],
            }),
            claude_quota: Some(ClaudeQuota {
                state: ClaudeQuotaState::Fresh,
                observed_at: 100,
                windows: vec![
                    window(300, Some(200)),
                    window(10080, None),
                    QuotaWindow {
                        scope: Some("Fable".into()),
                        ..window(10080, Some(200))
                    },
                ],
            }),
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: Some(QuotaFailure {
                at: 120,
                reason: QuotaFailureReason::InvalidWindow,
            }),
            sidebar: Sidebar::Closed,
            attention_queue: Vec::new(),
            running: None,
            busy: None,
        }
    }

    /// Encodes a snapshot without validating it, as a faulty peer would.
    fn forge(snapshot: &Snapshot) -> Vec<u8> {
        let mut payload = Encoder::default();
        payload.count(snapshot.tabs.len());
        for tab in &snapshot.tabs {
            payload.count(tab.columns.len());
            for column in &tab.columns {
                let expanded = column.panes.iter().position(|p| p.id == column.expanded);
                payload.count(column.panes.len());
                payload.count(expanded.unwrap_or(column.panes.len()));
            }
        }
        encode_workspace(&mut payload, snapshot);
        encode_quota(
            &mut payload,
            snapshot.codex_quota.as_ref().map(QuotaRef::from),
        );
        let claude = snapshot.claude_quota.as_ref().map(QuotaRef::from);
        encode_quota(&mut payload, claude);
        encode_failure_record(&mut payload, snapshot.codex_quota_failure);
        encode_failure_record(&mut payload, snapshot.claude_quota_failure);
        let google = snapshot.google_quota.as_ref().map(QuotaRef::from);
        encode_quota(&mut payload, google);
        encode_failure_record(&mut payload, snapshot.google_quota_failure);
        payload.byte(snapshot.sidebar.wire_tag());
        encode_workspace_set(&mut payload, snapshot);
        encode_attention_queue(&mut payload, &snapshot.attention_queue);
        encode_running(&mut payload, snapshot.running.as_ref());
        encode_busy(&mut payload, snapshot.busy.as_ref());
        payload.string(&snapshot.generation);
        payload.string(&snapshot.created_build);
        payload.string(&snapshot.active_build);
        payload.byte(0); // no window focus in this forged snapshot
        encode_window_keys(&mut payload, snapshot);
        encode_recovery(&mut payload, snapshot.recovery.as_ref());
        payload.optional(snapshot.checkpoint_failure.as_ref(), write_failure);
        frame(SNAPSHOT, payload.bytes).unwrap()
    }

    #[test]
    fn input_lock_snapshot_rejects_invalid_state_and_conflicting_chords() {
        let mut snapshot = snapshot();
        snapshot.input_locked = true;
        snapshot.input_lock.key = "KeyP".into();
        let response = Response::Snapshot(snapshot.clone());
        let bytes = encode_response(&response).unwrap();
        let tail = bytes.len() - 10;
        assert_eq!(
            &bytes[tail..tail + 8],
            &[1, ALT | SHIFT, 4, 0, b'K', b'e', b'y', b'P']
        );
        assert_eq!(decode_response(&bytes).unwrap(), response);
        let mut invalid_bit = bytes;
        invalid_bit[tail] = 2;
        assert_eq!(
            decode_response(&invalid_bit),
            Err(Error::InvalidValue {
                field: "input locked"
            })
        );
        let rejected = |snapshot: &Snapshot| {
            let encoded = encode_response(&Response::Snapshot(snapshot.clone()));
            assert!(encoded.is_err(), "{snapshot:?}");
            assert_eq!(decode_response(&forge(snapshot)), Err(encoded.unwrap_err()));
        };
        snapshot.entries[0].shortcut = PopupKey::Bound(snapshot.input_lock.clone());
        rejected(&snapshot);
        snapshot.entries[0].shortcut = PopupKey::Unbound;
        for (modifiers, key) in [
            (ALT, "Slash"),
            (ALT, "KeyM"),
            (ALT | SHIFT, "Digit0"),
            (SHIFT, "Tab"),
            (SUPER, "KeyV"),
            (SUPER, "KeyH"),
            (ALT | SUPER, "KeyH"),
            (0, "KeyI"),
            (0xf0, "KeyI"),
            (ALT, "NotAKey"),
        ] {
            snapshot.input_lock = Shortcut {
                modifiers,
                key: key.into(),
            };
            rejected(&snapshot);
        }
    }

    #[test]
    fn input_lock_requests_keep_exact_operation_bytes() {
        for (operation, byte) in [
            (InputLock::Unlock, 0),
            (InputLock::Lock, 1),
            (InputLock::Toggle, 2),
        ] {
            let request = request_fixture("r1", Action::InputLock(operation));
            let encoded = encode_request(&request).unwrap();
            assert_eq!(&encoded[encoded.len() - 2..], &[47, byte]);
            assert_eq!(decode_request(&encoded).unwrap(), request);
        }
    }

    #[test]
    fn snapshot_release_bits_round_trip_and_reject_conflicting_popups() {
        let mut snapshot = snapshot();
        snapshot.entries[0].shortcut = PopupKey::Unbound;
        for mask in 0..16 {
            snapshot.released_shortcuts = ReleasedShortcuts(mask);
            let response = Response::Snapshot(snapshot.clone());
            let bytes = encode_response(&response).unwrap();
            assert_eq!(
                &bytes[bytes.len() - 11..bytes.len() - 2],
                &[mask, 0, ALT | SHIFT, 4, 0, b'K', b'e', b'y', b'I']
            );
            assert_eq!(decode_response(&bytes).unwrap(), response);
        }
        let invalid = Error::InvalidSnapshot {
            field: "released shortcuts",
        };
        let assert_rejected = |snapshot: &Snapshot| {
            assert_eq!(
                encode_response(&Response::Snapshot(snapshot.clone())),
                Err(invalid.clone())
            );
            assert_eq!(decode_response(&forge(snapshot)), Err(invalid.clone()));
        };
        snapshot.released_shortcuts = ReleasedShortcuts(16);
        assert_rejected(&snapshot);
        snapshot.released_shortcuts = ReleasedShortcuts(8);
        snapshot.entries[0].shortcut = PopupKey::Bound(Shortcut {
            modifiers: ALT,
            key: "KeyG".into(),
        });
        assert_rejected(&snapshot);
    }

    fn window_entry() -> WindowEntry {
        WindowEntry {
            created_build: Some("g1-00000000000000000000000000000001".into()),
            active_build: Some("g1-00000000000000000000000000000001".into()),
            window: Some("w-abcdef01".into()),
            generation: "g1-00000000000000000000000000000001".into(),
            name: Some("🦀".repeat(64)),
            started_at: Some(u64::MAX),
            live_terminals: Some(MAX_SESSIONS as u16),
            state: WindowState::Live,
        }
    }

    fn availability(available: bool, reason: &str) -> Availability {
        Availability {
            available,
            reason: reason.into(),
        }
    }

    fn runtime_fixture() -> Runtime {
        Runtime {
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            terminal_inventory: Vec::new(),
            venus: None,
            generation: "g1-00000000000000000000000000000001".into(),
            name: None,
            started_at: 0,
            eon_version: "0.9.0".into(),
            workspace_protocol: VERSION,
            component_report: "ok".into(),
            sessions: vec![],
            attach: availability(true, "ready"),
            stop: availability(true, "ready"),
            busy: None,
        }
    }

    fn busy_terminal(n: usize) -> BusyTerminal {
        BusyTerminal {
            target: terminal_target(TargetId::Pane(format!("p{}", n + 1)), &format!("s{n}")),
            name: format!("p{n}  🦀"),
        }
    }

    #[test]
    fn busy_terminals_round_trip_and_reject_forged_bounds() {
        let mut state = snapshot();
        let runtime = Runtime {
            started_at: 1,
            eon_version: "0.1.13".into(),
            ..runtime_fixture()
        };
        let full: Vec<_> = (0..MAX_BUSY_TERMINALS).map(busy_terminal).collect();
        for busy in [
            None,
            Some(BusyTerminals {
                terminals: vec![],
                omitted: 0,
            }),
            Some(BusyTerminals {
                terminals: vec![BusyTerminal {
                    target: terminal_target(TargetId::Popup("u1".into()), "s1"),
                    name: "x".repeat(MAX_PANE_LABEL_BYTES),
                }],
                omitted: 0,
            }),
            Some(BusyTerminals {
                terminals: full.clone(),
                omitted: (MAX_SESSIONS - MAX_BUSY_TERMINALS) as u16,
            }),
        ] {
            state.busy = busy.clone();
            let response = Response::Snapshot(state.clone());
            round_trip(&response, encode_response, decode_response);
            let response = LifecycleResponse::Runtime(Runtime {
                busy,
                ..runtime.clone()
            });
            round_trip(
                &response,
                encode_lifecycle_response,
                decode_lifecycle_response,
            );
        }
        for index in 0..8 {
            let mut busy = BusyTerminals {
                terminals: vec![busy_terminal(1), busy_terminal(2)],
                omitted: 0,
            };
            match index {
                0 => busy.terminals = (0..=MAX_BUSY_TERMINALS).map(busy_terminal).collect(),
                1 => busy.terminals[1].target.terminal = "s1".into(),
                2 => busy.terminals[0].name.clear(),
                3 => busy.terminals[0].name = "p1  \u{1b}[31m".into(),
                4 => busy.terminals[0].name = "x".repeat(MAX_PANE_LABEL_BYTES + 1),
                5 => busy.terminals[0].target.tab = "t 1".into(),
                // Only a full list leaves terminals out, and never more than
                // the window holds.
                6 => busy.omitted = 1,
                7 => {
                    busy.terminals = full.clone();
                    busy.omitted = (MAX_SESSIONS - MAX_BUSY_TERMINALS + 1) as u16;
                }
                _ => unreachable!(),
            }
            state.busy = Some(busy.clone());
            assert!(
                encode_response(&Response::Snapshot(state.clone())).is_err(),
                "case {index}"
            );
            assert!(decode_response(&forge(&state)).is_err(), "case {index}");
            let response = LifecycleResponse::Runtime(Runtime {
                busy: Some(busy),
                ..runtime.clone()
            });
            assert!(
                encode_lifecycle_response(&response).is_err(),
                "case {index}"
            );
            // Forge the lifecycle reply by swapping the valid list's bytes.
            let valid = Runtime {
                busy: None,
                ..runtime.clone()
            };
            let mut bytes = encode_lifecycle_response(&LifecycleResponse::Runtime(valid)).unwrap();
            bytes.pop();
            let mut list = Encoder::default();
            encode_busy(&mut list, state.busy.as_ref());
            bytes.extend_from_slice(&list.bytes);
            fix_payload_length(&mut bytes);
            assert!(decode_lifecycle_response(&bytes).is_err(), "case {index}");
        }
        // An unknown focus option tag fails before consumers see it.
        state.busy = None;
        let mut bytes = encode_response(&Response::Snapshot(state)).unwrap();
        let focus_tag = bytes.len() - 2;
        bytes[focus_tag] = 2;
        assert!(decode_response(&bytes).is_err());
    }

    #[test]
    fn running_windows_round_trip_and_reject_forged_bounds() {
        let mut state = snapshot();
        let this = window_entry();
        let unknown = WindowEntry {
            created_build: None,
            active_build: None,
            window: None,
            generation: "g1-00000000000000000000000000000002".into(),
            name: None,
            started_at: None,
            live_terminals: None,
            state: WindowState::Incompatible,
        };
        for others in [
            None,
            Some(vec![]),
            Some(vec![this.clone(); 32]),
            Some(vec![
                unknown.clone(),
                WindowEntry {
                    state: WindowState::Unreachable,
                    generation: "g1-00000000000000000000000000000003".into(),
                    ..unknown.clone()
                },
            ]),
        ] {
            state.running = Some(RunningWindows {
                this: this.clone(),
                others,
                omitted: 0,
            });
            let response = Response::Snapshot(state.clone());
            round_trip(&response, encode_response, decode_response);
        }
        state.running.as_mut().unwrap().this.window = None;
        let response = Response::Snapshot(state.clone());
        round_trip(&response, encode_response, decode_response);
        for index in 0..17 {
            let mut running = RunningWindows {
                this: this.clone(),
                others: Some(vec![unknown.clone()]),
                omitted: 0,
            };
            match index {
                0 => running.this.window = Some("abcdef0g".into()),
                1 => running.this.window = Some("abcdef0".into()),
                2 => running.this.generation.clear(),
                3 => running.this.name = Some("🦀".repeat(65)),
                4 => running.this.live_terminals = Some(MAX_SESSIONS as u16 + 1),
                5 => running.this.name = None,
                6 => running.this.started_at = None,
                7 => running.this.live_terminals = None,
                8 => running.this = unknown.clone(),
                9 => running.others = Some(vec![unknown.clone(); 33]),
                10 => running.others.as_mut().unwrap()[0].name = Some("forged".into()),
                11 => running.others.as_mut().unwrap()[0].state = WindowState::Live,
                12 => running.others.as_mut().unwrap()[0].started_at = Some(1),
                13 => running.others.as_mut().unwrap()[0].live_terminals = Some(1),
                14 => running.this.name = Some("unsafe\u{1b}name".into()),
                15 => running.this.name = Some("unsafe\nname".into()),
                16 => running.this.name = Some("unsafe\u{202e}name".into()),
                _ => unreachable!(),
            }
            state.running = Some(running);
            assert!(
                encode_response(&Response::Snapshot(state.clone())).is_err(),
                "case {index}"
            );
            assert!(decode_response(&forge(&state)).is_err(), "case {index}");
        }
        // Unknown option and state tags must fail before consumers see them.
        state.running = Some(RunningWindows {
            this,
            others: None,
            omitted: 0,
        });
        let bytes = encode_response(&Response::Snapshot(state.clone())).unwrap();
        // The running option byte precedes the trailing absent busy list.
        let offset = encode_response(&Response::Snapshot(Snapshot {
            running: None,
            ..state.clone()
        }))
        .unwrap()
        .len()
            - 2;
        for (offset, tag) in [(offset, 2), (bytes.len() - 5, 3)] {
            let mut forged = bytes.clone();
            forged[offset] = tag;
            assert!(decode_response(&forged).is_err());
        }
        let runtime = Runtime {
            name: Some("🦀".repeat(64)),
            started_at: u64::MAX,
            eon_version: "0.1.11".into(),
            ..runtime_fixture()
        };
        let response = LifecycleResponse::Runtime(runtime.clone());
        round_trip(
            &response,
            encode_lifecycle_response,
            decode_lifecycle_response,
        );
        // An ASCII name can exceed the character bound without exceeding the byte bound.
        let mut forged = encode_lifecycle_response(&response).unwrap();
        let name_offset = forged.len() - 2 - 8 - 256 - 2;
        forged[name_offset..name_offset + 2].copy_from_slice(&65u16.to_le_bytes());
        forged.splice(
            name_offset + 2..forged.len() - 2 - 8,
            "a".repeat(65).bytes(),
        );
        fix_payload_length(&mut forged);
        assert!(decode_lifecycle_response(&forged).is_err());
        let bad = LifecycleResponse::Runtime(Runtime {
            venus: None,
            name: Some("🦀".repeat(65)),
            ..runtime
        });
        assert!(encode_lifecycle_response(&bad).is_err());
    }

    #[test]
    fn pane_rename_tag_is_supported() {
        let mut payload = Encoder::default();
        payload.string("rename");
        payload.byte(0);
        payload.byte(36);
        payload.string("p1");
        payload.byte(1);
        payload.string("Review pane labels");
        payload.byte(1);
        payload.string("eon-xvz5c");
        let decoded = decode_request(&frame(REQUEST, payload.bytes).unwrap());
        assert!(decoded.is_ok(), "{decoded:?}");
    }

    #[test]
    fn pane_tags_round_trip_and_refuse_forged_or_unnormalized_text() {
        for tag in [
            None,
            Some("".into()),
            Some("work".into()),
            Some("🦀".repeat(80)),
        ] {
            let request = request_fixture(
                "tag",
                Action::RenamePane {
                    pane: "p1".into(),
                    name: Some("".into()),
                    tag: tag.clone(),
                },
            );
            round_trip(&request, encode_request, decode_request);
            let mut state = snapshot();
            state.tabs[0].columns[0].panes[0].tag = tag.filter(|value| !value.is_empty());
            let response = Response::Snapshot(state);
            round_trip(&response, encode_response, decode_response);
        }
        for tag in [
            "x".repeat(81),
            "🦀".repeat(81),
            "bad\ntext".into(),
            "bad\u{202e}text".into(),
            "bad\u{17b4}text".into(),
        ] {
            let request = request_fixture(
                "tag",
                Action::RenamePane {
                    pane: "p1".into(),
                    name: Some("ok".into()),
                    tag: Some(tag.clone()),
                },
            );
            assert!(encode_request(&request).is_err());
            let mut payload = Encoder::default();
            payload.string("tag");
            payload.byte(0);
            payload.byte(RENAME_PANE);
            payload.string("p1");
            payload.byte(1);
            payload.string("ok");
            payload.byte(1);
            payload.string(&tag);
            assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
        }
        for tag in ["", " work", "work ", "bad\u{200b}tag"] {
            let mut state = snapshot();
            state.tabs[0].columns[0].panes[0].tag = Some(tag.into());
            assert_snapshot_rejected(&state);
        }
        let request = request_fixture(
            "tag",
            Action::RenamePane {
                pane: "p1".into(),
                name: None,
                tag: Some("work".into()),
            },
        );
        assert!(encode_request(&request).is_err());
        let mut payload = Encoder::default();
        payload.string("tag");
        payload.byte(0);
        payload.byte(RENAME_PANE);
        payload.string("p1");
        payload.byte(0);
        payload.byte(1);
        payload.string("work");
        assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
    }

    #[test]
    fn pane_labels_and_pins_round_trip_and_reject_forged_bounds() {
        for name in [None, Some(String::new()), Some("🦀".repeat(80))] {
            let request = request_fixture(
                "rename",
                Action::RenamePane {
                    pane: "p1".into(),
                    name,
                    tag: None,
                },
            );
            round_trip(&request, encode_request, decode_request);
        }
        for name in [
            "x".repeat(81),
            "🦀".repeat(81),
            "bad\nname".into(),
            "bad\u{202e}name".into(),
            "bad\u{17b4}name".into(),
        ] {
            let request = request_fixture(
                "rename",
                Action::RenamePane {
                    pane: "p1".into(),
                    name: Some(name.clone()),
                    tag: None,
                },
            );
            assert!(encode_request(&request).is_err());
            let mut payload = Encoder::default();
            payload.string("rename");
            payload.byte(0);
            payload.byte(RENAME_PANE);
            payload.string("p1");
            payload.byte(1);
            payload.string(&name);
            assert!(decode_request(&frame(REQUEST, payload.bytes).unwrap()).is_err());
        }
        let mut state = snapshot();
        let pane = &mut state.tabs[0].columns[0].panes[0];
        pane.id = largest_local("p", 0);
        pane.label = format!("{}  {}", pane.id, "🦀".repeat(80));
        pane.pinned_name = Some("🦀".repeat(80));
        assert_eq!(pane.label.len(), 343);
        state.tabs[0].selected_pane = Some(pane.id.clone());
        state.tabs[0].columns[0].expanded = largest_local("p", 0);
        let response = Response::Snapshot(state.clone());
        round_trip(&response, encode_response, decode_response);
        for label in [
            "wrong identity".into(),
            format!("{}  {}", largest_local("p", 0), "🦀".repeat(81)),
            format!("{}  bad\u{2066}name", largest_local("p", 0)),
        ] {
            let mut invalid = state.clone();
            invalid.tabs[0].columns[0].panes[0].label = label;
            assert_snapshot_rejected(&invalid);
        }
        state.tabs[0].columns[0].panes[0].pinned_name = Some("bad\u{200b}name".into());
        assert_snapshot_rejected(&state);
    }

    fn terminal_target(id: TargetId, terminal: &str) -> TerminalTarget {
        TerminalTarget {
            workspace: "s1".into(),
            tab: "t1".into(),
            id,
            terminal: terminal.into(),
        }
    }

    /// A history with every field but `text` at its widest.
    fn maximal_history(text: String) -> TerminalHistory {
        let longest = |kind: &str| largest_local(kind, 0);
        TerminalHistory {
            target: TerminalTarget {
                workspace: longest("s"),
                tab: longest("t"),
                id: TargetId::Popup(longest("u")),
                terminal: "s".repeat(MAX_ID_BYTES),
            },
            caller: Some(TerminalTarget {
                workspace: longest("s"),
                tab: longest("t"),
                id: TargetId::Pane(longest("p")),
                terminal: "s".repeat(MAX_ID_BYTES),
            }),
            revision: u64::MAX,
            screen: Screen::Alternate,
            rows: u16::MAX,
            columns: u16::MAX,
            title: "t".repeat(4096),
            directory: vec![0xff; 4096],
            omitted_lines: u32::MAX,
            cut_bytes: u32::MAX,
            text,
        }
    }

    #[test]
    fn history_alone_exceeds_two_mib_and_only_where_asked() {
        const HISTORY_FRAME_LIMIT: usize = 8_397_884;
        let history = maximal_history;
        // Only the response reader admits the largest typed history.
        let largest = Response::History(history("\u{4e00}\n".repeat(2 * 1024 * 1024)));
        let bytes = encode_response(&largest).unwrap();
        assert_eq!(bytes.len(), HISTORY_FRAME_LIMIT - 6 * (128 - 21));
        assert_eq!(declared_response_len(&bytes), Ok(bytes.len()));
        assert_eq!(
            declared_message_len(&bytes),
            Err(Error::MessageTooLarge {
                size: bytes.len(),
                maximum: MAX_MESSAGE_BYTES,
            })
        );
        assert_eq!(decode_response(&bytes), Ok(largest));
        let mut over = bytes;
        over.resize(HISTORY_FRAME_LIMIT + 1, 0);
        fix_payload_length(&mut over);
        let too_large = Error::MessageTooLarge {
            size: HISTORY_FRAME_LIMIT + 1,
            maximum: HISTORY_FRAME_LIMIT,
        };
        assert_eq!(declared_response_len(&over), Err(too_large.clone()));
        assert_eq!(decode_response(&over), Err(too_large));
        // Every other response keeps 2 MiB.
        let mut text = over;
        text[6] = TEXT;
        assert_eq!(
            declared_response_len(&text),
            Err(Error::MessageTooLarge {
                size: HISTORY_FRAME_LIMIT + 1,
                maximum: MAX_MESSAGE_BYTES,
            })
        );

        let mut short = history("a".into());
        short.target = terminal_target(TargetId::Pane("p1".into()), "terminal-1");
        short.caller = None;
        let forge = |history: &TerminalHistory| {
            let mut payload = Encoder::default();
            encode_target(&mut payload, &history.target);
            encode_caller(&mut payload, history.caller.as_ref());
            payload
                .bytes
                .extend_from_slice(&history.revision.to_le_bytes());
            payload.byte(1);
            payload.number(history.rows);
            payload.number(history.columns);
            payload.string(&history.title);
            payload.raw(&history.directory);
            payload
                .bytes
                .extend_from_slice(&history.omitted_lines.to_le_bytes());
            payload
                .bytes
                .extend_from_slice(&history.cut_bytes.to_le_bytes());
            payload.long_raw(history.text.as_bytes());
            frame(HISTORY, payload.bytes).unwrap()
        };
        assert_eq!(
            decode_response(&forge(&short)),
            Ok(Response::History(short.clone()))
        );
        for (text, extra_title, expected) in [
            ("a".repeat(8 * 1024 * 1024 + 1), "", "history text"),
            ("a\u{1b}[0m".into(), "", "history text"),
            ("a".into(), "t", "terminal title and directory"),
        ] {
            let mut invalid = TerminalHistory {
                text,
                ..short.clone()
            };
            invalid.title.push_str(extra_title);
            assert_eq!(
                encode_response(&Response::History(invalid.clone())).map_err(field),
                Err(expected)
            );
            assert_eq!(
                decode_response(&forge(&invalid)).map_err(field),
                Err(expected)
            );
        }
    }

    #[test]
    fn keyboard_focus_frames_and_guarded_sends_round_trip() {
        for (window_focused, terminal, length) in [
            (false, None, 14),
            (true, None, 14),
            (true, Some("terminal-7".into()), 26),
            (true, Some("x".repeat(128)), 144),
        ] {
            let report = FocusReport {
                window_focused,
                terminal,
            };
            let bytes = encode_focus_report(&report).unwrap();
            assert_eq!(declared_focus_report_len(&bytes), Ok(length));
            assert_eq!(decode_focus_report(&bytes), Ok(report));
            for end in 0..bytes.len() {
                assert!(decode_focus_report(&bytes[..end]).is_err());
            }
            let mut invalid = bytes.clone();
            invalid[4..6].copy_from_slice(&(VERSION - 1).to_le_bytes());
            assert!(matches!(
                decode_focus_report(&invalid),
                Err(Error::UnsupportedVersion { version }) if version == VERSION - 1
            ));
            let mut invalid = bytes.clone();
            invalid.push(0);
            assert!(decode_focus_report(&invalid).is_err());
            invalid[8..12].copy_from_slice(&133_u32.to_le_bytes());
            let over = Error::MessageTooLarge {
                size: 145,
                maximum: 144,
            };
            assert_eq!(declared_focus_report_len(&invalid), Err(over));
        }
        for terminal in ["", "a\n", &"x".repeat(129)] {
            assert!(
                encode_focus_report(&FocusReport {
                    window_focused: true,
                    terminal: Some(terminal.into())
                })
                .is_err()
            );
        }
        let mut invalid = encode_focus_report(&FocusReport {
            window_focused: true,
            terminal: Some("terminal-7".into()),
        })
        .unwrap();
        invalid[HEADER_BYTES] = 0;
        assert!(decode_focus_report(&invalid).is_err());
        for expected_terminal in [None, Some("terminal-7".into())] {
            let request = request_fixture(
                "focused-send",
                Action::SendTerminal {
                    target: SendTarget::Focused { expected_terminal },
                    force: false,
                    input: TerminalInput::Enter,
                },
            );
            round_trip(&request, encode_request, decode_request);
        }
        for window_focused in [None, Some(false), Some(true)] {
            let mut state = snapshot();
            state.focus = Some(Focus {
                window_focused,
                target: None,
            });
            assert_eq!(
                decode_response(&encode_response(&Response::Snapshot(state.clone())).unwrap()),
                Ok(Response::Snapshot(state.clone()))
            );
            state.focus.as_mut().unwrap().target = Some(TerminalTarget {
                workspace: "s1".into(),
                tab: "t1".into(),
                id: TargetId::Pane("p1".into()),
                terminal: "terminal-7".into(),
            });
            assert_eq!(
                encode_response(&Response::Snapshot(state)).is_ok(),
                window_focused == Some(true)
            );
        }
    }

    /// A terminal key names one of the 74 canonical keys through F12, with
    /// only Shift, Ctrl, Alt and Super (EON-C36), on both sides of the wire.
    #[test]
    fn terminal_key_codec_validates_and_round_trips() {
        let request = |modifiers, key: &str| {
            request_fixture(
                "r1",
                Action::SendTerminal {
                    target: "p1".into(),
                    force: false,
                    input: TerminalInput::Key(TerminalKey {
                        modifiers,
                        key: key.into(),
                    }),
                },
            )
        };
        let named = "Escape Tab Enter Backspace Space Insert Delete Home End PageUp PageDown \
                     ArrowLeft ArrowRight ArrowUp ArrowDown Backquote Backslash BracketLeft \
                     BracketRight Comma Equal Minus Period Quote Semicolon Slash";
        let keys = (b'A'..=b'Z')
            .map(|letter| format!("Key{}", char::from(letter)))
            .chain((0..10).map(|digit| format!("Digit{digit}")))
            .chain((1..=12).map(|n| format!("F{n}")))
            .chain(named.split_whitespace().map(String::from))
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), 74);
        for key in &keys {
            for modifiers in 0..16 {
                let valid = request(modifiers, key);
                round_trip(&valid, encode_request, decode_request);
            }
        }
        let bytes = encode_request(&request(SHIFT | CTRL, "ArrowLeft")).unwrap();
        assert!(bytes.ends_with(b"\x00\x02\x00p1\x00\x02\x03\x09\x00ArrowLeft"));
        let invalid = Error::InvalidValue {
            field: "terminal key",
        };
        for (modifiers, key) in [
            (16, "KeyA"),
            (CTRL | 64, "KeyA"),
            (0, "F13"),
            (CTRL, "F24"),
            (0, "F01"),
            (0, "Keya"),
            (0, "Numpad0"),
            (0, ""),
        ] {
            let forged = request(modifiers, key);
            assert_eq!(
                encode_request(&forged),
                Err(invalid.clone()),
                "{modifiers} {key}"
            );
            let mut payload = Encoder::default();
            payload.string("r1");
            payload.byte(0);
            payload.byte(SEND_TERMINAL);
            payload.byte(0);
            payload.string("p1");
            payload.byte(0);
            payload.byte(2);
            payload.byte(modifiers);
            payload.string(key);
            let forged = frame(REQUEST, payload.bytes).unwrap();
            assert_eq!(
                decode_request(&forged),
                Err(invalid.clone()),
                "{modifiers} {key}"
            );
        }
        let long = "K".repeat(MAX_KEY_BYTES + 1);
        assert!(encode_request(&request(0, &long)).is_err());
    }

    #[test]
    fn popup_shortcuts_require_modifiers_and_reject_plain_ctrl_interrupts() {
        const INVALID: Result<()> = Err(Error::InvalidValue { field: "shortcut" });
        for (modifiers, key, valid) in [
            (0, "KeyA", false),
            (CTRL | 16, "KeyA", false),
            (CTRL, "Keya", false),
            (CTRL, "F25", false),
            (CTRL, "KeyC", false),
            (CTRL, "Backslash", false),
            (CTRL | SHIFT, "KeyC", true),
            (CTRL | SHIFT, "Backslash", true),
            (CTRL, "KeyA", true),
            (CTRL, "F13", true),
            (CTRL, "F24", true),
        ] {
            let shortcut = Shortcut {
                modifiers,
                key: key.into(),
            };
            let expected = if valid { Ok(()) } else { INVALID };
            assert_eq!(shortcut.validate(), expected, "{shortcut:?}");
        }
    }

    #[test]
    fn terminal_requests_bound_their_paste_on_both_sides() {
        let request = |input| {
            request_fixture(
                "r1",
                Action::SendTerminal {
                    target: "p1".into(),
                    force: false,
                    input,
                },
            )
        };
        let forge = |text: &[u8]| {
            let mut payload = Encoder::default();
            payload.string("r1");
            payload.byte(0);
            payload.byte(SEND_TERMINAL);
            payload.byte(0); // explicit ID
            payload.string("p1");
            payload.byte(0); // force
            payload.byte(0);
            payload.long_raw(text);
            frame(REQUEST, payload.bytes).unwrap()
        };
        let longest = "a".repeat(64 * 1024);
        let paste = request(TerminalInput::Paste(longest.clone()));
        round_trip(&paste, encode_request, decode_request);
        let multiline = request(TerminalInput::Paste("a\tb\r\nc".into()));
        round_trip(&multiline, encode_request, decode_request);
        let overlong = longest + "a";
        for (text, error) in [
            (
                overlong.as_str(),
                Error::FieldTooLong {
                    field: "paste",
                    length: 64 * 1024 + 1,
                },
            ),
            ("", Error::InvalidValue { field: "paste" }),
            ("a\u{1b}[31m", Error::InvalidValue { field: "paste" }),
            ("a\u{7f}", Error::InvalidValue { field: "paste" }),
            ("a\u{9b}", Error::InvalidValue { field: "paste" }),
        ] {
            assert_eq!(validate_paste(text), Err(error.clone()), "{text:?}");
            assert_eq!(
                encode_request(&request(TerminalInput::Paste(text.into()))),
                Err(error.clone())
            );
            assert_eq!(decode_request(&forge(text.as_bytes())), Err(error));
        }
        assert_eq!(
            decode_request(&forge(b"\xff")),
            Err(Error::InvalidUtf8 { field: "paste" })
        );
        let mut enter = encode_request(&request(TerminalInput::Enter)).unwrap();
        *enter.last_mut().unwrap() = 3;
        assert_eq!(
            decode_request(&enter),
            Err(Error::InvalidTag {
                field: "terminal input",
                value: 3,
            })
        );
        let mut invalid_force = encode_request(&request(TerminalInput::Enter)).unwrap();
        let force_index = invalid_force.len() - 2;
        invalid_force[force_index] = 2;
        assert_eq!(
            decode_request(&invalid_force),
            Err(Error::InvalidValue { field: "force" })
        );
        for target in ["", "p 1"] {
            for action in [
                Action::ReadTerminal {
                    target: target.into(),
                },
                Action::ReadTerminalHistory {
                    target: target.into(),
                },
                Action::EditTerminalHistory {
                    target: target.into(),
                },
                Action::SendTerminal {
                    target: target.into(),
                    force: false,
                    input: TerminalInput::Enter,
                },
            ] {
                let request = Request {
                    id: "r1".into(),
                    caller: None,
                    action,
                };
                assert_eq!(
                    encode_request(&request).map_err(field),
                    Err("terminal target")
                );
            }
        }
    }

    /// A terminal read with every field but `text` at its widest.
    fn maximal_text(text: String) -> TerminalText {
        TerminalText {
            target: terminal_target(TargetId::Popup("u1".into()), "terminal-2"),
            caller: Some(terminal_target(TargetId::Pane("p1".into()), "terminal-1")),
            revision: u64::MAX,
            screen: Screen::Primary,
            rows: u16::MAX,
            columns: u16::MAX,
            title: "t".repeat(MAX_TERMINAL_METADATA_BYTES / 2),
            directory: vec![0xff; MAX_TERMINAL_METADATA_BYTES / 2],
            omitted_rows: u32::MAX,
            text,
        }
    }

    #[test]
    fn terminal_text_is_bounded_plain_text_on_both_sides() {
        let text = maximal_text;
        // The largest read fits one frame.
        let largest = Response::Text(text("\u{4e00}\n".repeat(256 * 1024)));
        let bytes = encode_response(&largest).unwrap();
        assert_eq!(decode_response(&bytes), Ok(largest));
        let forge = |text: &TerminalText| {
            let mut payload = Encoder::default();
            encode_target(&mut payload, &text.target);
            encode_caller(&mut payload, text.caller.as_ref());
            payload
                .bytes
                .extend_from_slice(&text.revision.to_le_bytes());
            payload.byte(0);
            payload.number(text.rows);
            payload.number(text.columns);
            payload.string(&text.title);
            payload.raw(&text.directory);
            payload
                .bytes
                .extend_from_slice(&text.omitted_rows.to_le_bytes());
            payload.long_raw(text.text.as_bytes());
            frame(TEXT, payload.bytes).unwrap()
        };
        let mut invalid = Vec::new();
        for value in ["\u{1b}[0m", "a\rb", "\t"] {
            invalid.push((text(value.into()), "terminal text"));
        }
        invalid.push((text("a".repeat(1024 * 1024 + 1)), "terminal text"));
        let mut metadata = text("a".into());
        metadata.title.push('t');
        invalid.push((metadata, "terminal title and directory"));
        let mut tab = text("a".into());
        tab.target.tab = "t 1".into();
        invalid.push((tab, "target tab"));
        let mut caller = text("a".into());
        caller.caller.as_mut().unwrap().terminal = String::new();
        invalid.push((caller, "target terminal"));
        for (text, expected) in invalid {
            assert_eq!(
                encode_response(&Response::Text(text.clone())).map_err(field),
                Err(expected)
            );
            assert_eq!(decode_response(&forge(&text)).map_err(field), Err(expected));
        }

        let sent = |enter_delay_ms| {
            Response::Sent(Sent {
                target: terminal_target(TargetId::Pane("p1".into()), "terminal-1"),
                caller: None,
                bracketed: false,
                enter_delay_ms,
            })
        };
        let bytes = encode_response(&sent(MAX_ENTER_DELAY_MS)).unwrap();
        assert_eq!(decode_response(&bytes), Ok(sent(MAX_ENTER_DELAY_MS)));
        assert_eq!(
            encode_response(&sent(MAX_ENTER_DELAY_MS + 1)).map_err(field),
            Err("enter delay")
        );
        let mut forged = bytes;
        let end = forged.len();
        forged[end - 2..].copy_from_slice(&(MAX_ENTER_DELAY_MS + 1).to_le_bytes());
        assert_eq!(decode_response(&forged).map_err(field), Err("enter delay"));

        // An editing reply's popup is a popup, on either side.
        let editing = |popup| {
            Response::Editing(Editing {
                target: terminal_target(TargetId::Pane("p1".into()), "terminal-1"),
                caller: None,
                popup: terminal_target(popup, "terminal-2"),
            })
        };
        assert_eq!(
            encode_response(&editing(TargetId::Pane("p2".into()))).map_err(field),
            Err("editing popup")
        );
        let mut forged = encode_response(&editing(TargetId::Popup("u1".into()))).unwrap();
        // The popup's tag follows its workspace and tab, 17 bytes from the end.
        let tag = forged.len() - 17;
        assert_eq!(forged[tag], 1);
        forged[tag] = 0;
        forged[tag + 3] = b'p';
        assert_eq!(
            decode_response(&forged).map_err(field),
            Err("editing popup")
        );
    }

    fn field(error: Error) -> &'static str {
        match error {
            Error::InvalidTag { field, .. }
            | Error::InvalidUtf8 { field }
            | Error::InvalidValue { field }
            | Error::FieldTooLong { field, .. }
            | Error::InvalidSnapshot { field } => field,
            error => panic!("{error:?} names no field"),
        }
    }

    #[test]
    fn sideways_pane_moves_reject_malformed_requests() {
        let overlong = "r".repeat(MAX_ID_BYTES + 1);
        for (side, tag) in [(Side::Left, MOVE_PANE_LEFT), (Side::Right, MOVE_PANE_RIGHT)] {
            for id in ["", "r 1", overlong.as_str()] {
                assert!(
                    encode_request(&Request {
                        id: id.into(),
                        caller: None,
                        action: Action::MovePaneSideways(side),
                    })
                    .is_err()
                );
                let mut payload = Encoder::default();
                payload.string(id);
                payload.byte(0);
                payload.byte(tag);
                let bytes = frame(REQUEST, payload.bytes).unwrap();
                assert!(decode_request(&bytes).is_err());
            }

            let mut payload = Encoder::default();
            payload.string("r1");
            let truncated = frame(REQUEST, payload.bytes.clone()).unwrap();
            assert_eq!(decode_request(&truncated), Err(Error::Truncated));
            payload.byte(0);
            payload.byte(tag);
            payload.byte(0);
            let trailing = frame(REQUEST, payload.bytes).unwrap();
            assert_eq!(
                decode_request(&trailing),
                Err(Error::TrailingBytes { count: 1 })
            );
        }
    }

    #[test]
    fn command_requests_bound_their_argv() {
        for tab in [false, true] {
            let request = |argv| {
                request_fixture(
                    "r1",
                    if tab {
                        Action::LaunchTab {
                            directory: b"/".to_vec(),
                            argv,
                            focus: true,
                        }
                    } else {
                        Action::CreatePane {
                            tab: None,
                            argv,
                            focus: true,
                        }
                    },
                )
            };
            let largest = request(vec![vec![b'a'; MAX_COMMAND_ARGUMENT_BYTES]]);
            round_trip(&largest, encode_request, decode_request);
            assert_eq!(
                encode_request(&request(vec![vec![b'a'; MAX_COMMAND_ARGUMENT_BYTES + 1]])),
                Err(Error::FieldTooLong {
                    field: "command argument",
                    length: MAX_COMMAND_ARGUMENT_BYTES + 1,
                })
            );
            assert_eq!(
                encode_request(&request(vec![b"a".to_vec(); MAX_COMMAND_ARGUMENTS + 1])),
                Err(Error::InvalidValue { field: "command" })
            );
        }
    }

    #[test]
    fn messages_keep_their_wire_bytes() {
        for (action, expected) in [
            (
                Action::Workspace(WorkspaceAction::CloseTab { tab: "t1".into() }),
                "454f4e57350001000a00000002007231001202007431",
            ),
            (
                Action::Workspace(WorkspaceAction::SetTabDirectory {
                    tab: "t1".into(),
                    directory: b"/tmp".to_vec(),
                }),
                "454f4e57350001001000000002007231000c0200743104002f746d70",
            ),
            (
                Action::InvokePopup {
                    tab: "t1".into(),
                    entry: "git".into(),
                    expected_instance: Some("u1".into()),
                    intent: InvokeIntent::Focus,
                },
                "454f4e573500010015000000020072310013020074310300676974010200753101",
            ),
            (
                Action::InvokePopup {
                    tab: "t1".into(),
                    entry: "git".into(),
                    expected_instance: None,
                    intent: InvokeIntent::Show,
                },
                "454f4e5735000100110000000200723100130200743103006769740002",
            ),
            (Action::CreateColumn, "454f4e573500010006000000020072310016"),
            (
                Action::ClosePane { pane: "p2".into() },
                "454f4e57350001000a00000002007231001702007032",
            ),
            (
                Action::MovePaneSideways(Side::Right),
                "454f4e573500010006000000020072310019",
            ),
            (
                Action::Edit {
                    file: b"/tmp/a".to_vec(),
                },
                "454f4e57350001000e00000002007231001a06002f746d702f61",
            ),
            (
                Action::CreatePane {
                    tab: None,
                    argv: vec![b"hx".to_vec(), b"a".to_vec()],
                    focus: false,
                },
                "454f4e57350001001100000002007231001b0000020002006878010061",
            ),
            (
                Action::CreatePane {
                    tab: Some("t3".into()),
                    argv: vec![b"hx".to_vec()],
                    focus: true,
                },
                "454f4e57350001001200000002007231001b010102007433010002006878",
            ),
            (
                Action::CreatePane {
                    tab: Some("t3".into()),
                    argv: vec![],
                    focus: false,
                },
                "454f4e57350001000e00000002007231001b0001020074330000",
            ),
            (
                Action::LaunchTab {
                    directory: b"/tmp".to_vec(),
                    argv: vec![],
                    focus: true,
                },
                "454f4e57350001000f00000002007231002504002f746d70000001",
            ),
            (
                Action::LaunchTab {
                    directory: b"/tmp".to_vec(),
                    argv: vec![b"hx".to_vec(), b"a".to_vec()],
                    focus: false,
                },
                "454f4e57350001001600000002007231002504002f746d7002000200687801006100",
            ),
            (
                Action::ToggleSidebar,
                "454f4e57350001000600000002007231001c",
            ),
            (
                Action::FocusAttention {
                    tab: "t1".into(),
                    target: "p2".into(),
                },
                "454f4e57350001000e00000002007231001d0200743102007032",
            ),
            (
                Action::NextAttention,
                "454f4e57350001000600000002007231001e",
            ),
            (
                Action::PreviousAttention,
                "454f4e57350001000600000002007231001f",
            ),
            (
                Action::ReadTerminal {
                    target: "p2".into(),
                },
                "454f4e57350001000a00000002007231002602007032",
            ),
            (
                Action::ReadTerminalHistory {
                    target: "p2".into(),
                },
                "454f4e57350001000a00000002007231002902007032",
            ),
            (
                Action::EditTerminalHistory {
                    target: "p2".into(),
                },
                "454f4e57350001000a00000002007231002a02007032",
            ),
            (
                Action::SendTerminal {
                    target: "p2".into(),
                    force: false,
                    input: TerminalInput::Paste("hi".into()),
                },
                // v27's u32-length paste.
                "454f4e57350001001300000002007231002700020070320000020000006869",
            ),
            (
                Action::SendTerminal {
                    target: "u1".into(),
                    force: true,
                    input: TerminalInput::Enter,
                },
                "454f4e57350001000d00000002007231002700020075310101",
            ),
        ] {
            let request = Request {
                id: "r1".into(),
                caller: None,
                action,
            };
            let bytes = encode_request(&request).unwrap();
            assert_eq!(hex(&bytes), expected, "{request:?}");
            assert_eq!(decode_request(&bytes).unwrap(), request);
        }
        let request = Request {
            id: "r1".into(),
            caller: Some("terminal-2.9-1".into()),
            action: Action::CreatePane {
                tab: None,
                argv: vec![],
                focus: true,
            },
        };
        let bytes = encode_request(&request).unwrap();
        assert_eq!(
            hex(&bytes),
            "454f4e57350001001a00000002007231010e007465726d696e616c2d322e392d311b01000000",
        );
        assert_eq!(decode_request(&bytes).unwrap(), request);
        for caller in ["", "session 2"] {
            let request = Request {
                caller: Some(caller.into()),
                ..request.clone()
            };
            assert!(encode_request(&request).is_err(), "{caller:?}");
        }

        let snapshot = Response::Snapshot(Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some("ps-0123456789abcdef0123456789abcdef0000000000000001".into()),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: Some(AttentionState::NeedsInput),
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![PopupEntry {
                id: "git".into(),
                label: "Git".into(),
                shortcut: PopupKey::Bound(Shortcut {
                    modifiers: ALT,
                    key: "KeyG".into(),
                }),
            }],
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                pending: false,
                selected_pane: Some("p3".into()),
                selected_popup: Some("u1".into()),
                columns: vec![
                    Column {
                        panes: vec![pane("p1"), pane("p2")],
                        expanded: "p2".into(),
                    },
                    Column {
                        panes: vec![Pane {
                            attention: Some(Attention {
                                state: AttentionState::NeedsInput,
                                record: Some(AttentionRecord {
                                    kind: Some(AttentionKind::Question),
                                    progress: None,
                                    app: "codex".into(),
                                    name: "eon-9a".into(),
                                    title: "t".into(),
                                    message: "m".into(),
                                    changed_at: 1,
                                    stale: false,
                                    others: 2,
                                }),
                            }),
                            ..pane("p3")
                        }],
                        expanded: "p3".into(),
                    },
                ],
                popups: vec![popup("u1", "git")],
                attention_rollup: Some(AttentionState::NeedsInput),
            }],
            codex_quota: Some(CodexQuota {
                state: CodexQuotaState::Fresh,
                observed_at: 100,
                windows: vec![QuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 42,
                    resets_at: Some(500),
                    scope: None,
                }],
            }),
            claude_quota: Some(ClaudeQuota {
                state: ClaudeQuotaState::Stale,
                observed_at: 90,
                windows: vec![
                    QuotaWindow {
                        duration_minutes: 10080,
                        remaining_percent: 7,
                        resets_at: None,
                        scope: None,
                    },
                    QuotaWindow {
                        duration_minutes: 10080,
                        remaining_percent: 60,
                        resets_at: None,
                        scope: Some("Fable".into()),
                    },
                ],
            }),
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: Some(QuotaFailure {
                at: 95,
                reason: QuotaFailureReason::Deadline,
            }),
            sidebar: Sidebar::Closed,
            attention_queue: Vec::new(),
            running: None,
            busy: None,
        });
        let failure = Response::Failure(Failure {
            checkpoint: None,
            code: "busy".into(),
            detail: "no".into(),
        });
        for (response, expected) in [
            (
                snapshot,
                concat!(
                    "454f4e5735008100db0100000100020002000100010000000200743100000041000080400100",
                    "03006769740300476974000404004b65794701000200743104002f746d700000010200703301",
                    "02007531030002007031030073703103002f7031010200703100000000020070320300737032",
                    "03002f703201020070320000000002007033030073703303002f7033010200703300000102ff",
                    "0500636f6465780600656f6e2d396101007401006d0100000000000000000200000100020075",
                    "310300676974030073753103002f75310000000000010100640000000000000001002c010000",
                    "2a01f4010000000000000001015a00000000000000020060270000070000602700003c000105",
                    "004661626c6500015f0000000000000001000001020073310200733101000200733101330070",
                    "732d303132333435363738396162636465663031323334353637383961626364656630303030",
                    "30303030303030303030303100000100010000000000230067312d3030303030303030303030",
                    "303030303030303030303030303030303030303031230067312d303030303030303030303030",
                    "3030303030303030303030303030303030303031230067312d30303030303030303030303030",
                    "303030303030303030303030303030303030310000000504004b6579490000",
                ),
            ),
            (failure, "454f4e57350082000b00000004006275737902006e6f00"),
            (
                Response::Text(TerminalText {
                    target: terminal_target(TargetId::Pane("p2".into()), "terminal-2"),
                    caller: None,
                    revision: 7,
                    screen: Screen::Alternate,
                    rows: 24,
                    columns: 80,
                    title: "t".into(),
                    directory: b"/".to_vec(),
                    omitted_rows: 0,
                    text: "a\nb".into(),
                }),
                concat!(
                    "454f4e573500860038000000",
                    // Workspace, tab, pane p2 and its terminal; no caller.
                    "020073310200743100020070320a007465726d696e616c2d3200",
                    // Revision, alternate screen, 24x80, title, directory,
                    // omitted rows, then the u32-length text.
                    "0700000000000000011800500001007401002f0000000003000000610a62",
                ),
            ),
            (
                Response::History(TerminalHistory {
                    target: terminal_target(TargetId::Pane("p2".into()), "terminal-2"),
                    caller: None,
                    revision: 7,
                    screen: Screen::Primary,
                    rows: 24,
                    columns: 80,
                    title: "t".into(),
                    directory: b"/".to_vec(),
                    omitted_lines: 2,
                    cut_bytes: 1,
                    text: "a\nb".into(),
                }),
                concat!(
                    "454f4e5735008d003c000000",
                    "020073310200743100020070320a007465726d696e616c2d3200",
                    // Revision, primary screen, 24x80, title, directory,
                    // omitted lines, cut bytes, then the u32-length text.
                    "0700000000000000001800500001007401002f",
                    "020000000100000003000000610a62",
                ),
            ),
            (
                Response::Sent(Sent {
                    target: terminal_target(TargetId::Pane("p2".into()), "terminal-2"),
                    caller: Some(terminal_target(TargetId::Popup("u1".into()), "terminal-3")),
                    bracketed: true,
                    enter_delay_ms: 300,
                }),
                concat!(
                    "454f4e573500870036000000020073310200743100020070320a007465726d696e616c2d32010200",
                    "73310200743101020075310a007465726d696e616c2d33012c01",
                ),
            ),
            (
                Response::Editing(Editing {
                    target: terminal_target(TargetId::Pane("p2".into()), "terminal-2"),
                    caller: None,
                    popup: terminal_target(TargetId::Popup("u1".into()), "terminal-3"),
                }),
                concat!(
                    "454f4e5735008e0033000000",
                    // Pane p2 and its terminal, no caller, then popup u1 and
                    // its terminal.
                    "020073310200743100020070320a007465726d696e616c2d3200",
                    "020073310200743101020075310a007465726d696e616c2d33",
                ),
            ),
            (
                Response::Ended(Ended {
                    generation: "g1-00000000000000000000000000000001".into(),
                }),
                "454f4e573500850025000000230067312d3030303030303030303030303030303030303030303030303030303030303031",
            ),
        ] {
            let bytes = encode_response(&response).unwrap();
            assert_eq!(hex(&bytes), expected, "{response:?}");
            assert_eq!(decode_response(&bytes).unwrap(), response);
        }

        let (response, expected) = (
            LifecycleResponse::Runtime(Runtime {
                terminal_inventory: vec![TerminalInventory {
                    terminal: "s1".into(),
                    run: "fixture-run".into(),
                    origin_build: None,
                    management_version: 8,
                    record_generation: 1,
                    orbs: None,
                    orbf: None,
                }],
                sessions: vec!["s1".into()],
                stop: availability(false, "busy"),
                ..runtime_fixture()
            }),
            concat!(
                "454f4e5735008300b6000000230067312d3030303030303030303030303030303030303030303030",
                "3030303030303030310500302e392e30350002006f6b010002007331010500726561647900040062",
                "7573790000000000000000000000230067312d303030303030303030303030303030303030303030",
                "3030303030303030303031230067312d303030303030303030303030303030303030303030303030",
                "30303030303030310100020073310b00666978747572652d72756e00080001000000",
            ),
        );
        let bytes = encode_lifecycle_response(&response).unwrap();
        assert_eq!(hex(&bytes), expected, "{response:?}");
        assert_eq!(decode_lifecycle_response(&bytes).unwrap(), response);
        let LifecycleResponse::Runtime(mut runtime) = response else {
            unreachable!()
        };
        runtime.component_report = "r".repeat(32 * 1024);
        runtime.venus = Some(format!("/nix/store/{}", "v".repeat(200)));
        let response = LifecycleResponse::Runtime(runtime.clone());
        round_trip(
            &response,
            encode_lifecycle_response,
            decode_lifecycle_response,
        );
        runtime.component_report.push('r');
        let oversized = LifecycleResponse::Runtime(runtime.clone());
        assert_eq!(
            encode_lifecycle_response(&oversized).map_err(field),
            Err("component report")
        );
        runtime.component_report.pop();
        runtime.venus = Some("v".repeat(MAX_DIRECTORY_BYTES + 1));
        assert!(encode_lifecycle_response(&LifecycleResponse::Runtime(runtime)).is_err());
    }

    fn attention_queue_snapshot() -> Snapshot {
        let attention = Attention {
            state: AttentionState::NeedsInput,
            record: Some(AttentionRecord {
                kind: Some(AttentionKind::Permission),
                progress: Some(40),
                app: String::new(),
                name: String::new(),
                title: String::new(),
                message: String::new(),
                changed_at: 1,
                stale: false,
                others: 0,
            }),
        };
        Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some("ps-0123456789abcdef0123456789abcdef0000000000000001".into()),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: Some(AttentionState::NeedsInput),
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 0.0,
                vertical_margin: 0.0,
            },
            entries: Vec::new(),
            tabs: vec![Tab {
                inert: false,
                id: "t1".into(),
                directory: b"/".to_vec(),
                pending: false,
                selected_pane: Some("p1".into()),
                selected_popup: None,
                columns: vec![Column {
                    panes: vec![Pane {
                        attention: Some(attention.clone()),
                        ..pane("p1")
                    }],
                    expanded: "p1".into(),
                }],
                popups: Vec::new(),
                attention_rollup: Some(AttentionState::NeedsInput),
            }],
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            sidebar: Sidebar::Off,
            attention_queue: vec![QueueEntry {
                workspace: "s1".into(),
                tab: "t1".into(),
                target: "p1".into(),
                attention,
            }],
            running: None,
            busy: None,
        }
    }

    #[test]
    fn attention_queue_keeps_its_wire_bytes() {
        let snapshot = Response::Snapshot(attention_queue_snapshot());
        let bytes = encode_response(&snapshot).unwrap();
        assert_eq!(
            hex(&bytes),
            concat!(
                "454f4e57350081004a0100000100010001000000020074310000000000000000000001000200",
                "743101002f0000010200703100010002007031030073703103002f7031010200703100000101",
                "2800000000000000000100000000000000000000000000010000000000000202007331020073",
                "3101000200733101330070732d30313233343536373839616263646566303132333435363738",
                "3961626364656630303030303030303030303030303031000001000100010002007331020074",
                "3102007031010128000000000000000001000000000000000000000000230067312d30303030",
                "30303030303030303030303030303030303030303030303030303031230067312d3030303030",
                "303030303030303030303030303030303030303030303030303031230067312d303030303030",
                "30303030303030303030303030303030303030303030303030310000000504004b6579490000",
            ),
        );
        assert_eq!(decode_response(&bytes).unwrap(), snapshot);
    }

    #[test]
    fn running_windows_keep_their_wire_bytes() {
        let mut snapshot = attention_queue_snapshot();
        snapshot.running = Some(RunningWindows {
            this: WindowEntry {
                created_build: Some("g1-00000000000000000000000000000001".into()),
                active_build: Some("g1-00000000000000000000000000000001".into()),
                window: Some("w-1234abcd".into()),
                generation: "g1-00000000000000000000000000000001".into(),
                name: Some("here".into()),
                started_at: Some(42),
                live_terminals: Some(3),
                state: WindowState::Live,
            },
            others: Some(vec![WindowEntry {
                created_build: None,
                active_build: None,
                window: None,
                generation: "g1-00000000000000000000000000000002".into(),
                name: None,
                started_at: None,
                live_terminals: None,
                state: WindowState::Incompatible,
            }]),
            omitted: 7,
        });
        let response = Response::Snapshot(snapshot);
        let bytes = encode_response(&response).unwrap();
        assert_eq!(
            hex(&bytes),
            concat!(
                "454f4e57350081000b0200000100010001000000020074310000000000000000000001000200",
                "743101002f0000010200703100010002007031030073703103002f7031010200703100000101",
                "2800000000000000000100000000000000000000000000010000000000000202007331020073",
                "3101000200733101330070732d30313233343536373839616263646566303132333435363738",
                "3961626364656630303030303030303030303030303031000001000100010002007331020074",
                "31020070310101280000000000000000010000000000000000000001010a00772d3132333461",
                "626364230067312d303030303030303030303030303030303030303030303030303030303030",
                "303101040068657265012a000000000000000103000001230067312d30303030303030303030",
                "30303030303030303030303030303030303030303031230067312d3030303030303030303030",
                "30303030303030303030303030303030303030303101010000230067312d3030303030303030",
                "3030303030303030303030303030303030303030303030320000000100070000230067312d30",
                "30303030303030303030303030303030303030303030303030303030303031230067312d3030",
                "303030303030303030303030303030303030303030303030303030303031230067312d303030",
                "30303030303030303030303030303030303030303030303030303030310000000504004b6579",
                "490000",
            )
        );
        assert_eq!(decode_response(&bytes).unwrap(), response);
    }

    #[test]
    fn busy_terminals_keep_their_wire_bytes() {
        let busy = BusyTerminals {
            terminals: vec![
                BusyTerminal {
                    target: terminal_target(TargetId::Pane("p2".into()), "s2"),
                    name: "p2  vim".into(),
                },
                BusyTerminal {
                    target: terminal_target(TargetId::Popup("u1".into()), "s3"),
                    name: "Agent".into(),
                },
            ],
            omitted: 0,
        };
        let busy_bytes = concat!(
            // Present, two terminals: workspace, tab, pane or popup, terminal,
            // name; then none omitted.
            "010200",
            "020073310200743100020070320200733207007032202076696d",
            "020073310200743101020075310200733305004167656e74",
            "0000",
        );
        let mut snapshot = attention_queue_snapshot();
        snapshot.busy = Some(busy.clone());
        let response = Response::Snapshot(snapshot.clone());
        let bytes = encode_response(&response).unwrap();
        snapshot.busy = None;
        let without = hex(&encode_response(&Response::Snapshot(snapshot)).unwrap());
        // Identity, absent focus and window key settings follow the busy list.
        let identity_at = without.len() - 2 * (111 + 1 + 9 + 2);
        assert_eq!(
            &hex(&bytes)[24..],
            format!(
                "{}{busy_bytes}{}",
                &without[24..identity_at - 2],
                &without[identity_at..]
            )
        );
        assert_eq!(decode_response(&bytes).unwrap(), response);

        let runtime = LifecycleResponse::Runtime(Runtime {
            busy: Some(busy),
            ..runtime_fixture()
        });
        let bytes = encode_lifecycle_response(&runtime).unwrap();
        assert_eq!(
            hex(&bytes),
            concat!(
                "454f4e5735008300d1000000230067312d3030303030303030303030303030303030303030303030",
                "3030303030303030310500302e392e30350002006f6b000001050072656164790105007265616479",
                "000000000000000000",
            )
            .to_owned()
                + busy_bytes
                + "00"
                + "230067312d3030303030303030303030303030303030303030303030303030303030303031230067312d30303030303030303030303030303030303030303030303030303030303030310000"
        );
        assert_eq!(decode_lifecycle_response(&bytes).unwrap(), runtime);
    }

    #[test]
    fn frames_reject_other_versions_and_malformed_headers() {
        let request = encode_request(&request_fixture(
            "r1",
            Action::Workspace(WorkspaceAction::Inspect),
        ))
        .unwrap();
        let edit = |offset: usize, bytes: &[u8]| {
            let mut message = request.clone();
            message[offset..offset + bytes.len()].copy_from_slice(bytes);
            message
        };
        for (message, error) in [
            (edit(0, b"EONX"), Error::InvalidMagic),
            (
                edit(4, &12_u16.to_le_bytes()),
                Error::UnsupportedVersion { version: 12 },
            ),
            (
                edit(4, &48_u16.to_le_bytes()),
                Error::UnsupportedVersion { version: 48 },
            ),
            (edit(6, &[SNAPSHOT]), Error::InvalidKind { value: SNAPSHOT }),
            (edit(7, &[1]), Error::InvalidFlags { value: 1 }),
            (
                edit(8, &u32::MAX.to_le_bytes()),
                Error::MessageTooLarge {
                    size: HEADER_BYTES + u32::MAX as usize,
                    maximum: MAX_MESSAGE_BYTES,
                },
            ),
            (
                vec![0; MAX_MESSAGE_BYTES + 1],
                Error::MessageTooLarge {
                    size: MAX_MESSAGE_BYTES + 1,
                    maximum: MAX_MESSAGE_BYTES,
                },
            ),
        ] {
            assert_eq!(decode_request(&message), Err(error));
        }
        for end in 0..request.len() {
            assert_eq!(decode_request(&request[..end]), Err(Error::Truncated));
        }
        assert_eq!(declared_message_len(&request), Ok(request.len()));
        assert_eq!(
            declared_message_len(&request[..HEADER_BYTES - 1]),
            Err(Error::Truncated)
        );

        let mut trailing = request;
        trailing.extend([0, 0]);
        let extra = Error::TrailingBytes { count: 2 };
        assert_eq!(unframe(&trailing), Err(extra.clone()));
        fix_payload_length(&mut trailing);
        assert_eq!(decode_request(&trailing), Err(extra));

        let empty = frame(REQUEST, Vec::new()).unwrap();
        assert_eq!(declared_message_len(&empty), Ok(12));
        assert_eq!(unframe(&empty), Ok((REQUEST, &[][..])));

        const REGULAR_LIMIT: usize = 2 * 1024 * 1024;
        let full = frame(REQUEST, vec![0; REGULAR_LIMIT - 12]).unwrap();
        assert_eq!(declared_message_len(&full), Ok(REGULAR_LIMIT));
        assert_eq!(unframe(&full).unwrap().1.len(), REGULAR_LIMIT - 12);

        // Workspace and lifecycle replies share only the failure kind.
        let state = encode_response(&Response::Snapshot(snapshot())).unwrap();
        assert_eq!(
            decode_lifecycle_response(&state),
            Err(Error::InvalidKind { value: SNAPSHOT })
        );
        let ended = encode_response(&Response::Ended(Ended {
            generation: "g1-00000000000000000000000000000001".into(),
        }))
        .unwrap();
        assert_eq!(
            decode_lifecycle_response(&ended),
            Err(Error::InvalidKind { value: ENDED })
        );
        let failure = Failure {
            checkpoint: None,
            code: "busy".into(),
            detail: "no".into(),
        };
        let bytes = encode_response(&Response::Failure(failure.clone())).unwrap();
        assert_eq!(
            decode_lifecycle_response(&bytes),
            Ok(LifecycleResponse::Failure(failure))
        );
    }

    #[test]
    fn show_requests_require_an_absent_instance() {
        let payload = [
            2, 0, b'r', b'1', 0, 19, 2, 0, b't', b'1', 3, 0, b'g', b'i', b't', 0, 2,
        ];
        let bytes = frame(REQUEST, payload.to_vec()).unwrap();
        let mut request = decode_request(&bytes).unwrap();
        assert_eq!(encode_request(&request).unwrap(), bytes);
        let Action::InvokePopup {
            expected_instance, ..
        } = &mut request.action
        else {
            panic!("Show is a popup invocation");
        };
        *expected_instance = Some("u1".into());
        let invalid = Error::InvalidValue {
            field: "show instance",
        };
        assert_eq!(encode_request(&request), Err(invalid.clone()));
        let mut live = payload.to_vec();
        live.splice(15..16, [1, 2, 0, b'u', b'1']);
        assert_eq!(decode_request(&frame(REQUEST, live).unwrap()), Err(invalid));
        for (offset, field) in [(8, "tab id"), (12, "entry id")] {
            let mut bad = payload;
            bad[offset] = b' ';
            assert_eq!(
                decode_request(&frame(REQUEST, bad.to_vec()).unwrap()),
                Err(Error::InvalidValue { field })
            );
        }
        for value in [3, u8::MAX] {
            let mut bad = payload;
            bad[16] = value;
            assert_eq!(
                decode_request(&frame(REQUEST, bad.to_vec()).unwrap()),
                Err(Error::InvalidTag {
                    field: "popup intent",
                    value
                })
            );
        }
        for length in 0..payload.len() {
            assert!(decode_request(&frame(REQUEST, payload[..length].to_vec()).unwrap()).is_err());
        }
        let mut trailing = payload.to_vec();
        trailing.push(0);
        assert_eq!(
            decode_request(&frame(REQUEST, trailing).unwrap()),
            Err(Error::TrailingBytes { count: 1 })
        );
    }

    #[test]
    fn typed_request_targets_reject_wrong_kinds_on_both_sides() {
        type WrongKindCase = (fn(&str) -> Action, &'static str, u8);
        let cases: [WrongKindCase; 7] = [
            (
                |id| {
                    Action::Workspace(WorkspaceAction::SwitchWorkspace {
                        workspace: WorkspaceTarget::PersistentId(id.into()),
                    })
                },
                "ps-0123456789abcdef0123456789abcdef0123456789abcdef",
                b'w',
            ),
            (
                |id| Action::Workspace(WorkspaceAction::CloseTab { tab: id.into() }),
                "t1",
                b'p',
            ),
            (|id| Action::ClosePane { pane: id.into() }, "p1", b't'),
            (
                |id| {
                    Action::DismissPopup(PopupTarget {
                        tab: "t7".into(),
                        instance: id.into(),
                    })
                },
                "u1",
                b'p',
            ),
            (
                |id| Action::Workspace(WorkspaceAction::FocusId(id.into())),
                "p2",
                b's',
            ),
            (
                |id| Action::CloseColumn {
                    pane: "p7".into(),
                    consent: Some(CloseConsent {
                        generation: id.into(),
                        runs: vec!["run-1".into()],
                        end: CloseEnd::Column,
                    }),
                },
                "g1-0123456789abcdef0123456789abcdef",
                b'w',
            ),
            (
                |id| Action::Subscribe {
                    filter: Filter {
                        tabs: vec![id.into()],
                        ..Filter::default()
                    },
                    after: None,
                },
                "t2",
                b'u',
            ),
        ];
        for (action, valid, replacement) in cases {
            let request = |id| request_fixture("request", action(id));
            let mut bytes = encode_request(&request(valid)).unwrap();
            let at = bytes
                .windows(valid.len())
                .position(|part| part == valid.as_bytes())
                .unwrap();
            bytes[at] = replacement;
            let malformed = String::from_utf8(bytes[at..at + valid.len()].to_vec()).unwrap();
            assert!(
                encode_request(&request(&malformed)).is_err(),
                "{valid} -> {malformed}"
            );
            assert!(decode_request(&bytes).is_err(), "{valid} -> {malformed}");
        }
        let mut bytes = encode_request(&request_fixture(
            "request",
            Action::Workspace(WorkspaceAction::Inspect),
        ))
        .unwrap();
        bytes[4..6].copy_from_slice(&51u16.to_le_bytes());
        assert!(decode_request(&bytes).is_err());
    }

    #[test]
    fn requests_keep_their_tags_and_reject_malformed_actions() {
        let frame_action = |id: &str, action: &[u8]| {
            let mut payload = Encoder::default();
            payload.string(id);
            payload.byte(0);
            payload.bytes.extend_from_slice(action);
            frame(REQUEST, payload.bytes).unwrap()
        };
        let w = Action::Workspace;
        let target = |instance: &str| PopupTarget {
            tab: "t1".into(),
            instance: instance.into(),
        };
        let invoke = |entry: &str, intent| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: None,
            intent,
        };

        let valid: [(Action, &[u8]); 20] = [
            (w(WorkspaceAction::Inspect), &[0]),
            (w(WorkspaceAction::CreateTab), &[1]),
            (
                Action::CreatePane {
                    tab: None,
                    argv: vec![],
                    focus: false,
                },
                &[27, 0, 0, 0, 0],
            ),
            (
                Action::CreatePane {
                    tab: Some("t3".into()),
                    argv: vec![],
                    focus: true,
                },
                &[27, 1, 1, 2, 0, b't', b'3', 0, 0],
            ),
            (
                w(WorkspaceAction::FocusId("p1".into())),
                &[3, 2, 0, b'p', b'1'],
            ),
            (w(WorkspaceAction::Focus(Direction::Left)), &[4]),
            (w(WorkspaceAction::Focus(Direction::Right)), &[5]),
            (w(WorkspaceAction::Focus(Direction::Up)), &[6]),
            (w(WorkspaceAction::Focus(Direction::Down)), &[7]),
            (w(WorkspaceAction::InspectRuntime), &[8]),
            (w(WorkspaceAction::Present { workspace: false }), &[10, 0]),
            (w(WorkspaceAction::Present { workspace: true }), &[10, 1]),
            (w(WorkspaceAction::InspectPresentation), &[11]),
            (w(WorkspaceAction::Move(Direction::Left)), &[14]),
            (w(WorkspaceAction::Move(Direction::Right)), &[15]),
            (w(WorkspaceAction::Move(Direction::Up)), &[16]),
            (w(WorkspaceAction::Move(Direction::Down)), &[17]),
            (
                invoke("git", InvokeIntent::Toggle),
                &[19, 2, 0, b't', b'1', 3, 0, b'g', b'i', b't', 0, 0],
            ),
            (
                Action::DismissPopup(target("u1")),
                &[20, 2, 0, b't', b'1', 2, 0, b'u', b'1'],
            ),
            (Action::MovePaneSideways(Side::Left), &[24]),
        ];
        for (action, bytes) in valid {
            let request = Request {
                id: "r1".into(),
                caller: None,
                action,
            };
            let bytes = frame_action("r1", bytes);
            assert_eq!(encode_request(&request).unwrap(), bytes, "{request:?}");
            assert_eq!(decode_request(&bytes).unwrap(), request);
        }

        // Neither side accepts what the other would reject.
        let invalid: [(&str, Action, &[u8], &str); 17] = [
            ("r 1", w(WorkspaceAction::Inspect), &[0], "request id"),
            (
                "r1",
                w(WorkspaceAction::FocusId(String::new())),
                &[3, 0, 0],
                "focus id",
            ),
            (
                "r1",
                w(WorkspaceAction::FocusId("x".repeat(MAX_ID_BYTES + 1))),
                &[3, MAX_ID_BYTES as u8 + 1, 0],
                "focus id",
            ),
            (
                "r1",
                w(WorkspaceAction::SetTabDirectory {
                    tab: String::new(),
                    directory: b"/".to_vec(),
                }),
                &[12, 0, 0, 1, 0, b'/'],
                "tab id",
            ),
            (
                "r1",
                w(WorkspaceAction::SetTabDirectory {
                    tab: "t1".into(),
                    directory: vec![],
                }),
                &[12, 2, 0, b't', b'1', 0, 0],
                "directory",
            ),
            (
                "r1",
                w(WorkspaceAction::CloseTab { tab: String::new() }),
                &[18, 0, 0],
                "tab id",
            ),
            (
                "r1",
                invoke("", InvokeIntent::Toggle),
                &[19, 2, 0, b't', b'1', 0, 0, 0, 0],
                "entry id",
            ),
            (
                "r1",
                Action::DismissPopup(target("u 1")),
                &[20, 2, 0, b't', b'1', 3, 0, b'u', b' ', b'1'],
                "popup id",
            ),
            (
                "r1",
                Action::ClosePane {
                    pane: String::new(),
                },
                &[23, 0, 0],
                "pane id",
            ),
            (
                "r1",
                Action::ClosePane { pane: "p 2".into() },
                &[23, 3, 0, b'p', b' ', b'2'],
                "pane id",
            ),
            (
                "r1",
                Action::Edit {
                    file: b"a".to_vec(),
                },
                &[26, 1, 0, b'a'],
                "file",
            ),
            (
                "r1",
                Action::Edit {
                    file: b"/a\0".to_vec(),
                },
                &[26, 3, 0, b'/', b'a', 0],
                "file",
            ),
            (
                "r1",
                Action::CreatePane {
                    tab: Some("t 3".into()),
                    argv: Vec::new(),
                    focus: true,
                },
                &[27, 1, 1, 3, 0, b't', b' ', b'3', 0, 0],
                "tab id",
            ),
            (
                "r1",
                Action::CreatePane {
                    tab: None,
                    argv: vec![Vec::new()],
                    focus: true,
                },
                &[27, 1, 0, 1, 0, 0, 0],
                "command",
            ),
            (
                "r1",
                Action::CreatePane {
                    tab: None,
                    argv: vec![b"hx".to_vec(), b"a\0".to_vec()],
                    focus: true,
                },
                &[27, 1, 0, 2, 0, 2, 0, b'h', b'x', 2, 0, b'a', 0],
                "command argument",
            ),
            (
                "r1",
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: vec![vec![]],
                    focus: true,
                },
                &[37, 1, 0, b'/', 1, 0, 0, 0, 1],
                "command",
            ),
            (
                "r1",
                Action::LaunchTab {
                    directory: b"/".to_vec(),
                    argv: vec![b"a\0".to_vec()],
                    focus: false,
                },
                &[37, 1, 0, b'/', 1, 0, 2, 0, b'a', 0, 0],
                "command argument",
            ),
        ];
        for (id, action, bytes, expected) in invalid {
            let request = Request {
                id: id.into(),
                caller: None,
                action,
            };
            let encoded = encode_request(&request).unwrap_err();
            assert_eq!(field(encoded), expected, "{request:?}");
            let decoded = decode_request(&frame_action(id, bytes)).unwrap_err();
            assert_eq!(field(decoded), expected, "{request:?}");
        }

        let decode_only: [(&[u8], Error); 16] = [
            // The retired picker opcode.
            (
                &[13],
                Error::InvalidTag {
                    field: "action",
                    value: 13,
                },
            ),
            // v30's CommitDirectory: a pick is SetTabDirectory (EON-C18).
            (
                &[
                    21, 2, 0, b't', b'1', 2, 0, b'u', b'1', 4, 0, b'/', b't', b'm', b'p',
                ],
                Error::InvalidTag {
                    field: "action",
                    value: 21,
                },
            ),
            (&[43], Error::Truncated),
            (&[INPUT_LOCK], Error::Truncated),
            (
                &[INPUT_LOCK, 3],
                Error::InvalidTag {
                    field: "input lock operation",
                    value: 3,
                },
            ),
            (
                &[37, 1, 0, b'/', 1, 1],
                Error::InvalidSnapshot { field: "command" },
            ),
            (
                &[37, 1, 0, b'/', 1, 0, 1, 128],
                Error::FieldTooLong {
                    field: "command argument",
                    length: MAX_COMMAND_ARGUMENT_BYTES + 1,
                },
            ),
            (
                &[37, 1, 0, b'/', 0, 0, 2],
                Error::InvalidValue { field: "tab focus" },
            ),
            (
                &[29, 2, 0, b't', b'1', 0, 0],
                Error::InvalidValue {
                    field: "attention target",
                },
            ),
            (
                &[10, 2],
                Error::InvalidValue {
                    field: "presentation mode",
                },
            ),
            // v47 carries both pane creations on tag 27; tag 2 is retired.
            (
                &[2, 1],
                Error::InvalidTag {
                    field: "action",
                    value: 2,
                },
            ),
            (&[27, 1, 2], Error::InvalidValue { field: "tab id" }),
            (
                &[27, 2, 0, 1, 0, 1, 0, b'a'],
                Error::InvalidValue {
                    field: "pane focus",
                },
            ),
            (
                &[19, 2, 0, b't', b'1', 3, 0, b'g', b'i', b't', 2],
                Error::InvalidValue {
                    field: "expected instance",
                },
            ),
            (
                &[19, 2, 0, b't', b'1', 3, 0, b'g', b'i', b't', 0, 3],
                Error::InvalidTag {
                    field: "popup intent",
                    value: 3,
                },
            ),
            (&[0, 0], Error::TrailingBytes { count: 1 }),
        ];
        for (bytes, error) in decode_only {
            assert_eq!(decode_request(&frame_action("r1", bytes)), Err(error));
        }
    }

    #[test]
    fn popup_actions_target_the_observed_instance() {
        let target = |tab: &str, instance: &str| PopupTarget {
            tab: tab.into(),
            instance: instance.into(),
        };
        let invoke = |entry: &str, expected: Option<&str>, intent| Action::InvokePopup {
            tab: "t1".into(),
            entry: entry.into(),
            expected_instance: expected.map(Into::into),
            intent,
        };
        let mut state = snapshot();
        let observed = [
            invoke("agent", Some("u1"), InvokeIntent::Toggle),
            invoke("agent", Some("u1"), InvokeIntent::Focus),
            Action::DismissPopup(target("t1", "u1")),
            Action::DismissPopup(target("t2", "u2")),
        ];
        for action in &observed {
            assert_eq!(check_popup_action(&state, action), Ok(()), "{action:?}");
        }

        // A replacement has a fresh id, so requests aimed at the old instance fail.
        state.tabs[0].popups[0] = popup("u5", "agent");
        state.tabs[1].popups[0] = popup("u6", FILES_ENTRY);
        state.tabs[1].selected_popup = Some("u6".into());
        for action in &observed {
            assert!(check_popup_action(&state, action).is_err(), "{action:?}");
        }

        let checks = |state: &Snapshot, cases: &[(Action, bool)]| {
            for (action, valid) in cases {
                let result = check_popup_action(state, action);
                assert_eq!(result.is_ok(), *valid, "{action:?}: {result:?}");
            }
        };
        checks(
            &state,
            &[
                (invoke(PROJECT_ENTRY, None, InvokeIntent::Toggle), true),
                (invoke(FILES_ENTRY, None, InvokeIntent::Toggle), true),
                (invoke(PROJECT_ENTRY, None, InvokeIntent::Show), true),
                (invoke(FILES_ENTRY, None, InvokeIntent::Show), true),
                (invoke("agent", None, InvokeIntent::Toggle), false),
                (invoke("missing", None, InvokeIntent::Toggle), false),
                (Action::DismissPopup(target("t2", "u6")), true),
                (Action::DismissPopup(target("t3", "u3")), true),
                (Action::DismissPopup(target("t1", "u3")), false),
            ],
        );
        // Project and Files both observe the tab's one Files pair.
        state.tabs[0].popups.push(popup("u7", FILES_ENTRY));
        checks(
            &state,
            &[
                (invoke(PROJECT_ENTRY, None, InvokeIntent::Toggle), false),
                (invoke(FILES_ENTRY, None, InvokeIntent::Toggle), false),
                (invoke(PROJECT_ENTRY, None, InvokeIntent::Show), false),
                (invoke(FILES_ENTRY, None, InvokeIntent::Show), false),
                (
                    invoke(PROJECT_ENTRY, Some("u7"), InvokeIntent::Toggle),
                    true,
                ),
                (invoke(FILES_ENTRY, Some("u7"), InvokeIntent::Focus), true),
            ],
        );
    }

    #[test]
    fn attention_queue_round_trips_and_rejects_invalid_entries_on_both_sides() {
        let mut state = snapshot();
        state.workspaces.push(WorkspaceInfo {
            id: "s2".into(),
            persistent_id: Some("ps-0123456789abcdef0123456789abcdef0000000000000002".into()),
            registration_error: None,
            name: None,
            tab_count: 1,
            attention: None,
            recency: 1,
        });
        state.attention_queue = [
            AttentionState::NeedsInput,
            AttentionState::Error,
            AttentionState::Finished,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, class)| QueueEntry {
            workspace: if index == 0 { "s2" } else { "s1" }.into(),
            tab: "t1".into(),
            target: "p2".into(),
            attention: attention(class).unwrap(),
        })
        .collect();
        let response = Response::Snapshot(state.clone());
        let bytes = round_trip(&response, encode_response, decode_response);
        assert_eq!(forge(&state), bytes);
        let invalid: &[fn(&mut QueueEntry)] = &[
            |entry| entry.attention.state = AttentionState::Working,
            |entry| entry.attention.state = AttentionState::Idle,
            |entry| entry.attention.state = AttentionState::Background,
            |entry| {
                entry.attention = Attention {
                    state: AttentionState::Unavailable,
                    record: None,
                }
            },
            |entry| entry.attention.record = None,
            |entry| entry.workspace = "s3".into(),
            |entry| entry.workspace.clear(),
            |entry| entry.tab = "bad id".into(),
            |entry| entry.target.clear(),
            |entry| entry.workspace = "w".repeat(MAX_ID_BYTES + 1),
            |entry| entry.tab = "t".repeat(MAX_ID_BYTES + 1),
            |entry| entry.target = "p".repeat(MAX_ID_BYTES + 1),
            |entry| entry.attention.record.as_mut().unwrap().progress = Some(101),
        ];
        for change in invalid {
            let mut bad = state.clone();
            change(&mut bad.attention_queue[0]);
            assert!(
                encode_response(&Response::Snapshot(bad.clone())).is_err(),
                "{bad:?}"
            );
            assert!(decode_response(&forge(&bad)).is_err(), "{bad:?}");
        }
        state.attention_queue = vec![state.attention_queue[0].clone(); MAX_SESSIONS + 1];
        assert_snapshot_rejected(&state);

        // A queue entry is mandatory attention, so its absent wire tag is invalid.
        let mut empty = snapshot();
        empty.attention_queue.push(QueueEntry {
            workspace: "s1".into(),
            tab: "t1".into(),
            target: "p2".into(),
            attention: Attention {
                state: AttentionState::Unavailable,
                record: None,
            },
        });
        let mut bytes = forge(&empty);
        let mut queue = Encoder::default();
        encode_attention_queue(&mut queue, &empty.attention_queue);
        let start = bytes
            .windows(queue.bytes.len())
            .position(|part| part == queue.bytes)
            .unwrap();
        bytes[start + queue.bytes.len() - 1] = 0;
        assert!(decode_response(&bytes).is_err());
    }

    #[test]
    fn popup_counts_use_the_remaining_tab_session_budget() {
        let mut encoder = Encoder::default();
        encode_wire_tab(&mut encoder, &snapshot().tabs[0]);
        let error = Error::InvalidSnapshot { field: "sessions" };
        // This tab adds three panes and one popup to the session count.
        for (mut sessions, expected) in [(252, Ok(256)), (253, Err(error))] {
            let result = decode_wire_tab(&mut Decoder::new(&encoder.bytes), &mut sessions);
            assert_eq!(result.map(|_| sessions), expected);
        }
    }

    #[test]
    fn snapshots_reject_broken_ownership_on_both_sides() {
        let state = snapshot();
        let bytes = encode_response(&Response::Snapshot(state.clone())).unwrap();
        assert_eq!(forge(&state), bytes);

        let valid: [fn(&mut Snapshot); 12] = [
            |_| {},
            |s| s.sidebar = Sidebar::Off,
            // An entry may be keyless, or overridden by another listed entry.
            |s| s.entries[0].shortcut = PopupKey::Unbound,
            |s| s.entries[0].shortcut = overridden("KeyL", "agent"),
            // The states, kinds and visibility the fixture leaves out.
            |s| {
                s.sidebar = Sidebar::Open;
                working_attention(s).state = AttentionState::Error;
                asking(s).kind = Some(AttentionKind::Auth);
            },
            |s| {
                working_attention(s).state = AttentionState::Idle;
                asking(s).kind = Some(AttentionKind::Permission);
            },
            |s| working_attention(s).state = AttentionState::Background,
            |s| {
                s.codex_quota = None;
                s.claude_quota = None;
            },
            |s| {
                let quota = s.codex_quota.as_mut().unwrap();
                quota.state = CodexQuotaState::Blocked;
                quota.windows.clear();
            },
            |s| {
                let quota = s.codex_quota.as_mut().unwrap();
                quota.state = CodexQuotaState::Unknown;
                quota.windows.clear();
            },
            |s| {
                s.codex_quota.as_mut().unwrap().state = CodexQuotaState::Stale;
                s.claude_quota.as_mut().unwrap().state = ClaudeQuotaState::Stale;
            },
            // A reading of scoped windows alone, the longest scope, and every failure reason.
            |s| {
                s.claude_quota.as_mut().unwrap().windows.drain(..2);
                s.claude_quota.as_mut().unwrap().windows[0].scope =
                    Some("x".repeat(MAX_QUOTA_SCOPE_BYTES));
            },
        ];
        for change in valid {
            let mut candidate = snapshot();
            change(&mut candidate);
            let response = Response::Snapshot(candidate);
            round_trip(&response, encode_response, decode_response);
        }
        for reason in [
            QuotaFailureReason::Start,
            QuotaFailureReason::Deadline,
            QuotaFailureReason::OutputLimit,
            QuotaFailureReason::ExitStatus,
            QuotaFailureReason::Malformed,
            QuotaFailureReason::ProviderError,
            QuotaFailureReason::Estimated,
            QuotaFailureReason::ObservationTime,
            QuotaFailureReason::InvalidWindow,
        ] {
            let mut candidate = snapshot();
            candidate.codex_quota_failure = Some(QuotaFailure { at: 1, reason });
            let response = Response::Snapshot(candidate);
            round_trip(&response, encode_response, decode_response);
        }

        fn codex(s: &mut Snapshot) -> &mut CodexQuota {
            s.codex_quota.as_mut().unwrap()
        }
        fn claude(s: &mut Snapshot) -> &mut ClaudeQuota {
            s.claude_quota.as_mut().unwrap()
        }
        /// p3's working attention.
        fn working_attention(s: &mut Snapshot) -> &mut Attention {
            s.tabs[0].columns[1].panes[0].attention.as_mut().unwrap()
        }
        /// p3's working record.
        fn working(s: &mut Snapshot) -> &mut AttentionRecord {
            working_attention(s).record.as_mut().unwrap()
        }
        /// p2's needs-input record.
        fn asking(s: &mut Snapshot) -> &mut AttentionRecord {
            let pane = &mut s.tabs[0].columns[0].panes[1];
            pane.attention.as_mut().unwrap().record.as_mut().unwrap()
        }
        fn bound(s: &mut Snapshot, entry: usize) -> &mut Shortcut {
            match &mut s.entries[entry].shortcut {
                PopupKey::Bound(shortcut) => shortcut,
                key => panic!("{key:?}"),
            }
        }
        fn overridden(key: &str, by: &str) -> PopupKey {
            PopupKey::Overridden {
                default: Shortcut {
                    modifiers: ALT | SHIFT,
                    key: key.into(),
                },
                by: by.into(),
            }
        }
        type Change = fn(&mut Snapshot);
        let invalid: [(&str, &[Change]); 29] = [
            // Every tab, pane and popup owns its identity, session and endpoint.
            (
                "surface identity",
                &[
                    |s| {
                        s.tabs[3].popups[0].id = "u2".into();
                        s.tabs[3].selected_popup = Some("u2".into());
                    },
                    |s| s.tabs[0].popups[0].session = "sp1".into(),
                    |s| s.tabs[0].popups[0].endpoint = b"/p1".to_vec(),
                    |s| s.tabs[3].popups[0].endpoint = b"/u2".to_vec(),
                ],
            ),
            ("tab id", &[|s| s.tabs[2].id = "t1".into()]),
            (
                "popup entry",
                &[
                    |s| s.tabs[0].popups.push(popup("u5", "agent")),
                    |s| s.tabs[0].popups[0].entry = "missing".into(),
                ],
            ),
            (
                "selected popup",
                &[|s| s.tabs[0].selected_popup = Some("u3".into())],
            ),
            (
                "selected pane",
                &[
                    |s| s.tabs[0].selected_pane = Some("u1".into()),
                    |s| s.tabs[0].selected_pane = None,
                    |s| s.tabs[2].selected_pane = Some("p1".into()),
                    // The focus is an expanded pane.
                    |s| s.tabs[0].selected_pane = Some("p1".into()),
                ],
            ),
            ("empty tab", &[|s| s.tabs[2].popups.clear()]),
            ("active tab", &[|s| s.active_tab = "t5".into()]),
            // A pending tab holds exactly one selected Files pair.
            (
                "pending tab",
                &[
                    |s| s.tabs[0].pending = true,
                    |s| s.tabs[1].selected_popup = None,
                    |s| s.tabs[1].popups[0].entry = "agent".into(),
                ],
            ),
            // Project never has a popup of its own.
            (
                "popup entry",
                &[|s| s.tabs[0].popups[0].entry = PROJECT_ENTRY.into()],
            ),
            // Bound shortcuts are unique, and an overriding entry is another
            // listed one bound to the overridden default.
            (
                "entries",
                &[
                    |s| s.entries[1].id = PROJECT_ENTRY.into(),
                    |s| bound(s, 1).key = "KeyZ".into(),
                    |s| s.entries[0].shortcut = overridden("KeyL", "missing"),
                    |s| s.entries[1].shortcut = overridden("KeyL", "agent"),
                    |s| s.entries[0].shortcut = overridden("KeyZ", "agent"),
                ],
            ),
            (
                "shortcut",
                &[
                    |s| bound(s, 0).modifiers = 128,
                    |s| bound(s, 0).key = "keyz".into(),
                    |s| s.entries[0].shortcut = overridden("keyl", "agent"),
                ],
            ),
            (
                "entry id",
                &[
                    |s| s.entries[0].id = "x".repeat(MAX_ENTRY_ID_BYTES + 1),
                    |s| {
                        let by = "x".repeat(MAX_ENTRY_ID_BYTES + 1);
                        s.entries[0].shortcut = overridden("KeyL", &by);
                    },
                ],
            ),
            (
                "entry label",
                &[
                    |s| s.entries[0].label = "x".repeat(MAX_LABEL_BYTES + 1),
                    |s| s.entries[0].label = "tool\nnotice".into(),
                ],
            ),
            (
                "popup margin",
                &[
                    |s| s.geometry.side_margin = f32::NAN,
                    |s| s.geometry.vertical_margin = 129.0,
                ],
            ),
            (
                "directory",
                &[
                    |s| s.tabs[0].directory.push(0),
                    |s| s.tabs[0].directory = vec![b'/'; MAX_DIRECTORY_BYTES + 1],
                ],
            ),
            (
                "columns",
                &[|s| {
                    s.tabs[0]
                        .columns
                        .extend(["p4", "p5", "p6"].map(|id| Column {
                            panes: vec![pane(id)],
                            expanded: id.into(),
                        }))
                }],
            ),
            (
                "empty column",
                &[|s| {
                    s.tabs[0].columns.push(Column {
                        panes: vec![],
                        expanded: "p1".into(),
                    })
                }],
            ),
            (
                "expanded pane",
                &[|s| s.tabs[0].columns[0].expanded = "p3".into()],
            ),
            (
                "Codex quota",
                &[
                    |s| codex(s).observed_at = 0,
                    |s| {
                        codex(s).windows = (0..=MAX_QUOTA_WINDOWS as u32)
                            .map(|n| window(60 + n, None))
                            .collect()
                    },
                    // Codex has two windows at most, and none scoped.
                    |s| codex(s).windows.push(window(43200, None)),
                    |s| codex(s).windows[0].scope = Some("Spark".into()),
                ],
            ),
            (
                "Codex quota state",
                &[
                    |s| codex(s).state = CodexQuotaState::Blocked,
                    |s| codex(s).windows.clear(),
                    |s| claude(s).windows.clear(),
                ],
            ),
            (
                "Codex quota window",
                &[
                    |s| codex(s).windows[0].duration_minutes = 0,
                    |s| codex(s).windows[0].remaining_percent = 101,
                    |s| codex(s).windows[0].resets_at = Some(100),
                    |s| claude(s).windows[0].remaining_percent = 101,
                    |s| claude(s).windows[0].resets_at = Some(100),
                    |s| claude(s).windows[2].scope = Some(String::new()),
                    |s| claude(s).windows[2].scope = Some("x".repeat(MAX_QUOTA_SCOPE_BYTES + 1)),
                    |s| claude(s).windows[2].scope = Some("Fable\n".into()),
                ],
            ),
            (
                "Claude quota",
                &[
                    |s| claude(s).windows[0].duration_minutes = 60,
                    |s| claude(s).windows[1].duration_minutes = 300,
                    // One scope has one window per duration.
                    |s| claude(s).windows[1].scope = Some("Fable".into()),
                    // At most four scoped windows.
                    |s| {
                        let scoped = claude(s).windows[2].clone();
                        claude(s).windows = ["a", "b", "c", "d", "e"]
                            .map(|scope| QuotaWindow {
                                scope: Some(scope.into()),
                                ..scoped.clone()
                            })
                            .to_vec()
                    },
                ],
            ),
            (
                "quota failure",
                &[|s| {
                    s.codex_quota_failure = Some(QuotaFailure {
                        at: 0,
                        reason: QuotaFailureReason::Start,
                    })
                }],
            ),
            // Unavailable alone has no record, and only needs input a kind.
            (
                "attention",
                &[
                    |s| {
                        let record = Some(working(s).clone());
                        s.tabs[0].popups[0].attention.as_mut().unwrap().record = record;
                    },
                    |s| working_attention(s).record = None,
                    |s| working(s).kind = Some(AttentionKind::Auth),
                    |s| working(s).progress = Some(101),
                    |s| working(s).others = MAX_OTHER_RECORDS + 1,
                ],
            ),
            // A tab's rollup is the most urgent state among its terminals.
            (
                "attention rollup",
                &[
                    |s| s.tabs[0].attention_rollup = Some(AttentionState::Working),
                    |s| s.tabs[1].attention_rollup = Some(AttentionState::Idle),
                    |s| s.tabs[2].attention_rollup = None,
                ],
            ),
            (
                "attention app",
                &[|s| working(s).app = "a".repeat(MAX_APP_BYTES + 1)],
            ),
            (
                "attention name",
                &[
                    |s| working(s).name = "n".repeat(MAX_NAME_BYTES + 1),
                    |s| working(s).name = "eon\u{7}".into(),
                ],
            ),
            (
                "attention title",
                &[
                    |s| working(s).title = "t".repeat(MAX_TITLE_BYTES + 1),
                    |s| working(s).title = "a\u{1b}[2J".into(),
                ],
            ),
            (
                "attention message",
                &[
                    |s| working(s).message = "m".repeat(MAX_STATUS_MESSAGE_BYTES + 1),
                    |s| working(s).message = "line\nbreak".into(),
                ],
            ),
        ];
        for (expected, changes) in invalid {
            for (index, change) in changes.iter().enumerate() {
                let mut candidate = snapshot();
                change(&mut candidate);
                let error = encode_response(&Response::Snapshot(candidate.clone())).unwrap_err();
                assert_eq!(field(error), expected, "{expected} case {index}");
                let forged = forge(&candidate);
                assert!(decode_response(&forged).is_err(), "{expected} case {index}");
            }
        }

        // A popup key carries a known tag; agent's follows its id and label.
        let mut forged = bytes.clone();
        let named = [&[5, 0][..], b"agent", &[5, 0], b"agent"].concat();
        let tag = forged
            .windows(named.len())
            .position(|window| window == named)
            .unwrap()
            + named.len();
        forged[tag] = 3;
        assert_eq!(
            decode_response(&forged),
            Err(Error::InvalidTag {
                field: "popup key",
                value: 3
            })
        );

        // A layout covering fewer panes than the tab carries cannot drop the rest.
        // The payload opens with the tab count, then t1's column count and its
        // first column's pane count.
        let mut forged = bytes;
        forged[HEADER_BYTES + 4] = 1;
        assert_eq!(
            decode_response(&forged),
            Err(Error::InvalidSnapshot { field: "columns" })
        );
    }

    fn google() -> GoogleQuota {
        GoogleQuota {
            state: GoogleQuotaState::Fresh,
            observed_at: 77_777,
            windows: [
                ("Gemini Models", 300),
                ("Gemini Models", 10080),
                ("Claude and GPT models", 300),
                ("Claude and GPT models", 10080),
                ("Gemini 4 Argon", 10080),
            ]
            .map(|(scope, duration_minutes)| QuotaWindow {
                duration_minutes,
                remaining_percent: 0,
                resets_at: None,
                scope: Some(scope.into()),
            })
            .to_vec(),
        }
    }

    #[test]
    fn snapshot_keeps_first_error() {
        let mut state = snapshot();
        let mut quota = google();
        quota.windows[0].duration_minutes = 60;
        state.google_quota = Some(quota);
        state.claude_quota.as_mut().unwrap().windows.clear();
        assert_eq!(
            encode_response(&Response::Snapshot(state.clone())),
            Err(Error::InvalidSnapshot {
                field: "Codex quota state"
            })
        );
        let truncate = |mut bytes: Vec<u8>, end| {
            bytes.truncate(end);
            fix_payload_length(&mut bytes);
            bytes
        };
        let bytes = forge(&state);
        for bytes in [&bytes, &truncate(bytes.clone(), bytes.len() - 1)] {
            assert_eq!(
                decode_response(bytes),
                Err(Error::InvalidSnapshot {
                    field: "Google quota"
                })
            );
        }

        let mut state = snapshot();
        state.running = Some(RunningWindows {
            this: WindowEntry {
                live_terminals: Some(MAX_SESSIONS as u16 + 1),
                ..window_entry()
            },
            others: None,
            omitted: 0,
        });
        let bytes = forge(&state);
        let mut running = Encoder::default();
        encode_running(&mut running, state.running.as_ref());
        let busy = bytes
            .windows(running.bytes.len())
            .position(|part| part == running.bytes)
            .unwrap()
            + running.bytes.len();
        assert_eq!(
            decode_response(&truncate(bytes, busy)),
            Err(Error::InvalidValue {
                field: "live terminals"
            })
        );

        let mut busy = busy_terminal(1);
        busy.name.clear();
        state.running = None;
        state.busy = Some(BusyTerminals {
            terminals: vec![busy_terminal(1), busy],
            omitted: 0,
        });
        let error = Error::InvalidValue { field: "busy name" };
        assert_eq!(
            encode_response(&Response::Snapshot(state.clone())),
            Err(error.clone())
        );
        assert_eq!(decode_response(&forge(&state)), Err(error));
    }

    #[test]
    fn google_windows_round_trip_without_weakening_other_providers() {
        let mut state = snapshot();
        state.google_quota = Some(google());
        for stale in [false, true] {
            state.google_quota.as_mut().unwrap().state = if stale {
                GoogleQuotaState::Stale
            } else {
                GoogleQuotaState::Fresh
            };
            for count in [5, MAX_GOOGLE_QUOTA_WINDOWS] {
                let mut candidate = state.clone();
                let quota = candidate.google_quota.as_mut().unwrap();
                if count == 6 {
                    quota.windows.push(QuotaWindow {
                        scope: Some("é".repeat(MAX_QUOTA_SCOPE_BYTES / 2)),
                        ..window(300, Some(quota.observed_at + 1))
                    });
                }
                candidate.google_quota_failure = Some(QuotaFailure {
                    at: 88_888,
                    reason: QuotaFailureReason::ProviderError,
                });
                let response = Response::Snapshot(candidate);
                let bytes = encode_response(&response).unwrap();
                assert_eq!(decode_response(&bytes), Ok(response));
            }
        }
        state.google_quota = None;
        state.google_quota_failure = None;
        let response = Response::Snapshot(state);
        round_trip(&response, encode_response, decode_response);
    }

    #[test]
    fn google_rejects_invalid_windows_on_both_sides() {
        let mutations: &[fn(&mut GoogleQuota)] = &[
            |q| q.observed_at = 0,
            |q| q.windows.clear(),
            |q| q.windows[0].scope = None,
            |q| q.windows[0].scope = Some(String::new()),
            |q| q.windows[0].scope = Some("x\n".into()),
            |q| q.windows[0].scope = Some("é".repeat(17)),
            |q| q.windows[0].duration_minutes = 60,
            |q| q.windows[0].remaining_percent = 101,
            |q| q.windows[0].resets_at = Some(q.observed_at),
            |q| q.windows[0].resets_at = Some(q.observed_at - 1),
            |q| q.windows.push(q.windows[0].clone()),
        ];
        for mutate in mutations {
            let mut state = snapshot();
            state.google_quota = Some(google());
            mutate(state.google_quota.as_mut().unwrap());
            assert_snapshot_rejected(&state);
        }
        let mut state = snapshot();
        let mut quota = google();
        for scope in ["sixth", "seventh"] {
            quota.windows.push(QuotaWindow {
                scope: Some(scope.into()),
                ..window(300, None)
            });
        }
        state.google_quota = Some(quota);
        assert!(encode_response(&Response::Snapshot(state.clone())).is_err());
        assert_eq!(
            decode_response(&forge(&state)),
            Err(Error::InvalidSnapshot {
                field: "quota windows"
            })
        );
        state.google_quota = None;
        state.google_quota_failure = Some(QuotaFailure {
            at: 0,
            reason: QuotaFailureReason::Start,
        });
        assert_snapshot_rejected(&state);
    }

    #[test]
    fn google_rejects_malformed_tags_and_truncated_records() {
        let mut state = snapshot();
        state.google_quota = Some(google());
        let bytes = encode_response(&Response::Snapshot(state.clone())).unwrap();
        let mut record = Encoder::default();
        encode_quota(&mut record, state.google_quota.as_ref().map(QuotaRef::from));
        let offset = bytes
            .windows(record.bytes.len())
            .position(|part| part == record.bytes)
            .unwrap();
        for (field, value) in [(0, 2), (1, 2), (1, 3), (1, 4)] {
            let mut malformed = bytes.clone();
            malformed[offset + field] = value;
            assert!(decode_response(&malformed).is_err());
        }
        for end in offset..offset + record.bytes.len() {
            let mut truncated = bytes[..end].to_vec();
            fix_payload_length(&mut truncated);
            assert!(decode_response(&truncated).is_err());
        }
    }

    pub(super) fn recovery_fields_bound() -> usize {
        let diagnostic = 2 + MAX_ID_BYTES + 2 + MAX_DETAIL_BYTES;
        let recovery = 1 + 1 + diagnostic + 1 + 2 + MAX_DIRECTORY_BYTES;
        let terminal = 2 + "terminal-".len() + u64::MAX.to_string().len();
        let effects = 1 + 1 + 6 + 2 * MAX_SESSIONS * terminal + MAX_WORKSPACES * (2 + 48);
        recovery + 1 + diagnostic + effects
    }

    #[test]
    fn every_legal_snapshot_fits_the_frame_budget() {
        // Bound panes and popups separately; charge selected-popup IDs to popups.
        // Every tab reserves the most columns, and all three quotas carry
        // every window with a reset and the longest scope, and a failure.
        let id = 2 + MAX_ID_BYTES;
        let entry_id = 2 + MAX_ENTRY_ID_BYTES;
        let quota = 1
            + 1
            + 8
            + 2
            + MAX_QUOTA_WINDOWS * (4 + 1 + 1 + 8 + 1 + 2 + MAX_QUOTA_SCOPE_BYTES)
            + 1
            + 8
            + 1;
        let attention = 3
            + 2
            + MAX_APP_BYTES
            + 2
            + MAX_NAME_BYTES
            + 2
            + MAX_TITLE_BYTES
            + 2
            + MAX_STATUS_MESSAGE_BYTES
            + 8
            + 1
            + 2;
        // Workspace IDs are s + a positive u64; projections and queue entries
        // refer to validated summaries. Other IDs keep their generic bound.
        let workspace_id = 2 + 1 + u64::MAX.to_string().len();
        let pane_bytes = 2 * id
            + 2
            + MAX_ENDPOINT_BYTES
            + 1
            + 2
            + MAX_PANE_LABEL_BYTES
            + 2 * (1 + 2 + MAX_PANE_NAME_BYTES)
            + attention;
        let popup_bytes = 2 * id + entry_id + 2 + MAX_ENDPOINT_BYTES + attention;
        let pane_bytes = pane_bytes + 2;
        let popup_bytes =
            popup_bytes + 2 + 1 + 1 + 2 + MAX_LABEL_BYTES + 1 + 2 + MAX_RECOVERED_SOCKET_BYTES;
        let surface = pane_bytes.max(popup_bytes + id);
        let upper_bound = HEADER_BYTES
            + 2
            + MAX_TABS * (2 + MAX_COLUMNS * 4)
            + id
            + 8
            + 2
            + MAX_ENTRIES * (entry_id + 2 + MAX_LABEL_BYTES + 1 + 1 + 2 + MAX_KEY_BYTES + entry_id)
            + 2
            + MAX_TABS * (id + 2 + MAX_DIRECTORY_BYTES + 1 + 2 + id + 2 + 2 + 1)
            + MAX_SESSIONS * surface
            + 3 * quota
            + 1
            + 2 * workspace_id
            + 2
            + MAX_WORKSPACES
                * (workspace_id
                    + id
                    + 2
                    + id
                    + 2
                    + MAX_DETAIL_BYTES
                    + 1
                    + 2
                    + MAX_WORKSPACE_NAME_BYTES
                    + 2
                    + 1
                    + 1)
            + 2
            + MAX_SESSIONS * (workspace_id + 2 * id + attention)
            + 1
            + (1 + MAX_RUNNING_WINDOWS) * (1 + 2 + 10 + 37 + 1 + 2 + 256 + 1 + 8 + 1 + 2 + 1 + 75)
            + 1
            + 2
            + 2
            + 1
            + 2
            + MAX_BUSY_TERMINALS * (4 * id + 1 + 2 + MAX_PANE_LABEL_BYTES)
            + 2;
        let upper_bound = upper_bound + 111 + 3 + MAX_TARGET_BYTES + MAX_TABS;
        // Recovery diagnostics address canonical terminal-N identities, whose
        // shorter per-slot bound leaves room for the affected IDs and paths.
        let recovery_bound = upper_bound
            - MAX_SESSIONS * (MAX_ID_BYTES - MAX_RECOVERY_TERMINAL_BYTES)
            + recovery_fields_bound();
        let upper_bound = (upper_bound + 2).max(recovery_bound);
        assert!(upper_bound <= MAX_MESSAGE_BYTES, "{upper_bound}");

        for all_panes in [false, true] {
            let mut state = snapshot();
            // The longest entry form is one overridden by the longest id.
            let default = Shortcut {
                modifiers: SHIFT | CTRL | ALT | SUPER,
                key: "BracketRight".into(),
            };
            let first = padded_name("entry", 0, MAX_ENTRY_ID_BYTES);
            state.entries = (0..MAX_ENTRIES)
                .map(|n| PopupEntry {
                    id: padded_name("entry", n, MAX_ENTRY_ID_BYTES),
                    label: "x".repeat(MAX_LABEL_BYTES),
                    shortcut: if n == 0 {
                        PopupKey::Bound(default.clone())
                    } else {
                        PopupKey::Overridden {
                            default: default.clone(),
                            by: first.clone(),
                        }
                    },
                })
                .collect();
            // Exercise both mixed surfaces and the larger all-pane form, with
            // maximum pins/tags and attention on every terminal.
            let attention = maximal_attention();
            let per_tab = MAX_SESSIONS / MAX_TABS;
            state.tabs = (0..MAX_TABS)
                .map(|t| {
                    let columns: Vec<_> = (0..if all_panes { per_tab } else { per_tab / 2 })
                        .map(|i| {
                            let pane = maximal_pane(t * per_tab + i, attention.clone());
                            Column {
                                expanded: pane.id.clone(),
                                panes: vec![pane],
                            }
                        })
                        .collect();
                    let popups: Vec<_> = (if all_panes { per_tab } else { per_tab / 2 }..per_tab)
                        .map(|i| {
                            let n = t * per_tab + i;
                            Popup {
                                launch_directory: None,
                                saved_label: None,
                                catalog_missing: false,
                                stopped_reason: None,
                                id: largest_local("u", n),
                                entry: state.entries[i].id.clone(),
                                session: padded_name("s", n, MAX_ID_BYTES),
                                endpoint: padded_name("/", n, MAX_ENDPOINT_BYTES).into_bytes(),
                                attention: attention.clone(),
                            }
                        })
                        .collect();
                    Tab {
                        inert: false,
                        id: largest_local("t", t),
                        directory: vec![b'/'; MAX_DIRECTORY_BYTES],
                        pending: false,
                        selected_pane: Some(columns[0].expanded.clone()),
                        selected_popup: popups.first().map(|popup| popup.id.clone()),
                        columns,
                        popups,
                        attention_rollup: Some(AttentionState::NeedsInput),
                    }
                })
                .collect();
            state.active_tab = state.tabs[0].id.clone();
            state.workspaces = (1..=MAX_WORKSPACES).map(maximal_workspace_info).collect();
            state.attention_queue = (0..MAX_SESSIONS)
                .map(|index| QueueEntry {
                    workspace: state.workspaces[MAX_WORKSPACES - 1].id.clone(),
                    tab: largest_local("t", index / per_tab),
                    target: largest_local("p", index),
                    attention: attention.clone().unwrap(),
                })
                .collect();
            state.running = Some(RunningWindows {
                this: WindowEntry {
                    generation: "g1-00000000000000000000000000000001".into(),
                    ..window_entry()
                },
                others: Some(
                    (0..MAX_RUNNING_WINDOWS)
                        .map(|n| WindowEntry {
                            window: Some(format!("w-{n:08x}")),
                            generation: "g1-00000000000000000000000000000001".into(),
                            ..window_entry()
                        })
                        .collect(),
                ),
                omitted: u16::MAX,
            });
            state.busy = Some(BusyTerminals {
                terminals: (0..MAX_BUSY_TERMINALS)
                    .map(|n| BusyTerminal {
                        target: TerminalTarget {
                            workspace: largest_local("s", 0),
                            tab: largest_local("t", 0),
                            id: TargetId::Popup(largest_local("u", n)),
                            terminal: padded_name("s", n, MAX_ID_BYTES),
                        },
                        name: "🦀".repeat(MAX_PANE_LABEL_BYTES / 4),
                    })
                    .collect(),
                omitted: (MAX_SESSIONS - MAX_BUSY_TERMINALS) as u16,
            });
            let response = Response::Snapshot(state.clone());
            let bytes = encode_response(&response).unwrap();
            assert!(bytes.len() <= upper_bound);
            assert_eq!(decode_response(&bytes).unwrap(), response);

            // The bound rests on the session limit, which neither side lets a
            // snapshot exceed.
            let extra = popup("u1", &state.entries[per_tab].id);
            state.tabs[0].popups.push(extra);
            let error = encode_response(&Response::Snapshot(state.clone())).unwrap_err();
            assert_eq!(field(error), "sessions");
            assert!(decode_response(&forge(&state)).is_err());
        }
    }

    /// What every older supervisor does with the Reserved Stop: it reads the
    /// whole request and rejects its version, so its reply names its own.
    #[test]
    fn reserved_stop_is_not_a_versioned_message() {
        let request = crate::stop::encode_request("g1-0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(declared_message_len(&request), Ok(request.len()));
        assert_eq!(
            decode_request(&request),
            Err(Error::UnsupportedVersion { version: 0 })
        );
    }
    #[test]
    fn lifetime_builds_and_inventory_round_trip_and_reject_malformed_facts() {
        let generation = "g1-00000000000000000000000000000001";
        let created = "g1-00000000000000000000000000000002";
        let active = "g1-00000000000000000000000000000003";
        let host = TerminalInventory {
            terminal: "terminal-1".into(),
            run: "run-1".into(),
            origin_build: Some(created.into()),
            management_version: 8,
            record_generation: 1,
            orbs: Some(14),
            orbf: Some(3),
        };
        let runtime = Runtime {
            generation: generation.into(),
            created_build: created.into(),
            active_build: active.into(),
            terminal_inventory: vec![host],
            started_at: 1,
            eon_version: "fixture".into(),
            component_report: "fixture".into(),
            sessions: vec!["terminal-1".into()],
            attach: availability(true, "fixture"),
            stop: availability(true, "fixture"),
            ..runtime_fixture()
        };
        let roundtrip = |runtime: Runtime| {
            let reply = LifecycleResponse::Runtime(runtime);
            round_trip(&reply, encode_lifecycle_response, decode_lifecycle_response)
        };
        let bytes = roundtrip(runtime.clone());
        for bad in ["", "g1", "g1-0000000000000000000000000000000A"] {
            let mut value = runtime.clone();
            value.created_build = bad.into();
            assert!(encode_lifecycle_response(&LifecycleResponse::Runtime(value)).is_err());
        }
        let mut forged = bytes;
        let offset = forged
            .windows(created.len())
            .position(|value| value == created.as_bytes())
            .unwrap();
        forged[offset] = b'x';
        assert!(decode_lifecycle_response(&forged).is_err());
        let changes: [fn(&mut TerminalInventory); 6] = [
            |host: &mut TerminalInventory| host.terminal = "terminal-2".into(),
            |host: &mut TerminalInventory| host.run.clear(),
            |host: &mut TerminalInventory| host.management_version = 0,
            |host: &mut TerminalInventory| host.record_generation = 0,
            |host: &mut TerminalInventory| host.orbs = Some(0),
            |host: &mut TerminalInventory| host.orbf = Some(0),
        ];
        for change in changes {
            let mut value = runtime.clone();
            change(&mut value.terminal_inventory[0]);
            assert!(encode_lifecycle_response(&LifecycleResponse::Runtime(value)).is_err());
        }
        let mut maximum = runtime.clone();
        maximum.terminal_inventory = (0..MAX_SESSIONS)
            .map(|index| TerminalInventory {
                terminal: format!("{index:0128x}"),
                run: format!("{index:0128x}"),
                origin_build: Some(created.into()),
                management_version: u16::MAX,
                record_generation: u16::MAX,
                orbs: Some(u16::MAX),
                orbf: Some(u16::MAX),
            })
            .collect();
        maximum.sessions = maximum
            .terminal_inventory
            .iter()
            .map(|host| host.terminal.clone())
            .collect();
        let mut inventory_bytes = Encoder::default();
        encode_inventory(&mut inventory_bytes, &maximum.terminal_inventory);
        assert_eq!(inventory_bytes.bytes.len(), 78_850);
        roundtrip(maximum);
        let mut recovered = runtime;
        recovered.terminal_inventory[0].origin_build = None;
        recovered.terminal_inventory[0].orbs = None;
        recovered.terminal_inventory[0].orbf = None;
        roundtrip(recovered.clone());
        recovered
            .terminal_inventory
            .push(recovered.terminal_inventory[0].clone());
        assert!(encode_lifecycle_response(&LifecycleResponse::Runtime(recovered)).is_err());
    }

    #[test]
    fn snapshots_require_consistent_lifetime_and_window_builds() {
        let mut state = snapshot();
        let entry = WindowEntry {
            generation: state.generation.clone(),
            created_build: Some(state.created_build.clone()),
            active_build: Some(state.active_build.clone()),
            ..window_entry()
        };
        state.running = Some(RunningWindows {
            this: entry,
            others: None,
            omitted: 0,
        });
        let valid = Response::Snapshot(state.clone());
        round_trip(&valid, encode_response, decode_response);
        state.active_build = "g1-11111111111111111111111111111111".into();
        assert!(encode_response(&Response::Snapshot(state.clone())).is_err());
        state.running.as_mut().unwrap().this.active_build = None;
        assert!(encode_response(&Response::Snapshot(state)).is_err());
        for state in [WindowState::Incompatible, WindowState::Unreachable] {
            let mut entry = window_entry();
            entry.state = state;
            assert!(validate_window(&entry).is_err());
            entry.created_build = None;
            entry.active_build = None;
            entry.name = None;
            entry.started_at = None;
            entry.live_terminals = None;
            assert!(validate_window(&entry).is_ok());
        }
    }
}
