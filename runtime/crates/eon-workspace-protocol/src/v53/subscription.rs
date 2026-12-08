//! EON-C39 event subscriptions: the `Subscribe` request's filter and resume
//! point, and the `SUBSCRIBED`, `TABS`, `EVENT`, `GAP` and `END` messages
//! that its connection carries, each one ordinary EONW frame.
//!
//! A snapshot crosses as a `SUBSCRIBED` or `GAP` message without tabs, then
//! one `TABS` message per workspace with admitted tabs, so every message
//! stays within the frame bound at the window's 256 terminals. The values
//! mirror EON-C39's JSON objects; Eon Runtime fills them from its event
//! projection, and the CLI joins a snapshot's messages into one JSON line.

use std::collections::HashSet;

use super::{
    Attention, AttentionState, BusyTerminal, Decoder, Encoder, Error, FAILURE, Failure,
    MAX_COLUMNS, MAX_ID_BYTES, MAX_PANE_LABEL_BYTES, MAX_SESSIONS, MAX_TABS, MAX_WORKSPACES, Pane,
    Popup, Result, Tab, TabRef, TerminalTarget, WorkspaceInfo, WorkspaceTarget, assemble_tab,
    decode_attention, decode_busy_terminal, decode_caller, decode_failure, decode_layout,
    decode_pane, decode_popup, decode_state, decode_target, decode_wire_tab,
    decode_workspace_target, encode_attention, encode_busy_terminal, encode_caller, encode_failure,
    encode_layout, encode_pane, encode_popup, encode_state, encode_target, encode_wire_tab,
    encode_workspace_target, entry_id, frame, generation_identity, identity, queued, typed_id,
    unframe, validate_attention, validate_busy_terminal, validate_columns, validate_pane_label,
    validate_surface_payload, validate_tabs, validate_target, validate_window_id,
    validate_workspace_id, validate_workspace_info, validate_workspace_target,
};

wire_tags!(WorkspaceChange: Created = 0, Renamed = 1, Closed = 2, Shown = 3,
    Registered = 4, RegistrationFailed = 5);
wire_tags!(TabChange: Created = 0, Moved = 1, Directory = 2, Closed = 3, Activated = 4);
wire_tags!(PaneChange: Created = 0, Moved = 1, Renamed = 2, Ended = 3, Closed = 4, Selected = 5);
wire_tags!(PopupChange: Created = 0, Shown = 1, Hidden = 2, Closed = 3);
wire_tags!(GapReason: Overflow = 0);

pub(super) const SUBSCRIBE: u8 = 40;
const SUBSCRIBED: u8 = 136;
const TABS: u8 = 137;
const EVENT: u8 = 138;
const GAP: u8 = 139;
const END: u8 = 140;

/// How many attention states a filter can list.
const ATTENTION_STATES: usize = 7;

/// A window holds at most one tab per terminal.
pub const MAX_FILTER_TABS: usize = MAX_SESSIONS;
pub const MAX_FILTER_TARGETS: usize = MAX_SESSIONS;

/// An event kind, as `--kind` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Workspace,
    Tab,
    Pane,
    Popup,
    Attention,
    Queue,
    Busy,
    Recovery,
    Checkpoint,
}

const EVENT_KINDS: [EventKind; 9] = [
    EventKind::Workspace,
    EventKind::Tab,
    EventKind::Pane,
    EventKind::Popup,
    EventKind::Attention,
    EventKind::Queue,
    EventKind::Busy,
    EventKind::Recovery,
    EventKind::Checkpoint,
];

/// What a subscription admits. Different fields combine with AND, entries
/// of one field with OR, and an empty field admits everything. Entries are
/// distinct.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Typed session targets, which Runtime resolves once (EON-C33).
    pub workspaces: Vec<WorkspaceTarget>,
    pub tabs: Vec<String>,
    /// Pane ids or popup instances, followed by their terminal.
    pub targets: Vec<String>,
    pub kinds: Vec<EventKind>,
    /// An `attention` event passes when its new or previous state is listed.
    pub states: Vec<AttentionState>,
}

/// `--after STREAM:SEQ`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resume {
    pub stream: String,
    pub seq: u64,
}

/// A workspace as `eon session ls --json` lists it, plus its active tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceEntry {
    pub workspace: WorkspaceInfo,
    pub active_tab: String,
}

/// An attention queue entry with its state in place of its attention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueItem {
    pub workspace: String,
    pub tab: String,
    pub target: String,
    pub state: AttentionState,
}

/// A snapshot's state apart from its tabs, which follow in `TABS` messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowSnapshot {
    pub recovery: Option<super::Recovery>,
    pub checkpoint_failure: Option<super::Failure>,
    pub created_build: String,
    pub active_build: String,
    pub workspaces: Vec<WorkspaceEntry>,
    /// The window's whole queue in EON-C31 order.
    pub attention_queue: Vec<QueueItem>,
    /// The admitted busy terminals in window order, without the calling
    /// terminal or `eon session`'s 32-terminal bound; None in eonbase.
    pub busy: Option<Vec<BusyTerminal>>,
    /// How many `TABS` messages follow: one per workspace with admitted tabs.
    pub tab_messages: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscribed {
    /// One supervisor execution, including in-place image replacement.
    pub stream: String,
    pub seq: u64,
    pub generation: String,
    /// Null for the default namespace.
    pub window: Option<String>,
    pub caller: Option<TerminalTarget>,
    /// None when the subscription resumed after `seq`.
    pub snapshot: Option<WindowSnapshot>,
}

