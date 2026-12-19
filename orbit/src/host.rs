//! The C-free host (docs/HOST.md). It owns the PTY child, the listener, the
//! client sockets and libghostty, runs the event loop, and asks a Bend worker
//! with no custom effects for every decision, over two inherited pipes.

use crate::{
    Step, Timer,
    boundary::{
        Decision, Direction, END, Effect, Fact, FirstMessage, Flags, Foreground, Reason, SCHEMA,
        Selected, SelectionKind, WheelInput,
    },
    cli::{self, Serve},
    errno,
    frame::{title_and_directory, viewport_preview},
    history,
    input::wheel_direction,
    management::{Owner as Management, TextRead},
    platform::{self, signal_group, signal_initial_child},
    pty::{Orbit, PtyRead, status_code},
    socket::{
        ClientEvent, ClientState, Listener, ObserverInput, ObserverSend, Peer, Refusal, Role,
        Selection as PendingSelection, TurnedAway, Wheel, peer_disconnected,
    },
    visible,
};
use libghostty_vt::{
    Terminal,
    terminal::{CompressionActivity, CompressionMode, CompressionResult},
};
use orbit_protocol::management::{
    self as management_protocol, FailureCode as ManagementFailure, Refusal as LeaseRefusal,
    TerminationReason,
};
use orbit_protocol::session::{
    self, ClientMessage, ClipboardLocation, Failure, FailureCode, Modifiers, PreviewOutcome,
    ScrollOutcome, SelectionAction, SelectionPosition, ServerMessage, VerticalDirection,
    VerticalPreview, WheelOutcome,
};
use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd},
        unix::net::UnixStream,
    },
    path::Path,
    process::{Child, Command, ExitStatus},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

/// The worker's Bend runtime options, which Bend reads only between `+RTS`
/// and `-RTS`: Bend's policy is sequential, so one runtime thread serves it.
const WORKER_ARGUMENTS: [&str; 4] = ["+RTS", "--threads", "1", "-RTS"];

const REAP_DEADLINE: Duration = Duration::from_secs(2);
/// How long the host waits for the worker's whole answer to one fact, and for
/// its schema line and bounds at startup. A mechanism bound, not a Bend
/// decision, since a stalled worker cannot decide; the largest measured
/// answer under load took 7 ms.
const DECISION_DEADLINE: Duration = Duration::from_secs(2);
/// How long a wait may last before the host checks the direct child again,
/// so a descendant that holds the PTY open cannot hide the child's exit.
const CHILD_POLL: Duration = Duration::from_millis(100);
/// The bound on the PTY reads drained after the child exits.
const MAX_EXIT_PTY_READS: usize = 4;
/// How often a half-closed client is checked for a full close.
const CLIENT_PROBE_MS: u32 = 100;
const SLOW_STARTUP_STAGE: Duration = Duration::from_secs(1);

fn protocol() -> io::Error {
    errno(libc::EPROTO)
}

/// The tick position whose coordinates have these bits (fact Tick).
fn position(x: u32, y: u32) -> SelectionPosition {
    SelectionPosition {
        x: f32::from_bits(x),
        y: f32::from_bits(y),
    }
}

impl From<VerticalDirection> for Direction {
    fn from(direction: VerticalDirection) -> Self {
        match direction {
            VerticalDirection::Up => Self::Up,
            VerticalDirection::Down => Self::Down,
        }
    }
}

impl From<Direction> for VerticalDirection {
    fn from(direction: Direction) -> Self {
        match direction {
            Direction::Up => Self::Up,
            Direction::Down => Self::Down,
        }
    }
}

impl From<Foreground> for management_protocol::Foreground {
    fn from(foreground: Foreground) -> Self {
        match foreground {
            Foreground::Unknown => Self::Unknown,
            Foreground::Child => Self::Child,
            Foreground::Other => Self::Other,
        }
    }
}

impl Reason {
    /// The Failure sent for this reason, in answer to `fact`, byte for
    /// byte.
    fn failure(self, fact: Fact) -> Failure {
        use FailureCode::{InvalidInput, Protocol, Terminal};
        let (code, detail) = match self {
            Self::VerticalBusy => (InvalidInput, "vertical interaction is already deferred"),
            Self::PreviewSuperseded => {
                (FailureCode::PreviewSuperseded, "scroll preview superseded")
            }
            Self::VerticalAhead => (
                InvalidInput,
                match fact {
                    Fact::PreviewVertical { .. } => "preview frame revision is ahead of authority",
                    _ => "scroll frame revision is ahead of authority",
                },
            ),
            Self::ScrollNoRoom => (Terminal, "client output queue cannot admit scroll outcome"),
            Self::LiveOwned => (
                InvalidInput,
                "live history is unavailable while the terminal owns scrolling",
            ),
            Self::LiveNoRoom => (
                Terminal,
                "client output queue cannot admit the live viewport",
            ),
            Self::WheelOutside => (InvalidInput, "wheel is outside the terminal grid"),
            Self::WheelNoRoom => (Terminal, "client output queue cannot admit wheel outcome"),
            Self::WheelSynchronized => (Terminal, "presentation is synchronized"),
            Self::SelectionAhead => (
                InvalidInput,
                "selection frame revision is ahead of authority",
            ),
            Self::SelectionActive => (InvalidInput, "selection press has an active gesture"),
            Self::UpdateIdle => (InvalidInput, "selection update has no active selection"),
            Self::FinishIdle => (InvalidInput, "selection finish has no active selection"),
            Self::NoCopy => (InvalidInput, "no finished selection to copy"),
            Self::SelectionOutside => (
                InvalidInput,
                "selection position is outside the current viewport",
            ),
            Self::SelectionNoRoom => (Terminal, "client output queue cannot admit selection frame"),
            Self::PointerNoRoom => (Terminal, "client output queue cannot admit pointer result"),
            Self::SelectionFailed => (Terminal, "selection could not be applied"),
            Self::TickNoGesture => (
                InvalidInput,
                "selection autoscroll requires an active primary-screen host gesture",
            ),
            Self::TickWrongEdge => (
                InvalidInput,
                "selection autoscroll position must be in the row for its direction",
            ),
            Self::AnchorLost => (InvalidInput, "selection anchor is no longer valid"),
            Self::TickNoRoom => (
                Terminal,
                "client output queue cannot admit selection scroll outcome",
            ),
            Self::RoleRepeated => (Protocol, "attachment role may only be sent once"),
            Self::PtyFull => (Terminal, "PTY input queue is full"),
            Self::PtyClosed => (Terminal, "PTY is closed"),
        };
        Failure {
            code,
            detail: detail.to_owned(),
        }
    }
}

/// Bend's bounds, sent once when the worker starts.
struct Bounds {
    finish_ms: u32,
    peer_ms: u32,
    sync_ms: u32,
    output_bytes: u32,
    resource_bytes: u32,
}

/// The Bend worker and its two pipes: facts go out on its descriptor 3, and
/// decisions come back on its descriptor 4.
struct Bend {
    worker: Child,
    facts: File,
    decisions: Rc<File>,
    unread: Vec<u8>,
    /// One read's buffer, as large as a Linux pipe's default capacity, so
    /// one read takes everything the worker has written.
    chunk: Vec<u8>,
}

impl Bend {
    fn spawn(worker: &Path, args: &[impl AsRef<OsStr>]) -> io::Result<Self> {
        let (fact_reader, facts) = platform::pipe(false)?;
        let (decisions, decision_writer) = platform::pipe(false)?;
        let mut command = Command::new(worker);
        // Bend also reads runtime options from BENDRTS, so one in Orbit's
        // environment could change the worker's threads or end it.
        command.args(args).env_remove("BENDRTS");
        let worker =
            platform::spawn_worker(command, &fact_reader, &decision_writer).map_err(|e| {
                let message = format!("spawn {}: {e}", worker.display());
                io::Error::new(e.kind(), message)
            })?;
        Ok(Self {
            worker,
            facts,
            decisions: Rc::new(decisions),
            unread: Vec::new(),
            chunk: vec![0; 1 << 16],
        })
    }

    /// The worker's next line of an answer due by the deadline. A
    /// termination signal ends the wait at once. Lines already read, and
    /// what the worker has written, are taken first, so a host that was
    /// itself paused past the deadline still accepts a complete answer; the
    /// worker has stalled, and is treated as dead, only when the deadline has
    /// passed and what it wrote still lacks the end line. Each read that
    /// leaves the answer incomplete is checked, so a worker that keeps
    /// writing without finishing its answer is cut off too.
    fn line(&mut self, deadline: Instant) -> io::Result<String> {
        let pipe = self.decisions.as_fd();
        loop {
            terminated()?;
            if let Some(end) = self.unread.iter().position(|&byte| byte == b'\n') {
                let mut line: Vec<u8> = self.unread.drain(..=end).collect();
                line.pop();
                return String::from_utf8(line).map_err(|_| protocol());
            }
            if poll_fds(&[(Some(pipe), platform::POLLIN)], None, Some(deadline))?[0] != 0 {
                match self.decisions.as_ref().read(&mut self.chunk) {
                    Ok(0) => return Err(io::Error::from_raw_os_error(libc::EPIPE)),
                    Ok(read) => self.unread.extend_from_slice(&self.chunk[..read]),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => return Err(error),
                }
            }
            if Instant::now() >= deadline && !self.answered() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "worker stalled: no answer within {} s",
                        DECISION_DEADLINE.as_secs()
                    ),
                ));
            }
        }
    }

    /// Whether the lines read hold the end line that completes an answer.
    fn answered(&self) -> bool {
        self.unread
            .split_inclusive(|&byte| byte == b'\n')
            .any(|line| line.strip_suffix(b"\n") == Some(END.as_bytes()))
    }

    /// Bend's next decisions, up to its end line, by the deadline.
    fn decisions(&mut self, deadline: Instant) -> io::Result<Vec<Decision>> {
        let mut decisions = Vec::new();
        loop {
            let line = self.line(deadline)?;
            if line == END {
                return Ok(decisions);
            }
            decisions.push(Decision::decode(&line).ok_or_else(protocol)?);
        }
    }

    /// Sends one fact's line in one write, under PIPE_BUF, and returns
    /// Bend's answer.
    fn ask(&mut self, fact: Fact, flags: Flags) -> io::Result<Vec<Decision>> {
        self.facts.write_all(fact.line(flags).as_bytes())?;
        self.decisions(Instant::now() + DECISION_DEADLINE)
    }

    /// Bend's bounds, after the line naming the schema the worker was
    /// generated from; a worker from another schema is refused before any
    /// fact.
    fn bounds(&mut self) -> io::Result<Bounds> {
        let deadline = Instant::now() + DECISION_DEADLINE;
        let named = self.line(deadline)?;
        if named != SCHEMA {
            return Err(io::Error::other(format!(
                "worker and host come from different boundary schemas \
                 (worker: {named:?}, host: {SCHEMA:?})"
            )));
        }
        match self.decisions(deadline)?[..] {
            [
                Decision::Bounds {
                    finish_ms,
                    peer_ms,
                    sync_ms,
                    output_bytes,
                    resource_bytes,
                },
            ] => Ok(Bounds {
                finish_ms,
                peer_ms,
                sync_ms,
                output_bytes,
                resource_bytes,
            }),
            _ => Err(protocol()),
        }
    }
}

/// Polls `fds` and the worker's decision pipe until one is ready or the
/// deadline passes; returns each of `fds`' ready events. A termination signal,
/// even one received just before the wait, ends it early so the caller can
/// check for termination, and a worker that died ends it with EPIPE. The wait
/// for the worker's answer passes the decision pipe in `fds`, where being
/// readable means an answer.
fn poll_fds(
    fds: &[(Option<BorrowedFd<'_>>, i16)],
    worker: Option<&File>,
    deadline: Option<Instant>,
) -> io::Result<Vec<i16>> {
    let worker = worker
        .filter(|worker| {
            !fds.iter()
                .any(|&(fd, _)| fd.is_some_and(|fd| fd.as_raw_fd() == worker.as_raw_fd()))
        })
        .map(AsFd::as_fd);
    let timeout = deadline.map_or(-1, |deadline| {
        i32::try_from(
            deadline
                .saturating_duration_since(Instant::now())
                .as_millis(),
        )
        .unwrap_or(i32::MAX)
    });
    let ready = platform::poll(
        fds.iter().copied().chain([
            (platform::termination_reader(), platform::POLLIN),
            (worker, platform::POLLIN),
        ]),
        timeout,
    );
    let mut revents = match ready {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {
            return Ok(vec![0; fds.len()]);
        }
        ready => ready?,
    };
    if revents.pop().is_some_and(|worker| worker != 0) {
        return Err(io::Error::from_raw_os_error(libc::EPIPE));
    }
    // A termination signal ends the wait; the pipe stays readable.
    if revents.pop().is_some_and(|signal| signal != 0) {
        return Ok(vec![0; fds.len()]);
    }
    Ok(revents)
}

fn wait_fd(
    fd: BorrowedFd<'_>,
    events: i16,
    worker: Option<&File>,
    deadline: Option<Instant>,
) -> io::Result<()> {
    poll_fds(&[(Some(fd), events)], worker, deadline).map(drop)
}

fn terminated() -> io::Result<()> {
    let number = platform::termination_signal();
    if number == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(libc::EINTR))
    }
}

/// Fixed maintenance budgets: keep page work away from active I/O and yield
/// to the poll loop between libghostty's candidate-bounded steps.
const COMPRESSION_IDLE: Duration = Duration::from_millis(250);
const COMPRESSION_STEP: Duration = Duration::from_millis(10);

#[derive(Default)]
struct HistoryCompression {
    activity: Option<CompressionActivity>,
    at: Option<Instant>,
    disabled: bool,
}

impl HistoryCompression {
    fn postpone(&mut self, now: Instant) {
        if !self.disabled {
            self.at = Some(now + COMPRESSION_IDLE);
        }
    }

    fn deadline(&mut self, terminal: &Terminal<'_, '_>, now: Instant) -> Option<Instant> {
        // Once scheduled, output growth cannot postpone a pass indefinitely.
        if !self.disabled && self.at.is_none() {
            match terminal.compression_activity() {
                Ok(activity) => {
                    if self.activity != Some(activity) {
                        self.activity = Some(activity);
                        self.postpone(now);
                    }
                }
                Err(error) => self.disable(error),
            }
        }
        self.at
    }

    /// Called only after polling finds no ready I/O or ordinary timer.
    fn step(&mut self, terminal: &mut Terminal<'_, '_>, now: Instant) {
        if self.at.is_none_or(|at| now < at) {
            return;
        }
        self.after_step(terminal.compress(CompressionMode::Incremental));
        if !self.disabled && self.at.is_none() {
            match terminal.compression_activity() {
                Ok(activity) => self.activity = Some(activity),
                Err(error) => self.disable(error),
            }
        }
    }

