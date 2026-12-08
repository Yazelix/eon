use super::super::{
    attention::STALE_AFTER, control as endpoint, sessions::bound_io, supervisor::request_id,
    workspace as projection,
};
use super::*;
use eon_workspace_protocol::v53::{self as wire, EventKind, Filter, Resume};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::os::fd::{AsFd, BorrowedFd};

pub(super) struct Options {
    pub(super) filter: Filter,
    pub(super) after: Option<Resume>,
    pub(super) target: WorkspaceTarget,
    pub(super) json: bool,
}

pub(super) fn parse(arguments: &[OsString]) -> Result<Options, Error> {
    let mut options = Options {
        filter: Filter::default(),
        after: None,
        target: WorkspaceTarget {
            command: arguments.to_vec(),
            ..WorkspaceTarget::default()
        },
        json: false,
    };
    let mut args = arguments.iter();
    if arguments.first().is_some_and(|word| word == "--window") {
        args.next();
        options.target.window =
            Some(windows::window_id_argument(args.next().ok_or_else(usage)?)?.into());
    }
    if args.next().is_none_or(|word| word != "events") {
        return Err(usage());
    }
    while let Some(flag) = args.next() {
        if flag == "--json" && !options.json {
            options.json = true;
            continue;
        }
        let value = args
            .next()
            .and_then(|word| word.to_str())
            .ok_or_else(usage)?;
        match flag.to_str() {
            Some("--session") => options.filter.workspaces.push(parse_session_target(value)?),
            Some("--tab") => options.filter.tabs.push(local_operand(value, "t", "tN")?),
            Some("--target") => options
                .filter
                .targets
                .push(local_operand(value, "pu", "pN or uN")?),
            Some("--kind") => options.filter.kinds.push(match value {
                "session" => EventKind::Workspace,
                "tab" => EventKind::Tab,
                "pane" => EventKind::Pane,
                "popup" => EventKind::Popup,
                "attention" => EventKind::Attention,
                "queue" => EventKind::Queue,
                "busy" => EventKind::Busy,
                "recovery" => EventKind::Recovery,
                "checkpoint" => EventKind::Checkpoint,
                _ => return Err(usage()),
            }),
            Some("--state") => options.filter.states.push(match value {
                "needs-input" => AttentionState::NeedsInput,
                "error" => AttentionState::Error,
                "finished" => AttentionState::Finished,
                "working" => AttentionState::Working,
                "background" => AttentionState::Background,
                "idle" => AttentionState::Idle,
                "unavailable" => AttentionState::Unavailable,
                _ => return Err(usage()),
            }),
            Some("--after") if options.after.is_none() => {
                let (stream, seq) = value.split_once(':').ok_or_else(usage)?;
                if seq.is_empty() || !seq.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(usage());
                }
                options.after = Some(Resume {
                    stream: stream.into(),
                    seq: seq.parse().map_err(|_| usage())?,
                });
            }
            Some("--window") if options.target.window.is_none() => {
                options.target.window =
                    Some(windows::window_id_argument(OsStr::new(value))?.into());
            }
            _ => return Err(usage()),
        }
    }
    distinct(&mut options.filter.workspaces);
    distinct(&mut options.filter.tabs);
    distinct(&mut options.filter.targets);
    distinct(&mut options.filter.kinds);
    distinct(&mut options.filter.states);
    validate_action(
        None,
        Action::Subscribe {
            filter: options.filter.clone(),
            after: options.after.clone(),
        },
    )
    .map_err(|error| Error::usage(error.detail))?;
    Ok(options)
}

fn distinct<T: PartialEq>(items: &mut Vec<T>) {
    for index in (0..items.len()).rev() {
        if items[..index].contains(&items[index]) {
            items.remove(index);
        }
    }
}

fn usage() -> Error {
    Error::usage(
        "usage: eon events [--json] [--window ID] [--session SESSION] [--tab TAB] [--target ID] [--kind KIND] [--state STATE] [--after STREAM:SEQ]",
    )
}

/// `pane wait --until`'s conditions (EON-C39).
const UNTIL: [&str; 4] = ["settled", "needs-input", "attention", "ended"];

fn wait_usage() -> Error {
    Error::usage(
        "usage: eon pane wait PANE|POPUP --until settled|needs-input|attention|ended [--timeout SECONDS] [--json]",
    )
}

/// `pane wait`'s subscription to its target's attention, its waiter and its deadline; a
/// timeout past what the clock counts leaves none.
pub(super) fn parse_wait(
    arguments: &[OsString],
) -> Result<(Options, Waiter, Option<Instant>), Error> {
    let (words, target) = parse_workspace_target_arguments(arguments)?;
    let words: Option<Vec<_>> = words.iter().map(|word| word.to_str()).collect();
    let Some(["pane", "wait", rest @ ..]) = words.as_deref() else {
        return Err(wait_usage());
    };
    let (mut id, mut until, mut timeout, mut json) = (None, None, None, false);
    let mut rest = rest.iter();
    while let Some(word) = rest.next() {
        match (*word, rest.clone().next().copied()) {
            ("--json", _) if !json => json = true,
            ("--until", Some(value)) if until.is_none() && UNTIL.contains(&value) => {
                until = rest.next().copied();
            }
            // Decimal seconds; 0 tests the current state.
            ("--timeout", value) if timeout.is_none() => {
                rest.next();
                let seconds = value.and_then(|value| value.parse().ok());
                timeout = seconds.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
                timeout.ok_or_else(wait_usage)?;
            }
            (operand, _) if id.is_none() && !operand.starts_with('-') => id = Some(operand),
            _ => return Err(wait_usage()),
        }
    }
    let (Some(id), Some(until)) = (id, until) else {
        return Err(wait_usage());
    };
    // `eon events --kind attention --target ID`, for the caller's window.
    let mut options =
        parse(&["events", "--kind", "attention", "--target", id].map(OsString::from))?;
    (options.target, options.json) = (target, json);
    let mut waiter = Waiter::default();
    (waiter.until, waiter.json, waiter.target) = (until.into(), json, id.into());
    let deadline = timeout.and_then(|timeout| Instant::now().checked_add(timeout));
    Ok((options, waiter, deadline))
}

pub(super) fn execute(inputs: &Inputs, arguments: &[OsString]) -> Result<i32, Error> {
    watched(|stdout| {
        let options = parse(arguments)?;
        let json = options.json;
        let take: Take = &mut |output, errors, item| print(json, output, errors, item);
        subscribe(inputs, options, stdout, None, take)
    })
}

/// `eon pane wait` (EON-C39): one subscription, tested on each state it delivers.
pub(super) fn wait(inputs: &Inputs, arguments: &[OsString]) -> Result<i32, Error> {
    watched(|stdout| {
        let (options, mut waiter, deadline) = parse_wait(arguments)?;
        let take: Take = &mut |output, errors, item| waiter.take(output, errors, item);
        subscribe(inputs, options, stdout, deadline, take)
    })
}

/// Runs `subscribed` with stdout watched and interrupts handled as a stream's (EON-C39).
fn watched(subscribed: impl FnOnce(&Output) -> Result<i32, Error>) -> Result<i32, Error> {
    let previous = crate::platform::events_interrupt().map_err(lost)?;
    let output = std::io::stdout();
    let stdout = Output::watch(output.as_fd()).map_err(lost)?;
    let result = if stdout.closed().map_err(lost)? {
        Ok(0)
    } else {
        subscribed(&stdout)
    };
    previous.restore();
    // A reader that left ends the stream, but never hides a failed stdout write.
    if endpoint::STDOUT.load(Relaxed) != endpoint::STDOUT_FAILED && stdout.closed().map_err(lost)? {
        Ok(0)
    } else {
        result
    }
}

fn subscribe(
    inputs: &Inputs,
    options: Options,
    stdout: &Output,
    deadline: Option<Instant>,
    take: Take,
) -> Result<i32, Error> {
    let mut output = std::io::stdout().lock();
    let mut errors = std::io::stderr().lock();
    let caller = match calling_terminal() {
        Ok(caller) => caller,
        Err(error) => {
            let refused = refused(&mut output, &mut errors, stdout, &error, take);
            return stream_result(refused, stdout);
        }
    };
    let action = Action::Subscribe {
        filter: options.filter,
        after: options.after,
    };
    validate_action(caller.clone(), action.clone()).map_err(|error| Error::usage(error.detail))?;
    let resolved = match resolve_workspace(inputs, options.target, caller.as_deref()) {
        Ok(resolved) => resolved,
        Err(error) => {
            let refused = refused(&mut output, &mut errors, stdout, &error, take);
            return stream_result(refused, stdout);
        }
    };
    let request = wire::encode_request(&wire::Request {
        id: request_id(),
        caller,
        action,
    })
    .map_err(|error| Error::usage(error.to_string()))?;
    let mut stream = endpoint::connect_control(&resolved.socket)
        .map_err(|error| Error::unreachable(error.detail))?;
    stream.write_all(&request).map_err(lost)?;
    let consumed = consume(
        &mut stream,
        &mut output,
        &mut errors,
        stdout,
        deadline,
        take,
    );
    stream_result(consumed, stdout)
}

/// An error by its source: stdout's reader left (0), stdout failed (1), or the connection broke.
/// A failed write counts as the reader leaving only once stdout reports that it left.
fn stream_result(result: std::io::Result<i32>, stdout: &Output) -> Result<i32, Error> {
    let left = || stdout.hung_up() || stdout.closed().is_ok_and(|closed| closed);
    result.or_else(|error| match endpoint::STDOUT.load(Relaxed) {
        endpoint::STDOUT_FAILED if !left() => Err(format!("cannot write stdout: {error}").into()),
        endpoint::STDOUT_GONE | endpoint::STDOUT_FAILED => Ok(0),
        _ => Err(lost(error)),
    })
}

/// One line of output; its failure is classified as stdout's, not the connection's.
fn write_line(output: &mut dyn Write, text: &str) -> std::io::Result<()> {
    use std::io::ErrorKind::BrokenPipe;
    writeln!(output, "{text}")
        .and_then(|()| output.flush())
        .inspect_err(|error| match error.kind() {
            BrokenPipe => endpoint::STDOUT.store(endpoint::STDOUT_GONE, Relaxed),
            _ => drop(endpoint::stdout_failure(error)),
        })
}

/// How often a half-closed socket output is asked whether its reader is gone,
/// as Orbit probes a half-closed client.
const PROBE_INTERVAL: Duration = Duration::from_millis(100);

