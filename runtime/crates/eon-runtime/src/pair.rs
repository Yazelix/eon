//! The Files pair's two screens (EON-C18). Each pair Yazi gets a DDS client
//! ID from its terminal's endpoint, and its quick search's fzf marks that it
//! holds the terminal by creating a marker file beside that endpoint, which
//! the plugin removes once fzf ends. Alt+Z and Alt+Shift+Y switch screens: `ya
//! emit-to` shows quick search, and a reserved key that produces no text,
//! written through Orbit's lease input, leaves it for Files. Quick search runs
//! no listener (EON-C10).

use super::{
    diagnostics::DiagnosticLog,
    sessions::{self, RunningSession},
    start_pump::StartPump,
    workspace::inline_text,
};
use LeaveStep::{Done, Expired, Reopen, Wait};
use eon_workspace_protocol::TERMINAL_START_TIMEOUT;
use eon_workspace_protocol::launch::FILES_DDS_VARIABLE;
use eon_workspace_protocol::v52::{InvokeIntent, PROJECT_ENTRY};
use orbit_protocol::{
    management::LeaseInput,
    session::{Modifiers, PhysicalKey},
};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

type MarkerId = (u64, u64);

/// A ticket's or ready marker's request token, empty for a retained pre-Update
/// marker, and whether it carries the `armed` line of the conditional leave binding.
struct MarkerContent {
    token: Vec<u8>,
    armed_capable: bool,
}

type Observed = Option<(MarkerId, MarkerContent)>;

/// Failure recovery for a launcher or plugin that cannot settle its request.
const START_RECOVERY: Duration = Duration::from_secs(45);
pub(crate) const INITIAL_REQUEST: &str = "initial";

/// How often a leave writes its key again while fzf has not ended: about ten
/// times fzf's own leave (become, `sh`, exit). Internal recovery timing.
const RESEND: Duration = Duration::from_millis(250);

/// How long a leave keeps writing its key before it gives up and says so.
/// Internal recovery timing.
const LEAVE_BOUND: Duration = Duration::from_secs(2);

/// How long showing Files waits for its Yazi to move (EON-C10). Internal
/// recovery timing: a blocked Yazi delays the show by at most this.
const MOVE_BOUND: Duration = Duration::from_secs(1);

/// The key that leaves quick search for Files: Ctrl+Alt+Shift+PageDown. It
/// produces no text and no packaged Yazi binding uses it, so a copy that
/// reaches Yazi instead of fzf changes nothing there.
const LEAVE_KEY: (PhysicalKey, Modifiers) = (
    PhysicalKey::PAGE_DOWN,
    Modifiers::CTRL
        .union(Modifiers::ALT)
        .union(Modifiers::SHIFT),
);

/// Exit status fzf returns when `LEAVE_KEY` ends it to switch back to Files.
/// Owned here and exported to the quick-search plugin via `EON_QUICK_LEAVE_STATUS`.
pub(crate) const LEAVE_STATUS: u8 = 11;
// fzf owns 0..=2 and 130, `sh` owns 126..=127, and signals are 128+.
const _: () = assert!(LEAVE_STATUS >= 3 && LEAVE_STATUS <= 125);

/// The lease input that leaves quick search.
pub(crate) fn leave_input() -> LeaseInput {
    LeaseInput::key(LEAVE_KEY.0, LEAVE_KEY.1)
}

/// The fzf arguments quick search adds, one per line in
/// `EON_QUICK_FZF_ARGS`: fzf's start action runs once fzf holds the terminal
/// in raw mode. It clears a stale leave arm, then one `mv` renames the
/// request's regular pending ticket, which holds `<token>\narmed\n`, onto a
/// non-directory `$EON_QUICK_MARKER`: that rename both claims the ticket against
/// Runtime's cancellation and publishes readiness. Otherwise fzf exits at once
/// with `LEAVE_STATUS` and no marker. The leave key ends fzf with `LEAVE_STATUS`
/// only while Runtime's `$EON_QUICK_MARKER.leave` arm exists, under `/bin/sh`.
pub(crate) fn fzf_arguments() -> [String; 3] {
    [
        "--with-shell=/bin/sh -c".into(),
        concat!(
            "--bind=start:transform(rm -f \"$EON_QUICK_MARKER.leave\"; p=\"$EON_QUICK_MARKER.$EON_QUICK_TOKEN.pending\"; ",
            "if [ -n \"$EON_QUICK_TOKEN\" ] && [ -f \"$p\" ] && [ ! -L \"$p\" ] && [ ! -d \"$EON_QUICK_MARKER\" ] && ",
            "mv -f \"$p\" \"$EON_QUICK_MARKER\" 2>/dev/null; then echo ignore; else echo \"become(exit $EON_QUICK_LEAVE_STATUS)\"; fi)",
        )
        .into(),
        "--bind=ctrl-alt-shift-page-down:transform(if [ -f \"$EON_QUICK_MARKER.leave\" ]; then echo \"become(exit $EON_QUICK_LEAVE_STATUS)\"; else echo ignore; fi)".into(),
    ]
}

/// The Yazi DDS client ID of the pair whose terminal listens at `endpoint`.
/// The endpoint names the window, generation and terminal, so pairs of
/// different windows differ. Yazi's own IDs are microsecond timestamps, which
/// reach 2^62 only in some 146,000 years; these lie in [2^62, 2^63), which Lua
/// plugins still read as integers.
pub(crate) fn client_id(endpoint: &Path) -> u64 {
    // FNV-1a, which every Eon build computes alike.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in endpoint.as_os_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    1 << 62 | hash & ((1 << 62) - 1)
}

/// The marker the quick search of the pair at `endpoint` creates while its
/// fzf runs: a regular file beside that endpoint, in the window's own runtime
/// directory, so `terminal-N.sock` pairs with `terminal-N.quick`.
pub(crate) fn marker(endpoint: &Path) -> PathBuf {
    let bytes = endpoint.as_os_str().as_bytes();
    let mut path = OsString::from(OsStr::from_bytes(
        bytes.strip_suffix(b".sock").unwrap_or(bytes),
    ));
    path.push(".quick");
    path.into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkerKind {
    Ready,
    Pending,
}

/// Names one startup request so a late cleanup cannot remove a later one.
fn pending_marker(marker: &Path, token: &str) -> PathBuf {
    let mut path = marker.as_os_str().to_os_string();
    path.push(format!(".{token}.pending"));
    path.into()
}

fn arm_leave(marker: &Path) -> Result<(), String> {
    let arm = marker.with_extension("quick.leave");
    let _ = fs::remove_file(&arm);
    let mut options = fs::OpenOptions::new();
    options.write(true);
    options.create_new(true);
    options.custom_flags(libc::O_NOFOLLOW);
    options.mode(0o600);
    options
        .open(&arm)
        .map(drop)
        .map_err(|error| format!("arm {}: {error}", arm.display()))
}

fn disarm_leave(marker: &Path) -> bool {
    let _ = fs::remove_file(marker.with_extension("quick.leave"));
    false
}

/// Whether `token` names a quick search request: the initial request or a
/// 3-part request token.
fn request_token_ok(token: &[u8]) -> bool {
    let digits = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_digit);
    token == INITIAL_REQUEST.as_bytes()
        || (token.len() <= 80
            && token.split(|&byte| byte == b'-').count() == 3
            && token.split(|&byte| byte == b'-').all(digits))
}

/// Parses a ticket or ready marker: empty or `<token>` is a retained pre-Update
/// marker, and exactly `<token>\narmed\n` is an armed ticket or the marker fzf made of it.
fn parse_ready(bytes: &[u8]) -> Option<MarkerContent> {
    let (token, armed_capable) = bytes
        .strip_suffix(b"\narmed\n")
        .map_or((bytes, false), |token| (token, true));
    let valid = request_token_ok(token) || (!armed_capable && token.is_empty());
    valid.then(|| MarkerContent {
        token: token.to_vec(),
        armed_capable,
    })
}

pub(crate) fn marker_endpoint(path: &Path) -> Option<(PathBuf, MarkerKind)> {
    let bytes = path.as_os_str().as_bytes();
    let (stem, kind) = if let Some(stem) = bytes.strip_suffix(b".quick") {
        (stem, MarkerKind::Ready)
    } else {
        let name = bytes.strip_suffix(b".pending")?;
        let separator = name.iter().rposition(|&byte| byte == b'.')?;
        let (prefix, token) = name.split_at(separator);
        let token = &token[1..];
        if !request_token_ok(token) {
            return None;
        }
        (prefix.strip_suffix(b".quick")?, MarkerKind::Pending)
    };
    Some((
        PathBuf::from(OsStr::from_bytes(&[stem, b".sock"].concat())),
        kind,
    ))
}

pub(crate) fn remove_marker(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!(
            "cannot remove quick search marker {}: {error}",
            path.display()
        )),
        _ => Ok(()),
    }
}

/// Reads a ready marker's or armed ticket's validated content and identity without
/// following a symlink or blocking on a FIFO, covering an 80-byte token and the armed line.
fn read_token(path: &Path, ready: bool) -> Option<(MarkerId, MarkerContent)> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(88).read_to_end(&mut bytes).ok()?;
    let content = parse_ready(&bytes).filter(|c| ready || c.armed_capable)?;
    Some(((meta.dev(), meta.ino()), content))
}

/// Whether `marker` is an absolute ready marker naming the initial quick
/// search request, in its armed or retained pre-Update form.
pub fn initial_quick_search_ready(marker: &Path) -> bool {
    marker.is_absolute()
        && read_token(marker, true)
            .is_some_and(|(_, content)| content.token == INITIAL_REQUEST.as_bytes())
}

/// Finds the unique pending ticket a tokenless Files Tab search wrote beside `marker`.
fn tokenless_ticket(marker: &Path) -> Option<(PathBuf, String)> {
    let prefix = [marker.file_name()?.as_bytes(), b"."].concat();
    let entries = fs::read_dir(marker.parent()?).ok()?;
    entries.flatten().find_map(|entry| {
        let path = entry.path();
        let name = path.file_name()?.as_bytes();
        let token = name.strip_prefix(prefix.as_slice())?;
        let token = token.strip_suffix(b".pending")?;
        request_token_ok(token).then_some(())?;
        let token = String::from_utf8(read_token(&path, false)?.1.token).ok()?;
        Some((path, token))
    })
}

/// Names one startup request: its token, pending ticket and recovery deadline.
struct Startup {
    token: String,
    pending: PathBuf,
    deadline: Option<Instant>,
}

#[derive(Default)]
struct Pairs {
    starting: HashMap<PathBuf, Startup>,
    leaving: HashMap<PathBuf, Leave>,
    /// Queued fresh show/reopen deadlines, bounded by `LEAVE_BOUND`.
    reopening: HashMap<PathBuf, Instant>,
    spent: HashMap<PathBuf, MarkerId>,
}

static PAIRS: LazyLock<Mutex<Pairs>> = LazyLock::new(|| Mutex::new(Pairs::default()));
static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(0);