    fn after_step(&mut self, result: Result<CompressionResult, libghostty_vt::Error>) {
        self.at = None;
        match result {
            Ok(CompressionResult::Pending) => self.at = Some(Instant::now() + COMPRESSION_STEP),
            Ok(CompressionResult::Complete) => {}
            Ok(CompressionResult::Unsupported) => self.disabled = true,
            Ok(other) => {
                self.disabled = true;
                eprintln!("orbit: history compression disabled: unknown result {other:?}");
            }
            Err(error) => self.disable(error),
        }
    }

    fn disable(&mut self, error: libghostty_vt::Error) {
        self.disabled = true;
        self.at = None;
        eprintln!("orbit: history compression disabled: {error}");
    }
}

struct Host {
    bounds: Bounds,
    /// The worker's decision pipe, also watched between questions for its death.
    worker: Option<Rc<File>>,
    listener: Listener,
    orbit: Orbit,
    /// The attached interactive client.
    client: Option<Peer>,
    /// A peer negotiating its role, or one awaiting Bend's admission answer.
    peer: Option<Peer>,
    /// Bend's negotiation bound for the peer until its first message arrives.
    peer_deadline: Option<Timer>,
    /// A connection that arrived while the peer negotiates, awaiting Bend's
    /// answer.
    crowded: Option<UnixStream>,
    /// The last connection turned away, held within the finish bound; a later
    /// turn-away closes it.
    turned_away: Option<TurnedAway>,
    /// The metadata observer.
    observer: Option<Peer>,
    /// The management socket and record of a managed run (ORB-C13).
    management: Option<Management>,
    /// Facts the host owes Bend before it waits for the next event.
    queued: VecDeque<Fact>,
    /// The containment check's fault: Bend fails as soon as the child starts.
    fault: bool,
    /// The host's exit code once Bend has decided the finish.
    exit_code: Option<u32>,
    /// Where the next wait starts looking for a ready source.
    turn: usize,
    /// Refused clients still writing their last output, each until its
    /// deadline; the interactive slot is already free.
    closing: Vec<(Peer, Timer)>,
    /// Checks a half-closed client for a full close, which macOS reports no
    /// differently from a half-close while nothing waits to be written.
    probe: Timer,
    /// Whether the PTY is still read and written; it closes at end of file,
    /// or at EIO after the child exits (ORB-C1).
    pty_open: bool,
    /// Bend has heard that the direct child exited.
    child_exited: bool,
    stop_failed: bool,
    compression: HistoryCompression,
}

/// A descriptor the host's wait watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Closing,
    ClientProbe,
    ManagementListener,
    ManagementConnection,
    ManagementDeadline,
    Client,
    Pty,
    Hold,
    Observer,
    Listener,
    Peer,
    PeerDeadline,
    TurnedAway,
}

/// The first ready source at or after `turn`, wrapping, so that each source
/// that stays ready is served in turn.
fn next_ready(revents: &[i16], turn: usize) -> Option<usize> {
    (0..revents.len())
        .map(|offset| (turn + offset) % revents.len())
        .find(|&index| revents[index] != 0)
}

fn read_pty_turn<S>(
    source: &mut S,
    limit: usize,
    foreground: impl Fn(&S) -> Foreground,
    mut read_into: impl FnMut(&mut S, &mut [u8]) -> io::Result<PtyRead>,
) -> io::Result<(Option<Foreground>, bool)> {
    let sample = foreground(source);
    let mut data = [0; 8192];
    let mut output = None;
    for _ in 0..limit {
        if output.is_some() && foreground(source) != sample {
            break;
        }
        match read_into(source, &mut data)? {
            PtyRead::Bytes(bytes) => {
                bench_trace("pty_read", bytes);
                output = Some(sample);
            }
            PtyRead::Closed => return Ok((output, true)),
            PtyRead::Blocked => break,
        }
    }
    Ok((output, false))
}

impl Host {
    /// Opens the listener and spawns the child; peers may connect at once.
    fn open(bounds: Bounds, serve: Serve, run: &str) -> io::Result<Self> {
        let listener = Listener::open(&serve.socket)?;
        let prepared = serve
            .management
            .map(|launch| launch.prepare(&serve.socket))
            .transpose()?;
        bench_trace("pty_spawn_start", "");
        let orbit = startup_stage(run, "PTY spawn", "pty_spawned", || {
            Orbit::spawn(
                &serve.command,
                serve.palette,
                serve.default_colors,
                80,
                24,
                serve.resume_stops,
            )
        })?;
        // Ready: the live record names both sockets and this process.
        let management = startup_stage(run, "Ready", "ready_published", || {
            prepared
                .map(|prepared| prepared.publish(&serve.socket))
                .transpose()
        })?;
        Ok(Self {
            bounds,
            worker: None,
            listener,
            orbit,
            client: None,
            peer: None,
            peer_deadline: None,
            crowded: None,
            turned_away: None,
            observer: None,
            management,
            queued: VecDeque::new(),
            fault: cli::guardian_fault(),
            exit_code: None,
            turn: 0,
            probe: Timer::default(),
            closing: Vec::new(),
            pty_open: true,
            child_exited: false,
            stop_failed: false,
            compression: HistoryCompression::default(),
        })
    }

    fn serve(&mut self, bend: &mut Bend) -> io::Result<()> {
        let pid = self.orbit.pid;
        let mut fact = if self.fault {
            Fact::Fault { pid }
        } else {
            Fact::Started { pid }
        };
        loop {
            let flags = self.flags(fact)?;
            let decisions = bend.ask(fact, flags)?;
            self.carry_out(fact, &decisions)?;
            fact = match self.queued.pop_front() {
                Some(next) => next,
                None if self.exit_code.is_some() => return Ok(()),
                None => self.wait()?,
            };
        }
    }

    /// The facts every decision may need. Reading the synchronized-output mode
    /// arms Bend's watchdog the first time it is set, as Bend's own check did.
    fn flags(&mut self, fact: Fact) -> io::Result<Flags> {
        // A pointer request carries the flags its phase was decided with.
        let mut flags = match (fact, self.client.as_ref()) {
            (Fact::Selection { .. }, Some(client)) => client
                .selection
                .as_ref()
                .map_or_else(Flags::default, |selection| selection.flags),
            _ => Flags::default(),
        };
        flags.held |= self.orbit.synchronized(self.bounds.sync_ms)?;
        flags.unanchored |= self.orbit.pointer.unanchored;
        // Without an observer, nothing was queued for the one Bend may admit.
        let (changed, fresh) = match &self.observer {
            Some(observer) => {
                let (title, directory) = title_and_directory(&self.orbit.terminal);
                (
                    observer.metadata_changed(title, directory),
                    observer.metadata_fresh(),
                )
            }
            None => (true, true),
        };
        flags.metadata_changed |= changed;
        flags.metadata_fresh |= fresh;
        let Some(client) = self.client.as_ref() else {
            return Ok(flags);
        };
        flags.routed |= self.orbit.routed()?;
        flags.alternate |= self.orbit.alternate()?;
        flags.room |= client.output.can_push_scroll_outcome(client.output_bound);
        flags.frame_room |= client.output.can_push_frame(client.output_bound);
        flags.above_live |= fact == Fact::Applied(Effect::Key) && self.orbit.above_live()?;
        let clipboard = self.orbit.clipboard.borrow();
        flags.clipboard |= !clipboard.writes.is_empty();
        flags.clipboard_overflow |= clipboard.overflowed;
        Ok(flags)
    }

    /// The next fact for Bend. Queued PTY input is written whenever the loop
    /// turns, and every wait watches the PTY for room while some remains.
    fn wait(&mut self) -> io::Result<Fact> {
        loop {
            terminated()?;
            if self.pty_open {
                self.orbit.flush_writes()?;
            }
            if let Some(fact) = self.wake()? {
                return Ok(fact);
            }
        }
    }

    /// One fact per PTY turn. An attached client gets a frame per 8 KiB read;
    /// without one, nobody sees frames, so the host drains the PTY, up to
    /// 512 KiB, before asking Bend, since each fact costs a round trip
    /// through the worker. The foreground group is sampled before each read,
    /// and a change ends the turn, so the turn's sample held for all of its
    /// output (ORB-C15).
    fn read_pty(&mut self) -> io::Result<Option<Fact>> {
        self.orbit.start_turn();
        let turns = if self.client.is_some() { 1 } else { 64 };
        let (foreground, closed) =
            read_pty_turn(&mut self.orbit, turns, Orbit::foreground, Orbit::read_into)?;
        let output = foreground.map(|foreground| Fact::Output {
            foreground,
            marks: self.orbit.status_marks(),
        });
        if closed {
            return self.pty_closed(output).map(Some);
        }
        Ok(output)
    }

    /// The PTY closed after a turn that may have read output. Once the
    /// direct child has exited, the run stops; while it lives, nothing more
    /// is read or written and the run waits for its exit (ORB-C1).
    fn pty_closed(&mut self, output: Option<Fact>) -> io::Result<Fact> {
        self.pty_open = false;
        self.orbit.writes.discard();
        if self.orbit.try_reap()?.is_some() {
            self.child_exited = true;
            self.stop_resources();
            return Ok(Fact::ChildExited {
                drained: output.is_some(),
            });
        }
        let Some(output) = output else {
            return Ok(Fact::PtyClosed);
        };
        self.queued.push_back(Fact::PtyClosed);
        Ok(output)
    }

    /// The child exited: the client's resource queue drops what it has not
    /// started writing, before any frame Bend publishes for the exit, and
    /// starts nothing more (ORB-C16).
    fn stop_resources(&mut self) {
        if let Some(client) = self.client.as_mut() {
            client.resources.stop();
        }
    }

    /// The direct child exited: the PTY's remaining output, at most four
    /// reads, reaches the terminal before the stop, so a descendant that
    /// keeps writing cannot hold the run open (ORB-C12).
    fn drain_exited(&mut self) -> io::Result<Fact> {
        self.child_exited = true;
        // A held text read ends with the run (ORB-C17).
        if let Some(management) = self.management.as_mut() {
            management.drop_held_read();
        }
        self.stop_resources();
        self.orbit.start_turn();
        let mut drained = false;
        if self.pty_open {
            let mut data = [0; 8192];
            for _ in 0..MAX_EXIT_PTY_READS {
                match self.orbit.read_into(&mut data)? {
                    PtyRead::Bytes(_) => drained = true,
                    PtyRead::Closed | PtyRead::Blocked => break,
                }
            }
            self.pty_open = false;
            self.orbit.writes.discard();
        }
        Ok(Fact::ChildExited { drained })
    }

    /// One turn of the event loop. The host settles the client and the
    /// pending peer, then waits on every source of the current state: the
    /// client, the PTY, the synchronized-output timer, the observer while its
    /// queue holds output, and the listener or, while a peer negotiates, that
    /// peer and its deadline. It serves one
    /// ready source, rotating among those that stay ready, so a busy PTY
    /// cannot starve the client or a peer.
    fn wake(&mut self) -> io::Result<Option<Fact>> {
        if !self.child_exited && self.orbit.try_reap()?.is_some() {
            return self.drain_exited().map(Some);
        }
        if let Some(client) = self.client.as_mut() {
            // The synchronized release supersedes this frame.
            if client.deferred_frame.is_some() && self.orbit.synchronized(self.bounds.sync_ms)? {
                client.deferred_frame = None;
            }
            match client.prepare_wait()? {
                ClientState::Open => {}
                ClientState::Request => return self.request(),
                ClientState::Closed => return Ok(Some(Fact::Closed { full: true })),
                ClientState::Pressured => return Ok(Some(Fact::Pressured)),
            }
            if client.output.is_empty()
                && let Some((revision, direction)) = client.held_preview.take()
            {
                return Ok(Some(Fact::PreviewVertical {
                    revision,
                    direction,
                }));
            }
            if client.held_preview.is_none() && self.replay_frame()? {
                return Ok(None);
            }
        }
        if let Some(client) = self.client.as_mut() {
            // The resource plane, while the switch is on and it changed (ORB-C16).
            let extractor = &mut self.orbit.extractor;
            for resource in client.resources.take_delivered() {
                extractor.delivered(resource);
            }
            if let Some(plane) = extractor.plane(
                client.output.written_serial(),
                client.resources.transferring(),
                client.resources.room(),
                client.resources.retiring(),
            ) {
                return Ok(Some(Fact::Resources {
                    delivered: plane.delivered,
                    idle: plane.idle,
                    capped: plane.capped,
                    due: plane.due,
                }));
            }
        }
        if let Some(fact) = self.negotiate()? {
            return Ok(Some(fact));
        }
        self.closing
            .retain_mut(|(peer, deadline)| !peer.drain() && !deadline.expired());
        if let Some(management) = self.management.as_mut()
            && let Some(event) = management.flush()?
        {
            return Ok(Some(Fact::Management(event)));
        }
        // A text read held for a synchronized update is reported once none
        // is held: the PTY ended it, or Bend's watchdog Release did (ORB-C17),
        // and once any refusal sent meanwhile is written.
        if self.management.as_ref().is_some_and(Management::read_waits)
            && !self.orbit.synchronized(self.bounds.sync_ms)?
        {
            return Ok(self
                .management
                .as_mut()
                .and_then(Management::release_read)
                .map(Fact::Management));
        }
        let pty_events = platform::POLLIN
            | if self.orbit.writes_pending() {
                platform::POLLOUT
            } else {
                0
            };
        let mut sources = Vec::with_capacity(8);
        // Deadlines wait alongside descriptors: the wait polls until the
        // earliest, and each that has passed counts as a ready source.
        let mut timers = Vec::with_capacity(3);
        if let Some(management) = &self.management {
            if let Some(connection) = &management.connection {
                // One request at a time: a request that arrives while a
                // text read waits for a synchronized update, or before the
                // answer is written, is read and declined as in flight;
                // nothing more is read while that refusal waits.
                let events = if connection.writing() {
                    platform::POLLOUT
                } else {
                    0
                } | if connection.reads() {
                    platform::POLLIN
                } else {
                    0
                };
                sources.push((
                    Source::ManagementConnection,
                    Some(connection.stream.as_fd()),
                    events,
                ));
                timers.push((Source::ManagementDeadline, connection.deadline()));
            }
            // A connection waits for Bend's admission before the next is taken.
            if management.incoming.is_none() {
                sources.push((
                    Source::ManagementListener,
                    Some(management.listener.listener.as_fd()),
                    platform::POLLIN,
                ));
            }
        }
        match &self.client {
            Some(client) => {
                sources.push((
                    Source::Client,
                    Some(client.stream.as_fd()),
                    client.wait_events(),
                ));
                if client.half_closed() {
                    if self.probe.deadline().is_none() {
                        self.probe.set(Some(CLIENT_PROBE_MS));
                    }
                    timers.push((Source::ClientProbe, self.probe.deadline()));
                }
            }
            None => self.probe.set(None),
        }
        if self.pty_open {
            sources.push((Source::Pty, Some(self.orbit.master.as_fd()), pty_events));
        }
        timers.push((Source::Hold, self.orbit.hold.deadline()));
        for (peer, deadline) in &self.closing {
            sources.push((
                Source::Closing,
                Some(peer.stream.as_fd()),
                platform::POLLOUT,
            ));
            timers.push((Source::Closing, deadline.deadline()));
        }
        // The observer is read for its close or a message it may not send,
        // and written while its queue holds output.
        if let Some(observer) = &self.observer {
            let events = platform::POLLIN
                | if observer.output.is_empty() {
                    0
                } else {
                    platform::POLLOUT
                };
            sources.push((Source::Observer, Some(observer.stream.as_fd()), events));
        }
        if let Some(peer) = &self.peer {
            sources.push((Source::Peer, Some(peer.stream.as_fd()), platform::POLLIN));
            timers.push((
                Source::PeerDeadline,
                self.peer_deadline.as_ref().and_then(Timer::deadline),
            ));
        }
        // POLLIN drains client input; hang-up, error, or the finish bound ends Orbit's hold.
        if let Some(held) = &self.turned_away {
            let fd = Some(held.stream.as_fd());
            sources.push((Source::TurnedAway, fd, platform::POLLIN));
            timers.push((Source::TurnedAway, held.deadline.deadline()));
        }
        // While a peer negotiates, a later connection is still accepted, for
        // Bend to turn away (ORB-C3).
        if self.crowded.is_none() {
            sources.push((
                Source::Listener,
                Some(self.listener.listener.as_fd()),
                platform::POLLIN,
            ));
        }
        let fds: Vec<_> = sources
            .iter()
            .map(|&(_, fd, events)| (fd, events))
            .collect();
        let armed: Vec<_> = timers
            .into_iter()
            .filter_map(|(source, deadline)| Some((source, deadline?)))
            .collect();
        // The wait also ends in time to check the direct child again.
        let child_poll = Instant::now() + CHILD_POLL;
        let deadline = armed
            .iter()
            .map(|&(_, at)| at)
            .fold(child_poll, Instant::min);
        let deadline = self
            .compression
            .deadline(&self.orbit.terminal, Instant::now())
            .map_or(deadline, |at| deadline.min(at));
        let mut revents = poll_fds(&fds, self.worker.as_deref(), Some(deadline))?;
        let now = Instant::now();
        for &(source, at) in &armed {
            sources.push((source, None, 0));
            revents.push(if now >= at { platform::POLLIN } else { 0 });
        }
        let Some(index) = next_ready(&revents, self.turn) else {
            terminated()?;
            self.compression.step(&mut self.orbit.terminal, now);
            return Ok(None);
        };
        self.turn = index + 1;
        match sources[index].0 {
            Source::ManagementListener => Ok(self
                .management
                .as_mut()
                .ok_or_else(protocol)?
                .accept()?
                .map(Fact::Management)),
            // Writing waits for the next turn's flush; reading takes a request.
            Source::ManagementConnection => {
                let management = self.management.as_mut().ok_or_else(protocol)?;
                if revents[index] & (platform::POLLIN | platform::POLLHUP | platform::POLLERR) == 0
                {
                    return Ok(None);
                }
                let held = self.orbit.synchronized(self.bounds.sync_ms)?;
                let orbit = &self.orbit;
                management.read(|| orbit.foreground(), held)
            }
            Source::ManagementDeadline => Ok(self
                .management
                .as_mut()
                .ok_or_else(protocol)?
                .expire()
                .map(Fact::Management)),
            Source::Client => {
                let client = self.client.as_mut().ok_or_else(protocol)?;
                match client.on_ready(revents[index])? {
                    None => Ok(None),
                    Some(ClientEvent::Request) => self.request(),
                    Some(ClientEvent::Closed { full }) => Ok(Some(Fact::Closed { full })),
                }
            }
            // The next turn writes or drops the refused clients.
            Source::Closing => Ok(None),
            Source::ClientProbe => {
                let client = self.client.as_ref().ok_or_else(protocol)?;
                Ok((self.probe.expired() && client.closed_fully())
                    .then_some(Fact::Closed { full: true }))
            }
            Source::Pty => self.read_pty(),
            Source::Hold => Ok(self.orbit.hold.expired().then_some(Fact::Expired)),
            Source::Observer => Ok(self.flush_observer()),
            Source::Listener => self.accept(),
            // The next turn reads the peer or drops it once its bound passes.
            Source::Peer | Source::PeerDeadline => Ok(None),
            Source::TurnedAway => {
                if !self.turned_away.as_mut().is_some_and(TurnedAway::holds) {
                    self.turned_away = None;
                }
                Ok(None)
            }
        }
    }

