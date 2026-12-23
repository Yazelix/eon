//! The program status records of ORB-C15 (docs/CONTRACTS.md): what each
//! program in the terminal last reported with OSC 7501. libghostty parses
//! the reports and enforces the skip and discard rules of ORB-C15,
//! and answers the support probe. The host keeps one record per id, and
//! Bend's `StatusLifetime` decides when a PTY turn drops the working and
//! blocked ones (src/status.bend). Management's `ProgramStatus` reply reads
//! them.

use libghostty_vt::effect::{
    ProgramStatus, ProgramStatusKind, ProgramStatusState, PromptKind, SemanticPrompt,
    SemanticPromptKind,
};
use orbit_protocol::management::{self as protocol, ProgramKind, ProgramRecord, ProgramState};
use std::{collections::HashMap, time::Instant};

/// The most records a terminal keeps; a new record past it evicts the one
/// updated longest ago.
const MAX_RECORDS: usize = protocol::MAX_PROGRAM_RECORDS as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

/// One accepted report, its text disarmed.
struct Report {
    id: Vec<u8>,
    state: State,
    kind: ProgramStatusKind,
    progress: Option<u8>,
    app: Vec<u8>,
    title: String,
    message: String,
}

/// What a PTY turn's output says about program status, in stream order.
enum Event {
    Report(Report),
    /// Clears the record with this id and every record beneath it; an empty
    /// id clears every record.
    Clear(Vec<u8>),
    /// A primary prompt start: OSC 133 A, or N or P without another prompt
    /// kind.
    Mark,
}

/// The events of the current PTY turn, which libghostty's callbacks collect
/// while the host feeds the turn's output. Their memory grows with the turn's
/// output, which is at most 512 KiB, and is freed when the turn is applied or
/// the next one starts.
#[derive(Default)]
pub(crate) struct Turn {
    events: Vec<Event>,
}

impl Turn {
    /// Collects a report that libghostty accepted.
    pub(crate) fn report(&mut self, report: ProgramStatus<'_>) {
        let state = match report.state() {
            Ok(ProgramStatusState::Clear) => {
                self.events.push(Event::Clear(report.id().to_vec()));
                return;
            }
            Ok(ProgramStatusState::Idle) => State::Idle,
            Ok(ProgramStatusState::Working) => State::Working,
            Ok(ProgramStatusState::Done) => State::Done,
            Ok(ProgramStatusState::Blocked) => State::Blocked,
            Ok(ProgramStatusState::Error) => State::Error,
            // A state added after this version of libghostty.
            Ok(_) | Err(_) => return,
        };
        self.events.push(Event::Report(Report {
            id: report.id().to_vec(),
            state,
            // A kind these bindings do not know yet.
            kind: report.kind().unwrap_or(ProgramStatusKind::None),
            progress: report.progress(),
            app: report.app().to_vec(),
            title: disarmed(report.title()),
            message: disarmed(report.message()),
        }));
    }

    /// Collects a primary prompt start; adjacent ones count once.
    pub(crate) fn prompt(&mut self, event: SemanticPrompt<'_>) {
        if matches!(event.kind(), Ok(SemanticPromptKind::PromptStart))
            && matches!(event.prompt_kind(), Ok(PromptKind::Primary))
            && !matches!(self.events.last(), Some(Event::Mark))
        {
            self.events.push(Event::Mark);
        }
    }

    /// Whether the turn carried a prompt mark.
    pub(crate) fn marks(&self) -> bool {
        self.events.iter().any(|event| matches!(event, Event::Mark))
    }
}

/// One record and its neutral facts. Orbit derives no attention meaning.
struct Record {
    report: Report,
    /// The update sequence of its last report.
    updated: u64,
    /// The update sequence of the report that created it.
    created: u64,
    /// The update sequence at which its state last changed; creating the
    /// record counts as a change.
    changed: u64,
    /// The state before that change, or None for a new record.
    previous: Option<State>,
    updated_at: Instant,
    changed_at: Instant,
}