/// Standard output, watched for a reader that goes away while the stream waits.
#[derive(Default)]
struct Output<'fd> {
    /// The descriptor when it is watched.
    fd: Option<BorrowedFd<'fd>>,
    socket: bool,
    device: Option<BorrowedFd<'fd>>,
    /// Darwin's queue on a terminal, and whether it reported the hangup (it does so once).
    #[cfg(target_vendor = "apple")]
    terminal: Option<std::os::fd::OwnedFd>,
    #[cfg(target_vendor = "apple")]
    hangup: std::cell::Cell<bool>,
    /// When the output is next probed. Darwin reports a socket output that is
    /// readable, or hung up while its reader still reads (the reader shut down
    /// only its writing), and would then wake poll at once every time. Such an
    /// output leaves poll's set and is probed on this fixed schedule instead,
    /// which reads and messages do not move.
    probe_at: std::cell::Cell<Option<Instant>>,
}

impl<'fd> Output<'fd> {
    /// Linux reports a gone reader on any output. Darwin's poll would wake for a
    /// file's or a terminal's readable data, so it watches a terminal's queue.
    fn watch(fd: BorrowedFd<'fd>) -> std::io::Result<Self> {
        let status = rustix::fs::fstat(fd)?;
        let kind = rustix::fs::FileType::from_raw_mode(status.st_mode);
        let socket = kind == rustix::fs::FileType::Socket;
        let watched =
            !cfg!(target_vendor = "apple") || socket || kind == rustix::fs::FileType::Fifo;
        let device = (kind == rustix::fs::FileType::CharacterDevice).then_some(fd);
        Ok(Self {
            fd: watched.then_some(fd),
            socket,
            device,
            #[cfg(target_vendor = "apple")]
            terminal: crate::platform::terminal_queue(device)?,
            ..Self::default()
        })
    }