    /// Reads the pending peer's first message. A peer that keeps the slot
    /// past Bend's bound, or goes before its first message, is reported
    /// Unsupported, which Bend drops unanswered, so the next connection can
    /// negotiate (ORB-C3).
    fn negotiate(&mut self) -> io::Result<Option<Fact>> {
        let Some(peer) = self.peer.as_mut() else {
            return Ok(None);
        };
        let message = if self.peer_deadline.as_mut().is_some_and(Timer::expired) {
            Some(FirstMessage::Unsupported)
        } else {
            match peer.recv_role() {
                Ok(message) => message,
                // While a client is attached, any failed peer just goes.
                Err(error) if self.client.is_some() || peer_disconnected(&error) => {
                    Some(FirstMessage::Unsupported)
                }
                Err(error) => return Err(error),
            }
        };
        let Some(message) = message else {
            return Ok(None);
        };
        self.peer_deadline = None;
        Ok(Some(self.peer_fact(message)))
    }

    /// Takes the next connection as the negotiating peer, or, while one
    /// negotiates, reports it for Bend's answer.
    fn accept(&mut self) -> io::Result<Option<Fact>> {
        match self.listener.listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                if self.peer.is_some() {
                    self.crowded = Some(stream);
                    return Ok(Some(Fact::Crowded));
                }
                let mut deadline = Timer::default();
                deadline.set(Some(self.bounds.peer_ms));
                self.peer = Some(Peer::new(stream));
                self.peer_deadline = Some(deadline);
                Ok(None)
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Reports a peer's first message. Before an observer request, Bend first
    /// hears whether the current observer has gone or sent a message, so its
    /// slot is current.
    fn peer_fact(&mut self, message: FirstMessage) -> Fact {
        // In a run with management, a Hello comes only from the process the
        // lease holder named, matched now by the peer's credentials and
        // process start (ORB-C3).
        let message = match (&self.management, &self.peer) {
            (Some(management), Some(peer))
                if message == FirstMessage::Hello && !management.admits(&peer.stream) =>
            {
                FirstMessage::Stranger
            }
            _ => message,
        };
        let fact = Fact::Peer(message);
        if message != FirstMessage::ObserveMetadata {
            return fact;
        }
        match self.observer_event() {
            Some(outcome) => {
                self.queued.push_back(fact);
                outcome
            }
            None => fact,
        }
    }

    /// The fact reporting that the observer closed, failed or sent a message,
    /// if it has.
    fn observer_event(&mut self) -> Option<Fact> {
        let observer = self.observer.as_mut()?;
        match observer.observer_input() {
            Ok(ObserverInput::Quiet) => None,
            Ok(ObserverInput::Message) => Some(Fact::ObserverMessage),
            Ok(ObserverInput::Gone) | Err(_) => Some(Fact::ObserverGone),
        }
    }

    /// Writes the observer's queued metadata as its socket takes it; a gone or
    /// failed observer is reported for Bend to drop.
    fn flush_observer(&mut self) -> Option<Fact> {
        if let Some(gone) = self.observer_event() {
            return Some(gone);
        }
        let observer = self.observer.as_mut()?;
        observer.flush_observer().err().map(|_| Fact::ObserverGone)
    }

    /// Queues the observer current metadata at `revision`, `ordered` or
    /// replaceable as Bend decides. A gone, pressured or failed observer is
    /// reported for Bend to drop; the host never drops it itself.
    fn publish_metadata(&mut self, revision: u64, ordered: bool) -> io::Result<()> {
        if self.observer.is_none() {
            return Ok(());
        }
        if let Some(outcome) = self.observer_event() {
            self.queued.push_back(outcome);
            return Ok(());
        }
        let metadata = self.orbit.metadata(revision);
        let observer = self.observer.as_mut().ok_or_else(protocol)?;
        match observer.send_metadata(metadata, ordered) {
            Ok(ObserverSend::Sent) => {}
            Ok(ObserverSend::Pressured) | Err(_) => self.queued.push_back(Fact::ObserverGone),
        }
        Ok(())
    }

    fn observe(&mut self) -> io::Result<()> {
        let mut peer = self.peer.take().ok_or_else(protocol)?;
        loop {
            match peer.send_role(Role::Metadata) {
                Ok(Step::Blocked) => {
                    wait_fd(
                        peer.stream.as_fd(),
                        platform::POLLOUT,
                        self.worker.as_deref(),
                        None,
                    )?;
                    terminated()?;
                }
                Ok(Step::Done) => {
                    peer.output_bound = self.bounds.output_bytes as usize;
                    self.observer = Some(peer);
                    return Ok(());
                }
                Err(_) => {
                    self.queued.push_back(Fact::ObserverGone);
                    return Ok(());
                }
            }
        }
    }

    /// Classifies the client's request; plain input and resizes are applied
    /// before Bend answers.
    fn request(&mut self) -> io::Result<Option<Fact>> {
        self.compression.postpone(Instant::now());
        let client = self.client.as_mut().ok_or_else(protocol)?;
        if let Some(refusal) = &client.refused {
            return Ok(Some(Fact::Refused {
                version: matches!(refusal, Refusal::Version),
            }));
        }
        bench_trace("request", "");
        match client.request.take().ok_or_else(protocol)? {
            ClientMessage::Hello | ClientMessage::ObserveMetadata => Ok(Some(Fact::RoleRepeated)),
            // Once the PTY closes, no request is applied.
            _ if !self.pty_open => Ok(Some(Fact::Applied(Effect::Closed))),
            // Bend compares a request's revision with authority.
            ClientMessage::PreviewVertical {
                frame_revision,
                direction,
            } => {
                let direction = direction.into();
                if client.output.preview_protected() || client.held_preview.is_some() {
                    return Ok(client
                        .held_preview
                        .replace((frame_revision, direction))
                        .map(|(revision, direction)| Fact::PreviewSuperseded {
                            revision,
                            direction,
                        }));
                }
                Ok(Some(Fact::PreviewVertical {
                    revision: frame_revision,
                    direction,
                }))
            }
            ClientMessage::ScrollVertical {
                frame_revision,
                rows,
            } => Ok(Some(Fact::ScrollVertical {
                revision: frame_revision,
                rows: u32::from(rows.cast_unsigned()),
            })),
            ClientMessage::ReturnToLive => Ok(Some(Fact::ReturnToLive)),
            ClientMessage::Mouse(input) if wheel_direction(input.button).is_some() => {
                self.wheel_fact(input).map(Some)
            }
            ClientMessage::Selection(action) => self.selection_fact(action),
            request => Ok(Some(Fact::Applied(self.orbit.apply(request)?))),
        }
    }

    /// A pointer phase becomes Bend's to decide, with every fact either route
    /// needs: the terminal's mouse tracking and Shift for the route, and
    /// whether each route's answer fits. A selection tick is a vertical request
    /// of its own.
    fn selection_fact(&mut self, action: SelectionAction) -> io::Result<Option<Fact>> {
        let kind = match action {
            SelectionAction::Begin { .. } => SelectionKind::Begin,
            SelectionAction::Update { .. } => SelectionKind::Update,
            SelectionAction::Finish { .. } => SelectionKind::Finish,
            SelectionAction::Cancel => SelectionKind::Cancel,
            SelectionAction::Copy => SelectionKind::Copy,
            SelectionAction::Autoscroll {
                direction,
                position,
            } => {
                return self.tick_fact(direction, position).map(Some);
            }
        };
        let orbit = &self.orbit;
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let mut flags = Flags::default();
        let mut routed = Vec::new();
        if orbit.tracking()? {
            flags.tracking = true;
        }
        let bound = client.output_bound;
        if client.output.can_push_result_frame(bound) {
            flags.result_frame_room = true;
        }
        let revision = match action {
            SelectionAction::Begin { frame_revision, .. } => frame_revision,
            _ => 0,
        };
        if let SelectionAction::Begin { modifiers, .. }
        | SelectionAction::Update { modifiers, .. }
        | SelectionAction::Finish { modifiers, .. } = action
        {
            if modifiers.contains(Modifiers::SHIFT) {
                flags.shift = true;
            }
            if orbit.outside(action) {
                flags.outside = true;
            }
            let finishing = kind == SelectionKind::Finish;
            if client.output.can_push_host_selection(bound, finishing) {
                flags.host_room = true;
            }
            // Any revision sizes the answer: it crosses as eight bytes.
            let response = if finishing {
                ServerMessage::SelectionFinished { frame_revision: 0 }
            } else {
                ServerMessage::Accepted
            };
            if client.output.can_push_ordered(&response, bound)? {
                flags.terminal_room = true;
            }
            routed = orbit.pointer_input(action)?;
            if !orbit.writes.fits(routed.len()) {
                flags.pty_full = true;
            }
        }
        client.selection = Some(PendingSelection {
            action,
            flags,
            routed,
        });
        Ok(Some(Fact::Selection { kind, revision }))
    }

    /// A selection tick, with whether it may run.
    fn tick_fact(
        &mut self,
        direction: VerticalDirection,
        position: SelectionPosition,
    ) -> io::Result<Fact> {
        Ok(Fact::Tick {
            state: self.orbit.tick_state(direction, position)?,
            direction: direction.into(),
            x: position.x.to_bits(),
            y: position.y.to_bits(),
        })
    }

    /// Carries out Bend's host phase and reports how it went.
    fn select_host(&mut self) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let selection = client.selection.take().ok_or_else(protocol)?;
        let fact = match self.orbit.select_host(selection.action) {
            None => Fact::Selected {
                outcome: Selected::Failed,
                presented: false,
            },
            Some(presented) => {
                client.output.supersede_frames();
                let outcome = match selection.action {
                    SelectionAction::Begin { .. } => Selected::Began,
                    SelectionAction::Finish { .. } => Selected::Finished,
                    _ => Selected::Applied,
                };
                Fact::Selected { outcome, presented }
            }
        };
        self.queued.push_front(fact);
        Ok(())
    }