/// A terminal's program status records.
#[derive(Default)]
pub(crate) struct Records {
    records: HashMap<Vec<u8>, Record>,
    /// Increases by one on each accepted report and clear, and on each
    /// lifetime drop that removes a record, so a reader sees removals.
    update: u64,
}

impl Records {
    pub(crate) fn has_records(&self) -> bool {
        !self.records.is_empty()
    }
    /// Carries out Bend's `StatusLifetime` for a turn: with `edge`, the
    /// foreground return drops the working and blocked records before any of
    /// the turn's output; then the turn's reports and clears apply in stream
    /// order, and with `marks` each prompt mark drops the working and blocked
    /// records that exist at that point.
    pub(crate) fn apply(&mut self, turn: Turn, edge: bool, marks: bool) {
        let now = Instant::now();
        if edge {
            self.drop_active();
        }
        for event in turn.events {
            match event {
                Event::Report(report) => self.put(report, now),
                Event::Clear(id) => self.clear(&id),
                Event::Mark if marks => self.drop_active(),
                Event::Mark => {}
            }
        }
    }

    /// A report replaces its record and keeps its creation sequence. A
    /// same-state report also keeps its change sequence and previous state.
    fn put(&mut self, report: Report, now: Instant) {
        self.update += 1;
        let update = self.update;
        let (created, changed, previous, changed_at) = match self.records.remove(&report.id) {
            Some(old) if old.report.state == report.state => {
                (old.created, old.changed, old.previous, old.changed_at)
            }
            Some(old) => (old.created, update, Some(old.report.state), now),
            None => (update, update, None, now),
        };
        if self.records.len() == MAX_RECORDS
            && let Some(oldest) = self
                .records
                .iter()
                .min_by_key(|(_, record)| record.updated)
                .map(|(id, _)| id.clone())
        {
            self.records.remove(&oldest);
        }
        self.records.insert(
            report.id.clone(),
            Record {
                report,
                updated: update,
                created,
                changed,
                previous,
                updated_at: now,
                changed_at,
            },
        );
    }

    fn clear(&mut self, id: &[u8]) {
        self.update += 1;
        self.records.retain(|key, _| !beneath(key, id));
    }

    /// Drops the working and blocked records, at a prompt mark or a
    /// foreground return.
    fn drop_active(&mut self) {
        let before = self.records.len();
        self.records
            .retain(|_, record| !matches!(record.report.state, State::Working | State::Blocked));
        if self.records.len() < before {
            self.update += 1;
        }
    }

    /// The `ProgramStatus` reply using the host's neutral process census:
    /// the terminal title, sanitized and cut to its
    /// bound, and as many records as fit in one 4 KiB message beside the
    /// creation sequences of the rest, first blocked, error and done, then the
    /// rest, each group most recent change first, with each record's `title`
    /// and `msg` cut to their reply bounds.
    pub(crate) fn reply(
        &self,
        title: &str,
        now: Instant,
        census: (u8, protocol::ProgramProcesses),
    ) -> protocol::ProgramStatus {
        let (background, processes) = census;
        let terminal_title = truncated(
            &title
                .chars()
                .filter(|&character| {
                    !character.is_control() && !protocol::invisible_character(character)
                })
                .collect::<String>(),
            protocol::MAX_TERMINAL_TITLE_BYTES,
        );
        let mut order: Vec<&Record> = self.records.values().collect();
        order.sort_unstable_by_key(|record| {
            (
                !matches!(
                    record.report.state,
                    State::Blocked | State::Error | State::Done
                ),
                std::cmp::Reverse(record.changed),
            )
        });
        // Include records in order while the encoded reply fits, giving each
        // included record back its omitted creation sequence.
        let mut reply = protocol::ProgramStatus {
            count: self.records.len() as u16,
            background,
            processes,
            foreground: protocol::Foreground::Unknown,
            update: self.update,
            terminal_title,
            omitted: order.iter().map(|record| record.created).collect(),
            records: Vec::new(),
        };
        for &record in &order {
            reply.records.push(self.entry(record, now));
            let created = reply.omitted.remove(0);
            if matches!(
                protocol::encoded_program_status_len(&reply),
                Err(protocol::Error::PayloadTooLarge { .. })
            ) {
                reply.records.pop();
                reply.omitted.insert(0, created);
                break;
            }
        }
        reply
    }

