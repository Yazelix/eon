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
use eon_workspace_protocol::TERMINAL_START_TIMEOUT;
use eon_workspace_protocol::v52::{InvokeIntent, PROJECT_ENTRY};
use orbit_protocol::{
    management::LeaseInput,
    session::{Modifiers, PhysicalKey},
};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, LazyLock, Mutex, MutexGuard, mpsc},
    thread,
    time::{Duration, Instant},
};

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
/// `EON_QUICK_FZF_ARGS`: fzf's start action, which runs once fzf holds the
/// terminal in raw mode and before it reads input, writes the request token
/// to `$EON_QUICK_MARKER`. Keep the marker empty if initial startup was
/// cancelled before readiness. The leave key ends fzf with `LEAVE_STATUS`.
/// Both run under `/bin/sh`, whatever the person's shell.
pub(crate) fn fzf_arguments() -> [String; 3] {
    [
        "--with-shell=/bin/sh -c".into(),
        "--bind=start:execute-silent(if [ \"$EON_QUICK_TOKEN\" != initial ] || [ -f \"$EON_QUICK_MARKER.initial.pending\" ]; then printf '%s' \"$EON_QUICK_TOKEN\"; fi > \"$EON_QUICK_MARKER\")".into(),
        format!("--bind=ctrl-alt-shift-page-down:become(exit {LEAVE_STATUS})"),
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

pub(crate) fn marker_endpoint(path: &Path) -> Option<(PathBuf, MarkerKind)> {
    let bytes = path.as_os_str().as_bytes();
    let (stem, kind) = if let Some(stem) = bytes.strip_suffix(b".quick") {
        (stem, MarkerKind::Ready)
    } else {
        let name = bytes.strip_suffix(b".pending")?;
        let separator = name.iter().rposition(|&byte| byte == b'.')?;
        let (prefix, token) = name.split_at(separator);
        let token = &token[1..];
        if token != INITIAL_REQUEST.as_bytes()
            && (token.len() > 80
                || token.split(|&byte| byte == b'-').count() != 3
                || !token
                    .split(|&byte| byte == b'-')
                    .all(|part| !part.is_empty() && part.iter().all(u8::is_ascii_digit)))
        {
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

fn marker_identity(marker: &Path) -> Option<(u64, u64)> {
    let metadata = fs::symlink_metadata(marker).ok()?;
    metadata
        .file_type()
        .is_file()
        .then(|| (metadata.dev(), metadata.ino()))
}

fn ready_for(marker: &Path, token: &str) -> bool {
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(marker)
    else {
        return false;
    };
    let mut bytes = Vec::new();
    file.take((token.len() + 1) as u64)
        .read_to_end(&mut bytes)
        .is_ok()
        && bytes == token.as_bytes()
}

struct Startup {
    token: String,
    pending: PathBuf,
    deadline: Option<Instant>,
}

#[derive(Default)]
struct Pairs {
    starting: HashMap<PathBuf, Startup>,
    leaving: HashMap<PathBuf, Leave>,
}

static PAIRS: LazyLock<Mutex<Pairs>> = LazyLock::new(|| Mutex::new(Pairs::default()));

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
        let ready = marker_identity(marker);
        if let Some(startup) = self.starting.get(marker) {
            let waiting = marker_identity(&startup.pending).is_some()
                && !(ready.is_some() && ready_for(marker, &startup.token));
            if waiting {
                if startup.deadline.is_none_or(|deadline| now < deadline) {
                    return ready.map_or(Screen::Starting, Screen::Quick);
                }
                log.note_once(&format!(
                    "pair {}: quick search still pending after {} s without fzf readiness; clearing request {}",
                    marker.display(),
                    START_RECOVERY.as_secs(),
                    startup.token,
                ));
            }
            if let Err(error) = self.finish_start(marker) {
                log.note_once(&error);
            }
        }
        ready.map_or(Screen::Files, Screen::Quick)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Files,
    Starting,
    Quick((u64, u64)),
}

/// Registers a request before any asynchronous launch or dispatch.
pub(crate) fn quick_search_requested(
    marker: &Path,
    token: &str,
    admitted: Option<Instant>,
) -> Result<(), String> {
    let mut pairs = pairs();
    pairs.finish_start(marker)?;
    let pending = pending_marker(marker, token);
    fs::File::create_new(&pending).map_err(|error| {
        format!(
            "cannot record quick search request {}: {error}",
            pending.display()
        )
    })?;
    pairs.leaving.remove(marker);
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
    pairs.leaving.remove(&marker);
    Ok(())
}

pub(crate) fn any_pending() -> bool {
    let pairs = pairs();
    !pairs.starting.is_empty() || !pairs.leaving.is_empty()
}

/// Holds `marker`'s pair as starting until `forget`.
#[cfg(test)]
pub(crate) fn hold_starting(marker: &Path) {
    pairs().starting.insert(
        marker.to_owned(),
        Startup {
            token: "test".into(),
            pending: marker.with_extension("pending"),
            deadline: None,
        },
    );
}

/// Holds `marker`'s pair as leaving until `forget`.
#[cfg(test)]
pub(crate) fn hold_leaving(marker: &Path) {
    pairs().leaving.insert(marker.to_owned(), Leave::Waiting);
}

#[cfg(test)]
pub(crate) fn forget(marker: &Path) {
    let mut pairs = pairs();
    pairs.starting.remove(marker);
    pairs.leaving.remove(marker);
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

/// A leave of quick search, until fzf has ended. It waits, while quick search
/// starts, for fzf to mark itself up, so a marker not there yet never reads as
/// fzf having ended; once it has seen the marker, it writes the key, and
/// again every `RESEND`, until that marker is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    Waiting,
    Sending {
        marker: (u64, u64),
        first: Instant,
        last: Instant,
        /// Times the key was asked to be written.
        attempts: u32,
        /// Times Orbit wrote it.
        written: u32,
    },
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
}

impl Leave {
    fn step(&mut self, screen: Screen, now: Instant) -> LeaveStep {
        match *self {
            Self::Waiting => match screen {
                Screen::Quick(marker) => {
                    *self = Self::Sending {
                        marker,
                        first: now,
                        last: now,
                        attempts: 1,
                        written: 0,
                    };
                    LeaveStep::Send
                }
                Screen::Starting => LeaveStep::Wait,
                Screen::Files => {
                    LeaveStep::Expired("quick search request ended without fzf readiness".into())
                }
            },
            Self::Sending {
                marker: seen,
                first,
                last,
                attempts,
                written,
            } => {
                if screen != Screen::Quick(seen) {
                    LeaveStep::Done
                } else if now.duration_since(first) >= LEAVE_BOUND {
                    LeaveStep::Expired(format!(
                        "quick search did not leave within {} s; Orbit wrote its key {written} of {attempts} times",
                        LEAVE_BOUND.as_secs()
                    ))
                } else if now.duration_since(last) >= RESEND {
                    *self = Self::Sending {
                        marker: seen,
                        first,
                        last: now,
                        attempts: attempts + 1,
                        written,
                    };
                    LeaveStep::Send
                } else {
                    LeaveStep::Wait
                }
            }
        }
    }
}

impl Leave {
    /// Orbit wrote the key this turn's `Send` asked for.
    fn wrote(&mut self) {
        if let Self::Sending { written, .. } = self {
            *written += 1;
        }
    }
}

/// Records that Orbit wrote the leave key of the pair at `marker`.
fn leave_written(marker: &Path) {
    if let Some(leave) = pairs().leaving.get_mut(marker) {
        leave.wrote();
    }
}

/// A pending leave waits for the current request to reach fzf or end.
fn leave_requested(marker: &Path) {
    pairs()
        .leaving
        .entry(marker.to_path_buf())
        .or_insert(Leave::Waiting);
}

fn advance_leave(
    marker: &Path,
    shown: bool,
    now: Instant,
    log: &DiagnosticLog,
) -> Option<LeaveStep> {
    let mut pairs = pairs();
    if !shown {
        // End a pending leave while keeping a starting request registered until
        // its ready token, failure, exit or recovery bound settles it.
        let step = pairs.leaving.remove(marker).map(|_| LeaveStep::Done);
        pairs.screen(marker, now, log);
        return step;
    }
    let screen = pairs.screen(marker, now, log);
    let step = pairs.leaving.get_mut(marker)?.step(screen, now);
    if matches!(step, LeaveStep::Done | LeaveStep::Expired(_)) {
        pairs.leaving.remove(marker);
    }
    Some(step)
}

/// One turn of the pending leave of the pair in `session` (EON-C18): writes
/// the leave key through the lease, with no quiet window, while fzf has not
/// ended. A person typing or a full input queue keeps the leave for its next
/// copy; any other failure ends it. A leave's end is logged. Returns the
/// turn's step, or none when no leave is pending.
pub(crate) fn drive_leave(
    session: &mut RunningSession,
    shown: bool,
    now: Instant,
    log: &DiagnosticLog,
) -> Option<LeaveStep> {
    let marker = marker(&session.endpoint);
    let step = advance_leave(&marker, shown, now, log)?;
    match &step {
        LeaveStep::Send => match write_leave(session, log) {
            Ok(true) => leave_written(&marker),
            Ok(false) => {}
            Err(detail) => {
                forget_leave(&marker);
                log.record(&format!(
                    "pair {} did not take its quick search leave key: {}",
                    session.id, detail
                ));
            }
        },
        LeaveStep::Expired(detail) => log.record(&format!("pair {}: {detail}", session.id)),
        LeaveStep::Done => log.record(&format!("pair {}: quick search leave ended", session.id)),
        LeaveStep::Wait => {}
    }
    Some(step)
}

fn write_leave(session: &mut RunningSession, log: &DiagnosticLog) -> Result<bool, String> {
    match sessions::send_input(session, leave_input(), 0, log) {
        Ok(_) => Ok(true),
        Err(failure) if sessions::input_refused_for_now(&failure) => Ok(false),
        Err(failure) => Err(failure.failure.detail),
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
    let mut leave = Leave::Waiting;
    loop {
        let now = Instant::now();
        let screen = pairs().screen(&marker, now, log);
        if screen == Screen::Files {
            forget_leave(&marker);
            return Ok(());
        }
        if now >= deadline {
            return Err("Project did not return to Files before the reveal expired".into());
        }
        match leave.step(screen, now) {
            LeaveStep::Wait => {}
            LeaveStep::Send => {
                if write_leave(session, log)? {
                    leave.wrote();
                }
            }
            LeaveStep::Done => return Err("Project changed during reveal".into()),
            LeaveStep::Expired(detail) => return Err(detail),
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

/// `ya exec` addressed to the exact pair whose terminal listens at `endpoint`.
fn ya_exec(ya: &Path, endpoint: &Path) -> Command {
    let mut command = Command::new(ya);
    command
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
/// while quick search starts.
pub(crate) fn forget_leave(marker: &Path) {
    pairs().leaving.remove(marker);
}

/// Forgets ended pairs in `runtime`; owned endpoints, including recovered
/// ones, are direct children of this generation directory.
pub(crate) fn retain_live(runtime: &Path, live: &[PathBuf], log: &DiagnosticLog) {
    let owned_and_gone =
        |marker: &PathBuf| marker.parent() == Some(runtime) && !live.contains(marker);
    let mut pairs = pairs();
    pairs.leaving.retain(|marker, _| !owned_and_gone(marker));
    pairs.starting.retain(|marker, startup| {
        if !owned_and_gone(marker) {
            return true;
        }
        if let Err(error) = remove_marker(&startup.pending) {
            log.note_once(&error);
            return true;
        }
        false
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    None,
    ShowQuickSearch,
    LeaveQuickSearch,
}

/// The intent to dispatch for invoking `entry` on a pair that is `shown` with
/// quick search up or not, and the switch to run once it is accepted. Alt+Z
/// (Project) wants quick search and Alt+Shift+Y (Files) wants Files; a key on
/// its own shown screen keeps the requested intent, which hides the pair on
/// Toggle, and on the other screen switches and keeps the pair shown. A quick
/// search still `starting` is not shown yet: Alt+Z does not ask for it again,
/// and shows the pair on it rather than hiding it.
pub(crate) fn plan(
    entry: &str,
    intent: InvokeIntent,
    shown: bool,
    quick: bool,
    starting: bool,
) -> (InvokeIntent, Switch) {
    let wants_quick = entry == PROJECT_ENTRY;
    let switch = match (wants_quick, quick) {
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
                super::launch_environment::remove_wayland_socket(&mut command)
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
        let root = TempDir::new();
        let path = root.join("terminal-2.quick");
        let now = Instant::now();
        let admitted = now + Duration::from_secs(14);
        let delayed = admitted + Duration::from_secs(34);
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        quick_search_requested(&path, INITIAL_REQUEST, None).unwrap();
        leave_requested(&path);
        quick_search_admitted(&path, admitted);
        assert_eq!(
            advance_leave(&path, true, delayed, &log),
            Some(LeaveStep::Wait)
        );
        assert_eq!(quick_search_state(&path, delayed, &log), (true, true));

        fs::create_dir(&path).unwrap();
        assert_eq!(quick_search_state(&path, delayed, &log), (true, true));
        fs::remove_dir(&path).unwrap();
        fs::write(&path, INITIAL_REQUEST).unwrap();
        assert_eq!(
            advance_leave(&path, true, delayed, &log),
            Some(LeaveStep::Send)
        );
        assert!(!pending_marker(&path, INITIAL_REQUEST).exists());
        fs::remove_file(&path).unwrap();
        assert_eq!(
            advance_leave(&path, true, delayed, &log),
            Some(LeaveStep::Done)
        );

        let token = "1-1-1";
        quick_search_requested(&path, token, Some(now)).unwrap();
        leave_requested(&path);
        assert!(matches!(
            advance_leave(&path, true, now + START_RECOVERY, &log),
            Some(LeaveStep::Expired(_))
        ));
        assert!(!pending_marker(&path, token).exists());
        fs::write(&path, b"").unwrap();
        assert_eq!(
            quick_search_state(&path, now + START_RECOVERY, &log),
            (true, false)
        );
        assert_eq!(advance_leave(&path, true, now + START_RECOVERY, &log), None);
    }

    #[test]
    fn an_older_ready_marker_does_not_retire_a_newer_request() {
        let root = TempDir::new();
        let path = root.join("terminal-2.quick");
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let now = Instant::now();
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
        let root = TempDir::new();
        let path = root.join("terminal-2.quick");
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let now = Instant::now();
        let old = "1-1-0";
        let current = "1-1-1";
        quick_search_requested(&path, old, Some(now)).unwrap();
        quick_search_requested(&path, current, Some(now)).unwrap();
        leave_requested(&path);
        fail_dispatch(&pending_marker(&path, old), "late failure", &log);
        assert_eq!(advance_leave(&path, true, now, &log), Some(LeaveStep::Wait));

        let mut command = Command::new("sh");
        command.args(["-c", "exec sleep 300"]);
        let (_sender, cancelled) = mpsc::channel();
        let failure = dispatch(command, now, &cancelled).unwrap_err();
        assert_eq!(failure, "ya emit-to timed out");
        fail_dispatch(&pending_marker(&path, current), &failure, &log);
        assert!(matches!(
            advance_leave(&path, true, now, &log),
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
        let mut leave = Leave::Waiting;
        assert_eq!(leave.step(Screen::Starting, at(0)), LeaveStep::Wait);
        assert_eq!(leave.step(up, at(1999)), LeaveStep::Send);
        assert_eq!(leave.step(up, at(2100)), LeaveStep::Wait);
        assert_eq!(leave.step(up, at(2249)), LeaveStep::Send);
        assert_eq!(leave.step(up, at(2300)), LeaveStep::Wait);
        assert_eq!(leave.step(Screen::Files, at(2300)), LeaveStep::Done);

        let mut leave = Leave::Waiting;
        assert_eq!(leave.step(up, at(5)), LeaveStep::Send);
        assert_eq!(leave.step(Screen::Quick((1, 8)), at(10)), LeaveStep::Done);

        // Refusal then retry before LEAVE_BOUND finishes Done even if observed late.
        let mut leave = Leave::Waiting;
        assert_eq!(leave.step(up, start), LeaveStep::Send);
        assert_eq!(leave.step(up, start + RESEND), LeaveStep::Send);
        leave.wrote();
        assert_eq!(
            leave.step(Screen::Files, start + LEAVE_BOUND),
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
        let mut leave = Leave::Waiting;
        for tick in 0..8 {
            assert_eq!(leave.step(up, start + RESEND * tick), LeaveStep::Send);
            if tick % 2 == 1 {
                leave.wrote();
            }
        }
        let bound = start + LEAVE_BOUND;
        assert_eq!(
            leave.step(up, bound - Duration::from_millis(1)),
            LeaveStep::Wait
        );
        let expired = |w, a| {
            LeaveStep::Expired(format!(
                "quick search did not leave within 2 s; Orbit wrote its key {w} of {a} times"
            ))
        };
        assert_eq!(leave.step(up, bound), expired(4, 8));
        for (wrote, w) in [(true, 1), (false, 0)] {
            let mut once = Leave::Waiting;
            assert_eq!(once.step(up, start), LeaveStep::Send);
            if wrote {
                once.wrote();
            }
            assert_eq!(once.step(up, bound), expired(w, 1));
        }
    }

    /// A leave asked for twice keeps its first state, and one asked for while
    /// quick search starts waits for readiness. Hiding or a new request
    /// cancels the leave while a starting request stays until fzf listens.
    #[test]
    fn a_pending_leave_is_kept_once_and_ended_by_hiding_or_a_new_quick_search() {
        let root = TempDir::new();
        let path = root.join("terminal-2.quick");
        let now = Instant::now();
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let step = |shown, at| advance_leave(&path, shown, at, &log);
        assert_eq!(step(true, now), None);
        quick_search_requested(&path, INITIAL_REQUEST, Some(now)).unwrap();
        leave_requested(&path);
        assert_eq!(step(true, now), Some(LeaveStep::Wait));
        fs::write(&path, INITIAL_REQUEST).unwrap();
        assert_eq!(step(true, now), Some(LeaveStep::Send));
        leave_requested(&path);
        assert_eq!(step(true, now), Some(LeaveStep::Wait));
        assert!(any_pending());
        assert_eq!(step(false, now), Some(LeaveStep::Done));
        assert_eq!(step(true, now), None);
        fs::remove_file(&path).unwrap();

        leave_requested(&path);
        quick_search_requested(&path, "1-1-1", Some(now)).unwrap();
        assert_eq!(step(true, now), None);
        assert!(pending_marker(&path, "1-1-1").exists());
        leave_requested(&path);
        assert_eq!(step(false, now), Some(LeaveStep::Done));
        quick_search_settled(&path).unwrap();

        let late = now + LEAVE_BOUND + RESEND;
        fs::write(&path, "").unwrap();
        leave_requested(&path);
        assert_eq!(step(true, now), Some(LeaveStep::Send));
        assert_eq!(step(true, now + RESEND), Some(LeaveStep::Send));
        fs::remove_file(&path).unwrap();
        assert_eq!(step(true, late), Some(LeaveStep::Done));
        assert_eq!(step(true, late), None);

        leave_requested(&path);
        retain_live(&root, &[], &log);
        assert_eq!(step(true, now), None);
        leave_requested(&path);
        forget_leave(&path);
        assert_eq!(step(true, now), None);
    }

    /// Hiding a starting pair keeps its request until fzf listens, fails, exits or its bound expires.
    #[test]
    fn hiding_a_starting_pair_keeps_its_request_until_it_listens_or_settles() {
        let root = TempDir::new();
        let path = root.join("terminal-2.quick");
        let log = DiagnosticLog::open_in(Ok(root.join("logs")), "g1-test", "eon");
        let now = Instant::now();
        let token = "1-1-1";
        let pending = pending_marker(&path, token);
        quick_search_requested(&path, token, Some(now)).unwrap();
        assert_eq!(advance_leave(&path, false, now, &log), None);
        assert!(pending.exists());
        assert!(pairs().starting.contains_key(&path));
        leave_requested(&path);
        assert_eq!(advance_leave(&path, true, now, &log), Some(LeaveStep::Wait));
        fs::write(&path, token).unwrap();
        assert_eq!(advance_leave(&path, true, now, &log), Some(LeaveStep::Send));
        assert!(!pending.exists());
        fs::remove_file(&path).unwrap();
        assert_eq!(advance_leave(&path, true, now, &log), Some(LeaveStep::Done));
        quick_search_requested(&path, "1-1-2", Some(now)).unwrap();
        assert_eq!(advance_leave(&path, false, now, &log), None);
        fail_dispatch(&pending_marker(&path, "1-1-2"), "late failure", &log);
        assert_eq!(advance_leave(&path, false, now, &log), None);
        assert!(!pairs().starting.contains_key(&path));
        quick_search_requested(&path, "1-1-3", Some(now)).unwrap();
        assert_eq!(advance_leave(&path, false, now, &log), None);
        leave_requested(&path);
        fs::remove_file(pending_marker(&path, "1-1-3")).unwrap();
        assert!(matches!(
            advance_leave(&path, true, now, &log),
            Some(LeaveStep::Expired(_))
        ));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert!(!pairs().starting.contains_key(&path));
        assert!(!pairs().leaving.contains_key(&path));
        quick_search_requested(&path, "1-1-4", Some(now)).unwrap();
        assert_eq!(advance_leave(&path, false, now, &log), None);
        assert_eq!(
            advance_leave(&path, false, now + START_RECOVERY, &log),
            None
        );
        assert!(!pairs().starting.contains_key(&path));
        assert!(!pending_marker(&path, "1-1-4").exists());
        quick_search_requested(&path, "1-1-5", Some(now)).unwrap();
        fs::write(&path, "1-1-5").unwrap();
        assert_eq!(advance_leave(&path, false, now, &log), None);
        assert!(!pending_marker(&path, "1-1-5").exists() && !any_pending_in(&root));
        assert!(path.exists());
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
        let live_leave = pairs().leaving[&live];
        let other_leave = pairs().leaving[&other];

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
        assert!(arguments[1].starts_with("--bind=start:execute-silent("));
        assert!(arguments[1].contains("\"$EON_QUICK_MARKER\""));
        assert!(arguments[1].contains("\"$EON_QUICK_TOKEN\""));
        assert_eq!(
            arguments[2],
            format!("--bind=ctrl-alt-shift-page-down:become(exit {LEAVE_STATUS})")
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
        use Switch::{LeaveQuickSearch as Leave, None, ShowQuickSearch as Show};
        // (entry, intent, shown, quick, starting) → (dispatched intent, switch)
        let cases = [
            // Alt+Z: hidden shows quick search, unless it is already up.
            (PROJECT_ENTRY, Toggle, false, false, false, Toggle, Show),
            (PROJECT_ENTRY, Toggle, false, true, false, Toggle, None),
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