    /// Carries out Bend's terminal phase: the pointer input goes to the PTY.
    fn select_terminal(&mut self) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let selection = client.selection.take().ok_or_else(protocol)?;
        if !self.orbit.writes.push(&selection.routed) {
            return Err(protocol());
        }
        self.orbit.flush_writes()
    }

    /// Sends the frozen copy: the selection clipboard's after a finished host
    /// sequence, the standard clipboard's for Copy.
    fn send_copied(&mut self, selection: bool) -> io::Result<()> {
        let text = self.orbit.pointer.copied.clone();
        let location = if selection {
            ClipboardLocation::Selection
        } else {
            ClipboardLocation::Standard
        };
        self.send(move |_| Ok(ServerMessage::CopiedText { location, text }))
    }

    /// Refuses the observer's message with Failure(Protocol) and closes it
    /// once that is written, within the finish bound; its slot is free at once.
    fn refuse_observer(&mut self) -> io::Result<()> {
        let mut observer = self.observer.take().ok_or_else(protocol)?;
        observer.refuse_observer()?;
        self.close_after_flush(observer);
        Ok(())
    }

    /// Keeps writing a refused peer's queued output for at most the finish
    /// bound before its socket closes.
    fn close_after_flush(&mut self, mut peer: Peer) {
        if !peer.drain() {
            let mut deadline = Timer::default();
            deadline.set(Some(self.bounds.finish_ms));
            self.closing.push((peer, deadline));
        }
    }

    /// A physical vertical wheel becomes Bend's to decide, with the state of
    /// the input it would send the terminal.
    fn wheel_fact(&mut self, input: session::MouseEvent) -> io::Result<Fact> {
        let direction = wheel_direction(input.button).ok_or_else(protocol)?;
        let routed = self.orbit.routed_wheel(input, direction)?;
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let outcome = ServerMessage::WheelOutcome(WheelOutcome::TerminalRouted);
        let state = if routed.is_empty() {
            WheelInput::Empty
        } else if !client
            .output
            .can_push_ordered(&outcome, client.output_bound)?
        {
            WheelInput::NoOutcomeRoom
        } else if !self.orbit.writes.fits(routed.len()) {
            WheelInput::PtyFull
        } else {
            WheelInput::Fits
        };
        client.wheel = Some(Wheel { direction, routed });
        Ok(Fact::Wheel(state))
    }

    /// Carries out Bend's wheel answer: the routed input and TerminalRouted,
    /// or a one-row viewport move with its frame at `revision`.
    fn send_wheel(&mut self, routed: bool, revision: u64) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let wheel = client.wheel.take().ok_or_else(protocol)?;
        let orbit = &mut self.orbit;
        if routed {
            if !orbit.writes.push(&wheel.routed) {
                return Err(protocol());
            }
            orbit.flush_writes()?;
            client.send_server(|| Ok(ServerMessage::WheelOutcome(WheelOutcome::TerminalRouted)))
        } else {
            // The viewport moves even for a client found lost meanwhile, since
            // Bend advanced the revision for the move.
            let outcome = orbit.wheel(wheel.direction, revision)?;
            self.send(|_| Ok(outcome))
        }
    }

    /// Carries out Bend's answer to a preview in this direction.
    fn send_preview(
        &mut self,
        direction: Direction,
        routed: bool,
        revision: u64,
    ) -> io::Result<()> {
        let deferred = self
            .client
            .as_ref()
            .and_then(|client| client.deferred_frame);
        if deferred == Some(revision) && !self.orbit.synchronized(self.bounds.sync_ms)? {
            self.send_frame(revision)?;
        }
        let direction = direction.into();
        self.send(|orbit| {
            let outcome = if routed {
                PreviewOutcome::TerminalRouted
            } else {
                viewport_preview(&orbit.terminal, &orbit.extractor, direction)?
            };
            Ok(ServerMessage::VerticalPreview(VerticalPreview {
                frame_revision: revision,
                direction,
                outcome,
            }))
        })
    }

    /// Carries out Bend's answer to a scroll of these rows (fact ScrollVertical).
    fn send_scroll(&mut self, rows: u32, routed: bool, revision: u64) -> io::Result<()> {
        let rows = u16::try_from(rows).map_err(|_| protocol())?.cast_signed();
        if routed {
            self.send(|_| {
                Ok(ServerMessage::ScrollOutcome(ScrollOutcome::TerminalOwned {
                    requested_rows: rows,
                }))
            })
        } else {
            let outcome = self.orbit.scroll(rows, revision)?;
            self.send(|_| Ok(outcome))
        }
    }

    /// Carries out Bend's selection tick, with its frame at `revision`.
    fn send_tick(
        &mut self,
        direction: VerticalDirection,
        position: SelectionPosition,
        revision: u64,
    ) -> io::Result<()> {
        self.client.as_ref().ok_or_else(protocol)?;
        let fact = match self.orbit.tick(direction, position, revision)? {
            Some((outcome, presented)) => {
                self.send(|_| Ok(outcome))?;
                Fact::Selected {
                    outcome: Selected::Ticked,
                    presented,
                }
            }
            None => Fact::Selected {
                outcome: Selected::Failed,
                presented: false,
            },
        };
        self.queued.push_front(fact);
        Ok(())
    }

    /// Queues a message for the client. A frame-bearing one carries the
    /// serial of the extraction that built it, the last one, and once it is
    /// queued its pending references become the resources Orbit may start
    /// (ORB-C16).
    fn send(
        &mut self,
        message: impl FnOnce(&mut Orbit) -> io::Result<ServerMessage>,
    ) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let orbit = &mut self.orbit;
        let mut history_read = false;
        let frame = client.send_serial(orbit.pointer.held, || {
            let message = message(orbit)?;
            history_read = matches!(
                &message,
                ServerMessage::VerticalPreview(_)
                    | ServerMessage::ScrollOutcome(_)
                    | ServerMessage::WheelOutcome(_)
                    | ServerMessage::CopiedText { .. }
            );
            Ok((message, orbit.extractor.serial()))
        })?;
        if frame {
            client.deferred_frame = None;
            orbit.extractor.queued();
        }
        // Deferred history reads can restore pages without changing the token.
        if history_read {
            self.compression.postpone(Instant::now());
        }
        Ok(())
    }

    fn send_frame(&mut self, revision: u64) -> io::Result<()> {
        self.send(|orbit| Ok(ServerMessage::Frame(Box::new(orbit.frame(revision)?))))
    }

    fn replay_frame(&mut self) -> io::Result<bool> {
        if let Some(client) = self.client.as_ref()
            && let Some(revision) = client.deferred_frame
            && !client.output.preview_protected()
            && client.output.can_push_frame(client.output_bound)
            && !self.orbit.synchronized(self.bounds.sync_ms)?
        {
            self.send_frame(revision)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Carries out Bend's `Transfer` with `start`: the lowest-numbered
    /// candidate whose pixels storage still holds is copied, announced and
    /// queued in chunks as the resource lane's bound allows.
    fn start_resource(&mut self) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        // Bend starts only while the resource queue has room.
        if !client.resources.room() {
            return Err(protocol());
        }
        let retiring = client.resources.retiring();
        if let Some((announce, pixels)) =
            self.orbit.extractor.start(&self.orbit.terminal, retiring)?
        {
            client.start_resource(announce, pixels)?;
        }
        Ok(())
    }

    /// Carries out Bend's `Transfer` with `retire`: one retirement for each
    /// resource gone from its screen's storage before a frame that has been
    /// written, unless its chunks are still being queued.
    fn retire_resources(&mut self) -> io::Result<()> {
        let client = self.client.as_mut().ok_or_else(protocol)?;
        let retired = self.orbit.extractor.retire(
            client.output.written_serial(),
            client.resources.transferring(),
        );
        client.retire_resources(&retired)
    }

    /// Sends the PTY turn's clipboard writes in order, each as one ordered
    /// message that no later frame replaces. A write the client's queue cannot
    /// take ends the attachment through the next wait's pressure fact.
    fn send_clipboard(&mut self) -> io::Result<()> {
        let writes = std::mem::take(&mut self.orbit.clipboard.borrow_mut().writes);
        for (location, text) in writes {
            self.send(move |_| Ok(ServerMessage::ClipboardWrite { location, text }))?;
        }
        Ok(())
    }

    /// Carries out Bend's decisions on `fact` in order, queueing the facts
    /// they produce.
    fn carry_out(&mut self, fact: Fact, decisions: &[Decision]) -> io::Result<()> {
        let ordinary_frame = matches!(
            fact,
            Fact::Output { .. }
                | Fact::Expired
                | Fact::Resources { .. }
                | Fact::PtyClosed
                | Fact::ChildExited { .. }
                | Fact::Applied(Effect::Resize | Effect::Key)
        );
        for &decision in decisions {
            match decision {
                // Bend sends its bounds only before the first fact.
                Decision::Bounds { .. } => return Err(protocol()),
                Decision::Attach => self.attach()?,
                Decision::Frame { revision } => {
                    bench_trace("frame", revision);
                    if ordinary_frame
                        && let Some(client) = self.client.as_mut()
                        && (client.output.preview_protected() || client.held_preview.is_some())
                    {
                        client.deferred_frame = Some(revision);
                    } else {
                        self.send_frame(revision)?;
                    }
                }
                Decision::Accepted => self.send(|_| Ok(ServerMessage::Accepted))?,
                Decision::Clipboard => self.send_clipboard()?,
                Decision::Capture { on } => self.orbit.capture_clipboard(on),
                Decision::StatusLifetime { edge, marks } => self.orbit.apply_status(edge, marks),
                Decision::Detach => self.client = None,
                Decision::Dismiss => {
                    if let Some(client) = self.client.take() {
                        self.close_after_flush(client);
                    }
                }
                Decision::Reject(reason) => {
                    self.send(move |_| Ok(ServerMessage::Failure(reason.failure(fact))))?;
                    // A rejected wheel or pointer phase is answered and gone.
                    if reason != Reason::PreviewSuperseded
                        && let Some(client) = self.client.as_mut()
                    {
                        client.wheel = None;
                        client.selection = None;
                    }
                }
                Decision::Release => {
                    self.orbit.release()?;
                }
                Decision::Bottom => self.orbit.bottom()?,
                Decision::WheelAnswer { routed, revision } => self.send_wheel(routed, revision)?,
                Decision::SelectHost => self.select_host()?,
                Decision::SelectTerminal => self.select_terminal()?,
                Decision::Unselect { .. } => self.orbit.pointer.clear(&self.orbit.terminal)?,
                Decision::SelectionFinished { revision } => self.send(move |_| {
                    Ok(ServerMessage::SelectionFinished {
                        frame_revision: revision,
                    })
                })?,
                Decision::Copied { selection } => self.send_copied(selection)?,
                Decision::PreviewAnswer {
                    direction,
                    routed,
                    revision,
                } => self.send_preview(direction, routed, revision)?,
                Decision::ScrollAnswer {
                    rows,
                    routed,
                    revision,
                } => self.send_scroll(rows, routed, revision)?,
                Decision::LiveAnswer { revision } => {
                    let outcome = self.orbit.return_to_live(revision)?;
                    self.send(|_| Ok(outcome))?
                }
                Decision::TickAnswer {
                    direction,
                    x,
                    y,
                    revision,
                } => self.send_tick(direction.into(), position(x, y), revision)?,
                Decision::Retick { direction, x, y } => {
                    let fact = self.tick_fact(direction.into(), position(x, y))?;
                    self.queued.push_front(fact);
                }
                Decision::RefuseRequest => {
                    let client = self.client.as_mut().ok_or_else(protocol)?;
                    client.answer_refused()?;
                }
                Decision::Observing => self.observe()?,
                Decision::ManageAdmit => self.managed()?.admit()?,
                Decision::ManageBusy => self.managed()?.busy()?,
                Decision::ManageLease => self.managed()?.lease()?,
                Decision::ManageStatus => self.managed()?.status()?,
                Decision::ManageProgramStatus => {
                    let group = self.orbit.foreground_group();
                    let background_root = (self.orbit.status.has_records()
                        && self.orbit.child.is_some())
                    .then_some(self.orbit.foreground_pid as _);
                    let census = platform::program_processes(group, background_root);
                    let mut status = self.orbit.status.reply(
                        title_and_directory(&self.orbit.terminal).0,
                        Instant::now(),
                        census,
                    );
                    status.foreground = self.orbit.foreground_of(group).into();
                    self.managed()?.program_status(status)?
                }
                Decision::ManageRefuse => self.managed()?.refuse()?,
                Decision::ManageRead { revision } => {
                    match self.managed()?.take_read().ok_or_else(protocol)? {
                        TextRead::Visible => {
                            let visible = visible::read(&self.orbit.terminal, revision);
                            self.managed()?.visible(visible)?
                        }
                        TextRead::History => {
                            let history = history::read(&self.orbit.terminal, revision);
                            // Formatter reads can restore pages without changing the token.
                            self.compression.postpone(Instant::now());
                            self.managed()?.history(history)?
                        }
                    }
                }
                Decision::ManageInput => {
                    let (input, quiet_ms) = self.managed()?.take_input().ok_or_else(protocol)?;
                    // A closed PTY takes no input.
                    let outcome = if self.pty_open {
                        self.orbit.lease_input(input, quiet_ms)?
                    } else {
                        Err(LeaseRefusal::Closed)
                    };
                    self.compression.postpone(Instant::now());
                    self.managed()?.input(outcome)?
                }
                Decision::ManageAllow => self.managed()?.allow()?,
                Decision::ManageDecline => self.managed()?.decline()?,
                Decision::ManageRejectIdentity => {
                    self.managed()?.reject(ManagementFailure::InvalidIdentity)?
                }
                Decision::ManageReject => {
                    self.managed()?.reject(ManagementFailure::InvalidRequest)?
                }
                Decision::ManageStop => {
                    let (o, f) = (&mut self.orbit, &mut self.stop_failed);
                    let fact = stop_explicitly_with(o, f, Orbit::try_reap, contain_orbit)?;
                    self.queued.push_back(fact);
                }
                Decision::Metadata { revision, ordered } => {
                    self.publish_metadata(revision, ordered)?
                }
                Decision::DropObserver => self.observer = None,
                Decision::RefuseObserver => self.refuse_observer()?,
                Decision::Busy => self.answer_peer(Peer::reject_busy)?,
                Decision::TurnAway => {
                    let crowded = self.crowded.take().ok_or_else(protocol)?;
                    self.turned_away = Some(TurnedAway::new(crowded, self.bounds.finish_ms));
                }
                Decision::Refuse => self.answer_peer(Peer::refuse_peer)?,
                Decision::Drop => self.peer = None,
                Decision::Reap => {
                    let fact = self.reap()?;
                    self.queued.push_back(fact);
                }
                Decision::Transfer { start, retire } => {
                    if retire {
                        self.retire_resources()?;
                    }
                    if start {
                        self.start_resource()?;
                    }
                }
                Decision::Finish { status, explicit } => {
                    self.exit(status, explicit)?;
                    // An explicit stop succeeds once the child is reaped.
                    self.exit_code = Some(if explicit { 0 } else { status });
                    self.queued.push_back(Fact::Finished);
                }
            }
        }
        Ok(())
    }

    fn managed(&mut self) -> io::Result<&mut Management> {
        self.management.as_mut().ok_or_else(protocol)
    }

    fn answer_peer(&mut self, answer: fn(Peer) -> io::Result<()>) -> io::Result<()> {
        answer(self.peer.take().ok_or_else(protocol)?)
    }

    fn attach(&mut self) -> io::Result<()> {
        let mut client = self.peer.take().ok_or_else(protocol)?;
        client.output_bound = self.bounds.output_bytes as usize;
        client.resources.bound = self.bounds.resource_bytes as usize;
        while client.send_role(Role::Interactive)? == Step::Blocked {
            wait_fd(
                client.stream.as_fd(),
                platform::POLLOUT,
                self.worker.as_deref(),
                None,
            )?;
            terminated()?;
        }
        self.orbit.extractor.attach();
        self.client = Some(client);
        Ok(())
    }

    /// Waits up to two seconds for the child, ending early on a termination
    /// signal, while draining PTY output so macOS shells can finish exiting.
    fn reap(&mut self) -> io::Result<Fact> {
        let end = Instant::now() + REAP_DEADLINE;
        let more = |o: &mut Orbit| {
            terminated()?;
            if Instant::now() >= end {
                return Ok(false);
            }
            drain_pause(o);
            Ok(true)
        };
        let (o, f) = (&mut self.orbit, &mut self.stop_failed);
        reap_stop_with(o, f, Orbit::try_reap, more)
    }

    /// Gives the client, then a live observer, Bend's finish bound each to
    /// take its output and Exited; closes every peer, and removes the socket
    /// pathname.
    fn exit(&mut self, status: u32, explicit: bool) -> io::Result<()> {
        let status = i32::try_from(status).map_err(|_| protocol())?;
        // After a management stop the client closes without Exited.
        if explicit {
            self.client = None;
        }
        let deadline = Instant::now() + Duration::from_millis(self.bounds.finish_ms.into());
        // A held request has no Bend turn left when the run finishes.
        while let Some(client) = self.client.as_mut() {
            if client.deferred_frame.is_none()
                || self.orbit.synchronized(self.bounds.sync_ms)?
                || client.prepare_wait()? != ClientState::Open
            {
                break;
            }
            if self.replay_frame()? || Instant::now() >= deadline {
                break;
            }
            if let Some(client) = self.client.as_ref() {
                wait_fd(
                    client.stream.as_fd(),
                    platform::POLLOUT,
                    self.worker.as_deref(),
                    Some(deadline),
                )?;
            }
        }
        if let Some(mut client) = self.client.take() {
            while client.send_exited(status)? == Step::Blocked {
                if Instant::now() >= deadline {
                    break;
                }
                wait_fd(
                    client.stream.as_fd(),
                    platform::POLLOUT,
                    self.worker.as_deref(),
                    Some(deadline),
                )?;
            }
        }
        self.finish_observer(status);
        // An unnegotiated peer is closed without an exit event.
        self.peer = None;
        let reason = if explicit {
            TerminationReason::ExplicitStop
        } else {
            TerminationReason::NaturalExit
        };
        self.finish_management(reason)?;
        self.listener.unlink_owned()?;
        Ok(())
    }

    /// Queues Exited behind a live observer's output and writes the queue for
    /// at most the finish bound, then closes the observer. The wait watches
    /// only the observer, so it also serves the stop after a termination
    /// signal, whose pipe stays readable.
    fn finish_observer(&mut self, code: i32) {
        let Some(mut observer) = self.observer.take() else {
            return;
        };
        if !matches!(observer.observer_input(), Ok(ObserverInput::Quiet))
            || observer.send_observer_exited(code).is_err()
        {
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(self.bounds.finish_ms.into());
        while !observer.output.is_empty() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let timeout = i32::try_from(left.as_millis().max(1)).unwrap_or(i32::MAX);
            let _ = platform::poll(
                [(Some(observer.stream.as_fd()), platform::POLLOUT)],
                timeout,
            );
            if observer.flush_observer().is_err() {
                return;
            }
        }
    }

    /// Replaces a managed run's live record with its tombstone, answers an
    /// explicit stop's lease with it, then closes the management socket; the
    /// record stays.
    fn finish_management(&mut self, reason: TerminationReason) -> io::Result<()> {
        if let (Some(owner), Some(status)) = (self.management.as_mut(), self.orbit.exit_status()) {
            let tombstone = owner.finish(reason, status)?;
            if reason == TerminationReason::ExplicitStop {
                owner.reply_stopped(tombstone);
            }
        }
        self.management = None;
        Ok(())
    }
}

