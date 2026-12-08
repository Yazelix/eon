//! Agent attention (EON-C31): polls the program status of every pane and
//! popup terminal off the request path and derives what needs input, what has
//! finished and what has been seen. Orbit owns the records; this owns their
//! meaning.

mod helpers;
mod trust;

use super::sessions::{self, ProgramStatusRead, RunningSession, VisibleRead};
use eon_workspace_protocol::v53::{
    self as eonw, Action, AttentionKind, AttentionRecord, AttentionState as State, Sidebar,
    Snapshot,
};
use orbit_protocol::management::{
    Foreground, ProgramKind, ProgramRecord, ProgramState, ProgramStatus,
};
use std::{
    cmp::Reverse,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicU8, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// At most 2 Hz.
const POLL_INTERVAL: Duration = Duration::from_millis(500);
const POLL_DEADLINE: Duration = Duration::from_millis(250);
/// Negative trust-dialog reprobes run at most 1 Hz per eligible terminal.
const TRUST_REPROBE_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const STALE_AFTER: Duration = Duration::from_secs(3);
const AGENT_ENTRY: &str = "agent";
/// Popups whose work is short and rare, so they never count busy (EON-C11).
const IDLE_ENTRIES: [&str; 2] = ["files", "git"];

/// A pane or popup terminal, in window order: workspace by workspace, tab by
/// tab, panes column by column, then popups.
pub(super) struct Target {
    workspace: usize,
    tab: usize,
    position: usize,
    /// The pane id, or the popup instance.
    id: String,
    session: String,
    /// A popup's entry; None for a pane.
    entry: Option<String>,
}

impl Target {
    fn agent(&self) -> bool {
        self.entry.as_deref() == Some(AGENT_ENTRY)
    }

    fn placement<'a>(&self, workspaces: &'a [Snapshot]) -> (&'a Snapshot, &'a eonw::Tab) {
        let workspace = &workspaces[self.workspace];
        (workspace, &workspace.tabs[self.tab])
    }

    fn pane<'a>(&self, tab: &'a eonw::Tab) -> Option<&'a eonw::Pane> {
        tab.panes().find(|pane| pane.id == self.id)
    }

    fn popup_label<'a>(&self, workspace: &'a Snapshot) -> Option<&'a str> {
        let entry = self.entry.as_deref()?;
        workspace
            .entries
            .iter()
            .find(|item| item.id == entry)
            .map(|item| item.label.as_str())
            .or_else(|| {
                workspace.tabs[self.tab]
                    .popups
                    .iter()
                    .find(|popup| popup.id == self.id)
                    .and_then(|popup| popup.saved_label.as_deref())
            })
    }

    /// The notice uses explicit names, without the terminal-derived pane label.
    pub(super) fn notice_location(&self, workspaces: &[Snapshot], names: bool) -> String {
        let (workspace, tab) = self.placement(workspaces);
        if !names {
            return format!("{} · {} · {}", workspace.workspace, tab.id, self.id);
        }
        let session = workspace
            .workspaces
            .first()
            .and_then(|session| session.name.as_deref())
            .unwrap_or(&workspace.workspace);
        let directory = Path::new(OsStr::from_bytes(&tab.directory));
        let tab_name = directory
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|&character| eonw::pane_label_character(character))
            .collect::<String>();
        let tab_name = if tab_name.is_empty() {
            &tab.id
        } else {
            &tab_name
        };
        let name = match self.entry {
            Some(_) => self.popup_label(workspace),
            None => self.pane(tab).and_then(|pane| pane.pinned_name.as_deref()),
        }
        .unwrap_or(&self.id);
        format!("{session} · {tab_name} · {name}")
    }
}

/// The pane and popup terminals of every workspace, given in window order,
/// and the session of the focused one: the shown
/// popup, else the selected pane, of the shown workspace's active tab
/// (EON-C33). A pending tab's pair is never a target until its tab commits
/// (EON-C31).
pub(super) fn targets(workspaces: &[Snapshot]) -> (Vec<Target>, Option<String>) {
    let mut targets = Vec::new();
    let mut focus = None;
    for (workspace, snapshot) in workspaces.iter().enumerate() {
        let shown = snapshot.workspace == snapshot.active_workspace;
        for (index, tab) in snapshot.tabs.iter().enumerate() {
            if tab.pending {
                continue;
            }
            let active = shown && tab.id == snapshot.active_tab;
            let panes = tab.panes().map(|pane| {
                let focused =
                    tab.selected_popup.is_none() && tab.selected_pane.as_ref() == Some(&pane.id);
                (
                    &pane.id,
                    &pane.session,
                    None,
                    focused,
                    pane.stopped_reason.is_none(),
                )
            });
            let popups = tab.popups.iter().map(|popup| {
                let focused = tab.selected_popup.as_ref() == Some(&popup.id);
                (
                    &popup.id,
                    &popup.session,
                    Some(&popup.entry),
                    focused,
                    popup.stopped_reason.is_none(),
                )
            });
            for (position, (id, session, entry, focused, live)) in panes.chain(popups).enumerate() {
                if !live {
                    continue;
                }
                if active && focused {
                    focus = Some(session.clone());
                }
                targets.push(Target {
                    workspace,
                    tab: index,
                    position,
                    id: id.clone(),
                    session: session.clone(),
                    entry: entry.cloned(),
                });
            }
        }
    }
    (targets, focus)
}

/// `target` as EON-C11 names a busy terminal: by a pane's label or a
/// popup's entry label.
pub(super) fn busy_terminal(workspaces: &[Snapshot], target: &Target) -> eonw::BusyTerminal {
    let (workspace, tab) = target.placement(workspaces);
    let (id, name) = match &target.entry {
        None => (
            eonw::TargetId::Pane(target.id.clone()),
            target
                .pane(tab)
                .map_or_else(|| target.id.clone(), |pane| pane.label.clone()),
        ),
        Some(entry) => (
            eonw::TargetId::Popup(target.id.clone()),
            target.popup_label(workspace).unwrap_or(entry).to_owned(),
        ),
    };
    eonw::BusyTerminal {
        target: eonw::TerminalTarget {
            workspace: workspace.workspace.clone(),
            tab: tab.id.clone(),
            id,
            terminal: target.session.clone(),
        },
        name,
    }
}

/// Record text without control characters, which Orbit already rejects
/// (ORB-C15) and EONW refuses to carry.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

#[derive(Clone, Copy)]
struct Raise {
    at: Instant,
    /// The change sequence it raised at.
    changed: u64,
    seen: bool,
    notified: bool,
}

struct Record {
    record: ProgramRecord,
    /// Fixed on first sight of this change sequence.
    changed_at: Instant,
    raise: Option<Raise>,
    blocked_notified: bool,
}

impl Record {
    /// Its normalized state, given whether its terminal runs `background`
    /// processes, and the time its order key uses: when it entered `blocked`,
    /// else its raise, else its change. Background masks a raise without
    /// seeing it.
    fn normalized(&self, background: bool) -> (State, Instant) {
        let unseen = self.raise.filter(|raise| !raise.seen);
        match (self.record.state, unseen) {
            (ProgramState::Blocked, _) => (State::NeedsInput, self.changed_at),
            (ProgramState::Error, Some(raise)) => (State::Error, raise.at),
            (ProgramState::Done | ProgramState::Idle, _) if background => {
                (State::Background, self.changed_at)
            }
            (ProgramState::Done | ProgramState::Idle, Some(raise)) => (State::Finished, raise.at),
            (ProgramState::Working, _) => (State::Working, self.changed_at),
            _ => (State::Idle, self.changed_at),
        }
    }
}

/// Active startup trust dialog detected from ORB-C17 visible text, with its own
/// freshness instant independent of `ProgramStatus` replies (EON-C31).
struct TrustState {
    record: Record,
    replied: Instant,
}

/// One terminal's last good reply.
struct Terminal {
    session: String,
    run: String,
    update: u64,
    count: u16,
    /// Its background process count (ORB-C15).
    background: u8,
    /// Which process group led its PTY when Orbit built the reply (ORB-C15).
    foreground: Foreground,
    /// The terminal title, which the attention carries as `name`.
    name: String,
    records: Vec<Record>,
    /// Records the reply omitted for size, kept while Orbit still holds them
    /// so their change times and seen raises survive until they return.
    omitted: Vec<Record>,
    notices: PendingNotices,
    replied: Instant,
    trust: Option<TrustState>,
    next_trust_probe: Instant,
    trust_quiet: bool,
}

impl Terminal {
    /// Whether this reply, at `now`, finds the shell's own group leading and
    /// is younger than the stale bound.
    fn idle_at(&self, now: Instant) -> bool {
        self.foreground == Foreground::Child && now.duration_since(self.replied) < STALE_AFTER
    }

    fn idle_agent_at(&self, now: Instant, default_shell: bool) -> bool {
        self.records.len() == usize::from(self.count)
            && now.duration_since(self.replied) < STALE_AFTER
            && self.most_urgent().map_or_else(
                || default_shell && self.idle_at(now),
                |(_, state, _, _)| state == State::Idle,
            )
    }

    fn trust_eligible(&self, target: &Target, default_shell: bool) -> bool {
        self.records.is_empty()
            && self.count == 0
            && !(default_shell && self.foreground == Foreground::Child)
            && !target
                .entry
                .as_deref()
                .is_some_and(|entry| IDLE_ENTRIES.contains(&entry))
    }