fn pairs() -> MutexGuard<'static, Pairs> {
    PAIRS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Pairs {
    fn finish_start(&mut self, marker: &Path) -> Result<(), String> {
        if let Some(startup) = self.starting.get(marker) {
            remove_marker(&startup.pending)?;
            self.starting.remove(marker);
        }
        Ok(())
    }

    fn screen(&mut self, marker: &Path, now: Instant, log: &DiagnosticLog) -> Screen {
        self.scan(marker, now, log, |path| read_token(path, true))
    }

    fn scan(
        &mut self,
        marker: &Path,
        now: Instant,
        log: &DiagnosticLog,
        mut observe: impl FnMut(&Path) -> Observed,
    ) -> Screen {
        let quick =
            |seen: Observed| seen.map_or(Screen::Files, |(identity, _)| Screen::Quick(identity));
        let mut observed = observe(marker);
        loop {
            let Some(startup) = self.starting.get(marker) else {
                if let Some((pending, token)) = tokenless_ticket(marker) {
                    let deadline = Some(now + START_RECOVERY);
                    let startup = Startup {
                        token,
                        pending,
                        deadline,
                    };
                    self.starting.insert(marker.to_owned(), startup);
                    continue;
                }
                if observed.is_none() {
                    // A tokenless search's pending ticket may have been
                    // published or consumed around this observation; a
                    // marker now present is Quick.
                    observed = observe(marker);
                }
                return quick(observed);
            };
            let token = startup.token.clone();
            let pending = startup.pending.clone();
            let deadline = startup.deadline;
            let ticket_live = read_token(&pending, false).is_some();
            let matches = |observed: &Observed| matches!(observed, Some((_, content)) if content.token == token.as_bytes());
            let unready = ticket_live && !matches(&observed);
            if unready && deadline.is_none_or(|deadline| now < deadline) {
                return observed.map_or(Screen::Starting, |(identity, _)| Screen::Quick(identity));
            }
            if ticket_live && let Err(error) = remove_marker(&pending) {
                log.note_once(&error);
                return quick(observed);
            }
            if unready || !ticket_live {
                observed = observe(marker);
            }
            if unready && !matches(&observed) {
                log.note_once(&format!(
                    "pair {}: quick search still pending after {} s without fzf readiness; clearing request {}",
                    marker.display(),
                    START_RECOVERY.as_secs(),
                    token
                ));
            }
            self.starting.remove(marker);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Files,
    Starting,
    Quick((u64, u64)),
}

/// Registers a request before any asynchronous launch or dispatch.
/// Its ticket holds `<token>\narmed\n`, which fzf's start action renames onto the marker.
pub(crate) fn quick_search_requested(
    marker: &Path,
    token: &str,
    admitted: Option<Instant>,
) -> Result<(), String> {
    let mut pairs = pairs();
    pairs.finish_start(marker)?;
    let pending = pending_marker(marker, token);
    fs::File::create_new(&pending)
        .and_then(|mut ticket| ticket.write_all(format!("{token}\narmed\n").as_bytes()))
        .map_err(|error| {
            format!(
                "cannot record quick search request {}: {error}",
                pending.display()
            )
        })?;
    drop_leave(&mut pairs, marker);
    pairs.spent.remove(marker);
    pairs.starting.insert(
        marker.to_path_buf(),
        Startup {
            token: token.to_owned(),
            pending,
            deadline: admitted.map(|now| now + START_RECOVERY),
        },
    );
    Ok(())
}

/// Starts the recovery clock once Orbit admits the initial launch.
pub(crate) fn quick_search_admitted(marker: &Path, now: Instant) {
    if let Some(startup) = pairs().starting.get_mut(marker) {
        startup.deadline = Some(now + START_RECOVERY);
    }
}

pub(crate) fn quick_search_settled(marker: &Path) -> Result<(), String> {
    pairs().finish_start(marker)
}

pub(crate) fn terminal_ended(endpoint: &Path) -> Result<(), String> {
    let marker = marker(endpoint);
    remove_marker(&marker)?;
    let mut pairs = pairs();
    pairs.finish_start(&marker)?;
    drop_leave(&mut pairs, &marker);
    pairs.spent.remove(&marker);
    Ok(())
}

pub(crate) fn any_pending() -> bool {
    let pairs = pairs();
    !pairs.starting.is_empty() || !pairs.leaving.is_empty()
}

/// Holds `marker`'s pair as starting until `forget`.
#[cfg(test)]
pub(crate) fn hold_starting(marker: &Path) {
    let startup = Startup {
        token: "test".into(),
        pending: marker.with_extension("pending"),
        deadline: None,
    };
    pairs().starting.insert(marker.to_owned(), startup);
}

/// Holds `marker`'s pair as leaving until `forget`.
#[cfg(test)]
pub(crate) fn hold_leaving(marker: &Path) {
    pairs()
        .leaving
        .insert(marker.to_owned(), Leave::Waiting(Admitted::Any));
}

#[cfg(test)]
pub(crate) fn forget(marker: &Path) {
    let mut pairs = pairs();
    pairs.starting.remove(marker);
    drop_leave(&mut pairs, marker);
    pairs.spent.remove(marker);
}

/// Whether a pair whose marker lies in `runtime` is starting or leaving.
pub(crate) fn any_pending_in(runtime: &Path) -> bool {
    let pairs = pairs();
    pairs
        .starting
        .keys()
        .chain(pairs.leaving.keys())
        .any(|marker| marker.parent() == Some(runtime))
}

/// Whether the pair is on quick search and whether it is still starting.
pub(crate) fn quick_search_state(marker: &Path, now: Instant, log: &DiagnosticLog) -> (bool, bool) {
    match pairs().screen(marker, now, log) {
        Screen::Files => (false, false),
        Screen::Starting => (true, true),
        Screen::Quick(_) => (true, false),
    }
}

/// Admits a bounded leave for a hidden armed-capable or starting pair; a
/// spent identity or retained pre-Update marker is never re-admitted.
pub(crate) fn quick_search_hidden(marker: &Path, now: Instant, log: &DiagnosticLog) {
    let mut pairs = pairs();
    let screen = pairs.screen(marker, now, log);
    pairs.reopening.remove(marker);
    let admitted = match screen {
        Screen::Starting => Admitted::Ticket(pairs.starting[marker].token.clone()),
        Screen::Quick(id) if pairs.spent.get(marker) != Some(&id) => {
            if !read_token(marker, true).is_some_and(|(_, content)| content.armed_capable) {
                return drop_leave(&mut pairs, marker);
            }
            Admitted::Ready(id)
        }
        _ => return drop_leave(&mut pairs, marker),
    };
    admit(&mut pairs, marker, admitted);
}

/// Queues a fresh search behind the pair's current leave, with its own
/// `LEAVE_BOUND` deadline even while a lease request holds the slot. It keys only
/// an armed search up now, never a retained one, and with none up none later.
pub(crate) fn quick_search_reopen(marker: &Path, now: Instant) {
    let admitted = match read_token(marker, true) {
        Some((_, content)) if !content.armed_capable => return,
        Some((identity, _)) => Admitted::Ready(identity),
        None => Admitted::Ended,
    };
    let mut pairs = pairs();
    admit(&mut pairs, marker, admitted);
    pairs.reopening.insert(marker.to_owned(), now + LEAVE_BOUND);
}

pub(crate) fn leave_pending(marker: &Path) -> bool {
    pairs().leaving.contains_key(marker)
}

pub(crate) fn sending(marker: &Path) -> Option<(MarkerId, u64)> {
    match pairs().leaving.get(marker) {
        Some(Leave::Sending(sending)) => Some((sending.marker, sending.attempt)),
        _ => None,
    }
}

fn drop_leave(pairs: &mut Pairs, marker: &Path) {
    pairs.leaving.remove(marker);
    pairs.reopening.remove(marker);
    disarm_leave(marker);
}

fn log_leave_failure(id: &str, detail: &str, log: &DiagnosticLog) {
    log.record(&format!(
        "pair {id} did not take its quick search leave key: {detail}"
    ));
}

fn fail_leave(
    id: &str,
    marker: &Path,
    seen: MarkerId,
    why: String,
    log: &DiagnosticLog,
) -> LeaveStep {
    if read_token(marker, true).is_some_and(|(identity, _)| identity == seen) {
        pairs().spent.insert(marker.to_owned(), seen);
    }
    drop_leave(&mut pairs(), marker);
    log_leave_failure(id, &why, log);
    Expired(why)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sending {
    marker: MarkerId,
    first: Instant,
    last: Instant,
    /// Times the key was asked to be written.
    attempts: u32,
    /// Times Orbit wrote it.
    written: u32,
    /// The leave attempt this lease request belongs to.
    attempt: u64,
}

/// Which search a waiting leave may key. Explicit Files switches and reveals admit `Any`;
/// automatic hides and reopens admit only an armed `Ready` identity or `Ticket` token.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Admitted {
    Any,
    Ready(MarkerId),
    Ticket(String),
    /// A reopen found no search up, so one appearing later is fresh and left up.
    Ended,
}

/// A leave of quick search, until fzf has ended. `Waiting` holds the newest
/// request's `Admitted` search, so an automatic leave never keys a replacement
/// or retained search. It waits while quick search starts for fzf to mark
/// itself up, then writes the key, and again every `RESEND`, until that
/// marker is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Leave {
    Waiting(Admitted),
    Sending(Sending),
}

/// What a pair's leave asks of the supervisor this turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LeaveStep {
    /// Nothing yet.
    Wait,
    /// Write the leave key into the pair's terminal.
    Send,
    /// fzf has ended; the leave is over.
    Done,
    /// The leave gave up; the detail says why.
    Expired(String),
    /// The old search ended and a queued fresh search may be shown.
    Reopen,
}

impl Leave {
    /// Steps the leave against `screen`; once it sees the admitted marker it
    /// switches to sending the reserved key. Automatic leaves only match a
    /// ready marker whose fzf has the conditional leave binding.
    fn step(&mut self, screen: Screen, ready: Option<&MarkerContent>, now: Instant) -> LeaveStep {
        match self {
            Self::Waiting(admitted) => match screen {
                Screen::Starting => Wait,
                Screen::Files => Expired("quick search request ended without fzf readiness".into()),
                Screen::Quick(marker) => {
                    let armed = ready.is_some_and(|content| content.armed_capable);
                    let matches = match admitted {
                        Admitted::Any => true,
                        Admitted::Ready(expected) => *expected == marker && armed,
                        Admitted::Ticket(token) => {
                            armed && ready.is_some_and(|c| c.token == token.as_bytes())
                        }
                        Admitted::Ended => false,
                    };
                    if !matches {
                        return Done;
                    }
                    *self = Self::Sending(Sending {
                        marker,
                        first: now,
                        last: now,
                        attempts: 1,
                        written: 0,
                        attempt: NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed) + 1,
                    });
                    LeaveStep::Send
                }
            },
            Self::Sending(sending) => {
                if screen != Screen::Quick(sending.marker) {
                    Done
                } else if now.duration_since(sending.first) >= LEAVE_BOUND {
                    Expired(format!(
                        "quick search did not leave within {} s; Orbit wrote its key {} of {} times",
                        LEAVE_BOUND.as_secs(),
                        sending.written,
                        sending.attempts
                    ))
                } else if now.duration_since(sending.last) >= RESEND {
                    sending.last = now;
                    sending.attempts += 1;
                    LeaveStep::Send
                } else {
                    Wait
                }
            }
        }
    }

    /// Orbit wrote the key this turn's `Send` asked for.
    fn wrote(&mut self) {
        if let Self::Sending(sending) = self {
            sending.written += 1;
        }
    }
}

/// Records that Orbit wrote the leave key of the pair at `marker`.
fn leave_written(marker: &Path) {
    if let Some(leave) = pairs().leaving.get_mut(marker) {
        leave.wrote();
    }
}