/// ORB-C12 shutdown allows 500 ms after SIGHUP and `REAP_DEADLINE` after escalation.
/// A job-parent group EPERM retries the owned PID. A retry error fails containment.
fn contain_orbit(orbit: &mut Orbit) -> io::Result<bool> {
    let pid = orbit.pid as platform::pid_t;
    let job_parent = orbit.foreground_pid != orbit.pid;
    let reap = |o: &mut Orbit, budget: Duration| {
        if budget.is_zero() {
            return Ok(o.try_reap()?.is_some());
        }
        let end = Instant::now() + budget;
        poll_reap_with(o, Orbit::try_reap, || Instant::now() < end, drain_pause)
    };
    let send = |o: &Orbit, s| {
        let sig = if job_parent && s == platform::Signal::KILL {
            platform::Signal::USR1
        } else {
            s
        };
        let wake = |p, sig| {
            // Job-parent mode retries the PID when Darwin refuses a zombie-only group.
            signal_initial_child(p, sig, job_parent)?;
            if job_parent {
                signal_initial_child(p, platform::Signal::CONT, job_parent)?;
            }
            Ok(())
        };
        let fg = |g, _| signal_group(g, s);
        signal_targets(pid, o.foreground_group(), sig, wake, fg)
    };
    contain_with(orbit, reap, send)
}

/// Carries out Bend's management stop under ORB-C12 and latches `stop_failed` on error.
fn stop_explicitly_with<T>(
    state: &mut T,
    stop_failed: &mut bool,
    mut try_reap: impl FnMut(&mut T) -> io::Result<Option<u32>>,
    contain: impl FnOnce(&mut T) -> io::Result<bool>,
) -> io::Result<Fact> {
    (|| {
        if let Some(status) = try_reap(state)? {
            return Ok(Fact::ExitedBeforeStop { status });
        }
        if !contain(state)? {
            return Ok(Fact::NotReaped);
        }
        let status = try_reap(state)?.ok_or_else(protocol)?;
        Ok(Fact::Reaped { status })
    })()
    .inspect_err(|_| *stop_failed = true)
}

fn drain_pause(orbit: &mut Orbit) {
    orbit.discard_shutdown_output();
    thread::sleep(Duration::from_millis(10));
}

fn reap_stop_with<T>(
    state: &mut T,
    stop_failed: &mut bool,
    mut try_reap: impl FnMut(&mut T) -> io::Result<Option<u32>>,
    mut wait_more: impl FnMut(&mut T) -> io::Result<bool>,
) -> io::Result<Fact> {
    loop {
        if let Some(status) = try_reap(state).inspect_err(|_| *stop_failed = true)? {
            return Ok(Fact::Reaped { status });
        }
        if !wait_more(state)? {
            return Ok(Fact::NotReaped);
        }
    }
}

fn poll_reap_with<T>(
    state: &mut T,
    mut try_reap: impl FnMut(&mut T) -> io::Result<Option<u32>>,
    mut before_deadline: impl FnMut() -> bool,
    mut pause: impl FnMut(&mut T),
) -> io::Result<bool> {
    while before_deadline() {
        if try_reap(state)?.is_some() {
            return Ok(true);
        }
        pause(state);
    }
    Ok(false)
}

/// Polls up to `budget`, kills the worker, runs `close`, and polls 500 ms if kill succeeded;
/// each poll ends at a deadline on the monotonic `now`, checked after every probe.
fn reap_worker_with<W>(
    w: &mut W,
    budget: Option<Duration>,
    mut try_wait: impl FnMut(&mut W) -> io::Result<Option<ExitStatus>>,
    mut now: impl FnMut() -> Duration,
    mut pause: impl FnMut(),
    close: impl FnOnce(),
    kill: impl FnOnce(&mut W) -> io::Result<()>,
) -> io::Result<Option<ExitStatus>> {
    let mut poll = |w: &mut W, limit| -> io::Result<Option<ExitStatus>> {
        let end = now() + limit;
        loop {
            match try_wait(w)? {
                None if now() < end => pause(),
                done => return Ok(done),
            }
        }
    };
    let died = budget.map(|b| poll(w, b)).transpose()?.flatten();
    if died.is_none() {
        let killed = kill(w);
        close();
        if killed.is_ok() {
            let _ = poll(w, Duration::from_millis(500));
        }
    }
    Ok(died)
}

fn signal_targets(
    pid: platform::pid_t,
    fg: Option<platform::pid_t>,
    sig: platform::Signal,
    child: impl FnOnce(platform::pid_t, platform::Signal) -> io::Result<()>,
    group: impl FnOnce(platform::pid_t, platform::Signal) -> io::Result<()>,
) -> (io::Result<()>, io::Result<()>) {
    let first = child(pid, sig);
    // ORB-C12: a distinct foreground group Orbit cannot signal (EPERM) is benign.
    let second = match fg.filter(|&g| g != pid).map(|g| group(g, sig)) {
        Some(Err(err)) if err.raw_os_error() != Some(libc::EPERM) => Err(err),
        _ => Ok(()),
    };
    (first, second)
}

fn contain_with<T>(
    state: &mut T,
    mut reaped_by: impl FnMut(&mut T, Duration) -> io::Result<bool>,
    mut hang_up: impl FnMut(&T, platform::Signal) -> (io::Result<()>, io::Result<()>),
) -> io::Result<bool> {
    if reaped_by(state, Duration::ZERO)? {
        return Ok(true);
    }
    let (hup_child, hup_fg) = hang_up(state, platform::Signal::HUP);
    if hup_child.is_ok() && reaped_by(state, Duration::from_millis(500))? {
        hup_fg?;
        return Ok(true);
    }
    let (kill_child, kill_fg) = hang_up(state, platform::Signal::KILL);
    let reaped = reaped_by(state, REAP_DEADLINE)?;
    hup_child.and(hup_fg).and(kill_child).and(kill_fg)?;
    Ok(reaped)
}

fn finish_error(
    error: io::Error,
    stop_failed: bool,
    (run, mut stderr): (&str, impl Write),
    contained: io::Result<bool>,
    number: i32,
    finish_host: impl FnOnce() -> io::Result<()>,
    reap_worker: impl FnOnce() -> io::Result<Option<ExitStatus>>,
) -> io::Result<u32> {
    let fail = |op, e: io::Error| io::Error::new(e.kind(), format!("{op} failed: {e}; {run}"));
    let contained = contained.map_err(|e| {
        let e = fail("shutdown containment", e);
        if number != 0 && error.kind() == io::ErrorKind::Interrupted {
            return e;
        }
        io::Error::new(e.kind(), format!("{e}; the host saw: {error}"))
    });
    let clean = !stop_failed && matches!(contained, Ok(true));
    let recorded = (number != 0 && clean).then(finish_host).unwrap_or(Ok(()));
    let died = reap_worker().map_err(|e| fail("worker cleanup", e))?;
    if number != 0 {
        recorded.map_err(|e| fail("the stop's tombstone", e))?;
        if stop_failed {
            return Err(fail("management stop", error));
        }
        let reaped = contained?;
        if error.kind() != io::ErrorKind::Interrupted {
            let _ = writeln!(
                stderr,
                "orbit: signal {number}; the host saw: {error}; {run}"
            );
        }
        return Ok(if reaped { 0 } else { 128 + number as u32 });
    }
    match died {
        Some(status) if clean || !status.success() => {
            let _ = writeln!(
                stderr,
                "orbit: worker ended ({status}); the host saw: {error}; {run}"
            );
            Ok(status_code(status))
        }
        _ if stop_failed => Err(fail("management stop", error)),
        _ => contained.and(Err(error)),
    }
}

/// Names a run in a diagnostic line: a managed run's Session and run IDs, or
/// else its socket pathname, escaped so the line stays one line.
fn run_name(serve: &Serve) -> String {
    match &serve.management {
        Some(launch) => format!(
            "session {}, run {}",
            launch.session_id.escape_debug(),
            launch.run_id.escape_debug()
        ),
        None => format!(
            "socket {}",
            serve.socket.display().to_string().escape_debug()
        ),
    }
}

fn startup_stage<T>(
    run: &str,
    stage: &str,
    event: &str,
    work: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let start = Instant::now();
    let result = work();
    report_startup_stage(
        run,
        stage,
        start.elapsed(),
        result.is_ok() && bench_tracing(),
        io::stderr(),
        || bench_trace(event, ""),
    );
    result
}

fn report_startup_stage(
    run: &str,
    stage: &str,
    elapsed: Duration,
    tracing: bool,
    mut log: impl Write,
    trace: impl FnOnce(),
) {
    if tracing {
        trace();
    } else if elapsed > SLOW_STARTUP_STAGE {
        let _ = writeln!(
            log,
            "orbit: slow startup stage {stage} took {} ms for {run}",
            elapsed.as_millis()
        );
    }
}

fn reap_worker(
    w: &mut Child,
    budget: Option<Duration>,
    close: impl FnOnce(),
) -> io::Result<Option<ExitStatus>> {
    let (start, pause) = (Instant::now(), || thread::sleep(Duration::from_millis(10)));
    let now = || start.elapsed();
    reap_worker_with(w, budget, Child::try_wait, now, pause, close, Child::kill)
}

/// Serves one session from Orbit's command line and returns the
/// process exit status: the child's exit code after a natural exit, 0 after an
/// orderly stop on a termination signal that reaped the child or came before
/// it started, or a dead worker's status.
pub fn run(worker: &Path, arguments: &[OsString]) -> io::Result<u32> {
    let _trace = BenchTrace::start();
    let serve = cli::parse(arguments)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let run = run_name(&serve);
    platform::clear_termination();
    platform::on_termination()?;
    bench_trace("worker_spawn_start", "");
    let mut bend = startup_stage(&run, "Bend spawn", "worker_spawned", || {
        Bend::spawn(worker, &WORKER_ARGUMENTS)
    })?;
    let opened = startup_stage(&run, "bounds", "worker_bounds", || bend.bounds())
        .and_then(|bounds| Host::open(bounds, serve, &run));
    let mut host = match opened {
        Ok(host) => host,
        Err(error) => {
            let _ = reap_worker(&mut bend.worker, None, || drop(bend.facts));
            // Before the child starts, a termination signal leaves nothing to stop.
            if platform::termination_signal() != 0 {
                return Ok(0);
            }
            return Err(error);
        }
    };
    host.worker = Some(Rc::clone(&bend.decisions));
    match host.serve(&mut bend) {
        Ok(()) => {
            // Normal exit closes the fact pipe before the bounded wait, unlike the kill-first paths.
            drop(bend.facts);
            match reap_worker(&mut bend.worker, Some(REAP_DEADLINE), || {})? {
                Some(status) if status.success() => host.exit_code.ok_or_else(protocol),
                Some(status) => Ok(status_code(status)),
                None => Err(errno(libc::ETIMEDOUT)),
            }
        }
        // A failed host, a terminated host, or a dead or stalled worker:
        // contain the child and remove the socket pathname before exiting.
        Err(error) => {
            let (sf, contained) = (host.stop_failed, contain_orbit(&mut host.orbit));
            let number = platform::termination_signal();
            // Stalled workers skip the initial poll so kill status never replaces the stall error.
            let poll =
                (error.kind() != io::ErrorKind::TimedOut).then_some(Duration::from_millis(500));
            let finish_host = move || {
                if let Ok(Some(code)) = host.orbit.try_reap() {
                    host.finish_observer(code as i32);
                }
                host.finish_management(TerminationReason::ExplicitStop)
            };
            let reap = || reap_worker(&mut bend.worker, poll, || drop(bend.facts));
            let output = (run.as_str(), io::stderr());
            finish_error(error, sf, output, contained, number, finish_host, reap)
        }
    }
}

