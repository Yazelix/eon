//! A small blocking client for persistent `eon-orbit` terminals. The crate README covers surface
//! sizes, frame revisions and each session's limits.
//!
//! ```no_run
//! use orbit_client::protocol::session::{Modifiers, PhysicalKey, ServerMessage};
//! use orbit_client::{Attachment, Launch, socket_directory};
//!
//! let socket = socket_directory("my-app")?.join("main.sock");
//! Launch::new(&socket).command(["bash"]).spawn()?; // it outlives this process
//! let (mut receiver, mut sender) = Attachment::connect(&socket)?.split();
//! sender.text("echo hi")?;
//! sender.key(PhysicalKey::ENTER, Modifiers::empty())?;
//! while let Some(message) = receiver.recv()? {
//!     if let ServerMessage::Frame(frame) = message {
//!         println!("{} rows", frame.rows.len());
//!     }
//! }
//! # Ok::<(), orbit_client::Error>(())
//! ```

#[cfg(test)]
mod tests;

pub use orbit_protocol as protocol;

use protocol::session::{self, ClientMessage, KeyAction, KeyEvent};
use protocol::session::{Modifiers, PhysicalKey, ServerMessage};
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::os::unix::{ffi::OsStrExt, net::UnixStream, process::CommandExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{atomic, mpsc};
use std::time::{Duration, Instant};
use std::{env, ffi::OsString, fmt, fs, path::Path, path::PathBuf, thread};

const POLL: Duration = Duration::from_millis(10);

/// Why a launch, attachment or message failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The operating system refused an operation, or an argument was invalid.
    Io(io::Error),
    /// Another client holds the attachment or is negotiating for it.
    Busy,
    /// The server closed the connection before attaching. An `eon-orbit` server does so to a
    /// client of another ORBS revision, without naming its own, and while it stops.
    Refused,
    /// The server answered the handshake with neither `Attached` nor `Busy`.
    Unexpected(Box<ServerMessage>),
    /// A message broke the protocol. `UnsupportedVersion` carries the revision the peer sent.
    Protocol(session::Error),
    /// The server exited before it was ready, for example because it rejected its arguments.
    Exited(ExitStatus),
    /// The server published no socket within the launch timeout.
    Timeout,
    /// A launch failed with `primary`, and then its child could not be collected.
    LaunchCleanup {
        primary: Box<Error>,
        cleanup: io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Busy => f.write_str("another client is attached"),
            Self::Refused => f.write_str("the server closed the connection before attaching"),
            Self::Unexpected(message) => write!(f, "unexpected handshake answer: {message:?}"),
            Self::Protocol(error) => error.fmt(f),
            Self::Exited(status) => write!(f, "the server exited before it was ready: {status}"),
            Self::Timeout => f.write_str("the server published no socket in time"),
            Self::LaunchCleanup { primary, cleanup } => {
                write!(f, "{primary}, and its child was not collected: {cleanup}")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<session::Error> for Error {
    fn from(error: session::Error) -> Self {
        Self::Protocol(error)
    }
}

/// The app's private socket directory, created if missing: `$XDG_RUNTIME_DIR/APP` when that
/// variable is absolute, else `/tmp/APP-UID`. It must be a real mode-0700 directory of this user.
/// `app` must not be empty, contain `/`, or start with `~` or `.`.
pub fn socket_directory(app: &str) -> Result<PathBuf, Error> {
    private_directory(app, env::var_os("XDG_RUNTIME_DIR"), Path::new("/tmp"))
}

fn private_directory(app: &str, runtime: Option<OsString>, tmp: &Path) -> Result<PathBuf, Error> {
    if app.is_empty() || app.contains('/') || app.starts_with(['~', '.']) {
        return Err(invalid("app name").into());
    }
    let runtime = runtime.map(PathBuf::from).filter(|root| root.is_absolute());
    let uid = effective_uid(runtime.as_deref().unwrap_or(tmp))?;
    let directory = match runtime {
        Some(root) => root.join(app),
        None => tmp.join(format!("{app}-{uid}")),
    };
    create_private(&directory)?;
    let metadata = fs::symlink_metadata(&directory)?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o7777 != 0o700 {
        let message = format!("{} is not a private directory", directory.display());
        return Err(io::Error::new(ErrorKind::PermissionDenied, message).into());
    }
    Ok(directory)
}

/// Creates a mode-0700 directory, or returns false if the name is taken.
fn create_private(path: &Path) -> io::Result<bool> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        created => created.map(|()| true),
    }
}

/// std has no `geteuid`, and this crate takes neither `unsafe` nor libc, so the owner of a
/// directory it just created tells it the UID.
fn effective_uid(base: &Path) -> io::Result<u32> {
    static NEXT: atomic::AtomicU32 = atomic::AtomicU32::new(0);
    loop {
        let next = NEXT.fetch_add(1, atomic::Ordering::Relaxed);
        let probe = base.join(format!(".orbit-{}-{next}", std::process::id()));
        if create_private(&probe)? {
            let metadata = fs::symlink_metadata(&probe);
            fs::remove_dir(&probe)?;
            return Ok(metadata?.uid());
        }
    }
}

/// Refuses a socket without a name, or with one that Orbit reserves for unpublished sockets.
fn check_name(socket: &Path) -> io::Result<()> {
    match socket.file_name() {
        Some(name) if !session::reserved_presentation_basename(name.as_bytes()) => Ok(()),
        _ => Err(invalid("socket name")),
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, format!("invalid {what}"))
}

/// The single interactive attachment to a server. Dropping it, or both halves of its
/// [`split`](Self::split), detaches and leaves the session running. So does [`Sender::detach`].
#[derive(Debug)]
pub struct Attachment(Receiver, Sender);

impl Attachment {
    /// Attaches to `socket`, whose parent must be private, as [`socket_directory`] ensures. Just
    /// after another client leaves, the server may still answer [`Error::Busy`].
    pub fn connect(socket: impl AsRef<Path>) -> Result<Self, Error> {
        check_name(socket.as_ref())?;
        Self::handshake(UnixStream::connect(socket)?)
    }

    /// Attaches over a blocking stream. The caller first checks the address it connected to (a
    /// private parent, and no name starting with `~`) and applies its own policy to the peer.
    pub fn handshake(stream: UnixStream) -> Result<Self, Error> {
        let mut attachment = Self(Receiver(stream.try_clone()?), Sender(stream));
        // The server may answer `Busy` and close before `Hello`, so read even if the write fails.
        let answer = match attachment.send(&ClientMessage::Hello) {
            Err(Error::Io(error)) if !closed(&error) => return Err(error.into()),
            _ => attachment.recv(),
        };
        match answer {
            Ok(Some(ServerMessage::Attached)) => Ok(attachment),
            Ok(Some(ServerMessage::Busy)) => Err(Error::Busy),
            Ok(Some(message)) => Err(Error::Unexpected(Box::new(message))),
            Ok(None) => Err(Error::Refused),
            Err(error) => Err(error),
        }
    }

    /// Sends one message.
    pub fn send(&mut self, message: &ClientMessage) -> Result<(), Error> {
        self.1.send(message)
    }

    /// Waits for the next message, as [`Receiver::recv`] does.
    pub fn recv(&mut self) -> Result<Option<ServerMessage>, Error> {
        self.0.recv()
    }

    /// Splits the attachment, so one thread can wait for messages while another sends.
    pub fn split(self) -> (Receiver, Sender) {
        (self.0, self.1)
    }
}

fn closed(error: &io::Error) -> bool {
    use ErrorKind::{BrokenPipe, ConnectionReset, UnexpectedEof};
    matches!(error.kind(), BrokenPipe | ConnectionReset | UnexpectedEof)
}

/// The receiving half of an [`Attachment`]. Keep receiving, and draw on another thread: the server
/// disconnects a client whose unread messages pass its bound. A debug build can be too slow, so use
/// a release build. The crate README's [Keep receiving] section explains both.
///
/// [Keep receiving]: https://github.com/eonterm/eon/blob/edge/orbit/crates/client/README.md#keep-receiving
#[derive(Debug)]
pub struct Receiver(UnixStream);

impl Receiver {
    /// Waits for the next message. `None` means the connection is closed. The server closes
    /// it when it is stopped, and when this client reads too slowly, which leaves the session
    /// running. Either can cut a message short, and that part is dropped. When the session's
    /// command exits, a client that keeps receiving gets [`ServerMessage::Exited`] first.
    pub fn recv(&mut self) -> Result<Option<ServerMessage>, Error> {
        match self.message() {
            Err(Error::Io(error)) if closed(&error) => Ok(None),
            answer => answer,
        }
    }

    fn message(&mut self) -> Result<Option<ServerMessage>, Error> {
        let mut message = vec![0; session::HEADER_BYTES];
        self.0.read_exact(&mut message)?;
        let Some(length) = session::server_message_len(&message)? else {
            return Ok(None);
        };
        message.resize(length, 0);
        self.0.read_exact(&mut message[session::HEADER_BYTES..])?;
        Ok(Some(session::decode_server_message(&message)?))
    }
}

/// The sending half of an [`Attachment`].
#[derive(Debug)]
pub struct Sender(UnixStream);

impl Sender {
    /// Sends one message.
    pub fn send(&mut self, message: &ClientMessage) -> Result<(), Error> {
        let message = session::encode_client_message(message)?;
        Ok(self.0.write_all(&message)?)
    }

    /// Types `text` as one commit of at most `session::MAX_KEY_TEXT_BYTES` bytes.
    pub fn text(&mut self, text: &str) -> Result<(), Error> {
        let (key, held) = (PhysicalKey::UNIDENTIFIED, Modifiers::empty());
        self.send(&ClientMessage::Key(KeyEvent {
            text: Some(text.into()),
            ..KeyEvent::us_qwerty(key, held, KeyAction::Press)
        }))
    }

    /// Presses a key, such as `PhysicalKey::ENTER`, or C with `Modifiers::CTRL`. Letters, digits
    /// and punctuation follow the US-QWERTY layout, as in [`KeyEvent::us_qwerty`]. A server on
    /// macOS treats Option as unmapped, so Alt with X types `x` there, not `ESC x`. Number-pad
    /// digits and the `INTL` keys carry no text, so type their characters with [`text`](Self::text).
    pub fn key(&mut self, key: PhysicalKey, modifiers: Modifiers) -> Result<(), Error> {
        let event = KeyEvent::us_qwerty(key, modifiers, KeyAction::Press);
        self.send(&ClientMessage::Key(event))
    }

    /// Detaches and leaves the session running, even while the [`Receiver`] waits on another
    /// thread. Its `recv` then ends with `None`.
    pub fn detach(self) -> Result<(), Error> {
        match self.0.shutdown(Shutdown::Both) {
            // The server may have closed the connection already.
            Err(error) if error.kind() != ErrorKind::NotConnected => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// Launches `eon-orbit serve SOCKET -- COMMAND` to outlive this process and its terminal.
///
/// The server is recognized by the socket that appears, so nothing else may launch or publish at
/// this socket until [`spawn`](Self::spawn) returns. It must be an ordinary `eon-orbit` running as
/// this user. This process must not wait for it elsewhere or change its `SIGCHLD` handling.
#[derive(Clone, Debug)]
pub struct Launch {
    program: OsString,
    socket: PathBuf,
    command: Vec<OsString>,
    timeout: Duration,
}

impl Launch {
    /// Prepares a launch at `socket`, whose parent must be private, as [`socket_directory`] ensures.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            program: "eon-orbit".into(),
            socket: socket.into(),
            command: Vec::new(),
            timeout: Duration::from_secs(5),
        }
    }

    /// Selects the server program. The default is `eon-orbit` on `PATH`.
    pub fn program(self, program: impl Into<OsString>) -> Self {
        let program = program.into();
        Self { program, ..self }
    }

    /// Selects the session's command. With none, Orbit runs `$SHELL`, or `/bin/sh` if unset.
    pub fn command<I: IntoIterator<Item = S>, S: Into<OsString>>(self, argv: I) -> Self {
        let command = argv.into_iter().map(Into::into).collect();
        Self { command, ..self }
    }

    /// Bounds the wait for the socket, by default 5 seconds. Collecting a failed server may add
    /// to that.
    pub fn timeout(self, timeout: Duration) -> Self {
        Self { timeout, ..self }
    }

    /// Starts the server and waits for its socket, without connecting to it. A launch that fails
    /// kills and collects its server first.
    pub fn spawn(self) -> Result<Server, Error> {
        check_name(&self.socket)?;
        let before = identity(&self.socket)?;
        let child = self.server().spawn()?;
        let (pid, started) = (child.id(), Instant::now());
        let ready = || identity(&self.socket).map(|now| now.is_some() && now != before);
        let pause = || {
            thread::sleep(POLL);
            started.elapsed() < self.timeout
        };
        let operations = Operations {
            poll: Child::try_wait,
            kill: Child::kill,
            wait: Child::wait,
        };
        supervise(child, operations, ready, pause, reap)?;
        let socket = self.socket;
        Ok(Server { pid, socket })
    }

    fn server(&self) -> Command {
        let mut command = Command::new(&self.program);
        // `serve` refuses a path that reads as an option, such as `--resume-stops`, and one without
        // a directory part.
        let path = self.socket.as_os_str().as_bytes();
        let refused = path.starts_with(b"-") || !path.contains(&b'/');
        let prefix = Path::new(if refused { "." } else { "" });
        command.arg("serve").arg(prefix.join(&self.socket));
        if !self.command.is_empty() {
            command.arg("--").args(&self.command);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null());
        // Its own process group keeps the server clear of this terminal's hangup.
        command.stderr(Stdio::null()).process_group(0);
        command
    }
}

/// A launched server. Dropping it neither stops nor waits for the session.
#[derive(Debug)]
pub struct Server {
    pid: u32,
    socket: PathBuf,
}

impl Server {
    /// The server's process ID, for information. The system may reuse it after the server exits.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The socket to attach to.
    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

/// What tells a new socket from a stale one, even if it reuses the inode.
fn identity(path: &Path) -> io::Result<Option<(u64, u64, i64, i64)>> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.file_type().is_socket() => Ok(None),
        Ok(m) => Ok(Some((m.dev(), m.ino(), m.ctime(), m.ctime_nsec()))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The child operations a launch uses, so tests can supply their results.
struct Operations<P> {
    poll: fn(&mut P) -> io::Result<Option<ExitStatus>>,
    kill: fn(&mut P) -> io::Result<()>,
    wait: fn(&mut P) -> io::Result<ExitStatus>,
}

/// Waits until the child is ready, then hands it to the reaper that `start` runs. Every failure
/// collects the child first.
fn supervise<P>(
    mut child: P,
    operations: Operations<P>,
    mut ready: impl FnMut() -> io::Result<bool>,
    mut pause: impl FnMut() -> bool,
    start: impl FnOnce(mpsc::Receiver<P>) -> io::Result<()>,
) -> Result<(), Error> {
    let polled = loop {
        // The exit check follows the readiness check, so an exited child is never ready.
        match ready().and_then(|ready| Ok((ready, (operations.poll)(&mut child)?))) {
            Ok((_, Some(status))) => return Err(Error::Exited(status)),
            Ok((true, None)) => break Ok(()),
            Ok((false, None)) if pause() => {}
            Ok((false, None)) => break Err(Error::Timeout),
            Err(error) => break Err(error.into()),
        }
    };
    let (sender, receiver) = mpsc::channel();
    // The child moves only once the reaper runs, so a failed start cannot drop it uncollected.
    let primary = match polled.and_then(|()| Ok(start(receiver)?)) {
        Ok(()) => match sender.send(child) {
            Ok(()) => return Ok(()),
            Err(mpsc::SendError(unsent)) => {
                child = unsent;
                io::Error::other("the reaper stopped").into()
            }
        },
        Err(error) => error,
    };
    // Killing fails when the child is already gone, so only the wait decides.
    let _ = (operations.kill)(&mut child);
    Err(match collect(&mut child, operations.wait) {
        Ok(_) => primary,
        Err(cleanup) => Error::LaunchCleanup {
            primary: Box::new(primary),
            cleanup,
        },
    })
}

fn collect<P>(child: &mut P, wait: fn(&mut P) -> io::Result<ExitStatus>) -> io::Result<ExitStatus> {
    loop {
        match wait(child) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            waited => return waited,
        }
    }
}

/// Runs the thread that reaps the server while this process lives.
fn reap(server: mpsc::Receiver<Child>) -> io::Result<()> {
    let reaper = thread::Builder::new().name("orbit-reaper".into());
    let reaper = reaper.stack_size(64 * 1024).spawn(move || {
        let child = server.recv();
        child.map(|mut child| collect(&mut child, Child::wait))
    });
    reaper.map(drop)
}