/// One workspace's admitted tabs, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tabs {
    pub workspace: String,
    pub tabs: Vec<Tab>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceChange {
    Created,
    Renamed,
    Closed,
    Shown,
    Registered,
    RegistrationFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabChange {
    Created,
    Moved,
    Directory,
    Closed,
    Activated,
}

impl TabChange {
    /// Whether the event carries the workspace's tab order.
    pub fn carries_order(self) -> bool {
        matches!(self, Self::Created | Self::Moved | Self::Closed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneChange {
    Created,
    Moved,
    Renamed,
    Ended,
    Closed,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupChange {
    Created,
    Shown,
    Hidden,
    Closed,
}

/// One column of a tab by pane id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnOrder {
    pub panes: Vec<String>,
    pub expanded: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    RecoveryDegraded(super::Recovery),
    CheckpointFailed(super::Failure),
    Workspace {
        change: WorkspaceChange,
        workspace: WorkspaceEntry,
    },
    Tab {
        change: TabChange,
        workspace: String,
        tab: Tab,
        /// The workspace's tab ids in order, exactly when
        /// [`TabChange::carries_order`].
        tabs: Option<Vec<String>>,
    },
    Pane {
        change: PaneChange,
        workspace: String,
        tab: String,
        pane: Pane,
        /// The pane's column, from 1, and whether it is that column's
        /// expanded pane; a closed pane's as they were.
        column: usize,
        expanded: bool,
        /// The tab's columns in order; a closed pane is in none, and none
        /// remain once its tab is gone.
        columns: Vec<ColumnOrder>,
    },
    Popup {
        change: PopupChange,
        workspace: String,
        tab: String,
        popup: Popup,
        /// Whether it is its tab's chosen popup.
        chosen: bool,
    },
    Attention {
        target: TerminalTarget,
        previous: Option<AttentionState>,
        attention: Option<Attention>,
        /// The close's report of no attention; only then is it encoded, as a trailing byte.
        closed: bool,
    },
    Queue(Vec<QueueItem>),
    Busy {
        target: TerminalTarget,
        busy: bool,
        /// Its busy name, exactly while busy.
        name: Option<String>,
    },
}

impl Change {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::Workspace { .. } => EventKind::Workspace,
            Self::Tab { .. } => EventKind::Tab,
            Self::Pane { .. } => EventKind::Pane,
            Self::Popup { .. } => EventKind::Popup,
            Self::Attention { .. } => EventKind::Attention,
            Self::Queue(_) => EventKind::Queue,
            Self::Busy { .. } => EventKind::Busy,
            Self::RecoveryDegraded(_) => EventKind::Recovery,
            Self::CheckpointFailed(_) => EventKind::Checkpoint,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub seq: u64,
    pub change: Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapReason {
    Overflow,
}

/// Pending events were dropped; the snapshot's tabs follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The current event counter.
    pub seq: u64,
    pub reason: GapReason,
    pub snapshot: WindowSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// Stop, quit or the window's final close.
    Ended {
        generation: String,
    },
    TargetsGone,
    TooSlow,
    /// Planned ownership transition; never predicate success.
    Updating,
}

/// One message of a subscription connection; `Failure` is the refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubscriptionMessage {
    Subscribed(Subscribed),
    Tabs(Tabs),
    Event(Event),
    Gap(Gap),
    End(End),
    Failure(Failure),
}

fn distinct<T: PartialEq>(items: &[T]) -> bool {
    items
        .iter()
        .enumerate()
        .all(|(index, item)| !items[..index].contains(item))
}

pub(super) fn validate_subscribe(filter: &Filter, after: Option<&Resume>) -> Result<()> {
    let invalid = |field| Err(Error::InvalidValue { field });
    if filter.workspaces.len() > MAX_WORKSPACES || !distinct(&filter.workspaces) {
        return invalid("workspace filter");
    }
    for workspace in &filter.workspaces {
        validate_workspace_target(workspace)?;
    }
    if filter.tabs.len() > MAX_FILTER_TABS || !distinct(&filter.tabs) {
        return invalid("tab filter");
    }
    for tab in &filter.tabs {
        typed_id("tab filter", tab, "t")?;
    }
    if filter.targets.len() > MAX_FILTER_TARGETS || !distinct(&filter.targets) {
        return invalid("target filter");
    }
    for target in &filter.targets {
        typed_id("target filter", target, "pu")?;
    }
    if !distinct(&filter.kinds) {
        return invalid("kind filter");
    }
    if !distinct(&filter.states) {
        return invalid("state filter");
    }
    if let Some(after) = after {
        identity("stream", &after.stream)?;
    }
    Ok(())
}

/// The filter's workspaces, tabs, targets, kinds and states, each as a
/// count and its entries, then an optional stream and `u64` seq.
pub(super) fn encode_subscribe(encoder: &mut Encoder, filter: &Filter, after: Option<&Resume>) {
    encoder.byte(SUBSCRIBE);
    encoder.items(&filter.workspaces, encode_workspace_target);
    encoder.strings(&filter.tabs);
    encoder.strings(&filter.targets);
    encoder.items(&filter.kinds, |encoder, kind| {
        encoder.byte(kind_tag(*kind));
    });
    encoder.items(&filter.states, |encoder, state| {
        encode_state(encoder, Some(*state));
    });
    encoder.optional(after, |encoder, after| {
        encoder.string(&after.stream);
        encoder.u64(after.seq);
    });
}

pub(super) fn decode_subscribe(decoder: &mut Decoder<'_>) -> Result<(Filter, Option<Resume>)> {
    let strings = |decoder: &mut Decoder<'_>, field, count, length| {
        decoder.items(field, count, |decoder| decoder.string(field, length))
    };
    let workspaces = decoder.items("workspace filter", MAX_WORKSPACES, decode_workspace_target)?;
    let tabs = strings(decoder, "tab filter", MAX_FILTER_TABS, MAX_ID_BYTES)?;
    let targets = strings(decoder, "target filter", MAX_FILTER_TARGETS, MAX_ID_BYTES)?;
    let kinds = decoder.items("kind filter", EVENT_KINDS.len(), decode_event_kind)?;
    let states = decoder.items("state filter", ATTENTION_STATES, |decoder| {
        decode_state(decoder, "state filter")?.ok_or(Error::InvalidValue {
            field: "state filter",
        })
    })?;
    let after = decoder.optional("resume", |decoder| {
        Ok(Resume {
            stream: decoder.string("stream", MAX_ID_BYTES)?,
            seq: decoder.u64()?,
        })
    })?;
    Ok((
        Filter {
            workspaces,
            tabs,
            targets,
            kinds,
            states,
        },
        after,
    ))
}

fn kind_tag(kind: EventKind) -> u8 {
    EVENT_KINDS
        .iter()
        .position(|item| *item == kind)
        .expect("listed event kind") as u8
}

fn decode_event_kind(decoder: &mut Decoder<'_>) -> Result<EventKind> {
    let value = decoder.byte()?;
    EVENT_KINDS
        .get(usize::from(value))
        .copied()
        .ok_or(Error::InvalidTag {
            field: "event kind",
            value,
        })
}

fn validate_workspace_entry(entry: &WorkspaceEntry) -> Result<()> {
    validate_workspace_info(&entry.workspace)?;
    if usize::from(entry.workspace.recency) >= MAX_WORKSPACES {
        return Err(Error::InvalidSnapshot {
            field: "workspace recency",
        });
    }
    typed_id("active tab", &entry.active_tab, "t")
}

fn validate_queue(queue: &[QueueItem]) -> Result<()> {
    if queue.len() > MAX_SESSIONS {
        return Err(Error::InvalidSnapshot {
            field: "attention queue",
        });
    }
    for item in queue {
        validate_workspace_id(&item.workspace)?;
        typed_id("queue tab", &item.tab, "t")?;
        typed_id("queue target", &item.target, "pu")?;
        if !queued(item.state) {
            return Err(Error::InvalidSnapshot {
                field: "attention queue",
            });
        }
    }
    Ok(())
}

fn validate_snapshot(snapshot: &WindowSnapshot) -> Result<()> {
    if let Some(error) = &snapshot.checkpoint_failure {
        super::validate_error(error)?;
    }
    if let Some(recovery) = &snapshot.recovery {
        super::validate_recovery(recovery)?;
    }
    generation_identity("created build", &snapshot.created_build)?;
    generation_identity("active build", &snapshot.active_build)?;
    let workspaces = &snapshot.workspaces;
    if workspaces.len() > MAX_WORKSPACES {
        return Err(Error::InvalidSnapshot {
            field: "workspaces",
        });
    }
    for entry in workspaces {
        validate_workspace_entry(entry)?;
    }
    if !distinct(
        &workspaces
            .iter()
            .map(|e| &e.workspace.id)
            .collect::<Vec<_>>(),
    ) || !distinct(
        &workspaces
            .iter()
            .filter_map(|e| e.workspace.persistent_id.as_ref())
            .collect::<Vec<_>>(),
    ) || !distinct(
        &workspaces
            .iter()
            .map(|e| e.workspace.recency)
            .collect::<Vec<_>>(),
    ) {
        return Err(Error::InvalidSnapshot {
            field: "workspaces",
        });
    }
    validate_queue(&snapshot.attention_queue)?;
    if let Some(busy) = &snapshot.busy {
        validate_busy_list(busy)?;
    }
    if snapshot.tab_messages > MAX_WORKSPACES {
        return Err(Error::InvalidSnapshot {
            field: "tab messages",
        });
    }
    Ok(())
}

fn encode_workspace_entry(encoder: &mut Encoder, entry: &WorkspaceEntry) {
    super::encode_workspace_info(encoder, &entry.workspace);
    encoder.string(&entry.active_tab);
}

fn decode_workspace_entry(decoder: &mut Decoder<'_>) -> Result<WorkspaceEntry> {
    Ok(WorkspaceEntry {
        workspace: super::decode_workspace_info(decoder)?,
        active_tab: decoder.string("active tab", MAX_ID_BYTES)?,
    })
}

fn encode_queue(encoder: &mut Encoder, queue: &[QueueItem]) {
    encoder.items(queue, |encoder, item| {
        encoder.string(&item.workspace);
        encoder.string(&item.tab);
        encoder.string(&item.target);
        encode_state(encoder, Some(item.state));
    });
}

fn decode_queue(decoder: &mut Decoder<'_>) -> Result<Vec<QueueItem>> {
    decoder.items("attention queue", MAX_SESSIONS, |decoder| {
        Ok(QueueItem {
            workspace: decoder.string("queue workspace", MAX_ID_BYTES)?,
            tab: decoder.string("queue tab", MAX_ID_BYTES)?,
            target: decoder.string("queue target", MAX_ID_BYTES)?,
            state: decode_state(decoder, "queue state")?.ok_or(Error::InvalidSnapshot {
                field: "attention queue",
            })?,
        })
    })
}

/// At most one entry per terminal of the window.
fn validate_busy_list(busy: &[BusyTerminal]) -> Result<()> {
    if busy.len() > MAX_SESSIONS
        || !distinct(
            &busy
                .iter()
                .map(|busy| &busy.target.terminal)
                .collect::<Vec<_>>(),
        )
    {
        return Err(Error::InvalidValue {
            field: "busy terminals",
        });
    }
    for busy in busy {
        validate_busy_terminal(&busy.target, &busy.name)?;
    }
    Ok(())
}

/// A presence flag, then the count and each terminal's target and name.
fn encode_busy_list(encoder: &mut Encoder, busy: Option<&[BusyTerminal]>) {
    encoder.optional(busy, |encoder, busy| {
        encoder.items(busy, encode_busy_terminal)
    });
}

fn decode_busy_list(decoder: &mut Decoder<'_>) -> Result<Option<Vec<BusyTerminal>>> {
    decoder.optional("busy terminals", |decoder| {
        decoder.items("busy terminals", MAX_SESSIONS, decode_busy_terminal)
    })
}

/// The workspaces, the queue, the busy terminals, then the `TABS` count.
fn encode_snapshot(encoder: &mut Encoder, snapshot: &WindowSnapshot) {
    encoder.items(&snapshot.workspaces, encode_workspace_entry);
    encode_queue(encoder, &snapshot.attention_queue);
    encode_busy_list(encoder, snapshot.busy.as_deref());
    encoder.count(snapshot.tab_messages);
    encoder.string(&snapshot.created_build);
    encoder.string(&snapshot.active_build);
    super::encode_recovery(encoder, snapshot.recovery.as_ref());
    encoder.optional(snapshot.checkpoint_failure.as_ref(), super::write_failure);
}

fn decode_snapshot(decoder: &mut Decoder<'_>) -> Result<WindowSnapshot> {
    Ok(WindowSnapshot {
        workspaces: decoder.items("workspaces", MAX_WORKSPACES, decode_workspace_entry)?,
        attention_queue: decode_queue(decoder)?,
        busy: decode_busy_list(decoder)?,
        tab_messages: decoder.count("tab messages", MAX_WORKSPACES)?,
        created_build: decoder.string("created build", 35)?,
        active_build: decoder.string("active build", 35)?,
        recovery: super::decode_recovery(decoder)?,
        checkpoint_failure: decoder.optional("checkpoint failure", super::decode_failure)?,
    })
}

/// Checks tabs carried together: one workspace's run, or one event's tab.
fn validate_carried_tabs(tabs: &[Tab]) -> Result<()> {
    validate_tabs(tabs.iter().map(TabRef::from), None)?;
    for tab in tabs {
        validate_columns(tab)?;
    }
    Ok(())
}

/// Each tab as its column layout followed by the snapshot's tab form.
fn encode_tab(encoder: &mut Encoder, tab: &Tab) -> Result<()> {
    encode_layout(encoder, tab)?;
    encode_wire_tab(encoder, tab);
    Ok(())
}

fn decode_tab(decoder: &mut Decoder<'_>, sessions: &mut usize) -> Result<Tab> {
    let layout = decode_layout(decoder)?;
    let tab = decode_wire_tab(decoder, sessions)?;
    assemble_tab(tab, layout)
}

fn validate_order(change: TabChange, tab: &str, tabs: Option<&Vec<String>>) -> Result<()> {
    let invalid = Err(Error::InvalidValue { field: "tab order" });
    let Some(tabs) = tabs else {
        return if change.carries_order() {
            invalid
        } else {
            Ok(())
        };
    };
    if !change.carries_order() || tabs.len() > MAX_TABS || !distinct(tabs) {
        return invalid;
    }
    for id in tabs {
        typed_id("tab order", id, "t")?;
    }
    if tabs.iter().any(|id| id == tab) == (change == TabChange::Closed) {
        return invalid;
    }
    Ok(())
}

fn validate_pane(pane: &Pane) -> Result<()> {
    typed_id("surface id", &pane.id, "p")?;
    validate_surface_payload(
        &pane.session,
        &pane.endpoint,
        pane.attention.as_ref(),
        pane.stopped_reason,
    )?;
    validate_pane_label(pane)
}

fn validate_popup(popup: &Popup) -> Result<()> {
    typed_id("surface id", &popup.id, "u")?;
    super::validate_saved_popup(popup)?;
    entry_id(&popup.entry)?;
    validate_surface_payload(
        &popup.session,
        &popup.endpoint,
        popup.attention.as_ref(),
        popup.stopped_reason,
    )
}

/// Checks a pane event's `columns`, and its pane's `column` and `expanded`
/// against them unless the pane closed.
fn validate_column_order(
    change: PaneChange,
    pane: &str,
    column: usize,
    expanded: bool,
    columns: &[ColumnOrder],
) -> Result<()> {
    let invalid = |field| Err(Error::InvalidSnapshot { field });
    if columns.len() > MAX_COLUMNS || !(1..=MAX_COLUMNS).contains(&column) {
        return invalid("columns");
    }
    let mut panes = HashSet::new();
    for column in columns {
        if column.panes.is_empty() {
            return invalid("empty column");
        }
        if !column.panes.contains(&column.expanded) {
            return invalid("expanded pane");
        }
        for id in &column.panes {
            typed_id("column pane", id, "p")?;
            if !panes.insert(id.as_str()) {
                return invalid("column pane");
            }
        }
    }
    if panes.len() > MAX_SESSIONS {
        return invalid("sessions");
    }
    if change == PaneChange::Closed {
        return if panes.contains(pane) {
            invalid("columns")
        } else {
            Ok(())
        };
    }
    match columns.get(column - 1) {
        Some(holder) if holder.panes.iter().any(|id| id == pane) => {
            if (holder.expanded == pane) == expanded {
                Ok(())
            } else {
                invalid("expanded pane")
            }
        }
        _ => invalid("columns"),
    }
}

fn validate_change(change: &Change) -> Result<()> {
    match change {
        Change::Workspace { change, workspace } => {
            validate_workspace_entry(workspace)?;
            match change {
                WorkspaceChange::Registered if workspace.workspace.persistent_id.is_none() => {
                    Err(Error::InvalidSnapshot {
                        field: "registered persistent id",
                    })
                }
                WorkspaceChange::RegistrationFailed
                    if workspace.workspace.registration_error.is_none() =>
                {
                    Err(Error::InvalidSnapshot {
                        field: "registration error",
                    })
                }
                _ => Ok(()),
            }
        }
        Change::Tab {
            change,
            workspace,
            tab,
            tabs,
        } => {
            validate_workspace_id(workspace)?;
            validate_carried_tabs(std::slice::from_ref(tab))?;
            validate_order(*change, &tab.id, tabs.as_ref())
        }
        Change::Pane {
            change,
            workspace,
            tab,
            pane,
            column,
            expanded,
            columns,
        } => {
            validate_workspace_id(workspace)?;
            typed_id("tab id", tab, "t")?;
            validate_pane(pane)?;
            validate_column_order(*change, &pane.id, *column, *expanded, columns)
        }
        Change::Popup {
            workspace,
            tab,
            popup,
            ..
        } => {
            validate_workspace_id(workspace)?;
            typed_id("tab id", tab, "t")?;
            validate_popup(popup)
        }
        Change::Attention {
            target, attention, ..
        } => {
            validate_target(target)?;
            if let Some(attention) = attention {
                validate_attention(attention)?;
            }
            Ok(())
        }
        Change::Queue(queue) => validate_queue(queue),
        Change::RecoveryDegraded(r) if r.state == super::RecoveryState::Degraded => {
            super::validate_recovery(r)
        }
        Change::RecoveryDegraded(_) => Err(Error::InvalidValue {
            field: "degraded recovery",
        }),
        Change::CheckpointFailed(f) => super::validate_error(f),
        Change::Busy { target, busy, name } => match name {
            Some(name) if *busy => validate_busy_terminal(target, name),
            None if !*busy => validate_target(target),
            _ => Err(Error::InvalidValue { field: "busy name" }),
        },
    }
}

/// The kind tag, then the change's payload; a change's name is a tag in its
/// kind's listed order.
fn encode_change(encoder: &mut Encoder, change: &Change) -> Result<()> {
    encoder.byte(kind_tag(change.kind()));
    match change {
        Change::Workspace { change, workspace } => {
            encoder.byte(change.wire_tag());
            encode_workspace_entry(encoder, workspace);
        }
        Change::Tab {
            change,
            workspace,
            tab,
            tabs,
        } => {
            encoder.byte(change.wire_tag());
            encoder.string(workspace);
            encode_tab(encoder, tab)?;
            if let Some(tabs) = tabs {
                encoder.strings(tabs);
            }
        }
        Change::Pane {
            change,
            workspace,
            tab,
            pane,
            column,
            expanded,
            columns,
        } => {
            encoder.byte(change.wire_tag());
            encoder.string(workspace);
            encoder.string(tab);
            encode_pane(encoder, pane);
            encoder.byte(*column as u8);
            encoder.boolean(*expanded);
            encoder.count(columns.len());
            for column in columns {
                encoder.strings(&column.panes);
                let expanded = column
                    .panes
                    .iter()
                    .position(|id| *id == column.expanded)
                    .expect("validated expanded pane");
                encoder.count(expanded);
            }
        }
        Change::Popup {
            change,
            workspace,
            tab,
            popup,
            chosen,
        } => {
            encoder.byte(change.wire_tag());
            encoder.string(workspace);
            encoder.string(tab);
            encode_popup(encoder, popup);
            encoder.boolean(*chosen);
        }
        Change::Attention {
            target,
            previous,
            attention,
            closed,
        } => {
            encode_target(encoder, target);
            encode_state(encoder, *previous);
            encode_attention(encoder, attention.as_ref());
            if *closed {
                encoder.boolean(true);
            }
        }
        Change::RecoveryDegraded(r) => super::write_recovery_detail(encoder, r),
        Change::CheckpointFailed(f) => super::write_failure(encoder, f),
        Change::Queue(queue) => encode_queue(encoder, queue),
        Change::Busy { target, busy, name } => {
            encode_target(encoder, target);
            encoder.boolean(*busy);
            encoder.optional_string(name.as_deref());
        }
    }
    Ok(())
}

fn decode_change(decoder: &mut Decoder<'_>) -> Result<Change> {
    let kind = decode_event_kind(decoder)?;
    Ok(match kind {
        EventKind::Workspace => Change::Workspace {
            change: WorkspaceChange::from_wire_tag(decoder.byte()?, "workspace change")?,
            workspace: decode_workspace_entry(decoder)?,
        },
        EventKind::Tab => {
            let change = TabChange::from_wire_tag(decoder.byte()?, "tab change")?;
            let workspace = decoder.string("workspace id", MAX_ID_BYTES)?;
            let tab = decode_tab(decoder, &mut 0)?;
            let tabs = change
                .carries_order()
                .then(|| {
                    decoder.items("tab order", MAX_TABS, |decoder| {
                        decoder.string("tab order", MAX_ID_BYTES)
                    })
                })
                .transpose()?;
            Change::Tab {
                change,
                workspace,
                tab,
                tabs,
            }
        }
        EventKind::Pane => {
            let change = PaneChange::from_wire_tag(decoder.byte()?, "pane change")?;
            let workspace = decoder.string("workspace id", MAX_ID_BYTES)?;
            let tab = decoder.string("tab id", MAX_ID_BYTES)?;
            let pane = decode_pane(decoder)?;
            let column = usize::from(decoder.byte()?);
            let expanded = decoder.boolean("expanded")?;
            let count = decoder.count("columns", MAX_COLUMNS)?;
            let mut panes = 0;
            let mut columns = Vec::with_capacity(count);
            for _ in 0..count {
                let count = decoder.count("sessions", MAX_SESSIONS - panes)?;
                panes += count;
                let ids = (0..count)
                    .map(|_| decoder.string("column pane", MAX_ID_BYTES))
                    .collect::<Result<Vec<_>>>()?;
                let expanded = decoder.count("expanded pane", MAX_SESSIONS)?;
                let expanded = ids.get(expanded).cloned().ok_or(Error::InvalidSnapshot {
                    field: "expanded pane",
                })?;
                columns.push(ColumnOrder {
                    panes: ids,
                    expanded,
                });
            }
            Change::Pane {
                change,
                workspace,
                tab,
                pane,
                column,
                expanded,
                columns,
            }
        }
        EventKind::Popup => Change::Popup {
            change: PopupChange::from_wire_tag(decoder.byte()?, "popup change")?,
            workspace: decoder.string("workspace id", MAX_ID_BYTES)?,
            tab: decoder.string("tab id", MAX_ID_BYTES)?,
            popup: decode_popup(decoder)?,
            chosen: decoder.boolean("chosen")?,
        },
        EventKind::Attention => Change::Attention {
            target: decode_target(decoder)?,
            previous: decode_state(decoder, "previous state")?,
            attention: decode_attention(decoder)?,
            closed: if decoder.offset == decoder.bytes.len() {
                false
            } else if decoder.boolean("closed")? {
                true
            } else {
                // Only a closed event carries the byte: an explicit 0 would
                // be a second spelling of an open one.
                return Err(Error::InvalidValue { field: "closed" });
            },
        },
        EventKind::Recovery => Change::RecoveryDegraded(super::read_recovery_detail(
            decoder,
            super::RecoveryState::Degraded,
        )?),
        EventKind::Checkpoint => Change::CheckpointFailed(super::decode_failure(decoder)?),
        EventKind::Queue => Change::Queue(decode_queue(decoder)?),
        EventKind::Busy => Change::Busy {
            target: decode_target(decoder)?,
            busy: decoder.boolean("busy")?,
            name: decoder.optional_string("busy name", MAX_PANE_LABEL_BYTES)?,
        },
    })
}

/// Encodes one message of a subscription connection after validating it.
pub fn encode_subscription_message(message: &SubscriptionMessage) -> Result<Vec<u8>> {
    let mut payload = Encoder::default();
    let kind = match message {
        // The stream, seq, generation, window and caller, then the snapshot
        // when it did not resume.
        SubscriptionMessage::Subscribed(subscribed) => {
            identity("stream", &subscribed.stream)?;
            generation_identity("generation", &subscribed.generation)?;
            validate_window_id(subscribed.window.as_deref())?;
            if let Some(caller) = &subscribed.caller {
                validate_target(caller)?;
            }
            if let Some(snapshot) = &subscribed.snapshot {
                validate_snapshot(snapshot)?;
            }
            payload.string(&subscribed.stream);
            payload.u64(subscribed.seq);
            payload.string(&subscribed.generation);
            payload.optional_string(subscribed.window.as_deref());
            encode_caller(&mut payload, subscribed.caller.as_ref());
            payload.optional(subscribed.snapshot.as_ref(), encode_snapshot);
            SUBSCRIBED
        }
        SubscriptionMessage::Tabs(tabs) => {
            validate_workspace_id(&tabs.workspace)?;
            if tabs.tabs.is_empty() || tabs.tabs.len() > MAX_TABS {
                return Err(Error::InvalidSnapshot { field: "tabs" });
            }
            validate_carried_tabs(&tabs.tabs)?;
            payload.string(&tabs.workspace);
            payload.count(tabs.tabs.len());
            for tab in &tabs.tabs {
                encode_tab(&mut payload, tab)?;
            }
            TABS
        }
        SubscriptionMessage::Event(event) => {
            validate_change(&event.change)?;
            payload.u64(event.seq);
            encode_change(&mut payload, &event.change)?;
            EVENT
        }
        SubscriptionMessage::Gap(gap) => {
            validate_snapshot(&gap.snapshot)?;
            payload.u64(gap.seq);
            payload.byte(gap.reason.wire_tag());
            encode_snapshot(&mut payload, &gap.snapshot);
            GAP
        }
        SubscriptionMessage::End(end) => {
            match end {
                End::Ended { generation } => {
                    generation_identity("generation", generation)?;
                    payload.byte(0);
                    payload.string(generation);
                }
                End::TargetsGone => payload.byte(1),
                End::TooSlow => payload.byte(2),
                End::Updating => payload.byte(3),
            }
            END
        }
        SubscriptionMessage::Failure(failure) => {
            encode_failure(&mut payload, failure)?;
            FAILURE
        }
    };
    frame(kind, payload.bytes)
}

/// Decodes and validates one message of a subscription connection.
pub fn decode_subscription_message(bytes: &[u8]) -> Result<SubscriptionMessage> {
    let (kind, payload) = unframe(bytes)?;
    let mut decoder = Decoder::new(payload);
    let message = match kind {
        SUBSCRIBED => {
            let subscribed = Subscribed {
                stream: decoder.string("stream", MAX_ID_BYTES)?,
                seq: decoder.u64()?,
                generation: decoder.string("generation", 35)?,
                window: decoder.optional_string("window id", 10)?,
                caller: decode_caller(&mut decoder)?,
                snapshot: decoder.optional("snapshot", decode_snapshot)?,
            };
            identity("stream", &subscribed.stream)?;
            generation_identity("generation", &subscribed.generation)?;
            validate_window_id(subscribed.window.as_deref())?;
            if let Some(snapshot) = &subscribed.snapshot {
                validate_snapshot(snapshot)?;
            }
            SubscriptionMessage::Subscribed(subscribed)
        }
        TABS => {
            let workspace = decoder.string("workspace id", MAX_ID_BYTES)?;
            validate_workspace_id(&workspace)?;
            let count = decoder.count("tabs", MAX_TABS)?;
            if count == 0 {
                return Err(Error::InvalidSnapshot { field: "tabs" });
            }
            let mut sessions = 0;
            let tabs = (0..count)
                .map(|_| decode_tab(&mut decoder, &mut sessions))
                .collect::<Result<Vec<_>>>()?;
            validate_carried_tabs(&tabs)?;
            SubscriptionMessage::Tabs(Tabs { workspace, tabs })
        }
        EVENT => {
            let event = Event {
                seq: decoder.u64()?,
                change: decode_change(&mut decoder)?,
            };
            validate_change(&event.change)?;
            SubscriptionMessage::Event(event)
        }
        GAP => {
            let seq = decoder.u64()?;
            let reason = GapReason::from_wire_tag(decoder.byte()?, "gap reason")?;
            let snapshot = decode_snapshot(&mut decoder)?;
            validate_snapshot(&snapshot)?;
            SubscriptionMessage::Gap(Gap {
                seq,
                reason,
                snapshot,
            })
        }
        END => SubscriptionMessage::End(match decoder.byte()? {
            0 => {
                let generation = decoder.string("generation", MAX_ID_BYTES)?;
                generation_identity("generation", &generation)?;
                End::Ended { generation }
            }
            1 => End::TargetsGone,
            2 => End::TooSlow,
            3 => End::Updating,
            value => {
                return Err(Error::InvalidTag {
                    field: "end reason",
                    value,
                });
            }
        }),
        FAILURE => SubscriptionMessage::Failure(decode_failure(&mut decoder)?),
        value => return Err(Error::InvalidKind { value }),
    };
    decoder.finish()?;
    Ok(message)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::assert_wire_tags;
    use super::super::tests::{
        hex, largest_local, maximal_attention, maximal_pane, maximal_workspace_info, padded_name,
        pane, popup, round_trip,
    };
    use super::super::{
        Action, AttentionKind, AttentionRecord, BusyTerminal, Column, HEADER_BYTES, MAX_APP_BYTES,
        MAX_DIRECTORY_BYTES, MAX_ENDPOINT_BYTES, MAX_ENTRIES, MAX_ENTRY_ID_BYTES,
        MAX_MESSAGE_BYTES, MAX_NAME_BYTES, MAX_PANE_LABEL_BYTES, MAX_PANE_NAME_BYTES,
        MAX_STATUS_MESSAGE_BYTES, MAX_TITLE_BYTES, Request, TargetId, decode_request,
        encode_request,
    };
    use super::*;

    #[test]
    fn unit_enums_keep_their_wire_tags() {
        assert_wire_tags!(WorkspaceChange: 0; Created, Renamed, Closed, Shown, Registered, RegistrationFailed);
        assert_wire_tags!(TabChange: 0; Created, Moved, Directory, Closed, Activated);
        assert_wire_tags!(PaneChange: 0; Created, Moved, Renamed, Ended, Closed, Selected);
        assert_wire_tags!(PopupChange: 0; Created, Shown, Hidden, Closed);
        assert_wire_tags!(GapReason: 0; Overflow);
    }

    fn tab(id: &str, panes: &[&str]) -> Tab {
        Tab {
            inert: false,
            id: id.into(),
            directory: b"/".to_vec(),
            pending: false,
            selected_pane: Some(panes[0].into()),
            selected_popup: None,
            columns: vec![Column {
                panes: panes.iter().map(|id| pane(id)).collect(),
                expanded: panes[0].into(),
            }],
            popups: vec![],
            attention_rollup: None,
        }
    }

    fn target(workspace: &str, tab: &str, id: TargetId) -> TerminalTarget {
        TerminalTarget {
            workspace: workspace.into(),
            tab: tab.into(),
            id,
            terminal: "s1".into(),
        }
    }

    fn attention(state: AttentionState) -> Attention {
        Attention {
            state,
            record: Some(AttentionRecord {
                kind: (state == AttentionState::NeedsInput).then_some(AttentionKind::Question),
                progress: None,
                app: "claude".into(),
                name: String::new(),
                title: "Continue?".into(),
                message: String::new(),
                changed_at: 7,
                stale: false,
                others: 0,
            }),
        }
    }

    fn entry(id: &str, persistent_id: &str, recency: u8) -> WorkspaceEntry {
        WorkspaceEntry {
            workspace: WorkspaceInfo {
                id: id.into(),
                persistent_id: Some(format!("ps-{persistent_id}")),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency,
            },
            active_tab: "t1".into(),
        }
    }

    fn window_snapshot() -> WindowSnapshot {
        WindowSnapshot {
            checkpoint_failure: None,
            recovery: None,
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspaces: vec![entry(
                "s1",
                "0123456789abcdef0123456789abcdef0000000000000001",
                0,
            )],
            attention_queue: vec![QueueItem {
                workspace: "s1".into(),
                tab: "t1".into(),
                target: "p1".into(),
                state: AttentionState::NeedsInput,
            }],
            busy: None,
            tab_messages: 1,
        }
    }

    fn subscribed(snapshot: Option<WindowSnapshot>) -> SubscriptionMessage {
        SubscriptionMessage::Subscribed(Subscribed {
            stream: "g1.1700000000000".into(),
            seq: 41,
            generation: "g1-00000000000000000000000000000001".into(),
            window: None,
            caller: None,
            snapshot,
        })
    }

    fn column_order(panes: &[&str], expanded: &str) -> ColumnOrder {
        ColumnOrder {
            panes: panes.iter().map(|id| id.to_string()).collect(),
            expanded: expanded.into(),
        }
    }

    fn carried_tabs(workspace: &str, tabs: Vec<Tab>) -> SubscriptionMessage {
        SubscriptionMessage::Tabs(Tabs {
            workspace: workspace.into(),
            tabs,
        })
    }

    fn gap_message(seq: u64, snapshot: WindowSnapshot) -> SubscriptionMessage {
        SubscriptionMessage::Gap(Gap {
            seq,
            reason: GapReason::Overflow,
            snapshot,
        })
    }

    fn event(change: Change) -> SubscriptionMessage {
        SubscriptionMessage::Event(Event { seq: 42, change })
    }

    fn t2_event(change: TabChange, tabs: Option<Vec<String>>) -> SubscriptionMessage {
        event(Change::Tab {
            change,
            workspace: "s1".into(),
            tab: tab("t2", &["p3"]),
            tabs,
        })
    }

    fn agent_popup_event(change: PopupChange, chosen: bool) -> SubscriptionMessage {
        event(Change::Popup {
            change,
            workspace: "s1".into(),
            tab: "t1".into(),
            popup: popup("u1", "agent"),
            chosen,
        })
    }

    fn subscribe(filter: Filter, after: Option<Resume>) -> Request {
        Request {
            id: "r1".into(),
            caller: None,
            action: Action::Subscribe { filter, after },
        }
    }

    /// One sample per message form and change name.
    pub(in crate::v53) fn samples() -> Vec<SubscriptionMessage> {
        let mut samples = vec![
            subscribed(None),
            subscribed(Some(window_snapshot())),
            SubscriptionMessage::Subscribed(Subscribed {
                window: Some("w-0123abcd".into()),
                caller: Some(target("s1", "t1", TargetId::Pane("p1".into()))),
                ..match subscribed(None) {
                    SubscriptionMessage::Subscribed(subscribed) => subscribed,
                    _ => unreachable!(),
                }
            }),
            carried_tabs("s1", vec![tab("t1", &["p1", "p2"]), tab("t2", &["p3"])]),
            gap_message(90, window_snapshot()),
            SubscriptionMessage::End(End::Ended {
                generation: "g1-00000000000000000000000000000001".into(),
            }),
            SubscriptionMessage::End(End::TargetsGone),
            SubscriptionMessage::End(End::TooSlow),
            SubscriptionMessage::Failure(Failure {
                checkpoint: None,
                code: "subscriber-limit".into(),
                detail: "a supervisor serves at most 32 subscribers".into(),
            }),
        ];
        for change in [
            WorkspaceChange::Created,
            WorkspaceChange::Renamed,
            WorkspaceChange::Closed,
            WorkspaceChange::Shown,
            WorkspaceChange::Registered,
        ] {
            samples.push(event(Change::Workspace {
                change,
                workspace: entry("s2", "0123456789abcdef0123456789abcdef0000000000000002", 1),
            }));
        }
        let mut failed = entry("s2", "0123456789abcdef0123456789abcdef0000000000000002", 1);
        failed.workspace.persistent_id = None;
        failed.workspace.registration_error = Some(Failure {
            checkpoint: None,
            code: "registry-busy".into(),
            detail: "held".into(),
        });
        samples.push(event(Change::Workspace {
            change: WorkspaceChange::RegistrationFailed,
            workspace: failed,
        }));
        for change in [
            TabChange::Created,
            TabChange::Moved,
            TabChange::Directory,
            TabChange::Closed,
            TabChange::Activated,
        ] {
            samples.push(t2_event(
                change,
                change.carries_order().then(|| match change {
                    TabChange::Closed => vec!["t1".into()],
                    _ => vec!["t2".into(), "t1".into()],
                }),
            ));
        }
        for change in [
            PaneChange::Created,
            PaneChange::Moved,
            PaneChange::Renamed,
            PaneChange::Ended,
            PaneChange::Closed,
            PaneChange::Selected,
        ] {
            let closed = change == PaneChange::Closed;
            samples.push(event(Change::Pane {
                change,
                workspace: "s1".into(),
                tab: "t1".into(),
                pane: pane("p2"),
                column: 2,
                expanded: false,
                columns: vec![
                    column_order(&["p1"], "p1"),
                    column_order(if closed { &["p3"] } else { &["p3", "p2"] }, "p3"),
                ],
            }));
        }
        for change in [
            PopupChange::Created,
            PopupChange::Shown,
            PopupChange::Hidden,
            PopupChange::Closed,
        ] {
            samples.push(agent_popup_event(change, change != PopupChange::Hidden));
        }
        samples.extend([
            event(Change::Attention {
                target: target("s1", "t1", TargetId::Pane("p1".into())),
                previous: None,
                attention: Some(attention(AttentionState::NeedsInput)),
                closed: false,
            }),
            event(Change::Attention {
                target: target("s1", "t1", TargetId::Popup("u1".into())),
                previous: Some(AttentionState::Working),
                attention: None,
                closed: true,
            }),
            event(Change::Queue(window_snapshot().attention_queue)),
            event(Change::Queue(vec![])),
            event(Change::Busy {
                target: target("s1", "t1", TargetId::Pane("p1".into())),
                busy: true,
                name: Some("p1  cargo build".into()),
            }),
            event(Change::Busy {
                target: target("s1", "t1", TargetId::Popup("u1".into())),
                busy: false,
                name: None,
            }),
        ]);
        samples
    }

    #[test]
    fn subscribe_requests_round_trip_and_reject_forged_filters() {
        let filter = Filter {
            workspaces: vec![
                WorkspaceTarget::LocalId("s2".into()),
                WorkspaceTarget::Name("notes 🦀".into()),
            ],
            tabs: vec!["t1".into()],
            targets: vec!["p1".into(), "u1".into()],
            kinds: vec![EventKind::Attention, EventKind::Busy],
            states: vec![AttentionState::NeedsInput, AttentionState::Finished],
        };
        let after = Resume {
            stream: "g1.1700000000000".into(),
            seq: u64::MAX,
        };
        for request in [
            subscribe(Filter::default(), None),
            subscribe(filter.clone(), Some(after.clone())),
            Request {
                caller: Some("t-terminal".into()),
                ..subscribe(filter.clone(), None)
            },
        ] {
            let bytes = encode_request(&request).unwrap();
            assert_eq!(decode_request(&bytes).unwrap(), request);
        }
        // Every bound and identity rule holds on both sides.
        let too_many =
            |n: usize, prefix: &str| (0..n).map(|i| format!("{prefix}{i}")).collect::<Vec<_>>();
        let invalid = [
            Filter {
                workspaces: too_many(MAX_WORKSPACES + 1, "w")
                    .into_iter()
                    .map(WorkspaceTarget::Name)
                    .collect(),
                ..Filter::default()
            },
            Filter {
                tabs: too_many(MAX_FILTER_TABS + 1, "t"),
                ..Filter::default()
            },
            Filter {
                targets: too_many(MAX_FILTER_TARGETS + 1, "p"),
                ..Filter::default()
            },
            Filter {
                workspaces: vec![WorkspaceTarget::LocalId("s1".into()); 2],
                ..Filter::default()
            },
            Filter {
                workspaces: vec![WorkspaceTarget::Name("bad\nname".into())],
                ..Filter::default()
            },
            Filter {
                tabs: vec!["t 1".into()],
                ..Filter::default()
            },
            Filter {
                targets: vec!["p1".into(), "p1".into()],
                ..Filter::default()
            },
            Filter {
                kinds: vec![EventKind::Pane, EventKind::Pane],
                ..Filter::default()
            },
            Filter {
                states: vec![AttentionState::Idle, AttentionState::Idle],
                ..Filter::default()
            },
        ];
        for filter in invalid {
            let request = subscribe(filter, None);
            assert!(encode_request(&request).is_err(), "{request:?}");
            let mut payload = Encoder::default();
            payload.string(&request.id);
            payload.optional_string(request.caller.as_deref());
            let Action::Subscribe { filter, after } = &request.action else {
                unreachable!()
            };
            encode_subscribe(&mut payload, filter, after.as_ref());
            assert!(
                decode_request(&frame(super::super::REQUEST, payload.bytes).unwrap()).is_err(),
                "{request:?}"
            );
        }
        let bad_stream = subscribe(
            Filter::default(),
            Some(Resume {
                stream: "g1:7".into(),
                seq: 1,
            }),
        );
        assert!(encode_request(&bad_stream).is_err());

        // Forged kind and state tags, an absent state, and a bad resume flag.
        let base = encode_request(&subscribe(
            Filter {
                kinds: vec![EventKind::Busy],
                states: vec![AttentionState::Background],
                ..Filter::default()
            },
            None,
        ))
        .unwrap();
        // The tail is: kind count, kind, state count, state, resume flag.
        let tail = base.len() - 7;
        assert_eq!(hex(&base[tail..]), "010006010007".to_string() + "00");
        for (offset, value) in [(2, 9), (5, 0), (5, 8), (6, 2)] {
            let mut forged = base.clone();
            forged[tail + offset] = value;
            assert!(decode_request(&forged).is_err(), "{offset} {value}");
        }
    }

    #[test]
    fn c38_subscription_mapping_round_trips_and_rejects_duplicate_identities() {
        let mut snapshot = window_snapshot();
        let second = entry("s2", "fedcba9876543210fedcba98765432100000000000000001", 1);
        snapshot.workspaces.push(second.clone());
        let messages = |snapshot: WindowSnapshot| {
            [
                subscribed(Some(snapshot.clone())),
                gap_message(90, snapshot),
            ]
        };
        for message in messages(snapshot.clone()) {
            let bytes = encode_subscription_message(&message).unwrap();
            assert_eq!(decode_subscription_message(&bytes).unwrap(), message);
        }
        snapshot.workspaces[1].workspace.persistent_id =
            snapshot.workspaces[0].workspace.persistent_id.clone();
        for message in messages(snapshot) {
            assert_rejected(&message);
        }
        let mut bad = second;
        bad.workspace.persistent_id = Some(String::new());
        let message = event(Change::Workspace {
            change: WorkspaceChange::Renamed,
            workspace: bad,
        });
        assert_rejected(&message);
    }

    #[test]
    fn subscription_messages_are_not_responses() {
        // The round trip of every sample is the laws' `eonw_values_round_trip`.
        let bytes = encode_subscription_message(&subscribed(None)).unwrap();
        assert!(super::super::decode_response(&bytes).is_err());
        let ended =
            super::super::encode_response(&super::super::Response::Ended(super::super::Ended {
                generation: "g1-00000000000000000000000000000001".into(),
            }))
            .unwrap();
        assert!(decode_subscription_message(&ended).is_err());
    }

    #[test]
    fn registration_events_require_the_state_they_claim_on_both_sides() {
        let mut registered = entry("s1", &"a".repeat(48), 0);
        registered.workspace.persistent_id = None;
        for message in [
            event(Change::Workspace {
                change: WorkspaceChange::Registered,
                workspace: registered,
            }),
            event(Change::Workspace {
                change: WorkspaceChange::RegistrationFailed,
                workspace: entry("s1", &"a".repeat(48), 0),
            }),
        ] {
            assert_rejected(&message);
        }
    }

    #[test]
    fn c38_pending_registration_and_errors_reach_initial_gap_and_events() {
        let mut snapshot = window_snapshot();
        snapshot.workspaces[0].workspace.persistent_id = None;
        snapshot.workspaces[0].workspace.registration_error = Some(Failure {
            checkpoint: None,
            code: "registry-busy".into(),
            detail: "held".into(),
        });
        for message in [
            subscribed(Some(snapshot.clone())),
            gap_message(90, snapshot.clone()),
            event(Change::Workspace {
                change: WorkspaceChange::RegistrationFailed,
                workspace: snapshot.workspaces[0].clone(),
            }),
        ] {
            assert_eq!(
                decode_subscription_message(&encode_subscription_message(&message).unwrap())
                    .unwrap(),
                message
            );
        }
        for length in [48, 49] {
            snapshot.workspaces[0].workspace.persistent_id =
                Some(format!("ps-{}", "a".repeat(length)));
            let message = event(Change::Workspace {
                change: WorkspaceChange::Registered,
                workspace: snapshot.workspaces[0].clone(),
            });
            assert_eq!(encode_subscription_message(&message).is_ok(), length == 48);
            assert_eq!(
                decode_subscription_message(&forge(&message)).is_ok(),
                length == 48
            );
        }
        snapshot.workspaces[0].workspace.persistent_id = None;
        snapshot.workspaces[0]
            .workspace
            .registration_error
            .as_mut()
            .unwrap()
            .detail = "a".repeat(super::super::MAX_DETAIL_BYTES + 1);
        let message = subscribed(Some(snapshot));
        assert_rejected(&message);
    }

    fn assert_rejected(message: &SubscriptionMessage) {
        assert!(encode_subscription_message(message).is_err());
        assert!(decode_subscription_message(&forge(message)).is_err());
    }

    /// Encodes `message` without its validation, as a forging peer would.
    fn forge(message: &SubscriptionMessage) -> Vec<u8> {
        let mut payload = Encoder::default();
        let kind = match message {
            SubscriptionMessage::Event(event) => {
                payload.bytes.extend_from_slice(&event.seq.to_le_bytes());
                encode_change(&mut payload, &event.change).unwrap();
                EVENT
            }
            SubscriptionMessage::Gap(gap) => {
                payload.bytes.extend_from_slice(&gap.seq.to_le_bytes());
                payload.byte(0);
                encode_snapshot(&mut payload, &gap.snapshot);
                GAP
            }
            SubscriptionMessage::Tabs(tabs) => {
                payload.string(&tabs.workspace);
                payload.count(tabs.tabs.len());
                for tab in &tabs.tabs {
                    encode_layout(&mut payload, tab).unwrap();
                    encode_wire_tab(&mut payload, tab);
                }
                TABS
            }
            SubscriptionMessage::Subscribed(subscribed) => {
                payload.string(&subscribed.stream);
                payload
                    .bytes
                    .extend_from_slice(&subscribed.seq.to_le_bytes());
                payload.string(&subscribed.generation);
                payload.optional_string(subscribed.window.as_deref());
                encode_caller(&mut payload, subscribed.caller.as_ref());
                payload.byte(1);
                encode_snapshot(&mut payload, subscribed.snapshot.as_ref().unwrap());
                SUBSCRIBED
            }
            _ => unreachable!(),
        };
        frame(kind, payload.bytes).unwrap()
    }

    #[test]
    fn subscription_keeps_first_error() {
        for (id, field) in [("u1", "entry id"), ("", "surface id")] {
            let message = event(Change::Popup {
                change: PopupChange::Created,
                workspace: "s1".into(),
                tab: "t1".into(),
                popup: Popup {
                    session: String::new(),
                    ..popup(id, "")
                },
                chosen: false,
            });
            let error = Error::InvalidValue { field };
            assert_eq!(encode_subscription_message(&message), Err(error.clone()));
            assert_eq!(decode_subscription_message(&forge(&message)), Err(error));
        }
        let busy = BusyTerminal {
            target: target("s1", "t1", TargetId::Pane("p1".into())),
            name: "p1".into(),
        };
        let invalid = BusyTerminal {
            name: String::new(),
            ..busy.clone()
        };
        let message = subscribed(Some(WindowSnapshot {
            busy: Some(vec![busy, invalid]),
            ..window_snapshot()
        }));
        let error = Error::InvalidValue {
            field: "busy terminals",
        };
        assert_eq!(encode_subscription_message(&message), Err(error.clone()));
        assert_eq!(decode_subscription_message(&forge(&message)), Err(error));
    }

    #[test]
    fn subscription_messages_reject_invalid_values_on_both_sides() {
        let gap = |change: &dyn Fn(&mut WindowSnapshot)| {
            let mut snapshot = window_snapshot();
            change(&mut snapshot);
            gap_message(1, snapshot)
        };
        let placed = |change: PaneChange, column: usize, expanded: bool, columns| {
            event(Change::Pane {
                change,
                workspace: "s1".into(),
                tab: "t1".into(),
                pane: pane("p2"),
                column,
                expanded,
                columns,
            })
        };
        let pane_event = |change, columns| placed(change, 1, false, columns);
        let busy_event = |busy, name: Option<&str>| {
            event(Change::Busy {
                target: target("s1", "t1", TargetId::Pane("p1".into())),
                busy,
                name: name.map(str::to_owned),
            })
        };

        let mut duplicate_surface = tab("t2", &["p1"]);
        duplicate_surface.columns[0].panes[0].session = "sp1".into();
        let mut rollup = tab("t1", &["p1"]);
        rollup.attention_rollup = Some(AttentionState::Idle);
        let invalid = [
            gap(&|s| s.attention_queue[0].state = AttentionState::Working),
            gap(&|s| s.attention_queue[0].workspace = "s01".into()),
            gap(&|s| {
                s.workspaces.push(entry(
                    "s1",
                    "0123456789abcdef0123456789abcdef0000000000000002",
                    1,
                ))
            }),
            gap(&|s| {
                s.workspaces.push(entry(
                    "s2",
                    "0123456789abcdef0123456789abcdef0000000000000002",
                    0,
                ))
            }),
            gap(&|s| s.workspaces[0].workspace.recency = MAX_WORKSPACES as u8),
            gap(&|s| s.workspaces[0].workspace.tab_count = 0),
            gap(&|s| s.workspaces[0].active_tab = "t 1".into()),
            gap(&|s| s.tab_messages = MAX_WORKSPACES + 1),
            gap(&|s| {
                s.workspaces = (1..=MAX_WORKSPACES + 1)
                    .map(|n| entry(&format!("s{n}"), &format!("{n:0128x}"), (n - 1) as u8))
                    .collect()
            }),
            carried_tabs("s1", vec![tab("t1", &["p1"]), duplicate_surface]),
            carried_tabs("s1", vec![rollup]),
            carried_tabs("t1", vec![tab("t1", &["p1"])]),
            t2_event(TabChange::Moved, None),
            t2_event(TabChange::Activated, Some(vec!["t2".into()])),
            t2_event(TabChange::Created, Some(vec!["t1".into()])),
            t2_event(TabChange::Closed, Some(vec!["t2".into()])),
            t2_event(TabChange::Moved, Some(vec!["t2".into(), "t2".into()])),
            pane_event(PaneChange::Moved, vec![column_order(&["p1"], "p1")]),
            pane_event(PaneChange::Closed, vec![column_order(&["p1", "p2"], "p1")]),
            pane_event(
                PaneChange::Selected,
                vec![column_order(&["p2"], "p2"), column_order(&["p2"], "p2")],
            ),
            pane_event(
                PaneChange::Selected,
                vec![column_order(&["p2"], "p2"); MAX_COLUMNS + 1],
            ),
            pane_event(
                PaneChange::Selected,
                vec![column_order(&["p2"], "p2"), column_order(&[], "p3")],
            ),
            event(Change::Attention {
                target: target("s1", "t1", TargetId::Pane("p 1".into())),
                previous: None,
                attention: None,
                closed: false,
            }),
            event(Change::Attention {
                target: target("s1", "t1", TargetId::Pane("p1".into())),
                previous: None,
                attention: Some(Attention {
                    state: AttentionState::Working,
                    record: None,
                }),
                closed: false,
            }),
            event(Change::Queue(vec![QueueItem {
                state: AttentionState::Idle,
                ..window_snapshot().attention_queue[0].clone()
            }])),
            event(Change::Popup {
                change: PopupChange::Shown,
                workspace: "s1".into(),
                tab: "t1".into(),
                popup: popup("u1", ""),
                chosen: false,
            }),
            event(Change::Pane {
                change: PaneChange::Renamed,
                workspace: "s1".into(),
                tab: "t1".into(),
                pane: Pane {
                    label: "p2 x".into(),
                    ..pane("p2")
                },
                column: 1,
                expanded: true,
                columns: vec![column_order(&["p2"], "p2")],
            }),
            // The pane's place must match `columns` unless it closed.
            placed(
                PaneChange::Moved,
                0,
                false,
                vec![column_order(&["p2"], "p2")],
            ),
            placed(PaneChange::Closed, 5, false, vec![]),
            placed(
                PaneChange::Moved,
                2,
                true,
                vec![column_order(&["p2"], "p2"), column_order(&["p1"], "p1")],
            ),
            placed(
                PaneChange::Selected,
                1,
                false,
                vec![column_order(&["p2"], "p2")],
            ),
            placed(
                PaneChange::Selected,
                1,
                true,
                vec![column_order(&["p1", "p2"], "p1")],
            ),
            // A busy name exactly while busy, as a busy list names it.
            busy_event(true, None),
            busy_event(false, Some("p1")),
            busy_event(true, Some("")),
            busy_event(true, Some("p1\tvim")),
            gap(&|s| {
                s.busy = Some(vec![
                    BusyTerminal {
                        target: target("s1", "t1", TargetId::Pane("p1".into())),
                        name: "p1".into(),
                    };
                    2
                ])
            }),
        ];
        for message in invalid {
            assert!(
                encode_subscription_message(&message).is_err(),
                "{message:?}"
            );
            // Pane events whose expanded pane is in no column cannot be
            // forged by index; every other case decodes to the same refusal.
            if let SubscriptionMessage::Event(Event {
                change: Change::Pane { columns, .. },
                ..
            }) = &message
                && columns
                    .iter()
                    .any(|column| !column.panes.contains(&column.expanded))
            {
                continue;
            }
            assert!(
                decode_subscription_message(&forge(&message)).is_err(),
                "{message:?}"
            );
        }
        // Subscribed carries the same snapshot rules, and its own.
        let mut bad = window_snapshot();
        bad.attention_queue[0].state = AttentionState::Background;
        let message = subscribed(Some(bad));
        assert_rejected(&message);
        for message in [
            SubscriptionMessage::Subscribed(Subscribed {
                window: Some("default".into()),
                ..match subscribed(None) {
                    SubscriptionMessage::Subscribed(subscribed) => subscribed,
                    _ => unreachable!(),
                }
            }),
            SubscriptionMessage::Subscribed(Subscribed {
                stream: "g1:1".into(),
                ..match subscribed(None) {
                    SubscriptionMessage::Subscribed(subscribed) => subscribed,
                    _ => unreachable!(),
                }
            }),
            carried_tabs("s1", vec![]),
            SubscriptionMessage::End(End::Ended {
                generation: String::new(),
            }),
        ] {
            assert!(
                encode_subscription_message(&message).is_err(),
                "{message:?}"
            );
        }
        // Unknown tags, kinds and trailing bytes.
        let end = encode_subscription_message(&SubscriptionMessage::End(End::TooSlow)).unwrap();
        let mut forged = end.clone();
        forged[HEADER_BYTES] = 4;
        assert!(decode_subscription_message(&forged).is_err());
        let mut forged = end.clone();
        forged[6] = 141;
        assert!(decode_subscription_message(&forged).is_err());
        let mut forged = end.clone();
        forged.push(0);
        forged[8] += 1;
        assert!(decode_subscription_message(&forged).is_err());
        let busy = encode_subscription_message(&event(Change::Busy {
            target: target("s1", "t1", TargetId::Pane("p1".into())),
            busy: false,
            name: None,
        }))
        .unwrap();
        for (offset, value) in [
            (HEADER_BYTES + 8, 9),
            (busy.len() - 2, 2),
            (busy.len() - 1, 2),
        ] {
            let mut forged = busy.clone();
            forged[offset] = value;
            assert!(decode_subscription_message(&forged).is_err(), "{offset}");
        }
    }

    #[test]
    fn subscription_messages_keep_their_wire_bytes() {
        let confirmed = entry("s1", &"a".repeat(48), 0);
        let mut failed = confirmed.clone();
        failed.workspace.persistent_id = None;
        failed.workspace.registration_error = Some(Failure {
            checkpoint: None,
            code: "registry-busy".into(),
            detail: "held".into(),
        });
        for (change, workspace, expected) in [
            (
                WorkspaceChange::Registered,
                confirmed,
                "454f4e5735008a004e0000002a0000000000000000040200733101330070732d61616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616100000100000002007431",
            ),
            (
                WorkspaceChange::RegistrationFailed,
                failed,
                "454f4e5735008a002e0000002a0000000000000000050200733100010d0072656769737472792d62757379040068656c64000100000002007431",
            ),
        ] {
            let message = event(Change::Workspace { change, workspace });
            let bytes = encode_subscription_message(&message).unwrap();
            assert_eq!(hex(&bytes), expected);
            assert_eq!(decode_subscription_message(&bytes).unwrap(), message);
        }
        let request = subscribe(
            Filter {
                workspaces: vec![WorkspaceTarget::LocalId("s2".into())],
                tabs: vec!["t1".into()],
                targets: vec!["p1".into()],
                kinds: vec![EventKind::Attention],
                states: vec![AttentionState::NeedsInput],
            },
            Some(Resume {
                stream: "g1.7".into(),
                seq: 5,
            }),
        );
        assert_eq!(
            hex(&encode_request(&request).unwrap()),
            "454f4e57350001002e0000000200723100280100020200733201000200743101000200703101000401000101040067312e370500000000000000"
        );
        let attention_event = event(Change::Attention {
            target: target("s1", "t1", TargetId::Pane("p1".into())),
            previous: Some(AttentionState::Working),
            attention: Some(attention(AttentionState::NeedsInput)),
            closed: false,
        });
        let tab_event = t2_event(TabChange::Moved, Some(vec!["t2".into(), "t1".into()]));
        let pane_event = event(Change::Pane {
            change: PaneChange::Moved,
            workspace: "s1".into(),
            tab: "t1".into(),
            pane: pane("p2"),
            column: 1,
            expanded: true,
            columns: vec![column_order(&["p1", "p2"], "p2")],
        });
        let popup_event = agent_popup_event(PopupChange::Shown, true);
        let busy_event = event(Change::Busy {
            target: target("s1", "t1", TargetId::Pane("p1".into())),
            busy: true,
            name: Some("p1  vim".into()),
        });
        for (message, expected) in [
            (
                subscribed(None),
                "454f4e573500880042000000100067312e313730303030303030303030302900000000000000230067312d3030303030303030303030303030303030303030303030303030303030303031000000",
            ),
            (
                subscribed(Some(window_snapshot())),
                "454f4e5735008800e6000000100067312e313730303030303030303030302900000000000000230067312d303030303030303030303030303030303030303030303030303030303030303100000101000200733101330070732d30313233343536373839616263646566303132333435363738396162636465663030303030303030303030303030303100000100000002007431010002007331020074310200703101000100230067312d3030303030303030303030303030303030303030303030303030303030303031230067312d30303030303030303030303030303030303030303030303030303030303030310000",
            ),
            (
                carried_tabs("s1", vec![tab("t1", &["p1"])]),
                "454f4e5735008900370000000200733101000100010000000200743101002f0000010200703100010002007031030073703103002f7031010200703100000000000000",
            ),
            (
                attention_event,
                "454f4e5735008a00400000002a00000000000000040200733102007431000200703102007331040102ff0600636c6175646500000900436f6e74696e75653f00000700000000000000000000",
            ),
            (
                tab_event,
                "454f4e5735008a00490000002a000000000000000101020073310100010000000200743201002f0000010200703300010002007033030073703303002f703301020070330000000000000002000200743202007431",
            ),
            (
                pane_event,
                "454f4e5735008a00390000002a000000000000000201020073310200743102007032030073703203002f703201020070320000000001010100020002007031020070320100",
            ),
            (
                popup_event,
                "454f4e5735008a002d0000002a00000000000000030102007331020074310200753105006167656e74030073753103002f7531000000000001",
            ),
            (
                busy_event,
                "454f4e5735008a00250000002a00000000000000060200733102007431000200703102007331010107007031202076696d",
            ),
            (
                gap_message(90, window_snapshot()),
                "454f4e5735008b00ad0000005a000000000000000001000200733101330070732d30313233343536373839616263646566303132333435363738396162636465663030303030303030303030303030303100000100000002007431010002007331020074310200703101000100230067312d3030303030303030303030303030303030303030303030303030303030303031230067312d30303030303030303030303030303030303030303030303030303030303030310000",
            ),
            (
                SubscriptionMessage::End(End::Ended {
                    generation: "g1-00000000000000000000000000000001".into(),
                }),
                "454f4e5735008c002600000000230067312d3030303030303030303030303030303030303030303030303030303030303031",
            ),
            (
                SubscriptionMessage::End(End::TargetsGone),
                "454f4e5735008c000100000001",
            ),
            (
                SubscriptionMessage::End(End::TooSlow),
                "454f4e5735008c000100000002",
            ),
        ] {
            assert_eq!(
                hex(&encode_subscription_message(&message).unwrap()),
                expected,
                "{message:?}"
            );
        }
    }

    #[test]
    fn every_legal_subscription_message_fits_the_frame_budget() {
        // Upper bounds from each field's largest form.
        let id = 2 + MAX_ID_BYTES;
        let attention_bytes = 3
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
        let pane_bytes = id
            + id
            + 2
            + MAX_ENDPOINT_BYTES
            + 1
            + 2
            + MAX_PANE_LABEL_BYTES
            + 1
            + 2
            + MAX_PANE_NAME_BYTES
            + 1
            + 2
            + MAX_PANE_NAME_BYTES
            + attention_bytes;
        let popup_bytes =
            id + 2 + MAX_ENTRY_ID_BYTES + id + 2 + MAX_ENDPOINT_BYTES + attention_bytes;
        let pane_bytes = pane_bytes + 2;
        let popup_bytes = popup_bytes
            + 2
            + 1
            + 1
            + 2
            + super::super::MAX_LABEL_BYTES
            + 1
            + 2
            + super::super::MAX_RECOVERED_SOCKET_BYTES;
        let surface = pane_bytes.max(popup_bytes);
        // A tab's layout and own fields.
        let tab_bytes =
            2 + MAX_COLUMNS * 4 + id + 2 + MAX_DIRECTORY_BYTES + 1 + 2 * (1 + id) + 2 + 2 + 1;
        let target_bytes = 4 * id + 1;
        let queue_bytes = 2 + MAX_SESSIONS * (3 * id + 1);
        let workspace_bytes = 2 * id
            + 2
            + id
            + 2
            + super::super::MAX_DETAIL_BYTES
            + 1
            + 2
            + super::super::MAX_WORKSPACE_NAME_BYTES
            + 2
            + 1
            + 1
            + id;
        let snapshot_bytes = 2
            + MAX_WORKSPACES * workspace_bytes
            + queue_bytes
            + 1
            + 2
            + MAX_SESSIONS * (target_bytes + 2 + MAX_PANE_LABEL_BYTES)
            + 2;

        // A window holds one tab per terminal, so its tabs cannot share one
        // frame: hence one TABS message per workspace.
        assert!(MAX_SESSIONS * (tab_bytes + surface) > MAX_MESSAGE_BYTES);
        let snapshot_bytes = snapshot_bytes + super::super::tests::recovery_fields_bound() + 2 * 37;
        let tab_bytes = tab_bytes + 1;
        let tabs_bound = HEADER_BYTES + id + 2 + MAX_TABS * tab_bytes + MAX_SESSIONS * surface;
        let subscribed_bound =
            HEADER_BYTES + id + 8 + id + 1 + id + 1 + target_bytes + 1 + snapshot_bytes;
        let gap_bound = HEADER_BYTES + 8 + 1 + snapshot_bytes;
        let event_head = HEADER_BYTES + 8 + 1;
        let tab_event_bound =
            event_head + 1 + id + tab_bytes + MAX_SESSIONS * surface + 2 + MAX_TABS * id;
        let pane_event_bound =
            event_head + 1 + 2 * id + pane_bytes + 2 + 2 + MAX_COLUMNS * 4 + MAX_SESSIONS * id;
        let queue_event_bound = event_head + queue_bytes;
        let other_event_bound = event_head
            + super::super::tests::recovery_fields_bound()
                .max(1 + workspace_bytes)
                .max(1 + 2 * id + popup_bytes + 1)
                .max(target_bytes + 1 + attention_bytes)
                .max(target_bytes + 1 + 1 + 2 + MAX_PANE_LABEL_BYTES);
        let largest_event = tab_event_bound
            .max(pane_event_bound)
            .max(queue_event_bound)
            .max(other_event_bound);
        for bound in [tabs_bound, subscribed_bound, gap_bound, largest_event] {
            assert!(bound <= MAX_MESSAGE_BYTES, "{bound}");
        }
        assert_eq!(largest_event, tab_event_bound);

        let attention = maximal_attention();
        let long_pane = |n| maximal_pane(n, attention.clone());
        // `columns` columns of `per_column` panes, numbered from `first`.
        let long_tab = |t: usize, first: usize, columns: usize, per_column: usize| {
            let columns: Vec<_> = (0..columns)
                .map(|c| {
                    let panes: Vec<_> = (0..per_column)
                        .map(|i| long_pane(first + c * per_column + i))
                        .collect();
                    Column {
                        expanded: panes[0].id.clone(),
                        panes,
                    }
                })
                .collect();
            Tab {
                inert: false,
                id: largest_local("t", t),
                directory: vec![b'/'; MAX_DIRECTORY_BYTES],
                pending: false,
                selected_pane: Some(columns[0].expanded.clone()),
                selected_popup: None,
                columns,
                popups: vec![],
                attention_rollup: Some(AttentionState::NeedsInput),
            }
        };
        let check = |message: &SubscriptionMessage, bound: usize| {
            let bytes = encode_subscription_message(message).unwrap();
            assert!(bytes.len() <= bound, "{} > {bound}", bytes.len());
            assert_eq!(&decode_subscription_message(&bytes).unwrap(), message);
        };
        let long_workspace = "s".to_string() + &u64::MAX.to_string();

        // One workspace's most tabs, each with the most columns, holding the
        // window's every terminal.
        let per_tab = MAX_SESSIONS / MAX_TABS;
        let mut tabs = Tabs {
            workspace: long_workspace.clone(),
            tabs: (0..MAX_TABS)
                .map(|t| long_tab(t, t * per_tab, MAX_COLUMNS, per_tab / MAX_COLUMNS))
                .collect(),
        };
        check(&SubscriptionMessage::Tabs(tabs.clone()), tabs_bound);
        // Neither side lets a TABS message past the session bound.
        tabs.tabs[0].columns[0].panes.push(long_pane(MAX_SESSIONS));
        let message = SubscriptionMessage::Tabs(tabs);
        assert_rejected(&message);

        // The longest snapshot head, with the longest caller.
        let long_target = |n: usize| TerminalTarget {
            workspace: long_workspace.clone(),
            tab: largest_local("t", 0),
            id: TargetId::Popup(largest_local("u", n)),
            terminal: padded_name("s", n, MAX_ID_BYTES),
        };
        let snapshot = WindowSnapshot {
            checkpoint_failure: None,
            recovery: None,
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspaces: (1..=MAX_WORKSPACES)
                .map(|n| WorkspaceEntry {
                    workspace: maximal_workspace_info(n),
                    active_tab: largest_local("t", n),
                })
                .collect(),
            attention_queue: (0..MAX_SESSIONS)
                .map(|n| QueueItem {
                    workspace: long_workspace.clone(),
                    tab: largest_local("t", n / per_tab),
                    target: largest_local("p", n),
                    state: AttentionState::NeedsInput,
                })
                .collect(),
            busy: Some(
                (0..MAX_SESSIONS)
                    .map(|n| BusyTerminal {
                        target: long_target(n),
                        name: "🦀".repeat(MAX_PANE_LABEL_BYTES / 4),
                    })
                    .collect(),
            ),
            tab_messages: MAX_WORKSPACES,
        };
        check(
            &SubscriptionMessage::Subscribed(Subscribed {
                stream: "g".repeat(MAX_ID_BYTES),
                seq: u64::MAX,
                generation: "g1-00000000000000000000000000000001".into(),
                window: Some("w-0123abcd".into()),
                caller: Some(long_target(MAX_SESSIONS)),
                snapshot: Some(snapshot.clone()),
            }),
            subscribed_bound,
        );
        check(&gap_message(u64::MAX, snapshot.clone()), gap_bound);

        // The largest event: one tab holding every terminal, with the
        // longest tab order.
        let tab = long_tab(0, 0, MAX_COLUMNS, MAX_SESSIONS / MAX_COLUMNS);
        let mut order: Vec<_> = (1..MAX_TABS).map(|t| largest_local("t", t)).collect();
        order.push(tab.id.clone());
        check(
            &event(Change::Tab {
                change: TabChange::Moved,
                workspace: long_workspace.clone(),
                tab: tab.clone(),
                tabs: Some(order),
            }),
            tab_event_bound,
        );
        check(
            &event(Change::Pane {
                change: PaneChange::Created,
                workspace: long_workspace.clone(),
                tab: tab.id.clone(),
                pane: tab.columns[0].panes[0].clone(),
                column: 1,
                expanded: true,
                columns: tab
                    .columns
                    .iter()
                    .map(|column| ColumnOrder {
                        panes: column.panes.iter().map(|pane| pane.id.clone()).collect(),
                        expanded: column.expanded.clone(),
                    })
                    .collect(),
            }),
            pane_event_bound,
        );
        check(
            &event(Change::Queue(snapshot.attention_queue.clone())),
            queue_event_bound,
        );
    }

    #[test]
    fn carried_tabs_bound_their_popups_on_both_sides() {
        let with_popups = |count: usize| {
            let mut tab = tab("t1", &["p1"]);
            tab.popups = (0..count)
                .map(|n| popup(&format!("u{}", n + 1), &format!("e{n}")))
                .collect();
            tab
        };
        let fits = carried_tabs("s1", vec![with_popups(MAX_ENTRIES)]);
        round_trip(
            &fits,
            encode_subscription_message,
            decode_subscription_message,
        );
        for over in [
            carried_tabs("s1", vec![with_popups(MAX_ENTRIES + 1)]),
            event(Change::Tab {
                change: TabChange::Directory,
                workspace: "s1".into(),
                tab: with_popups(MAX_ENTRIES + 1),
                tabs: None,
            }),
        ] {
            assert_rejected(&over);
        }
    }
    #[test]
    fn updating_has_exact_bytes_and_rejects_unknown_or_partial_endings() {
        let message = SubscriptionMessage::End(End::Updating);
        let bytes = [0x45, 0x4f, 0x4e, 0x57, 53, 0, 140, 0, 1, 0, 0, 0, 3];
        assert_eq!(encode_subscription_message(&message).unwrap(), bytes);
        assert_eq!(decode_subscription_message(&bytes).unwrap(), message);
        let mut unknown = bytes;
        unknown[12] = 4;
        assert!(decode_subscription_message(&unknown).is_err());
        assert!(decode_subscription_message(&bytes[..12]).is_err());
        let mut trailing = bytes.to_vec();
        trailing[8] = 2;
        trailing.push(0);
        assert!(decode_subscription_message(&trailing).is_err());
    }
}