    fn entry(&self, record: &Record, now: Instant) -> ProgramRecord {
        let report = &record.report;
        let state = report.state.into();
        let age = |at: Instant| now.saturating_duration_since(at).as_millis() as u64;
        ProgramRecord {
            // libghostty accepts only ASCII names in ids and apps.
            id: String::from_utf8_lossy(&report.id).into_owned(),
            state,
            kind: match (report.state, report.kind) {
                (State::Blocked, ProgramStatusKind::Permission) => Some(ProgramKind::Permission),
                (State::Blocked, ProgramStatusKind::Question) => Some(ProgramKind::Question),
                (State::Blocked, ProgramStatusKind::Auth) => Some(ProgramKind::Auth),
                _ => None,
            },
            progress: report.progress,
            app: String::from_utf8_lossy(self.app(&report.id)).into_owned(),
            title: truncated(&report.title, protocol::MAX_PROGRAM_TITLE_BYTES),
            message: truncated(&report.message, protocol::MAX_PROGRAM_MESSAGE_BYTES),
            updated: record.updated,
            created: record.created,
            changed: record.changed,
            previous: record.previous.map(Into::into),
            updated_age_ms: age(record.updated_at),
            changed_age_ms: age(record.changed_at),
        }
    }

    /// The app a record shows: its own, or else that of its nearest ancestor
    /// that has one, up to the root record.
    fn app(&self, mut id: &[u8]) -> &[u8] {
        loop {
            if let Some(record) = self.records.get(id)
                && !record.report.app.is_empty()
            {
                return &record.report.app;
            }
            if id.is_empty() {
                return &[];
            }
            id = id
                .iter()
                .rposition(|&byte| byte == b'/')
                .map_or(&[], |slash| &id[..slash]);
        }
    }
}

impl From<State> for ProgramState {
    fn from(state: State) -> Self {
        match state {
            State::Idle => Self::Idle,
            State::Working => Self::Working,
            State::Done => Self::Done,
            State::Blocked => Self::Blocked,
            State::Error => Self::Error,
        }
    }
}