    /// Whether a character device's other end hung up, asked once: Darwin cannot queue `/dev/tty`.
    fn hung_up(&self) -> bool {
        let mut ready = self
            .device
            .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::RDBAND));
        poll(ready.as_mut_slice(), Some(&Timespec::default())).is_ok()
            && ready.is_some_and(|fd| fd.revents().contains(PollFlags::HUP))
    }

    /// What poll asks of the output. Linux reports a gone reader whatever is
    /// asked. Darwin's kqueue-backed poll registers nothing for no events; a
    /// read-band request registers the read filter, which reports a gone
    /// reader as a hangup. Linux never sets read-band on an output.
    fn poll(&self) -> Option<PollFd<'_>> {
        #[cfg(target_vendor = "apple")]
        if let Some(queue) = &self.terminal {
            return Some(PollFd::new(queue, PollFlags::IN));
        }
        self.fd
            .filter(|_| self.probe_at.get().is_none())
            .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::RDBAND))
    }

    /// How long poll may wait before the output is due a probe.
    fn probe_after(&self) -> Option<Duration> {
        self.probe_at
            .get()
            .map(|due| due.saturating_duration_since(Instant::now()))
    }

    /// Whether what poll reported means the reader is gone.
    fn gone(&self, revents: PollFlags) -> std::io::Result<bool> {
        #[cfg(target_vendor = "apple")]
        if let Some(queue) = &self.terminal {
            if !self.hangup.get() && !revents.is_empty() {
                self.hangup.set(crate::platform::terminal_hung_up(queue)?);
            }
            return Ok(self.hangup.get());
        }
        let Some(fd) = self.fd.filter(|_| !revents.is_empty()) else {
            return Ok(false);
        };
        if cfg!(target_vendor = "apple") && self.socket && !revents.contains(PollFlags::ERR) {
            if Self::unread(fd)? {
                return Ok(true);
            }
            self.probe_at.set(Some(Instant::now() + PROBE_INTERVAL));
            return Ok(false);
        }
        Ok(true)
    }

    /// Whether a probed output, once its probe is due, has lost its reader.
    fn probe(&self) -> std::io::Result<bool> {
        match (self.fd, self.probe_at.get()) {
            (Some(fd), Some(due)) if Instant::now() >= due => {
                self.probe_at.set(Some(Instant::now() + PROBE_INTERVAL));
                Self::unread(fd)
            }
            _ => Ok(false),
        }
    }

    /// A zero-length send fails only once the peer cannot read. A send that
    /// would block or was interrupted proves nothing; the next probe asks again.
    fn unread(fd: BorrowedFd<'_>) -> std::io::Result<bool> {
        use rustix::io::Errno;
        #[cfg(target_os = "linux")]
        let flags = rustix::net::SendFlags::NOSIGNAL;
        #[cfg(not(target_os = "linux"))]
        let flags = rustix::net::SendFlags::empty();
        match rustix::net::send(fd, &[], flags) {
            Ok(_) => Ok(false),
            Err(Errno::PIPE | Errno::CONNRESET | Errno::NOTCONN) => Ok(true),
            Err(Errno::AGAIN | Errno::INTR) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn closed(&self) -> std::io::Result<bool> {
        if let (Some(fd), Some(_)) = (self.fd, self.probe_at.get()) {
            return Self::unread(fd);
        }
        let Some(output) = self.poll() else {
            return Ok(false);
        };
        let mut ready = [output];
        loop {
            match poll(&mut ready, Some(&Timespec::default())) {
                Ok(_) => return self.gone(ready[0].revents()),
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// A subscription-setup refusal (EON-C39), reported by `take`.
fn refused(
    output: &mut dyn Write,
    errors: &mut dyn Write,
    stdout: &Output,
    failure: &Failure,
    take: Take,
) -> std::io::Result<i32> {
    if stdout.closed()? {
        return Ok(0);
    }
    take(output, errors, Item::Refusal(failure))?;
    Ok(match failure.code.as_str() {
        "subscriber-limit" | "ambiguous-session" | "ambiguous-window" => 1,
        code if endpoint::failure_status(code) == 3 => 3,
        _ => 4,
    })
}

/// A failure on stdout as JSON, a stream's `refusal` frame when `frame`, else on stderr alone.
fn report(
    (output, errors): (&mut dyn Write, &mut dyn Write),
    failure: &Failure,
    json: bool,
    frame: bool,
) -> std::io::Result<()> {
    if !json {
        // Losing the diagnostic cannot turn a failure into success.
        let _ = errors.write_all(failure_human(failure).as_bytes());
        return errors.flush().or(Ok(()));
    }
    let error = object! { code: &failure.code, detail: &failure.detail };
    let kind = frame.then_some(object! { r#type: "refusal" });
    let text = json_text(&object! { schema_version: 1, #[serde(flatten)] kind, error });
    write_line(output, &text)
}

fn lost(error: impl std::fmt::Display) -> Error {
    Error::unreachable(format!("event connection lost: {error}"))
}
fn invalid(detail: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, detail)
}

fn read_message(
    stream: &mut std::os::unix::net::UnixStream,
    stdout: &Output,
    deadline: Option<Instant>,
) -> std::io::Result<wire::SubscriptionMessage> {
    let mut bytes = vec![0; wire::HEADER_BYTES];
    let mut filled = 0;
    loop {
        if filled == bytes.len() {
            if filled > wire::HEADER_BYTES {
                break;
            }
            let length =
                wire::declared_message_len(&bytes).map_err(|error| invalid(&error.to_string()))?;
            if length == filled {
                break;
            }
            bytes.resize(length, 0);
        }
        let input = PollFd::new(&*stream, PollFlags::IN);
        let output = stdout.poll();
        let count = if output.is_some() { 2 } else { 1 };
        let mut fds = [input.clone(), output.unwrap_or(input)];
        let wait = deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
            .into_iter()
            .chain(stdout.probe_after())
            .min();
        // Rounded up, so a wait that times out has reached its deadline.
        let timeout = wait.map(|wait| {
            let millis = i32::try_from(wait.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX);
            Timespec {
                tv_sec: i64::from(millis / 1000),
                tv_nsec: i64::from(millis % 1000) * 1_000_000,
            }
        });
        let result = match poll(&mut fds[..count], timeout.as_ref()) {
            Ok(result) => result,
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        };
        // Due even while input keeps arriving.
        if stdout.probe()? {
            endpoint::STDOUT.store(endpoint::STDOUT_GONE, Relaxed);
            return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        }
        if result == 0 {
            if deadline.is_none_or(|deadline| Instant::now() < deadline) {
                continue;
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "subscription handshake timed out",
            ));
        }
        if count == 2 && stdout.gone(fds[1].revents())? {
            endpoint::STDOUT.store(endpoint::STDOUT_GONE, Relaxed);
            return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
        }
        if fds[0].revents().is_empty() {
            continue;
        }
        match stream.read(&mut bytes[filled..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "no complete end message",
                ));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    wire::decode_subscription_message(&bytes).map_err(|error| invalid(&error.to_string()))
}

/// One subscription message as its consumer takes it; a gap's snapshot comes as `Snapshot`.
enum Item<'a> {
    Snapshot(
        &'a wire::Subscribed,
        Option<&'a wire::Gap>,
        &'a [wire::Tabs],
    ),
    Event(&'a wire::Event),
    End(wire::End),
    Refusal(&'a Failure),
    Timeout,
}

/// A consumer's exit status once it has one; an `end` always gives one.
type Taken = std::io::Result<Option<i32>>;
type Take<'t> = &'t mut dyn FnMut(&mut dyn Write, &mut dyn Write, Item<'_>) -> Taken;

fn consume(
    stream: &mut std::os::unix::net::UnixStream,
    output: &mut dyn Write,
    errors: &mut dyn Write,
    stdout: &Output,
    deadline: Option<Instant>,
    take: Take,
) -> std::io::Result<i32> {
    use wire::SubscriptionMessage as Message;
    let handshake = Some(Instant::now() + endpoint::CONTROL_TIMEOUT);
    let subscribed = match read_message(stream, stdout, handshake)? {
        Message::Subscribed(value) => value,
        Message::Failure(error) => return refused(output, errors, stdout, &error, take),
        _ => return Err(invalid("expected SUBSCRIBED")),
    };
    bound_io(stream, stream.set_read_timeout(None))?;
    // The subscription's snapshot, then each gap's, reads its tabs before it is taken.
    let (mut seq, mut snapshot) = (subscribed.seq, Some(None::<wire::Gap>));
    loop {
        let taken = if let Some(gap) = snapshot.take() {
            let state = gap
                .as_ref()
                .map_or(subscribed.snapshot.as_ref(), |gap| Some(&gap.snapshot));
            // The deadline bounds a gap's tabs, never the first snapshot's.
            match read_tabs(stream, stdout, state, gap.as_ref().and(deadline)) {
                Ok(TabRead::Complete(tabs)) => take(
                    output,
                    errors,
                    Item::Snapshot(&subscribed, gap.as_ref(), &tabs),
                )?,
                Ok(TabRead::End(ended)) => take(output, errors, Item::End(ended))?,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    take(output, errors, Item::Timeout)?
                }
                Err(error) => return Err(error),
            }
        } else {
            match read_message(stream, stdout, deadline) {
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    take(output, errors, Item::Timeout)?
                }
                Ok(Message::Event(event)) if event.seq > seq => {
                    seq = event.seq;
                    take(output, errors, Item::Event(&event))?
                }
                Ok(Message::Gap(gap)) if gap.seq >= seq => {
                    seq = gap.seq;
                    snapshot = Some(Some(gap));
                    None
                }
                Ok(Message::End(ended)) => take(output, errors, Item::End(ended))?,
                Ok(_) => return Err(invalid("unexpected subscription message or sequence")),
                Err(error) => return Err(error),
            }
        };
        if let Some(status) = taken {
            return Ok(status);
        }
    }
}

/// `eon events`: each message as one line, JSON or human.
fn print(json: bool, output: &mut dyn Write, errors: &mut dyn Write, item: Item<'_>) -> Taken {
    let text = match item {
        Item::Snapshot(subscribed, gap, tabs) => {
            let (generation, stream) = (&subscribed.generation, &subscribed.stream);
            let window = windows::canonical_window_id(subscribed.window.as_deref(), generation);
            match (gap, json) {
                (None, true) => json_text(&object! {
                    schema_version: 1, r#type: "snapshot", stream, seq: subscribed.seq,
                    resumed: subscribed.snapshot.is_none(), generation, window,
                    caller: subscribed.caller.as_ref().map(projection::caller_json),
                    #[serde(flatten)] state: state_json(subscribed.snapshot.as_ref(), tabs),
                }),
                (Some(gap), true) => json_text(&object! {
                    schema_version: 1, r#type: "gap", seq: gap.seq, reason: "overflow",
                    snapshot: object! {
                        generation, window,
                        #[serde(flatten)] state: state_json(Some(&gap.snapshot), tabs),
                    },
                }),
                (None, false) => {
                    let snapshot = subscribed.snapshot.as_ref();
                    counts("snapshot", subscribed.seq, stream, snapshot, tabs)
                }
                (Some(gap), false) => counts("gap", gap.seq, stream, Some(&gap.snapshot), tabs),
            }
        }
        Item::Event(event) => event_line(event, json),
        Item::End(end) => return write_end(output, end, json).map(Some),
        Item::Refusal(failure) => {
            return report((output, errors), failure, json, true).map(|()| None);
        }
        Item::Timeout => return Err(std::io::ErrorKind::TimedOut.into()), // A stream has none.
    };
    write_line(output, &text)?;
    // Once a frame is out, a failure goes to stderr alone (EON-C39).
    endpoint::STDOUT.store(endpoint::STDOUT_STREAM, Relaxed);
    Ok(None)
}

/// Each pane and popup of `tabs`: its ID, its terminal and its attention.
fn holders(
    tabs: &[wire::Tabs],
) -> impl Iterator<Item = (&String, &String, &Option<wire::Attention>)> {
    tabs.iter().flat_map(|group| &group.tabs).flat_map(|tab| {
        let panes = tab.columns.iter().flat_map(|column| &column.panes);
        let panes = panes.map(|pane| (&pane.id, &pane.session, &pane.attention));
        let popups = tab.popups.iter();
        panes.chain(popups.map(|popup| (&popup.id, &popup.session, &popup.attention)))
    })
}

/// `pane wait`: its condition, its target's terminal, and the last attention that terminal
/// reported; a close's report of none (`closed`) leaves it, as the target went, not its state.
#[derive(Default)]
pub(super) struct Waiter {
    until: String,
    json: bool,
    target: String,
    terminal: String,
    attention: Option<wire::Attention>,
}

impl Waiter {
    /// Tests each state delivered; the target going meets `settled` and `ended`, the window `ended`.
    fn take(&mut self, output: &mut dyn Write, errors: &mut dyn Write, item: Item<'_>) -> Taken {
        let target = &self.target;
        let (code, detail) = match item {
            Item::Snapshot(_, gap, tabs) => {
                let mut holders = holders(tabs);
                // The snapshot finds the target by ID, a gap by its terminal (EON-C39 `--target`).
                let found = if self.terminal.is_empty() {
                    holders.find(|(id, ..)| *id == target)
                } else {
                    holders.find(|(_, session, _)| **session == self.terminal)
                };
                match found {
                    Some((_, session, attention)) => {
                        self.terminal.clone_from(session);
                        self.attention = attention.clone();
                    }
                    // Gone in the gap: its `end` follows.
                    None if gap.is_some() => return Ok(None),
                    None => return Err(invalid("the snapshot lacks the subscribed target")),
                }
                return self.test(output, false);
            }
            Item::Event(event) => match &event.change {
                wire::Change::Attention {
                    target,
                    attention,
                    closed: false,
                    ..
                } if target.terminal == self.terminal => {
                    self.attention = attention.clone();
                    return self.test(output, false);
                }
                _ => return Ok(None),
            },
            Item::End(wire::End::TargetsGone) if ["settled", "ended"].contains(&&*self.until) => {
                return self.test(output, true);
            }
            Item::End(wire::End::Ended { .. }) if self.until == "ended" => {
                return self.test(output, true);
            }
            Item::End(wire::End::TargetsGone) => ("target-gone", format!("{target} went away")),
            Item::End(wire::End::Ended { .. }) => ("target-gone", "the window ended".into()),
            Item::End(wire::End::TooSlow) => ("too-slow", "the event stream fell behind".into()),
            Item::End(wire::End::Updating) => ("updating", "the window is updating".into()),
            Item::Refusal(failure) => {
                return report((output, errors), failure, self.json, true).map(|()| None);
            }
            Item::Timeout => ("wait-timeout", format!("{target} timed out")),
        };
        report((output, errors), &failure(code, detail), self.json, false)?;
        Ok(Some(endpoint::failure_status(code).into()))
    }

    /// Exit 0 once `met` or the condition takes the state: its attention as JSON, else its state.
    fn test(&self, output: &mut dyn Write, met: bool) -> Taken {
        let attention = self.attention.as_ref();
        let state = attention.map(|attention| projection::attention_name(attention.state));
        let states = match self.until.as_str() {
            "settled" => "needs-input error finished idle",
            "needs-input" => "needs-input",
            "attention" => "needs-input error finished",
            _ => "",
        };
        if !met && !state.is_some_and(|state| states.split(' ').any(|taken| taken == state)) {
            return Ok(None);
        }
        let text = if self.json {
            let attention = projection::attention_json(attention);
            json_text(&object! { schema_version: 1, attention })
        } else {
            state.unwrap_or("none").to_owned()
        };
        write_line(output, &text).map(|()| Some(0))
    }
}

fn write_end(output: &mut dyn Write, end: wire::End, json: bool) -> std::io::Result<i32> {
    let (reason, status) = match &end {
        wire::End::Ended { .. } => ("ended", 0),
        wire::End::TargetsGone => ("targets-gone", 0),
        wire::End::TooSlow => ("too-slow", 1),
        wire::End::Updating => ("updating", 1),
    };
    let text = if json {
        let generation = match &end {
            wire::End::Ended { generation } => Some(object! { generation }),
            _ => None,
        };
        json_text(
            &object! { schema_version: 1, r#type: "end", reason, #[serde(flatten)] generation },
        )
    } else {
        format!("end {reason}")
    };
    write_line(output, &text)?;
    Ok(status)
}

enum TabRead {
    Complete(Vec<wire::Tabs>),
    End(wire::End),
}

fn read_tabs(
    stream: &mut std::os::unix::net::UnixStream,
    stdout: &Output,
    snapshot: Option<&wire::WindowSnapshot>,
    deadline: Option<Instant>,
) -> std::io::Result<TabRead> {
    let mut groups: Vec<wire::Tabs> = Vec::new();
    let mut terminals = 0;
    for _ in 0..snapshot.map_or(0, |snapshot| snapshot.tab_messages) {
        let group = match read_message(stream, stdout, deadline)? {
            wire::SubscriptionMessage::Tabs(group) => group,
            wire::SubscriptionMessage::End(end) => return Ok(TabRead::End(end)),
            _ => return Err(invalid("expected TABS")),
        };
        terminals += group
            .tabs
            .iter()
            .map(|tab| {
                tab.columns
                    .iter()
                    .map(|column| column.panes.len())
                    .sum::<usize>()
                    + tab.popups.len()
            })
            .sum::<usize>();
        if terminals > wire::MAX_SESSIONS
            || groups.iter().any(|old| old.workspace == group.workspace)
            || !snapshot
                .unwrap()
                .workspaces
                .iter()
                .any(|entry| entry.workspace.id == group.workspace)
        {
            return Err(invalid("invalid snapshot tab groups"));
        }
        groups.push(group);
    }
    Ok(TabRead::Complete(groups))
}

/// `pane send --if-agent` (EON-C36): a new subscription's first snapshot must show an agent in
/// `id`. The read ends within the age that makes a state stale, so no send hangs on it.
pub(super) fn has_agent(socket: &Path, caller: Option<String>, id: &str) -> Result<(), Failure> {
    let (stdout, deadline) = (Output::default(), Some(Instant::now() + STALE_AFTER));
    let read = || {
        let (after, mut filter) = (None, Filter::default());
        filter.targets.push(id.into());
        let (id, action) = (request_id(), Action::Subscribe { filter, after });
        let request = wire::encode_request(&wire::Request { id, caller, action });
        let stream = endpoint::connect_control(socket);
        let mut stream = stream.map_err(|error| invalid(&error.detail))?;
        stream.write_all(&request.map_err(std::io::Error::other)?)?;
        let head = match read_message(&mut stream, &stdout, deadline)? {
            wire::SubscriptionMessage::Subscribed(head) => head,
            wire::SubscriptionMessage::Failure(failure) => return Ok(Err(failure)),
            _ => return Err(invalid("expected SUBSCRIBED")),
        };
        match read_tabs(&mut stream, &stdout, head.snapshot.as_ref(), deadline)? {
            TabRead::Complete(tabs) => Ok(Ok((head, tabs))),
            TabRead::End(_) => Err(invalid("the window ended")),
        }
    };
    let (head, tabs) = read().unwrap_or_else(|error| {
        let detail = format!("cannot tell whether an agent is in {id}: {error}");
        Err(failure("supervisor-unavailable", detail))
    })?;
    let detail = "Eon sees no agent there; one without a state or started with exec is not seen";
    let there = agent_there(&head, &tabs, id).then_some(());
    there.ok_or_else(|| failure("no-agent", detail))
}

/// Whether `target`, unless it is the caller's own, has a fresh state and, as a pane, is busy:
/// an idle shell keeps the state of an agent that was killed.
fn agent_there(head: &wire::Subscribed, tabs: &[wire::Tabs], target: &str) -> bool {
    let mut busy = head.snapshot.iter().flat_map(|state| &state.busy).flatten();
    let own = head.caller.as_ref().map(|own| &own.terminal);
    holders(tabs).any(|(id, terminal, state)| {
        let record = state.as_ref().and_then(|state| state.record.as_ref());
        id == target
            && record.is_some_and(|record| !record.stale)
            && own != Some(terminal)
            && (id.starts_with('u') || busy.any(|entry| entry.target.terminal == *terminal))
    })
}

fn counts(
    kind: &str,
    seq: u64,
    stream: &str,
    snapshot: Option<&wire::WindowSnapshot>,
    tabs: &[wire::Tabs],
) -> String {
    let tab_count: usize = tabs.iter().map(|group| group.tabs.len()).sum();
    let terminals: usize = tabs
        .iter()
        .flat_map(|group| &group.tabs)
        .map(|tab| {
            tab.columns
                .iter()
                .map(|column| column.panes.len())
                .sum::<usize>()
                + tab.popups.len()
        })
        .sum();
    format!(
        "{seq} {kind} {stream} sessions={} tabs={tab_count} terminals={terminals}",
        snapshot.map_or(0, |state| state.workspaces.len())
    )
}

fn entry_json(entry: &wire::WorkspaceEntry) -> impl Serialize {
    object! {
        #[serde(flatten)]
        session: projection::workspace_json(&entry.workspace, entry.workspace.recency == 0),
        active_tab: &entry.active_tab,
    }
}
fn queue_json(queue: &[wire::QueueItem]) -> impl Serialize {
    queue
        .iter()
        .map(|entry| {
            object! {
                session_id: &entry.workspace, tab_id: &entry.tab, target: &entry.target,
                state: projection::attention_name(entry.state),
            }
        })
        .collect::<Vec<_>>()
}
/// A snapshot's window state, every key null for a resumed stream.
fn state_json<'a>(
    snapshot: Option<&'a wire::WindowSnapshot>,
    tabs: &'a [wire::Tabs],
) -> impl Serialize {
    object! {
        created_build: snapshot.map(|snapshot| &snapshot.created_build),
        active_build: snapshot.map(|snapshot| &snapshot.active_build),
        recovery: snapshot.and_then(|s| s.recovery.as_ref()).map(projection::recovery_json),
        checkpoint_failure: snapshot.and_then(|s| s.checkpoint_failure.as_ref()).map(projection::failure_object),
        sessions: snapshot
            .map(|snapshot| snapshot.workspaces.iter().map(entry_json).collect::<Vec<_>>()),
        tabs: snapshot.map(|_| tabs.iter()
            .flat_map(|group| group.tabs.iter().map(|tab| object! {
                #[serde(flatten)] tab: projection::tab_json(tab), session_id: &group.workspace,
            }))
            .collect::<Vec<_>>()),
        attention_queue: snapshot.map(|snapshot| queue_json(&snapshot.attention_queue)),
        busy: snapshot.map(|snapshot| snapshot.busy.as_ref()
            .map(|terminals| projection::busy_json(terminals, 0, true))),
    }
}

fn event_line(event: &wire::Event, json: bool) -> String {
    use projection::human_attention;
    use wire::{Change, PaneChange as P, PopupChange as U, TabChange as T, WorkspaceChange as W};
    let (kind, name) = match &event.change {
        Change::Workspace { change, .. } => (
            "session",
            match change {
                W::Created => "session-created",
                W::Renamed => "session-renamed",
                W::Closed => "session-closed",
                W::Shown => "session-shown",
                W::Registered => "session-registered",
                W::RegistrationFailed => "session-registration-failed",
            },
        ),
        Change::Tab { change, .. } => (
            "tab",
            match change {
                T::Created => "tab-created",
                T::Moved => "tab-moved",
                T::Directory => "tab-directory",
                T::Closed => "tab-closed",
                T::Activated => "tab-activated",
            },
        ),
        Change::Pane { change, .. } => (
            "pane",
            match change {
                P::Created => "pane-created",
                P::Moved => "pane-moved",
                P::Renamed => "pane-renamed",
                P::Ended => "pane-ended",
                P::Closed => "pane-closed",
                P::Selected => "pane-selected",
            },
        ),
        Change::Popup { change, .. } => (
            "popup",
            match change {
                U::Created => "popup-created",
                U::Shown => "popup-shown",
                U::Hidden => "popup-hidden",
                U::Closed => "popup-closed",
            },
        ),
        Change::Attention { .. } => ("attention", "attention"),
        Change::Queue(_) => ("queue", "queue"),
        Change::Busy { .. } => ("busy", "busy"),
        Change::RecoveryDegraded(_) => ("recovery", "recovery-degraded"),
        Change::CheckpointFailed(_) => ("checkpoint", "checkpoint-failed"),
    };
    if json {
        return event_json(event, kind, name);
    }
    let mut output = format!("{} {name}", event.seq);
    match &event.change {
        Change::Workspace { workspace, .. } => {
            output.push_str(&format!(" session={}", workspace.workspace.id));
        }
        Change::Tab { workspace, tab, .. } => {
            output.push_str(&format!(" session={workspace} tab={}", tab.id));
        }
        Change::Pane {
            workspace,
            tab,
            pane,
            ..
        } => {
            output.push_str(&format!(
                " session={workspace} tab={tab} pane={} terminal={}",
                pane.id, pane.session
            ));
        }
        Change::Popup {
            workspace,
            tab,
            popup,
            ..
        } => {
            output.push_str(&format!(
                " session={workspace} tab={tab} popup={} terminal={}",
                popup.id, popup.session
            ));
        }
        Change::Attention {
            target, attention, ..
        } => {
            target_fields(&mut output, target);
            output.push(' ');
            output.push_str(&human_attention(attention.as_ref()));
        }
        Change::Queue(queue) => output.push_str(&format!(" targets={}", queue.len())),
        Change::RecoveryDegraded(r) => {
            output.push_str(&format!(" {} {}", r.code, r.detail.escape_debug()))
        }
        Change::CheckpointFailed(f) => {
            output.push_str(&format!(" {} {}", f.code, f.detail.escape_debug()))
        }
        Change::Busy { target, busy, name } => {
            target_fields(&mut output, target);
            output.push_str(&format!(" busy={busy}"));
            if let Some(name) = name {
                output.push_str(&format!(" name={}", name.escape_debug()));
            }
        }
    }
    output
}
/// An attention or busy event's terminal by its IDs, `pane_id` or `popup_id` null.
fn target_ids_json(target: &wire::TerminalTarget) -> impl Serialize {
    let (pane_id, popup_id) = projection::target_ids(&target.id);
    object! {
        session_id: &target.workspace, tab_id: &target.tab, pane_id, popup_id,
        terminal: &target.terminal,
    }
}
/// An event frame (EON-C39): entity IDs and entity objects never share a key.
fn event_json(event: &wire::Event, kind: &str, name: &str) -> String {
    use projection::{attention_json, attention_name};
    use wire::Change;
    let head = object! { schema_version: 1, r#type: "event", seq: event.seq, kind, event: name };
    match &event.change {
        Change::Workspace { workspace, .. } => json_text(&object! {
            #[serde(flatten)] head, session_id: &workspace.workspace.id,
            session: entry_json(workspace),
        }),
        Change::Tab {
            workspace,
            tab,
            tabs,
            ..
        } => json_text(&object! {
            #[serde(flatten)] head, session_id: workspace, tab_id: &tab.id,
            tab: projection::tab_json(tab),
            #[serde(flatten)] tab_ids: tabs.as_ref().map(|tab_ids| object! { tab_ids }),
        }),
        Change::Pane {
            workspace,
            tab,
            pane,
            column,
            expanded,
            columns,
            ..
        } => json_text(&object! {
            #[serde(flatten)] head, session_id: workspace, tab_id: tab, pane_id: &pane.id,
            terminal: &pane.session, pane: projection::pane_json(pane, *column, *expanded),
            columns: columns.iter()
                .map(|column| object! { panes: &column.panes, expanded: &column.expanded })
                .collect::<Vec<_>>(),
        }),
        Change::Popup {
            workspace,
            tab,
            popup,
            chosen,
            ..
        } => json_text(&object! {
            #[serde(flatten)] head, session_id: workspace, tab_id: tab, popup_id: &popup.id,
            terminal: &popup.session, popup: projection::snapshot_popup_json(popup, *chosen),
        }),
        Change::Attention {
            target,
            previous,
            attention,
            closed,
        } => json_text(&object! {
            #[serde(flatten)] head, #[serde(flatten)] target: target_ids_json(target),
            previous: previous.map(attention_name), attention: attention_json(attention.as_ref()),
            #[serde(flatten)] closed: closed.then(|| object! { closed }),
        }),
        Change::Queue(queue) => json_text(&object! {
            #[serde(flatten)] head, attention_queue: queue_json(queue),
        }),
        Change::RecoveryDegraded(r) => json_text(&object! {
            #[serde(flatten)] head, recovery: projection::recovery_json(r),
        }),
        Change::CheckpointFailed(f) => json_text(&object! {
            #[serde(flatten)] head, error: projection::failure_object(f),
        }),
        Change::Busy { target, busy, name } => json_text(&object! {
            #[serde(flatten)] head, #[serde(flatten)] target: target_ids_json(target),
            is_busy: busy, #[serde(flatten)] name: busy.then(|| object! { name }),
        }),
    }
}
fn target_fields(output: &mut String, target: &wire::TerminalTarget) {
    let (noun, id) = match &target.id {
        wire::TargetId::Pane(id) => ("pane", id),
        wire::TargetId::Popup(id) => ("popup", id),
    };
    output.push_str(&format!(
        " session={} tab={} {noun}={id} terminal={}",
        target.workspace, target.tab, target.terminal
    ));
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use wire::SubscriptionMessage as M;
    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    struct Fails(i32);
    impl Write for Fails {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from_raw_os_error(self.0))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // EON-C10/EON-C39: stdout's reader leaving ends with 0, even as a failed write to a
    // closed socket, or to an unwatched descriptor (`/dev/tty` on Darwin; a socket stands in
    // here) whose poll reports the hangup; another failed stdout write with 1, even EIO on a
    // character device that is still open; and a broken event connection (even a broken
    // pipe) with 4. Stop keeps stdout's own error.
    #[test]
    fn stream_errors_keep_their_source() {
        use libc::{EIO, ENOSPC, EPIPE};
        let (peer, socket) = std::os::unix::net::UnixStream::pair().unwrap();
        drop(peer);
        let null = std::fs::File::open("/dev/null").unwrap();
        let outputs = [
            Output::default(),
            Output::watch(socket.as_fd()).unwrap(),
            Output::watch(null.as_fd()).unwrap(),
            Output {
                device: Some(socket.as_fd()),
                ..Output::default()
            },
        ];
        assert!(outputs[2].device.is_some() && outputs[1].device.is_none());
        for (stdout, connection, output, status) in [
            (Some(EPIPE), None, 0, 0),
            (Some(ENOSPC), None, 0, 1),
            (Some(ENOSPC), None, 1, 0),
            (Some(EIO), None, 2, 1),
            (Some(EIO), None, 3, 0),
            (Some(EIO), None, 0, 1),
            (None, Some(EPIPE), 0, 4),
        ] {
            endpoint::STDOUT.store(endpoint::STDOUT_STREAM, Relaxed);
            let result = match (stdout, connection) {
                (Some(errno), _) => write_line(&mut Fails(errno), "x").map(|()| 0),
                (_, errno) => Err(std::io::Error::from_raw_os_error(errno.unwrap())),
            };
            let code =
                stream_result(result, &outputs[output]).unwrap_or_else(|error| error.status.into());
            assert_eq!(code, status, "{stdout:?} {connection:?} {output}");
            let stop = endpoint::stdout_intact("stop".into());
            assert_eq!(stop.is_err(), stdout.is_some_and(|errno| errno != EPIPE));
        }
        endpoint::STDOUT.store(0, Relaxed);
    }
    #[test]
    fn filters_are_distinct_and_resume_is_strict() {
        let options = parse(&args(&[
            "events",
            "--session",
            "name:main",
            "--session",
            "name:main",
            "--tab",
            "t2",
            "--tab",
            "t2",
            "--kind",
            "attention",
            "--kind",
            "attention",
            "--state",
            "needs-input",
            "--state",
            "needs-input",
            "--target",
            "p2",
            "--target",
            "p2",
            "--after",
            "stream:9",
            "--json",
        ]))
        .unwrap();
        assert_eq!(
            options.filter.workspaces,
            [SessionTarget::Name("main".into())]
        );
        assert_eq!(options.filter.tabs, ["t2"]);
        assert_eq!(options.filter.targets, ["p2"]);
        assert_eq!(options.filter.kinds, [EventKind::Attention]);
        assert_eq!(options.filter.states, [AttentionState::NeedsInput]);
        assert_eq!(options.after.unwrap().seq, 9);
        for words in [
            vec!["--after", "s:+1"],
            vec!["--after", "s:1:2"],
            vec!["--after", ":1"],
            vec!["--after", "s:18446744073709551616"],
            vec!["--after", "s:"],
            vec!["--kind", "workspace"],
            vec!["--workspace", "s1"],
            vec!["--generation", "g1"],
            vec!["--state", "needs_input"],
            vec!["--tab"],
            vec!["--json", "--json"],
        ] {
            let mut command = vec!["events"];
            command.extend(words);
            assert_eq!(
                parse(&args(&command)).err().unwrap().status,
                2,
                "{command:?}"
            );
        }
    }
    fn run(messages: &[wire::SubscriptionMessage], json: bool) -> std::io::Result<(i32, String)> {
        let result = feed(messages, &mut |output, errors, item| {
            print(json, output, errors, item)
        });
        result.map(|(status, output, _)| (status, output))
    }
    /// The status, stdout and stderr of `take` reading `messages` over a socket.
    fn feed(
        messages: &[wire::SubscriptionMessage],
        take: Take,
    ) -> std::io::Result<(i32, String, String)> {
        let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair()?;
        let frames = messages
            .iter()
            .map(|message| wire::encode_subscription_message(message).unwrap())
            .collect::<Vec<_>>();
        let sender = thread::spawn(move || {
            for frame in frames {
                if writer.write_all(&frame).is_err() {
                    break;
                }
            }
        });
        let (mut output, mut errors) = (Vec::new(), Vec::new());
        let stdout = Output::default();
        let result = consume(&mut reader, &mut output, &mut errors, &stdout, None, take);
        // A sink that ends early leaves the writer its unread frames.
        drop(reader);
        sender.join().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        result.map(|status| (status, text(output), text(errors)))
    }
    fn target(id: wire::TargetId) -> wire::TerminalTarget {
        wire::TerminalTarget {
            workspace: "s1".into(),
            tab: "t1".into(),
            id,
            terminal: "terminal-1".into(),
        }
    }
    fn subscribed(snapshot: Option<wire::WindowSnapshot>) -> wire::SubscriptionMessage {
        wire::SubscriptionMessage::Subscribed(wire::Subscribed {
            stream: "stream".into(),
            seq: 0,
            generation: "g1-00000000000000000000000000000001".into(),
            window: None,
            caller: Some(target(wire::TargetId::Pane("p1".into()))),
            snapshot,
        })
    }
    /// A window with each nested shape its state can hold: a UTF-8 and a raw-byte
    /// directory, a queued target and a busy popup.
    fn state() -> (wire::WindowSnapshot, wire::Tabs) {
        use super::super::super::events::tests::{pane, tab};
        let entry = wire::WorkspaceEntry {
            workspace: wire::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some("ps-0123456789abcdef0123456789abcdef0000000000000001".into()),
                registration_error: None,
                name: Some("a\"b".into()),
                tab_count: 2,
                attention: None,
                recency: 0,
            },
            active_tab: "t1".into(),
        };
        let mut tabs = wire::Tabs {
            workspace: "s1".into(),
            tabs: [("t1", "p1", "terminal-1"), ("t2", "p2", "terminal-2")]
                .map(|(id, p, terminal)| tab(id, vec![vec![pane(p, terminal)]], vec![]))
                .into(),
        };
        tabs.tabs[0].columns[0].panes[0].tag = Some("work \"🦀\"".into());
        tabs.tabs[1].directory = b"/\xff".to_vec();
        let snapshot = wire::WindowSnapshot {
            checkpoint_failure: None,
            recovery: None,
            created_build: "g1-00000000000000000000000000000002".into(),
            active_build: "g1-00000000000000000000000000000003".into(),
            workspaces: vec![entry],
            attention_queue: vec![wire::QueueItem {
                workspace: "s1".into(),
                tab: "t1".into(),
                target: "p1".into(),
                state: AttentionState::Error,
            }],
            busy: Some(vec![wire::BusyTerminal {
                target: target(wire::TargetId::Popup("u1".into())),
                name: "make".into(),
            }]),
            tab_messages: 1,
        };
        (snapshot, tabs)
    }
    /// A whole stream: a snapshot and an overflow gap, each with its tabs, then `end`.
    fn stream(end: wire::End) -> [wire::SubscriptionMessage; 5] {
        use wire::SubscriptionMessage as M;
        let (snapshot, tabs) = state();
        let (seq, reason) = (3, wire::GapReason::Overflow);
        let (first, tabs) = (subscribed(Some(snapshot.clone())), || M::Tabs(tabs.clone()));
        let gap = M::Gap(wire::Gap {
            seq,
            reason,
            snapshot,
        });
        [first, tabs(), gap, tabs(), M::End(end)]
    }
    /// The JSON line of one event of every change the wire carries (EON-C39).
    fn event_lines() -> Vec<String> {
        use super::super::super::events::tests::{pane, popup};
        use wire::{Change, PaneChange as P, PopupChange as U};
        use wire::{TabChange as T, WorkspaceChange as W};
        let (snapshot, tabs) = state();
        let session = |change| Change::Workspace {
            change,
            workspace: snapshot.workspaces[0].clone(),
        };
        let tab = |change: T| Change::Tab {
            change,
            workspace: "s1".into(),
            tab: tabs.tabs[usize::from(change.carries_order())].clone(), // t2 has raw bytes
            tabs: change.carries_order().then(|| vec!["t2".into()]),
        };
        let pane = |change| Change::Pane {
            change,
            workspace: "s1".into(),
            tab: "t1".into(),
            pane: pane("p1", "terminal-1"),
            column: 1,
            expanded: true,
            columns: vec![wire::ColumnOrder {
                panes: vec!["p1".into()],
                expanded: "p1".into(),
            }],
        };
        let popup = |change| Change::Popup {
            change,
            workspace: "s1".into(),
            tab: "t1".into(),
            popup: popup("u1", "git", "terminal-1"),
            chosen: true,
        };
        let busy = |busy: bool| Change::Busy {
            target: target(wire::TargetId::Popup("u1".into())),
            busy,
            name: busy.then(|| "make".into()),
        };
        let mut changes = vec![
            Change::Queue(snapshot.attention_queue.clone()),
            Change::Attention {
                target: target(wire::TargetId::Pane("p1".into())),
                previous: None,
                attention: None,
                closed: false,
            },
            busy(true),
            busy(false),
        ];
        changes.extend([W::Created, W::Renamed, W::Closed, W::Shown].map(&session));
        changes.extend([W::Registered, W::RegistrationFailed].map(session));
        changes.extend([T::Created, T::Moved, T::Directory, T::Closed, T::Activated].map(tab));
        changes.extend([P::Created, P::Moved, P::Renamed, P::Ended].map(&pane));
        changes.extend([P::Closed, P::Selected].map(pane));
        changes.extend([U::Created, U::Shown, U::Hidden, U::Closed].map(popup));
        let line = |(change, seq)| event_line(&wire::Event { seq, change }, true);
        changes.into_iter().zip(1..).map(line).collect()
    }
    /// Every frame type, end reason and event name as this build prints it, parsed, for
    /// EON-C37's compatibility fixture.
    pub(in super::super) fn samples() -> Vec<serde_json::Value> {
        use wire::{End, SubscriptionMessage as M};
        let generation = "g1-00000000000000000000000000000001".into();
        let mut streams = vec![stream(End::Ended { generation }).to_vec()];
        for end in [End::TargetsGone, End::TooSlow, End::Updating] {
            streams.push(vec![subscribed(None), M::End(end)]);
        }
        streams.push(vec![M::Failure(failure("subscriber-limit", "full"))]);
        let lines = streams.iter().map(|stream| run(stream, true).unwrap().1);
        let lines = lines.collect::<String>();
        let lines = lines.lines().map(str::to_owned).chain(event_lines());
        lines
            .map(|line| serde_json::from_str(&line).unwrap())
            .collect()
    }
    // EON-C39: an event's root names an entity's object by the entity and its ID by an
    // `_id` key, so no key changes JSON type by kind (`tabs` and `busy` are retired names).
    #[test]
    fn event_roots_keep_entity_objects_apart_from_their_ids() {
        for line in event_lines() {
            let event: serde_json::Value = serde_json::from_str(&line).unwrap();
            let objects = ["session", "tab", "pane", "popup", "tabs", "busy"];
            let wrong = |key: &&str| event.get(key).is_some_and(|value| !value.is_object());
            assert_eq!(objects.into_iter().find(wrong), None, "{line}");
            assert!(event["is_busy"] != false || event.get("name").is_none());
        }
        assert!(event_lines().concat().contains(r#""p1","popup_id":null"#)); // pane_id
    }
    #[test]
    fn stream_joins_tabs_handles_gaps_resume_ends_and_truncation() {
        use wire::SubscriptionMessage as M;
        let messages = stream(wire::End::TargetsGone);
        let tabs = state().1;
        let (status, output) = run(&messages, true).unwrap();
        assert_eq!(status, 0);
        let state = concat!(
            r#""created_build":"g1-00000000000000000000000000000002","#,
            r#""active_build":"g1-00000000000000000000000000000003","recovery":null,"checkpoint_failure":null,"sessions":[{"id":"s1","#,
            r#""persistent_id":"ps-0123456789abcdef0123456789abcdef0000000000000001","#,
            r#""registration_error":null,"name":"a\"b","shown":true,"tabs":2,"attention":null,"#,
            r#""recency":0,"active_tab":"t1"}],"tabs":[{"id":"t1","directory":"/home","#,
            r#""pending":false,"content_state":"normal","inert_reason":null,"selected_pane":"p1","selected_popup":null,"attention_rollup":null,"#,
            r#""panes":[{"id":"p1","column":1,"expanded":true,"terminal":"terminal-1","#,
            r#""live":true,"label":"p1","pinned_name":null,"#,
            r#""tag":"work \"🦀\"","state":"live","stopped_reason":null,"attention":null}],"popups":[],"session_id":"s1"},"#,
            r#"{"id":"t2","directory":[47,255],"pending":false,"content_state":"normal","inert_reason":null,"selected_pane":"p2","#,
            r#""selected_popup":null,"attention_rollup":null,"panes":[{"id":"p2","column":1,"#,
            r#""expanded":true,"terminal":"terminal-2","live":true,"label":"p2","pinned_name":null,"#,
            r#""tag":null,"state":"live","stopped_reason":null,"attention":null}],"popups":[],"session_id":"s1"}],"attention_queue":["#,
            r#"{"session_id":"s1","tab_id":"t1","target":"p1","state":"error"}],"busy":{"terminals":["#,
            r#"{"session":"s1","tab":"t1","pane":null,"popup":"u1","terminal":"terminal-1","#,
            r#""name":"make"}],"omitted":0}"#
        );
        // The window ID is the default namespace's lifetime digits, in the gap too (EON-C23).
        let window = r#""generation":"g1-00000000000000000000000000000001","window":"w-g1-00000000000000000000000000000001""#;
        let caller = r#""caller":{"terminal":"terminal-1","tab":"t1","pane":"p1","popup":null}"#;
        assert_eq!(
            output,
            format!(
                "{{\"schema_version\":1,\"type\":\"snapshot\",\"stream\":\"stream\",\"seq\":0,\
                 \"resumed\":false,{window},{caller},{state}}}\n{{\"schema_version\":1,\
                 \"type\":\"gap\",\"seq\":3,\"reason\":\"overflow\",\"snapshot\":{{{window},{state}}}}}\n\
                 {{\"schema_version\":1,\"type\":\"end\",\"reason\":\"targets-gone\"}}\n"
            )
        );
        let (_, human) = run(&messages, false).unwrap();
        assert!(human.contains("0 snapshot stream sessions=1 tabs=2 terminals=2\n"));
        assert!(human.contains("3 gap stream sessions=1 tabs=2 terminals=2\n"));
        assert!(human.ends_with("end targets-gone\n"));
        for (end, status, reason) in [
            (wire::End::TooSlow, 1, "too-slow"),
            (wire::End::Updating, 1, "updating"),
            (
                wire::End::Ended {
                    generation: "g1-00000000000000000000000000000001".into(),
                },
                0,
                "ended",
            ),
        ] {
            let (code, output) = run(&[subscribed(None), M::End(end)], true).unwrap();
            assert_eq!(code, status);
            assert!(output.contains(&format!("\"reason\":\"{reason}\"")));
            assert!(output.contains("\"resumed\":true"));
            assert!(output.contains("\"tabs\":null"));
        }
        for (code, expected) in [
            ("subscriber-limit", 1),
            ("unknown-caller", 3),
            ("ambiguous-session", 1),
            ("ambiguous-window", 1),
            ("stop-incomplete", 4),
            ("unavailable", 4),
            ("malformed-action", 4),
        ] {
            let refusal = format!(
                r#"{{"schema_version":1,"type":"refusal","error":{{"code":"{code}","detail":"refused"}}}}"#
            );
            let output = run(&[M::Failure(failure(code, "refused"))], true).unwrap();
            assert_eq!(output, (expected, refusal + "\n"));
        }
        let ended = wire::End::Ended {
            generation: "g1-00000000000000000000000000000001".into(),
        };
        for (end, expected, reason) in [
            (wire::End::TargetsGone, 0, r#""targets-gone""#),
            (
                ended,
                0,
                r#""ended","generation":"g1-00000000000000000000000000000001""#,
            ),
            (wire::End::TooSlow, 1, r#""too-slow""#),
            (wire::End::Updating, 1, r#""updating""#),
        ] {
            let end_line = format!(r#"{{"schema_version":1,"type":"end","reason":{reason}}}"#);
            let (code, output) = run(&[messages[0].clone(), M::End(end.clone())], true).unwrap();
            assert_eq!(code, expected);
            assert_eq!(output, end_line.clone() + "\n", "partial snapshot written");
            let (code, output) =
                run(&[subscribed(None), messages[2].clone(), M::End(end)], true).unwrap();
            assert_eq!(code, expected);
            let lines = output.lines().collect::<Vec<_>>();
            assert_eq!(lines.len(), 2, "partial gap snapshot was written");
            let snapshot = r#"{"schema_version":1,"type":"snapshot","#;
            assert!(lines[0].starts_with(snapshot), "{output}");
            assert!(lines[0].contains(r#","resumed":true,"#), "{output}");
            assert_eq!(lines[1], end_line);
        }
        // A connection lost before any frame leaves its failure to EON-C10's stdout object;
        // after the snapshot, even inside a gap, it goes to stderr alone (EON-C39).
        for (sent, streaming) in [
            (&messages[..1], false),
            (&[M::Tabs(tabs.clone())], false),
            (&[subscribed(None)], true),
            (&[subscribed(None), M::Tabs(tabs)], true),
            (&[subscribed(None), messages[2].clone()], true),
        ] {
            endpoint::STDOUT.store(0, Relaxed);
            assert!(run(sent, true).is_err());
            let streamed = endpoint::STDOUT.load(Relaxed) == endpoint::STDOUT_STREAM;
            assert_eq!(streamed, streaming, "{sent:?}");
        }
    }
    #[test]
    fn attention_json_keeps_untrusted_text_while_human_output_limits_it() {
        use wire::{Attention, AttentionKind, AttentionRecord, Change, Event, TargetId};
        let mut event = Event {
            seq: 5,
            change: Change::Attention {
                target: target(TargetId::Popup("u2".into())),
                previous: Some(AttentionState::Working),
                attention: Some(Attention {
                    state: AttentionState::NeedsInput,
                    record: Some(AttentionRecord {
                        app: "claude".into(),
                        name: "agent\nname".into(),
                        kind: Some(AttentionKind::Question),
                        progress: None,
                        title: "untrusted title".into(),
                        message: "line\nquestion?".into(),
                        changed_at: 7,
                        stale: false,
                        others: 0,
                    }),
                }),
                closed: false,
            },
        };
        let line = event_line(&event, true);
        assert_eq!(
            line,
            concat!(
                r#"{"schema_version":1,"type":"event","seq":5,"kind":"attention","event":"attention","#,
                r#""session_id":"s1","tab_id":"t1","pane_id":null,"popup_id":"u2","terminal":"terminal-1","previous":"working","#,
                r#""attention":{"state":"needs-input","app":"claude","name":"agent\nname","#,
                r#""kind":"question","progress":null,"title":"untrusted title","#,
                r#""message":"line\nquestion?","changed_at":7,"stale":false,"others":0}}"#
            )
        );
        let human = event_line(&event, false);
        assert!(human.contains("5 attention session=s1 tab=t1 popup=u2 terminal=terminal-1"));
        assert!(human.contains("app=claude"));
        assert!(!human.contains('\n'));
        assert!(!human.contains("untrusted title"));
        assert!(!human.contains("question?"));
        // Only a close's report carries `closed`.
        if let Change::Attention { closed, .. } = &mut event.change {
            *closed = true;
        }
        assert!(event_line(&event, true).ends_with(r#""others":0},"closed":true}"#));
    }
    #[test]
    fn outputs_are_watched_per_platform_and_a_gone_reader_closes_them() {
        use rustix::{fs::OFlags, pty::OpenptFlags};
        let root = super::super::super::supervisor::temporary_directory();
        let file = std::fs::File::create(root.join("output")).unwrap();
        let output = Output::watch(file.as_fd()).unwrap();
        assert_eq!(output.fd.is_none(), cfg!(target_vendor = "apple"));
        assert!(!output.closed().unwrap());
        std::fs::remove_dir_all(root).unwrap();
        let (reader, writer) = std::io::pipe().unwrap();
        let (peer, socket) = std::os::unix::net::UnixStream::pair().unwrap();
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
        // Atomic where the platform allows; Darwin's posix_openpt takes no CLOEXEC.
        #[cfg(target_os = "linux")]
        let flags = flags | OpenptFlags::CLOEXEC;
        let leader = rustix::pty::openpt(flags).unwrap();
        #[cfg(not(target_os = "linux"))]
        rustix::io::fcntl_setfd(&leader, rustix::io::FdFlags::CLOEXEC).unwrap();
        rustix::pty::grantpt(&leader).unwrap();
        rustix::pty::unlockpt(&leader).unwrap();
        let name = rustix::pty::ptsname(&leader, Vec::new()).unwrap();
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let terminal = rustix::fs::open(name, flags, rustix::fs::Mode::empty()).unwrap();
        let typed = || assert_eq!(rustix::io::write(&leader, b"typed\n"), Ok(6));
        typed();
        let outputs = [writer.as_fd(), socket.as_fd(), terminal.as_fd()].map(Output::watch);
        let outputs = outputs.map(Result::unwrap);
        // Input typed at the terminal, before the watch or during it, never reads
        // as a gone reader, and once seen leaves poll nothing to wake for.
        for typing in [false, true] {
            if typing {
                typed();
            }
            for output in &outputs {
                assert!(!output.closed().unwrap());
                let mut ready = [output.poll().unwrap()];
                assert_eq!(poll(&mut ready, Some(&Timespec::default())), Ok(0));
            }
        }
        drop((reader, peer, leader));
        // A child that a parallel test forks holds the peers until it execs.
        let closed = || outputs.iter().all(|output| output.closed().unwrap());
        let what = "the gone reader never closed the output";
        crate::test_support::wait_until(what, std::time::Duration::from_secs(5), closed);
        assert!(closed(), "a hangup once seen stays seen");
    }
    #[test]
    fn a_reader_that_only_stops_writing_still_receives_the_stream() {
        use std::io::Read;
        use wire::SubscriptionMessage as M;
        let (mut peer, socket) = std::os::unix::net::UnixStream::pair().unwrap();
        let output = Output::watch(socket.as_fd()).unwrap();
        peer.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(!output.closed().unwrap());
        let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
        for message in [subscribed(None), M::End(wire::End::TooSlow)] {
            writer
                .write_all(&wire::encode_subscription_message(&message).unwrap())
                .unwrap();
        }
        let status = consume(
            &mut reader,
            &mut &socket,
            &mut Vec::new(),
            &output,
            None,
            &mut |output, errors, item| print(true, output, errors, item),
        )
        .unwrap();
        assert_eq!(status, 1);
        drop(socket);
        let mut received = String::new();
        peer.read_to_string(&mut received).unwrap();
        assert_eq!(received.lines().count(), 2, "{received}");
        assert!(received.ends_with("\"reason\":\"too-slow\"}\n"));
    }
    #[test]
    fn a_reader_that_stops_writing_and_then_closes_ends_the_stream() {
        use std::io::Read;
        use std::sync::atomic::{AtomicBool, Ordering};
        // A frame far longer than what arrives of it in the test.
        let frame = wire::encode_subscription_message(&wire::SubscriptionMessage::Failure(
            failure("unavailable", "x".repeat(4000)),
        ))
        .unwrap();
        for dribbling in [false, true] {
            let (mut peer, socket) = std::os::unix::net::UnixStream::pair().unwrap();
            peer.shutdown(std::net::Shutdown::Write).unwrap();
            let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            writer
                .write_all(&wire::encode_subscription_message(&subscribed(None)).unwrap())
                .unwrap();
            let (done, finished) = std::sync::mpsc::channel();
            let stream = thread::spawn(move || {
                let output = Output::watch(socket.as_fd()).unwrap();
                // As Darwin's hangup for that half-close leaves it, so Linux, which
                // would report the full close itself, proves the probe too.
                output.probe_at.set(Some(Instant::now()));
                let result = consume(
                    &mut reader,
                    &mut &socket,
                    &mut Vec::new(),
                    &output,
                    None,
                    &mut |output, errors, item| print(true, output, errors, item),
                );
                done.send(stream_result(result, &output).map_err(|error| error.status))
                    .unwrap();
            });
            peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut snapshot = Vec::new();
            let mut byte = [0];
            while !snapshot.ends_with(b"\n") {
                peer.read_exact(&mut byte).unwrap();
                snapshot.push(byte[0]);
            }
            assert!(snapshot.starts_with(b"{\"schema_version\":1,\"type\":\"snapshot\""));
            drop(peer);
            // The event socket stays open, quiet or dribbling a frame faster
            // than the probe interval: only the closed reader can end it.
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let dribble = thread::spawn({
                let (frame, stop) = (frame.clone(), stop.clone());
                move || {
                    for byte in frame.iter().filter(|_| dribbling) {
                        if stop.load(Ordering::Relaxed) || writer.write_all(&[*byte]).is_err() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                    writer
                }
            });
            let ended = finished.recv_timeout(Duration::from_secs(2));
            stop.store(true, Ordering::Relaxed);
            drop(dribble.join().unwrap());
            assert_eq!(ended.unwrap(), Ok(0), "dribbling={dribbling}");
            stream.join().unwrap();
        }
    }
    #[test]
    fn refusals_use_stderr_and_truncated_ends_are_connection_loss() {
        use wire::SubscriptionMessage as M;
        let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
        writer
            .write_all(
                &wire::encode_subscription_message(&M::Failure(failure(
                    "subscriber-limit",
                    "full",
                )))
                .unwrap(),
            )
            .unwrap();
        let (mut output, mut errors) = (Vec::new(), Vec::new());
        assert_eq!(
            consume(
                &mut reader,
                &mut output,
                &mut errors,
                &Output::default(),
                None,
                &mut |output, errors, item| print(false, output, errors, item)
            )
            .unwrap(),
            1
        );
        assert!(output.is_empty());
        assert!(
            String::from_utf8(errors)
                .unwrap()
                .contains("subscriber-limit")
        );
        let end = wire::encode_subscription_message(&M::End(wire::End::TooSlow)).unwrap();
        for cut in [0, wire::HEADER_BYTES / 2, end.len() - 1, end.len()] {
            let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            writer
                .write_all(&wire::encode_subscription_message(&subscribed(None)).unwrap())
                .unwrap();
            writer.write_all(&end[..cut]).unwrap();
            drop(writer);
            let result = stream_result(
                consume(
                    &mut reader,
                    &mut Vec::new(),
                    &mut Vec::new(),
                    &Output::default(),
                    None,
                    &mut |output, errors, item| print(true, output, errors, item),
                ),
                &Output::default(),
            );
            if cut == end.len() {
                assert_eq!(result.unwrap(), 1);
            } else {
                assert_eq!(result.unwrap_err().status, 4, "cut={cut}");
            }
        }
    }
    /// `state` as Eon reports it: only an Agent popup with no records is unavailable.
    fn attention(state: Option<AttentionState>) -> Option<wire::Attention> {
        use super::super::super::events::tests::attention;
        let unavailable = |state| state == AttentionState::Unavailable;
        let attention = |state| attention(state, false);
        state.map(|state| wire::Attention {
            record: attention(state).record.filter(|_| !unavailable(state)),
            state,
        })
    }
    /// An attention report at `seq` for pane `id` on `terminal`, `closed` when its close's.
    fn report(
        seq: u64,
        id: &str,
        terminal: &str,
        state: Option<AttentionState>,
        closed: bool,
    ) -> M {
        let mut target = target(wire::TargetId::Pane(id.into()));
        target.terminal = terminal.into();
        let (previous, attention) = (None, attention(state));
        let change = wire::Change::Attention {
            target,
            previous,
            attention,
            closed,
        };
        M::Event(wire::Event { seq, change })
    }
    /// `eon pane wait REST` as parsed.
    fn wait_args(rest: &str) -> Vec<OsString> {
        format!("pane wait {rest}")
            .split(' ')
            .map(Into::into)
            .collect()
    }
    /// The status, stdout and stderr of `pane wait p1 --until until` reading a stream to p1
    /// (terminal-1) whose `state` arrives by its snapshot (0), an event (1), a gap (2) or a
    /// gap without p1 (3), then `rest`.
    fn waited(
        until: &str,
        state: Option<AttentionState>,
        source: u8,
        rest: Vec<M>,
    ) -> (i32, String, String) {
        let (snapshot, tabs) = self::state();
        let mut held = tabs.clone();
        held.tabs[0].columns[0].panes[0].attention = attention(state);
        held.tabs[0].attention_rollup = state;
        let first = M::Tabs(if source == 0 { held.clone() } else { tabs });
        let (seq, reason) = (1, wire::GapReason::Overflow);
        let gap = M::Gap(wire::Gap {
            seq,
            reason,
            snapshot: snapshot.clone(),
        });
        let mut messages = vec![subscribed(Some(snapshot)), first];
        if source == 3 {
            held.tabs.remove(0);
        }
        match source {
            1 => messages.push(report(2, "p1", "terminal-1", state, false)),
            2 | 3 => messages.extend([gap, M::Tabs(held)]),
            _ => {}
        }
        messages.extend(rest);
        let mut waiter = waiting(&format!("p1 --until {until}"));
        feed(&messages, &mut |output, errors, item| {
            waiter.take(output, errors, item)
        })
        .unwrap()
    }
    fn waiting(rest: &str) -> Waiter {
        parse_wait(&wait_args(rest)).unwrap().1
    }
    // EON-C39 `pane wait`: each condition against every attention state, delivered by the
    // snapshot, an event or a gap, as the contract lists the states each one takes.
    #[test]
    fn pane_wait_tests_each_condition_on_snapshots_events_and_gaps() {
        use AttentionState::{Background, Error, Finished, Idle, NeedsInput, Unavailable, Working};
        for (state, met) in [
            (None, ""),
            (Some(Working), ""),
            (Some(Background), ""),
            (Some(Unavailable), ""),
            (Some(NeedsInput), "settled needs-input attention"),
            (Some(Error), "settled attention"),
            (Some(Finished), "settled attention"),
            (Some(Idle), "settled"),
        ] {
            for (until, source) in UNTIL
                .into_iter()
                .flat_map(|until| (0..3).map(move |source| (until, source)))
            {
                let (status, output, _) =
                    waited(until, state, source, vec![M::End(wire::End::Updating)]);
                let met = state.filter(|_| met.split(' ').any(|met| met == until));
                let expected = met.map_or((1, String::new()), |state| {
                    (0, format!("{}\n", projection::attention_name(state)))
                });
                assert_eq!((status, output), expected, "{until} {state:?} {source}");
            }
        }
    }
    // EON-C39 `pane wait`: the target gone while the window runs settles and ends the wait,
    // the window ending ends only `--until ended`, and too-slow and updating are failures;
    // the target is followed by its terminal, and the deadline passing is wait-timeout.
    #[test]
    fn pane_wait_reads_ends_its_terminal_alone_and_timeouts() {
        use AttentionState::{Idle, NeedsInput, Working};
        use wire::End;
        let ended = || End::Ended {
            generation: "g1-00000000000000000000000000000001".into(),
        };
        for (end, until, status) in [
            (End::TargetsGone, "settled", 0),
            (End::TargetsGone, "ended --json", 0),
            (End::TargetsGone, "needs-input", 3),
            (End::TargetsGone, "attention --json", 3),
            (ended(), "ended", 0),
            (ended(), "settled", 3),
            (ended(), "attention", 3),
            (End::TooSlow, "ended", 1),
        ] {
            // A close reports none, marked `closed`, just before `targets-gone`: it leaves
            // the last attention, as the window's END does.
            let closing = report(3, "p1", "terminal-1", None, true);
            let rest = [closing].into_iter().filter(|_| end == End::TargetsGone);
            let rest = rest.chain([M::End(end.clone())]).collect();
            let (code, output, errors) = waited(until, Some(Working), 1, rest);
            let shown = match (status, until.ends_with("--json")) {
                (0, false) => ("working\n", ""),
                (0, true) => (r#"{"schema_version":1,"attention":{"state":"working","#, ""),
                (1, _) => ("", "error too-slow: "),
                (_, false) => ("", "error target-gone: "),
                (_, true) => (r#"{"schema_version":1,"error":{"code":"target-gone","#, ""),
            };
            let streams = [(output, shown.0), (errors, shown.1)];
            let shown = streams.iter().all(|(text, shown)| {
                text.starts_with(shown) && text.is_empty() == shown.is_empty()
            });
            assert!(code == status && shown, "{end:?} {until}");
        }
        // A live none, by a report or a gap that holds the target with none, is the last
        // attention when the target then closes, which reports nothing as none is left.
        let (snapshot, tabs) = state();
        let (seq, reason, gone) = (3, wire::GapReason::Overflow, M::End(End::TargetsGone));
        let gap = M::Gap(wire::Gap {
            seq,
            reason,
            snapshot,
        });
        let live = report(3, "p1", "terminal-1", None, false);
        for rest in [vec![live, gone.clone()], vec![gap, M::Tabs(tabs), gone]] {
            assert_eq!(waited("ended", Some(Working), 1, rest).1, "none\n");
        }
        // Another terminal's report changes nothing; the target's, under the pane ID its
        // parked popup became, still counts; a gap without the target awaits its end.
        let other = report(2, "p2", "terminal-2", Some(NeedsInput), false);
        assert_eq!(
            waited(
                "needs-input",
                None,
                3,
                vec![other, M::End(End::TargetsGone)]
            )
            .0,
            3
        );
        let own = report(2, "p6", "terminal-1", Some(NeedsInput), false);
        assert_eq!(waited("needs-input", None, 0, vec![own]).1, "needs-input\n");
        // A popup is found by its ID, then followed by its terminal across a gap that
        // holds it as pane p6.
        use super::super::super::events::tests::{pane, popup};
        let (snapshot, mut tabs) = state();
        let mut parked = tabs.clone();
        tabs.tabs[0].popups.push(popup("u1", "git", "terminal-9"));
        tabs.tabs[0].popups[0].attention = attention(Some(Working));
        tabs.tabs[0].attention_rollup = Some(Working);
        parked.tabs[0].columns[0]
            .panes
            .push(pane("p6", "terminal-9"));
        parked.tabs[0].columns[0].panes[1].attention = attention(Some(NeedsInput));
        parked.tabs[0].attention_rollup = Some(NeedsInput);
        let (seq, reason) = (1, wire::GapReason::Overflow);
        let gap = M::Gap(wire::Gap {
            seq,
            reason,
            snapshot: snapshot.clone(),
        });
        let messages = [
            subscribed(Some(snapshot)),
            M::Tabs(tabs),
            gap,
            M::Tabs(parked),
        ];
        let mut waiter = waiting("u1 --until needs-input");
        let take: Take = &mut |output, errors, item| waiter.take(output, errors, item);
        assert_eq!(feed(&messages, take).unwrap().1, "needs-input\n");
        // A connection lost mid-wait leaves stdout unclaimed for EON-C10's error object.
        let mut waiter = waiting("p1 --until settled --json");
        let take: Take = &mut |output, errors, item| waiter.take(output, errors, item);
        assert!(feed(&messages[..2], take).is_err());
        assert_eq!(endpoint::STDOUT.load(Relaxed), 0);
        // The deadline bounds the reads after the first snapshot (0) and a gap's tabs (1), but
        // never the first snapshot's tabs, even when they come after it (2, met: exit 0).
        for case in 0..3 {
            let (mut reader, mut writer) = std::os::unix::net::UnixStream::pair().unwrap();
            let (snapshot, mut tabs) = state();
            tabs.tabs[0].columns[0].panes[0].attention =
                attention(Some(Idle)).filter(|_| case == 2);
            tabs.tabs[0].attention_rollup = (case == 2).then_some(Idle);
            let (seq, reason) = (1, wire::GapReason::Overflow);
            let gap = M::Gap(wire::Gap {
                seq,
                reason,
                snapshot: snapshot.clone(),
            });
            let messages = [subscribed(Some(snapshot)), M::Tabs(tabs), gap];
            let messages =
                messages.map(|message| wire::encode_subscription_message(&message).unwrap());
            let (now, later) = messages.split_at([2, 3, 1][case]);
            let later = later[..usize::from(case == 2)].to_vec();
            for message in now {
                writer.write_all(message).unwrap();
            }
            // A wait that missed its deadline reads the end of the stream instead.
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                later
                    .iter()
                    .for_each(|message| writer.write_all(message).unwrap());
                thread::sleep(Duration::from_millis(400));
            });
            let mut waiter = waiting("p1 --until settled");
            let take: Take = &mut |output, errors, item| waiter.take(output, errors, item);
            let (stdout, deadline, mut output, mut errors) = (
                Output::default(),
                Some(Instant::now()),
                Vec::new(),
                Vec::new(),
            );
            let status = consume(
                &mut reader,
                &mut output,
                &mut errors,
                &stdout,
                deadline,
                take,
            );
            let shown = (
                String::from_utf8(output).unwrap(),
                errors.starts_with(b"error wait-timeout: "),
            );
            let expected = [(1, ""), (1, ""), (0, "idle\n")][case];
            assert_eq!(
                (status.ok(), shown),
                (Some(expected.0), (expected.1.into(), case < 2)),
                "{case}"
            );
        }
    }
    #[test]
    fn an_agent_is_a_fresh_state_and_in_a_pane_a_busy_terminal() {
        use super::super::super::events::tests::{attention, popup};
        use AttentionState::{Finished, Idle, Unavailable, Working};
        let unavailable = wire::Attention {
            state: Unavailable,
            record: None,
        };
        let shown = |state| Some(attention(state, false));
        for (id, attention, busy, own, there) in [
            ("p1", shown(Working), true, false, true),
            ("p1", shown(Finished), false, false, false),
            ("p1", None, true, false, false),
            ("p1", Some(attention(Working, true)), true, false, false),
            ("p1", shown(Working), true, true, false),
            ("u1", shown(Idle), false, false, true),
            ("u1", Some(unavailable), true, false, false),
            ("u1", shown(Idle), false, true, false),
            // A known limit: an editor now runs in the shell of an agent that was killed.
            ("p1", shown(Idle), true, false, true),
        ] {
            let (mut snapshot, mut tabs) = state();
            let case = format!("{id} {attention:?} busy {busy} own {own}");
            // The one busy terminal is the target's or another.
            for entry in snapshot.busy.iter_mut().flatten().filter(|_| !busy) {
                entry.target.terminal = "terminal-2".into();
            }
            tabs.tabs[0].popups = vec![popup("u1", "agent", "terminal-1")];
            tabs.tabs[0].popups[0].attention = attention.clone();
            tabs.tabs[0].columns[0].panes[0].attention = attention;
            let wire::SubscriptionMessage::Subscribed(mut head) = subscribed(Some(snapshot)) else {
                unreachable!()
            };
            head.caller = head.caller.filter(|_| own);
            assert_eq!(agent_there(&head, &[tabs], id), there, "{case}");
        }
    }
    #[test]
    fn pane_wait_takes_one_target_condition_and_timeout() {
        let command = wait_args("u2 --window w-0000abcd --timeout 0.5 --until needs-input --json");
        let half = Duration::from_millis(500);
        let (before, (options, waiter, deadline)) = (Instant::now(), parse_wait(&command).unwrap());
        let half = before + half..=Instant::now() + half;
        assert_eq!(
            (options.filter.targets, options.filter.kinds),
            (vec!["u2".into()], vec![EventKind::Attention])
        );
        assert_eq!(options.target.window.as_deref(), Some("w-0000abcd"));
        assert!(waiter.until == "needs-input" && deadline.is_some_and(|at| half.contains(&at)));
        assert!(options.json && waiter.json);
        let (options, _, deadline) = parse_wait(&wait_args("p1 --until ended")).unwrap();
        assert_eq!((options.json, deadline), (false, None));
        // A timeout past what a clock can count waits without a deadline.
        let (_, _, deadline) = parse_wait(&wait_args("p1 --until ended --timeout 1e19")).unwrap();
        assert_eq!(deadline, None);
        for rest in [
            "p1",
            "--until settled",
            "p1 --until done",
            "p1 --until idle",
            "p1 --until ended --until ended",
            "p1 p2 --until ended",
            "p1 --until ended --timeout -1",
            "p1 --until ended --timeout NaN",
            "p1 --until ended --timeout inf",
            "p1 --until ended --timeout",
            "p1 --until ended --json --json",
        ] {
            assert!(
                parse_wait(&wait_args(rest)).is_err_and(|error| error.status == 2),
                "{rest}"
            );
        }
    }
}