    fn clear_trust(&mut self) {
        if self.trust.take().is_some() {
            self.notices.discard(|finish| finish.is_none());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum NoticeKind {
    NeedsInput,
    Error,
    Finished,
}

#[derive(Default)]
pub(super) struct NoticeDispatch(AtomicU8);

impl NoticeDispatch {
    const QUEUED: u8 = 0;
    #[cfg(any(target_os = "linux", test))]
    const DISPATCHED: u8 = 1;
    const CANCELLED: u8 = 2;

    #[cfg(any(target_os = "linux", test))]
    pub(super) fn begin(&self) -> bool {
        self.claim(Self::DISPATCHED)
    }

    pub(super) fn cancel(&self) -> bool {
        self.claim(Self::CANCELLED)
    }

    fn claim(&self, state: u8) -> bool {
        self.0
            .compare_exchange(Self::QUEUED, state, Relaxed, Relaxed)
            .is_ok()
    }
}

struct OfferedNotice {
    dispatch: Weak<NoticeDispatch>,
    finish: Option<u64>,
}

#[derive(Default)]
struct PendingNotices(Vec<OfferedNotice>);

impl PendingNotices {
    fn cancel(
        &mut self,
        mut matches: impl FnMut(Option<u64>) -> bool,
        mut cancelled: impl FnMut(Option<u64>),
    ) {
        self.0.retain(|notice| {
            let Some(dispatch) = notice.dispatch.upgrade() else {
                return false;
            };
            if matches(notice.finish) {
                if dispatch.cancel() {
                    cancelled(notice.finish);
                }
                return false;
            }
            true
        });
    }

    fn discard(&mut self, matches: impl FnMut(Option<u64>) -> bool) {
        self.cancel(matches, |_| {});
    }
}

impl Drop for PendingNotices {
    fn drop(&mut self) {
        self.discard(|_| true);
    }
}

impl Terminal {
    /// The record of the highest-priority state; ties go to the most recent
    /// change. Its order time and freshness instant come with it.
    fn most_urgent(&self) -> Option<(&Record, State, Instant, Instant)> {
        self.records
            .iter()
            .map(|record| {
                let (state, at) = record.normalized(self.background > 0);
                (record, state, at, self.replied)
            })
            .chain(self.trust.as_ref().map(|trust| {
                let (state, at) = trust.record.normalized(false);
                (&trust.record, state, at, trust.replied)
            }))
            .min_by_key(|&(record, state, _, _)| (state, Reverse(record.record.changed)))
    }

    /// A `working` record that changed after an unseen finish shows the
    /// program busy again, so that finish counts as seen. Errors stay.
    fn see_finishes_before_work(&mut self) {
        let Some(working) = self
            .records
            .iter()
            .filter(|record| record.record.state == ProgramState::Working)
            .map(|record| record.record.changed)
            .max()
        else {
            return;
        };
        self.notices
            .discard(|finish| finish.is_some_and(|changed| changed < working));
        for record in self.records.iter_mut().chain(&mut self.omitted) {
            if let (ProgramState::Done | ProgramState::Idle, Some(raise)) =
                (record.record.state, record.raise.as_mut())
                && raise.changed < working
            {
                raise.seen = true;
            }
        }
    }

    fn see(&mut self) {
        self.notices.discard(|_| true);
        for record in self
            .records
            .iter_mut()
            .chain(&mut self.omitted)
            .chain(self.trust.as_mut().map(|trust| &mut trust.record))
        {
            if let Some(raise) = &mut record.raise {
                raise.seen = true;
            }
            // Viewing consumes the notice, not the blocked attention itself.
            if record.record.state == ProgramState::Blocked {
                record.blocked_notified = true;
            }
        }
    }

    fn hold_finishes(&mut self) {
        // Only a hold that wins before dispatch can restore eligibility.
        self.notices.cancel(
            |finish| finish.is_some(),
            |finish| {
                if let Some(raise) = self
                    .records
                    .iter_mut()
                    .chain(&mut self.omitted)
                    .filter_map(|record| record.raise.as_mut())
                    .find(|raise| Some(raise.changed) == finish)
                {
                    raise.notified = false;
                }
            },
        );
    }
}

/// What one terminal shows.
struct Shown<'a> {
    state: State,
    /// The terminal title; empty for unavailable.
    name: &'a str,
    /// The most urgent record; none for unavailable.
    record: Option<&'a ProgramRecord>,
    /// That record's fixed change time.
    changed_at: Option<Instant>,
    stale: bool,
    others: u16,
}

/// A queue entry's total order: class, fixed time, then workspace, tab and
/// terminal position.
pub(super) type Key = (State, Instant, usize, usize, usize);

pub(super) struct Attention {
    terminals: Vec<Terminal>,
    /// Adopted Orbit runs and their first reply's notification baseline.
    recovered: Vec<(String, Option<u64>)>,
    focus: Option<String>,
    /// Whether an attached Venus's native window has focus (EON-C31's Seen).
    viewing: bool,
    /// The order key of the last jump target.
    cursor: Option<Key>,
    next_poll: Instant,
    sidebar: Sidebar,
    /// One instant and its wall-clock Unix milliseconds, which turn every
    /// fixed change time into the same `changed_at` in each snapshot.
    epoch: (Instant, u64),
    helper_worker: Option<helpers::Worker>,
    helper_pending: Vec<HelperPending>,
    helper_sample: u64,
}

struct HelperPending {
    sample: u64,
    session: String,
    run: String,
    status: ProgramStatus,
    replied: Instant,
    deadline: Instant,
}

impl Attention {
    pub(super) fn park(&mut self) -> bool {
        self.helper_worker
            .as_mut()
            .is_none_or(helpers::Worker::park)
    }

    pub(super) fn unpark(&mut self) {
        if let Some(worker) = &mut self.helper_worker {
            worker.unpark();
        }
    }

    /// `enabled` is `[sidebar] enabled`; without it the sidebar is Off.
    pub(super) fn new(enabled: bool) -> Self {
        let now = Instant::now();
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        Attention {
            terminals: Vec::new(),
            recovered: Vec::new(),
            focus: None,
            viewing: false,
            cursor: None,
            next_poll: now,
            sidebar: if enabled { Sidebar::Open } else { Sidebar::Off },
            epoch: (now, wall),
            helper_worker: None,
            helper_pending: Vec::new(),
            helper_sample: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn defer_poll_until(&mut self, when: Instant) {
        self.next_poll = when;
    }

    /// Baselines notifications for an adopted run without changing Seen.
    // shortcut: recovery's first reply is quiet; persist consumption if those changes must notify.
    pub(super) fn recover(&mut self, run: &str) {
        self.recovered.push((run.into(), None));
    }

    /// Holds a helper sample of `status`, as `run` of `session` replied at
    /// `replied`, whose result only the returned sender delivers. Its
    /// deadline is `replied`: a `poll` applies a delivered result first, and
    /// expires the sample without one.
    #[cfg(test)]
    pub(crate) fn hold_sample(
        &mut self,
        session: &str,
        run: &str,
        status: ProgramStatus,
        replied: Instant,
    ) -> (u64, std::sync::mpsc::SyncSender<(u64, bool)>) {
        let (worker, results, _) = helpers::Worker::manual();
        self.helper_worker = Some(worker);
        self.helper_sample += 1;
        self.helper_pending.push(HelperPending {
            sample: self.helper_sample,
            session: session.into(),
            run: run.into(),
            status,
            replied,
            deadline: replied,
        });
        (self.helper_sample, results)
    }

    /// Sends due requests and reads replies without blocking. A miss, a Busy
    /// refusal or a bad reply keeps the last good result.
    pub(super) fn poll(
        &mut self,
        targets: &[Target],
        sessions: &mut [RunningSession],
        now: Instant,
    ) {
        self.advance(targets, sessions, now, false);
    }

    /// An Update Commit's poll (EON-C11 Commit quiescence): it applies helper
    /// results and the answers the lease drain kept, under their original
    /// deadlines, and sends nothing. Returns whether no helper sample is in
    /// flight.
    pub(super) fn drain(&mut self, targets: &[Target], sessions: &mut [RunningSession]) -> bool {
        self.advance(targets, sessions, Instant::now(), true);
        self.helper_pending.is_empty()
    }

    fn advance(
        &mut self,
        targets: &[Target],
        sessions: &mut [RunningSession],
        now: Instant,
        drain: bool,
    ) {
        let results: Vec<_> = self
            .helper_worker
            .as_ref()
            .map(|worker| worker.receiver.try_iter().collect())
            .unwrap_or_default();
        for (sample, helpers) in results {
            if let Some(index) = self.helper_pending.iter().position(|p| p.sample == sample) {
                let pending = self.helper_pending.swap_remove(index);
                self.apply_helper_result(targets, sessions, pending, helpers);
            }
        }
        for pending in std::mem::take(&mut self.helper_pending) {
            if Instant::now() >= pending.deadline {
                self.apply_helper_result(targets, sessions, pending, false);
            } else {
                self.helper_pending.push(pending);
            }
        }
        let due = !drain && now >= self.next_poll;
        if due {
            self.next_poll = now + POLL_INTERVAL;
        }
        for session in sessions {
            if !targets.iter().any(|target| target.session == session.id)
                || drain && !sessions::status_answered(session)
            {
                continue;
            }
            if self
                .helper_pending
                .iter()
                .any(|pending| pending.session == session.id && pending.run == session.run_id())
            {
                continue;
            }
            if !drain
                && let Some(Ok(VisibleRead::Reply(visible, observed))) =
                    sessions::read_attention_visible(session)
            {
                self.apply_visible(
                    targets,
                    &session.id,
                    session.run_id(),
                    session.default_shell,
                    &visible.text,
                    observed,
                );
            }
            if due {
                let _ = sessions::send_program_status(session, now + POLL_DEADLINE);
            }
            let deadline = sessions::program_status_deadline(session).unwrap_or(now);
            if let Ok(ProgramStatusRead::Reply(status, observed)) =
                sessions::read_program_status(session)
            {
                if helpers::needs_inspection(&status) && Instant::now() < deadline {
                    if self.helper_worker.is_none() {
                        self.helper_worker = helpers::Worker::start();
                    }
                    self.helper_sample += 1;
                    if self.helper_worker.as_ref().is_some_and(|worker| {
                        worker.submit(self.helper_sample, status.clone(), deadline)
                    }) {
                        // needs_inspection implies an Idle/Done OSC 7501 record: yield trust at once.
                        if let Some(terminal) = self.terminals.iter_mut().find(|t| {
                            t.session == session.id
                                && t.run == session.run_id()
                                && status.update >= t.update
                        }) {
                            terminal.clear_trust();
                            terminal.trust_quiet = false;
                        }
                        self.helper_pending.push(HelperPending {
                            sample: self.helper_sample,
                            session: session.id.clone(),
                            run: session.run_id().to_owned(),
                            status,
                            replied: observed,
                            deadline,
                        });
                        continue;
                    }
                }
                self.apply(targets, &session.id, session.run_id(), status, observed);
                self.maybe_probe_trust(targets, session, now, drain);
            }
        }
    }

    fn apply_helper_result(
        &mut self,
        targets: &[Target],
        sessions: &[RunningSession],
        mut pending: HelperPending,
        helpers: bool,
    ) {
        if targets
            .iter()
            .any(|target| target.session == pending.session)
            && sessions.iter().any(|session| {
                session.id == pending.session
                    && session.run_id() == pending.run
                    && !session.is_finished()
            })
        {
            if helpers && Instant::now() < pending.deadline {
                pending.status.background = 0;
            }
            self.apply(
                targets,
                &pending.session,
                &pending.run,
                pending.status,
                pending.replied,
            );
        }
    }

    /// Drops the attention of removed targets and of ended or replaced runs.
    pub(super) fn retain(&mut self, targets: &[Target], sessions: &[RunningSession]) {
        self.helper_pending.retain(|pending| {
            targets
                .iter()
                .any(|target| target.session == pending.session)
                && sessions.iter().any(|session| {
                    session.id == pending.session
                        && session.run_id() == pending.run
                        && !session.is_finished()
                })
        });
        self.recovered.retain(|(run, _)| {
            sessions
                .iter()
                .any(|session| !session.is_finished() && session.run_id() == run)
        });
        self.terminals.retain(|terminal| {
            targets
                .iter()
                .any(|target| target.session == terminal.session)
                && sessions.iter().any(|session| {
                    session.id == terminal.session
                        && !session.is_finished()
                        && session.run_id() == terminal.run
                })
        });
    }

    /// Consumes eligible opportunities before handing them to a best-effort sink.
    pub(super) fn take_notifications(
        &mut self,
        targets: &[Target],
        mut send: impl FnMut(&Target, NoticeKind, Arc<NoticeDispatch>),
    ) {
        for target in targets {
            let Some(terminal) = self
                .terminals
                .iter_mut()
                .find(|terminal| terminal.session == target.session)
            else {
                continue;
            };
            terminal
                .notices
                .0
                .retain(|notice| notice.dispatch.strong_count() != 0);
            for record in terminal
                .records
                .iter_mut()
                .chain(terminal.trust.as_mut().map(|trust| &mut trust.record))
            {
                let (state, _) = record.normalized(terminal.background > 0);
                let (kind, notified, finish) = match state {
                    State::NeedsInput => {
                        (NoticeKind::NeedsInput, &mut record.blocked_notified, None)
                    }
                    State::Finished | State::Error => {
                        let raise = record.raise.as_mut().expect("normalized unseen raise");
                        if state == State::Finished {
                            (
                                NoticeKind::Finished,
                                &mut raise.notified,
                                Some(raise.changed),
                            )
                        } else {
                            (NoticeKind::Error, &mut raise.notified, None)
                        }
                    }
                    _ => continue,
                };
                if !std::mem::replace(notified, true) {
                    let dispatch = Arc::new(NoticeDispatch::default());
                    let notice = OfferedNotice {
                        dispatch: Arc::downgrade(&dispatch),
                        finish,
                    };
                    send(target, kind, dispatch);
                    if notice.dispatch.strong_count() != 0 {
                        terminal.notices.0.push(notice);
                    }
                }
            }
        }
    }

    /// Takes one good reply for `session`'s run `run`.
    fn apply(
        &mut self,
        targets: &[Target],
        session: &str,
        run: &str,
        status: ProgramStatus,
        now: Instant,
    ) {
        let mut newly_baselined = false;
        let notification_baseline =
            self.recovered
                .iter_mut()
                .find(|(id, _)| id == run)
                .map_or(0, |(_, baseline)| {
                    *baseline.get_or_insert_with(|| {
                        newly_baselined = true;
                        status.update
                    })
                });
        let index = self
            .terminals
            .iter()
            .position(|terminal| terminal.session == session);
        let before = self.entry(targets, session);
        let (records, omitted, notices, prev_trust, prev_meta) =
            match index.map(|index| &mut self.terminals[index]) {
                Some(terminal) if terminal.run == run => {
                    if status.update < terminal.update {
                        return;
                    }
                    (
                        std::mem::take(&mut terminal.records),
                        std::mem::take(&mut terminal.omitted),
                        std::mem::take(&mut terminal.notices),
                        terminal.trust.take(),
                        Some((
                            terminal.foreground,
                            terminal.next_trust_probe,
                            terminal.trust_quiet,
                        )),
                    )
                }
                _ => Default::default(),
            };
        let fresh: Vec<Record> = status
            .records
            .into_iter()
            .map(|record| {
                // A cleared and re-reported record comes back with a new
                // creation sequence, so it is a new record and inherits nothing.
                let cached = records.iter().chain(&omitted).find(|cached| {
                    cached.record.id == record.id && cached.record.created == record.created
                });
                if let Some(cached) =
                    cached.filter(|cached| cached.record.changed == record.changed)
                {
                    return Record {
                        changed_at: cached.changed_at,
                        raise: cached.raise,
                        blocked_notified: cached.blocked_notified,
                        record,
                    };
                }
                let changed_at = now
                    .checked_sub(Duration::from_millis(record.changed_age_ms))
                    .unwrap_or(now);
                let own = Some(Raise {
                    at: changed_at,
                    changed: record.changed,
                    seen: false,
                    notified: record.changed <= notification_baseline,
                });
                let raise = match (record.state, record.previous) {
                    (ProgramState::Done | ProgramState::Error, _)
                    | (ProgramState::Idle, Some(ProgramState::Working)) => own,
                    (ProgramState::Idle, Some(ProgramState::Done)) => cached
                        .filter(|cached| cached.record.state == ProgramState::Done)
                        .and_then(|cached| cached.raise)
                        // Without a cached record, creation is our only episode-start evidence.
                        .or(own.map(|raise| Raise {
                            notified: raise.notified
                                || (cached.is_none() && record.created <= notification_baseline),
                            ..raise
                        })),
                    _ => None,
                };
                Record {
                    blocked_notified: record.changed <= notification_baseline,
                    record,
                    changed_at,
                    raise,
                }
            })
            .collect();
        // The reply names each omitted record by its creation sequence, so a
        // record that is gone is forgotten and one still held is kept.
        let omitted = records
            .into_iter()
            .chain(omitted)
            .filter(|record| status.omitted.contains(&record.record.created))
            .take(status.omitted.len())
            .collect();
        let mut terminal = Terminal {
            session: session.into(),
            run: run.into(),
            update: status.update,
            count: status.count,
            background: status.background,
            foreground: status.foreground,
            name: status.terminal_title,
            records: fresh,
            omitted,
            notices,
            replied: now,
            trust: prev_trust,
            next_trust_probe: match prev_meta {
                Some((fg, probe, _)) if fg == status.foreground => probe,
                _ => now,
            },
            trust_quiet: newly_baselined || prev_meta.is_some_and(|(_, _, quiet)| quiet),
        };
        if !targets
            .iter()
            .find(|target| target.session == session)
            .is_some_and(|target| terminal.trust_eligible(target, false))
        {
            terminal.clear_trust();
            terminal.trust_quiet = false;
        }
        if terminal.background > 0 {
            terminal.hold_finishes();
        }
        terminal.see_finishes_before_work();
        match index {
            Some(index) => self.terminals[index] = terminal,
            None => self.terminals.push(terminal),
        }
        self.finish_update(targets, session, before);
    }

    fn finish_update(&mut self, targets: &[Target], session: &str, before: Option<Key>) {
        if self.viewing && self.focus.as_deref() == Some(session) {
            self.see(session);
        }
        // A new entry of a higher class than the cursor's restarts the walk
        // at the front of the queue.
        let after = self.entry(targets, session);
        if let (Some(cursor), Some(after)) = (self.cursor, after)
            && after.0 < cursor.0
            && before != Some(after)
        {
            self.cursor = None;
        }
    }

    fn maybe_probe_trust(
        &mut self,
        targets: &[Target],
        session: &mut RunningSession,
        now: Instant,
        drain: bool,
    ) {
        let Some(target) = targets.iter().find(|target| target.session == session.id) else {
            return;
        };
        let Some(terminal) = self
            .terminals
            .iter_mut()
            .find(|terminal| terminal.session == session.id && terminal.run == session.run_id())
        else {
            return;
        };
        if !terminal.trust_eligible(target, session.default_shell) {
            terminal.clear_trust();
            terminal.trust_quiet = false;
        } else if !drain
            && now >= terminal.next_trust_probe
            && matches!(
                sessions::send_attention_visible(session, now + POLL_DEADLINE),
                Ok(true)
            )
        {
            let interval = if terminal.trust.is_some() {
                POLL_INTERVAL
            } else {
                TRUST_REPROBE_INTERVAL
            };
            terminal.next_trust_probe = now + interval;
        }
    }

    fn apply_visible(
        &mut self,
        targets: &[Target],
        session: &str,
        run: &str,
        default_shell: bool,
        visible_text: &str,
        now: Instant,
    ) {
        let Some(target) = targets.iter().find(|t| t.session == session) else {
            return;
        };
        let Some(index) = self.terminals.iter().position(|t| {
            t.session == session && t.run == run && t.trust_eligible(target, default_shell)
        }) else {
            return;
        };
        let before = self.entry(targets, session);
        let terminal = &mut self.terminals[index];
        match trust::detect(visible_text) {
            Some(prompt) => match &mut terminal.trust {
                Some(existing)
                    if existing.record.record.app == prompt.app
                        && existing.record.record.title == prompt.title =>
                {
                    existing.replied = now;
                }
                slot => {
                    *slot = Some(TrustState {
                        record: Record {
                            record: prompt.into_record(),
                            changed_at: now,
                            raise: None,
                            blocked_notified: terminal.trust_quiet,
                        },
                        replied: now,
                    });
                }
            },
            None => terminal.clear_trust(),
        }
        terminal.trust_quiet = false;
        self.finish_update(targets, session, before);
    }

    /// Follows focus and viewing: whether an attached Venus's native window
    /// has focus. A focus move by any other means than a queue jump resets the
    /// cursor. While viewing, focus arriving on a terminal, or viewing starting
    /// with it focused, sees its raises.
    pub(super) fn observe(&mut self, focus: Option<String>, viewing: bool) {
        let moved = focus != self.focus;
        if moved {
            self.cursor = None;
        }
        if viewing
            && (moved || !self.viewing)
            && let Some(session) = &focus
        {
            self.see(session);
        }
        self.focus = focus;
        self.viewing = viewing;
    }

    /// Follows an accepted attention action, given the workspaces it left:
    /// `ToggleSidebar` flips visibility, and `FocusAttention` follows focus,
    /// moves the cursor to `jump` for a queue jump, and sees the target's
    /// raises when it has focus while viewing, also when it had focus already.
    pub(super) fn handled(
        &mut self,
        action: &Action,
        jump: Option<Key>,
        workspaces: &[Snapshot],
        viewing: bool,
        direct_cross_workspace: bool,
    ) {
        match action {
            Action::ToggleSidebar => self.toggle_sidebar(),
            Action::SetSidebar { open } => self.set_sidebar(*open),
            Action::FocusAttention { target, .. } => {
                if direct_cross_workspace {
                    self.cursor = None;
                }
                let (targets, focus) = targets(workspaces);
                self.observe(focus.clone(), viewing);
                if jump.is_some() {
                    self.cursor = jump;
                }
                if let Some(session) = targets
                    .iter()
                    .find(|item| item.id == *target)
                    .map(|item| &item.session)
                    && viewing
                    && focus.as_ref() == Some(session)
                {
                    self.see(session);
                }
            }
            _ => {}
        }
    }

    /// Sees every raise cached for `session`, as focusing it does, also when
    /// it already has focus. Needs input is never cleared by viewing.
    fn see(&mut self, session: &str) {
        if let Some(terminal) = self
            .terminals
            .iter_mut()
            .find(|terminal| terminal.session == session)
        {
            terminal.see();
        }
    }

    fn shown(&self, target: &Target, now: Instant) -> Option<Shown<'_>> {
        let terminal = self
            .terminals
            .iter()
            .find(|terminal| terminal.session == target.session);
        match terminal.and_then(|terminal| Some((terminal, terminal.most_urgent()?))) {
            Some((terminal, (record, state, _, replied))) => Some(Shown {
                state,
                name: &terminal.name,
                record: Some(&record.record),
                changed_at: Some(record.changed_at),
                stale: now.duration_since(replied) > STALE_AFTER,
                others: terminal.count.saturating_sub(1),
            }),
            None => target.agent().then_some(Shown {
                state: State::Unavailable,
                name: "",
                record: None,
                changed_at: None,
                stale: false,
                others: 0,
            }),
        }
    }

    /// The highest-priority state of a workspace, or of one of its tabs; a
    /// stale terminal counts with its last state.
    fn rollup(
        &self,
        targets: &[Target],
        workspace: usize,
        tab: Option<usize>,
        now: Instant,
    ) -> Option<State> {
        targets
            .iter()
            .filter(|target| target.workspace == workspace)
            .filter(|target| tab.is_none_or(|tab| target.tab == tab))
            .filter_map(|target| Some(self.shown(target, now)?.state))
            .min()
    }

    /// A terminal's queue entry: needs input, an unseen error or finished.
    fn entry(&self, targets: &[Target], session: &str) -> Option<Key> {
        let target = targets.iter().find(|target| target.session == session)?;
        let terminal = self
            .terminals
            .iter()
            .find(|terminal| terminal.session == session)?;
        let (_, state, at, _) = terminal.most_urgent()?;
        (state <= State::Finished).then_some((
            state,
            at,
            target.workspace,
            target.tab,
            target.position,
        ))
    }

    fn queue<'a>(&self, targets: &'a [Target]) -> Vec<(Key, &'a Target)> {
        let mut queue: Vec<_> = targets
            .iter()
            .filter_map(|target| Some((self.entry(targets, &target.session)?, target)))
            .collect();
        queue.sort_by_key(|&(key, _)| key);
        queue
    }

    /// `NextAttention` (`forward`) or `PreviousAttention`: the entry after or
    /// before the cursor, wrapping, or the front of the queue after a reset;
    /// none for an empty queue. Its key becomes the cursor once the jump is
    /// accepted.
    fn next<'a>(&self, targets: &'a [Target], forward: bool) -> Option<(Key, &'a Target)> {
        let queue = self.queue(targets);
        match self.cursor {
            None => queue.first(),
            Some(cursor) if forward => queue
                .iter()
                .find(|(key, _)| *key > cursor)
                .or(queue.first()),
            Some(cursor) => queue
                .iter()
                .rev()
                .find(|(key, _)| *key < cursor)
                .or(queue.last()),
        }
        .copied()
    }

    /// The workspace and `FocusAttention` of a queue jump over `workspaces`,
    /// with the cursor it moves to; none for an empty queue.
    pub(super) fn jump(
        &self,
        workspaces: &[Snapshot],
        forward: bool,
    ) -> Option<(String, Action, Key)> {
        let (targets, _) = targets(workspaces);
        let (key, target) = self.next(&targets, forward)?;
        let workspace = &workspaces[target.workspace];
        let action = Action::FocusAttention {
            tab: workspace.tabs[target.tab].id.clone(),
            target: target.id.clone(),
        };
        Some((workspace.workspace.clone(), action, key))
    }

    /// Sets each terminal's attention, each tab's and workspace's rollup and
    /// the sidebar of `snapshot`, which projects one of `workspaces`, after
    /// following the focus the shown one has: a reply to a focus change
    /// already shows the newly focused terminal's raises as seen.
    pub(super) fn present(
        &mut self,
        snapshot: &mut Snapshot,
        workspaces: &[Snapshot],
        viewing: bool,
        now: Instant,
    ) {
        let (targets, focus) = targets(workspaces);
        self.observe(focus, viewing);
        let projected = workspaces
            .iter()
            .position(|workspace| workspace.workspace == snapshot.workspace);
        let attention = |id: &str| {
            let target = targets
                .iter()
                .find(|target| Some(target.workspace) == projected && target.id == id)?;
            self.attention(target, now)
        };
        for (index, tab) in snapshot.tabs.iter_mut().enumerate() {
            for pane in tab.columns.iter_mut().flat_map(|column| &mut column.panes) {
                pane.attention = attention(&pane.id);
            }
            for popup in &mut tab.popups {
                popup.attention = attention(&popup.id);
            }
            tab.attention_rollup =
                projected.and_then(|workspace| self.rollup(&targets, workspace, Some(index), now));
        }
        for info in &mut snapshot.workspaces {
            info.attention = workspaces
                .iter()
                .position(|workspace| workspace.workspace == info.id)
                .and_then(|index| self.rollup(&targets, index, None, now));
        }
        snapshot.sidebar = self.sidebar;
        snapshot.attention_queue = self
            .queue(&targets)
            .into_iter()
            .map(|(_, target)| {
                let workspace = &workspaces[target.workspace];
                eonw::QueueEntry {
                    workspace: workspace.workspace.clone(),
                    tab: workspace.tabs[target.tab].id.clone(),
                    target: target.id.clone(),
                    attention: self
                        .attention(target, now)
                        .expect("queued terminal has attention"),
                }
            })
            .collect();
    }

    /// The first instant after `now` at which a reply that can justify an
    /// idle terminal goes stale (EON-C11).
    pub(super) fn fresh_until(&self, now: Instant) -> Option<Instant> {
        self.terminals
            .iter()
            .filter(|terminal| terminal.idle_at(now) || terminal.idle_agent_at(now, false))
            .map(|terminal| terminal.replied + STALE_AFTER)
            .min()
    }

    /// EON-C11's busy terminals of `workspaces`, whose pane labels are
    /// presented, in window order, without `exclude` and bounded as EONW
    /// carries them: the first 32 named, the rest counted.
    pub(super) fn busy(
        &self,
        workspaces: &[Snapshot],
        sessions: &[RunningSession],
        exclude: Option<&str>,
        now: Instant,
    ) -> eonw::BusyTerminals {
        let (targets, _) = targets(workspaces);
        let mut busy = eonw::BusyTerminals {
            terminals: Vec::new(),
            omitted: 0,
        };
        for target in self.busy_targets(&targets, sessions, now) {
            if exclude == Some(target.session.as_str()) {
                continue;
            }
            if busy.terminals.len() == eonw::MAX_BUSY_TERMINALS {
                busy.omitted += 1;
            } else {
                busy.terminals.push(busy_terminal(workspaces, target));
            }
        }
        busy
    }

    /// Every busy terminal of `workspaces` in window order, unbounded.
    pub(super) fn busy_terminals(
        &self,
        workspaces: &[Snapshot],
        sessions: &[RunningSession],
        now: Instant,
    ) -> Vec<eonw::BusyTerminal> {
        let (targets, _) = targets(workspaces);
        self.busy_targets(&targets, sessions, now)
            .map(|target| busy_terminal(workspaces, target))
            .collect()
    }

    /// Cached busy classification for one exact run, for closes and inspection (EON-C11).
    pub(super) fn is_busy(
        &self,
        session: &RunningSession,
        entry: Option<&str>,
        now: Instant,
    ) -> bool {
        if session.is_finished() || entry.is_some_and(|entry| IDLE_ENTRIES.contains(&entry)) {
            return false;
        }
        !self
            .terminals
            .iter()
            .find(|terminal| terminal.session == session.id && terminal.run == session.run_id())
            .is_some_and(|terminal| {
                if entry == Some(AGENT_ENTRY) {
                    terminal.idle_agent_at(now, session.default_shell)
                } else {
                    session.default_shell && terminal.idle_at(now)
                }
            })
    }

    fn busy_targets<'a>(
        &'a self,
        targets: &'a [Target],
        sessions: &'a [RunningSession],
        now: Instant,
    ) -> impl Iterator<Item = &'a Target> {
        targets.iter().filter(move |target| {
            sessions
                .iter()
                .find(|session| session.id == target.session)
                .is_some_and(|session| self.is_busy(session, target.entry.as_deref(), now))
        })
    }

    fn attention(&self, target: &Target, now: Instant) -> Option<eonw::Attention> {
        let shown = self.shown(target, now)?;
        Some(eonw::Attention {
            state: shown.state,
            record: shown.record.map(|record| AttentionRecord {
                kind: record.kind.map(|kind| match kind {
                    ProgramKind::Permission => AttentionKind::Permission,
                    ProgramKind::Question => AttentionKind::Question,
                    ProgramKind::Auth => AttentionKind::Auth,
                }),
                progress: record.progress,
                app: plain(&record.app),
                name: plain(shown.name),
                title: plain(&record.title),
                message: plain(&record.message),
                changed_at: self.wall(shown.changed_at.unwrap_or(now)),
                stale: shown.stale,
                others: shown.others,
            }),
        })
    }

    /// The wall-clock Unix milliseconds of `at`.
    fn wall(&self, at: Instant) -> u64 {
        let (instant, wall) = self.epoch;
        match at.checked_duration_since(instant) {
            Some(after) => wall.saturating_add(after.as_millis() as u64),
            None => wall.saturating_sub(instant.duration_since(at).as_millis() as u64),
        }
    }

    pub(super) fn sidebar(&self) -> Sidebar {
        self.sidebar
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn diagnostics(&self) -> String {
        let terminals = self
            .terminals
            .iter()
            .map(|terminal| {
                format!(
                    "{} run {}, update={}, reply_age={:?}, records={:?}",
                    terminal.session,
                    terminal.run,
                    terminal.update,
                    terminal.replied.elapsed(),
                    terminal
                        .records
                        .iter()
                        .map(|record| &record.record)
                        .collect::<Vec<_>>()
                )
            })
            .collect::<Vec<_>>();
        format!(
            "poll due in {:?}, terminals={terminals:?}",
            self.next_poll.saturating_duration_since(Instant::now())
        )
    }

    /// A state-naming command never reverses its requested value.
    fn set_sidebar(&mut self, open: bool) {
        if self.sidebar != Sidebar::Off {
            self.sidebar = if open { Sidebar::Open } else { Sidebar::Closed };
        }
    }

    /// `ToggleSidebar`: flips Open and Closed; Off stays.
    fn toggle_sidebar(&mut self) {
        self.sidebar = match self.sidebar {
            Sidebar::Open => Sidebar::Closed,
            Sidebar::Closed => Sidebar::Open,
            Sidebar::Off => Sidebar::Off,
        };
    }
}