/// The interactive client's output bound that this build's worker sends, for
/// tests of the mechanisms it bounds.
#[cfg(test)]
pub(crate) fn built_worker_output_bound() -> usize {
    let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
    let mut bend = Bend::spawn(Path::new(env!("ORBIT_BUILT_WORKER")), &WORKER_ARGUMENTS).unwrap();
    let bounds = bend.bounds();
    bend.worker.kill().unwrap();
    bend.worker.wait().unwrap();
    bounds.unwrap().output_bytes as usize
}

/// Opt-in diagnostics; blocking delivery waits a bounded time, then drops; never disk writes.
// The Venus and Runtime copies mirror this format at their own ownership boundaries.
#[doc(hidden)]
pub fn bench_trace(stage: &str, detail: impl std::fmt::Display) {
    if !bench_tracing() {
        return;
    }
    use std::sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    };
    static SOCKET: OnceLock<Option<(std::os::unix::net::UnixDatagram, bool)>> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static LOST: AtomicU64 = AtomicU64::new(0);
    #[cfg(target_os = "macos")]
    static DROP_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let socket = SOCKET.get_or_init(|| {
        let path = std::env::var_os("EON_BENCH_TRACE")?;
        let socket = std::os::unix::net::UnixDatagram::unbound().ok()?;
        let blocking = std::env::var("EON_BENCH_TRACE_BLOCKING").as_deref() == Ok("1");
        socket
            .set_nonblocking(cfg!(target_os = "macos") || !blocking)
            .ok()?;
        socket
            .set_write_timeout(blocking.then_some(Duration::from_secs(1)))
            .ok()?;
        socket.connect(path).ok()?;
        Some((socket, blocking))
    });
    #[cfg_attr(
        not(target_os = "macos"),
        allow(
            unused_variables,
            reason = "Darwin needs the saved socket blocking mode"
        )
    )]
    let Some((socket, blocking)) = socket else {
        return;
    };
    let time = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    let nanos = time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64;
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let packet = format!(
        "orbit\t{}\t{sequence}\t{nanos}\t{}\t{stage}\t{detail}",
        std::process::id(),
        LOST.load(Ordering::Relaxed)
    );
    // Linux: at most four attempts in total (the send plus up to three interrupt retries, as in
    // the Runtime copy), each bounded at 1 s, so one record waits at most about 4 s.
    let sent = packet.len() <= 4096
        && (0..4).find_map(|_| {
            #[cfg(target_os = "macos")]
            if *blocking {
                return Some(
                    platform::send_bench_trace(
                        || socket.send(packet.as_bytes()),
                        Duration::from_secs(60),
                        &DROP_MODE,
                    )
                    .is_ok(),
                );
            }
            match socket.send(packet.as_bytes()) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => None,
                result => Some(result.is_ok()),
            }
        }) == Some(true);
    if !sent {
        // Linux: later records drop and count. Darwin sets DROP_MODE in send_bench_trace
        // when its 60 s retry timeout expires.
        let _ = socket.set_nonblocking(true);
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}

/// The final event lets the benchmark reject incomplete diagnostics.
#[doc(hidden)]
pub struct BenchTrace;
impl BenchTrace {
    #[doc(hidden)]
    pub fn start() -> Self {
        bench_trace("start", "");
        Self
    }
}
impl Drop for BenchTrace {
    fn drop(&mut self) {
        bench_trace("end", "");
    }
}

