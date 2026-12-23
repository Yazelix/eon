//! An outside embedder's view of Orbit through `eon-orbit-client` alone: launching, attaching,
//! refusals, and sessions that outlive their launcher and its terminal (ORB-C19). It also reads the
//! screen that the `attach` example draws.

use crate::terminal_identity::row_text;
use crate::{native_process::controlling_pty, stale_socket::leave_socket, support::*};
use orbit_client::{Attachment, Error, Launch, Receiver, Sender};
use orbit_protocol::session::{
    ClientMessage, KeyAction, Modifiers, PhysicalKey, ServerMessage, VERSION,
};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::{net::UnixStream, process::CommandExt, process::ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::{env, ffi::OsStr, ffi::OsString, fs, net::Shutdown, sync::mpsc, thread, time::Instant};

#[path = "../../crates/client/examples/attach.rs"]
mod attach_example;

/// Marks the embedder process this check starts, and names its socket.
const HELPER: &str = "ORBIT_CLIENT_EMBED_HELPER";

/// That socket, in the embedder's working directory. As a bare argument it would be an option.
const HELPER_SOCKET: &str = "--resume-stops";

/// Marks the process that runs the `attach` example, and holds the example's socket.
const ATTACH_SOCKET: &str = "ORBIT_ATTACH_EXAMPLE_SOCKET";

fn launch(socket: &Path) -> Launch {
    let launch = Launch::new(socket).timeout(HANG);
    launch.program(env::var_os("ORBIT_BIN").expect("ORBIT_BIN"))
}

/// Connects on another thread, so that a server that never answers fails the check by name.
fn connect(socket: &Path) -> Result<Attachment, Error> {
    let socket = socket.to_owned();
    let answer = thread::spawn(move || Attachment::connect(socket));
    wait_state("the server's handshake answer", || answer.is_finished());
    answer.join().expect("the handshake")
}

/// Attaches, waiting out the moment in which the server still holds the last client.
fn attach(socket: &Path) -> Attachment {
    let deadline = Instant::now() + HANG;
    loop {
        match connect(socket) {
            Err(Error::Busy) if Instant::now() < deadline => sleep(0.01),
            answer => return answer.expect("attach"),
        }
    }
}

fn enter(sender: &mut Sender) {
    let pressed = sender.key(PhysicalKey::ENTER, Modifiers::empty());
    pressed.expect("press Enter");
}

/// Waits for a frame that shows `expected` and hands the receiver back. Another thread receives, so
/// a server that sends nothing more fails the check with the text that is on the screen.
fn shows(mut receiver: Receiver, expected: &str) -> Receiver {
    let (sender, screens) = mpsc::channel();
    let wanted = expected.to_owned();
    thread::spawn(move || {
        while let Some(message) = receiver.recv().expect("a message") {
            let ServerMessage::Frame(frame) = message else {
                continue;
            };
            let rows = (0..frame.rows.len()).map(|row| row_text(&frame, row));
            let rows: Vec<_> = rows.filter(|row| !row.is_empty()).collect();
            if rows.iter().any(|row| row.contains(&wanted)) {
                return drop(sender.send(Ok(receiver)));
            }
            let _ = sender.send(Err(rows));
        }
    });
    let (deadline, mut screen) = (Instant::now() + HANG, Vec::new());
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match screens.recv_timeout(left) {
            Ok(Ok(receiver)) => return receiver,
            Ok(Err(rows)) if !left.is_zero() => screen = rows,
            last => panic!("expected {expected}, but the screen shows {screen:?}: {last:?}"),
        }
    }
}

/// A session the client launched. Dropping it stops the server, even when the check fails. The
/// start time tells that server from a later process with its ID.
struct Session {
    server: i32,
    start: u64,
    child: i32,
    socket: PathBuf,
}

impl Session {
    fn new(server: i32, socket: &Path) -> Self {
        let start = process_start(server as u32);
        running().push(server);
        let mut session = Self {
            server,
            start,
            child: 0,
            socket: socket.into(),
        };
        wait_state("the PTY child", || {
            session.child = pty_child(server).unwrap_or_default();
            session.child != 0
        });
        session
    }

    /// A later client types a line, waits for the same child to show `expected`, and detaches.
    fn converse(&self, line: &str, expected: &str) {
        let (receiver, mut sender) = attach(&self.socket).split();
        sender.text(line).expect("type");
        enter(&mut sender);
        shows(receiver, expected);
        assert_eq!(pty_child(self.server), Some(self.child));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if try_process_start(self.server as u32) == Some(self.start) {
            let _ = try_signal(self.server, libc::SIGTERM);
        }
        let deadline = Instant::now() + seconds(10.0);
        while alive(self.server) && Instant::now() < deadline {
            sleep(0.01);
        }
        running().retain(|&server| server != self.server);
    }
}