pub(crate) mod checkpoint;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use ProgramState::{Blocked, Done, Error, Idle, Working};
    use eon_workspace_protocol::v53::{Column, Pane, Popup, PopupGeometry, Tab};
    use orbit_protocol::management::{
        ClientMessage, ServerMessage, TerminationReason, encode_server_message,
    };
    use rustix::process::Pid;
    use std::io::Write;
    use std::{slice, thread};

    /// A record created at its change `changed`.
    fn record(
        id: &str,
        state: ProgramState,
        previous: Option<ProgramState>,
        changed: u64,
    ) -> ProgramRecord {
        ProgramRecord {
            id: id.into(),
            state,
            kind: None,
            progress: None,
            app: "claude-code".into(),
            title: String::new(),
            message: String::new(),
            updated: changed,
            created: changed,
            changed,
            previous,
            updated_age_ms: 0,
            changed_age_ms: 0,
        }
    }

    pub(super) fn status(update: u64, records: Vec<ProgramRecord>) -> ProgramStatus {
        ProgramStatus {
            count: records.len() as u16,
            background: 0,
            processes: Default::default(),
            foreground: Foreground::Child,
            update,
            terminal_title: String::new(),
            omitted: Vec::new(),
            records,
        }
    }

    /// A tab of one column of `panes`, then `popups` as (entry, session);
    /// each terminal is named by its session.
    pub(super) fn tab(
        id: &str,
        panes: &[&str],
        popups: &[(&str, &str)],
        shown: Option<&str>,
    ) -> Tab {
        Tab {
            inert: false,
            id: id.into(),
            directory: b"/".to_vec(),
            pending: false,
            selected_pane: panes.first().map(|session| format!("pane-{session}")),
            selected_popup: shown.map(|session| format!("popup-{session}")),
            columns: vec![Column {
                panes: panes
                    .iter()
                    .map(|session| Pane {
                        stopped_reason: None,
                        label: format!("pane-{session}"),
                        pinned_name: None,
                        tag: None,
                        id: format!("pane-{session}"),
                        session: (*session).into(),
                        endpoint: Vec::new(),
                        live: true,
                        attention: None,
                    })
                    .collect(),
                expanded: format!("pane-{}", panes[0]),
            }],
            popups: popups
                .iter()
                .map(|(entry, session)| Popup {
                    stopped_reason: None,
                    catalog_missing: false,
                    launch_directory: None,
                    saved_label: None,
                    id: format!("popup-{session}"),
                    entry: (*entry).into(),
                    session: (*session).into(),
                    endpoint: Vec::new(),
                    attention: None,
                })
                .collect(),
            attention_rollup: None,
        }
    }

    pub(super) fn snapshot(active: &str, tabs: Vec<Tab>) -> Snapshot {
        Snapshot {
            checkpoint_failure: None,
            recovery: None,
            focus: None,
            input_lock: crate::fixtures::input_lock(),
            input_locked: false,
            released_shortcuts: Default::default(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: "s1".into(),
            active_workspace: "s1".into(),
            workspaces: vec![eon_workspace_protocol::v53::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some("s1".into()),
                registration_error: None,
                name: None,
                tab_count: tabs.len(),
                attention: None,
                recency: 0,
            }],
            active_tab: active.into(),
            geometry: PopupGeometry {
                side_margin: 0.0,
                vertical_margin: 0.0,
            },
            entries: Vec::new(),
            tabs,
            codex_quota: None,
            claude_quota: None,
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
            sidebar: Sidebar::Off,
            attention_queue: Vec::new(),
        }
    }

    #[test]
    fn notice_locations_use_explicit_names_or_ids() {
        let mut tab = tab("t2", &["one", "two"], &[("agent", "three")], None);
        tab.directory = b"/private/review".to_vec();
        tab.columns[0].panes[0].pinned_name = Some("Pinned <&>".into());
        for pane in &mut tab.columns[0].panes {
            pane.label = "private terminal title".into();
        }
        let mut workspace = snapshot("t2", vec![tab]);
        workspace.workspaces[0].name = Some("Project".into());
        workspace.entries.push(eonw::PopupEntry {
            id: "agent".into(),
            label: "Agent popup".into(),
            shortcut: eonw::PopupKey::Unbound,
        });
        let mut snapshots = [workspace];
        let locations = |snapshots: &[Snapshot], names| {
            targets(snapshots)
                .0
                .iter()
                .map(|target| target.notice_location(snapshots, names))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            locations(&snapshots, true),
            [
                "Project · review · Pinned <&>",
                "Project · review · pane-two",
                "Project · review · Agent popup",
            ]
        );
        assert_eq!(
            locations(&snapshots, false),
            [
                "s1 · t2 · pane-one",
                "s1 · t2 · pane-two",
                "s1 · t2 · popup-three",
            ]
        );
        for directory in ["/private/review/..", "/"] {
            snapshots[0].tabs[0].directory = directory.as_bytes().to_vec();
            assert_eq!(locations(&snapshots, true)[0], "Project · t2 · Pinned <&>");
        }
    }

    /// A queue jump the supervisor accepted.
    fn step<'a>(
        attention: &mut Attention,
        targets: &'a [Target],
        forward: bool,
    ) -> Option<&'a Target> {
        let (key, target) = attention.next(targets, forward)?;
        attention.cursor = Some(key);
        Some(target)
    }

    fn state(
        attention: &Attention,
        targets: &[Target],
        session: &str,
        now: Instant,
    ) -> Option<State> {
        let target = targets
            .iter()
            .find(|target| target.session == session)
            .unwrap();
        Some(attention.shown(target, now)?.state)
    }

    pub(super) fn notifications(
        attention: &mut Attention,
        targets: &[Target],
    ) -> Vec<(String, State)> {
        let mut notices = Vec::new();
        attention.take_notifications(targets, |target, kind, _| {
            let state = match kind {
                NoticeKind::NeedsInput => State::NeedsInput,
                NoticeKind::Error => State::Error,
                NoticeKind::Finished => State::Finished,
            };
            notices.push((target.id.clone(), state));
        });
        notices
    }

    #[test]
    fn notification_opportunities_are_consumed_once_per_raise_or_blocked_episode() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for (program, previous, expected) in [
            (Done, Some(Working), State::Finished),
            (Error, Some(Working), State::Error),
            (Idle, Some(Working), State::Finished),
            (Blocked, Some(Working), State::NeedsInput),
        ] {
            let mut attention = Attention::new(true);
            let first = record("a", program, previous, 1);
            attention.apply(&targets, "s", "run", status(1, vec![first.clone()]), now);
            assert_eq!(
                notifications(&mut attention, &targets),
                [("pane-s".into(), expected)]
            );
            assert!(notifications(&mut attention, &targets).is_empty());

            let repeat = ProgramRecord {
                updated: 2,
                message: "different message".into(),
                kind: (program == Blocked).then_some(ProgramKind::Question),
                ..first.clone()
            };
            attention.apply(&targets, "s", "run", status(2, vec![repeat]), now);
            assert!(notifications(&mut attention, &targets).is_empty());

            // A changed sequence is a new episode even if its intervening
            // working state fell between polls; creation is unchanged.
            let next = ProgramRecord {
                created: first.created,
                ..record("a", program, Some(Working), 4)
            };
            attention.apply(&targets, "s", "run", status(4, vec![next]), now);
            assert_eq!(
                notifications(&mut attention, &targets),
                [("pane-s".into(), expected)]
            );
            assert!(notifications(&mut attention, &targets).is_empty());
        }
    }

    #[test]
    fn viewing_cancels_offered_notices_even_when_their_records_are_omitted() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let now = Instant::now();
        attention.apply(
            &targets,
            "s",
            "run",
            status(
                3,
                vec![
                    record("a", Done, None, 1),
                    record("b", Error, None, 2),
                    record("c", Blocked, None, 3),
                ],
            ),
            now,
        );
        let mut offered = Vec::new();
        attention.take_notifications(&targets, |_, _, dispatch| offered.push(dispatch));
        assert_eq!(offered.len(), 3);
        let omitted = ProgramStatus {
            count: 3,
            omitted: vec![1, 2, 3],
            ..status(4, Vec::new())
        };
        attention.apply(&targets, "s", "run", omitted, now);
        attention.observe(Some("s".into()), false);
        assert!(
            offered
                .iter()
                .all(|dispatch| dispatch.0.load(Relaxed) == NoticeDispatch::QUEUED)
        );
        attention.observe(Some("s".into()), true);
        assert!(
            offered
                .iter()
                .all(|dispatch| dispatch.0.load(Relaxed) == NoticeDispatch::CANCELLED)
        );
    }

    #[test]
    fn an_offered_finish_is_cancelled_when_held_or_seen_by_new_work() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for (background, dispatched, viewed) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            let mut attention = Attention::new(true);
            let finish = record("a", Done, None, 1);
            let error = record("b", Error, None, 2);
            attention.apply(
                &targets,
                "s",
                "run",
                status(2, vec![finish.clone(), error.clone()]),
                now,
            );
            let mut offered = Vec::new();
            attention.take_notifications(&targets, |_, kind, dispatch| {
                if dispatched && kind == NoticeKind::Finished {
                    assert!(dispatch.begin());
                }
                offered.push((kind, dispatch));
            });
            assert_eq!(offered.len(), 2);
            let mut records = vec![finish.clone(), error.clone()];
            if !background {
                records.push(record("c", Working, None, 3));
            }
            let mut next = status(3, records);
            if background {
                next.background = 1;
            }
            attention.apply(&targets, "s", "run", next, now);
            for (kind, dispatch) in offered {
                let expected = match kind {
                    NoticeKind::Finished if dispatched => NoticeDispatch::DISPATCHED,
                    NoticeKind::Finished => NoticeDispatch::CANCELLED,
                    _ => NoticeDispatch::QUEUED,
                };
                assert_eq!(dispatch.0.load(Relaxed), expected);
            }
            assert!(notifications(&mut attention, &targets).is_empty());
            if viewed {
                attention.observe(Some("s".into()), true);
                attention.observe(None, false);
            }
            attention.apply(&targets, "s", "run", status(4, vec![finish, error]), now);
            let after_hold = notifications(&mut attention, &targets);
            if background && !dispatched && !viewed {
                assert_eq!(after_hold, [("pane-s".into(), State::Finished)]);
            } else {
                assert!(after_hold.is_empty());
            }
            assert!(notifications(&mut attention, &targets).is_empty());
        }
    }

    /// An Update Commit's drain applies the answer a lease drain kept, under
    /// its original deadline, and sends nothing although a poll is due (C02).
    #[test]
    fn an_update_drain_applies_a_kept_answer_and_sends_nothing() {
        use std::io::Read;
        let root = TempDir::new();
        let (mut session, mut peer, _) = crate::sessions::tests::tombstoned_session(
            &root,
            1,
            orbit_protocol::management::TerminationReason::ExplicitStop,
        );
        let snapshots = [snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])];
        let (targets, _) = targets(&snapshots);
        let mut attention = Attention::new(true);
        let now = Instant::now();
        crate::sessions::tests::keep_status(
            &mut session,
            &status(1, vec![record("a", Working, None, 1)]),
            now + POLL_DEADLINE,
        );
        let mut sessions = vec![session];
        peer.set_nonblocking(true).unwrap();
        let sent = |peer: &mut std::os::unix::net::UnixStream| !matches!(peer.read(&mut [0; 64]), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock);
        for _ in 0..2 {
            assert!(attention.drain(&targets, &mut sessions));
            assert!(!crate::sessions::status_answered(&sessions[0]));
            assert_eq!(
                state(&attention, &targets, "terminal-1", now),
                Some(State::Working)
            );
            assert!(!sent(&mut peer), "the drain sent a lease request");
        }
        // The next ordinary poll sends again.
        attention.poll(&targets, &mut sessions, Instant::now());
        assert!(sent(&mut peer));
    }

    #[test]
    fn notification_of_done_does_not_replay_when_idle_keeps_its_raise() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let now = Instant::now();
        attention.apply(
            &targets,
            "s",
            "run",
            status(1, vec![record("a", Done, None, 1)]),
            now,
        );
        assert_eq!(
            notifications(&mut attention, &targets),
            [("pane-s".into(), State::Finished)]
        );
        let idle = ProgramRecord {
            created: 1,
            ..record("a", Idle, Some(Done), 2)
        };
        attention.apply(&targets, "s", "run", status(2, vec![idle]), now);
        assert!(notifications(&mut attention, &targets).is_empty());
        assert_eq!(state(&attention, &targets, "s", now), Some(State::Finished));
    }

    #[test]
    fn notification_viewing_suppresses_without_clearing_blocked_or_catching_up() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for program in [Done, Error, Blocked] {
            let mut attention = Attention::new(true);
            attention.observe(Some("s".into()), true);
            attention.apply(
                &targets,
                "s",
                "run",
                status(1, vec![record("a", program, None, 1)]),
                now,
            );
            assert!(notifications(&mut attention, &targets).is_empty());
            attention.observe(Some("s".into()), false);
            assert!(notifications(&mut attention, &targets).is_empty());

            // Viewing between drains must consume the episode too.
            attention.apply(
                &targets,
                "s",
                "run",
                status(2, vec![record("a", program, None, 2)]),
                now,
            );
            attention.observe(Some("s".into()), true);
            attention.observe(None, false);
            assert!(notifications(&mut attention, &targets).is_empty());
            if program == Blocked {
                assert_eq!(
                    state(&attention, &targets, "s", now),
                    Some(State::NeedsInput)
                );
                assert!(attention.entry(&targets, "s").is_some());
            }

            attention.apply(
                &targets,
                "s",
                "run",
                status(3, vec![record("a", program, None, 3)]),
                now,
            );
            assert_eq!(notifications(&mut attention, &targets).len(), 1);

            let pending = record("a", program, None, 4);
            attention.apply(&targets, "s", "run", status(4, vec![pending.clone()]), now);
            let omitted = ProgramStatus {
                count: 1,
                omitted: vec![4],
                ..status(5, Vec::new())
            };
            attention.apply(&targets, "s", "run", omitted, now);
            attention.observe(Some("s".into()), true);
            attention.observe(None, false);
            attention.apply(&targets, "s", "run", status(6, vec![pending]), now);
            assert!(notifications(&mut attention, &targets).is_empty());
        }
    }

    #[test]
    fn notification_background_holds_a_finish_until_work_ends_unless_seen_or_superseded() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for (program, previous, expected) in [
            (Done, Some(Working), State::Finished),
            (Idle, Some(Working), State::Finished),
            (Error, None, State::Error),
            (Blocked, None, State::NeedsInput),
        ] {
            let mut attention = Attention::new(true);
            let first = record("a", program, previous, 1);
            let held = ProgramStatus {
                background: 1,
                ..status(1, vec![first.clone()])
            };
            attention.apply(&targets, "s", "run", held, now);
            let early = notifications(&mut attention, &targets);
            if expected == State::Finished {
                assert!(early.is_empty());
            } else {
                assert_eq!(early, [("pane-s".into(), expected)]);
            }
            attention.apply(&targets, "s", "run", status(2, vec![first.clone()]), now);
            let released = notifications(&mut attention, &targets);
            if expected == State::Finished {
                assert_eq!(released, [("pane-s".into(), expected)]);
            } else {
                assert!(released.is_empty());
            }
            assert!(notifications(&mut attention, &targets).is_empty());
        }

        for viewed in [true, false] {
            let mut attention = Attention::new(true);
            let finish = record("a", Done, None, 1);
            let held = ProgramStatus {
                background: 1,
                ..status(1, vec![finish.clone()])
            };
            attention.apply(&targets, "s", "run", held, now);
            assert!(notifications(&mut attention, &targets).is_empty());
            if viewed {
                attention.observe(Some("s".into()), true);
                attention.observe(None, false);
            } else {
                let work = record("b", Working, None, 2);
                let held = ProgramStatus {
                    background: 1,
                    ..status(2, vec![finish.clone(), work])
                };
                attention.apply(&targets, "s", "run", held, now);
            }
            attention.apply(&targets, "s", "run", status(3, vec![finish]), now);
            assert!(notifications(&mut attention, &targets).is_empty());
        }
    }

    #[test]
    fn notification_consumption_survives_omission_and_old_replies_but_not_new_identity() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for program in [Done, Error, Blocked] {
            let mut attention = Attention::new(true);
            let first = record("a", program, None, 1);
            attention.apply(&targets, "s", "run", status(1, vec![first.clone()]), now);
            assert_eq!(notifications(&mut attention, &targets).len(), 1);
            let omitted = ProgramStatus {
                count: 1,
                omitted: vec![1],
                ..status(2, Vec::new())
            };
            attention.apply(&targets, "s", "run", omitted, now);
            assert!(notifications(&mut attention, &targets).is_empty());
            attention.apply(&targets, "s", "run", status(3, vec![first.clone()]), now);
            assert!(notifications(&mut attention, &targets).is_empty());
            attention.apply(
                &targets,
                "s",
                "run",
                status(2, vec![record("a", program, None, 2)]),
                now,
            );
            assert!(notifications(&mut attention, &targets).is_empty());

            attention.apply(
                &targets,
                "s",
                "run",
                status(4, vec![record("a", program, None, 4)]),
                now,
            );
            assert_eq!(notifications(&mut attention, &targets).len(), 1);
            attention.apply(&targets, "s", "run-2", status(1, vec![first]), now);
            assert_eq!(notifications(&mut attention, &targets).len(), 1);
            attention.apply(&targets, "s", "run-2", status(2, Vec::new()), now);
            assert!(notifications(&mut attention, &targets).is_empty());

            // A disabled or full sender drops the opportunity without retry.
            attention.apply(
                &targets,
                "s",
                "run-2",
                status(3, vec![record("a", program, None, 3)]),
                now,
            );
            attention.take_notifications(&targets, |_, _, _| {});
            assert!(notifications(&mut attention, &targets).is_empty());
        }
    }

    #[test]
    fn notification_targets_cross_hidden_workspaces_and_records_are_independent() {
        let workspaces = [
            in_workspace("w1", "w1", "t1", vec![tab("t1", &["s1"], &[], None)]),
            in_workspace(
                "w2",
                "w1",
                "t2",
                vec![tab("t2", &["s2"], &[("agent", "a")], None)],
            ),
        ];
        let (targets, focus) = targets(&workspaces);
        let mut attention = Attention::new(false);
        let now = Instant::now();
        attention.observe(focus, true);
        for session in ["s1", "s2", "a"] {
            attention.apply(
                &targets,
                session,
                "run",
                status(
                    2,
                    vec![
                        record("finish", Done, None, 1),
                        record("input", Blocked, None, 2),
                    ],
                ),
                now,
            );
        }
        let queue_before = attention.queue(&targets).len();
        assert_eq!(
            notifications(&mut attention, &targets),
            [
                ("pane-s2".into(), State::Finished),
                ("pane-s2".into(), State::NeedsInput),
                ("popup-a".into(), State::Finished),
                ("popup-a".into(), State::NeedsInput),
            ]
        );
        assert!(notifications(&mut attention, &targets).is_empty());
        assert_eq!(attention.queue(&targets).len(), queue_before);
        assert_eq!(attention.sidebar(), Sidebar::Off);
    }

    #[test]
    fn notification_reconstruction_baselines_surviving_runs_without_seeing_them() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        for program in [Done, Error, Blocked] {
            for background in [0, 1] {
                let surviving = record("a", program, None, 2);
                let reply = || ProgramStatus {
                    background,
                    count: 2,
                    omitted: vec![1],
                    ..status(3, vec![surviving.clone()])
                };
                let mut before = Attention::new(true);
                before.apply(&targets, "s", "run", reply(), now);
                let expected = state(&before, &targets, "s", now);
                let _ = notifications(&mut before, &targets);

                let mut recovered = Attention::new(true);
                recovered.recover("run");
                recovered.apply(&targets, "s", "run", reply(), now);
                assert!(notifications(&mut recovered, &targets).is_empty());
                assert_eq!(state(&recovered, &targets, "s", now), expected);
                assert_eq!(recovered.sidebar(), Sidebar::Open);

                // Even an initially omitted record belongs to the baseline;
                // ending background work must not resurrect a held finish.
                let omitted = record("old", program, None, 1);
                recovered.apply(
                    &targets,
                    "s",
                    "run",
                    status(4, vec![surviving.clone(), omitted.clone()]),
                    now,
                );
                assert!(notifications(&mut recovered, &targets).is_empty());
                let expected = match program {
                    Done => State::Finished,
                    Error => State::Error,
                    Blocked => State::NeedsInput,
                    _ => unreachable!(),
                };
                assert_eq!(state(&recovered, &targets, "s", now), Some(expected));
                assert!(recovered.entry(&targets, "s").is_some());

                // The same record's next episode and a new record are fresh.
                let next = ProgramRecord {
                    created: surviving.created,
                    ..record("a", program, Some(Working), 5)
                };
                recovered.apply(&targets, "s", "run", status(5, vec![next, omitted]), now);
                assert_eq!(
                    notifications(&mut recovered, &targets),
                    [("pane-s".into(), expected)]
                );
                recovered.apply(
                    &targets,
                    "s",
                    "run",
                    status(6, vec![record("new", program, None, 6)]),
                    now,
                );
                assert_eq!(
                    notifications(&mut recovered, &targets),
                    [("pane-s".into(), expected)]
                );

                // A replacement Orbit run starts with its own sequences.
                recovered.apply(
                    &targets,
                    "s",
                    "run-2",
                    status(1, vec![record("a", program, None, 1)]),
                    now,
                );
                assert_eq!(
                    notifications(&mut recovered, &targets),
                    [("pane-s".into(), expected)]
                );
                assert!(notifications(&mut recovered, &targets).is_empty());
            }
        }
    }

    #[test]
    fn notification_omitted_recovery_finish_uses_its_episode_start() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let now = Instant::now();
        let idle = |created, changed| ProgramRecord {
            created,
            ..record("a", Idle, Some(Done), changed)
        };
        for background in [0, 1] {
            let mut before = Attention::new(true);
            before.apply(
                &targets,
                "s",
                "run",
                status(1, vec![record("a", Done, None, 1)]),
                now,
            );
            assert_eq!(notifications(&mut before, &targets).len(), 1);

            let mut recovered = Attention::new(true);
            recovered.recover("run");
            let baseline = ProgramStatus {
                count: 2,
                omitted: vec![1],
                ..status(3, vec![record("other", Idle, None, 3)])
            };
            recovered.apply(&targets, "s", "run", baseline, now);
            assert!(notifications(&mut recovered, &targets).is_empty());

            // Idle is a later transition of the finish that preceded recovery.
            let returned = ProgramStatus {
                background,
                ..status(4, vec![idle(1, 4)])
            };
            recovered.apply(&targets, "s", "run", returned, now);
            assert!(notifications(&mut recovered, &targets).is_empty());
            recovered.apply(&targets, "s", "run", status(5, vec![idle(1, 4)]), now);
            assert!(notifications(&mut recovered, &targets).is_empty());
            assert_eq!(state(&recovered, &targets, "s", now), Some(State::Finished));
            assert!(recovered.entry(&targets, "s").is_some());

            // A record created after recovery has a fresh finish, even if Done
            // fell between polls and the first observation is Idle.
            let new = ProgramRecord {
                id: "new".into(),
                ..idle(6, 7)
            };
            recovered.apply(&targets, "s", "run", status(7, vec![idle(1, 4), new]), now);
            assert_eq!(
                notifications(&mut recovered, &targets),
                [("pane-s".into(), State::Finished)]
            );

            // A known fresh Done in the older record keeps its own raise.
            let fresh = ProgramRecord {
                created: 1,
                ..record("a", Done, Some(Working), 9)
            };
            recovered.apply(&targets, "s", "run", status(9, vec![fresh]), now);
            recovered.apply(&targets, "s", "run", status(10, vec![idle(1, 10)]), now);
            assert_eq!(
                notifications(&mut recovered, &targets),
                [("pane-s".into(), State::Finished)]
            );
            assert!(notifications(&mut recovered, &targets).is_empty());

            let fresh = ProgramRecord {
                created: 1,
                ..record("a", Idle, Some(Working), 12)
            };
            recovered.apply(&targets, "s", "run", status(12, vec![fresh]), now);
            assert_eq!(
                notifications(&mut recovered, &targets),
                [("pane-s".into(), State::Finished)]
            );

            // A later changed Idle proves another episode in this tracked
            // record, even when its intermediate Working and Done were missed.
            recovered.apply(&targets, "s", "run", status(15, vec![idle(1, 15)]), now);
            assert_eq!(
                notifications(&mut recovered, &targets),
                [("pane-s".into(), State::Finished)]
            );
            assert!(notifications(&mut recovered, &targets).is_empty());
        }
    }

    #[test]
    fn set_sidebar_sets_and_keeps_off() {
        let mut attention = Attention::new(true);
        for open in [false, false, true, true, false] {
            attention.handled(&Action::SetSidebar { open }, None, &[], false, false);
            assert_eq!(
                attention.sidebar(),
                if open { Sidebar::Open } else { Sidebar::Closed }
            );
        }
        let mut off = Attention::new(false);
        for open in [true, false] {
            off.set_sidebar(open);
            assert_eq!(off.sidebar(), Sidebar::Off);
        }
    }

    #[test]
    fn targets_list_panes_then_popups_and_name_the_focused_terminal() {
        let tabs = vec![
            // An established tab's Files pair is an ordinary popup.
            tab("t1", &["s1", "s2"], &[("files", "s5")], None),
            tab("t2", &["s3"], &[("agent", "s4")], Some("s4")),
        ];
        let (found, focus) = targets(&[snapshot("t2", tabs.clone())]);
        let order: Vec<_> = found
            .iter()
            .map(|target| {
                (
                    target.tab,
                    target.position,
                    target.id.as_str(),
                    target.agent(),
                )
            })
            .collect();
        assert_eq!(
            order,
            [
                (0, 0, "pane-s1", false),
                (0, 1, "pane-s2", false),
                (0, 2, "popup-s5", false),
                (1, 0, "pane-s3", false),
                (1, 1, "popup-s4", true),
            ]
        );
        assert_eq!(focus.as_deref(), Some("s4"));
        assert_eq!(targets(&[snapshot("t1", tabs)]).1.as_deref(), Some("s1"));
    }

    #[test]
    fn a_pending_tabs_pair_is_polled_only_once_its_tab_commits() {
        // A pending tab: no panes and exactly one selected Files pair.
        let pending = Tab {
            pending: true,
            selected_pane: None,
            selected_popup: Some("popup-s2".into()),
            columns: Vec::new(),
            ..tab("t2", &["s2"], &[("files", "s2")], Some("s2"))
        };
        let established = tab("t1", &["s1"], &[], None);
        let (found, focus) = targets(&[snapshot("t2", vec![established.clone(), pending.clone()])]);
        let sessions: Vec<_> = found.iter().map(|target| target.session.as_str()).collect();
        assert_eq!(sessions, ["s1"]);
        assert_eq!(focus, None);

        // A pick commits the tab: its first pane starts and the pair stays as Files.
        let committed = tab("t2", &["s3"], &[("files", "s2")], None);
        let (found, focus) = targets(&[snapshot("t2", vec![established, committed])]);
        let sessions: Vec<_> = found.iter().map(|target| target.session.as_str()).collect();
        assert_eq!(sessions, ["s1", "s3", "s2"]);
        assert_eq!(focus.as_deref(), Some("s3"));
    }

    #[test]
    fn raises_follow_the_changes_eon_c31_names() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let base = Instant::now();
        let at = |attention: &mut Attention, update: u64, records: Vec<ProgramRecord>| {
            let now = base + Duration::from_secs(update);
            attention.apply(&targets, "s", "run", status(update, records), now);
            state(attention, &targets, "s", now)
        };
        let secs = |secs| Some(base + Duration::from_secs(secs));
        // One record, created at update 1, through its state changes.
        let a = |state, previous, changed| ProgramRecord {
            created: 1,
            ..record("a", state, previous, changed)
        };

        // Created in done; an idle from that done keeps its raise, which
        // orders the queue, while the row shows the idle's own change.
        assert_eq!(
            at(&mut attention, 1, vec![a(Done, None, 1)]),
            Some(State::Finished)
        );
        assert_eq!(
            at(&mut attention, 2, vec![a(Idle, Some(Done), 2)]),
            Some(State::Finished)
        );
        assert_eq!(attention.entry(&targets, "s").map(|key| key.1), secs(1));
        assert_eq!(
            attention.shown(&targets[0], base).unwrap().changed_at,
            secs(2)
        );
        attention.see("s");
        // A same-state re-report keeps the seen raise.
        let mut repeat = a(Idle, Some(Done), 2);
        repeat.updated = 3;
        assert_eq!(at(&mut attention, 3, vec![repeat]), Some(State::Idle));
        // working -> idle raises; blocked -> idle and error -> idle do not.
        assert_eq!(
            at(&mut attention, 4, vec![a(Working, Some(Idle), 4)]),
            Some(State::Working)
        );
        assert_eq!(
            at(&mut attention, 5, vec![a(Idle, Some(Working), 5)]),
            Some(State::Finished)
        );
        attention.see("s");
        assert_eq!(
            at(&mut attention, 6, vec![a(Blocked, Some(Idle), 6)]),
            Some(State::NeedsInput)
        );
        assert_eq!(
            at(&mut attention, 7, vec![a(Idle, Some(Blocked), 7)]),
            Some(State::Idle)
        );
        assert_eq!(
            at(&mut attention, 8, vec![a(Error, Some(Idle), 8)]),
            Some(State::Error)
        );
        assert_eq!(
            at(&mut attention, 9, vec![a(Idle, Some(Error), 9)]),
            Some(State::Idle)
        );
        // Created idle never raises; an idle from a done never seen raises at
        // its own change.
        assert_eq!(
            at(&mut attention, 10, vec![record("b", Idle, None, 10)]),
            Some(State::Idle)
        );
        assert_eq!(
            at(&mut attention, 11, vec![record("c", Idle, Some(Done), 11)]),
            Some(State::Finished)
        );
        assert_eq!(attention.entry(&targets, "s").map(|key| key.1), secs(11));
    }

    #[test]
    fn clears_drop_unseen_raises_and_a_restarted_provider_raises_anew() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let base = Instant::now();
        let apply = |attention: &mut Attention, update: u64, records| {
            let now = base + Duration::from_secs(update);
            attention.apply(&targets, "s", "run", status(update, records), now);
        };

        // An unseen finish vanishes with its record.
        apply(&mut attention, 1, vec![record("a", Done, None, 1)]);
        assert_eq!(
            state(&attention, &targets, "s", base),
            Some(State::Finished)
        );
        apply(&mut attention, 2, Vec::new());
        assert_eq!(state(&attention, &targets, "s", base), None);

        // A provider that clears and reports again raises again, though its
        // earlier finish was seen.
        apply(&mut attention, 3, vec![record("a", Done, None, 3)]);
        attention.see("s");
        apply(&mut attention, 5, vec![record("a", Done, None, 5)]);
        assert_eq!(
            state(&attention, &targets, "s", base),
            Some(State::Finished)
        );
        // So does one that clears and reports again within one poll and
        // arrives as an idle from its new done.
        attention.see("s");
        let again = ProgramRecord {
            created: 7,
            ..record("a", Idle, Some(Done), 8)
        };
        apply(&mut attention, 8, vec![again]);
        assert_eq!(
            state(&attention, &targets, "s", base),
            Some(State::Finished)
        );

        // Within one terminal, a tie in state goes to the most recent change.
        apply(
            &mut attention,
            11,
            vec![
                record("x", Blocked, None, 10),
                record("y", Blocked, None, 11),
            ],
        );
        let shown = attention.shown(&targets[0], base).unwrap();
        assert_eq!(shown.record.unwrap().id, "y");
        assert_eq!(
            attention.entry(&targets, "s").map(|key| key.1),
            shown.changed_at
        );
    }

    #[test]
    fn newer_work_sees_an_older_finish_but_never_an_error() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let base = Instant::now();
        let at = |attention: &mut Attention, update: u64, records: Vec<ProgramRecord>| {
            let now = base + Duration::from_secs(update);
            attention.apply(&targets, "s", "run", status(update, records), now);
            state(attention, &targets, "s", now)
        };
        // As Claude Code reports: its session's record has no id, and each
        // subagent's has its own, which goes working, then is cleared.
        let main = |state, previous, changed| ProgramRecord {
            created: 1,
            ..record("", state, previous, changed)
        };
        let agent = |created| record("a8196066adeaa6815", Working, None, created);

        // A finish after the work raises.
        assert_eq!(
            at(&mut attention, 2, vec![main(Working, None, 1), agent(2)]),
            Some(State::Working)
        );
        assert_eq!(
            at(&mut attention, 3, vec![main(Done, Some(Working), 3)]),
            Some(State::Finished)
        );
        // Work that changed after an unseen finish hides it, and the finish
        // stays seen once the work stops.
        assert_eq!(
            at(
                &mut attention,
                4,
                vec![main(Done, Some(Working), 3), agent(4)]
            ),
            Some(State::Working)
        );
        assert_eq!(
            at(&mut attention, 5, vec![main(Done, Some(Working), 3)]),
            Some(State::Idle)
        );
        // An older working record does not hide a newer finish.
        assert_eq!(
            at(
                &mut attention,
                7,
                vec![main(Done, Some(Working), 7), agent(6)]
            ),
            Some(State::Finished)
        );
        assert_eq!(
            attention.entry(&targets, "s").map(|key| key.1),
            Some(base + Duration::from_secs(7))
        );
        // Newer work never sees an error.
        assert_eq!(
            at(
                &mut attention,
                9,
                vec![main(Error, Some(Done), 8), agent(9)]
            ),
            Some(State::Error)
        );

        // An idle that keeps its done's raise compares at that done: first
        // seen beside work that changed between the two, it shows the work.
        let c = |state, previous, changed| ProgramRecord {
            created: 10,
            ..record("c", state, previous, changed)
        };
        let w = |state, previous, changed| ProgramRecord {
            created: 11,
            ..record("w", state, previous, changed)
        };
        assert_eq!(
            at(&mut attention, 10, vec![c(Done, None, 10)]),
            Some(State::Finished)
        );
        assert_eq!(
            at(
                &mut attention,
                12,
                vec![c(Idle, Some(Done), 12), w(Working, None, 11)]
            ),
            Some(State::Working)
        );
        // The working record's own finish raises, and an idle raised from
        // working, as Codex reports, is seen by newer work in turn.
        assert_eq!(
            at(
                &mut attention,
                13,
                vec![c(Idle, Some(Done), 12), w(Idle, Some(Working), 13)]
            ),
            Some(State::Finished)
        );
        assert_eq!(
            at(
                &mut attention,
                14,
                vec![
                    c(Idle, Some(Done), 12),
                    w(Idle, Some(Working), 13),
                    record("y", Working, None, 14)
                ]
            ),
            Some(State::Working)
        );
    }

    #[test]
    fn background_masks_finishes_and_idle_and_holds_their_raise() {
        let tabs = vec![tab("t", &["s1", "s2", "s3", "s4"], &[], None)];
        let (targets, _) = targets(&[snapshot("t", tabs)]);
        let mut attention = Attention::new(true);
        let base = Instant::now();
        let at = |attention: &mut Attention,
                  session: &str,
                  update: u64,
                  background: u8,
                  records: Vec<ProgramRecord>| {
            let now = base + Duration::from_secs(update);
            let reply = ProgramStatus {
                background,
                ..status(update, records)
            };
            attention.apply(&targets, session, "run", reply, now);
            state(attention, &targets, session, now)
        };
        // As Claude Code reports a background task: its session's record goes
        // done while the task runs, so it waits on that work, out of the queue.
        let main = |state, previous, changed| ProgramRecord {
            created: 1,
            ..record("", state, previous, changed)
        };
        assert_eq!(
            at(
                &mut attention,
                "s1",
                2,
                1,
                vec![main(Done, Some(Working), 2)]
            ),
            Some(State::Background)
        );
        assert_eq!(attention.entry(&targets, "s1"), None);
        // When the work ends, the held raise shows finished.
        assert_eq!(
            at(
                &mut attention,
                "s1",
                3,
                0,
                vec![main(Done, Some(Working), 2)]
            ),
            Some(State::Finished)
        );
        // An idle, raised or not, waits too; errors and needs input show.
        assert_eq!(
            at(&mut attention, "s1", 4, 2, vec![main(Idle, Some(Done), 4)]),
            Some(State::Background)
        );
        assert_eq!(
            at(&mut attention, "s2", 1, 1, vec![record("", Idle, None, 1)]),
            Some(State::Background)
        );
        assert_eq!(
            at(&mut attention, "s3", 1, 1, vec![record("", Error, None, 1)]),
            Some(State::Error)
        );
        assert_eq!(
            at(
                &mut attention,
                "s4",
                1,
                1,
                vec![record("", Blocked, None, 1)]
            ),
            Some(State::NeedsInput)
        );

        // Work that changed after the finish sees it, as without background:
        // a subagent starts, then ends with the background work.
        let agent = record("a8196066adeaa6815", Working, None, 5);
        assert_eq!(
            at(
                &mut attention,
                "s1",
                5,
                1,
                vec![main(Idle, Some(Done), 4), agent]
            ),
            Some(State::Working)
        );
        assert_eq!(
            at(&mut attention, "s1", 6, 0, vec![main(Idle, Some(Done), 4)]),
            Some(State::Idle)
        );
        // Focus sees a raise that background holds.
        assert_eq!(
            at(&mut attention, "s3", 2, 1, vec![record("", Done, None, 2)]),
            Some(State::Background)
        );
        attention.observe(Some("s3".into()), true);
        assert_eq!(
            at(&mut attention, "s3", 3, 0, vec![record("", Done, None, 2)]),
            Some(State::Idle)
        );

        // Background ranks below working and above idle.
        let rollup = |attention: &Attention| attention.rollup(&targets, 0, Some(0), base);
        at(
            &mut attention,
            "s3",
            4,
            0,
            vec![record("", Working, None, 4)],
        );
        at(&mut attention, "s4", 2, 0, vec![record("", Idle, None, 2)]);
        assert_eq!(rollup(&attention), Some(State::Working));
        at(&mut attention, "s3", 5, 0, vec![]);
        assert_eq!(rollup(&attention), Some(State::Background));
        at(&mut attention, "s2", 2, 0, vec![record("", Idle, None, 1)]);
        assert_eq!(rollup(&attention), Some(State::Idle));
    }

    #[test]
    fn identity_fixes_change_times_and_discards_older_replies_until_a_new_run() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s"], &[], None)])]);
        let mut attention = Attention::new(true);
        let base = Instant::now();
        let done = |age| ProgramRecord {
            changed_age_ms: age,
            ..record("a", Done, Some(Working), 5)
        };
        let changed_at =
            |attention: &Attention| attention.shown(&targets[0], base).unwrap().changed_at;
        attention.apply(
            &targets,
            "s",
            "run",
            status(5, vec![done(1000)]),
            base + Duration::from_secs(10),
        );
        let fixed = Some(base + Duration::from_secs(9));
        assert_eq!(changed_at(&attention), fixed);

        // An out-of-order reply is discarded.
        attention.apply(
            &targets,
            "s",
            "run",
            status(4, vec![record("a", Working, None, 4)]),
            base,
        );
        assert_eq!(
            state(&attention, &targets, "s", base),
            Some(State::Finished)
        );
        // Polls never move the fixed time, whatever the reported age.
        attention.apply(
            &targets,
            "s",
            "run",
            status(6, vec![done(1600)]),
            base + Duration::from_millis(10_500),
        );
        assert_eq!(changed_at(&attention), fixed);

        // A record omitted for size keeps its time, and focus sees it while
        // it is omitted.
        let crowded = ProgramStatus {
            count: 2,
            background: 0,
            processes: Default::default(),
            foreground: Foreground::Child,
            update: 7,
            terminal_title: String::new(),
            omitted: vec![5],
            records: vec![record("b", Idle, None, 7)],
        };
        attention.apply(
            &targets,
            "s",
            "run",
            crowded,
            base + Duration::from_secs(11),
        );
        attention.see("s");
        attention.apply(
            &targets,
            "s",
            "run",
            status(8, vec![done(5000), record("b", Idle, None, 7)]),
            base + Duration::from_secs(12),
        );
        assert_eq!(state(&attention, &targets, "s", base), Some(State::Idle));
        let a = |attention: &Attention| attention.terminals[0].records[0].changed_at;
        assert_eq!(Some(a(&attention)), fixed);

        // Records seen and then cleared while `a` stays omitted are
        // forgotten, and `a` keeps its seen raise however many go.
        let churn = 9..9 + 2 * 256;
        for update in churn.clone() {
            let churning = ProgramStatus {
                count: 2,
                background: 0,
                processes: Default::default(),
                foreground: Foreground::Child,
                update,
                terminal_title: String::new(),
                omitted: vec![5],
                records: vec![record(&format!("r{update}"), Done, Some(Working), update)],
            };
            attention.apply(
                &targets,
                "s",
                "run",
                churning,
                base + Duration::from_secs(13),
            );
            attention.see("s");
        }
        assert_eq!(attention.terminals[0].omitted.len(), 1);
        attention.apply(
            &targets,
            "s",
            "run",
            status(churn.end, vec![done(5000)]),
            base + Duration::from_secs(13),
        );
        assert_eq!(state(&attention, &targets, "s", base), Some(State::Idle));

        // A new run starts empty, so its done is a new, unseen raise.
        attention.apply(
            &targets,
            "s",
            "run-2",
            status(1, vec![done(0)]),
            base + Duration::from_secs(14),
        );
        let shown = attention.shown(&targets[0], base).unwrap();
        assert_eq!(shown.state, State::Finished);
        assert_eq!(shown.changed_at, Some(base + Duration::from_secs(14)));
    }

    #[test]
    fn stale_results_keep_their_state_and_only_agent_popups_start_unavailable() {
        let shown_snapshot = snapshot("t", vec![tab("t", &["s"], &[("agent", "a")], None)]);
        let (targets, _) = targets(slice::from_ref(&shown_snapshot));
        let mut attention = Attention::new(true);
        let base = Instant::now();
        assert_eq!(state(&attention, &targets, "s", base), None);
        assert_eq!(
            state(&attention, &targets, "a", base),
            Some(State::Unavailable)
        );

        let working = ProgramStatus {
            count: 3,
            terminal_title: "eon-9a 🪐".into(),
            ..status(1, vec![record("w", Working, None, 1)])
        };
        attention.apply(&targets, "s", "run", working.clone(), base);
        let shown = attention.shown(&targets[0], base + STALE_AFTER).unwrap();
        assert!(!shown.stale);
        assert_eq!(shown.others, 2);
        let late = base + STALE_AFTER + Duration::from_millis(100);
        let shown = attention.shown(&targets[0], late).unwrap();
        assert!(shown.stale);
        assert_eq!(shown.state, State::Working);
        // The terminal title passes through unchanged as the name, which a
        // stale terminal keeps and the next reply replaces.
        let name = |attention: &mut Attention| {
            let mut presented = shown_snapshot.clone();
            let window = [presented.clone()];
            attention.present(&mut presented, &window, false, late);
            let pane = &presented.tabs[0].columns[0].panes[0];
            let record = pane.attention.as_ref().unwrap().record.as_ref().unwrap();
            (record.name.clone(), record.stale)
        };
        assert_eq!(name(&mut attention), ("eon-9a 🪐".into(), true));
        attention.apply(&targets, "s", "run", working.clone(), late);
        assert!(!attention.shown(&targets[0], late).unwrap().stale);
        let renamed = ProgramStatus {
            terminal_title: "eon-9b".into(),
            ..working
        };
        attention.apply(&targets, "s", "run", renamed, late);
        assert_eq!(name(&mut attention), ("eon-9b".into(), false));

        attention.apply(&targets, "a", "run", status(1, Vec::new()), base);
        assert_eq!(
            state(&attention, &targets, "a", base),
            Some(State::Unavailable)
        );
        attention.apply(
            &targets,
            "a",
            "run",
            status(2, vec![record("", Working, None, 2)]),
            base,
        );
        assert_eq!(state(&attention, &targets, "a", base), Some(State::Working));
    }

    #[test]
    fn seen_needs_an_attached_venus_and_the_exact_focused_terminal() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["s1", "s2"], &[], None)])]);
        let mut attention = Attention::new(true);
        let now = Instant::now();
        let check = |attention: &Attention, session| state(attention, &targets, session, now);
        let apply = |attention: &mut Attention, session, update, records| {
            attention.apply(&targets, session, "run", status(update, records), now);
        };

        apply(&mut attention, "s1", 1, vec![record("a", Done, None, 1)]);
        attention.observe(Some("s1".into()), false);
        assert_eq!(
            check(&attention, "s1"),
            Some(State::Finished),
            "seen while detached"
        );
        attention.observe(Some("s1".into()), true);
        assert_eq!(
            check(&attention, "s1"),
            Some(State::Idle),
            "attach sees the focused terminal"
        );

        // A raise arriving while its terminal is focused is seen at once; one
        // elsewhere is not.
        apply(
            &mut attention,
            "s1",
            2,
            vec![record("a", Error, Some(Done), 2)],
        );
        assert_eq!(check(&attention, "s1"), Some(State::Idle));
        apply(&mut attention, "s2", 1, vec![record("b", Done, None, 1)]);
        assert_eq!(check(&attention, "s2"), Some(State::Finished));

        // Focus arriving sees it; needs input survives viewing.
        apply(
            &mut attention,
            "s1",
            3,
            vec![record("a", Blocked, Some(Error), 3)],
        );
        attention.observe(Some("s2".into()), true);
        assert_eq!(check(&attention, "s2"), Some(State::Idle));
        attention.observe(Some("s1".into()), true);
        assert_eq!(check(&attention, "s1"), Some(State::NeedsInput));

        // FocusAttention sees its target's raises.
        apply(
            &mut attention,
            "s2",
            2,
            vec![record("b", Error, Some(Done), 2)],
        );
        assert_eq!(check(&attention, "s2"), Some(State::Error));
        attention.see("s2");
        assert_eq!(check(&attention, "s2"), Some(State::Idle));

        // After detaching nothing becomes seen.
        attention.observe(Some("s1".into()), false);
        apply(
            &mut attention,
            "s1",
            4,
            vec![record("a", Error, Some(Blocked), 4)],
        );
        assert_eq!(check(&attention, "s1"), Some(State::Error));
    }

    /// Workspace `id`'s own snapshot while `shown` is the shown one.
    fn in_workspace(id: &str, shown: &str, active: &str, tabs: Vec<Tab>) -> Snapshot {
        Snapshot {
            focus: None,
            input_lock: crate::fixtures::input_lock(),
            input_locked: false,
            released_shortcuts: Default::default(),
            workspace: id.into(),
            active_workspace: shown.into(),
            ..snapshot(active, tabs)
        }
    }

    #[test]
    fn the_snapshot_carries_the_queue_in_its_total_order_across_workspaces() {
        let mut window = [
            in_workspace(
                "s1",
                "s1",
                "t1",
                vec![
                    tab(
                        "t1",
                        &["finished", "working", "idle", "background", "seen"],
                        &[("agent", "unavailable")],
                        None,
                    ),
                    tab("t2", &["error", "equal-a", "equal-b"], &[], None),
                ],
            ),
            in_workspace(
                "s2",
                "s1",
                "t3",
                vec![tab("t3", &["needs", "other"], &[("agent", "hidden")], None)],
            ),
        ];
        // Target ids are local to a workspace, even when the sessions differ.
        window[1].tabs[0].columns[0].panes[1].id = "pane-finished".into();
        window[0].tabs[0].selected_pane = Some("pane-working".into());
        window[0].tabs[0].columns[0].expanded = "pane-working".into();
        let infos = window
            .iter()
            .enumerate()
            .map(|(index, workspace)| eonw::WorkspaceInfo {
                id: workspace.workspace.clone(),
                persistent_id: Some(workspace.workspace.clone()),
                registration_error: None,
                name: None,
                tab_count: workspace.tabs.len(),
                attention: None,
                recency: index as u8,
            })
            .collect::<Vec<_>>();
        for workspace in &mut window {
            workspace.workspaces = infos.clone();
        }
        let (targets, _) = targets(&window);
        let base = Instant::now();
        let now = base + Duration::from_secs(4);
        let mut attention = Attention::new(true);
        for (session, state, seconds) in [
            ("finished", Done, 0),
            ("error", Error, 1),
            ("needs", Blocked, 2),
            ("hidden", Blocked, 3),
            ("equal-b", Done, 0),
            ("equal-a", Done, 0),
            ("other", Done, 1),
            ("working", Working, 0),
            ("idle", Idle, 0),
            ("background", Done, 0),
            ("seen", Done, 0),
        ] {
            let mut reply = status(1, vec![record("a", state, None, 1)]);
            if session == "background" {
                reply.background = 1;
            }
            attention.apply(
                &targets,
                session,
                "run",
                reply,
                base + Duration::from_secs(seconds),
            );
        }
        attention.see("seen");
        let expected = [
            ("s2", "t3", "pane-needs", State::NeedsInput),
            ("s2", "t3", "popup-hidden", State::NeedsInput),
            ("s1", "t2", "pane-error", State::Error),
            ("s1", "t1", "pane-finished", State::Finished),
            ("s1", "t2", "pane-equal-a", State::Finished),
            ("s1", "t2", "pane-equal-b", State::Finished),
            ("s2", "t3", "pane-finished", State::Finished),
        ];
        let mut projected = window[0].clone();
        attention.present(&mut projected, &window, true, now);
        let entries = projected
            .attention_queue
            .iter()
            .map(|entry| {
                (
                    entry.workspace.as_str(),
                    entry.tab.as_str(),
                    entry.target.as_str(),
                    entry.attention.state,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(entries, expected);
        assert!(
            projected.attention_queue[3]
                .attention
                .record
                .as_ref()
                .unwrap()
                .stale
        );
        assert_eq!(
            projected.tabs[0].popups[0]
                .attention
                .as_ref()
                .unwrap()
                .state,
            State::Unavailable
        );
        for source in &window {
            let mut reply = source.clone();
            attention.present(&mut reply, &window, true, now);
            assert_eq!(reply.attention_queue, projected.attention_queue);
            for entry in reply
                .attention_queue
                .iter()
                .filter(|entry| entry.workspace == reply.workspace)
            {
                let tab = reply.tabs.iter().find(|tab| tab.id == entry.tab).unwrap();
                let carried = tab
                    .panes()
                    .map(|pane| (&pane.id, &pane.attention))
                    .chain(tab.popups.iter().map(|popup| (&popup.id, &popup.attention)))
                    .find(|(id, _)| **id == entry.target)
                    .unwrap()
                    .1;
                assert_eq!(carried.as_ref(), Some(&entry.attention));
            }
        }
        let mut absent = projected.clone();
        absent.workspace = "s9".into();
        attention.present(&mut absent, &window, true, now);
        assert_eq!(absent.attention_queue, projected.attention_queue);

        // Apply each jump's focus and returned cursor as the supervisor does.
        for &(workspace, tab, target, _) in expected.iter().chain(&expected[..1]) {
            let (destination, action, key) = attention.jump(&window, true).unwrap();
            assert_eq!(destination, workspace);
            assert_eq!(
                action,
                Action::FocusAttention {
                    tab: tab.into(),
                    target: target.into()
                }
            );
            for snapshot in &mut window {
                snapshot.active_workspace = workspace.into();
                if snapshot.workspace != workspace {
                    continue;
                }
                snapshot.active_tab = tab.into();
                let tab = snapshot
                    .tabs
                    .iter_mut()
                    .find(|item| item.id == tab)
                    .unwrap();
                if tab.popups.iter().any(|popup| popup.id == target) {
                    tab.selected_popup = Some(target.into());
                } else {
                    tab.selected_popup = None;
                    tab.selected_pane = Some(target.into());
                    tab.columns[0].expanded = target.into();
                }
            }
            attention.handled(&action, Some(key), &window, true, false);
        }
    }

    #[test]
    fn cross_workspace_focus_sees_the_finish_and_resets_the_queue_cursor() {
        use crate::{
            managed_environment::{PopupCatalog, PopupCommand, PopupDefinition},
            workspace::{Session, WorkspaceSet},
        };
        use eon_workspace_protocol::v53::{PopupKey, WorkspaceAction};
        let mut window = WorkspaceSet::with_recovered_sessions(
            "/runtime".into(),
            "/".into(),
            Some("/".into()),
            (1..=3)
                .map(|n| {
                    (
                        n,
                        Session {
                            id: format!("terminal-{n}"),
                            endpoint: format!("/runtime/{n}.sock").into(),
                        },
                    )
                })
                .collect(),
            PopupCatalog {
                input_lock: crate::fixtures::input_lock(),
                released_shortcuts: Default::default(),
                geometry: PopupGeometry {
                    side_margin: 8.0,
                    vertical_margin: 4.0,
                },
                entries: vec![PopupDefinition {
                    id: "project".into(),
                    label: "Project".into(),
                    shortcut: PopupKey::Unbound,
                    command: PopupCommand::Argv(Vec::new()),
                    keep_alive: false,
                }],
            },
        )
        .unwrap();
        window
            .dispatch(
                "new",
                None,
                Action::Workspace(WorkspaceAction::NewWorkspace {
                    name: None,
                    focus: false,
                }),
                |_, _| Ok(Default::default()),
                |_| Ok(()),
            )
            .unwrap();
        // Without a Files entry, the new workspace starts its first pane at once.
        let before = window.snapshots();
        let hidden = before[1].tabs[0].panes().next().unwrap();
        let (targets, focus) = targets(&before);
        let mut attention = Attention::new(true);
        attention.observe(focus, true);
        let now = Instant::now();
        for (session, state) in [
            ("terminal-2", Blocked),
            ("terminal-3", Blocked),
            (&hidden.session, Done),
        ] {
            attention.apply(
                &targets,
                session,
                "run",
                status(1, vec![record("a", state, None, 1)]),
                now,
            );
        }
        assert_eq!(
            step(&mut attention, &targets, true).unwrap().session,
            "terminal-2"
        );
        // A hidden caller can focus the already-focused shown terminal too.
        let shown = before[0].tabs[0].panes().next().unwrap();
        let already_shown = Action::FocusAttention {
            tab: before[0].tabs[0].id.clone(),
            target: shown.id.clone(),
        };
        let cursor_before_local = attention.cursor;
        assert!(
            window
                .attention_destination(None, &before[0].tabs[0].id)
                .is_none()
        );
        window
            .dispatch(
                "local-same-focus",
                None,
                already_shown.clone(),
                |_, _| Ok(Default::default()),
                |_| Ok(()),
            )
            .unwrap();
        attention.handled(&already_shown, None, &window.snapshots(), true, false);
        assert_eq!(
            attention.cursor, cursor_before_local,
            "same-workspace focus behavior stays unchanged"
        );
        let direct_cross_workspace = window
            .attention_destination(Some(&hidden.session), &before[0].tabs[0].id)
            .is_some();
        assert!(direct_cross_workspace);
        window
            .dispatch(
                "shown-from-hidden",
                Some(&hidden.session),
                already_shown.clone(),
                |_, _| Ok(Default::default()),
                |_| Ok(()),
            )
            .unwrap();
        attention.handled(
            &already_shown,
            None,
            &window.snapshots(),
            true,
            direct_cross_workspace,
        );
        assert_eq!(
            attention.cursor, None,
            "a direct cross-workspace focus resets the cursor even when shown focus is unchanged"
        );
        step(&mut attention, &targets, true).unwrap();
        let cursor = attention.cursor;
        let tab = before[1].tabs[0].id.clone();
        let stale = window
            .dispatch(
                "stale",
                None,
                Action::FocusAttention {
                    tab: tab.clone(),
                    target: "missing-pane".into(),
                },
                |_, _| Ok(Default::default()),
                |_| Ok(()),
            )
            .unwrap_err();
        assert_eq!(stale.code, "stale-target");
        assert_eq!(window.snapshots(), before);
        assert_eq!(attention.cursor, cursor);
        let action = Action::FocusAttention {
            tab,
            target: hidden.id.clone(),
        };
        window
            .dispatch(
                "focus",
                None,
                action.clone(),
                |_, _| Ok(Default::default()),
                |_| Ok(()),
            )
            .unwrap();
        attention.handled(&action, None, &window.snapshots(), true, false);
        let mut reply = window.snapshot();
        attention.present(&mut reply, &window.snapshots(), true, now);
        assert_eq!(reply.workspace, before[1].workspace);
        assert_eq!(
            reply.tabs[0].selected_pane.as_deref(),
            Some(hidden.id.as_str())
        );
        assert!(
            !reply
                .attention_queue
                .iter()
                .any(|entry| entry.target == hidden.id)
        );
        assert_eq!(attention.cursor, None);
        let (_, next, _) = attention.jump(&window.snapshots(), true).unwrap();
        assert_eq!(
            next,
            Action::FocusAttention {
                tab: before[0].tabs[0].id.clone(),
                target: "p2".into()
            }
        );
    }

    #[test]
    fn hidden_raises_stay_unseen_and_the_queue_crosses_into_their_workspace() {
        let window = |shown: &str, focus: &str| {
            let mut hidden = tab("t2", &["s2", "s3"], &[], None);
            hidden.selected_pane = Some(format!("pane-{focus}"));
            hidden.columns[0].expanded = format!("pane-{focus}");
            [
                in_workspace("s1", shown, "t1", vec![tab("t1", &["s1"], &[], None)]),
                in_workspace("s2", shown, "t2", vec![hidden]),
            ]
        };
        let before = window("s1", "s2");
        let (targets, focus) = targets(&before);
        assert_eq!(
            focus.as_deref(),
            Some("s1"),
            "only the shown workspace focuses"
        );
        let mut attention = Attention::new(true);
        let now = Instant::now();
        attention.observe(focus, true);
        for session in ["s2", "s3"] {
            attention.apply(
                &targets,
                session,
                "run",
                status(1, vec![record("a", Done, None, 1)]),
                now,
            );
        }

        // A reply to a caller in the hidden workspace sees nothing there, and each workspace
        // carries its own rollup.
        let mut reply = before[1].clone();
        reply.workspaces = ["s1", "s2"]
            .map(|id| eon_workspace_protocol::v53::WorkspaceInfo {
                id: id.into(),
                persistent_id: Some(id.into()),
                registration_error: None,
                ..reply.workspaces[0].clone()
            })
            .into();
        attention.present(&mut reply, &before, true, now);
        assert_eq!(
            reply.tabs[0].columns[0].panes[0]
                .attention
                .as_ref()
                .unwrap()
                .state,
            State::Finished
        );
        assert_eq!(reply.tabs[0].attention_rollup, Some(State::Finished));
        let rollups: Vec<_> = reply.workspaces.iter().map(|info| info.attention).collect();
        assert_eq!(rollups, [None, Some(State::Finished)]);

        // The queue reaches the hidden terminal; its jump shows s2 and sees
        // only the exact terminal it focuses.
        let (workspace, action, key) = attention.jump(&before, true).unwrap();
        assert_eq!(workspace, "s2");
        assert_eq!(
            action,
            Action::FocusAttention {
                tab: "t2".into(),
                target: "pane-s2".into(),
            }
        );
        attention.handled(&action, Some(key), &window("s2", "s2"), true, false);
        assert_eq!(state(&attention, &targets, "s2", now), Some(State::Idle));
        assert_eq!(
            state(&attention, &targets, "s3", now),
            Some(State::Finished)
        );

        // Showing s1 again and then s2 with s3 focused sees s3.
        attention.observe(Some("s1".into()), true);
        assert_eq!(
            state(&attention, &targets, "s3", now),
            Some(State::Finished)
        );
        let after = window("s2", "s3");
        let mut shown = after[1].clone();
        attention.present(&mut shown, &after, true, now);
        assert_eq!(state(&attention, &targets, "s3", now), Some(State::Idle));
    }

    #[test]
    fn a_focus_reply_already_shows_the_focused_finish_as_seen() {
        let before = snapshot("t", vec![tab("t", &["s1", "s2"], &[], None)]);
        let (targets, focus) = targets(slice::from_ref(&before));
        let mut attention = Attention::new(true);
        let now = Instant::now();
        attention.observe(focus, true);
        attention.apply(
            &targets,
            "s2",
            "run",
            status(1, vec![record("a", Done, None, 1)]),
            now,
        );
        let mut after = before.clone();
        after.tabs[0].selected_pane = Some("pane-s2".into());
        after.tabs[0].columns[0].expanded = "pane-s2".into();
        let window = [after.clone()];
        attention.present(&mut after, &window, true, now);
        let pane = &after.tabs[0].columns[0].panes[1];
        assert_eq!(pane.attention.as_ref().unwrap().state, State::Idle);
        assert_eq!(after.tabs[0].attention_rollup, Some(State::Idle));
        assert_eq!(after.sidebar, Sidebar::Open);
    }

    #[test]
    fn the_queue_walks_its_total_order_and_its_cursor_resets() {
        let (targets, _) = targets(&[snapshot(
            "t1",
            vec![
                tab("t1", &["s1", "s2"], &[], None),
                tab("t2", &["s3"], &[("agent", "s4")], None),
            ],
        )]);
        let base = Instant::now();
        let mut attention = Attention::new(true);
        assert!(
            step(&mut attention, &targets, true).is_none(),
            "an empty queue moves nothing"
        );
        let apply = |attention: &mut Attention, session, secs, record: ProgramRecord| {
            let update = record.changed;
            attention.apply(
                &targets,
                session,
                "run",
                status(update, vec![record]),
                base + Duration::from_secs(secs),
            );
        };
        apply(&mut attention, "s3", 0, record("c", Done, None, 1));
        apply(&mut attention, "s1", 1, record("a", Done, None, 1));
        apply(&mut attention, "s2", 2, record("b", Blocked, None, 1));
        apply(&mut attention, "s4", 3, record("d", Error, None, 1));
        let walk = |attention: &mut Attention, forward| {
            step(attention, &targets, forward)
                .map(|target| target.session.clone())
                .unwrap()
        };

        // Class, then time; wrapping both ways.
        let order: Vec<_> = (0..5).map(|_| walk(&mut attention, true)).collect();
        assert_eq!(order, ["s2", "s4", "s3", "s1", "s2"]);
        assert_eq!(walk(&mut attention, false), "s1");
        assert_eq!(walk(&mut attention, false), "s3");

        // The cursor outlives its entry.
        attention.see("s3");
        assert_eq!(walk(&mut attention, true), "s1");
        assert_eq!(walk(&mut attention, true), "s2");
        assert_eq!(walk(&mut attention, true), "s4");

        // Any other focus move restarts at the front.
        attention.observe(Some("s3".into()), true);
        assert_eq!(walk(&mut attention, true), "s2");

        // A queue jump focuses its target as FocusAttention, keeps its
        // cursor though focus moved, and sees the target.
        let jumped = snapshot(
            "t2",
            vec![
                tab("t1", &["s1", "s2"], &[], None),
                tab("t2", &["s3"], &[("agent", "s4")], Some("s4")),
            ],
        );
        let (workspace, action, key) = attention.jump(slice::from_ref(&jumped), true).unwrap();
        assert_eq!(workspace, "s1");
        assert_eq!(
            action,
            Action::FocusAttention {
                tab: "t2".into(),
                target: "popup-s4".into(),
            }
        );
        attention.handled(&action, Some(key), slice::from_ref(&jumped), true, false);
        assert_eq!(state(&attention, &targets, "s4", base), Some(State::Idle));
        assert_eq!(walk(&mut attention, true), "s1");

        // A new entry of a higher class than the cursor's restarts at the
        // front; one of the cursor's class keeps the cursor.
        apply(&mut attention, "s3", 4, record("c", Done, Some(Working), 3));
        apply(
            &mut attention,
            "s4",
            5,
            record("d", Blocked, Some(Error), 2),
        );
        assert_eq!(walk(&mut attention, true), "s2");
        apply(&mut attention, "s1", 6, record("a", Blocked, Some(Done), 2));
        assert_eq!(walk(&mut attention, true), "s4");

        assert_eq!(
            attention.rollup(&targets, 0, Some(0), base),
            Some(State::NeedsInput)
        );
        assert_eq!(
            attention.rollup(&targets, 0, Some(1), base),
            Some(State::NeedsInput)
        );
        attention.apply(&targets, "s4", "run", status(3, Vec::new()), base);
        assert_eq!(
            attention.rollup(&targets, 0, Some(1), base),
            Some(State::Finished)
        );

        assert_eq!(attention.sidebar, Sidebar::Open);
        attention.handled(
            &Action::ToggleSidebar,
            None,
            slice::from_ref(&jumped),
            true,
            false,
        );
        assert_eq!(attention.sidebar, Sidebar::Closed);
        attention.toggle_sidebar();
        assert_eq!(attention.sidebar, Sidebar::Open);
        attention.sidebar = Sidebar::Off;
        attention.toggle_sidebar();
        assert_eq!(attention.sidebar, Sidebar::Off);
    }

    #[test]
    fn equal_times_order_by_tab_then_terminal_position() {
        let (targets, _) = targets(&[snapshot(
            "t1",
            vec![
                tab("t1", &["s1", "s2"], &[], None),
                tab("t2", &["s3"], &[], None),
            ],
        )]);
        let now = Instant::now();
        let mut attention = Attention::new(true);
        for session in ["s3", "s2", "s1"] {
            attention.apply(
                &targets,
                session,
                "run",
                status(1, vec![record("a", Done, None, 1)]),
                now,
            );
        }
        let order: Vec<_> = (0..3)
            .map(|_| {
                step(&mut attention, &targets, true)
                    .unwrap()
                    .session
                    .clone()
            })
            .collect();
        assert_eq!(order, ["s1", "s2", "s3"]);
    }

    /// Polls until `done` holds, as the supervisor loop does, checking that a
    /// poll never waits on a peer.
    fn poll_until(
        attention: &mut Attention,
        targets: &[Target],
        sessions: &mut [RunningSession],
        mut done: impl FnMut(&Attention) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(attention) {
            assert!(Instant::now() < deadline, "the poller never got there");
            let start = Instant::now();
            attention.poll(targets, sessions, start);
            attention.retain(targets, sessions);
            assert!(
                start.elapsed() < Duration::from_millis(50),
                "a poll waited on a peer"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }

    /// EON-C39: a poll reply reaches a subscriber in the loop turn that
    /// applies it, and so does a focus that sees the finish; a subscriber
    /// alone never sees it.
    #[test]
    fn a_subscriber_reads_attention_in_the_turn_that_applies_it() {
        use crate::{events::Projection, subscriptions::Subscribers};
        use eon_workspace_protocol::v53::{
            Change, EventKind, Filter, HEADER_BYTES, SubscriptionMessage, declared_message_len,
            decode_subscription_message,
        };
        use std::{io::Read, os::unix::net::UnixStream};
        let mut workspaces = [snapshot("t1", vec![tab("t1", &["terminal-1"], &[], None)])];
        // The wire carries each terminal's endpoint.
        workspaces[0].workspaces[0].persistent_id = Some(format!("ps-{:048x}", 1));
        let tab = &mut workspaces[0].tabs[0];
        tab.columns[0].panes[0].id = "p1".into();
        tab.columns[0].panes[0].label = "p1".into();
        tab.columns[0].panes[0].endpoint = b"/runtime/1.sock".to_vec();
        tab.columns[0].expanded = "p1".into();
        tab.selected_pane = Some("p1".into());
        let (targets, focus) = targets(&workspaces);
        let mut attention = Attention::new(true);
        // As the supervisor projects the window each turn.
        let project = |attention: &mut Attention, viewing| {
            let now = Instant::now();
            let mut presented = workspaces.clone();
            for snapshot in &mut presented {
                attention.present(snapshot, &workspaces, viewing, now);
            }
            Projection::new(&presented, attention.busy_terminals(&workspaces, &[], now))
        };
        let read = |peer: &mut UnixStream| {
            let mut message = vec![0; HEADER_BYTES];
            peer.read_exact(&mut message).unwrap();
            message.resize(declared_message_len(&message).unwrap(), 0);
            peer.read_exact(&mut message[HEADER_BYTES..]).unwrap();
            decode_subscription_message(&message).unwrap()
        };
        let state = |message| match message {
            SubscriptionMessage::Event(event) => match event.change {
                Change::Attention {
                    previous,
                    attention,
                    ..
                } => (previous, attention.map(|attention| attention.state)),
                change => panic!("{change:?}"),
            },
            message => panic!("{message:?}"),
        };

        let mut subscribers = Subscribers::new("g1-00000000000000000000000000000001");
        let subscriber = subscribers
            .subscribe(
                project(&mut attention, false),
                &Filter {
                    kinds: vec![EventKind::Attention],
                    ..Filter::default()
                },
                None,
                None,
                "g1-00000000000000000000000000000001",
                None,
                Instant::now(),
            )
            .unwrap();
        let (stream, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        subscribers.attach(stream, subscriber, Instant::now());
        assert!(matches!(
            read(&mut peer),
            SubscriptionMessage::Subscribed(_)
        ));
        assert!(matches!(read(&mut peer), SubscriptionMessage::Tabs(_)));

        // The poller applies a finish; the same turn publishes it.
        attention.apply(
            &targets,
            "terminal-1",
            "run-1",
            status(1, vec![record("a", Done, Some(Working), 1)]),
            Instant::now(),
        );
        subscribers.turn(project(&mut attention, false), Instant::now());
        assert_eq!(state(read(&mut peer)), (None, Some(State::Finished)));

        // Turns without a viewed window, as a subscriber alone sees the
        // window, keep the finish unseen.
        for _ in 0..3 {
            attention.observe(focus.clone(), false);
            subscribers.turn(project(&mut attention, false), Instant::now());
        }
        // A focus that sees it, in a viewed window, is the next event.
        attention.observe(focus.clone(), true);
        subscribers.turn(project(&mut attention, true), Instant::now());
        assert_eq!(
            state(read(&mut peer)),
            (Some(State::Finished), Some(State::Idle))
        );
    }

    #[test]
    fn unwinding_reaps_a_stopped_orbit_and_its_child() {
        use crate::test_support::{wait_for, wait_until};
        use rustix::process::{WaitId, WaitIdOptions, test_kill_process, waitid};
        use std::panic::{AssertUnwindSafe, catch_unwind};

        let roots = [TempDir::new(), TempDir::new()];
        let mut guard = sessions::tests::OrbitSessions::default();
        let mut pids = Vec::new();
        let timeout = Duration::from_secs(5);
        for (index, root) in roots.iter().enumerate() {
            guard.sessions.push(sessions::tests::leased_orbit(
                root,
                "echo $$ > child.pid; exec sleep 30",
            ));
            let child = wait_for("terminal child PID", timeout, || {
                let pid = std::fs::read_to_string(root.join("child.pid")).ok()?;
                Pid::from_raw(pid.trim().parse().ok()?)
            });
            test_kill_process(child).unwrap();
            let orbit = guard.stall(index);
            wait_until("Orbit stopped", timeout, || {
                let flags = WaitIdOptions::STOPPED | WaitIdOptions::NOHANG;
                waitid(WaitId::Pid(orbit), flags)
                    .unwrap()
                    .is_some_and(|status| status.stopped())
            });
            pids.extend([orbit, child]);
        }
        catch_unwind(AssertUnwindSafe(|| {
            let _guard = guard;
            panic!("poller failed");
        }))
        .unwrap_err();
        for pid in pids {
            let gone = test_kill_process(pid);
            assert_eq!(gone, Err(rustix::io::Errno::SRCH), "{pid:?}");
        }
    }

    #[test]
    fn the_poller_reads_real_orbit_terminals_without_waiting_on_a_silent_one() {
        let roots = [TempDir::new(), TempDir::new()];
        let mut guard = sessions::tests::OrbitSessions::default();
        for root in &roots {
            guard.sessions.push(sessions::tests::leased_orbit(
                root,
                "printf '\\033]7501;state=working:app=claude-code\\007'; sleep 4; \
                 printf '\\033]7501;state=done:app=claude-code\\007'; exec sleep 30",
            ));
        }
        guard.sessions[1].id = "terminal-2".into();
        let (targets, _) = targets(&[snapshot(
            "t",
            vec![tab("t", &["terminal-1", "terminal-2"], &[], None)],
        )]);
        let mut attention = Attention::new(true);
        let current =
            |attention: &Attention, session| state(attention, &targets, session, Instant::now());
        poll_until(&mut attention, &targets, &mut guard.sessions, |attention| {
            ["terminal-1", "terminal-2"].map(|session| current(attention, session))
                == [Some(State::Working); 2]
        });

        // A silent peer only goes stale, keeping its state, while the other
        // is still polled at no more than 2 Hz.
        guard.pause(1);
        let sessions = &mut guard.sessions;
        let start = Instant::now();
        let mut replies = Vec::new();
        poll_until(&mut attention, &targets, sessions, |attention| {
            let replied = attention
                .terminals
                .iter()
                .find(|terminal| terminal.session == "terminal-1")
                .unwrap()
                .replied;
            if replies.last() != Some(&replied) {
                replies.push(replied);
            }
            start.elapsed() > STALE_AFTER + Duration::from_millis(500)
        });
        let window = start.elapsed().as_millis() as usize;
        assert!(
            replies.len() <= window / 500 + 2,
            "{} replies in {window} ms",
            replies.len()
        );
        assert!(
            replies.len() >= 4,
            "only {} replies in {window} ms",
            replies.len()
        );
        let now = Instant::now();
        let silent_shown = attention.shown(&targets[1], now).unwrap();
        assert!(silent_shown.stale);
        assert_eq!(silent_shown.state, State::Working);
        assert!(!attention.shown(&targets[0], now).unwrap().stale);
        poll_until(&mut attention, &targets, sessions, |attention| {
            current(attention, "terminal-1") == Some(State::Finished)
        });
        let shown = attention.shown(&targets[0], Instant::now()).unwrap();
        assert_eq!(shown.record.unwrap().app, "claude-code");

        // A replaced run drops its attention until its own reply.
        attention.apply(
            &targets,
            "terminal-1",
            "other-run",
            status(u64::MAX, vec![record("a", Done, None, 1)]),
            Instant::now(),
        );
        assert_eq!(current(&attention, "terminal-1"), Some(State::Finished));
        attention.retain(&targets, sessions);
        assert_eq!(current(&attention, "terminal-1"), None);
        poll_until(&mut attention, &targets, sessions, |attention| {
            current(attention, "terminal-1") == Some(State::Finished)
        });

        // Ended runs and removed targets drop theirs.
        crate::sessions::tests::resume(&mut sessions[1]);
        crate::sessions::stop_managed_sessions(&mut sessions[..1], Duration::from_secs(5)).unwrap();
        attention.retain(&targets, sessions);
        assert_eq!(current(&attention, "terminal-1"), None);
        assert_eq!(current(&attention, "terminal-2"), Some(State::Working));
        attention.retain(&[], sessions);
        assert_eq!(current(&attention, "terminal-2"), None);
        crate::sessions::stop_managed_sessions(&mut sessions[1..], Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn agent_popup_busy_needs_a_fresh_complete_reply_for_the_exact_run() {
        use Foreground::{Child, Other};
        let root = TempDir::new();
        let (mut session, _, _) = crate::sessions::tests::tombstoned_session(
            &root,
            1,
            orbit_protocol::management::TerminationReason::ExplicitStop,
        );
        let start = Instant::now();
        assert!(Attention::new(true).is_busy(&session, Some("agent"), start));
        for (default_shell, foreground, reported, omitted, busy) in [
            (false, Child, None, false, true),
            (true, Child, None, false, false),
            (true, Other, None, false, true),
            (true, Child, Some(Working), false, true),
            (false, Other, Some(Idle), false, false),
            (true, Child, Some(Idle), true, true),
        ] {
            let mut attention = Attention::new(true);
            session.default_shell = default_shell;
            let mut report = status(
                1,
                reported
                    .into_iter()
                    .map(|state| record("", state, None, 1))
                    .collect(),
            );
            report.foreground = foreground;
            if omitted {
                report.count += 1;
                report.omitted.push(2);
            }
            attention.apply(&[], &session.id, session.run_id(), report, start);
            assert_eq!(
                attention.is_busy(&session, Some("agent"), start),
                busy,
                "{default_shell} {foreground:?} {reported:?} {omitted}"
            );
            if !busy {
                assert_eq!(attention.fresh_until(start), Some(start + STALE_AFTER));
                assert!(attention.is_busy(&session, Some("agent"), start + STALE_AFTER));
            }
        }
    }

    #[test]
    fn busy_needs_the_default_shell_a_child_foreground_and_a_fresh_reply() {
        use eon_workspace_protocol::v53::{PopupEntry, PopupKey, TargetId};
        let root = TempDir::new();
        let mut sessions: Vec<_> = (1..=12)
            .map(|number| {
                let (mut session, _, _) = crate::sessions::tests::tombstoned_session(
                    &root,
                    number,
                    orbit_protocol::management::TerminationReason::ExplicitStop,
                );
                // terminal-4 and the popups run an explicit command;
                // terminal-12 has not replied.
                session.default_shell = ![4, 6, 7, 8, 9].contains(&number);
                session
            })
            .collect();
        let mut shown = snapshot(
            "t1",
            vec![tab(
                "t1",
                &[
                    "terminal-1",
                    "terminal-2",
                    "terminal-3",
                    "terminal-4",
                    "terminal-5",
                ],
                &[
                    ("agent", "terminal-6"),
                    ("files", "terminal-7"),
                    ("git", "terminal-8"),
                    ("commands", "terminal-9"),
                ],
                None,
            )],
        );
        shown.entries = vec![PopupEntry {
            id: "agent".into(),
            label: "Agent".into(),
            shortcut: PopupKey::Unbound,
        }];
        let mut hidden = snapshot(
            "t2",
            vec![tab(
                "t2",
                &["terminal-10", "terminal-11", "terminal-12"],
                &[],
                None,
            )],
        );
        hidden.workspace = "s2".into();
        let workspaces = [shown, hidden];
        let (targets, _) = targets(&workspaces);
        let start = Instant::now();
        let mut attention = Attention::new(true);
        for (session, foreground, at) in [
            ("terminal-1", Foreground::Child, start),
            ("terminal-2", Foreground::Other, start),
            ("terminal-3", Foreground::Unknown, start),
            ("terminal-4", Foreground::Child, start),
            ("terminal-5", Foreground::Child, start - STALE_AFTER),
            ("terminal-6", Foreground::Child, start),
            ("terminal-9", Foreground::Child, start),
            ("terminal-10", Foreground::Child, start),
            // A reply of a replaced run says nothing about the current one.
            ("terminal-11", Foreground::Child, start),
        ] {
            let run = sessions
                .iter()
                .find(|candidate| candidate.id == session)
                .unwrap()
                .run_id()
                .to_owned();
            let run = if session == "terminal-11" {
                "old"
            } else {
                &run
            };
            attention.apply(
                &targets,
                session,
                run,
                ProgramStatus {
                    foreground,
                    ..status(1, Vec::new())
                },
                at,
            );
        }
        let names = |busy: &eonw::BusyTerminals| {
            busy.terminals
                .iter()
                .map(|busy| busy.name.clone())
                .collect::<Vec<_>>()
        };
        let busy = attention.busy(&workspaces, &sessions, None, start);
        // Only the replies that find a shell idle bound the start pump's
        // capture: terminal-5's stale one and terminal-2's busy one do not.
        assert_eq!(attention.fresh_until(start), Some(start + STALE_AFTER));
        assert_eq!(
            names(&busy),
            [
                "pane-terminal-2",
                "pane-terminal-3",
                "pane-terminal-4",
                "pane-terminal-5",
                "Agent",
                "commands",
                "pane-terminal-11",
                "pane-terminal-12",
            ]
        );
        assert_eq!(busy.omitted, 0);
        assert_eq!(
            busy.terminals[4].target,
            eonw::TerminalTarget {
                workspace: "s1".into(),
                tab: "t1".into(),
                id: TargetId::Popup("popup-terminal-6".into()),
                terminal: "terminal-6".into(),
            }
        );
        assert_eq!(
            busy.terminals[6].target,
            eonw::TerminalTarget {
                workspace: "s2".into(),
                tab: "t2".into(),
                id: TargetId::Pane("pane-terminal-11".into()),
                terminal: "terminal-11".into(),
            }
        );

        // The caller's own terminal is left out, and an idle shell goes stale.
        let later = start + STALE_AFTER;
        let busy = attention.busy(&workspaces, &sessions, Some("terminal-2"), later);
        assert_eq!(names(&busy)[..2], ["pane-terminal-1", "pane-terminal-3"]);

        // A terminal that ended, though not yet reaped, is not live, so it is
        // not busy.
        crate::sessions::tests::finish(
            sessions
                .iter_mut()
                .find(|session| session.id == "terminal-3")
                .unwrap(),
        );
        let busy = attention.busy(&workspaces, &sessions, None, start);
        assert_eq!(names(&busy)[..2], ["pane-terminal-2", "pane-terminal-4"]);

        // Past 32, busy terminals are counted, not named.
        let many: Vec<String> = (1..=34)
            .map(|number| format!("terminal-{number}"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let crowded = [snapshot("t1", vec![tab("t1", &many, &[], None)])];
        let sessions: Vec<_> = (13..=34)
            .map(|number| {
                let (mut session, _, _) = crate::sessions::tests::tombstoned_session(
                    &root,
                    number,
                    orbit_protocol::management::TerminationReason::ExplicitStop,
                );
                session.default_shell = true;
                session
            })
            .chain(sessions)
            .collect();
        let attention = Attention::new(true);
        let busy = attention.busy(&crowded, &sessions, None, start);
        assert_eq!(busy.terminals.len(), eonw::MAX_BUSY_TERMINALS);
        assert_eq!(busy.terminals[0].name, "pane-terminal-1");
        assert_eq!(busy.omitted, 1);
        // Events see every busy terminal (EON-C39).
        let every = attention.busy_terminals(&crowded, &sessions, start);
        assert_eq!(every.len(), eonw::MAX_BUSY_TERMINALS + 1);
        assert_eq!(every[..eonw::MAX_BUSY_TERMINALS], busy.terminals);
    }

    /// Each reply's foreground reaches the terminal: `other` while a
    /// job-control job leads the PTY, `child` once the shell has it back
    /// (ORB-C15, since management v5).
    #[test]
    fn helper_inspection_only_delays_done_or_idle_records() {
        use orbit_protocol::management::{ProcessIdentity, ProgramProcesses};
        for state in [Working, Blocked, Error, Done, Idle] {
            let mut reply = status(1, vec![record("", state, None, 1)]);
            reply.background = 1;
            reply.processes = ProgramProcesses {
                background: vec![ProcessIdentity { pid: 2, start: 1 }],
                complete: true,
                foreground: Some(ProcessIdentity { pid: 1, start: 1 }),
            };
            assert_eq!(
                helpers::needs_inspection(&reply),
                cfg!(target_os = "linux") && matches!(state, Done | Idle)
            );
        }
    }

    #[test]
    fn helper_verdicts_respect_the_deadline_run_and_removed_target() {
        let root = TempDir::new();
        let (session, _peer, _) = crate::sessions::tests::tombstoned_session(
            &root,
            1,
            orbit_protocol::management::TerminationReason::ExplicitStop,
        );
        let sessions = [session];
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let now = Instant::now();
        let pending = |run: &str, deadline| HelperPending {
            sample: 1,
            session: "terminal-1".into(),
            run: run.into(),
            status: ProgramStatus {
                background: 1,
                ..status(1, vec![record("", Done, Some(Working), 1)])
            },
            replied: now,
            deadline,
        };
        let mut attention = Attention::new(true);
        attention.apply_helper_result(
            &targets,
            &sessions,
            pending("old-run", now + POLL_DEADLINE),
            true,
        );
        attention.apply_helper_result(&[], &sessions, pending("run-1", now + POLL_DEADLINE), true);
        assert!(
            attention.terminals.is_empty(),
            "a late result revived a removed run/target"
        );
        attention.apply_helper_result(&targets, &sessions, pending("run-1", now), true);
        assert_eq!(
            state(&attention, &targets, "terminal-1", now),
            Some(State::Background)
        );
        attention.apply_helper_result(
            &targets,
            &sessions,
            pending("run-1", now + POLL_DEADLINE),
            true,
        );
        assert_eq!(
            state(&attention, &targets, "terminal-1", now),
            Some(State::Finished)
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn agent_background_monitor() {
        use std::{os::unix::process::CommandExt, process::Command};
        let Some(script) = std::env::var_os("EON_TEST_AGENT_MONITOR_SCRIPT") else {
            return;
        };
        rustix::process::setsid().unwrap();
        panic!(
            "monitor exec failed: {}",
            Command::new("bash").arg(script).exec()
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn agent_helpers_do_not_hide_background_jobs() {
        use std::{fs, io::Write, process::Command};
        // The second case keeps Codex in a launcher's foreground group and
        // starts a real job before the agent's first report.
        for preexisting in [false, true] {
            let root = TempDir::new();
            let bin = root.join("packages/standalone/releases/0.167.2-test/bin");
            let node = root.join("resources/cua_node/bin");
            fs::create_dir_all(&bin).unwrap();
            fs::create_dir_all(&node).unwrap();
            let output = Command::new("bash")
                .args(["-c", "printf %s \"$BASH\""])
                .output()
                .unwrap();
            let bash = std::path::PathBuf::from(String::from_utf8(output.stdout).unwrap());
            for path in [
                bin.join("codex"),
                bin.join("codex-code-mode-host"),
                node.join("node"),
                node.join("node_repl"),
                bin.join(".claude-wrapped"),
            ] {
                fs::copy(&bash, path).unwrap();
            }
            for name in ["control", "helper", "quiet", "job"] {
                assert!(
                    Command::new("mkfifo")
                        .arg(root.join(name))
                        .status()
                        .unwrap()
                        .success()
                );
            }
            let wrapper =
                root.join("resources/cua_node/lib/node_modules/@oai/cua-repl/bin/cua-repl.mjs");
            fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
            fs::write(
                &wrapper,
                format!("\"{}/node_repl\" <&5 &\nwait\n", node.display()),
            )
            .unwrap();
            let other = root.join("lookalike/codex-code-mode-host");
            fs::create_dir_all(other.parent().unwrap()).unwrap();
            fs::copy(&bash, &other).unwrap();
            let claude_script = root.join("claude-script");
            fs::write(
                &claude_script,
                format!(
                    r#"(exec -a ugrep "{}/.claude-wrapped" -c 'read -r _ <"{}/job"') &
child=$!
trap 'kill "$child"; wait "$child"' TERM
wait "$child"
"#,
                    bin.display(),
                    root.display()
                ),
            )
            .unwrap();
            let monitor_script = root.join("monitor-script");
            fs::write(
                &monitor_script,
                format!(
                    r#"timeout 60 tail -f /dev/null &
child=$!
printf '%s' "$$" >"{}/monitor-pid"
trap 'kill "$child"; wait "$child"' TERM
wait "$child"
"#,
                    root.display()
                ),
            )
            .unwrap();
            let helper_script = root.join("helper-script");
            fs::write(
                &helper_script,
                format!(
                    r#"while read -r command <&3; do
case "$command" in
job) "{}" -c 'read -r _ <"{}/job"' & job=$! ;;
stop) kill "$job"; wait "$job" ;;
esac
done
"#,
                    bash.display(),
                    root.display()
                ),
            )
            .unwrap();
            let agent = root.join("agent-script");
            let start_job = if preexisting {
                format!(
                    "\"{}\" -c 'read -r _ <\"{}/job\"' & job=$!\n",
                    bash.display(),
                    root.display()
                )
            } else {
                String::new()
            };
            fs::write(
                &agent,
                format!(
                    r#"set -m
exec 3<>"{root}/helper" 4<>"{root}/control" 5<>"{root}/quiet"
printf '%s' "$$" >"{root}/provider-pid"
"{bin}/codex-code-mode-host" <"{helper_script}" &
"{node}/node_repl" <&5 &
"{node}/node" "{wrapper}" &
{start_job}
printf '\033]7501;state=idle:app=codex\007'
while read -r command <&4; do
case "$command" in
working|done|idle) printf '\033]7501;state=%s:app=codex\007' "$command" ;;
lazy) "{bin}/codex-code-mode-host" <&5 & ;;
job) "{bash}" -c 'read -r _ <"{root}/job"' & job=$! ;;
stop) kill "$job"; wait "$job" ;;
helper-job) printf 'job\n' >&3 ;;
helper-stop) printf 'stop\n' >&3 ;;
lookalike) "{root}/lookalike/codex-code-mode-host" <&5 & job=$! ;;
arguments) "{bin}/codex-code-mode-host" -c 'read -r _ <"{root}/job"' & job=$! ;;
claude) "{bin}/.claude-wrapped" "{root}/claude-script" & job=$! ;;
monitor) set +m
EON_TEST_AGENT_MONITOR_SCRIPT="{root}/monitor-script" "{test_binary}" --exact attention::tests::agent_background_monitor --nocapture &
set -m
while [ ! -f "{root}/monitor-pid" ]; do read -r -t 0.01 _ <&5; done
read -r job <"{root}/monitor-pid" ;;
many) jobs=(); for n in {{1..12}}; do
"{bash}" -c 'read -r _ <"{root}/job"' & jobs+=("$!"); done ;;
stop-many) for pid in "${{jobs[@]}}"; do kill "$pid"; wait "$pid"; done ;;


esac
done
"#,
                    root = root.display(),
                    bin = bin.display(),
                    node = node.display(),
                    helper_script = helper_script.display(),
                    wrapper = wrapper.display(),
                    bash = bash.display(),
                    test_binary = std::env::current_exe().unwrap().display()
                ),
            )
            .unwrap();
            let script = if preexisting {
                format!(
                    "'{}' '{}' '{}' & wait",
                    bin.join("codex").display(),
                    agent.display(),
                    "a".repeat(5000)
                )
            } else {
                format!(
                    "exec '{}' '{}'",
                    bin.join("codex").display(),
                    agent.display()
                )
            };
            let mut sessions = vec![crate::sessions::tests::leased_orbit(&root, &script)];
            let (targets, _) =
                targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
            let mut attention = Attention::new(true);
            // Wait beyond grace using the authoritative raw count. A fixed
            // delay can accept a false idle before the agent has started.
            let raw_count = |sessions: &mut [RunningSession], minimum| {
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    let now = Instant::now();
                    sessions::send_program_status(&mut sessions[0], now + POLL_DEADLINE).unwrap();
                    if let ProgramStatusRead::Reply(reply, _) =
                        sessions::read_program_status(&mut sessions[0]).unwrap()
                        && reply.background >= minimum
                    {
                        return reply;
                    }
                    assert!(now < deadline, "fake processes never settled");
                    thread::sleep(Duration::from_millis(25));
                }
            };
            let raw = raw_count(&mut sessions, if preexisting { 5 } else { 4 });
            if preexisting {
                let provider: u32 = fs::read_to_string(root.join("provider-pid"))
                    .unwrap()
                    .parse()
                    .unwrap();
                assert_ne!(raw.processes.foreground.unwrap().pid, provider);
            }
            if !preexisting {
                let inspect = |reply: &ProgramStatus| {
                    helpers::only_helpers(reply, Instant::now() + Duration::from_secs(2))
                };
                assert!(
                    inspect(&raw),
                    "the measured helper roles were not recognized"
                );
                let mut stale = raw.clone();
                stale.processes.background[0].start += 1;
                assert!(!inspect(&stale));
                stale = raw.clone();
                stale.processes.foreground.as_mut().unwrap().start += 1;
                assert!(!inspect(&stale));
                stale = raw.clone();
                stale.processes.complete = false;
                assert!(!inspect(&stale));
                stale = raw.clone();
                stale.processes.background.pop();
                assert!(!inspect(&stale));
                stale = raw.clone();
                stale.background = 255;
                assert!(!inspect(&stale));
                assert!(!helpers::only_helpers(&raw, Instant::now()));
            }
            let mut control = fs::OpenOptions::new()
                .write(true)
                .open(root.join("control"))
                .unwrap();
            let expect = |attention: &mut Attention, sessions: &mut [RunningSession], expected| {
                eprintln!("preexisting={preexisting}, expected={expected:?}");
                attention.defer_poll_until(Instant::now());
                poll_until(attention, &targets, sessions, |attention| {
                    state(attention, &targets, "terminal-1", Instant::now()) == Some(expected)
                });
            };
            expect(
                &mut attention,
                &mut sessions,
                if preexisting {
                    State::Background
                } else {
                    State::Idle
                },
            );
            writeln!(control, "working").unwrap();
            expect(&mut attention, &mut sessions, State::Working);
            writeln!(control, "done").unwrap();
            expect(
                &mut attention,
                &mut sessions,
                if preexisting {
                    State::Background
                } else {
                    State::Finished
                },
            );
            attention.observe(Some("terminal-1".into()), true);
            if preexisting {
                writeln!(control, "stop").unwrap();
            }
            expect(&mut attention, &mut sessions, State::Idle);
            attention.observe(None, false);
            writeln!(control, "lazy").unwrap();
            raw_count(&mut sessions, 5);
            let previous = attention.helper_sample;
            attention.next_poll = Instant::now();
            poll_until(&mut attention, &targets, &mut sessions, |attention| {
                attention.helper_sample > previous
                    && attention.helper_pending.is_empty()
                    && state(attention, &targets, "terminal-1", Instant::now()) == Some(State::Idle)
            });
            // A later real job remains background across another working turn.
            writeln!(control, "job").unwrap();
            expect(&mut attention, &mut sessions, State::Background);
            writeln!(control, "working").unwrap();
            expect(&mut attention, &mut sessions, State::Working);
            writeln!(control, "done").unwrap();
            expect(&mut attention, &mut sessions, State::Background);
            writeln!(control, "stop").unwrap();
            expect(&mut attention, &mut sessions, State::Finished);
            attention.observe(Some("terminal-1".into()), true);
            expect(&mut attention, &mut sessions, State::Idle);
            // A child in the helper's own group is work, not infrastructure.
            writeln!(control, "helper-job").unwrap();
            expect(&mut attention, &mut sessions, State::Background);
            writeln!(control, "helper-stop").unwrap();
            expect(&mut attention, &mut sessions, State::Idle);
            // Names/extra arguments do not exempt real work; Claude's own
            // utility binary and a detached Monitor-shaped chain count too.
            for command in ["lookalike", "arguments", "claude", "monitor"] {
                eprintln!("preexisting={preexisting}, job={command}");
                writeln!(control, "{command}").unwrap();
                expect(&mut attention, &mut sessions, State::Background);
                writeln!(control, "stop").unwrap();
                expect(&mut attention, &mut sessions, State::Idle);
            }
            writeln!(control, "many").unwrap();
            let incomplete = raw_count(&mut sessions, 17);
            assert_eq!(incomplete.processes.background.len(), 16);
            assert!(!incomplete.processes.complete);
            expect(&mut attention, &mut sessions, State::Background);
            writeln!(control, "stop-many").unwrap();
            expect(&mut attention, &mut sessions, State::Idle);
            // Replacement invalidates the positive installation identity.
            let host = bin.join("codex-code-mode-host");
            fs::rename(&host, bin.join("retired-host")).unwrap();
            fs::copy(&bash, &host).unwrap();
            expect(&mut attention, &mut sessions, State::Background);
            crate::sessions::stop_managed_sessions(&mut sessions, Duration::from_secs(5)).unwrap();
        }
    }

    #[test]
    fn the_poller_reads_a_real_foreground() {
        let root = TempDir::new();
        let mut sessions = vec![crate::sessions::tests::leased_orbit(
            &root,
            "set -m; sleep 4; exec sleep 30",
        )];
        // An explicit command is never the default shell.
        assert!(!sessions[0].default_shell);
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let mut attention = Attention::new(true);
        let foreground = |attention: &Attention| {
            attention
                .terminals
                .iter()
                .find(|terminal| terminal.session == "terminal-1")
                .map(|terminal| terminal.foreground)
        };
        poll_until(&mut attention, &targets, &mut sessions, |attention| {
            foreground(attention) == Some(Foreground::Other)
        });
        poll_until(&mut attention, &targets, &mut sessions, |attention| {
            foreground(attention) == Some(Foreground::Child)
        });
        crate::sessions::stop_managed_sessions(&mut sessions, Duration::from_secs(5)).unwrap();
    }

    /// What `pane send --if-agent` relies on (EON-C36): a killed agent's shell is not busy.
    #[test]
    fn a_killed_agent_leaves_its_state_in_a_shell_that_is_not_busy() {
        let root = TempDir::new();
        let mut guard = sessions::tests::OrbitSessions::default();
        guard.sessions.push(sessions::tests::leased_orbit(
            &root,
            "set -m; sh -c 'echo $$ > agent.pid; printf \"\\033]7501;state=done:app=a\\007\"; \
             exec sleep 30'; exec sleep 30",
        ));
        let sessions = &mut guard.sessions;
        sessions[0].default_shell = true;
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let mut attention = Attention::new(true);
        for foreground in [Foreground::Other, Foreground::Child] {
            poll_until(&mut attention, &targets, sessions, |attention| {
                let shown = attention.terminals.first();
                shown.is_some_and(|shown| {
                    shown.foreground == foreground && !shown.records.is_empty()
                })
            });
            let now = Instant::now();
            let current = state(&attention, &targets, "terminal-1", now);
            assert_eq!(current, Some(State::Finished));
            let busy = attention.is_busy(&sessions[0], None, now);
            assert_eq!(busy, foreground == Foreground::Other);
            if busy {
                let agent = std::fs::read_to_string(root.join("agent.pid")).unwrap();
                let agent = Pid::from_raw(agent.trim().parse().unwrap()).unwrap();
                rustix::process::kill_process(agent, rustix::process::Signal::KILL).unwrap();
            }
        }
    }

    struct Probe<'a> {
        att: &'a mut Attention,
        targets: &'a [Target],
        session: RunningSession,
        peer: std::os::unix::net::UnixStream,
    }

    impl<'a> Probe<'a> {
        fn new(root: &TempDir, n: usize, att: &'a mut Attention, targets: &'a [Target]) -> Self {
            let r = orbit_protocol::management::TerminationReason::NaturalExit;
            let (session, peer, _) = sessions::tests::tombstoned_session(root, n, r);
            Self {
                att,
                targets,
                session,
                peer,
            }
        }

        fn step(&mut self, reply: &ProgramStatus, vis: Option<&str>, now: Instant) -> bool {
            let deadline = now.max(Instant::now()) + Duration::from_secs(5);
            sessions::tests::set_clock(&mut self.session, now);
            sessions::tests::keep_status(&mut self.session, reply, deadline);
            self.att.next_poll = now + POLL_INTERVAL;
            self.att
                .poll(self.targets, slice::from_mut(&mut self.session), now);
            let probed = sessions::tests::drain_visible_probe(&mut self.session, &mut self.peer);
            if let Some(text) = vis {
                assert!(probed, "expected ReadVisible probe");
                let ds = self.session.default_shell;
                self.att.apply_visible(
                    self.targets,
                    &self.session.id,
                    self.session.run_id(),
                    ds,
                    text,
                    now,
                );
            }
            probed
        }
    }

    pub(super) fn other_status(update: u64, records: Vec<ProgramRecord>) -> ProgramStatus {
        ProgramStatus {
            foreground: Foreground::Other,
            ..status(update, records)
        }
    }

    #[test]
    fn trust_dialogs_surface_as_needs_input_and_clear_cleanly() {
        use trust::tests::*;
        const MS: Duration = Duration::from_millis(1);
        let ws = [snapshot("t", vec![tab("t", &["s", "done"], &[], None)])];
        let (targets, focus) = targets(&ws);
        let base = Instant::now();
        let vis =
            |a: &mut Attention, r, t: &str, at| a.apply_visible(&targets, "s", r, true, t, at);
        let present = |a: &mut Attention, at| {
            let mut s = ws[0].clone();
            a.present(&mut s, &ws, false, at);
            s
        };
        for (text, app, title) in [
            (CLAUDE_ADD_DIR, "claude-code", "Adding a new directory"),
            (CODEX_FOLDER_TRUST, "codex", "Trust this folder?"),
            (AGY_FOLDER_TRUST, "antigravity", "Trust this folder?"),
        ] {
            let mut att = Attention::new(true);
            let done = status(1, vec![record("d", Done, Some(Working), 1)]);
            att.apply(&targets, "done", "run-d", done, base);
            assert_eq!(step(&mut att, &targets, true).unwrap().session, "done");
            att.apply(&targets, "s", "run", other_status(1, Vec::new()), base);
            vis(&mut att, "run", text, base + 10 * MS);
            assert!(att.cursor.is_none());
            let shown = present(&mut att, base + 20 * MS);
            let pa = shown.tabs[0].columns[0].panes[0]
                .attention
                .as_ref()
                .unwrap();
            let rec = pa.record.as_ref().unwrap();
            assert_eq!(
                (pa.state, rec.kind),
                (State::NeedsInput, Some(AttentionKind::Permission))
            );
            assert_eq!((rec.app.as_str(), rec.title.as_str()), (app, title));
            assert_eq!(shown.tabs[0].attention_rollup, Some(State::NeedsInput));
            assert_eq!(shown.workspaces[0].attention, Some(State::NeedsInput));
            assert_eq!(shown.attention_queue[0].target, "pane-s");
            assert_eq!(step(&mut att, &targets, true).unwrap().session, "s");
            let notices = notifications(&mut att, &targets);
            assert_eq!(notices[0], ("pane-s".into(), State::NeedsInput));
            assert_eq!(notices.len(), 2);
            let first_at = rec.changed_at;
            vis(&mut att, "run", text, base + 50 * MS);
            assert!(notifications(&mut att, &targets).is_empty());
            let again = present(&mut att, base + 60 * MS);
            let a_rec = again.tabs[0].columns[0].panes[0]
                .attention
                .as_ref()
                .unwrap()
                .record
                .as_ref()
                .unwrap();
            assert_eq!(a_rec.changed_at, first_at);
            vis(&mut att, "run", "prompt\n", base + 100 * MS);
            assert_eq!(state(&att, &targets, "s", base + 100 * MS), None);
            assert!(notifications(&mut att, &targets).is_empty());
            vis(&mut att, "run", text, base + 150 * MS);
            assert_eq!(notifications(&mut att, &targets).len(), 1);
        }
        let (mut viewed, later) = (Attention::new(true), base + Duration::from_secs(1));
        viewed.observe(focus, true);
        viewed.apply(&targets, "s", "run", other_status(1, Vec::new()), base);
        vis(&mut viewed, "run", CLAUDE_FOLDER_TRUST, base);
        assert_eq!(state(&viewed, &targets, "s", base), Some(State::NeedsInput));
        assert!(notifications(&mut viewed, &targets).is_empty());
        for neg in [HX_NEGATIVE, LESS_NEGATIVE] {
            vis(&mut viewed, "run", neg, later);
            assert_eq!(state(&viewed, &targets, "s", later), None);
        }
        // Recovery quiet baseline (trust_quiet): 0 notice on recovery, 1 after clear+re-entry.
        let mut rec = Attention::new(true);
        rec.recover("run-rec");
        rec.apply(&targets, "s", "run-rec", other_status(1, Vec::new()), base);
        vis(&mut rec, "run-rec", CLAUDE_FOLDER_TRUST, base);
        assert_eq!(state(&rec, &targets, "s", base), Some(State::NeedsInput));
        assert!(notifications(&mut rec, &targets).is_empty());
        vis(&mut rec, "run-rec", "prompt\n", later);
        vis(
            &mut rec,
            "run-rec",
            CLAUDE_FOLDER_TRUST,
            later + POLL_INTERVAL,
        );
        assert_eq!(notifications(&mut rec, &targets).len(), 1);
    }

    #[test]
    fn any_osc_7501_record_including_idle_skips_probing_and_clears_trust() {
        use orbit_protocol::management::{ProcessIdentity, ProgramProcesses};
        let root = TempDir::new();
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let (mut now, mut att) = (Instant::now(), Attention::new(true));
        let (worker, _results, _jobs) = helpers::Worker::manual();
        att.helper_worker = Some(worker);
        let mut p = Probe::new(&root, 1, &mut att, &targets);
        let st = |a: &Attention, t| state(a, &targets, "terminal-1", t);
        let kinds = [Idle, Done, Working, Blocked, Error];
        for (i, kind) in kinds.into_iter().enumerate() {
            let reply = other_status(i as u64 + 1, vec![record("a", kind, None, i as u64 + 1)]);
            assert!(!p.step(&reply, None, now));
            now += TRUST_REPROBE_INTERVAL;
        }
        let d = Some(trust::tests::CLAUDE_ADD_DIR);
        for (upd, next, expected) in [(10, Idle, State::Idle), (12, Working, State::Working)] {
            assert!(p.step(&other_status(upd, Vec::new()), d, now));
            assert_eq!(st(p.att, now), Some(State::NeedsInput));
            assert_eq!(notifications(p.att, &targets).len(), 1);
            now += POLL_INTERVAL;
            let osc = other_status(upd + 1, vec![record("a", next, None, upd + 1)]);
            assert!(!p.step(&osc, None, now));
            assert_eq!(st(p.att, now), Some(expected));
            assert!(notifications(p.att, &targets).is_empty());
            now += TRUST_REPROBE_INTERVAL;
        }
        // Helper-inspection path also yields trust and cancels its queued notice immediately.
        for (upd, kind) in [(20, Idle), (22, Done)] {
            assert!(p.step(&other_status(upd, Vec::new()), d, now));
            let mut queued = None;
            p.att
                .take_notifications(&targets, |_, _, dp| queued = Some(dp));
            let dispatch = queued.expect("queued trust notice");
            let mut reply = other_status(upd + 1, vec![record("a", kind, None, upd + 1)]);
            reply.background = 1;
            reply.processes = ProgramProcesses {
                background: vec![ProcessIdentity { pid: 2, start: 1 }],
                complete: true,
                foreground: Some(ProcessIdentity { pid: 1, start: 1 }),
            };
            assert!(!p.step(&reply, None, now));
            assert!(p.att.terminals[0].trust.is_none() && !p.att.terminals[0].trust_quiet);
            assert!(!dispatch.begin(), "queued trust notice must cancel at once");
            if cfg!(target_os = "linux") {
                assert_eq!((p.att.helper_pending.len(), st(p.att, now)), (1, None));
                p.att.helper_pending.clear();
            }
            now += TRUST_REPROBE_INTERVAL;
        }
    }

    #[test]
    fn successful_status_polls_with_failed_visible_reads_mark_trust_stale() {
        let root = TempDir::new();
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let (base, mut att) = (Instant::now(), Attention::new(true));
        let mut p = Probe::new(&root, 1, &mut att, &targets);
        let d = Some(trust::tests::CLAUDE_FOLDER_TRUST);
        assert!(p.step(&other_status(1, Vec::new()), d, base));
        let first = p.att.shown(&targets[0], base).unwrap();
        assert!(!first.stale);
        let (first_at, late) = (first.changed_at, base + STALE_AFTER + POLL_INTERVAL);
        for (u, at) in [(2, base + Duration::from_secs(2)), (3, late)] {
            assert!(p.step(&other_status(u, Vec::new()), None, at));
        }
        assert!(p.att.shown(&targets[0], late).unwrap().stale);
        let recovered = late + POLL_INTERVAL;
        assert!(p.step(&other_status(4, Vec::new()), d, recovered));
        let fresh = p.att.shown(&targets[0], recovered).unwrap();
        assert!(!fresh.stale && fresh.changed_at == first_at);
    }

    /// EON-C31's poll deadline: a complete but overdue reply is drained
    /// without refreshing the cache, while an on-time receipt still counts
    /// when consumed late and lease ordering survives the next exchange.
    #[test]
    fn overdue_status_replies_are_drained_without_refreshing_attention() {
        let root = TempDir::new();
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let mut att = Attention::new(true);
        let (mut session, mut peer, _) =
            sessions::tests::tombstoned_session(&root, 1, TerminationReason::NaturalExit);
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let base = Instant::now();
        let st = |att: &Attention, at| state(att, &targets, "terminal-1", at);
        let working = |update, changed| status(update, vec![record("a", Working, None, changed)]);

        // (a) A kept answer observed on time still refreshes attention with
        // its receipt time when consumed after its deadline.
        let late = base + STALE_AFTER + POLL_INTERVAL;
        sessions::tests::set_clock(&mut session, base);
        sessions::tests::keep_status(&mut session, &working(1, 1), base + POLL_DEADLINE);
        sessions::tests::set_clock(&mut session, late);
        att.poll(&targets, slice::from_mut(&mut session), late);
        assert!(!sessions::status_answered(&session));
        assert_eq!(att.terminals[0].replied, base);
        assert_eq!(st(&att, late), Some(State::Working));
        assert!(att.shown(&targets[0], late).unwrap().stale);

        // (b) A kept answer observed at its deadline is drained without
        // refreshing, even when consumed before that deadline.
        let expired = late + POLL_DEADLINE;
        let overdue = status(2, vec![record("a", Done, Some(Working), 2)]);
        sessions::tests::set_clock(&mut session, expired);
        sessions::tests::keep_status(&mut session, &overdue, expired);
        sessions::tests::set_clock(&mut session, late);
        att.poll(&targets, slice::from_mut(&mut session), late);
        assert!(!sessions::status_answered(&session));
        assert_eq!(att.terminals[0].replied, base);
        assert_eq!(att.terminals[0].update, 1);
        assert_eq!(st(&att, late), Some(State::Working));

        // An on-time kept reply refreshes from the same instant.
        sessions::tests::keep_status(&mut session, &working(3, 3), late + POLL_DEADLINE);
        att.poll(&targets, slice::from_mut(&mut session), late);
        assert_eq!(att.terminals[0].replied, late);
        let shown = att.shown(&targets[0], late).unwrap();
        assert!(!shown.stale);
        assert_eq!(shown.changed_at, Some(late));

        // A complete in-flight reply observed at its deadline, with the poll
        // clock still before it, is drained and leaves the lease in order.
        let later = late + POLL_INTERVAL;
        sessions::tests::set_clock(&mut session, later);
        att.poll(&targets, slice::from_mut(&mut session), later);
        assert_eq!(
            sessions::tests::read_request(&mut peer),
            ClientMessage::ProgramStatus
        );
        let done = status(4, vec![record("a", Done, Some(Working), 4)]);
        peer.write_all(&encode_server_message(&ServerMessage::ProgramStatus(done)).unwrap())
            .unwrap();
        sessions::tests::set_clock(&mut session, later + POLL_DEADLINE);
        att.poll(&targets, slice::from_mut(&mut session), later);
        assert_eq!(att.terminals[0].replied, late);
        assert_eq!(att.terminals[0].update, 3);
        assert_eq!(st(&att, later), Some(State::Working));

        let next = later + POLL_INTERVAL;
        sessions::tests::set_clock(&mut session, next);
        att.poll(&targets, slice::from_mut(&mut session), next);
        assert_eq!(
            sessions::tests::read_request(&mut peer),
            ClientMessage::ProgramStatus
        );
        let fresh = working(5, 5);
        peer.write_all(&encode_server_message(&ServerMessage::ProgramStatus(fresh)).unwrap())
            .unwrap();
        att.poll(&targets, slice::from_mut(&mut session), next);
        assert_eq!(att.terminals[0].replied, next);
        assert_eq!(att.terminals[0].update, 5);
        assert_eq!(st(&att, next), Some(State::Working));
        assert!(!att.shown(&targets[0], next).unwrap().stale);
        assert!(!sessions::status_answered(&session));

        // A frame `send_request` read complete before its deadline keeps its
        // receipt time when polled after that deadline.
        let (sent, polled) = (base + 9 * POLL_INTERVAL, base + 10 * POLL_INTERVAL);
        sessions::tests::set_clock(&mut session, sent);
        peer.write_all(
            &encode_server_message(&ServerMessage::ProgramStatus(working(6, 6))).unwrap(),
        )
        .unwrap();
        assert!(sessions::send_program_status(&mut session, sent + POLL_DEADLINE).unwrap());
        sessions::tests::set_clock(&mut session, polled);
        att.poll(&targets, slice::from_mut(&mut session), polled);
        assert_eq!(att.terminals[0].replied, sent);
        assert_eq!(att.terminals[0].update, 6);
    }

    /// EON-C31: the real `ReadVisible` drainer keeps its completion time across
    /// a late join and drains a probe completed at its deadline.
    #[test]
    fn attention_visible_drainer_keeps_receipt_time() {
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let base = Instant::now();
        let deadline = base + POLL_DEADLINE;
        let prompt = trust::tests::CLAUDE_FOLDER_TRUST;
        for (observed, accepted) in [(base, true), (deadline, false)] {
            let root = TempDir::new();
            let mut att = Attention::new(true);
            att.next_poll = deadline;
            let (mut session, mut peer, _) =
                sessions::tests::tombstoned_session(&root, 1, TerminationReason::NaturalExit);
            att.apply(&targets, "terminal-1", "run-1", status(1, Vec::new()), base);
            let reply = ServerMessage::Visible(sessions::tests::visible(prompt));
            peer.write_all(&encode_server_message(&reply).unwrap())
                .unwrap();
            sessions::tests::set_clock(&mut session, observed);
            assert!(sessions::send_attention_visible(&mut session, deadline).unwrap());
            sessions::tests::await_drainer(&session);
            sessions::tests::set_clock(&mut session, deadline + POLL_INTERVAL);
            att.poll(&targets, slice::from_mut(&mut session), base);
            assert!(!sessions::tests::request_pending(&session));
            let trust = att.terminals[0].trust.as_ref();
            assert_eq!(trust.map(|t| t.replied), accepted.then_some(observed));
        }
    }

    #[test]
    fn trust_probe_cadence_and_throttling_match_limits() {
        const MS: Duration = Duration::from_millis(1);
        let root = TempDir::new();
        let tabs = vec![tab("t", &["terminal-1"], &[("files", "terminal-2")], None)];
        let (targets, _) = targets(&[snapshot("t", tabs)]);
        let (base, mut att) = (Instant::now(), Attention::new(true));
        let st = |a: &Attention, t| state(a, &targets, "terminal-1", t);
        let mut files = Probe::new(&root, 2, &mut att, &targets);
        assert!(!files.step(&other_status(1, Vec::new()), None, base));
        let mut sh = Probe::new(&root, 1, &mut att, &targets);
        sh.session.default_shell = true;
        assert!(!sh.step(&status(1, Vec::new()), None, base));
        sessions::tests::keep_status(
            &mut sh.session,
            &other_status(1, Vec::new()),
            Instant::now() + Duration::from_secs(2),
        );
        sh.att.drain(&targets, slice::from_mut(&mut sh.session));
        assert!(!sessions::tests::drain_visible_probe(
            &mut sh.session,
            &mut sh.peer
        ));
        assert!(
            sh.att
                .terminals
                .iter()
                .any(|t| { t.session == "terminal-1" && t.foreground == Foreground::Other })
        );
        let t1 = base + POLL_INTERVAL;
        assert!(sh.step(&other_status(2, Vec::new()), Some("$ "), t1));
        for (u, ms) in [(3, 500), (4, 999)] {
            assert!(!sh.step(&other_status(u, Vec::new()), None, t1 + ms * MS));
        }
        let codex = Some(trust::tests::CODEX_FOLDER_TRUST);
        let t2 = t1 + TRUST_REPROBE_INTERVAL;
        assert!(sh.step(&other_status(5, Vec::new()), codex, t2));
        assert_eq!(st(sh.att, t2), Some(State::NeedsInput));
        // Staggered replies while active (+180 ms, +510 ms) never probe < 500 ms apart.
        let t3 = t2 + TRUST_REPROBE_INTERVAL;
        assert!(sh.step(&other_status(6, Vec::new()), codex, t3 + 180 * MS));
        assert!(!sh.step(&other_status(7, Vec::new()), None, t3 + 510 * MS));
        assert!(!sh.step(&other_status(8, Vec::new()), None, t3 + 679 * MS));
        assert!(sh.step(&other_status(9, Vec::new()), codex, t3 + 680 * MS));
        let t4 = t3 + 2 * TRUST_REPROBE_INTERVAL;
        assert!(!sh.step(&status(10, Vec::new()), None, t4));
        assert_eq!(st(sh.att, t4), None);
    }

    #[test]
    fn the_poller_classifies_real_orbit_trust_dialog_as_needs_input() {
        let root = TempDir::new();
        let (dialog, gate) = (root.join("dialog.txt"), root.join("go"));
        std::fs::write(&dialog, trust::tests::CLAUDE_ADD_DIR).unwrap();
        let script = format!(
            "cat '{}'; while [ ! -f '{}' ]; do sleep 0.05; done; \
             printf '\\033[2J\\033[H\\033]7501;state=working:app=claude-code\\007'; exec sleep 30",
            dialog.display(),
            gate.display()
        );
        let mut sessions = vec![crate::sessions::tests::leased_orbit(&root, &script)];
        let (targets, _) = targets(&[snapshot("t", vec![tab("t", &["terminal-1"], &[], None)])]);
        let mut att = Attention::new(true);
        poll_until(&mut att, &targets, &mut sessions, |a| {
            a.shown(&targets[0], Instant::now()).is_some_and(|s| {
                s.state == State::NeedsInput
                    && s.record.is_some_and(|r| {
                        r.app == "claude-code" && r.kind == Some(ProgramKind::Permission)
                    })
            })
        });
        std::fs::write(&gate, "go").unwrap();
        poll_until(&mut att, &targets, &mut sessions, |a| {
            state(a, &targets, "terminal-1", Instant::now()) == Some(State::Working)
        });
        crate::sessions::stop_managed_sessions(&mut sessions, Duration::from_secs(5)).unwrap();
    }
}