#[doc(hidden)]
pub fn bench_tracing() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("EON_BENCH_TRACE").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boundary::{
        FirstMessage, Foreground, ManagementEvent, Selected, SelectionKind, TickState,
    };
    use crate::test_support::{FORK_AND_SOCKET_TEST, TestDir};

    #[test]
    fn startup_stage_diagnostics_are_slow_only_and_exclusive_with_trace() {
        let run = "session terminal-7, run run-1";
        for (elapsed, tracing, expected_log) in [
            (999, false, ""),
            (1000, false, ""),
            (
                1250,
                false,
                "orbit: slow startup stage bounds took 1250 ms for session terminal-7, run run-1\n",
            ),
            (999, true, ""),
            (1250, true, ""),
        ] {
            let mut log = Vec::new();
            let mut traces = 0;
            report_startup_stage(
                run,
                "bounds",
                Duration::from_millis(elapsed),
                tracing,
                &mut log,
                || traces += 1,
            );
            assert_eq!(log, expected_log.as_bytes());
            assert_eq!(traces, usize::from(tracing));
        }
    }

    fn open_test_host(directory: &TestDir, output_bytes: u32) -> Host {
        let bounds = Bounds {
            finish_ms: 1000,
            peer_ms: 1000,
            sync_ms: 1000,
            output_bytes,
            resource_bytes: 0,
        };
        let serve = Serve {
            socket: directory.0.join("s"),
            management: None,
            palette: None,
            default_colors: None,
            resume_stops: false,
            command: vec!["true".into()],
        };
        let run = run_name(&serve);
        let mut host = Host::open(bounds, serve, &run).unwrap();
        assert!(host.orbit.child.take().unwrap().wait().unwrap().success());
        host
    }

    #[test]
    fn host_selection_marks_queued_drag_snapshots() {
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let directory = TestDir::new();
        let mut host = open_test_host(&directory, 1 << 24);
        host.orbit.terminal.vt_write(b"hello world");
        let (stream, mut reader) = UnixStream::pair().unwrap();
        stream.set_nonblocking(true).unwrap();
        let mut peer = Peer::new(stream);
        reader
            .write_all(&session::encode_client_message(&ClientMessage::Hello).unwrap())
            .unwrap();
        assert_eq!(peer.recv_role().unwrap(), Some(FirstMessage::Hello));
        host.peer = Some(peer);
        host.attach().unwrap();
        let mut writer = &host.client.as_ref().unwrap().stream;
        while let Ok(written) = writer.write(&[0; 4096]) {
            assert_ne!(written, 0);
        }

        let modifiers = Modifiers::empty();
        let at = |x| SelectionPosition { x, y: 8.0 };
        let begin = SelectionAction::Begin {
            frame_revision: 0,
            time_ns: 1,
            modifiers,
            position: at(4.0),
        };
        let phase = |host: &mut Host, action, revision| {
            host.selection_fact(action).unwrap().unwrap();
            host.select_host().unwrap();
            let fact = host.queued.pop_front().unwrap();
            host.carry_out(fact, &[Decision::Frame { revision }])
                .unwrap();
        };
        let supersede = |host: &mut Host| {
            let client = host.client.as_mut().unwrap();
            client.send_server(|| Ok(ServerMessage::Accepted)).unwrap();
            client.output.supersede_frames();
            let mut messages = client.test_drain_output();
            assert_eq!(messages.pop(), Some(ServerMessage::Accepted));
            messages
        };
        phase(&mut host, begin, 1);
        assert!(supersede(&mut host).is_empty(), "Begin frame survived");
        phase(
            &mut host,
            SelectionAction::Update {
                modifiers,
                position: at(24.0),
            },
            2,
        );
        assert!(supersede(&mut host).is_empty(), "Update frame survived");

        let output = Fact::Output {
            foreground: Foreground::Other,
            marks: false,
        };
        let clipboard = |text| ServerMessage::ClipboardWrite {
            location: ClipboardLocation::Standard,
            text,
        };
        for (revision, text) in [(3, "one"), (4, "two")] {
            host.orbit
                .clipboard
                .borrow_mut()
                .writes
                .push_back((ClipboardLocation::Standard, text.into()));
            host.carry_out(output, &[Decision::Clipboard, Decision::Frame { revision }])
                .unwrap();
        }
        assert_eq!(
            supersede(&mut host),
            [clipboard("one".into()), clipboard("two".into())]
        );

        let expect_frame = |host: &mut Host, revision| {
            assert!(
                matches!(supersede(host).as_slice(), [ServerMessage::Frame(frame)] if frame.revision == revision),
                "ordinary frame {revision} was dropped"
            );
        };
        phase(
            &mut host,
            SelectionAction::Finish {
                modifiers,
                position: at(32.0),
            },
            5,
        );
        expect_frame(&mut host, 5);
        host.carry_out(output, &[Decision::Frame { revision: 6 }])
            .unwrap();
        expect_frame(&mut host, 6);
        phase(&mut host, begin, 7);
        host.carry_out(
            output,
            &[
                Decision::Unselect { advance: true },
                Decision::Frame { revision: 8 },
            ],
        )
        .unwrap();
        expect_frame(&mut host, 8);
    }

    enum PreviewReplay {
        Wake,
        Exit,
        ReleasePressure,
        ReleaseFits,
        Retry,
        BlockedRetry,
        SyncResource,
    }

    fn protected_preview_replay(case: PreviewReplay) -> bool {
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let directory = TestDir::new();
        let mut host = open_test_host(&directory, 0);
        host.pty_open = matches!(
            case,
            PreviewReplay::Exit | PreviewReplay::Retry | PreviewReplay::BlockedRetry
        );
        host.child_exited = true;
        if matches!(case, PreviewReplay::BlockedRetry) {
            host.orbit.extractor = crate::frame::FrameExtractor::new(false).unwrap();
        }
        host.orbit.terminal.resize(2, 2, 10, 18).unwrap();
        let encode = |message| session::encode_server_message(&message).unwrap();
        let frame = |host: &mut Host, revision| {
            encode(ServerMessage::Frame(Box::new(
                host.orbit.frame(revision).unwrap(),
            )))
        };
        let preview = |frame_revision| {
            encode(ServerMessage::VerticalPreview(VerticalPreview {
                frame_revision,
                direction: VerticalDirection::Up,
                outcome: PreviewOutcome::TerminalRouted,
            }))
        };
        let mut expected = frame(&mut host, 2);
        let (stream, mut reader) = UnixStream::pair().unwrap();
        stream.set_nonblocking(true).unwrap();
        reader.set_nonblocking(true).unwrap();
        let replay_room = !matches!(case, PreviewReplay::ReleasePressure);
        let mut client = Peer::test_preview_retry(stream, &expected, &preview(2));
        if replay_room {
            client.output_bound += orbit_protocol::MAX_FRAME_BYTES + session::HEADER_BYTES;
        }
        host.client = Some(client);
        expected.extend(preview(2));

        let output = Fact::Output {
            foreground: Foreground::Other,
            marks: false,
        };
        for revision in [3, 4] {
            host.orbit.terminal.vt_write(&[b'0' + revision as u8]);
            host.carry_out(output, &[Decision::Frame { revision }])
                .unwrap();
        }
        if matches!(
            case,
            PreviewReplay::ReleasePressure | PreviewReplay::ReleaseFits
        ) {
            let revision = 4;
            let answer = Decision::PreviewAnswer {
                revision,
                direction: Direction::Up,
                routed: true,
            };
            host.orbit.terminal.vt_write(b"\x1b[?2026h");
            let decisions = [Decision::Release, Decision::Frame { revision }, answer];
            host.carry_out(Fact::Expired, &decisions).unwrap();
            if !replay_room {
                return matches!(host.wake().unwrap(), Some(Fact::Pressured))
                    && reader
                        .read(&mut [0])
                        .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock);
            }
        }
        if host.pty_open {
            // Fill the socket before the requests so it cannot write the protected reply.
            let mut padding = 0;
            let mut writer = &host.client.as_ref().unwrap().stream;
            while let Ok(written) = writer.write(&[0; 4096]) {
                assert_ne!(written, 0);
                padding += written as u64;
            }
            let mut displaced = None;
            let rejection = [Decision::Reject(Reason::PreviewSuperseded)];
            for (frame_revision, direction) in [
                (1, VerticalDirection::Down),
                (2, VerticalDirection::Down),
                (2, VerticalDirection::Up),
            ] {
                let request = session::encode_client_message(&ClientMessage::PreviewVertical {
                    frame_revision,
                    direction,
                })
                .unwrap();
                reader.write_all(&request).unwrap();
                let client = host.client.as_mut().unwrap();
                client.on_ready(platform::POLLIN).unwrap();
                let replaced = displaced.replace(Fact::PreviewSuperseded {
                    revision: frame_revision,
                    direction: direction.into(),
                });
                assert_eq!(host.request().unwrap(), replaced);
                if let Some(fact) = replaced {
                    host.carry_out(fact, &rejection).unwrap();
                }
            }
            assert!(host.client.as_ref().unwrap().output.preview_protected());
            assert_eq!(
                io::copy(&mut (&mut reader).take(padding), &mut io::sink()).unwrap(),
                padding
            );
            for _ in 0..2 {
                expected.extend(encode(ServerMessage::Failure(Failure {
                    code: FailureCode::PreviewSuperseded,
                    detail: "scroll preview superseded".into(),
                })));
            }
        }
        if !matches!(case, PreviewReplay::SyncResource) {
            expected.extend(frame(&mut host, 4));
        }
        if matches!(case, PreviewReplay::ReleaseFits | PreviewReplay::Retry) {
            expected.extend(preview(4));
        }
        match case {
            PreviewReplay::Exit => {
                host.pty_open = false;
                host.exit(7, false).unwrap();
                expected.extend(encode(ServerMessage::Exited { code: 7 }));
            }
            PreviewReplay::Retry => {
                let fact = Fact::PreviewVertical {
                    revision: 2,
                    direction: Direction::Up,
                };
                assert_eq!(host.wake().unwrap(), Some(fact));
                host.send_preview(Direction::Up, true, 4).unwrap();
            }
            PreviewReplay::BlockedRetry => {
                let client = host.client.as_mut().unwrap();
                client.prepare_wait().unwrap();
                assert!(!client.output.preview_protected());
                client.output_bound += session::MAX_COPY_BYTES;
                let clipboard = ServerMessage::ClipboardWrite {
                    location: ClipboardLocation::Standard,
                    text: "x".repeat(session::MAX_COPY_BYTES),
                };
                while client.output.is_empty() {
                    client.send_server(|| Ok(clipboard.clone())).unwrap();
                }
                assert!(client.output.can_push_frame(client.output_bound));
                host.carry_out(output, &[Decision::Frame { revision: 5 }])
                    .unwrap();
                let request = session::encode_client_message(&ClientMessage::ReturnToLive).unwrap();
                reader.write_all(&request).unwrap();
                assert_eq!(host.wake().unwrap(), Some(Fact::ReturnToLive));
                return host.client.as_ref().unwrap().deferred_frame == Some(5);
            }
            PreviewReplay::SyncResource => {
                host.orbit.terminal.vt_write(b"\x1b[?2026h");
                let client = host.client.as_mut().unwrap();
                client.retire_resources(&[1]).unwrap();
                reader.shutdown(std::net::Shutdown::Write).unwrap();
                host.wake().unwrap();
                expected.extend(encode(ServerMessage::ResourceRetire { resource: 1 }));
            }
            PreviewReplay::Wake => {
                host.wake().unwrap();
            }
            _ => {}
        }
        let mut received = Vec::new();
        if let Err(error) = reader.read_to_end(&mut received) {
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        }
        received == expected
    }

    #[test]
    fn protected_preview_replays_on_wake_and_exit() {
        use PreviewReplay::*;
        let cases = [
            Wake,
            Exit,
            ReleasePressure,
            ReleaseFits,
            Retry,
            BlockedRetry,
            SyncResource,
        ];
        assert_eq!(cases.map(protected_preview_replay), [true; 7]);
    }

    #[cfg(target_os = "linux")]
    fn finish_compression(compression: &mut HistoryCompression, terminal: &mut Terminal<'_, '_>) {
        let mut longest = Duration::ZERO;
        for steps in 0..1000 {
            let Some(at) = compression.at else {
                assert!(!compression.disabled);
                assert!(terminal.memory_usage().unwrap().primary.compressed_pages > 0);
                eprintln!("history compression: {steps} steps, longest step {longest:?}");
                return;
            };
            let started = Instant::now();
            compression.step(terminal, at);
            longest = longest.max(started.elapsed());
        }
        panic!("compression did not finish");
    }

    #[test]
    fn compression_unsupported_and_api_errors_disable_maintenance() {
        for result in [
            Ok(CompressionResult::Unsupported),
            Err(libghostty_vt::Error::OutOfMemory),
        ] {
            let mut terminal = Terminal::new(80, 24).unwrap();
            let mut compression = HistoryCompression::default();
            compression.postpone(Instant::now());
            compression.after_step(result);
            assert!(compression.disabled);
            assert_eq!(compression.at, None);
            compression.postpone(Instant::now());
            assert_eq!(compression.deadline(&terminal, Instant::now()), None);
            compression.step(&mut terminal, Instant::now() + COMPRESSION_IDLE);
            terminal.vt_write(b"alive");
            assert!(
                history::read(&terminal, 0)
                    .unwrap()
                    .text
                    .starts_with("alive")
            );
        }
    }

    /// Compression yields before its quiet deadline, stops after completion,
    /// and restarts after output, a Formatter read and resize/reflow.
    #[cfg(target_os = "linux")]
    #[test]
    fn cold_history_recompresses_only_after_the_idle_deadline() {
        let mut terminal = Terminal::new(80, 24).unwrap();
        terminal
            .set_scrollback_max_bytes(Some(crate::frame::SCROLLBACK_BUDGET_BYTES))
            .unwrap();
        let mut compression = HistoryCompression::default();
        let start = Instant::now();
        compression.deadline(&terminal, start);
        for line in 0..10_000 {
            terminal.vt_write(format!("{line:05} {}\r\n", "x".repeat(66)).as_bytes());
        }
        compression.postpone(start);
        let at = compression.deadline(&terminal, start).unwrap();
        assert_eq!(at, start + COMPRESSION_IDLE);
        assert_eq!(compression.deadline(&terminal, at), Some(at));
        compression.step(&mut terminal, at - Duration::from_millis(1));
        assert_eq!(terminal.memory_usage().unwrap().primary.compressed_pages, 0);
        compression.postpone(at);
        assert_eq!(compression.at, Some(at + COMPRESSION_IDLE));
        finish_compression(&mut compression, &mut terminal);
        let retained = terminal.scrollback_rows().unwrap();
        assert_eq!(retained, 9977);
        assert_eq!(compression.deadline(&terminal, Instant::now()), None);
        compression.step(&mut terminal, Instant::now() + Duration::from_secs(60));
        assert_eq!(compression.at, None);

        let token = terminal.compression_activity().unwrap();
        let text = history::read(&terminal, 0).unwrap().text;
        assert_eq!(terminal.compression_activity().unwrap(), token);
        assert_eq!(terminal.memory_usage().unwrap().primary.compressed_pages, 0);
        compression.postpone(Instant::now());
        finish_compression(&mut compression, &mut terminal);
        assert_eq!(terminal.scrollback_rows().unwrap(), retained);
        assert_eq!(history::read(&terminal, 0).unwrap().text, text);
        compression.postpone(Instant::now());
        finish_compression(&mut compression, &mut terminal);

        terminal.resize(40, 24, 10, 18).unwrap();
        assert!(compression.deadline(&terminal, Instant::now()).is_some());
        finish_compression(&mut compression, &mut terminal);
        assert_eq!(history::read(&terminal, 0).unwrap().text, text);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn compressed_history_evicts_oldest_lines_under_the_byte_budget() {
        // Writing costs time per line at any width, while a wide row costs more of
        // the unchanged production budget, so at 1,000 columns 4,000 lines pass
        // 16 MiB and evict the 1,000-line compressed head well before the end.
        let mut terminal = Terminal::new(1000, 24).unwrap();
        terminal
            .set_scrollback_max_bytes(Some(crate::frame::SCROLLBACK_BUDGET_BYTES))
            .unwrap();
        let lines: Vec<_> = (0..4000)
            .map(|line| format!("{line:05} {}", "x".repeat(66)))
            .collect();
        terminal.vt_write(lines[..1000].join("\r\n").as_bytes());
        let mut compression = HistoryCompression::default();
        compression.postpone(Instant::now());
        finish_compression(&mut compression, &mut terminal);
        terminal.vt_write(b"\r\n");
        terminal.vt_write(lines[1000..].join("\r\n").as_bytes());
        let text = history::read(&terminal, 0).unwrap().text;
        let first = lines.len() - text.lines().count();
        assert!(first > 1000, "compressed history was not evicted");
        assert_eq!(text, lines[first..].join("\n"));
        compression.postpone(Instant::now());
        finish_compression(&mut compression, &mut terminal);
        assert_eq!(history::read(&terminal, 0).unwrap().text, text);
    }

    /// The deadline judges only an incomplete answer: one the worker already
    /// wrote, or whose lines were already read, is accepted after it, as when
    /// the host itself was paused; a worker that keeps writing decisions
    /// without its end line is cut off at it.
    #[test]
    fn the_decision_deadline_cuts_off_only_an_incomplete_answer() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let worker = |script: &str| Bend::spawn(Path::new("/bin/sh"), &["-c", script]).unwrap();
        let mut written = worker("printf '9\\nend\\n' >&4");
        assert!(written.worker.wait().unwrap().success());
        let passed = Instant::now();
        assert_eq!(written.decisions(passed).unwrap(), [Decision::Accepted]);
        written.unread.extend_from_slice(b"9\nend\n");
        assert_eq!(written.decisions(passed).unwrap(), [Decision::Accepted]);

        // yes writes faster than the host reads, so the pipe never runs dry.
        let mut streaming = worker("exec yes 9 >&4");
        let asked = Instant::now();
        let error = streaming
            .decisions(asked + Duration::from_millis(20))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(
            asked.elapsed() < Duration::from_secs(10),
            "{:?}",
            asked.elapsed()
        );
        streaming.worker.kill().unwrap();
        streaming.worker.wait().unwrap();
    }

    /// The worker reads each fact with `File.read_line(input, 4096)`, so every
    /// fact's line, with every flag set and each number at its widest, ends at
    /// its only newline and fits in 4,095 bytes before it.
    #[test]
    fn every_fact_is_one_line_the_worker_reads_whole() {
        let flags = Flags {
            held: true,
            routed: true,
            room: true,
            alternate: true,
            frame_room: true,
            above_live: true,
            clipboard: true,
            clipboard_overflow: true,
            tracking: true,
            shift: true,
            unanchored: true,
            result_frame_room: true,
            outside: true,
            host_room: true,
            terminal_room: true,
            pty_full: true,
            metadata_changed: true,
            metadata_fresh: true,
        };
        let facts = [
            Fact::Started { pid: u32::MAX },
            Fact::Output {
                foreground: Foreground::Other,
                marks: true,
            },
            Fact::PtyClosed,
            Fact::Peer(FirstMessage::ObserveMetadata),
            Fact::Applied(Effect::Closed),
            Fact::Closed { full: true },
            Fact::Pressured,
            Fact::Reaped { status: u32::MAX },
            Fact::NotReaped,
            Fact::Finished,
            Fact::RoleRepeated,
            Fact::Refused { version: true },
            Fact::ObserverGone,
            Fact::Expired,
            Fact::PreviewVertical {
                revision: u64::MAX,
                direction: Direction::Down,
            },
            Fact::PreviewSuperseded {
                revision: u64::MAX,
                direction: Direction::Down,
            },
            Fact::Fault { pid: u32::MAX },
            Fact::Wheel(WheelInput::Empty),
            Fact::Selection {
                kind: SelectionKind::Finish,
                revision: u64::MAX,
            },
            Fact::Selected {
                outcome: Selected::Ticked,
                presented: true,
            },
            Fact::Tick {
                state: TickState::WrongEdge,
                direction: Direction::Down,
                x: u32::MAX,
                y: u32::MAX,
            },
            Fact::Management(ManagementEvent::Allow),
            Fact::ChildExited { drained: true },
            Fact::Crowded,
            Fact::ObserverMessage,
            Fact::ScrollVertical {
                revision: u64::MAX,
                rows: u32::MAX,
            },
            Fact::ReturnToLive,
            Fact::ExitedBeforeStop { status: u32::MAX },
            Fact::ProgramStatus(Foreground::Other),
            Fact::Resources {
                delivered: true,
                idle: true,
                capped: true,
                due: true,
            },
        ];
        for fact in facts {
            // A new fact fails to compile here until it joins the list above.
            match fact {
                Fact::Started { .. }
                | Fact::Output { .. }
                | Fact::PtyClosed
                | Fact::Peer(_)
                | Fact::Applied(_)
                | Fact::Closed { .. }
                | Fact::Pressured
                | Fact::Reaped { .. }
                | Fact::NotReaped
                | Fact::Finished
                | Fact::RoleRepeated
                | Fact::Refused { .. }
                | Fact::ObserverGone
                | Fact::Expired
                | Fact::PreviewVertical { .. }
                | Fact::PreviewSuperseded { .. }
                | Fact::Fault { .. }
                | Fact::Wheel(_)
                | Fact::Selection { .. }
                | Fact::Selected { .. }
                | Fact::Tick { .. }
                | Fact::Management(_)
                | Fact::ChildExited { .. }
                | Fact::Crowded
                | Fact::ObserverMessage
                | Fact::ScrollVertical { .. }
                | Fact::ReturnToLive
                | Fact::ExitedBeforeStop { .. }
                | Fact::ProgramStatus(_)
                | Fact::Resources { .. } => {}
            }
            let line = fact.line(flags);
            assert!(
                line.ends_with('\n') && line.matches('\n').count() == 1 && line.len() <= 4095,
                "{line:?}"
            );
        }
    }

    /// The worker's Bend runtime reads the host's arguments as its options,
    /// not as program arguments the worker would ignore: the same arguments
    /// asking for no threads are refused before the bounds.
    #[test]
    fn the_worker_runtime_takes_the_hosts_options() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let none = WORKER_ARGUMENTS.map(|argument| if argument == "1" { "0" } else { argument });
        let mut refused = Bend::spawn(Path::new(env!("ORBIT_BUILT_WORKER")), &none).unwrap();
        assert!(refused.bounds().is_err());
        assert_eq!(refused.worker.wait().unwrap().code(), Some(1));
        let (reader, _writer) = platform::pipe(false).unwrap();
        let worker = Rc::clone(&refused.decisions);
        drop(refused);
        let error = poll_fds(
            &[(Some(reader.as_fd()), platform::POLLIN)],
            Some(&worker),
            Some(Instant::now() + Duration::from_secs(1)),
        )
        .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EPIPE));
    }

    /// The built worker leads each PTY turn's answer with the program status
    /// lifetime of ORB-C15 and carries its tracker from turn to turn.
    #[test]
    fn the_worker_leads_each_output_with_its_status_lifetime() {
        fn lifetime(bend: &mut Bend, foreground: Foreground, marks: bool) -> (bool, bool) {
            led(bend, Fact::Output { foreground, marks })
        }
        fn led(bend: &mut Bend, fact: Fact) -> (bool, bool) {
            let decisions = bend.ask(fact, Flags::default()).unwrap();
            let lifetimes: Vec<_> = decisions
                .iter()
                .filter_map(|decision| match *decision {
                    Decision::StatusLifetime { edge, marks } => Some((edge, marks)),
                    _ => None,
                })
                .collect();
            assert!(
                matches!(decisions[0], Decision::StatusLifetime { .. }) && lifetimes.len() == 1,
                "{decisions:?}"
            );
            lifetimes[0]
        }
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let mut bend =
            Bend::spawn(Path::new(env!("ORBIT_BUILT_WORKER")), &WORKER_ARGUMENTS).unwrap();
        bend.bounds().unwrap();
        bend.ask(Fact::Started { pid: 1 }, Flags::default())
            .unwrap();
        // The child leads its foreground at the start, so its own group drops
        // nothing until another group has led.
        assert_eq!(
            lifetime(&mut bend, Foreground::Child, false),
            (false, false)
        );
        assert_eq!(
            lifetime(&mut bend, Foreground::Other, false),
            (false, false)
        );
        // A sample that finds no group keeps the last one.
        assert_eq!(
            lifetime(&mut bend, Foreground::Unknown, false),
            (false, false)
        );
        assert_eq!(lifetime(&mut bend, Foreground::Child, false), (true, false));
        assert_eq!(
            lifetime(&mut bend, Foreground::Child, false),
            (false, false)
        );
        // A ProgramStatus request samples too, without marks (ORB-C15).
        assert_eq!(
            lifetime(&mut bend, Foreground::Other, false),
            (false, false)
        );
        assert_eq!(
            led(&mut bend, Fact::ProgramStatus(Foreground::Child)),
            (true, false)
        );
        assert_eq!(
            lifetime(&mut bend, Foreground::Child, false),
            (false, false)
        );
        // A prompt mark drops, and from then on a return does not.
        assert_eq!(lifetime(&mut bend, Foreground::Other, true), (false, true));
        assert_eq!(
            lifetime(&mut bend, Foreground::Child, false),
            (false, false)
        );
        bend.worker.kill().unwrap();
        bend.worker.wait().unwrap();
    }

    /// ORB-C9: PTY end of file publishes a presented selection's clear before exit.
    #[test]
    fn a_closed_pty_publishes_the_clear_of_a_presented_selection() {
        let _guard = crate::test_support::FORK_AND_SOCKET_TEST.lock().unwrap();
        let mut bend =
            Bend::spawn(Path::new(env!("ORBIT_BUILT_WORKER")), &WORKER_ARGUMENTS).unwrap();
        bend.bounds().unwrap();
        assert!(
            bend.ask(Fact::Started { pid: 1 }, Flags::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            bend.ask(Fact::Peer(FirstMessage::Hello), Flags::default())
                .unwrap(),
            [
                Decision::Attach,
                Decision::Capture { on: true },
                Decision::Frame { revision: 0 },
            ]
        );
        assert_eq!(
            bend.ask(
                Fact::Selection {
                    kind: SelectionKind::Begin,
                    revision: 0,
                },
                Flags {
                    frame_room: true,
                    host_room: true,
                    ..Flags::default()
                },
            )
            .unwrap(),
            [Decision::SelectHost]
        );
        assert_eq!(
            bend.ask(
                Fact::Selected {
                    outcome: Selected::Began,
                    presented: true,
                },
                Flags::default(),
            )
            .unwrap(),
            [Decision::Accepted, Decision::Frame { revision: 1 }]
        );
        let cleared = bend.ask(Fact::PtyClosed, Flags::default()).unwrap();
        let empty = bend.ask(Fact::PtyClosed, Flags::default()).unwrap();
        let exited = bend
            .ask(Fact::ChildExited { drained: false }, Flags::default())
            .unwrap();
        bend.worker.kill().unwrap();
        bend.worker.wait().unwrap();
        assert_eq!(
            cleared,
            [
                Decision::Unselect { advance: true },
                Decision::Frame { revision: 2 },
            ]
        );
        assert_eq!(empty, [Decision::Unselect { advance: false }]);
        assert_eq!(
            exited,
            [
                Decision::Unselect { advance: false },
                Decision::Release,
                Decision::Reap,
            ]
        );
    }

    #[test]
    fn a_detached_turn_ends_before_reading_under_the_returned_foreground() {
        let fg = |r: &usize| {
            if *r == 0 {
                Foreground::Other
            } else {
                Foreground::Child
            }
        };
        let read = |r: &mut usize, _: &mut [u8]| {
            if *r == 2 {
                return Ok(PtyRead::Blocked);
            }
            *r += 1;
            Ok(PtyRead::Bytes(1))
        };
        let mut reads = 0;
        let first = read_pty_turn(&mut reads, 64, fg, read).unwrap();
        assert_eq!((reads, first), (1, (Some(Foreground::Other), false)));
        let next = read_pty_turn(&mut reads, 64, fg, read).unwrap();
        assert_eq!((reads, next), (2, (Some(Foreground::Child), false)));
    }

    #[test]
    fn waits_rotate_among_ready_sources() {
        let ready = [platform::POLLIN, 0, platform::POLLIN, platform::POLLHUP];
        assert_eq!(next_ready(&ready, 0), Some(0));
        assert_eq!(next_ready(&ready, 1), Some(2));
        assert_eq!(next_ready(&ready, 3), Some(3));
        assert_eq!(next_ready(&ready, 4), Some(0));
        assert_eq!(next_ready(&[0, 0], 1), None);
        // A source that stays ready waits for every other ready source.
        let mut turn = 0;
        let served: Vec<_> = (0..6)
            .map(|_| {
                let index = next_ready(&ready, turn).unwrap();
                turn = index + 1;
                index
            })
            .collect();
        assert_eq!(served, [0, 2, 3, 0, 2, 3]);
    }

    #[test]
    fn a_peer_deadline_expires_once() {
        let mut timer = Timer::default();
        assert!(!timer.expired());
        timer.set(Some(1));
        assert!(timer.deadline().is_some());
        thread::sleep(Duration::from_millis(5));
        assert!(timer.expired());
        assert!(!timer.expired());
        assert_eq!(timer.deadline(), None);
    }

    #[test]
    fn containment_reports_wait_and_signal_failures() {
        use {platform::Signal, rustix::io::Errno, std::cell::Cell};
        let ec = |err: io::Error| err.raw_os_error().unwrap();
        let (e, p, inv) = (libc::ECHILD, libc::EPERM, libc::EINVAL);
        let (ei, pipe, term) = (libc::EINTR, libc::EPIPE, libc::SIGTERM);
        let (f, t, ee, ok) = (Ok(false), Ok(true), Err(e), Ok(()));
        let (ep, iv, sr) = (Err(Errno::PERM), Err(Errno::INVAL), Err(Errno::SRCH));
        let (h, k, z) = (Signal::HUP, Signal::KILL, ExitStatus::default());
        let b = Some(REAP_DEADLINE);
        let chk = |r: [Result<bool, i32>; 3], fg, es: [[_; 2]; 2], want, ws: &[Signal]| {
            let (mut sigs, mut fgs) = (Vec::new(), false);
            let reap = |_: &mut (), d: Duration| {
                r[usize::from(!d.is_zero()) + usize::from(d == REAP_DEADLINE)].map_err(errno)
            };
            let send = |_: &(), sig| {
                sigs.push(sig);
                let i = usize::from(sig == k);
                let ch = |id, s| platform::signal_group_with(id, s, |_, _| es[0][i]);
                let grp = |g, s| {
                    fgs = true;
                    platform::signal_group_with(g, s, |_, _| es[1][i])
                };
                signal_targets(10, Some(fg), sig, ch, grp)
            };
            let got = contain_with(&mut (), reap, send).map_err(ec);
            let expect = (want, ws.to_vec(), fg != 10 && !ws.is_empty());
            assert_eq!((got, sigs, fgs), expect);
            got
        };
        chk([ee, f, f], 20, [[ok, ok], [ok, ok]], Err(e), &[]).ok();
        chk([f, ee, f], 20, [[ok, ok], [ok, ok]], Err(e), &[h]).ok();
        chk([f, f, ee], 20, [[ok, ok], [ok, ok]], Err(e), &[h, k]).ok();
        let (mut sf_m, mut sf_nr, mut sf_tr, mut sf_w, mut sf_s) = Default::default();
        let s = chk([f, f, t], 20, [[ep, ok], [ok, ok]], Err(p), &[h, k]).map_err(errno);
        let se = stop_explicitly_with(&mut (), &mut sf_m, |_| Ok(None), |_| s).unwrap_err();
        stop_explicitly_with(&mut (), &mut sf_tr, |_| Err(errno(e)), |_| Ok(true)).unwrap_err();
        let nr = stop_explicitly_with(&mut (), &mut sf_nr, |_| Ok(None), |_| Ok(false)).unwrap();
        assert!(sf_m && sf_tr && !sf_nr && matches!(nr, Fact::NotReaped));
        chk([f, f, t], 20, [[ok, ep], [ok, ok]], Err(p), &[h, k]).ok();
        chk([f, t, f], 20, [[sr, ok], [sr, ok]], Ok(true), &[h]).ok();
        let fg_ok = chk([f, t, f], 20, [[ok, ok], [ep, ok]], Ok(true), &[h]);
        chk([f, f, t], 20, [[ok, ok], [ep, ep]], Ok(true), &[h, k]).ok();
        chk([f, t, f], 20, [[ok, ok], [iv, ok]], Err(inv), &[h]).ok();
        chk([f, f, t], 20, [[ok, ok], [ok, iv]], Err(inv), &[h, k]).ok();
        chk([f, f, f], 10, [[ok, ok], [iv, iv]], Ok(false), &[h, k]).ok();
        let reaped = chk([t, f, f], 20, [[ok, ok], [ok, ok]], Ok(true), &[]);
        let r1 = reap_stop_with(&mut (), &mut sf_w, |_| Err(errno(e)), |_| Ok(true)).unwrap_err();
        let r2 = reap_stop_with(&mut (), &mut sf_s, |_| Ok(None), |_| Err(errno(ei))).unwrap_err();
        assert_eq!((sf_w, sf_s), (true, false));
        let (mut n, mut first) = (0u32, true);
        let tr = |n: &mut u32| Ok((*n > 0).then_some(0));
        let late = poll_reap_with(&mut n, tr, || std::mem::take(&mut first), |n| *n += 1).unwrap();
        let pe = poll_reap_with(&mut (), |_| Err(errno(e)), || true, |_| {}).unwrap_err();
        assert_eq!((late, n, ec(pe)), (false, 1, e));
        let run_rw = |budget, pre, kr: Result<(), i32>, lag| {
            let (t, killed, mut closed) = (Cell::new(Duration::ZERO), Cell::new(false), false);
            let tw = |_: &mut ()| {
                assert!(!killed.get() || kr.is_ok(), "wait after failed kill");
                t.set(t.get() + Duration::from_millis(lag));
                Ok(pre)
            };
            let ps = || {
                t.set(t.get() + Duration::from_millis(500));
                assert!(t.get() <= REAP_DEADLINE * 5, "unbounded worker wait");
            };
            let cl = || {
                assert!(killed.get(), "kill before close");
                closed = true;
            };
            let kl = |_: &mut ()| {
                killed.set(true);
                kr.map_err(errno)
            };
            let got = reap_worker_with(&mut (), budget, tw, || t.get(), ps, cl, kl).unwrap();
            (got, t.get().as_millis(), killed.get(), closed)
        };
        assert_eq!(run_rw(b, None, Err(p), 1500), (None, 3500, true, true));
        assert_eq!(run_rw(b, None, Ok(()), 0), (None, 2500, true, true));
        assert_eq!(run_rw(None, Some(z), Err(p), 0), (None, 0, true, true));
        assert_eq!(run_rw(b, Some(z), Ok(()), 0), (Some(z), 0, false, false));
        let err = |x: io::Error| (x.kind(), x.to_string());
        let fin = |code, stop, c: Result<bool, i32>, sig, d: Option<ExitStatus>, want| {
            let (mut rec, rw) = (false, || Ok(run_rw(b, d, Err(p), 0).0));
            let h = || {
                rec = true;
                Ok(())
            };
            let mut log = Vec::new();
            let output = ("r", &mut log);
            let out = finish_error(errno(code), stop, output, c.map_err(errno), sig, h, rw);
            assert_eq!((rec, out.map_err(err)), want);
            String::from_utf8(log).unwrap()
        };
        let (sc, ms, un) = ("shutdown containment", "management stop", 128 + term as u32);
        let m = |op, c, t: &str| Err((errno(c).kind(), format!("{op} failed: {}; r{t}", errno(c))));
        let saw = m(sc, e, &format!("; the host saw: {}", errno(pipe)));
        assert!(fin(ei, false, Err(p), term, None, (false, m(sc, p, ""))).is_empty());
        let stall = libc::ETIMEDOUT;
        let stalled = m(sc, e, &format!("; the host saw: {}", errno(stall)));
        assert!(fin(stall, false, Err(e), term, None, (false, stalled)).is_empty());
        fin(ec(se), sf_m, reaped, term, None, (false, m(ms, p, "")));
        fin(ec(r1), sf_w, reaped, term, None, (false, m(ms, e, "")));
        assert!(fin(ec(r2), sf_s, fg_ok, term, None, (true, Ok(0))).is_empty());
        assert!(fin(ei, false, f, term, None, (false, Ok(un))).is_empty());
        let error = errno(pipe);
        let line = format!("orbit: signal {term}; the host saw: {error}; r\n");
        assert_eq!(fin(pipe, false, t, term, None, (true, Ok(0))), line);
        assert_eq!(fin(pipe, false, f, term, None, (false, Ok(un))), line);
        fin(pipe, false, t, 0, Some(z), (false, Ok(0)));
        fin(pipe, false, Err(e), 0, Some(z), (false, saw));
        fin(p, sf_m, t, 0, Some(z), (false, m(ms, p, "")));
        fin(pipe, false, f, 0, Some(z), (false, Err(err(errno(pipe)))));
    }

    #[test]
    fn host_holds_one_turned_away_client_until_hangup_expiry_or_replacement() {
        use crate::test_support::{FORK_AND_SOCKET_TEST, TestDir};
        let _guard = FORK_AND_SOCKET_TEST.lock().unwrap();
        let directory = TestDir::new();
        let bounds = Bounds {
            finish_ms: 60_000,
            peer_ms: 1000,
            sync_ms: 1000,
            output_bytes: 0,
            resource_bytes: 0,
        };
        let serve = Serve {
            socket: directory.0.join("s"),
            management: None,
            palette: None,
            default_colors: None,
            resume_stops: false,
            command: vec!["true".into()],
        };
        let run = run_name(&serve);
        let mut host = Host::open(bounds, serve, &run).unwrap();
        assert!(host.orbit.child.take().unwrap().wait().unwrap().success());
        host.pty_open = false;
        host.child_exited = true;

        let busy = session::encode_server_message(&ServerMessage::Busy).unwrap();
        let hello =
            session::encode_client_message(&orbit_protocol::session::ClientMessage::Hello).unwrap();
        let turn_away = |host: &mut Host| {
            let (stream, mut client) = UnixStream::pair().unwrap();
            stream.set_nonblocking(true).unwrap();
            let _ = client.set_read_timeout(Some(Duration::from_secs(1)));
            host.crowded = Some(stream);
            host.carry_out(Fact::Crowded, &[Decision::TurnAway])
                .unwrap();
            assert!(host.crowded.is_none());
            let mut got = Vec::new();
            client.read_to_end(&mut got).unwrap();
            assert_eq!(got, busy);
            client
        };

        // Decision::TurnAway holds the peer open; wake() drains client input without releasing it.
        let mut first = turn_away(&mut host);
        assert!(host.turned_away.is_some());
        assert_eq!(eon_process::peer_pid(&first).unwrap(), std::process::id());
        first.write_all(&hello).unwrap();
        assert_eq!(host.wake().unwrap(), None);
        let held = host.turned_away.as_ref().expect("input must not end hold");
        assert_eq!(
            (&held.stream).read(&mut [0; 1]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(eon_process::peer_pid(&first).unwrap(), std::process::id());

        // Client hang-up releases the slot on wake.
        drop(first);
        assert_eq!(host.wake().unwrap(), None);
        assert!(host.turned_away.is_none());

        // A second Decision::TurnAway immediately evicts and closes the prior held connection.
        let mut prior = turn_away(&mut host);
        let mut second = turn_away(&mut host);
        assert!(peer_disconnected(&prior.write_all(&hello).unwrap_err()));
        assert_eq!(eon_process::peer_pid(&second).unwrap(), std::process::id());
        second.write_all(&hello).unwrap();
        assert_eq!(host.wake().unwrap(), None);
        assert!(host.turned_away.is_some());
        drop(second);
        assert_eq!(host.wake().unwrap(), None);
        assert!(host.turned_away.is_none());

        // finish_ms = 0 evicts a stalled client on wake without sleeping.
        host.bounds.finish_ms = 0;
        let mut stalled = turn_away(&mut host);
        assert!(host.turned_away.is_some());
        assert_eq!(host.wake().unwrap(), None);
        assert!(host.turned_away.is_none());
        assert!(peer_disconnected(&stalled.write_all(&hello).unwrap_err()));
    }
}