/// Installs the newest admission over a waiting one and its arm; a sending leave keeps it.
fn admit(pairs: &mut Pairs, marker: &Path, admitted: Admitted) {
    if !matches!(pairs.leaving.get(marker), Some(Leave::Sending(_))) {
        disarm_leave(marker);
        let waiting = Leave::Waiting(admitted);
        pairs.leaving.insert(marker.to_owned(), waiting);
    }
}

/// A pending leave waits for the current request to reach fzf or end.
/// This explicit leave admits `Any` search and replaces a waiting automatic one.
fn leave_requested(marker: &Path) {
    let mut pairs = pairs();
    pairs.reopening.remove(marker);
    admit(&mut pairs, marker, Admitted::Any);
}

/// Steps a pair's admitted leave and maps an early end of a reopened pair to
/// `Reopen`; a queued reopen expires at its own `LEAVE_BOUND`.
fn advance_leave(
    marker: &Path,
    now: Instant,
    log: &DiagnosticLog,
    flight: bool,
) -> Option<LeaveStep> {
    let mut pairs = pairs();
    let screen = pairs.screen(marker, now, log);
    if !pairs.leaving.contains_key(marker) {
        return None;
    }
    let reopened = pairs.reopening.get(marker).copied();
    if reopened.is_some_and(|deadline| now >= deadline) {
        drop_leave(&mut pairs, marker);
        if let Screen::Quick(identity) = screen {
            pairs.spent.insert(marker.to_owned(), identity);
        }
        return Some(Expired("queued reopen expired".into()));
    }
    if flight {
        return Some(Wait);
    }
    let ready = match screen {
        Screen::Quick(_) => read_token(marker, true)
            .and_then(|(seen, content)| (screen == Screen::Quick(seen)).then_some(content)),
        _ => None,
    };
    let leave = pairs.leaving.get_mut(marker)?;
    let step = leave.step(screen, ready.as_ref(), now);
    let step = match (reopened, screen, &step) {
        (Some(_), Screen::Files, Done | Expired(_)) => Reopen,
        _ => step,
    };
    if matches!(step, LeaveStep::Send | Wait) {
        return Some(step);
    }
    drop_leave(&mut pairs, marker);
    if let (Expired(_), Screen::Quick(identity)) = (&step, screen) {
        pairs.spent.insert(marker.to_owned(), identity);
    }
    Some(step)
}

/// One turn of the pending leave of the pair in `session` (EON-C18): advances
/// its lease request without blocking and arms its leave key before sending,
/// with no quiet window, while fzf has not ended. A person typing or a full
/// input queue keeps the leave for its next copy; any other failure ends it.
/// A leave's end is logged. Returns the turn's step, or none when no leave is
/// pending.
pub(crate) fn drive_leave(
    session: &mut RunningSession,
    now: Instant,
    log: &DiagnosticLog,
) -> Option<LeaveStep> {
    let marker = marker(&session.endpoint);
    let (flight, outcome) = sessions::poll_leave_key(session, now);
    match (outcome, sending(&marker)) {
        (Some((attempt, Ok(true))), Some((_, id))) if id == attempt => leave_written(&marker),
        (Some((attempt, Err(detail))), Some((seen, id))) if id == attempt => {
            let owned_and_gone = pairs().screen(&marker, now, log) == Screen::Files;
            if !owned_and_gone || !pairs().reopening.contains_key(&marker) {
                return Some(fail_leave(&session.id, &marker, seen, detail, log));
            }
            let waiting = Leave::Waiting(Admitted::Ready(seen));
            let mut pairs = pairs();
            pairs.leaving.insert(marker.clone(), waiting);
            drop(pairs);
            log_leave_failure(&session.id, &detail, log);
        }
        _ => {}
    }
    let step = advance_leave(&marker, now, log, flight)?;
    if !matches!(step, LeaveStep::Send) {
        match &step {
            Expired(detail) => log.record(&format!("pair {}: {detail}", session.id)),
            Done | Reopen => log.record(&format!("pair {}: quick search leave ended", session.id)),
            _ => {}
        }
        return Some(step);
    }
    let (seen, attempt) = sending(&marker)?;
    let live = || read_token(&marker, true).is_some_and(|(identity, _)| identity == seen);
    let wait = || {
        disarm_leave(&marker);
        Some(Wait)
    };
    if !live() {
        return wait();
    }
    let armed = marker.with_extension("quick.leave");
    let already_armed = armed.symlink_metadata().is_ok_and(|m| m.is_file());
    if let Err(detail) = arm_leave(&marker) {
        return Some(fail_leave(&session.id, &marker, seen, detail, log));
    }
    #[cfg(test)]
    tests::arm_hook(&marker);
    if !live() {
        return wait();
    }
    match session.start_leave_key(leave_input(), attempt) {
        Ok(true) => Some(step),
        Ok(false) => {
            if !already_armed {
                disarm_leave(&marker);
            }
            Some(Wait)
        }
        Err(detail) => Some(fail_leave(&session.id, &marker, seen, detail, log)),
    }
}

fn path_text(path: &Path) -> String {
    inline_text(&path.display().to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RevealPath {
    path: PathBuf,
    directory: bool,
}

impl RevealPath {
    pub(super) fn validate(path: &str) -> Result<Self, String> {
        let path = PathBuf::from(path);
        let directory = Self::kind(&path)?;
        // Yazi cleans ".." lexically. Resolve it through the filesystem first
        // while retaining a file's own name, including a symlink's name.
        let path = if path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
        {
            let resolved = if directory {
                path.canonicalize()
            } else {
                path.parent()
                    .expect("absolute file path has a parent")
                    .canonicalize()
                    .map(|parent| parent.join(path.file_name().expect("file has a name")))
            };
            resolved.map_err(|error| format!("cannot resolve \"{}\": {error}", path_text(&path)))?
        } else {
            path
        };
        if path.to_str().is_none() {
            return Err(format!("cannot reveal {path:?} as a UTF-8 path"));
        }
        let target = Self { path, directory };
        fs::read_dir(target.directory()).map_err(|error| {
            format!("cannot list \"{}\": {error}", path_text(target.directory()))
        })?;
        Ok(target)
    }

    /// Where showing Files moves it: a readable UTF-8 directory only.
    pub(super) fn validate_directory(path: &Path) -> Result<Self, String> {
        let text = path
            .to_str()
            .ok_or_else(|| format!("cannot move Files to {path:?} as a UTF-8 path"))?;
        let target = Self::validate(text)?;
        if !target.directory {
            return Err(format!("\"{}\" is not a directory", path_text(path)));
        }
        Ok(target)
    }

    fn kind(path: &Path) -> Result<bool, String> {
        let metadata = fs::metadata(path)
            .map_err(|error| format!("cannot reveal \"{}\": {error}", path_text(path)))?;
        if metadata.is_dir() || metadata.is_file() {
            Ok(metadata.is_dir())
        } else {
            Err(format!(
                "cannot reveal \"{}\": expected a regular file or directory",
                path_text(path)
            ))
        }
    }

    pub(super) fn directory(&self) -> &Path {
        if self.directory {
            &self.path
        } else {
            self.path.parent().expect("absolute file path has a parent")
        }
    }
}

/// Navigates the exact Files terminal before the workspace selects it.
pub(super) fn reveal(
    session: &mut RunningSession,
    target: &RevealPath,
    fresh: bool,
    ya: &Path,
    pump: &mut StartPump,
    log: &DiagnosticLog,
) -> Result<(), String> {
    let deadline = Instant::now() + TERMINAL_START_TIMEOUT;
    let command = || ya_exec(ya, &session.endpoint);
    if !target.directory
        && target
            .path
            .file_name()
            .is_some_and(|name| name.as_bytes().starts_with(b"."))
    {
        let mut hidden = command();
        hidden.args(["hidden", "show"]);
        run_reveal_ya(hidden, target, deadline, "ya exec hidden", pump)?;
    }
    let mut reveal = command();
    let actor = if target.directory { "cd" } else { "reveal" };
    reveal.args([actor, "--raw"]).arg(&target.path);
    run_reveal_ya(reveal, target, deadline, "ya exec navigation", pump)?;
    if fresh {
        // A pair opened for reveal starts in Files.
        return Ok(());
    }

    let marker = marker(&session.endpoint);
    leave_requested(&marker);
    loop {
        let now = Instant::now();
        let screen = pairs().screen(&marker, now, log);
        if screen == Screen::Files || now >= deadline {
            forget_leave(&marker);
            let expired = Err("Project did not return to Files before the reveal expired".into());
            return if screen == Screen::Files {
                Ok(())
            } else {
                expired
            };
        }
        match drive_leave(session, now, log) {
            Some(LeaveStep::Expired(detail)) => {
                forget_leave(&marker);
                return Err(detail);
            }
            Some(LeaveStep::Done | LeaveStep::Reopen) => {
                let files = pairs().screen(&marker, now, log) == Screen::Files;
                let changed = Err("Project changed during reveal".into());
                forget_leave(&marker);
                return if files { Ok(()) } else { changed };
            }
            _ => {}
        }
        pump.wait((now + Duration::from_millis(25)).min(deadline));
    }
}

/// Moves the hidden Files pair in `session` to `target` in place, as showing
/// it does (EON-C10); the switch that shows it runs afterwards.
pub(super) fn move_to(
    session: &RunningSession,
    target: &RevealPath,
    ya: &Path,
    pump: &mut StartPump,
) -> Result<(), String> {
    let mut command = ya_exec(ya, &session.endpoint);
    command.args(["cd", "--raw"]).arg(&target.path);
    let deadline = Instant::now() + MOVE_BOUND;
    run_reveal_ya(command, target, deadline, "ya exec cd", pump)
}

/// Puts a Files Yazi or `ya` on the DDS socket of the window whose pair has
/// `beside`, its endpoint or marker.
pub(crate) fn share_dds<'a>(command: &'a mut Command, beside: &Path) -> &'a mut Command {
    let directory = beside.parent().unwrap_or(beside);
    // Yazi refuses a relative directory, so one that stays relative fails closed.
    let absolute = std::path::absolute(directory);
    command.env(FILES_DDS_VARIABLE, absolute.as_deref().unwrap_or(directory))
}

/// `ya exec` addressed to the exact pair whose terminal listens at `endpoint`.
fn ya_exec(ya: &Path, endpoint: &Path) -> Command {
    let mut command = Command::new(ya);
    share_dds(&mut command, endpoint)
        .env("YAZI_ID", client_id(endpoint).to_string())
        .arg("exec");
    command
}

fn run_reveal_ya(
    mut command: Command,
    target: &RevealPath,
    deadline: Instant,
    action: &str,
    pump: &mut StartPump,
) -> Result<(), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // A registered Orbit terminal can precede Yazi's DDS registration.
    // Let the exact target's reply confirm readiness and navigation together.
    while Instant::now() < deadline {
        if target.directory != RevealPath::kind(&target.path)? {
            return Err(format!(
                "the path changed while revealing \"{}\"",
                path_text(&target.path)
            ));
        }
        let mut child = dispatch_child(&mut command)?;
        let status = wait_for_ya(&mut child, deadline, action, |until| {
            pump.wait(until);
            true
        })?;
        if status.success() {
            return Ok(());
        }
        pump.wait((Instant::now() + RESEND).min(deadline));
    }
    Err(format!("{action} timed out waiting for the Files pair"))
}