/// `text` cut to at most `maximum` bytes at a UTF-8 boundary.
fn truncated(text: &str, maximum: usize) -> String {
    let mut end = text.len().min(maximum);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Whether the record `key` is `id` or beneath it; every record is beneath
/// the empty id.
fn beneath(key: &[u8], id: &[u8]) -> bool {
    id.is_empty()
        || key
            .strip_prefix(id)
            .is_some_and(|rest| rest.first().is_none_or(|&byte| byte == b'/'))
}

/// Program text without the invisible characters that could disguise it
/// outside the terminal, such as bidi overrides and zero-width spaces.
fn disarmed(text: &[u8]) -> String {
    String::from_utf8_lossy(text)
        .chars()
        .filter(|&character| !protocol::invisible_character(character))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use libghostty_vt::Terminal;
    use orbit_protocol::management;
    use std::{cell::RefCell, rc::Rc};

    const MARK: &str = "\x1b]133;A\x1b\\";

    /// A terminal whose program status events collect in a turn, as in
    /// `Orbit::spawn`.
    struct Fixture {
        terminal: Terminal<'static, 'static>,
        turn: Rc<RefCell<Turn>>,
        records: Records,
    }

    impl Fixture {
        fn new() -> Self {
            let turn = Rc::new(RefCell::new(Turn::default()));
            let (reports, prompts) = (Rc::clone(&turn), Rc::clone(&turn));
            let mut terminal = Terminal::new(80, 24).unwrap();
            terminal
                .on_program_status(move |_, report| reports.borrow_mut().report(report))
                .unwrap()
                .on_semantic_prompt(move |_, event| prompts.borrow_mut().prompt(event))
                .unwrap();
            Self {
                terminal,
                turn,
                records: Records::default(),
            }
        }

        /// Feeds one PTY turn's reads and applies it as Bend decides, with
        /// `edge` for its foreground sample; returns whether it marked.
        fn turn(&mut self, reads: &[&str], edge: bool) -> bool {
            for read in reads {
                self.terminal.vt_write(read.as_bytes());
            }
            let turn = self.turn.take();
            let marks = turn.marks();
            self.records.apply(turn, edge, marks);
            marks
        }

        fn record(&self, id: &str) -> &Record {
            &self.records.records[id.as_bytes()]
        }

        fn ids(&self) -> Vec<&str> {
            let mut ids: Vec<_> = self
                .records
                .records
                .keys()
                .map(|id| std::str::from_utf8(id).unwrap())
                .collect();
            ids.sort_unstable();
            ids
        }
    }

    fn report(pairs: &str) -> String {
        format!("\x1b]7501;{pairs}\x1b\\")
    }

    #[test]
    fn drops_apply_in_stream_order() {
        let mut fixture = Fixture::new();
        let first = [
            report("state=working:id=a"),
            report("state=done:id=d"),
            report("state=blocked:kind=permission:id=b"),
        ]
        .concat();
        assert!(!fixture.turn(&[&first], false));
        assert_eq!(fixture.ids(), ["a", "b", "d"]);
        assert_eq!(
            fixture.record("b").report.kind,
            ProgramStatusKind::Permission
        );

        // A foreground return drops the working and blocked records before
        // the turn's own report.
        assert!(!fixture.turn(&[&report("state=working:id=c")], true));
        assert_eq!(fixture.ids(), ["c", "d"]);

        // A prompt mark drops what exists at that point in the stream, even
        // within one read; a report after it survives.
        let marked = [
            report("state=working:id=e"),
            MARK.into(),
            report("state=working:id=f"),
        ];
        assert!(fixture.turn(&[&marked.concat()], false));
        assert_eq!(fixture.ids(), ["d", "f"]);
        // Three reports, one edge drop, one report, two reports and one mark
        // drop.
        assert_eq!(fixture.records.update, 8);

        // OSC 133 N starts a primary prompt too; a secondary prompt and the
        // other steps of a command do not mark.
        assert!(fixture.turn(&["\x1b]133;N\x1b\\"], false));
        assert_eq!(fixture.ids(), ["d"]);
        let unmarked = "\x1b]133;P;k=s\x1b\\\x1b]133;B\x1b\\\x1b]133;C\x1b\\\x1b]133;D;0\x1b\\";
        assert!(!fixture.turn(&[unmarked], false));
        // A drop that removes nothing is no update.
        assert!(fixture.turn(&[MARK], false));
        assert_eq!(fixture.records.update, 9);
    }

    #[test]
    fn records_keep_neutral_facts() {
        let mut fixture = Fixture::new();
        fixture.turn(&[&report("state=working:id=x:progress=40")], false);
        let created = fixture.record("x");
        assert_eq!(
            (created.updated, created.changed, created.previous),
            (1, 1, None)
        );
        let created_at = created.changed_at;
        assert_eq!(created.report.progress, Some(40));

        // A same-state report replaces the record but keeps its change.
        fixture.turn(&[&report("state=working:id=x")], false);
        let repeated = fixture.record("x");
        assert_eq!(
            (repeated.updated, repeated.changed, repeated.previous),
            (2, 1, None)
        );
        assert_eq!(repeated.changed_at, created_at);
        assert!(repeated.updated_at >= created_at);
        assert_eq!(repeated.report.progress, None);

        fixture.turn(&[&report("state=done:id=x")], false);
        let done = fixture.record("x");
        assert_eq!(
            (done.updated, done.changed, done.previous),
            (3, 3, Some(State::Working))
        );
        assert_eq!(done.created, 1);

        // Reported again after a clear, it is a new record.
        let reports = [report("state=clear:id=x"), report("state=done:id=x")].concat();
        fixture.turn(&[&reports], false);
        let again = fixture.record("x");
        assert_eq!((again.created, again.changed, again.previous), (5, 5, None));
    }

    #[test]
    fn clears_remove_subtrees_and_reset_removes_all() {
        let mut fixture = Fixture::new();
        // A report without an id is about the root record; an empty id is
        // invalid and discards its report, so the root stays done.
        let reports = [
            "state=done",
            "state=working:id=",
            "state=done:id=build",
            "state=done:id=build/test",
            "state=done:id=builder",
        ]
        .map(report)
        .concat();
        fixture.turn(&[&reports], false);
        assert_eq!(fixture.ids(), ["", "build", "build/test", "builder"]);
        assert_eq!(fixture.record("").report.state, State::Done);

        fixture.turn(&[&report("state=clear:id=build")], false);
        assert_eq!(fixture.ids(), ["", "builder"]);

        // RIS reaches the store as a clear of every record.
        fixture.turn(&["\x1bc"], false);
        assert_eq!(fixture.ids(), Vec::<&str>::new());
        assert_eq!(fixture.records.update, 6);
    }

    #[test]
    fn apps_inherit_and_text_is_disarmed() {
        let mut fixture = Fixture::new();
        // The title is "Build \u{202e}evil\u{200b}"; the message is "Plan".
        let reports = [
            report("state=working:app=deploy"),
            report("state=working:id=us-east:title=QnVpbGQg4oCuZXZpbOKAiw:msg=UGxhbg"),
            report("state=working:id=us-east/a:app=cargo"),
            report("state=working:id=orphan/b"),
        ];
        fixture.turn(&[&reports.concat()], false);
        let records = &fixture.records;
        assert_eq!(records.app(b"us-east"), b"deploy");
        assert_eq!(records.app(b"us-east/a"), b"cargo");
        // The ancestor need not exist itself.
        assert_eq!(records.app(b"orphan/b"), b"deploy");
        let shown = &fixture.record("us-east").report;
        assert_eq!(
            (shown.title.as_str(), shown.message.as_str()),
            ("Build evil", "Plan")
        );
        assert!(shown.app.is_empty());
    }

    /// The reply's neutral fill order, its text bounds and its omitted
    /// creation sequences.
    #[test]
    fn replies_fill_by_group_then_most_recent_change() {
        let mut fixture = Fixture::new();
        // The title is 95 bytes of `a` and then `é`, so 96 bytes cut inside it.
        let title = format!("{}YWHDqQ", "YWFh".repeat(31));
        let reports = [
            report("state=working:id=w1"),
            report("state=done:id=d"),
            report("state=idle:id=i:app=deploy"),
            report("state=blocked:id=b:kind=permission"),
            report("state=error:id=e"),
            report(&format!("state=working:id=i/w2:title={title}")),
        ];
        fixture.turn(&[&reports.concat()], false);
        let reply = fixture
            .records
            .reply("", Instant::now(), Default::default());
        let ids: Vec<_> = reply
            .records
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(ids, ["e", "b", "d", "i/w2", "i", "w1"]);
        assert_eq!((reply.count, reply.update), (6, 6));
        assert!(reply.omitted.is_empty());
        let kinds: Vec<_> = reply.records.iter().map(|record| record.kind).collect();
        assert_eq!(
            kinds,
            [None, Some(ProgramKind::Permission), None, None, None, None]
        );
        let w2 = &reply.records[3];
        assert_eq!(
            (w2.title.as_str(), w2.app.as_str()),
            ("a".repeat(95).as_str(), "deploy")
        );

        // Twenty working records with 300-byte messages: each message is cut
        // to 256 bytes and twelve records fit, the most recent first, beside
        // the creation sequences of the other eight.
        let mut fixture = Fixture::new();
        let reports: String = (0..20)
            .map(|n| report(&format!("state=working:id=r{n}:msg={}", "bW1t".repeat(100))))
            .collect();
        fixture.turn(&[&reports], false);
        let reply = fixture
            .records
            .reply("", Instant::now(), Default::default());
        assert_eq!((reply.count, reply.records.len()), (20, 12));
        assert_eq!(reply.omitted, [8, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(reply.records[0].id, "r19");
        assert!(
            reply
                .records
                .iter()
                .all(|record| record.message.len() == 256)
        );
        assert!(
            management::encode_server_message(&management::ServerMessage::ProgramStatus(reply))
                .is_ok()
        );
    }

    /// The reply carries the terminal's window title without control or
    /// invisible characters, cut to 64 bytes at a UTF-8 boundary, and the
    /// fill leaves room for it.
    #[test]
    fn replies_carry_the_sanitized_terminal_title() {
        let mut fixture = Fixture::new();
        fixture.turn(&["\x1b]0;\u{202e}eon\u{200b}-9a\x07"], false);
        let title = std::str::from_utf8(fixture.terminal.title().unwrap()).unwrap();
        assert_eq!(
            fixture
                .records
                .reply(title, Instant::now(), Default::default())
                .terminal_title,
            "eon-9a"
        );
        let cut = format!("{}é", "a".repeat(63));
        fixture.turn(&[&format!("\x1b]2;{cut}\x1b\\")], false);
        let title = std::str::from_utf8(fixture.terminal.title().unwrap()).unwrap();
        assert_eq!(title, cut);
        assert_eq!(
            fixture
                .records
                .reply(title, Instant::now(), Default::default())
                .terminal_title,
            "a".repeat(63)
        );
        assert_eq!(
            fixture
                .records
                .reply("a\tb\x1bc\u{7f}", Instant::now(), Default::default())
                .terminal_title,
            "abc"
        );

        // Twenty working records with 252-byte messages: thirteen fit beside
        // an empty title and twelve beside a 64-byte one.
        let mut fixture = Fixture::new();
        let reports: String = (10..30)
            .map(|n| report(&format!("state=working:id=r{n}:msg={}", "bW1t".repeat(84))))
            .collect();
        fixture.turn(&[&reports], false);
        assert_eq!(
            fixture
                .records
                .reply("", Instant::now(), Default::default())
                .records
                .len(),
            13
        );
        let reply = fixture.records.reply(
            &"a".repeat(protocol::MAX_TERMINAL_TITLE_BYTES),
            Instant::now(),
            Default::default(),
        );
        assert_eq!((reply.count, reply.records.len()), (20, 12));
        assert!(
            management::encode_server_message(&management::ServerMessage::ProgramStatus(reply))
                .is_ok()
        );
    }

    #[test]
    fn eviction_keeps_the_most_recently_updated() {
        let mut fixture = Fixture::new();
        let reports: String = (0..MAX_RECORDS)
            .map(|n| report(&format!("state=idle:id=r{n}")))
            .collect();
        fixture.turn(&[&reports], false);
        fixture.turn(
            &[&report("state=idle:id=r0"), &report("state=idle:id=new")],
            false,
        );
        assert_eq!(fixture.records.records.len(), MAX_RECORDS);
        assert!(!fixture.records.records.contains_key(b"r1".as_slice()));
        assert!(fixture.records.records.contains_key(b"r0".as_slice()));
    }

    #[test]
    fn libghostty_enforces_the_report_rules() {
        let mut fixture = Fixture::new();
        // A report split across reads applies once whole.
        let split = report("state=working:id=split");
        let (head, tail) = split.split_at(9);
        fixture.turn(&[head, tail], false);
        assert_eq!(fixture.records.update, 1);
        // A sequence over the size limit is dropped, and the next report applies.
        let oversized = report(&format!("state=working:id=big:future={}", "x".repeat(4096)));
        fixture.turn(&[&oversized], false);
        assert_eq!(fixture.records.update, 1);
        // An unknown key or a malformed pair is skipped, and an unknown kind
        // or an out-of-range progress reads as absent.
        fixture.turn(
            &[&report(
                "state=blocked:id=kept:future=1:junk:kind=dance:progress=101",
            )],
            false,
        );
        assert_eq!(fixture.records.update, 2);
        assert_eq!(fixture.ids(), ["kept", "split"]);
        let kept = &fixture.record("kept").report;
        assert_eq!((kept.kind, kept.progress), (ProgramStatusKind::None, None));

        // Feeds a report to a fresh terminal that holds the reports `before`.
        // Returns None if it is dropped, or else each record left, as
        // `id/state/title/msg`.
        let outcome = |before: &str, reads: &[&str]| {
            let mut fixture = Fixture::new();
            fixture.turn(&[before], false);
            let shown = |fixture: &Fixture| {
                let show = |id| {
                    let shown = &fixture.record(id).report;
                    format!("{id}/{:?}/{}/{}", shown.state, shown.title, shown.message)
                };
                fixture.ids().into_iter().map(show).collect::<Vec<_>>()
            };
            let (old, update) = (shown(&fixture), fixture.records.update);
            fixture.turn(reads, false);
            let new = shown(&fixture);
            let updates = fixture.records.update - update;
            assert!(updates == 1 || (updates == 0 && new == old), "{reads:?}");
            (updates == 1).then(|| new.join(" "))
        };

        // The size limit counts from `ESC ]` through the ending.
        for (end, limit) in [("\x07", 4095), ("\x1b\\", 4096)] {
            for (total, expected) in [(limit, Some("size/Working//")), (limit + 1, None)] {
                let head = "\x1b]7501;state=working:id=size:future=";
                let tail = format!("{}{end}", "x".repeat(total - head.len() - end.len()));
                let left = outcome("", &[head, &tail]);
                assert_eq!(left.as_deref(), expected, "{end:?} {total}");
            }
        }

        // A skipped value never replaces one, every value must keep to its
        // encoded limit, and only the last one left must decode.
        let message = format!("{}YWE=", "YWFh".repeat(682));
        for (field, full, decoded) in [("title", "YWFh".repeat(64), 192), ("msg", message, 2048)] {
            let text = "a".repeat(decoded);
            let mut rows = vec![
                (format!("{field}=YQ:{field}=YW#j"), Some("a")),
                (format!("{field}=YW#j:{field}=YQ"), Some("a")),
                (format!("{field}=YQ:{field}=Yg"), Some("b")),
                (format!(" {field} = YQ "), Some("a")),
                (format!("{field}= {full} "), Some(text.as_str())),
                (format!("{field}={full}#"), None),
                (format!("{field}={full}A:{field}=YQ"), None),
            ];
            let long = "YWFh".repeat(683);
            let mut undecodable = vec!["a", "YQpi", "/w==", "wps=", "YWE-", "YWE_"];
            undecodable.extend((field == "msg").then_some(long.as_str()));
            for bad in undecodable {
                rows.push((format!("{field}={bad}"), None));
                rows.push((format!("{field}={bad}:{field}=YQ"), Some("a")));
            }
            for (pairs, expected) in rows {
                let expected = expected.map(|text| match field {
                    "title" => format!("kept/Working/{text}/"),
                    _ => format!("kept/Working//{text}"),
                });
                let read = report(&format!("state=working:id=kept:{pairs}"));
                assert_eq!(outcome("", &[&read]), expected, "{pairs}");
            }
        }

        // A report with a skipped text still replaces its record or clears, and
        // limits and ids are checked in skipped and replaced pairs too.
        let before = report("state=done") + &report("state=done:id=kept:title=UGxhbg:msg=UGxhbg");
        let long = "a".repeat(33);
        let (wide, deep) = ([&long[..32]; 4].join("/"), ["a"; 9].join("/"));
        for (pairs, expected) in [
            (
                "state=working:id=kept:title=YW#j:msg=UGxhbg",
                Some("/Done// kept/Working//Plan"),
            ),
            (
                "state=working:id=kept:title=UGxhbg:msg=YW#j",
                Some("/Done// kept/Working/Plan/"),
            ),
            ("state=clear:title=YW#j", Some("")),
            ("state=clear:msg=YW#j", Some("")),
            (
                "state= working :id=kept:title= UGxhbg ",
                Some("/Done// kept/Working/Plan/"),
            ),
            ("state=working:id=kept:title=YW,j", None),
            ("state=working:id=kept:msg=YW,j", None),
            ("state=clear:title=YW,j", None),
            ("state=clear:msg=YW,j", None),
            ("state=dancing:state=clear", Some("")),
            ("state=clear:state=cl#ar", Some("")),
            ("state=clear:state=dancing", None),
            ("id=kept", None),
            ("state=clear:aaaaaaaaaaaaaaaa=1", Some("")),
            ("state=clear:aaaaaaaaaaaaaaaaa=#", None),
            (&*format!("state=clear:app={long}#"), None),
            (&*format!("state=clear:app={long}:app=a"), None),
            (&*format!("state=clear:id={long}"), None),
            (&*format!("state=clear:id={wide}"), None),
            (&*format!("state=clear:id={deep}"), None),
            ("state=clear:id=a//b:id=kept", None),
        ] {
            let left = outcome(&before, &[&report(pairs)]);
            assert_eq!(left.as_deref(), expected, "{pairs}");
        }
    }

    /// A real PTY child's reports and prompt marks reach the records through
    /// `Orbit`'s callbacks, and `Orbit` tells the child's own foreground group
    /// from a job's.
    #[test]
    fn a_pty_childs_reports_reach_the_records() {
        use crate::{
            boundary::Foreground,
            pty::{Orbit, PtyRead},
        };
        use std::{ffi::OsString, thread, time::Duration};

        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        // With job control, a foreground subshell takes the foreground and the
        // shell takes it back. Each phase waits on a line the test writes once
        // it has sampled that phase's group, so no phase can pass unseen.
        let script = "set -m; read x; \
             printf '\\033]7501;state=working:id=a\\007\\033]133;A\\007'; \
             printf '\\033]7501;state=working:id=b\\007'; \
             (read x); read x";
        let command = ["/bin/sh", "-c", script].map(OsString::from);
        let mut orbit = Orbit::spawn(&command, None, None, 80, 24, false).unwrap();
        orbit.start_turn();
        let mut data = [0; 8192];
        let mut phases = [Foreground::Child, Foreground::Other, Foreground::Child].into_iter();
        let mut phase = phases.next();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < deadline, "never sampled {phase:?}");
            if phase == Some(orbit.foreground()) {
                assert!(orbit.writes.push(b"\n"));
                phase = phases.next();
            }
            orbit.flush_writes().unwrap();
            match orbit.read_into(&mut data).unwrap() {
                PtyRead::Closed => break,
                PtyRead::Bytes(_) => {}
                PtyRead::Blocked => thread::sleep(Duration::from_millis(10)),
            }
        }
        assert_eq!(phase, None);
        assert!(orbit.status_marks());
        orbit.apply_status(false, true);
        let ids: Vec<_> = orbit.status.records.keys().cloned().collect();
        assert_eq!(ids, [b"b".to_vec()]);
    }

    #[test]
    fn real_agent_reports_keep_their_records() {
        // The reports Claude Code 2.1.303 and Codex 0.163.0 sent for one
        // short prompt, recorded inside an isolated Orbit on 2026-10-21
        // (eon-agent-sidebar-yx8.4). Claude ends each with BEL, Codex with ST.
        let claude = ["idle", "working", "done"]
            .map(|state| format!("\x1b]7501;state={state}:app=claude-code\x07"));
        let codex = ["idle", "working", "idle"]
            .map(|state| format!("\x1b]7501;state={state}:app=codex\x1b\\"));
        for (reports, app, last, previous) in [
            (claude, "claude-code", State::Done, State::Working),
            (codex, "codex", State::Idle, State::Working),
        ] {
            let mut fixture = Fixture::new();
            for report in &reports {
                fixture.turn(&[report], false);
            }
            let root = fixture.record("");
            assert_eq!(fixture.ids(), [""]);
            assert_eq!(root.report.app, app.as_bytes());
            assert_eq!(
                (root.report.state, root.previous, root.changed),
                (last, Some(previous), 3)
            );
        }
    }
}