/// A failed launch names its cause, collects its child and publishes nothing. No other child may
/// exist yet, so the last wait finds one only if a launch left it.
fn failed_launches() {
    let directory = TempDir::new();
    let socket = directory.join("orbit.sock");
    let silent = executable(&directory, "silent", "#!/bin/sh\nexec sleep 600\n");
    let stale = directory.join("stale.sock");
    leave_socket(&stale, 0o600);
    for socket in [&socket, &stale] {
        let launch = Launch::new(socket).program(&silent);
        let result = launch.timeout(seconds(0.3)).spawn();
        assert!(matches!(result, Err(Error::Timeout)), "{result:?}");
    }
    let rejected = "#!/bin/sh\nexec \"$ORBIT_BIN\" serve unexpected \"$@\"\n";
    let rejected = executable(&directory, "rejected", rejected);
    let result = Launch::new(&socket).program(rejected).spawn();
    assert!(
        matches!(result, Err(Error::Exited(status)) if status.code() == Some(1)),
        "{result:?}"
    );
    assert_eq!(
        rustix::process::wait(rustix::process::WaitOptions::NOHANG).err(),
        Some(rustix::io::Errno::CHILD)
    );
    assert!(!socket.exists(), "a failed launch published its socket");
}

/// The real server drops the client's own Hello without a byte once it carries another revision.
fn refused(socket: &Path) {
    let (client, mut relay) = UnixStream::pair().expect("a socket pair");
    let mut server = UnixStream::connect(socket).expect("connect");
    for end in [&client, &relay, &server] {
        end.set_read_timeout(Some(HANG)).expect("a read timeout");
    }
    let relay = thread::spawn(move || {
        let mut hello = encode(&ClientMessage::Hello);
        let mut sent = vec![0; hello.len()];
        relay.read_exact(&mut sent).expect("the client's Hello");
        assert_eq!(sent, hello);
        hello[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
        server.write_all(&hello).expect("forward Hello");
        let mut answer = Vec::new();
        server.read_to_end(&mut answer).expect("the server's EOF");
        assert_eq!(answer, b"");
    });
    let result = Attachment::handshake(client);
    relay.join().expect("the relay");
    assert!(matches!(result, Err(Error::Refused)), "{result:?}");
}

/// The embedder process: launches with no command, attaches, and records its server. It stops that
/// server itself unless the parent gives its word, and then exits, or hangs its terminal up.
pub fn helper() {
    let Some(socket) = env::var_os(HELPER).map(PathBuf::from) else {
        return;
    };
    let channel = io::stdout().as_fd().try_clone_to_owned();
    let mut channel = UnixStream::from(channel.expect("the channel"));
    // Shorter than any wait of the parent, so that this process reports its own cause.
    let mut launch = launch(&socket).timeout(HANG / 2);
    if env::var_os("SHELL").is_none() {
        launch = launch.command(Vec::<OsString>::new()); // the same as leaving it out
    }
    let server = launch.spawn();
    let server = server.unwrap_or_else(|error| panic!("launch at {socket:?}: {error}"));
    let session = Session::new(server.pid() as i32, &socket);
    let _attachment = attach(&socket);
    fs::write("server.pid", format!("{}\n", server.pid())).expect("record");
    channel.read_exact(&mut [0]).expect("the parent's word");
    std::mem::forget(session); // the parent stops it from here on
    rustix::stdio::dup2_stderr(channel).expect("close the terminal's other side");
}

/// A running embedder process and the channel to it, its stdout. At the channel's end it stops a
/// server it still holds. Dropping this ends the channel and collects it, even if the check fails.
struct Embedder(Child, UnixStream);

impl Embedder {
    /// Starts the helper and takes over its server. The word comes last, so it always has an owner.
    fn start(directory: &Path, setup: impl FnOnce(&mut Command)) -> (Self, Session) {
        let (channel, end) = UnixStream::pair().expect("a channel");
        let mut command = Command::new(env::current_exe().expect("the test executable"));
        command.args(["--ignored", "--exact", "orbit_client_embed_helper"]);
        command.env(HELPER, HELPER_SOCKET).current_dir(directory);
        command.stdin(Stdio::null()).stdout(OwnedFd::from(end));
        setup(&mut command);
        let mut helper = Self(command.spawn().expect("start the helper"), channel);
        drop(command); // and with it this process's copies of the helper's ends
        let server = read_pid(&directory.join("server.pid"));
        let session = Session::new(server, &directory.join(HELPER_SOCKET));
        helper.1.write_all(&[0]).expect("give the word");
        (helper, session)
    }

    /// Waits for the embedder to end by itself, for the reason that `what` names.
    fn ended(mut self, what: &str) -> ExitStatus {
        wait_state(what, || !matches!(self.0.try_wait(), Ok(None)));
        self.0.wait().expect("the embedder's status")
    }
}

impl Drop for Embedder {
    fn drop(&mut self) {
        let _ = self.1.shutdown(Shutdown::Write);
        // Longer than all the helper's own waits together, since killing it could leave its server.
        let _ = self.1.set_read_timeout(Some(4 * HANG));
        let _ = io::copy(&mut self.1, &mut io::stderr()); // its report, until it ends
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Alt reaches the program with a letter and with punctuation, and Ctrl with a letter once it turns
/// on the Kitty keyboard protocol. Orbit leaves macOS Option unmapped, so Alt adds no ESC there.
fn modified_keys(attachment: Attachment) {
    let (receiver, mut sender) = attachment.split();
    let mac = cfg!(target_os = "macos");
    let alt = if mac { "<b.>" } else { r"<$'\Eb\E.'>" };
    let letter_and_period = [PhysicalKey::B, PhysicalKey::PERIOD];
    let mut receiver = shows(receiver, "ready");
    for (keys, held, expected) in [
        (&letter_and_period[..], Modifiers::ALT, alt),
        (&[PhysicalKey::C], Modifiers::CTRL, r"<$'\E[99;5u'>"),
    ] {
        for &key in keys {
            sender.key(key, held).expect("press");
        }
        enter(&mut sender);
        receiver = shows(receiver, expected);
    }
}

/// The process that runs the `attach` example. The example takes its socket from the first argument,
/// so without this check's own socket there it must not start: it would use a person's default one.
pub fn attach_example_helper() {
    let Some(socket) = env::var_os(ATTACH_SOCKET) else {
        return;
    };
    assert_eq!(env::args_os().nth(1), Some(socket), "the first argument");
    attach_example::main().expect("the example");
}

/// Reads frames until `ready` accepts the screen, which is its rows and the cursor's column and row.
fn screen(
    peer: &mut Peer,
    ready: impl Fn(&[String], (u16, u16)) -> bool,
) -> (Vec<String>, (u16, u16)) {
    let mut rows = Vec::new();
    loop {
        match peer.receive_within() {
            Some(ServerMessage::Frame(frame)) => {
                rows = (0..24).map(|row| row_text(&frame, row)).collect();
                let at = frame.cursor.viewport.expect("a cursor");
                if ready(&rows, (at.x, at.y)) {
                    return (rows, (at.x, at.y));
                }
            }
            Some(ServerMessage::Accepted) => {}
            other => panic!("after {rows:#?}: {:?}", other.map(|other| brief(&other))),
        }
    }
}

/// The `attach` example inside an outer session, whose frames are what a person sees in a terminal
/// of 80 by 24. The example's `bash` is a script that writes the first and the last row. It exits on
/// the line `x`, and on `c` it stops its server, which then closes the connection without Exited.
/// `end` is what the example prints then. The script's time limits bound a session that nobody stops.
fn attach_example_screen(typed: char, end: &str) {
    let directory = TempDir::new();
    let shell = "printf '\\e[Hprompt>\\e7\\e[24Hdrawn\\e8'; IFS= read -r -t 30 line\n\
                 case $line in x) exit 3;; c) kill $PPID; read -r -t 30;; esac";
    let record = directory.join("server.pid");
    let (bash, pid) = (bash(), record.display());
    let shell = format!("#!{}\necho $PPID >'{pid}'\n{shell}\n", bash.display());
    executable(&directory, "bash", &shell);
    let orbit = PathBuf::from(env::var_os("ORBIT_BIN").expect("ORBIT_BIN"));
    let path = env::var_os("PATH").unwrap_or_default();
    let first = [directory.to_path_buf(), orbit.parent().expect("bin").into()];
    let path = env::join_paths(first.into_iter().chain(env::split_paths(&path))).expect("PATH");
    let socket = directory.join("inner.sock");
    let example = env::current_exe().expect("the test executable");
    let test = "--ignored --exact orbit_attach_example_helper --nocapture";
    let mut command = vec![example.as_os_str(), socket.as_os_str()];
    command.extend(test.split(' ').map(OsStr::new));
    let env = [(ATTACH_SOCKET, &*socket), ("PATH", Path::new(&path))];
    let mut outer = Server::launch(&directory, &command, &env, &[], &[]);
    let _session = Session::new(read_pid(&record), &socket);
    let mut peer = Peer::attach(&outer.path, HANG.as_secs_f64());

    // The example draws row 24 last and then moves the cursor off it, whether or not that scrolls.
    let (rows, cursor) = screen(&mut peer, |rows, (_, y)| {
        let last = rows.iter().position(|row| row == "drawn");
        last.is_some_and(|last| last != usize::from(y))
    });
    assert_eq!([&rows[0], &rows[23]], ["prompt>", "drawn"], "{rows:#?}");
    assert_eq!(cursor, (7, 0), "a typed line would not follow the prompt");
    peer.send(&key(typed, KeyAction::Press));
    peer.send(&crate::support::enter(KeyAction::Press));
    let ended = |rows: &[String]| rows.iter().position(|row| row == end);
    let (rows, _) = screen(&mut peer, |rows, _| ended(rows).is_some());
    assert_eq!(rows[ended(&rows).unwrap() - 1], "drawn", "{rows:#?}");
    drop(peer);
    outer.passed(0, 10.0);
}

pub fn run() {
    failed_launches();
    attach_example_screen('x', "[exited 3]");
    attach_example_screen('c', "[the server closed the connection]");

    // The launch replaces a stale socket, and the handle names the new one. The shell quotes each
    // line it reads, unprocessed by the terminal, and then turns on the Kitty keyboard protocol.
    let directory = TempDir::new();
    let socket = directory.join("orbit.sock");
    let shell = "stty -icanon -isig -echo; printf 'ready\\n'\n\
                 while IFS= read -r line; do printf '\\e[>1u<%q>\\n' \"$line\"; done";
    let shell = format!("#!{}\n{shell}\n", bash().display());
    let shell = executable(&directory, "shell", &shell);
    leave_socket(&socket, 0o600);
    let server = launch(&socket).command([&shell]).spawn().expect("launch");
    let session = Session::new(server.pid() as i32, server.socket());

    // Nobody has attached yet, so only the silent peer's negotiation can make this Busy.
    let silent = UnixStream::connect(&socket).expect("connect");
    let result = connect(&socket);
    assert!(matches!(result, Err(Error::Busy)), "{result:?}");
    drop(silent);
    let attachment = attach(&socket);
    let result = connect(&socket);
    assert!(matches!(result, Err(Error::Busy)), "{result:?}");

    // The session outlives its attachment and its handle, and a refused client.
    modified_keys(attachment);
    drop(server);
    session.converse("one", "<one>");
    refused(&socket);
    session.converse("two", "<two>");

    // The sender detaches while its receiver waits, and the next client gets in even though the
    // receiver is still open. A receiver that gets no message for a while waits for the next one.
    let (mut receiver, sender) = attach(&socket).split();
    let (received, messages) = mpsc::channel();
    let waiting = thread::spawn(move || {
        while let Ok(Some(_)) = receiver.recv() {
            let _ = received.send(());
        }
        receiver
    });
    messages.recv_timeout(HANG).expect("the first message");
    let pause = || messages.recv_timeout(seconds(0.1)).is_err();
    wait_state("a pause in the messages before the detach", pause);
    assert!(!waiting.is_finished(), "the receiver ended early");
    sender.detach().expect("detach");
    wait_state("the detached receiver's end", || waiting.is_finished());
    let _open = waiting.join().expect("the receiver");
    session.converse("three", "<three>");

    // The launcher's process, or init once that has exited, reaps the stopped server.
    let stopped = |session: Session| {
        let (server, shell) = (session.server, session.child);
        drop(session);
        assert!(!alive(server) && !alive(shell), "the session remains");
    };
    stopped(session);

    // The embedder exits. An empty command without SHELL runs /bin/sh.
    let directory = TempDir::new();
    let (helper, session) = Embedder::start(&directory, |command| {
        command.env_remove("SHELL").process_group(0); // clear of signals to this process's group
    });
    let status = helper.ended("the embedder's own exit");
    assert!(status.success(), "{status}");
    session.converse("echo \"<$0>\"", "</bin/sh>");
    stopped(session);

    // The embedder's controlling terminal hangs up. No command runs SHELL. Only the embedder holds
    // the terminal's other side, so no hangup can end it while it still has to stop its server.
    let directory = TempDir::new();
    let (helper, session) = Embedder::start(&directory, |command| {
        let terminal = controlling_pty(command).expect("a controlling PTY");
        command.env("SHELL", &shell).stderr(terminal);
    });
    let status = helper.ended("the embedder's end after its terminal hung up");
    assert_eq!(status.signal(), Some(libc::SIGHUP), "{status}");
    session.converse("four", "<four>");
    stopped(session);
}