/// Forgets the leave of the pair at `marker`: its leave key failed for good, its
/// pair is hidden unshown, or an accepted Project action cancels a pending leave
/// while quick search starts. Its queued reopen and leave arm go with it.
pub(crate) fn forget_leave(marker: &Path) {
    drop_leave(&mut pairs(), marker);
}

/// Forgets ended pairs in `runtime`; owned endpoints, including recovered
/// ones, are direct children of this generation directory.
pub(crate) fn retain_live(runtime: &Path, live: &[PathBuf], log: &DiagnosticLog) {
    let owned_and_gone =
        |marker: &PathBuf| marker.parent() == Some(runtime) && !live.contains(marker);
    let mut pairs = pairs();
    pairs
        .leaving
        .retain(|marker, _| !owned_and_gone(marker) || disarm_leave(marker));
    pairs.reopening.retain(|marker, _| !owned_and_gone(marker));
    pairs.spent.retain(|marker, _| !owned_and_gone(marker));
    pairs.starting.retain(|marker, startup| {
        if !owned_and_gone(marker) {
            return true;
        }
        if let Err(error) = remove_marker(&startup.pending) {
            log.note_once(&error);
            return true;
        }
        disarm_leave(marker);
        false
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    None,
    ShowQuickSearch,
    LeaveQuickSearch,
    ReopenQuickSearch,
}

/// The intent to dispatch for invoking `entry` on a pair that is `shown` with
/// quick search up or not, and the switch to run once it is accepted. Alt+Z
/// (Project) wants quick search and Alt+Shift+Y (Files) wants Files; a key on
/// its own shown screen keeps the requested intent, which hides the pair on
/// Toggle, and on the other screen switches and keeps the pair shown. A quick
/// search still `starting` is not shown yet: Alt+Z does not ask for it again,
/// and shows the pair on it rather than hiding it. A hidden ready one queues
/// a fresh search behind its leave.
pub(crate) fn plan(
    entry: &str,
    intent: InvokeIntent,
    shown: bool,
    quick: bool,
    starting: bool,
) -> (InvokeIntent, Switch) {
    let wants_quick = entry == PROJECT_ENTRY;
    let switch = match (wants_quick, quick) {
        (true, true) if !shown && !starting => Switch::ReopenQuickSearch,
        (true, false) => Switch::ShowQuickSearch,
        (false, true) => Switch::LeaveQuickSearch,
        _ => Switch::None,
    };
    if shown && (switch != Switch::None || wants_quick && starting) {
        (InvokeIntent::Focus, switch)
    } else if shown {
        (intent, Switch::None)
    } else {
        (intent, switch)
    }
}

/// DDS jobs owned by one supervisor. Normal turns discard only finished
/// workers. Shutdown cancels all workers before joining any of them.
#[derive(Default)]
pub(crate) struct Dispatches(Vec<(mpsc::Sender<()>, thread::JoinHandle<()>)>);

impl Drop for Dispatches {
    fn drop(&mut self) {
        for (cancel, _) in &self.0 {
            let _ = cancel.send(());
        }
        for (_, worker) in self.0.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Dispatches {
    /// One dispatch that runs until it is cancelled.
    #[cfg(test)]
    pub(crate) fn running() -> Self {
        let (cancel, cancelled) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let _ = cancelled.recv();
        });
        Self(vec![(cancel, worker)])
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn reap(&mut self) {
        self.0.retain(|(_, worker)| !worker.is_finished());
    }

    pub(crate) fn show(&mut self, ya: Option<&Path>, endpoint: &Path, log: &Arc<DiagnosticLog>) {
        let (id, marker) = (client_id(endpoint), marker(endpoint));
        self.run(Switch::ShowQuickSearch, ya, id, marker, log);
    }

    /// Runs the accepted switch. A leave is driven by the supervisor's turns.
    pub(crate) fn run(
        &mut self,
        switch: Switch,
        ya: Option<&Path>,
        id: u64,
        marker: PathBuf,
        log: &Arc<DiagnosticLog>,
    ) {
        match switch {
            Switch::None => {}
            Switch::LeaveQuickSearch => leave_requested(&marker),
            Switch::ReopenQuickSearch => quick_search_reopen(&marker, Instant::now()),
            Switch::ShowQuickSearch => {
                let now = Instant::now();
                if quick_search_state(&marker, now, log).0 {
                    return;
                }
                let Some(ya) = ya else {
                    return log.record("pair switch skipped: this Eon has no packaged ya");
                };
                let token = super::supervisor::request_id();
                if let Err(error) = quick_search_requested(&marker, &token, Some(now)) {
                    return log.record(&error);
                }
                let pending = pending_marker(&marker, &token);
                let mut command = Command::new(ya);
                super::launch_environment::remove_wayland_socket(share_dds(&mut command, &marker))
                    .args(["emit-to", &id.to_string(), "plugin", "quick-search", &token])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                self.start(command, pending, now + START_RECOVERY, log);
            }
        }
    }

    fn start(
        &mut self,
        command: Command,
        pending: PathBuf,
        deadline: Instant,
        log: &Arc<DiagnosticLog>,
    ) {
        self.reap();
        let worker_log = Arc::clone(log);
        let ticket = pending.clone();
        let (cancel, cancelled) = mpsc::channel();
        match thread::Builder::new().spawn(move || {
            if let Err(error) = dispatch(command, deadline, &cancelled) {
                fail_dispatch(&ticket, &error, &worker_log);
            }
        }) {
            Ok(worker) => self.0.push((cancel, worker)),
            Err(error) => fail_dispatch(&pending, &error.to_string(), log),
        }
    }
}

fn fail_dispatch(pending: &Path, error: &str, log: &DiagnosticLog) {
    log.record(&format!(
        "pair switch {} failed: {error}",
        pending.display()
    ));
    if let Err(error) = remove_marker(pending) {
        log.record(&error);
    }
}

fn dispatch(
    mut command: Command,
    deadline: Instant,
    cancelled: &mpsc::Receiver<()>,
) -> Result<(), String> {
    let mut child = dispatch_child(&mut command)?;
    wait_for_dispatch(&mut child, deadline, cancelled)
}

fn dispatch_child(command: &mut Command) -> Result<Child, String> {
    super::platform::require_waitable_children().map_err(|error| error.to_string())?;
    command.spawn().map_err(|error| error.to_string())
}

fn wait_for_dispatch(
    child: &mut Child,
    deadline: Instant,
    cancelled: &mpsc::Receiver<()>,
) -> Result<(), String> {
    let status = wait_for_ya(child, deadline, "ya emit-to", |until| {
        matches!(
            cancelled.recv_timeout(until.saturating_duration_since(Instant::now())),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    })?;
    if !status.success() {
        return Err(format!("ya emit-to {status}"));
    }
    Ok(())
}

fn wait_for_ya(
    child: &mut Child,
    deadline: Instant,
    action: &str,
    mut wait: impl FnMut(Instant) -> bool,
) -> Result<ExitStatus, String> {
    let failure = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => return Err(format!("cannot wait for {action}: {error}")),
        }
        let now = Instant::now();
        if now >= deadline {
            break format!("{action} timed out");
        }
        if !wait((now + Duration::from_millis(25)).min(deadline)) {
            break format!("{action} cancelled");
        }
    };
    // Automatic reaping was excluded before spawn. No other code waits for
    // this child, so its PID remains ours after try_wait reported it live.
    if let Err(error) = child.kill()
        && error.raw_os_error() != Some(libc::ESRCH)
    {
        return Err(format!("{failure}, cannot stop ya: {error}"));
    }
    child
        .wait()
        .map_err(|error| format!("{failure}, cannot reap ya: {error}"))?;
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TempDir, wait_for};
    use orbit_protocol::management::{
        self, Refusal, ServerMessage as ManagementServerMessage, TerminationReason,
    };

    type ArmHook = std::cell::RefCell<Option<Box<dyn Fn(&Path)>>>;

    std::thread_local! {
        static AFTER_ARM: ArmHook = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn arm_hook(marker: &Path) {
        AFTER_ARM.with(|hook| {
            if let Some(hook) = &*hook.borrow() {
                hook(marker);
            }
        });
    }

    fn after_arm(hook: impl Fn(&Path) + 'static) {
        AFTER_ARM.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
    }

    fn clear_arm_hook() {
        AFTER_ARM.with(|slot| *slot.borrow_mut() = None);
    }

    fn orbit_input(bracketed: bool) -> ManagementServerMessage {
        ManagementServerMessage::Input { bracketed }
    }

    fn reply_peer(peer: &std::os::unix::net::UnixStream, reply: ManagementServerMessage) {
        use std::io::Write;
        let mut peer = peer;
        peer.write_all(&management::encode_server_message(&reply).unwrap())
            .unwrap();
    }

    fn test_session(root: &TempDir) -> (RunningSession, std::os::unix::net::UnixStream) {
        let (session, peer, _) = crate::sessions::tests::tombstoned_session(
            root.as_ref(),
            1,
            TerminationReason::NaturalExit,
        );
        (session, peer)
    }

    fn fake_ya(root: &Path) -> (PathBuf, RevealPath, StartPump) {
        use std::os::unix::fs::PermissionsExt;
        let ya = root.join("ya");
        fs::write(&ya, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&ya, fs::Permissions::from_mode(0o755)).unwrap();
        let target = RevealPath::validate(root.to_str().unwrap()).unwrap();
        (ya, target, StartPump::default())
    }

    fn fixture(name: &str) -> (TempDir, PathBuf, Arc<DiagnosticLog>, Instant) {
        let root = TempDir::new();
        let path = root.join(name);
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        (root, path, log, Instant::now())
    }

    fn leave_arm_path(marker: &Path) -> PathBuf {
        marker.with_extension("quick.leave")
    }

    /// Ready marker content a new fzf's start action publishes for `token`.
    fn ready(token: &str) -> String {
        format!("{token}\narmed\n")
    }

    /// The initial discovery reader accepts the armed marker fzf publishes by
    /// renaming its pending ticket, plus the retained pre-Update marker, and
    /// rejects other content, symlinks and non-regular files without reading.
    #[test]
    fn initial_ready_follows_the_armed_ticket_and_rejects_others() {
        let (root, marker, _log, _now) = fixture("terminal-2.quick");
        quick_search_requested(&marker, INITIAL_REQUEST, None).unwrap();
        let pending = pending_marker(&marker, INITIAL_REQUEST);
        assert_eq!(fs::read(&pending).unwrap(), b"initial\narmed\n");
        assert!(!initial_quick_search_ready(&marker));
        fs::rename(&pending, &marker).unwrap();
        assert!(initial_quick_search_ready(&marker));
        quick_search_settled(&marker).unwrap();

        for (bytes, expected) in [
            ("initial", true),
            ("", false),
            ("later\narmed\n", false),
            ("1-2-3\narmed\n", false),
            ("initial\nextra\n", false),
        ] {
            fs::write(&marker, bytes).unwrap();
            assert_eq!(initial_quick_search_ready(&marker), expected, "{bytes:?}");
        }
        let victim = root.join("victim");
        fs::write(&victim, "initial\narmed\n").unwrap();
        fs::remove_file(&marker).unwrap();
        std::os::unix::fs::symlink(&victim, &marker).unwrap();
        assert!(!initial_quick_search_ready(&marker));
        fs::remove_file(&marker).unwrap();
        crate::fixtures::make_fifo(&marker);
        let mut reader = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&marker)
            .unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut fifo = fs::OpenOptions::new().write(true).open(&marker).unwrap();
                fifo.write_all(b"initial\narmed\n").unwrap();
            });
        });
        assert!(!initial_quick_search_ready(&marker));
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"initial\narmed\n");
    }

    #[test]
    fn client_ids_are_stable_distinct_and_outside_timestamps() {
        let endpoint = Path::new("/run/eon/w/0000000a/generations/g1/terminal-2.sock");
        let id = client_id(endpoint);
        assert_eq!(id, client_id(endpoint));
        assert_ne!(
            id,
            client_id(Path::new(
                "/run/eon/w/0000000a/generations/g1/terminal-3.sock"
            ))
        );
        assert_ne!(
            id,
            client_id(Path::new(
                "/run/eon/w/0000000a/generations/g2/terminal-2.sock"
            ))
        );
        for id in [id, client_id(Path::new("")), client_id(Path::new("/s"))] {
            assert!((1 << 62..1 << 63).contains(&id), "{id}");
        }
    }

    /// Two windows of one build share the generation name, terminal numbering
    /// and runtime base; their pairs still get their own client IDs and
    /// markers, each in its own window's directory.
    #[test]
    fn pairs_of_two_windows_sharing_a_runtime_base_do_not_collide() {
        let base = Path::new("/run/user/1000/eon");
        let generation = crate::generation::generation_directory;
        let first = generation(&base.join("w/0000000a"), "g1").join("terminal-2.sock");
        let second = generation(&base.join("w/0000000b"), "g1").join("terminal-2.sock");
        assert_ne!(client_id(&first), client_id(&second));
        assert_ne!(marker(&first), marker(&second));
        for endpoint in [&first, &second] {
            assert_eq!(marker(endpoint).parent(), endpoint.parent());
        }
        assert_eq!(marker(&first).file_name().unwrap(), "terminal-2.quick");
    }

    /// The recovery sweep maps a marker back to its terminal and never takes
    /// a terminal endpoint, record or management socket for a marker.
    #[test]
    fn a_marker_maps_back_to_its_terminal_only() {
        let endpoint = Path::new("/run/eon/w/0000000a/generations/g1/terminal-2.sock");
        let pair = marker(endpoint);
        assert_eq!(pair.file_name().unwrap(), "terminal-2.quick");
        assert_eq!(
            marker_endpoint(&pair),
            Some((endpoint.into(), MarkerKind::Ready))
        );
        for token in [INITIAL_REQUEST, "14-123456789-0"] {
            assert_eq!(
                marker_endpoint(&pending_marker(&pair, token)),
                Some((endpoint.into(), MarkerKind::Pending))
            );
        }
        for other in [
            "terminal-2.sock",
            "orbit.sock",
            "terminal-2.sock.pending",
            "terminal-2.sock.record",
            "terminal-2.sock.management",
            "terminal-2.quick.sock",
            "terminal-2.quick.pending",
            "terminal-2.quick.fake.pending",
            "terminal-2.quick.2--0.pending",
            "terminal-2.quick.2-1-0.sock",
        ] {
            assert_eq!(marker_endpoint(&endpoint.with_file_name(other)), None);
        }
    }

    #[test]
    fn startup_follows_the_request_through_anima_until_ready_or_ended() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let admitted = now + Duration::from_secs(14);
        let delayed = admitted + Duration::from_secs(34);
        let step = |at| advance_leave(&path, at, &log, false);
        quick_search_requested(&path, INITIAL_REQUEST, None).unwrap();
        leave_requested(&path);
        quick_search_admitted(&path, admitted);
        assert_eq!(step(delayed), Some(Wait));
        assert_eq!(quick_search_state(&path, delayed, &log), (true, true));

        fs::create_dir(&path).unwrap();
        assert_eq!(quick_search_state(&path, delayed, &log), (true, true));
        fs::remove_dir(&path).unwrap();
        fs::write(&path, INITIAL_REQUEST).unwrap();
        assert_eq!(step(delayed), Some(LeaveStep::Send));
        assert!(!pending_marker(&path, INITIAL_REQUEST).exists());
        fs::remove_file(&path).unwrap();
        assert_eq!(step(delayed), Some(LeaveStep::Done));

        let token = "1-1-1";
        quick_search_requested(&path, token, Some(now)).unwrap();
        leave_requested(&path);
        assert!(matches!(
            step(now + START_RECOVERY),
            Some(LeaveStep::Expired(_))
        ));
        assert!(!pending_marker(&path, token).exists());
        fs::write(&path, b"bad").unwrap();
        assert_eq!(
            quick_search_state(&path, now + START_RECOVERY, &log),
            (false, false)
        );
        assert_eq!(step(now + START_RECOVERY), None);
    }

    #[test]
    fn an_older_ready_marker_does_not_retire_a_newer_request() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let current = "1-1-1";
        quick_search_requested(&path, current, Some(now)).unwrap();
        let pending = pending_marker(&path, current);

        fs::write(&path, INITIAL_REQUEST).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, false));
        assert!(pending.exists(), "the older fzf cleared the new request");
        fs::remove_file(&path).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, true));

        fs::write(&path, current).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, false));
        assert!(!pending.exists());
    }

    #[test]
    fn failed_dispatch_ends_only_its_own_request() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let old = "1-1-0";
        let current = "1-1-1";
        quick_search_requested(&path, old, Some(now)).unwrap();
        quick_search_requested(&path, current, Some(now)).unwrap();
        leave_requested(&path);
        fail_dispatch(&pending_marker(&path, old), "late failure", &log);
        assert_eq!(advance_leave(&path, now, &log, false), Some(Wait));

        let mut command = Command::new("sh");
        command.args(["-c", "exec sleep 300"]);
        let (_sender, cancelled) = mpsc::channel();
        let failure = dispatch(command, now, &cancelled).unwrap_err();
        assert_eq!(failure, "ya emit-to timed out");
        fail_dispatch(&pending_marker(&path, current), &failure, &log);
        assert!(matches!(
            advance_leave(&path, now, &log, false),
            Some(LeaveStep::Expired(_))
        ));
    }

    #[test]
    fn shutting_down_dispatches_reaps_a_wedged_child() {
        use std::os::{fd::OwnedFd, unix::net::UnixStream};

        let root = TempDir::new();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let pid_file = root.join("pid");
        let pending = root.join("terminal-2.quick.1-1-1.pending");
        fs::File::create_new(&pending).unwrap();
        let (_keep_open, child_input) = UnixStream::pair().unwrap();
        let mut command = Command::new("sh");
        command
            .args(["-c", "printf '%s\\n' \"$$\" > \"$1\"; exec cat", "sh"])
            .arg(&pid_file)
            .stdin(Stdio::from(OwnedFd::from(child_input)))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut dispatches = Dispatches::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        dispatches.start(
            command,
            pending.clone(),
            Instant::now() + START_RECOVERY,
            &log,
        );
        let pid = wait_for(
            "ya never reported its PID",
            deadline.saturating_duration_since(Instant::now()),
            || fs::read_to_string(&pid_file).ok()?.trim().parse().ok(),
        );
        assert!(crate::platform::process(pid).unwrap().is_some());
        drop(dispatches);
        assert!(crate::platform::process(pid).unwrap().is_none());
        assert!(!pending.exists());
    }

    #[test]
    fn an_already_reaped_dispatch_reports_loss_of_ownership() {
        use rustix::process::{Pid, WaitOptions, waitpid};
        let mut child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
        let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
        waitpid(Some(pid), WaitOptions::empty()).unwrap().unwrap();

        let (_sender, cancelled) = mpsc::channel();
        let error = wait_for_dispatch(&mut child, Instant::now(), &cancelled).unwrap_err();
        assert!(error.starts_with("cannot wait for ya emit-to:"), "{error}");
    }

    /// A leave waits for fzf to mark itself up, then writes its key at once
    /// and every `RESEND` until that marker is gone; a marker removed and
    /// made again is a later quick search, which the leave does not touch.
    #[test]
    fn a_leave_sends_until_fzf_ends_and_never_reads_a_missing_marker_as_ended() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let up = Screen::Quick((1, 7));
        let mut leave = Leave::Waiting(Admitted::Any);
        assert_eq!(leave.step(Screen::Starting, None, at(0)), LeaveStep::Wait);
        assert_eq!(leave.step(up, None, at(1999)), LeaveStep::Send);
        assert_eq!(leave.step(up, None, at(2100)), LeaveStep::Wait);
        assert_eq!(leave.step(up, None, at(2249)), LeaveStep::Send);
        assert_eq!(leave.step(up, None, at(2300)), LeaveStep::Wait);
        assert_eq!(leave.step(Screen::Files, None, at(2300)), LeaveStep::Done);

        let mut leave = Leave::Waiting(Admitted::Any);
        assert_eq!(leave.step(up, None, at(5)), LeaveStep::Send);
        assert_eq!(
            leave.step(Screen::Quick((1, 8)), None, at(10)),
            LeaveStep::Done
        );

        // Refusal then retry before LEAVE_BOUND finishes Done even if observed late.
        let mut leave = Leave::Waiting(Admitted::Any);
        assert_eq!(leave.step(up, None, start), LeaveStep::Send);
        assert_eq!(leave.step(up, None, start + RESEND), LeaveStep::Send);
        leave.wrote();
        assert_eq!(
            leave.step(Screen::Files, None, start + LEAVE_BOUND),
            LeaveStep::Done
        );
    }

    /// A leave that never sees fzf end gives up after `LEAVE_BOUND`, having
    /// asked for its key every `RESEND`, and says how often Orbit wrote it:
    /// here every other time, the rest refused for now.
    #[test]
    fn a_leave_gives_up_after_its_bound_and_says_so() {
        let start = Instant::now();
        let up = Screen::Quick((1, 7));
        let mut leave = Leave::Waiting(Admitted::Any);
        for tick in 0..8 {
            assert_eq!(leave.step(up, None, start + RESEND * tick), LeaveStep::Send);
            if tick % 2 == 1 {
                leave.wrote();
            }
        }
        let bound = start + LEAVE_BOUND;
        assert_eq!(
            leave.step(up, None, bound - Duration::from_millis(1)),
            LeaveStep::Wait
        );
        let expired = |w, a| {
            LeaveStep::Expired(format!(
                "quick search did not leave within 2 s; Orbit wrote its key {w} of {a} times"
            ))
        };
        assert_eq!(leave.step(up, None, bound), expired(4, 8));
        for (wrote, w) in [(true, 1), (false, 0)] {
            let mut once = Leave::Waiting(Admitted::Any);
            assert_eq!(once.step(up, None, start), LeaveStep::Send);
            if wrote {
                once.wrote();
            }
            assert_eq!(once.step(up, None, bound), expired(w, 1));
        }
    }

    /// A leave asked for twice keeps its first state, and one asked for while
    /// quick search starts waits for readiness. A new request or a spent
    /// identity ends it without re-admission while a starting request stays
    /// until fzf listens, exits or settles.
    #[test]
    fn a_pending_leave_is_kept_once_and_ended_by_hiding_or_a_new_quick_search() {
        let (root, path, log, now) = fixture("terminal-2.quick");
        let step = |at, flight| advance_leave(&path, at, &log, flight);
        assert_eq!(step(now, false), None);
        quick_search_requested(&path, INITIAL_REQUEST, Some(now)).unwrap();
        leave_requested(&path);
        assert_eq!(step(now, false), Some(Wait));
        fs::write(&path, INITIAL_REQUEST).unwrap();
        assert_eq!(step(now, false), Some(LeaveStep::Send));
        leave_requested(&path);
        assert_eq!(step(now, false), Some(Wait));
        assert!(any_pending());
        assert_eq!(step(now, true), Some(Wait));
        assert_eq!(step(now, false), Some(Wait));
        fs::remove_file(&path).unwrap();
        assert_eq!(step(now, false), Some(LeaveStep::Done));
        assert_eq!(step(now, false), None);

        leave_requested(&path);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        assert_eq!(step(now, false), None);
        assert!(pending_marker(&path, "1-1-1").exists());
        leave_requested(&path);
        assert_eq!(step(now, false), Some(Wait));
        quick_search_settled(&path).unwrap();
        assert!(matches!(step(now, false), Some(LeaveStep::Expired(_))));
        assert_eq!(step(now, false), None);

        fs::write(&path, "1-1-9").unwrap();
        leave_requested(&path);
        assert_eq!(step(now, false), Some(LeaveStep::Send));
        assert_eq!(step(now + RESEND, false), Some(LeaveStep::Send));
        fs::remove_file(&path).unwrap();
        let late = now + LEAVE_BOUND + RESEND;
        assert_eq!(step(late, false), Some(LeaveStep::Done));
        assert_eq!(step(late, false), None);

        leave_requested(&path);
        retain_live(&root, &[], &log);
        assert_eq!(step(now, false), None);
        leave_requested(&path);
        forget_leave(&path);
        assert_eq!(step(now, false), None);
    }

    /// Hiding a starting pair keeps its request until fzf listens, fails, exits or its bound expires.
    #[test]
    fn hiding_a_starting_pair_keeps_its_request_until_it_listens_or_settles() {
        let (root, path, log, now) = fixture("terminal-2.quick");
        let token = "1-1-1";
        let pending = pending_marker(&path, token);
        let step = |at| advance_leave(&path, at, &log, false);
        quick_search_requested(&path, token, Some(now)).unwrap();
        assert_eq!(step(now), None);
        assert!(pending.exists() && pairs().starting.contains_key(&path));
        leave_requested(&path);
        assert_eq!(step(now), Some(Wait));
        fs::write(&path, token).unwrap();
        assert_eq!(step(now), Some(LeaveStep::Send));
        assert!(!pending.exists());
        fs::remove_file(&path).unwrap();
        assert_eq!(step(now), Some(LeaveStep::Done));
        quick_search_requested(&path, "1-1-2", Some(now)).unwrap();
        assert_eq!(step(now), None);
        fail_dispatch(&pending_marker(&path, "1-1-2"), "late failure", &log);
        assert_eq!(step(now), None);
        assert!(!pairs().starting.contains_key(&path));
        quick_search_requested(&path, "1-1-3", Some(now)).unwrap();
        assert_eq!(step(now), None);
        leave_requested(&path);
        fs::remove_file(pending_marker(&path, "1-1-3")).unwrap();
        assert!(matches!(step(now), Some(LeaveStep::Expired(_))));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert!(!pairs().starting.contains_key(&path));
        assert!(!pairs().leaving.contains_key(&path));
        quick_search_requested(&path, "1-1-4", Some(now)).unwrap();
        assert_eq!(step(now), None);
        assert_eq!(step(now + START_RECOVERY), None);
        assert!(!pairs().starting.contains_key(&path));
        assert!(!pending_marker(&path, "1-1-4").exists());
        quick_search_requested(&path, "1-1-5", Some(now)).unwrap();
        fs::write(&path, "1-1-5").unwrap();
        assert_eq!(step(now), None);
        assert!(!pending_marker(&path, "1-1-5").exists() && !any_pending_in(&root));
        assert!(path.exists());
    }

    #[test]
    fn hidden_hook_leaves_once_and_a_spent_identity_is_not_readmitted() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let step = |at| advance_leave(&path, at, &log, false);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        quick_search_hidden(&path, now, &log);
        assert!(leave_pending(&path));
        assert_eq!(step(now), Some(Wait));
        fs::write(&path, ready("1-1-1")).unwrap();
        assert_eq!(step(now), Some(LeaveStep::Send));
        assert_eq!(step(now + RESEND), Some(LeaveStep::Send));
        assert!(matches!(
            step(now + LEAVE_BOUND),
            Some(LeaveStep::Expired(_))
        ));
        assert!(!leave_pending(&path));
        quick_search_hidden(&path, now + LEAVE_BOUND, &log);
        assert!(!leave_pending(&path), "an expired identity is re-admitted");
        arm_leave(&path).unwrap();
        quick_search_reopen(&path, now);
        fs::remove_file(&path).unwrap();
        quick_search_hidden(&path, now + LEAVE_BOUND, &log);
        assert!(!leave_pending(&path) && !leave_arm_path(&path).exists());
        quick_search_requested(&path, "1-1-2", Some(now)).unwrap();
        fs::write(&path, ready("1-1-2")).unwrap();
        quick_search_hidden(&path, now + LEAVE_BOUND, &log);
        assert!(leave_pending(&path), "a fresh identity is admitted");
        fs::remove_file(&path).unwrap();
        fs::write(&path, ready("1-1-3")).unwrap();
        assert_eq!(step(now + LEAVE_BOUND), Some(LeaveStep::Done));
        fs::remove_file(&path).unwrap();
        quick_search_requested(&path, "1-1-4", Some(now)).unwrap();
        quick_search_hidden(&path, now, &log);
        fs::write(&path, ready("1-2-3")).unwrap();
        assert_eq!(step(now), Some(LeaveStep::Done));
        quick_search_settled(&path).unwrap();
        fs::remove_file(&path).unwrap();
        quick_search_requested(&path, "2-1-1", Some(now)).unwrap();
        quick_search_hidden(&path, now, &log);
        fs::write(&path, "2-1-1").unwrap();
        assert_eq!(step(now), Some(LeaveStep::Done));
    }

    #[test]
    fn a_tokenless_replacement_ticket_survives_the_previous_ready_marker() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let first = pending_marker(&path, "2-1-1");
        fs::write(&first, ready("2-1-1")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, true));
        fs::rename(&first, &path).unwrap();
        let second = pending_marker(&path, "2-1-2");
        fs::write(&second, ready("2-1-2")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, false));
        assert!(second.exists(), "the replacement ticket was removed");
        forget(&path);

        let path = path.with_file_name("terminal-3.quick");
        let first = pending_marker(&path, "2-2-1");
        fs::write(&first, ready("2-2-1")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, true));
        fs::remove_file(&first).unwrap();
        let second = pending_marker(&path, "2-2-2");
        fs::write(&second, ready("2-2-2")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, true));
        assert!(second.exists() && pairs().starting[&path].token == "2-2-2");
        quick_search_hidden(&path, now, &log);
        assert!(leave_pending(&path), "hide missed the successor leave");
        forget(&path);
    }

    #[test]
    fn reopen_waits_for_the_slot_and_an_early_exit_reopens_once() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let step = |at, flight| advance_leave(&path, at, &log, flight);
        quick_search_reopen(&path, now);
        assert_eq!(step(now, true), Some(Wait));
        assert!(leave_pending(&path));
        assert_eq!(step(now, false), Some(LeaveStep::Reopen));
        assert!(!leave_pending(&path));
        assert_eq!(step(now, false), None);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        fs::write(&path, ready("1-1-1")).unwrap();
        quick_search_hidden(&path, now, &log);
        assert_eq!(step(now, false), Some(LeaveStep::Send));
        quick_search_reopen(&path, now);
        arm_leave(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(step(now + RESEND, true), Some(Wait));
        assert!(leave_pending(&path) && leave_arm_path(&path).exists());
        assert_eq!(step(now + RESEND, false), Some(LeaveStep::Reopen));
        assert!(!leave_pending(&path) && !leave_arm_path(&path).exists());
        assert_eq!(step(now + RESEND, false), None);
    }

    #[test]
    fn screen_re_reads_publication_between_observations_and_rejects_invalid_markers() {
        let (_root, path, log, now) = fixture("terminal-2.quick");
        let step = |at| advance_leave(&path, at, &log, false);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        leave_requested(&path);
        fs::rename(pending_marker(&path, "1-1-1"), &path).unwrap();
        let mut calls = 0;
        let screen = pairs().scan(&path, now, &log, |path| {
            calls += 1;
            if calls == 1 {
                None
            } else {
                read_token(path, true)
            }
        });
        assert!(matches!(screen, Screen::Quick(_)) && calls == 2);
        assert!(!pairs().starting.contains_key(&path) && path.exists());
        assert_eq!(step(now), Some(LeaveStep::Send));
        assert!(matches!(
            step(now + LEAVE_BOUND),
            Some(LeaveStep::Expired(_))
        ));
        fs::remove_file(&path).unwrap();
        for data in [
            b"bad".as_slice(),
            b"files",
            b"1-2",
            b"1-2-3-4",
            b"1--3",
            b"1-2-3\nbad",
        ] {
            fs::write(&path, data).unwrap();
            assert_eq!(quick_search_state(&path, now, &log), (false, false));
            quick_search_hidden(&path, now, &log);
            assert!(!leave_pending(&path));
            fs::remove_file(&path).unwrap();
        }
        fs::write(&path, ready("1-1-3")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, false));
        fs::remove_file(&path).unwrap();
        quick_search_requested(&path, "1-1-2", Some(now)).unwrap();
        fs::remove_file(pending_marker(&path, "1-1-2")).unwrap();
        let mut fresh = 0;
        let screen = pairs().scan(&path, now, &log, |path| {
            fresh += 1;
            read_token(path, true)
        });
        assert_eq!(screen, Screen::Files);
        assert_eq!(fresh, 3);
        assert!(!pairs().starting.contains_key(&path));
        let pending = pending_marker(&path, "2-7-1");
        fs::write(&pending, "2-7-1").unwrap();
        fs::rename(&pending, &path).unwrap();
        let mut calls = 0;
        let screen = pairs().scan(&path, now, &log, |path| {
            calls += 1;
            if calls == 1 {
                None
            } else {
                read_token(path, true)
            }
        });
        assert!(matches!(screen, Screen::Quick(_)) && calls == 2);
        assert!(!pairs().starting.contains_key(&path));
    }

    #[test]
    fn drive_leave_arms_live_only_and_a_post_arm_loss_disarms_without_a_key() {
        let (root, path, log, now) = fixture("orbit.quick");
        let (mut session, peer) = test_session(&root);
        let drive = |session: &mut RunningSession, at| drive_leave(session, at, &log);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        fs::write(&path, ready("1-1-1")).unwrap();
        quick_search_hidden(&path, now, &log);
        let armed = leave_arm_path(&path);
        after_arm(|marker| {
            assert!(leave_arm_path(marker).exists());
            fs::remove_file(marker).unwrap();
        });
        assert_eq!(drive(&mut session, now), Some(Wait));
        clear_arm_hook();
        assert!(!path.exists() && !armed.exists());
        let mut peer = peer;
        peer.set_nonblocking(true).unwrap();
        let mut byte = [0; 1];
        assert!(matches!(
            peer.read(&mut byte),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
        ));
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Done));
        assert!(!leave_pending(&path));
    }

    #[test]
    fn drive_leave_sends_nonblockingly_and_applies_written_and_refused_outcomes() {
        let (root, path, log, now) = fixture("orbit.quick");
        let (mut session, peer) = test_session(&root);
        let drive = |session: &mut RunningSession, at| drive_leave(session, at, &log);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        fs::write(&path, ready("1-1-1")).unwrap();
        quick_search_hidden(&path, now, &log);
        reply_peer(&peer, orbit_input(false));
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Send));
        assert!(leave_arm_path(&path).exists());
        assert_eq!(drive(&mut session, now), Some(Wait));
        assert!(matches!(
            pairs().leaving.get(&path),
            Some(Leave::Sending(Sending { written: 1, .. }))
        ));
        fs::remove_file(&path).unwrap();
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Done));
        assert!(!leave_arm_path(&path).exists());
        assert!(!session.leave_key_in_flight());

        quick_search_requested(&path, "1-1-2", Some(now)).unwrap();
        fs::write(&path, ready("1-1-2")).unwrap();
        quick_search_hidden(&path, now, &log);
        reply_peer(
            &peer,
            ManagementServerMessage::Refused(Refusal::InvalidInput),
        );
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Send));
        let failed = drive(&mut session, now);
        assert!(
            matches!(&failed, Some(LeaveStep::Expired(detail)) if detail.contains("Refused(InvalidInput)")),
            "{failed:?}"
        );
        assert!(!leave_pending(&path) && !leave_arm_path(&path).exists());
        assert!(pairs().spent.contains_key(&path));
        quick_search_hidden(&path, now, &log);
        assert!(!leave_pending(&path), "a refused identity is re-admitted");
    }

    #[test]
    fn fzf_bindings_arm_and_publish_tickets_atomically_under_sh() {
        let (_root, marker, log, now) = fixture("terminal-2.quick");
        let args = fzf_arguments();
        let body = |index: usize, prefix: &str| -> String {
            args[index]
                .strip_prefix(prefix)
                .and_then(|s| s.strip_suffix(')'))
                .unwrap()
                .into()
        };
        let start = body(1, "--bind=start:transform(");
        let leave = body(2, "--bind=ctrl-alt-shift-page-down:transform(");
        let run = |command: &str, token: &str| {
            let output = Command::new("/bin/sh")
                .args(["-c", command])
                .env("EON_QUICK_MARKER", &marker)
                .env("EON_QUICK_TOKEN", token)
                .env("EON_QUICK_LEAVE_STATUS", LEAVE_STATUS.to_string())
                .output()
                .unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        let arm = leave_arm_path(&marker);
        let exit = format!("become(exit {LEAVE_STATUS})");
        assert_eq!(run(&leave, ""), "ignore");
        fs::write(&arm, b"").unwrap();
        assert_eq!(run(&leave, ""), exit);
        fs::write(&arm, b"").unwrap();
        quick_search_requested(&marker, "1-2-3", Some(now)).unwrap();
        assert_eq!(run(&start, "1-2-3"), "ignore");
        assert!(!arm.exists() && !pending_marker(&marker, "1-2-3").exists());
        assert_eq!(fs::read_to_string(&marker).unwrap(), ready("1-2-3"));
        let up = quick_search_state(&marker, now + START_RECOVERY, &log);
        assert_eq!(up, (true, false));
        fs::remove_file(&marker).unwrap(); // An unlink just before the rename still cancels.
        quick_search_requested(&marker, "1-2-5", Some(now)).unwrap();
        let cancelled = format!("mv() {{ rm -f \"$p\"; command mv \"$@\"; }}; {start}");
        assert_eq!(run(&cancelled, "1-2-5"), exit);
        assert!(!marker.exists() && !pending_marker(&marker, "1-2-5").exists());
        let victim = marker.with_file_name("victim");
        let ticket = pending_marker(&marker, "2-0-7"); // Marker 0-3: l, p, d, D; ticket: l, p.
        fs::write(&victim, "untouched").unwrap();
        for (index, kind) in "lpdDlp".chars().enumerate() {
            let planted = if index < 4 { &marker } else { &ticket };
            fs::write(&ticket, ready("2-0-7")).unwrap();
            let _ = fs::remove_file(planted);
            match kind {
                'l' => std::os::unix::fs::symlink(&victim, planted).unwrap(),
                'p' => crate::fixtures::make_fifo(planted),
                'd' => fs::create_dir(planted).unwrap(),
                _ => std::os::unix::fs::symlink(".", planted).unwrap(),
            }
            let published = index < 2;
            let expected = if published { "ignore" } else { exit.as_str() };
            assert_eq!(run(&start, "2-0-7"), expected);
            assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
            assert_eq!(marker.exists(), index < 4, "{kind}");
            assert_eq!(fs::symlink_metadata(&ticket).is_ok(), !published, "{kind}");
            assert!(!published || fs::read_to_string(&marker).unwrap() == ready("2-0-7"));
            let _ = (fs::remove_file(&ticket), fs::remove_file(&marker));
            let _ = fs::remove_dir(&marker);
        }
    }

    #[test]
    fn retained_pre_update_markers_are_quick_without_automatic_leave_or_reopen() {
        for content in [b"".as_slice(), b"1-2-3"] {
            let (root, path, log, now) = fixture("orbit.quick");
            let (mut session, _) = test_session(&root);
            quick_search_reopen(&path, now);
            fs::write(&path, content).unwrap();
            assert_eq!(advance_leave(&path, now, &log, false), Some(Done));
            assert_eq!(quick_search_state(&path, now, &log), (true, false));
            quick_search_hidden(&path, now, &log);
            quick_search_reopen(&path, now);
            assert!(path.exists() && !leave_pending(&path));
            assert!(!pairs().reopening.contains_key(&path));
            let queued = Leave::Waiting(Admitted::Ticket("1-2-3".into()));
            pairs().leaving.insert(path.clone(), queued);
            let (ya, target, mut pump) = fake_ya(&root);
            after_arm(|marker| fs::remove_file(marker).unwrap());
            reveal(&mut session, &target, false, &ya, &mut pump, &log).unwrap();
            clear_arm_hook();
            assert!(!path.exists() && !leave_pending(&path) && !leave_arm_path(&path).exists());
        }
    }

    #[test]
    fn tokenless_startup_is_visible_across_hide_and_reopen() {
        let (root, path, log, now) = fixture("orbit.quick");
        let pending = pending_marker(&path, "2-1-1");
        let hidden =
            |quick, starting| plan(PROJECT_ENTRY, InvokeIntent::Toggle, false, quick, starting);
        fs::write(&pending, ready("2-1-1")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, true));
        quick_search_hidden(&path, now, &log);
        assert!(leave_pending(&path));
        assert_eq!(hidden(true, true), (InvokeIntent::Toggle, Switch::None));
        fs::write(&path, ready("2-1-1")).unwrap();
        assert_eq!(quick_search_state(&path, now, &log), (true, false));
        assert_eq!(
            hidden(true, false),
            (InvokeIntent::Toggle, Switch::ReopenQuickSearch)
        );
        quick_search_reopen(&path, now);
        let (mut session, peer) = test_session(&root);
        let drive = |session: &mut RunningSession, at| drive_leave(session, at, &log);
        reply_peer(&peer, orbit_input(false));
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Send));
        fs::remove_file(&path).unwrap();
        assert_eq!(drive(&mut session, now), Some(LeaveStep::Reopen));
        assert!(!leave_pending(&path) && !leave_arm_path(&path).exists());
    }

    fn expired(step: &Option<LeaveStep>, needle: &str) -> bool {
        matches!(step, Some(LeaveStep::Expired(detail)) if detail.contains(needle))
    }

    #[test]
    fn a_timed_out_leave_is_bounded_and_a_later_reopen_recovers() {
        let (root, path, log, start) = fixture("orbit.quick");
        let (mut session, peer) = test_session(&root);
        let drive = |session: &mut RunningSession, at| drive_leave(session, at, &log);
        quick_search_requested(&path, "1-1-1", Some(start)).unwrap();
        fs::write(&path, ready("1-1-1")).unwrap();
        quick_search_hidden(&path, start, &log);
        assert_eq!(drive(&mut session, start), Some(LeaveStep::Send));
        let timed_out = start + Duration::from_secs(3);
        assert!(expired(
            &drive(&mut session, timed_out),
            "did not answer within 2 s"
        ));
        assert!(session.leave_key_in_flight());
        quick_search_reopen(&path, timed_out);
        assert_eq!(drive(&mut session, timed_out), Some(Wait));
        assert!(expired(
            &drive(&mut session, timed_out + LEAVE_BOUND),
            "queued reopen expired"
        ));
        assert!(!leave_pending(&path) && session.leave_key_in_flight());
        reply_peer(&peer, orbit_input(false));
        crate::sessions::drain_given_up_requests(std::slice::from_mut(&mut session));
        assert!(!session.leave_key_in_flight());
        let later = timed_out + LEAVE_BOUND + RESEND;
        quick_search_reopen(&path, later);
        assert_eq!(drive(&mut session, later), Some(LeaveStep::Send));
        reply_peer(&peer, orbit_input(true));
        fs::remove_file(&path).unwrap();
        assert_eq!(drive(&mut session, later), Some(LeaveStep::Reopen));
        assert!(!leave_pending(&path) && !leave_arm_path(&path).exists());
        assert_eq!(session.start_leave_key(leave_input(), 99), Ok(true));
        let orphan = later + RESEND;
        quick_search_reopen(&path, orphan);
        assert_eq!(drive(&mut session, orphan), Some(Wait));
        assert!(expired(
            &drive(&mut session, orphan + LEAVE_BOUND),
            "queued reopen expired"
        ));
        assert!(!leave_pending(&path) && session.leave_key_in_flight());
        reply_peer(&peer, orbit_input(false));
        let recovered = orphan + LEAVE_BOUND + RESEND;
        quick_search_reopen(&path, recovered);
        assert_eq!(drive(&mut session, recovered), Some(LeaveStep::Reopen));
        assert!(!leave_pending(&path));
    }

    #[test]
    fn an_owned_leave_timeout_with_the_marker_gone_keeps_its_queued_reopen() {
        let (root, path, log, start) = fixture("orbit.quick");
        let (mut session, peer) = test_session(&root);
        let drive = |session: &mut RunningSession, at| drive_leave(session, at, &log);
        quick_search_requested(&path, "1-1-1", Some(start)).unwrap();
        fs::write(&path, ready("1-1-1")).unwrap();
        quick_search_hidden(&path, start, &log);
        assert_eq!(drive(&mut session, start), Some(LeaveStep::Send));
        fs::remove_file(&path).unwrap();
        let timeout = start + Duration::from_secs(3);
        quick_search_reopen(&path, timeout);
        assert_eq!(drive(&mut session, timeout), Some(Wait));
        assert!(leave_pending(&path) && session.leave_key_in_flight());
        reply_peer(&peer, orbit_input(true));
        assert_eq!(drive(&mut session, timeout), Some(LeaveStep::Reopen));
        assert_eq!(drive(&mut session, timeout), None);
    }

    #[test]
    fn arm_publication_replaces_symlinks_and_fifos_without_opening_them() {
        let (_root, marker, _log, _now) = fixture("terminal-2.quick");
        let (arm, victim) = (leave_arm_path(&marker), marker.with_file_name("victim"));
        fs::write(&victim, "untouched").unwrap();
        std::os::unix::fs::symlink(&victim, &arm).unwrap();
        arm_leave(&marker).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
        assert!(fs::symlink_metadata(&arm).unwrap().file_type().is_file());
        fs::remove_file(&arm).unwrap();
        crate::fixtures::make_fifo(&arm);
        arm_leave(&marker).unwrap();
        assert!(fs::symlink_metadata(&arm).unwrap().file_type().is_file());
    }

    #[test]
    fn reveal_returns_a_terminal_leave_failure_immediately() {
        let (root, marker, log, _now) = fixture("orbit.quick");
        let (mut session, peer) = test_session(&root);
        fs::write(&marker, "1-1-1").unwrap();
        reply_peer(
            &peer,
            ManagementServerMessage::Refused(Refusal::InvalidInput),
        );
        let (ya, target, mut pump) = fake_ya(&root);
        let started = Instant::now();
        let error = reveal(&mut session, &target, false, &ya, &mut pump, &log).unwrap_err();
        assert!(error.contains("Refused(InvalidInput)"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(!leave_pending(&marker) && !leave_arm_path(&marker).exists());
    }

    /// A supervisor prunes only its runtime, even with no live pairs; another
    /// runtime with the same path prefix keeps its pending leave unchanged.
    #[test]
    fn pruning_ended_pairs_preserves_other_runtimes_requests_and_leaves() {
        let root = TempDir::new();
        let runtime = root.join("runtime");
        let live = runtime.join("terminal-2.quick");
        let ended = runtime.join("terminal-3.quick");
        let other = root.join("runtime-other/terminal-2.quick");
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let now = Instant::now();
        fs::create_dir(&runtime).unwrap();
        fs::create_dir(other.parent().unwrap()).unwrap();
        for marker in [&live, &ended, &other] {
            quick_search_requested(marker, INITIAL_REQUEST, Some(now)).unwrap();
            leave_requested(marker);
        }
        let live_leave = pairs().leaving[&live].clone();
        let other_leave = pairs().leaving[&other].clone();

        retain_live(&runtime, std::slice::from_ref(&live), &log);
        assert!(pending_marker(&live, INITIAL_REQUEST).exists());
        assert!(!pending_marker(&ended, INITIAL_REQUEST).exists());
        assert!(pending_marker(&other, INITIAL_REQUEST).exists());
        {
            let pairs = pairs();
            assert_eq!(pairs.leaving.get(&live), Some(&live_leave));
            assert!(!pairs.leaving.contains_key(&ended));
            assert_eq!(pairs.leaving.get(&other), Some(&other_leave));
        }
        retain_live(&runtime, &[], &log);
        {
            let pairs = pairs();
            assert!(!pairs.leaving.contains_key(&live));
            assert_eq!(pairs.leaving.get(&other), Some(&other_leave));
        }
        terminal_ended(&other.with_extension("sock")).unwrap();
    }

    /// The fzf arguments quick search adds: its start marks it up and the
    /// reserved key ends it with `LEAVE_STATUS`, both under `/bin/sh`; and the
    /// key Runtime writes is the one fzf binds, which Orbit's lease takes.
    #[test]
    fn the_leave_key_is_the_one_fzf_binds_and_the_lease_takes() {
        let arguments = fzf_arguments();
        assert_eq!(arguments[0], "--with-shell=/bin/sh -c");
        assert!(arguments[1].starts_with("--bind=start:transform("));
        assert!(arguments[1].contains("rm -f \"$EON_QUICK_MARKER.leave\""));
        assert!(arguments[1].contains("\"$EON_QUICK_MARKER\""));
        assert!(arguments[1].contains("\"$EON_QUICK_TOKEN\""));
        assert!(arguments[1].contains("mv -f"));
        assert_eq!(
            arguments[2],
            "--bind=ctrl-alt-shift-page-down:transform(if [ -f \"$EON_QUICK_MARKER.leave\" ]; then echo \"become(exit $EON_QUICK_LEAVE_STATUS)\"; else echo ignore; fi)"
        );
        let LeaseInput::Key { key, modifiers } = leave_input() else {
            panic!("the leave is a key");
        };
        assert_eq!(
            LeaseInput::allowed_key(key, modifiers),
            Some((
                PhysicalKey::PAGE_DOWN,
                Modifiers::CTRL
                    .union(Modifiers::ALT)
                    .union(Modifiers::SHIFT)
            ))
        );
        for argument in arguments {
            assert!(!argument.contains('\n'));
        }
    }

    fn check_keymap_toml(text: &str, t: (&str, Modifiers)) -> Result<usize, String> {
        use toml::Value;
        fn check(tok: &str, t: (&str, Modifiers), n: &mut usize) -> Result<(), String> {
            let (mut mods, mut key) = (Modifiers::empty(), tok);
            if let Some(mut rest) = tok.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
                while rest.len() > 2 && rest.as_bytes()[1] == b'-' {
                    mods = mods.union(match rest.as_bytes()[0].to_ascii_lowercase() {
                        b'c' => Modifiers::CTRL,
                        b'a' => Modifiers::ALT,
                        b's' => Modifiers::SHIFT,
                        b'd' => Modifiers::SUPER,
                        _ => break,
                    });
                    rest = &rest[2..];
                }
                key = rest;
            }
            if key.is_empty() {
                return Err("empty `on` key".into());
            }
            *n += 1;
            if key.eq_ignore_ascii_case(t.0) && mods == t.1 {
                return Err(format!("binds leave key via {tok:?}"));
            }
            Ok(())
        }
        fn visit(v: &Value, t: (&str, Modifiers), n: &mut usize) -> Result<(), String> {
            match v {
                Value::Array(xs) => xs.iter().try_for_each(|x| visit(x, t, n)),
                Value::Table(map) => map.iter().try_for_each(|(k, v)| match (k.as_str(), v) {
                    ("on", Value::String(s)) => check(s, t, n),
                    ("on", Value::Array(xs)) if xs.is_empty() => Err("empty `on` chord".into()),
                    ("on", Value::Array(xs)) => xs
                        .iter()
                        .try_for_each(|x| check(x.as_str().ok_or("non-string `on`")?, t, n)),
                    ("on", _) => Err("`on` must be a string or array".into()),
                    _ => visit(v, t, n),
                }),
                _ => Ok(()),
            }
        }
        let mut n = 0;
        visit(&toml::from_str(text).map_err(|e| e.to_string())?, t, &mut n)?;
        (n > 0)
            .then_some(n)
            .ok_or_else(|| "no `on` bindings".into())
    }

    /// Neither Eon's packaged Files keymap nor Yazi's preset binds `LEAVE_KEY`.
    #[test]
    fn packaged_keymaps_leave_the_leave_key_free() {
        assert_eq!(LEAVE_KEY.0, PhysicalKey::PAGE_DOWN, "update Yazi key name");
        let check = |doc: &str| check_keymap_toml(doc, ("pagedown", LEAVE_KEY.1));
        let is_bound = |doc: &str| matches!(check(doc), Err(e) if e.starts_with("binds leave key"));
        let bound = "<C-A-S-PageDown> <S-C-A-PageDown> <C-A-S-pagedown> <c-a-s-pagedown>";
        for tok in bound.split_whitespace() {
            assert!(is_bound(&format!("[[m]]\non = {tok:?}")));
        }
        assert!(is_bound("[[m]]\non = [\"g\", \"<C-A-S-PageDown>\"]"));
        let free = "<A-S-C-D-PageDown> <PageDown> <S-PageDown> <C-PageDown> <C-A-PageDown> <C-A-S-PageUp> q <Enter> <C-->";
        for tok in free.split_whitespace() {
            assert_eq!(check(&format!("[[m]]\non = {tok:?}")), Ok(1));
        }
        assert!(check("[[bad").is_err());
        assert_eq!(check(""), Err("no `on` bindings".into()));
        for (rhs, want) in [
            ("\"\"", "empty `on` key"),
            ("\"<>\"", "empty `on` key"),
            ("[]", "empty `on` chord"),
        ] {
            for prefix in ["", "[[m]]\non = \"q\"\n"] {
                let doc = format!("{prefix}[[m]]\non = {rhs}");
                assert_eq!(check(&doc), Err(want.into()), "{doc}");
            }
        }
        let path = |v| PathBuf::from(std::env::var_os(v).unwrap_or_else(|| panic!("{v} unset")));
        for file in [
            path("EON_TEST_QUICK_FILES_CONFIG").join("keymap.toml"),
            path("EON_TEST_QUICK_YAZI_KEYMAP"),
        ] {
            let text = fs::read_to_string(&file).unwrap();
            assert!(check(&text).unwrap_or_else(|e| panic!("{} {e}", file.display())) > 0);
        }
    }

    /// The packaged plugin reads the variables Runtime exports.
    #[test]
    fn packaged_quick_search_plugin_reads_runtime_env_variables() {
        use crate::managed_environment as me;
        let root = PathBuf::from(std::env::var_os("EON_TEST_QUICK_FILES_CONFIG").expect("unset"));
        let text = fs::read_to_string(root.join("plugins/quick-search.yazi/main.lua")).unwrap();
        for var in [
            me::QUICK_MARKER_VARIABLE,
            me::QUICK_FZF_ARGS_VARIABLE,
            me::QUICK_LEAVE_STATUS_VARIABLE,
        ] {
            assert!(text.contains(&format!("os.getenv(\"{var}\")")), "{var}");
        }
    }

    #[test]
    fn hotkeys_switch_screens_or_hide_on_their_own_screen() {
        use InvokeIntent::{Focus, Toggle};
        use Switch::{
            LeaveQuickSearch as Leave, None, ReopenQuickSearch as Reopen, ShowQuickSearch as Show,
        };
        // (entry, intent, shown, quick, starting) → (dispatched intent, switch)
        let cases = [
            // Alt+Z: hidden shows quick search, unless it is already up.
            (PROJECT_ENTRY, Toggle, false, false, false, Toggle, Show),
            (PROJECT_ENTRY, Toggle, false, true, false, Toggle, Reopen),
            // On quick search it hides; on Files it switches and stays shown.
            (PROJECT_ENTRY, Toggle, true, true, false, Toggle, None),
            (PROJECT_ENTRY, Toggle, true, false, false, Focus, Show),
            (PROJECT_ENTRY, Focus, true, true, false, Focus, None),
            // A starting quick search is not asked for again, and Alt+Z shows
            // the pair on it, never hides it.
            (PROJECT_ENTRY, Toggle, false, true, true, Toggle, None),
            (PROJECT_ENTRY, Toggle, true, true, true, Focus, None),
            // Alt+Shift+Y: hidden shows Files, leaving a quick search left up.
            ("files", Toggle, false, false, false, Toggle, None),
            ("files", Toggle, false, true, false, Toggle, Leave),
            // On Files it hides; on quick search it switches and stays shown.
            ("files", Toggle, true, false, false, Toggle, None),
            ("files", Toggle, true, true, false, Focus, Leave),
            ("files", Focus, true, false, false, Focus, None),
            // A starting quick search is left once fzf marks it up.
            ("files", Toggle, false, true, true, Toggle, Leave),
            ("files", Toggle, true, true, true, Focus, Leave),
        ];
        for (entry, intent, shown, quick, starting, dispatched, switch) in cases {
            assert_eq!(
                plan(entry, intent, shown, quick, starting),
                (dispatched, switch),
                "{entry} {intent:?} shown={shown} quick={quick} starting={starting}"
            );
        }
    }
}

#[cfg(test)]
mod files_keys_tests;
#[cfg(test)]
mod real_pty;
