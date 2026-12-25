#[expect(unsafe_code, reason = "the test needs native child-process probes")]
#[path = "support/process.rs"]
mod native_process;
#[path = "../src/pid.rs"]
mod pid;
#[path = "support/temp_dir.rs"]
mod temp_dir;

use rustix::process::{Pid, Signal};
use temp_dir::TempDir as TestDir;

use std::{
    fs::{self, OpenOptions},
    io::ErrorKind::{ConnectionRefused, Interrupted, NotFound},
    io::{self, BufReader, Read, Write},
    net::Shutdown,
    ops::ControlFlow::{self, Break, Continue},
    os::unix::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Barrier, mpsc},
    thread,
    time::{Duration, Instant},
};

use orbit_protocol::management::{
    self as management, ClientMessage as ManagementClientMessage,
    FailureCode as ManagementFailureCode, LiveIdentity, ObjectIdentity, ProcessOutcome,
    Record as ManagementRecord, ServerMessage as ManagementServerMessage, TerminationReason,
};
use orbit_protocol::{
    Frame, Rgb, Screen,
    session::{
        self, ClientMessage, FailureCode, FocusEvent, KeyAction, KeyEvent, Modifiers, PhysicalKey,
        SelectionAction, SelectionPosition, ServerMessage, SurfaceSize, decode_server_message,
        encode_client_message,
    },
};
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

// A retry carries the error to report if the readiness signal never arrives.
fn poll_until<T, E>(
    deadline: Instant,
    mut probe: impl FnMut() -> Result<ControlFlow<T, E>, E>,
) -> Result<T, E> {
    let mut delay = Duration::from_millis(1);
    loop {
        let result = probe()?;
        let left = deadline.saturating_duration_since(Instant::now());
        match result {
            Break(value) => return Ok(value),
            Continue(last) if left.is_zero() => return Err(last),
            Continue(_) => thread::sleep(delay.min(left)),
        }
        delay = (delay * 2).min(Duration::from_millis(25));
    }
}

impl TestDir {
    fn new(name: &str) -> TestResult<Self> {
        Ok(Self::create(&format!("orbit-{name}"))?)
    }
}

struct ReleaseOnDrop<'a>(&'a Path);

impl Drop for ReleaseOnDrop<'_> {
    fn drop(&mut self) {
        let _ = fs::write(self.0, b"release");
    }
}

struct Server(Child);

impl Server {
    fn wait(mut self) -> TestResult<ExitStatus> {
        wait_bounded(&mut self)
    }

    fn shutdown(mut self) -> TestResult<ExitStatus> {
        terminate(&self)?;
        wait_bounded(&mut self)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = terminate(self);
            let _ = wait_bounded(self);
        }
    }
}

struct ProcessCleanup(Option<(u32, u64)>);

impl ProcessCleanup {
    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for ProcessCleanup {
    fn drop(&mut self) {
        let Some((pid, start)) = self.0 else {
            return;
        };
        if !process_identity_matches(pid, start) {
            return;
        }
        let _ = send_signal(pid, Signal::TERM);
        if wait_process_gone(pid).is_err() && process_identity_matches(pid, start) {
            let _ = send_signal(pid, Signal::KILL);
            let _ = wait_process_gone(pid);
        }
    }
}

fn io_context(step: &str, path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{step} {}: {error}", path.display()))
}

fn error_context(
    step: &str,
    path: &Path,
    error: Box<dyn std::error::Error>,
) -> Box<dyn std::error::Error> {
    match error.downcast::<io::Error>() {
        Ok(io_error) => Box::new(io_context(step, path, *io_error)),
        Err(other) => format!("{step} {}: {other}", path.display()).into(),
    }
}

struct ManagementClient {
    socket: PathBuf,
    reader: BufReader<UnixStream>,
}

impl ManagementClient {
    fn send(&mut self, message: &ManagementClientMessage) -> TestResult {
        let encoded = management::encode_client_message(message)?;
        self.reader
            .get_mut()
            .write_all(&encoded)
            .map_err(|e| io_context("write management message", &self.socket, e).into())
    }

    fn request(
        &mut self,
        message: &ManagementClientMessage,
    ) -> TestResult<ManagementServerMessage> {
        self.send(message)?;
        read_management_message(&mut self.reader)
            .map_err(|e| error_context("read management response", &self.socket, e))
    }

    fn wait_eof(self, step: &str) -> TestResult {
        wait_eof(self.reader, &self.socket, step)
    }

    fn release(mut self) -> TestResult {
        self.reader
            .get_mut()
            .shutdown(Shutdown::Write)
            .map_err(|e| io_context("half-close management socket", &self.socket, e))?;
        self.wait_eof("wait for management lease release EOF")
    }
}

fn wait_eof(mut reader: impl Read, socket: &Path, step: &str) -> TestResult {
    match reader.read_exact(&mut [0; 1]) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(()),
        Err(error) => Err(io_context(step, socket, error).into()),
        Ok(()) => Err(format!("{step}: expected EOF on {}", socket.display()).into()),
    }
}

struct Client {
    reader: BufReader<UnixStream>,
    frame: Frame,
}

struct MetadataObserver {
    reader: BufReader<UnixStream>,
    metadata: session::Metadata,
}

impl MetadataObserver {
    fn attach(socket: &Path) -> TestResult<Self> {
        let deadline = Instant::now() + HANG;
        let observe = encode_client_message(&ClientMessage::ObserveMetadata)?;
        poll_until(deadline, || {
            let stream = connect_with_timeouts(socket, deadline)?;
            let mut reader = BufReader::new(stream);
            reader.get_mut().write_all(&observe)?;
            let mut observing = false;
            loop {
                match read_message(&mut reader) {
                    Ok(ServerMessage::ObservingMetadata) if !observing => observing = true,
                    Ok(ServerMessage::Metadata(metadata)) if observing => {
                        return Ok(Break(Self { reader, metadata }));
                    }
                    Ok(ServerMessage::Busy) if !observing => {
                        return Ok(Continue("metadata observer is busy".into()));
                    }
                    Ok(message) => {
                        return Err(format!("unexpected observe response: {message:?}").into());
                    }
                    Err(error) if error.is::<io::Error>() => return Ok(Continue(error)),
                    Err(error) => return Err(error),
                }
            }
        })
    }

    fn wait_metadata(&mut self, title: &str, working_directory: &str) -> TestResult {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if self.metadata.title == title && self.metadata.working_directory == working_directory
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "metadata never became ({title:?}, {working_directory:?}); last: {:?}",
                    self.metadata
                )
                .into());
            }
            match read_message_by(deadline, &mut self.reader)? {
                ServerMessage::Metadata(metadata) => {
                    assert!(metadata.revision > self.metadata.revision);
                    self.metadata = metadata;
                }
                ServerMessage::Exited { code } => {
                    return Err(format!("shell exited with {code}").into());
                }
                message => return Err(format!("unexpected observer message: {message:?}").into()),
            }
        }
    }
}

impl Client {
    fn attach(socket: &Path) -> TestResult<Self> {
        Self::attach_with_bounds(socket, HANG, HANG)
    }

    fn attach_with_bounds(
        socket: &Path,
        bound: Duration,
        read_bound: Duration,
    ) -> TestResult<Self> {
        let deadline = Instant::now() + bound;
        let hello = encode_client_message(&ClientMessage::Hello)?;
        poll_until(deadline, || {
            let stream = connect_with_read_bound(socket, deadline, read_bound)?;
            let mut reader = BufReader::new(stream);
            if let Err(error) = reader.get_mut().write_all(&hello) {
                return Ok(Continue(
                    io_context("write presentation Hello", socket, error).into(),
                ));
            }
            let mut attached = false;
            loop {
                match read_message(&mut reader) {
                    Ok(ServerMessage::Attached) if !attached => attached = true,
                    Ok(ServerMessage::Frame(frame)) if attached => {
                        return Ok(Break(Self {
                            reader,
                            frame: *frame,
                        }));
                    }
                    Ok(ServerMessage::Busy) if !attached => {
                        return Ok(Continue(
                            format!("attachment is busy on {}", socket.display()).into(),
                        ));
                    }
                    Ok(message) => {
                        return Err(format!(
                            "unexpected attach response on {}: {message:?}",
                            socket.display()
                        )
                        .into());
                    }
                    Err(error) => {
                        let retry = error.is::<io::Error>();
                        let error =
                            error_context("read presentation attach response", socket, error);
                        return if retry {
                            Ok(Continue(error))
                        } else {
                            Err(error)
                        };
                    }
                }
            }
        })
    }

    fn request(&mut self, request: &ClientMessage) -> TestResult {
        write_message(self.reader.get_mut(), request)?;
        loop {
            match read_message(&mut self.reader)? {
                ServerMessage::Accepted => return Ok(()),
                ServerMessage::Frame(frame) => self.frame = *frame,
                ServerMessage::Failure(failure) => {
                    return Err(format!("request failed: {failure:?}").into());
                }
                message => return Err(format!("unexpected response: {message:?}").into()),
            }
        }
    }

    fn request_frame(&mut self, request: &ClientMessage) -> TestResult {
        let previous_revision = self.frame.revision;
        write_message(self.reader.get_mut(), request)?;
        let mut accepted = false;
        loop {
            match read_message(&mut self.reader)? {
                ServerMessage::Accepted => accepted = true,
                ServerMessage::Frame(frame) => {
                    assert!(frame.revision > self.frame.revision);
                    self.frame = *frame;
                    if accepted && self.frame.revision > previous_revision {
                        return Ok(());
                    }
                }
                ServerMessage::Failure(failure) => {
                    return Err(format!("request failed: {failure:?}").into());
                }
                message => return Err(format!("unexpected response: {message:?}").into()),
            }
        }
    }

    fn paste(&mut self, bytes: impl Into<Vec<u8>>) -> TestResult {
        self.request(&ClientMessage::Paste(bytes.into()))
    }

    fn key(&mut self, action: KeyAction, key: PhysicalKey, modifiers: Modifiers) -> TestResult {
        self.request(&ClientMessage::Key(KeyEvent {
            action,
            key,
            modifiers,
            consumed_modifiers: Modifiers::empty(),
            composing: false,
            text: None,
            unshifted_codepoint: None,
        }))
    }

    fn enter(&mut self) -> TestResult {
        self.key(KeyAction::Press, PhysicalKey::ENTER, Modifiers::empty())
    }

    fn text(&mut self, text: impl Into<String>, consumed_modifiers: Modifiers) -> TestResult {
        self.request(&ClientMessage::Key(KeyEvent {
            action: KeyAction::Press,
            key: PhysicalKey::A,
            modifiers: consumed_modifiers,
            consumed_modifiers,
            composing: false,
            text: Some(text.into()),
            unshifted_codepoint: Some('a'),
        }))
    }

    fn wheel(&mut self, button: session::MouseButton) -> TestResult {
        let previous_revision = self.frame.revision;
        write_message(
            self.reader.get_mut(),
            &ClientMessage::Mouse(session::MouseEvent {
                action: session::MouseAction::Press,
                button: Some(button),
                modifiers: Modifiers::empty(),
                x: 1.0,
                y: 1.0,
            }),
        )?;
        match read_message(&mut self.reader)? {
            ServerMessage::WheelOutcome(session::WheelOutcome::Viewport {
                applied_rows: -1..=1,
                frame,
            }) => {
                assert!(frame.revision > previous_revision);
                self.frame = *frame;
                Ok(())
            }
            ServerMessage::Failure(failure) => Err(format!("request failed: {failure:?}").into()),
            message => Err(format!("unexpected wheel response: {message:?}").into()),
        }
    }

    fn preview(
        &mut self,
        direction: session::VerticalDirection,
    ) -> TestResult<session::VerticalPreview> {
        let frame_revision = self.frame.revision;
        write_message(
            self.reader.get_mut(),
            &ClientMessage::PreviewVertical {
                frame_revision,
                direction,
            },
        )?;
        match read_message(&mut self.reader)? {
            ServerMessage::VerticalPreview(preview) => {
                assert_eq!(preview.frame_revision, frame_revision);
                Ok(preview)
            }
            ServerMessage::Failure(failure) => Err(format!("preview failed: {failure:?}").into()),
            message => Err(format!("unexpected preview response: {message:?}").into()),
        }
    }

    fn dims(&self) -> (u16, u16) {
        (self.frame.dimensions.cols, self.frame.dimensions.rows)
    }

    fn select(&mut self, action: SelectionAction) -> TestResult {
        if !matches!(action, SelectionAction::Finish { .. }) {
            return self.request_frame(&ClientMessage::Selection(action));
        }
        self.finish_selection(action, true)
    }

    fn finish_selection(&mut self, action: SelectionAction, copied: bool) -> TestResult {
        write_message(self.reader.get_mut(), &ClientMessage::Selection(action))?;
        let ServerMessage::SelectionFinished {
            frame_revision: revision,
        } = read_message(&mut self.reader)?
        else {
            return Err("host selection finish did not name its frame".into());
        };
        let ServerMessage::Frame(frame) = read_message(&mut self.reader)? else {
            return Err("host selection finish did not publish its frame".into());
        };
        assert_eq!(frame.revision, revision);
        assert!(frame.revision > self.frame.revision);
        self.frame = *frame;
        if copied {
            assert!(matches!(
                read_message(&mut self.reader)?,
                ServerMessage::CopiedText {
                    location: session::ClipboardLocation::Selection,
                    ..
                }
            ));
        }
        Ok(())
    }

    fn copy(&mut self) -> TestResult<Result<String, FailureCode>> {
        write_message(
            self.reader.get_mut(),
            &ClientMessage::Selection(SelectionAction::Copy),
        )?;
        loop {
            match read_message(&mut self.reader)? {
                ServerMessage::CopiedText {
                    location: session::ClipboardLocation::Standard,
                    text,
                } => return Ok(Ok(text)),
                ServerMessage::Frame(frame) => self.frame = *frame,
                ServerMessage::Failure(failure) => return Ok(Err(failure.code)),
                message => return Err(format!("unexpected copy response: {message:?}").into()),
            }
        }
    }

    fn wait_title(&mut self, expected: &str) -> TestResult {
        self.wait_title_within(expected, Duration::from_secs(10))
            .map(drop)
    }

    /// Reads frames until the title is `expected`, and returns their count
    /// and the longest wait for one.
    fn wait_title_within(
        &mut self,
        expected: &str,
        bound: Duration,
    ) -> TestResult<(u32, Duration)> {
        let deadline = Instant::now() + bound;
        let mut frames = 0;
        let mut longest_wait = Duration::ZERO;
        let mut waiting_since = Instant::now();
        loop {
            if self.frame.title == expected {
                return Ok((frames, longest_wait));
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "title never became {expected:?}; last title: {:?}",
                    self.frame.title
                )
                .into());
            }
            let message = read_message_by(deadline, &mut self.reader)
                .map_err(|error| format!("read while waiting for title {expected:?}: {error}"))?;
            match message {
                ServerMessage::Frame(frame) => {
                    self.frame = *frame;
                    frames += 1;
                    longest_wait = longest_wait.max(waiting_since.elapsed());
                    waiting_since = Instant::now();
                }
                ServerMessage::Exited { code } => {
                    return Err(format!("shell exited with {code}").into());
                }
                _ => {}
            }
        }
    }
}

fn write_message(writer: &mut impl Write, message: &ClientMessage) -> TestResult {
    writer.write_all(&encode_client_message(message)?)?;
    Ok(())
}

fn decode_message(mut read: impl FnMut(&mut [u8]) -> io::Result<()>) -> TestResult<ServerMessage> {
    let mut header = [0; session::HEADER_BYTES];
    read(&mut header)?;
    let length = session::server_message_len(&header)?
        .expect("complete header declares its server-message length");
    let mut framed = header.to_vec();
    framed.resize(length, 0);
    read(&mut framed[session::HEADER_BYTES..])?;
    Ok(decode_server_message(&framed)?)
}

fn read_message(reader: &mut impl Read) -> TestResult<ServerMessage> {
    decode_message(|buf| reader.read_exact(buf))
}

/// Fills `buf` before `deadline`, capping each read at the remaining time and `HANG`.
fn read_exact_by(
    deadline: Instant,
    reader: &mut BufReader<UnixStream>,
    buf: &mut [u8],
) -> io::Result<()> {
    let original = reader.get_ref().read_timeout()?;
    let result = (|| {
        let mut rest = buf;
        while !rest.is_empty() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() || Instant::now() > deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            // macOS can refuse socket options after the peer closes.
            if let Err(error) = reader.get_mut().set_read_timeout(Some(remaining.min(HANG)))
                && error.raw_os_error() != Some(libc::EINVAL)
            {
                return Err(error);
            }
            let read = match reader.read(rest) {
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            rest = &mut rest[read..];
        }
        Ok(())
    })();
    match reader.get_mut().set_read_timeout(original) {
        Err(error) if error.raw_os_error() == Some(libc::EINVAL) => result,
        restored => result.and(restored),
    }
}

fn read_message_by(
    deadline: Instant,
    reader: &mut BufReader<UnixStream>,
) -> TestResult<ServerMessage> {
    decode_message(|buf| read_exact_by(deadline, reader, buf))
}

fn read_management_message(reader: &mut impl Read) -> TestResult<ManagementServerMessage> {
    let mut header = [0; management::HEADER_BYTES];
    reader.read_exact(&mut header)?;
    let length = management::server_message_len(&header)?
        .expect("complete header declares its management-message length");
    let mut framed = Vec::with_capacity(length);
    framed.extend_from_slice(&header);
    framed.resize(length, 0);
    reader.read_exact(&mut framed[management::HEADER_BYTES..])?;
    Ok(management::decode_server_message(&framed)?)
}

fn wait_management_record(path: &Path) -> TestResult<ManagementRecord> {
    poll_file(path, Instant::now() + HANG, || {
        let bytes = fs::read(path)?;
        if bytes.len() > management::MAX_RECORD_BYTES {
            return Ok(None);
        }
        Ok(management::decode_record(&bytes).ok())
    })
}

/// Names this test process, through the lease, as the one interactive client
/// a managed run admits (ORB-C3).
fn allow_this_process(manager: &mut ManagementClient) -> TestResult {
    let process_id = std::process::id();
    let allow = ManagementClientMessage::AttachAllow {
        process_id,
        process_start: process_start_identity(process_id)?,
    };
    assert_eq!(manager.request(&allow)?, ManagementServerMessage::Allowed);
    Ok(())
}

fn acquire_management(
    record_path: &Path,
    identity: &LiveIdentity,
) -> TestResult<(ManagementServerMessage, ManagementClient)> {
    let metadata = fs::symlink_metadata(record_path)
        .map_err(|error| io_context("stat management record", record_path, error))?;
    let record = ObjectIdentity {
        device: metadata.dev(),
        inode: metadata.ino(),
    };
    let management_path = PathBuf::from(std::ffi::OsString::from_vec(
        identity.management.path.clone(),
    ));
    let mut stream = connect_bounded(&management_path, Instant::now() + HANG)?;
    set_management_timeouts(&stream, &management_path, HANG)?;
    let write = stream.write_all(&management::encode_client_message(
        &ManagementClientMessage::Acquire {
            expected: identity.clone(),
            record,
        },
    )?);
    let mut client = ManagementClient {
        socket: management_path,
        reader: BufReader::new(stream),
    };
    let response = match read_management_message(&mut client.reader) {
        Ok(response) => response,
        Err(error) => {
            write.map_err(|write_error| {
                io_context("write management Acquire", &client.socket, write_error)
            })?;
            return Err(error_context(
                "read management Acquire response",
                &client.socket,
                error,
            ));
        }
    };
    Ok((response, client))
}

fn connect_bounded(socket: &Path, deadline: Instant) -> TestResult<UnixStream> {
    poll_until(deadline, || match UnixStream::connect(socket) {
        Ok(stream) => Ok(Break(stream)),
        Err(error) if matches!(error.kind(), NotFound | ConnectionRefused | Interrupted) => {
            Ok(Continue(error))
        }
        Err(error) => Err(error),
    })
    .map_err(|error| io_context("connect to socket", socket, error).into())
}

/// The shared hang ceiling for reads and waits: a reader fails when nothing
/// arrives within it, whatever else bounds its wait.
const HANG: Duration = Duration::from_secs(30);

fn connect_with_timeouts(socket: &Path, deadline: Instant) -> TestResult<UnixStream> {
    connect_with_read_bound(socket, deadline, HANG)
}

fn connect_with_read_bound(
    socket: &Path,
    deadline: Instant,
    read_bound: Duration,
) -> TestResult<UnixStream> {
    poll_until(deadline, || {
        let stream = connect_bounded(socket, deadline)?;
        let configure = stream
            .set_read_timeout(Some(read_bound))
            .and_then(|()| stream.set_write_timeout(Some(HANG)));
        Ok(match configure {
            Ok(()) => Break(stream),
            Err(error) => Continue(io_context("configure socket timeouts", socket, error).into()),
        })
    })
}

fn wait_file_text(path: &Path) -> TestResult<String> {
    wait_file_text_matching(path, |text| !text.trim().is_empty())
}

fn wait_file_text_matching(path: &Path, ready: impl Fn(&str) -> bool) -> TestResult<String> {
    poll_file(path, Instant::now() + HANG, || {
        let text = fs::read_to_string(path)?;
        Ok(ready(&text).then_some(text))
    })
}

fn poll_file<T>(
    path: &Path,
    deadline: Instant,
    mut read: impl FnMut() -> io::Result<Option<T>>,
) -> TestResult<T> {
    poll_until(deadline, || match read() {
        Ok(Some(value)) => Ok(Break(value)),
        Ok(None) => Ok(Continue(io::ErrorKind::TimedOut.into())),
        Err(error) if matches!(error.kind(), NotFound | Interrupted) => Ok(Continue(error)),
        Err(error) => Err(error),
    })
    .map_err(|error| io_context("wait for file", path, error).into())
}

fn set_management_timeouts(stream: &UnixStream, path: &Path, read: Duration) -> io::Result<()> {
    // macOS can refuse socket options after the peer closes.
    for result in [
        stream.set_read_timeout(Some(read)),
        stream.set_write_timeout(Some(HANG)),
    ] {
        if let Err(error) = result
            && error.raw_os_error() != Some(libc::EINVAL)
        {
            return Err(io_context(
                "configure management socket timeouts",
                path,
                error,
            ));
        }
    }
    Ok(())
}

fn server_command() -> Command {
    eon_test_support::require_test_sandbox();
    let binary = env!("CARGO_BIN_EXE_eon-orbit");
    let mut command = if let Some(valgrind) = std::env::var_os("ORBIT_MEMCHECK") {
        let mut command = Command::new(valgrind);
        command.args([
            "--tool=memcheck",
            "--leak-check=full",
            "--show-leak-kinds=all",
            "--errors-for-leak-kinds=definite,indirect",
            "--track-fds=yes",
            "--error-exitcode=97",
            "--log-file=target/orbit-memcheck.%p.log",
            binary,
        ]);
        command
    } else {
        Command::new(binary)
    };
    command
        .arg("serve")
        .env("PS1", "")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn soak_server_command_guard() {
    eon_test_support::probe_guard("soak_server_command_guard", server_command);
}

fn gated_server_command(ready: &Path, release: &Path) -> Command {
    let server = server_command();
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(
            "printf ready > \"$ORBIT_READY\"; \
             while [ ! -e \"$ORBIT_RELEASE\" ]; do sleep 0.01; done; exec \"$@\"",
        )
        .arg("orbit-claim")
        .arg(server.get_program())
        .args(server.get_args())
        .envs(
            server
                .get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .env("ORBIT_READY", ready)
        .env("ORBIT_RELEASE", release)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command
}

fn spawn_server(socket: &Path) -> TestResult<Server> {
    Ok(Server(
        server_command()
            .arg(socket)
            .arg("--")
            .arg("/bin/sh")
            .spawn()?,
    ))
}

fn spawn_default_server(runtime: &Path) -> TestResult<Server> {
    Ok(Server(
        server_command()
            .arg("--")
            .arg("/bin/sh")
            .env("XDG_RUNTIME_DIR", runtime)
            .spawn()?,
    ))
}

fn wait_bounded(server: &mut Server) -> TestResult<ExitStatus> {
    let status = poll_until(Instant::now() + HANG, || {
        Ok(match server.0.try_wait()? {
            Some(status) => Break(status),
            None => Continue(io::Error::from(io::ErrorKind::TimedOut)),
        })
    });
    match status {
        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
            server.0.kill()?;
            let _ = server.0.wait();
            Err("server did not exit within the hang bound".into())
        }
        status => Ok(status?),
    }
}

fn positive_pid(pid: u32) -> Option<Pid> {
    i32::try_from(pid).ok().and_then(pid::positive_pid)
}

fn send_signal(pid: u32, signal: Signal) -> std::io::Result<()> {
    match positive_pid(pid) {
        Some(pid) => rustix::process::kill_process(pid, signal).map_err(Into::into),
        None => Ok(()),
    }
}

fn wait_process_gone(pid: u32) -> TestResult {
    let Some(process) = positive_pid(pid) else {
        return Ok(());
    };
    poll_until(Instant::now() + HANG, || {
        Ok(match rustix::process::test_kill_process(process) {
            Err(rustix::io::Errno::SRCH) => Break(()),
            _ => Continue(format!("process {pid} remained alive").into()),
        })
    })
}

#[test]
fn invalid_process_ids_are_gone_and_cleanup_does_not_panic() {
    for pid in [0, i32::MAX as u32 + 1, u32::MAX] {
        // Check the selector before any syscall, including in sensitivity runs.
        assert!(positive_pid(pid).is_none());
        assert!(wait_process_gone(pid).is_ok());
        assert!(!process_identity_matches(pid, 1));
        drop(ProcessCleanup(Some((pid, 1))));
    }
    assert_eq!(
        positive_pid(i32::MAX as u32).unwrap().as_raw_pid(),
        i32::MAX
    );
}

fn check_fd_entries(
    fd_dir: &Path,
    inherited_sockets: &[String],
    read_link: impl Fn(&Path) -> io::Result<PathBuf>,
    child_alive: impl Fn() -> bool,
) -> TestResult {
    let entries =
        fs::read_dir(fd_dir).map_err(|e| io_context("read PTY child fd directory", fd_dir, e))?;
    let (mut checked, mut vanished) = (0usize, false);
    for descriptor in entries {
        let entry_path = descriptor
            .map_err(|e| io_context("iterate PTY child fd directory", fd_dir, e))?
            .path();
        match read_link(&entry_path) {
            Ok(target) => {
                checked += 1;
                if inherited_sockets.iter().any(|s| target == Path::new(s)) {
                    return Err(format!(
                        "PTY child inherited an Orbit listener at {}: {}",
                        entry_path.display(),
                        target.display()
                    )
                    .into());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => vanished = true,
            Err(e) => return Err(io_context("read PTY child fd symlink", &entry_path, e).into()),
        }
    }
    if checked == 0 || (vanished && !child_alive()) {
        return Err(format!(
            "PTY child fd scan of {} checked {checked} descriptors (vanished={vanished})",
            fd_dir.display()
        )
        .into());
    }
    Ok(())
}

#[test]
fn fd_dir_listener_check_annotates_errors_and_handles_transient_fds() -> TestResult {
    use io::ErrorKind::{NotFound, PermissionDenied};
    use std::os::unix::fs::symlink;

    let dir = TestDir::new("fd-check")?;
    let sockets = [String::from("socket:[999]")];
    let check_io = |err: Box<dyn std::error::Error>, kind, step: &str, path: &Path| {
        let actual = err.downcast_ref::<io::Error>().map(io::Error::kind);
        assert_eq!(actual, Some(kind));
        let msg = err.to_string();
        assert!(
            msg.contains(step) && msg.contains(&path.display().to_string()),
            "{msg}"
        );
    };
    let read_fd = |p: &Path| fs::read_link(p);
    let missing_dir = dir.0.join("missing-fd");
    let err = check_fd_entries(&missing_dir, &sockets, read_fd, || true).unwrap_err();
    check_io(err, NotFound, "read PTY child fd directory", &missing_dir);

    let fd_dir = dir.0.join("fd");
    fs::create_dir(&fd_dir)?;
    assert!(check_fd_entries(&fd_dir, &sockets, read_fd, || true).is_err());

    symlink("pipe:[1]", fd_dir.join("0"))?;
    check_fd_entries(&fd_dir, &sockets, read_fd, || true)?;

    let leaked = fd_dir.join("3");
    symlink("socket:[999]", &leaked)?;
    let leak = check_fd_entries(&fd_dir, &sockets, read_fd, || true)
        .unwrap_err()
        .to_string();
    assert!(leak.contains(&leaked.display().to_string()) && leak.contains("socket:[999]"));
    fs::remove_file(&leaked)?;

    let transient = fd_dir.join("10");
    symlink("pipe:[10]", &transient)?;
    let fail_on = |kind| {
        let target = transient.as_path();
        move |p: &Path| {
            if p == target {
                Err(io::Error::from(kind))
            } else {
                fs::read_link(p)
            }
        }
    };
    check_fd_entries(&fd_dir, &sockets, fail_on(NotFound), || true)?;
    assert!(check_fd_entries(&fd_dir, &sockets, fail_on(NotFound), || false).is_err());
    let err = check_fd_entries(&fd_dir, &sockets, fail_on(PermissionDenied), || true).unwrap_err();
    check_io(
        err,
        PermissionDenied,
        "read PTY child fd symlink",
        &transient,
    );

    let (missing_record, missing_sock) = (dir.0.join("missing.record"), dir.0.join("missing.sock"));
    let ep = management::EndpointIdentity {
        path: missing_sock.clone().into_os_string().into_vec(),
        object: ObjectIdentity {
            device: 0,
            inode: 0,
        },
    };
    let id = LiveIdentity {
        session_id: "s".into(),
        run_id: "r".into(),
        component_generation: "c".into(),
        record_generation: 1,
        management_generation: 1,
        process_id: 1,
        process_start: 1,
        uid: 0,
        presentation: ep.clone(),
        management: ep,
    };
    let err = acquire_management(&missing_record, &id).err().unwrap();
    check_io(err, NotFound, "stat management record", &missing_record);
    let err = Client::attach_with_bounds(&missing_sock, Duration::ZERO, HANG)
        .err()
        .unwrap();
    check_io(err, NotFound, "connect to socket", &missing_sock);
    Ok(())
}

#[cfg(target_os = "linux")]
fn listener_socket_targets(owner: u32, dir: &Path, expected: usize) -> TestResult<Vec<String>> {
    use std::{collections::BTreeSet, ffi::OsStr, os::unix::ffi::OsStrExt};

    let proc_unix = Path::new("/proc/net/unix");
    let table = fs::read(proc_unix).map_err(|e| io_context("read unix sockets", proc_unix, e))?;
    let mut listeners = BTreeSet::new();
    for line in table.split(|&b| b == b'\n') {
        let (mut rest, mut cols) = (line, [""; 7]);
        for col in &mut cols {
            rest = rest.trim_ascii_start();
            let end = rest
                .iter()
                .position(u8::is_ascii_whitespace)
                .unwrap_or(rest.len());
            let (head, tail) = rest.split_at(end);
            (*col, rest) = (std::str::from_utf8(head).unwrap_or(""), tail);
        }
        // __SO_ACCEPTCON (0x00010000) marks listening sockets in /proc/net/unix.
        if let Some(path) = rest.strip_prefix(b" ").filter(|p| !p.is_empty())
            && u32::from_str_radix(cols[3], 16).is_ok_and(|f| f & 0x0001_0000 != 0)
            && let Ok(n) = cols[6].parse::<u64>()
            && n != 0
            && Path::new(OsStr::from_bytes(path)).parent() == Some(dir)
        {
            listeners.insert(format!("socket:[{n}]"));
        }
    }
    if listeners.len() != expected {
        return Err(format!(
            "expected {expected} Unix listeners in {}: {listeners:?}",
            dir.display()
        )
        .into());
    }
    let targets: Vec<String> = listeners.into_iter().collect();
    for target in &targets {
        match check_child_fds(owner, std::slice::from_ref(target)) {
            Err(e) if e.to_string().contains(target) => {}
            Err(e) => return Err(e),
            Ok(()) => return Err(format!("owner pid {owner} missing listener {target}").into()),
        }
    }
    Ok(targets)
}

#[cfg(target_os = "linux")]
fn check_child_fds(pid: u32, sockets: &[String]) -> TestResult {
    let dir = PathBuf::from(format!("/proc/{pid}/fd"));
    let alive = || positive_pid(pid).is_some_and(|p| rustix::process::test_kill_process(p).is_ok());
    check_fd_entries(&dir, sockets, |p| fs::read_link(p), alive)
}

#[cfg(target_os = "linux")]
#[test]
fn listener_inheritance_check_catches_real_inherited_unix_listener() -> TestResult {
    use std::os::fd::OwnedFd;

    let dir = TestDir::new("listener-leak")?;
    let listener = UnixListener::bind(dir.0.join("listener.sock"))?;
    let inherited = listener_socket_targets(std::process::id(), &dir.0, 1)?;
    let spawn = |stdin| {
        let mut cmd = Command::new("sleep");
        cmd.arg("60")
            .stdin(stdin)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map(Server)
    };
    let leaked = spawn(Stdio::from(OwnedFd::from(listener.try_clone()?)))?;
    let err = check_child_fds(leaked.0.id(), &inherited)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("inherited an Orbit listener") && err.contains(&inherited[0]),
        "{err}"
    );
    let clean = spawn(Stdio::null())?;
    check_child_fds(clean.0.id(), &inherited)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn process_start_identity(pid: u32) -> TestResult<u64> {
    let stat_path = format!("/proc/{pid}/stat");
    eon_process::process_info(pid)
        .and_then(|info| info.map(|info| info.start).ok_or_else(|| NotFound.into()))
        .map_err(|error| io_context("read process stat", Path::new(&stat_path), error).into())
}

#[cfg(target_os = "macos")]
fn process_start_identity(pid: u32) -> TestResult<u64> {
    let info = native_process::bsd_info(pid.try_into()?, false).map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("read macOS process info for pid {pid}: {error}"),
        )
    })?;
    if info.pbi_pid != pid || info.pbi_start_tvusec >= 1_000_000 {
        return Err("invalid macOS process start identity".into());
    }
    info.pbi_start_tvsec
        .checked_mul(1_000_000)
        .and_then(|seconds| seconds.checked_add(info.pbi_start_tvusec))
        .filter(|identity| *identity != 0)
        .ok_or_else(|| "invalid macOS process start identity".into())
}

fn process_identity_matches(pid: u32, start: u64) -> bool {
    positive_pid(pid).is_some() && process_start_identity(pid).is_ok_and(|current| current == start)
}

#[cfg(target_os = "linux")]
fn process_group_and_session(pid: u32) -> TestResult<(u32, u32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, fields) = stat
        .rsplit_once(") ")
        .ok_or("process stat is missing its command terminator")?;
    let mut fields = fields.split_whitespace().skip(2);
    Ok((
        fields
            .next()
            .ok_or("process stat is missing pgrp")?
            .parse()?,
        fields
            .next()
            .ok_or("process stat is missing session")?
            .parse()?,
    ))
}

#[cfg(target_os = "linux")]
fn process_cpu_ticks(pid: u32) -> TestResult<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, fields) = stat
        .rsplit_once(") ")
        .ok_or("process stat is missing its command terminator")?;
    let mut fields = fields.split_whitespace();
    let user = fields.nth(11).ok_or("process stat is missing user CPU")?;
    let system = fields.next().ok_or("process stat is missing system CPU")?;
    Ok(user.parse::<u64>()? + system.parse::<u64>()?)
}

fn terminate(server: &Server) -> std::io::Result<()> {
    rustix::process::kill_process(Pid::from_child(&server.0), Signal::TERM).map_err(Into::into)
}

fn frame_text(frame: &Frame) -> String {
    frame
        .rows
        .iter()
        .flat_map(|row| {
            row.cells
                .iter()
                .map(|cell| cell.text.as_str())
                .chain(["\n"])
        })
        .collect()
}

#[test]
fn default_colors_follow_independent_osc_updates_resets_and_reattachment() -> TestResult {
    let dir = TestDir::new("default-colors")?;
    let socket = dir.0.join("orbit.sock");
    let replies = dir.0.join("replies");
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("bash")
            .arg("-c")
            .arg(concat!(
                "stty -echo -icanon; ",
                "printf '\\033]10;?\\033\\\\\\033]11;?\\033\\\\\\033[6n'; ",
                "IFS= read -r -t 5 -d R reply || exit 1; ",
                "printf '%sR' \"$reply\" > \"$ORBIT_COLOR_REPLIES\"; ",
                "stty sane; exec /bin/sh",
            ))
            .env("ORBIT_COLOR_REPLIES", &replies)
            .spawn()?,
    );
    let black = Rgb::BLACK;
    let white = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    let light = Rgb {
        r: 238,
        g: 238,
        b: 238,
    };
    let dark = Rgb {
        r: 16,
        g: 24,
        b: 32,
    };
    let mut client = Client::attach(&socket)?;
    assert_eq!(client.frame.colors.background, black);
    assert_eq!(client.frame.colors.foreground, white);
    let initial_replies = wait_file_text(&replies)?;
    eprintln!("initial colour replies: {initial_replies:?}");

    client
        .paste("printf '\\033]11;rgb:eeee/eeee/eeee\\033\\\\\\033]2;light-background\\033\\\\'")?;
    client.enter()?;
    client.wait_title("light-background")?;
    assert_eq!(client.frame.colors.background, light);
    assert_eq!(client.frame.colors.foreground, white);
    drop(client);

    let mut client = Client::attach(&socket)?;
    assert_eq!(client.frame.title, "light-background");
    assert_eq!(client.frame.colors.background, light);
    assert_eq!(client.frame.colors.foreground, white);
    client.paste("printf '\\033]111\\033\\\\\\033]2;background-reset\\033\\\\'")?;
    client.enter()?;
    client.wait_title("background-reset")?;
    assert_eq!(client.frame.colors.background, black);
    assert_eq!(client.frame.colors.foreground, white);

    client
        .paste("printf '\\033]10;rgb:1010/1818/2020\\033\\\\\\033]2;foreground-only\\033\\\\'")?;
    client.enter()?;
    client.wait_title("foreground-only")?;
    assert_eq!(client.frame.colors.background, black);
    assert_eq!(client.frame.colors.foreground, dark);
    client.paste("printf '\\033]11;rgb:eeee/eeee/eeee\\033\\\\\\033]110\\033\\\\\\033]2;foreground-reset\\033\\\\'")?;
    client.enter()?;
    client.wait_title("foreground-reset")?;
    assert_eq!(client.frame.colors.background, light);
    assert_eq!(client.frame.colors.foreground, white);
    assert_eq!(
        initial_replies,
        "\x1b]10;rgb:ffff/ffff/ffff\x1b\\\x1b]11;rgb:0000/0000/0000\x1b\\\x1b[1;1R"
    );
    drop(client);
    assert!(server.shutdown()?.success());
    Ok(())
}

const PALETTE: &str = "000102,101112,202122,303132,404142,505152,606162,707172,808182,909192,a0a1a2,b0b1b2,c0c1c2,d0d1d2,e0e1e2,f0f1f2";

#[test]
fn ansi_palette_launch_is_visible_and_survives_reattachment() -> TestResult {
    const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    let dir = TestDir::new("ansi-palette")?;
    let socket = dir.0.join("orbit.sock");
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--ansi-palette-v1")
            .arg(PALETTE)
            .arg("--")
            .arg("/bin/sh")
            .spawn()?,
    );
    let first = Client::attach(&socket)?;
    assert_eq!(first.frame.colors.palette[0], rgb(0, 1, 2));
    assert_eq!(first.frame.colors.palette[15], rgb(0xf0, 0xf1, 0xf2));
    assert_eq!(first.frame.colors.palette[16], Rgb::BLACK);
    drop(first);

    let mut second = Client::attach(&socket)?;
    assert_eq!(second.frame.colors.palette[1], rgb(0x10, 0x11, 0x12));
    second.paste("printf '\\033]4;1;rgb:01/02/03\\033\\\\'; printf '\\033]2;override\\033\\\\'")?;
    second.enter()?;
    second.wait_title("override")?;
    assert_eq!(second.frame.colors.palette[1], rgb(1, 2, 3));
    second.paste("printf '\\033]104;1\\033\\\\'; printf '\\033]2;reset\\033\\\\'")?;
    second.enter()?;
    second.wait_title("reset")?;
    assert_eq!(second.frame.colors.palette[1], rgb(0x10, 0x11, 0x12));
    drop(second);
    assert!(server.shutdown()?.success());
    Ok(())
}

#[test]
fn launch_rejects_invalid_color_values_before_starting_child() -> TestResult {
    let dir = TestDir::new("invalid-launch-colors")?;
    let invalid_socket = dir.0.join("bad.sock");
    let child_marker = dir.0.join("child-started");
    for (options, diagnostic) in [
        (
            &[
                "--default-colors-v1",
                "--ansi-palette-v1",
                PALETTE,
                "012345,abcdef",
            ][..],
            "orbit: --default-colors-v1 requires a value",
        ),
        (
            &[
                "--ansi-palette-v1",
                "--management-v11",
                "terminal-1",
                "run-1",
                "component",
                PALETTE,
            ],
            "orbit: --ansi-palette-v1 requires a value",
        ),
        (
            &["--ansi-palette-v1", "incomplete"],
            "orbit: --ansi-palette-v1 colors must be six hexadecimal digits",
        ),
        (
            &["--default-colors-v1", "123456"],
            "orbit: --default-colors-v1 must contain exactly 2 colors",
        ),
    ] {
        let output = server_command()
            .arg(&invalid_socket)
            .args(options)
            .args(["--", "/bin/sh", "-c", ": > \"$1\"", "sh"])
            .arg(&child_marker)
            .stderr(Stdio::piped())
            .output()?;
        assert!(!child_marker.exists(), "{options:?} started its child");
        assert!(!invalid_socket.exists(), "{options:?} left its socket");
        let stderr = std::str::from_utf8(&output.stderr)?.trim_end();
        assert_eq!(output.status.code(), Some(1), "{options:?}: {stderr}");
        assert_eq!(stderr, diagnostic, "{options:?}");
    }
    Ok(())
}

#[test]
fn attachment_negotiation_and_races_recover_for_canonical_client() -> TestResult {
    let dir = TestDir::new("negotiation")?;
    let socket = dir.0.join("orbit.sock");
    let server = spawn_server(&socket)?;

    let mut incompatible = connect_with_timeouts(&socket, Instant::now() + HANG)?;
    let mut unsupported = encode_client_message(&ClientMessage::Hello)?;
    unsupported[4..6].copy_from_slice(&(session::VERSION + 1).to_le_bytes());
    incompatible.write_all(&unsupported)?;
    assert_eq!(incompatible.read(&mut [0; 1])?, 0);
    drop(incompatible);

    let mut unordered = connect_with_timeouts(&socket, Instant::now() + HANG)?;
    write_message(&mut unordered, &ClientMessage::Focus(FocusEvent::Gained))?;
    match read_message(&mut unordered)? {
        ServerMessage::Failure(failure) => assert_eq!(failure.code, FailureCode::Protocol),
        message => return Err(format!("unexpected unordered response: {message:?}").into()),
    }
    drop(unordered);

    let deadline = Instant::now() + HANG;
    let mut first = connect_with_timeouts(&socket, deadline)?;
    let mut second = connect_with_timeouts(&socket, deadline)?;

    assert_eq!(read_message(&mut second)?, ServerMessage::Busy);
    assert_eq!(second.read(&mut [0; 1])?, 0);
    assert_eq!(eon_process::peer_pid(&second)?, server.0.id());
    write_message(&mut second, &ClientMessage::Hello)?;
    drop(second);

    drop(Client::attach(&socket)?);
    assert_eq!(first.read(&mut [0; 1])?, 0);
    assert!(server.shutdown()?.success());
    Ok(())
}

/// Titles the slow phase prints, each over 1 KB: about ten times what the
/// nonreading observer's socket takes on Linux.
const SLOW_TITLES: u32 = 1000;

/// Time allowed per slow title. With a client attached, Orbit publishes a
/// frame for every PTY read, which costs a debug build from 0.7 ms per title
/// on a quiet Linux machine to over 5 ms under load there and on the
/// three-CPU macOS runner, where a fixed five seconds for the phase ran out.
const SLOW_TITLE_ALLOWANCE: Duration = Duration::from_millis(30);

use native_process::reaped_children_cpu;

#[test]
fn metadata_observer_streams_inactive_title_and_cwd_without_owning_input() -> TestResult {
    let dir = TestDir::new("metadata-observer")?;
    let socket = dir.0.join("orbit.sock");
    let ready = dir.0.join("ready");
    let begin = dir.0.join("begin");
    let partial = dir.0.join("partial");
    let complete = dir.0.join("complete");
    let slow = dir.0.join("slow");
    let slow_times = dir.0.join("slow-times");
    let slow_done = dir.0.join("slow-done");
    let exit = dir.0.join("exit");
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "printf '\\033]2;initial\\033\\\\\\033]7;file:///tmp/eon-initial\\033\\\\'; \
                 printf ready > \"$ORBIT_READY\"; \
                 while [ ! -e \"$ORBIT_BEGIN\" ]; do sleep 0.01; done; \
                 printf '\\033]2;split'; printf partial > \"$ORBIT_PARTIAL\"; \
                 while [ ! -e \"$ORBIT_COMPLETE\" ]; do sleep 0.01; done; \
                 printf '%b' '-complete\\033\\\\'; \
                 i=0; while [ \"$i\" -lt 300 ]; do \
                   printf '\\033]2;rapid-%03d\\033\\\\' \"$i\"; i=$((i + 1)); \
                 done; \
                 printf '\\033]2;rapid-final\\033\\\\\\033]7;file:///tmp/eon-rapid\\033\\\\'; \
                 while [ ! -e \"$ORBIT_SLOW\" ]; do sleep 0.01; done; \
                 padding=$(printf '%01000d' 0); i=0; \
                 while [ \"$i\" -lt \"$ORBIT_SLOW_TITLES\" ]; do \
                   printf '\\033]2;slow-%04d-%s\\033\\\\' \"$i\" \"$padding\"; i=$((i + 1)); \
                 done; \
                 times > \"$ORBIT_SLOW_TIMES\"; \
                 printf '\\033]2;slow-final\\033\\\\\\033]7;file:///tmp/eon-slow\\033\\\\'; \
                 printf done > \"$ORBIT_SLOW_DONE\"; \
                 while [ ! -e \"$ORBIT_EXIT\" ]; do sleep 0.01; done; exit 17",
            )
            .env("ORBIT_READY", &ready)
            .env("ORBIT_BEGIN", &begin)
            .env("ORBIT_PARTIAL", &partial)
            .env("ORBIT_COMPLETE", &complete)
            .env("ORBIT_SLOW", &slow)
            .env("ORBIT_SLOW_TITLES", SLOW_TITLES.to_string())
            .env("ORBIT_SLOW_TIMES", &slow_times)
            .env("ORBIT_SLOW_DONE", &slow_done)
            .env("ORBIT_EXIT", &exit)
            .spawn()?,
    );
    assert_eq!(wait_file_text(&ready)?, "ready");

    let mut interactive = Client::attach(&socket)?;
    interactive.wait_title("initial")?;
    let mut rejected = MetadataObserver::attach(&socket)?;
    assert_eq!(
        (
            rejected.metadata.title.as_str(),
            rejected.metadata.working_directory.as_str(),
        ),
        ("initial", "file:///tmp/eon-initial")
    );
    write_message(
        rejected.reader.get_mut(),
        &ClientMessage::Focus(FocusEvent::Gained),
    )?;
    match read_message(&mut rejected.reader)? {
        ServerMessage::Failure(failure) => assert_eq!(failure.code, FailureCode::Protocol),
        message => return Err(format!("observer input was not rejected: {message:?}").into()),
    }
    drop(rejected);

    let mut observer = MetadataObserver::attach(&socket)?;
    let mut excess = connect_with_timeouts(&socket, Instant::now() + HANG)?;
    let _ = write_message(&mut excess, &ClientMessage::ObserveMetadata);
    assert_eq!(read_message(&mut excess)?, ServerMessage::Busy);

    fs::write(&begin, b"begin")?;
    assert_eq!(wait_file_text(&partial)?, "partial");
    observer
        .reader
        .get_mut()
        .set_read_timeout(Some(Duration::from_millis(150)))?;
    let error = read_message(&mut observer.reader).expect_err("split OSC published metadata");
    assert!(error.downcast_ref::<std::io::Error>().is_some_and(|error| {
        matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        )
    }));
    observer
        .reader
        .get_mut()
        .set_read_timeout(Some(Duration::from_secs(5)))?;

    // The slow phase's bounds scale with its payload.
    let slow_bound = SLOW_TITLE_ALLOWANCE * SLOW_TITLES;
    let (client_saw_rapid, rapid_seen) = mpsc::channel();
    let interactive = thread::spawn(move || {
        interactive
            .wait_title("rapid-final")
            .and_then(|()| {
                let _ = client_saw_rapid.send(());
                // The client takes slow-final after the shell reports the
                // slow phase done, so this wait outlasts that phase's bound.
                // Each read still fails after `HANG` without a
                // frame.
                interactive.wait_title_within("slow-final", slow_bound + Duration::from_secs(10))
            })
            .map(|(frames, longest_wait)| (interactive, frames, longest_wait))
            .map_err(|error| error.to_string())
    });
    fs::write(&complete, b"complete")?;
    observer.wait_metadata("rapid-final", "file:///tmp/eon-rapid")?;
    // A slow frame may replace a rapid-final frame that the client has not
    // started to take, so the client takes it before the slow phase starts.
    // Its own wait for rapid-final ends within twelve seconds.
    if rapid_seen.recv_timeout(Duration::from_secs(15)).is_err() {
        let error = interactive
            .join()
            .map_err(|_| "interactive metadata-pressure reader panicked")?
            .err()
            .unwrap_or_default();
        return Err(format!("interactive reader never saw rapid-final: {error}").into());
    }

    let slow_started = Instant::now();
    fs::write(&slow, b"slow")?;
    poll_file(&slow_done, slow_started + slow_bound, || {
        Ok((fs::read_to_string(&slow_done)? == "done").then_some(()))
    })
    .map_err(|error| format!("slow phase ({SLOW_TITLES} titles, {slow_bound:?}): {error}"))?;
    let slow_elapsed = slow_started.elapsed();
    let (_interactive, slow_frames, longest_frame_wait) = interactive
        .join()
        .map_err(|_| "interactive metadata-pressure reader panicked")?
        .map_err(|error| format!("interactive metadata-pressure reader failed: {error}"))?;
    observer.wait_metadata("slow-final", "file:///tmp/eon-slow")?;

    fs::write(&exit, b"exit")?;
    loop {
        match read_message(&mut observer.reader)? {
            ServerMessage::Metadata(metadata) => observer.metadata = metadata,
            ServerMessage::Exited { code } => {
                assert_eq!(code, 17);
                break;
            }
            message => return Err(format!("unexpected observer exit message: {message:?}").into()),
        }
    }
    assert_eq!(server.wait()?.code(), Some(17));
    assert!(UnixStream::connect(&socket).is_err());

    // Where the slow phase's time goes; nextest shows this line on success.
    let shell_cpu = fs::read_to_string(&slow_times)?;
    println!(
        "slow phase: {SLOW_TITLES} titles in {:.3} s of {} s allowed; \
         {slow_frames} frames to the client, the longest wait for one {:.3} s of {} s allowed; \
         shell CPU since its start (user, system) {:?}; \
         Orbit, its worker and the shell {:.3} s CPU over the whole test",
        slow_elapsed.as_secs_f64(),
        slow_bound.as_secs(),
        longest_frame_wait.as_secs_f64(),
        HANG.as_secs(),
        shell_cpu.lines().next().unwrap_or_default(),
        reaped_children_cpu(),
    );
    Ok(())
}

#[test]
fn pty_pressure_disconnect_ignores_stale_client_readiness() -> TestResult {
    let dir = TestDir::new("stale-client-readiness")?;
    let socket = dir.0.join("orbit.sock");
    let emitted = dir.0.join("emitted");

    // One more than the pending-effect bound disconnects during PTY processing.
    let effects = "\\033]52;c;eA==\\033\\\\".repeat(65);
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "stty -echo; read orbit_trigger; printf \"$ORBIT_EFFECTS\"; \
                 printf emitted > \"$ORBIT_EMITTED\"; read orbit_stop",
            )
            .env("ORBIT_EFFECTS", effects)
            .env("ORBIT_EMITTED", &emitted)
            .spawn()?,
    );
    let mut first = Client::attach(&socket)?;

    let mut input = encode_client_message(&ClientMessage::Paste(b"trigger\n".to_vec()))?;
    // The complete first message releases the child; the incomplete second
    // message keeps client input ready without producing another reply.
    let incomplete =
        encode_client_message(&ClientMessage::Paste(vec![b'x'; session::MAX_PASTE_BYTES]))?;
    input.extend_from_slice(&incomplete[..incomplete.len() - 1]);
    let _ = first.reader.get_mut().write_all(&input);
    assert_eq!(wait_file_text(&emitted)?, "emitted");

    let _second = Client::attach(&socket)?;
    assert!(server.shutdown()?.success());
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn transient_pty_eio_recovers_when_the_live_child_reopens_the_terminal() -> TestResult {
    let dir = TestDir::new("transient-pty-eio")?;
    let socket = dir.0.join("orbit.sock");
    let marker = dir.0.join("lifecycle");
    let input = dir.0.join("input");
    let release = dir.0.join("release");
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "exec 3>\"$ORBIT_MARKER\"; exec 0<&- 1>&- 2>&-; printf closed >&3; \
                 while [ ! -e \"$ORBIT_RELEASE\" ]; do sleep 0.01; done; sleep 1; \
                 exec 0<>/dev/tty 1>&0 2>&0; printf ',reopened' >&3; \
                 printf '\\033]2;reopened\\033\\\\'; IFS= read -r input; printf '%s' \"$input\" > \"$ORBIT_INPUT\"",
            )
            .env("ORBIT_MARKER", &marker)
            .env("ORBIT_INPUT", &input)
            .env("ORBIT_RELEASE", &release)
            .spawn()?,
    );

    assert_eq!(wait_file_text(&marker)?, "closed");
    let mut client = Client::attach(&socket)?;
    assert!(server.0.try_wait()?.is_none());
    let cpu_before = std::env::var_os("ORBIT_MEMCHECK")
        .is_none()
        .then(|| process_cpu_ticks(server.0.id()))
        .transpose()?;
    fs::write(&release, b"release")?;
    assert_eq!(
        wait_file_text_matching(&marker, |text| text == "closed,reopened")?,
        "closed,reopened"
    );
    if let Some(cpu_before) = cpu_before {
        let cpu_ticks = process_cpu_ticks(server.0.id())? - cpu_before;
        let clock_ticks = rustix::param::clock_ticks_per_second();
        assert!(
            cpu_ticks.saturating_mul(5) < clock_ticks as u64,
            "Orbit consumed {cpu_ticks}/{clock_ticks} CPU ticks during a one-second PTY slave gap"
        );
    }
    client.wait_title("reopened")?;
    client.paste("after-reopen\n")?;
    assert_eq!(wait_file_text(&input)?, "after-reopen");
    assert!(wait_bounded(&mut server)?.success());
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn writing_descendant_cannot_hold_server_open_after_known_child_exit() -> TestResult {
    let dir = TestDir::new("writing-descendant")?;
    let socket = dir.0.join("orbit.sock");
    let descendant_pid_file = dir.0.join("descendant.pid");
    let release = dir.0.join("release");
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "sh -c 'trap \"\" HUP; printf orbit || exit 1; printf \"%s\\n\" \"$$\" > \"$ORBIT_DESCENDANT_PID\"; while printf orbit; do sleep 0.05; done' & \
                 while [ ! -e \"$ORBIT_RELEASE\" ]; do sleep 0.01; done",
            )
            .env("ORBIT_DESCENDANT_PID", &descendant_pid_file)
            .env("ORBIT_RELEASE", &release)
            .spawn()?,
    );

    let descendant_pid = wait_file_text(&descendant_pid_file)?.trim().parse()?;
    let _cleanup = ProcessCleanup(Some((
        descendant_pid,
        process_start_identity(descendant_pid)?,
    )));
    fs::write(&release, b"release")?;

    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    wait_process_gone(descendant_pid)?;
    Ok(())
}

#[test]
fn shell_survives_detach_and_one_client_reattaches() -> TestResult {
    let dir = TestDir::new("lifecycle")?;
    let socket = dir.0.join("orbit.sock");
    let fifo = dir.0.join("release.fifo");
    let first_pid_file = dir.0.join("first-shell.pid");
    let second_pid_file = dir.0.join("second-shell.pid");
    let key_file = dir.0.join("key-input");
    let multiline_file = dir.0.join("multiline-paste");
    let status = Command::new("mkfifo").arg(&fifo).status()?;
    assert!(status.success());

    let mut server = spawn_server(&socket)?;
    let mut first = Client::attach(&socket)?;
    first.paste(format!(
        "printf '%s\\n' \"$$\" > {}",
        first_pid_file.display()
    ))?;
    first.enter()?;
    let shell_pid = wait_file_text(&first_pid_file)?.trim().parse()?;

    first.text(
        format!("printf key > {}", key_file.display()),
        Modifiers::empty(),
    )?;
    first.enter()?;
    wait_file_text_matching(&key_file, |text| text == "key")?;
    first.paste(format!(
        "printf first > {}\nprintf second >> {}",
        multiline_file.display(),
        multiline_file.display()
    ))?;
    first.enter()?;
    wait_file_text_matching(&multiline_file, |text| text == "firstsecond")?;
    first.request(&ClientMessage::Mouse(session::MouseEvent {
        action: session::MouseAction::Motion,
        button: Some(session::MouseButton::Left),
        modifiers: Modifiers::empty(),
        x: 1.0,
        y: 1.0,
    }))?;

    first.request(&ClientMessage::Resize(SurfaceSize {
        cols: 100,
        rows: 40,
        screen_width: 920,
        screen_height: 740,
        cell_width: 9,
        cell_height: 18,
        padding_top: 10,
        padding_bottom: 10,
        padding_left: 10,
        padding_right: 10,
    }))?;
    first.paste("printf '\\033]2;size-%s\\033\\\\' \"$(stty size)\"")?;
    first.enter()?;
    first.wait_title("size-40 100")?;

    let mut rejected = UnixStream::connect(&socket)?;
    rejected.set_read_timeout(Some(HANG))?;
    write_message(&mut rejected, &ClientMessage::Hello)?;
    assert_eq!(read_message(&mut rejected)?, ServerMessage::Busy);
    first.request(&ClientMessage::Focus(FocusEvent::Gained))?;

    first.paste(format!(
        "printf '\\033]2;ready\\033\\\\'; read orbit_release < {}; printf '\\033]2;detached\\033\\\\'",
        fifo.display()
    ))?;
    first.enter()?;
    first.wait_title("ready")?;
    drop(first);

    writeln!(OpenOptions::new().write(true).open(&fifo)?, "go")?;

    let mut second = Client::attach(&socket)?;
    assert_eq!(
        (second.frame.dimensions.cols, second.frame.dimensions.rows),
        (100, 40)
    );
    second.paste(format!(
        "printf '%s\\n' \"$$\" > {}",
        second_pid_file.display()
    ))?;
    second.enter()?;
    assert_eq!(
        wait_file_text(&second_pid_file)?.trim().parse::<u32>()?,
        shell_pid
    );
    second.wait_title("detached")?;
    second.paste("exit")?;
    second.enter()?;
    drop(second);

    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    wait_process_gone(shell_pid)?;
    Ok(())
}

#[test]
fn conformance_c9_selection_copy_is_authoritative_bounded_and_client_scoped() -> TestResult {
    let dir = TestDir::new("selection")?;
    let socket = dir.0.join("orbit.sock");
    let release = dir.0.join("release");
    let activity = dir.0.join("activity");
    let stop = dir.0.join("stop");
    let script = format!(
        "stty -echo; \
         while [ ! -e '{release}' ]; do sleep 0.01; done; \
         i=0; while [ \"$i\" -lt 6 ]; do printf 'history-%02d\\n' \"$i\"; i=$((i + 1)); done; \
         printf 'first-界-é-second'; printf '\\033]2;selection-ready\\033\\\\'; \
         while [ ! -e '{activity}' ]; do sleep 0.01; done; \
         printf '\\033[?1049hhidden\\033[?1049l\\033]2;selection-activity\\033\\\\'; \
         while [ ! -e '{stop}' ]; do sleep 0.01; done",
        release = release.display(),
        activity = activity.display(),
        stop = stop.display(),
    );
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(script)
            .spawn()?,
    );

    let mut first = Client::attach(&socket)?;
    let surface = SurfaceSize {
        cols: 20,
        rows: 4,
        cell_width: 8,
        cell_height: 16,
        screen_width: 160,
        screen_height: 64,
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    };
    let position = |x: u16, y: u16| SelectionPosition {
        x: (u32::from(x) * surface.cell_width) as f32 + surface.cell_width as f32 / 2.0,
        y: (u32::from(y) * surface.cell_height) as f32 + surface.cell_height as f32 / 2.0,
    };
    first.request_frame(&ClientMessage::Resize(surface))?;
    fs::write(&release, b"release")?;
    first.wait_title("selection-ready")?;
    let live = first.frame.clone();
    let preview = first.preview(session::VerticalDirection::Up)?;
    let session::PreviewOutcome::Viewport { cols: 20, rows, .. } = preview.outcome else {
        return Err("upward preview did not expose a row window".into());
    };
    assert!(!rows.is_empty() && rows.len() <= usize::from(surface.rows));
    let entering_top = rows
        .into_iter()
        .next()
        .ok_or("upward preview row window was empty")?;
    assert_eq!(first.frame, live);
    first.wheel(session::MouseButton::Four)?;
    assert_ne!(first.frame.rows, live.rows);
    assert_eq!(first.frame.rows[0], entering_top);
    let preview = first.preview(session::VerticalDirection::Down)?;
    let session::PreviewOutcome::Viewport { cols: 20, rows, .. } = preview.outcome else {
        return Err("downward preview did not expose a row window".into());
    };
    assert!(!rows.is_empty() && rows.len() <= usize::from(surface.rows));
    let entering_bottom = rows
        .into_iter()
        .next()
        .ok_or("downward preview row window was empty")?;
    first.wheel(session::MouseButton::Five)?;
    assert_eq!(first.frame.rows, live.rows);
    assert_eq!(first.frame.rows.last(), Some(&entering_bottom));

    first.select(SelectionAction::Begin {
        frame_revision: first.frame.revision,
        position: position(17, 3),
        time_ns: 1_000_000_000,
        modifiers: session::Modifiers::empty(),
    })?;
    first.select(SelectionAction::Update {
        position: position(0, 3),
        modifiers: session::Modifiers::empty(),
    })?;
    first.select(SelectionAction::Finish {
        position: position(0, 3),
        modifiers: session::Modifiers::empty(),
    })?;
    assert!(
        first
            .frame
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .any(|cell| cell.style.selected)
    );
    assert_eq!(first.copy()?, Ok("first-界-é-second".into()));

    let selected = first.frame.clone();
    drop(first);
    let mut second = Client::attach(&socket)?;
    assert!(second.frame.revision > selected.revision);
    assert_eq!(frame_text(&second.frame), frame_text(&selected));
    assert!(
        !second
            .frame
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .any(|cell| cell.style.selected)
    );
    assert_eq!(second.copy()?, Err(FailureCode::InvalidInput));

    second.select(SelectionAction::Begin {
        frame_revision: second.frame.revision,
        position: position(17, 3),
        time_ns: 1_000_000_000,
        modifiers: session::Modifiers::empty(),
    })?;
    second.select(SelectionAction::Update {
        position: position(0, 3),
        modifiers: session::Modifiers::empty(),
    })?;
    second.select(SelectionAction::Finish {
        position: position(0, 3),
        modifiers: session::Modifiers::empty(),
    })?;
    fs::write(&activity, b"activity")?;
    second.wait_title("selection-activity")?;
    assert!(
        !second
            .frame
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .any(|cell| cell.style.selected)
    );
    assert_eq!(second.copy()?, Ok("first-界-é-second".into()));

    second.request_frame(&ClientMessage::Resize(SurfaceSize {
        cols: 21,
        screen_width: 168,
        ..surface
    }))?;
    assert_eq!(second.copy()?, Ok("first-界-é-second".into()));

    fs::write(&stop, b"stop")?;
    drop(second);
    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn authoritative_viewport_survives_detach_and_slow_reader_pressure() -> TestResult {
    const PRUNE_LINES: u32 = 1100;
    const PRESSURE_WHEELS: u32 = 4096;

    let dir = TestDir::new("viewport")?;
    let socket = dir.0.join("orbit.sock");
    let attach = || Client::attach_with_bounds(&socket, HANG, HANG);
    let preview = dir.0.join("preview");
    let commit = dir.0.join("commit");
    let release = dir.0.join("release");
    let clear = dir.0.join("clear");
    let pressure = dir.0.join("pressure");
    let stop = dir.0.join("stop");
    let prune_history = dir.0.join("prune-history");
    let row_text = "abcdefghijklmnopqrstuvwxyz-ABCDEFGHIJKLMNOPQRSTUVWXYZ-0123456789";
    let history: String = (0..PRUNE_LINES)
        .map(|line| format!("prune-{line:04}-{row_text}\n"))
        .collect();
    fs::write(&prune_history, history)?;
    let script = format!(
        "stty -echo; \
         i=0; while [ \"$i\" -lt 48 ]; do printf 'history-%02d\\n' \"$i\"; i=$((i + 1)); done; \
         printf '\\033]2;history-ready\\033\\\\'; \
         while [ ! -e '{preview}' ] && [ ! -e '{stop}' ]; do sleep 0.01; done; \
         [ -e '{stop}' ] && exit; \
         i=0; while [ \"$i\" -lt 8 ]; do printf '\\033[Hpreview-update-%02d' \"$i\"; i=$((i + 1)); done; \
         printf '\\033[999;1H\\033]2;preview-update\\033\\\\'; \
         while [ ! -e '{commit}' ] && [ ! -e '{stop}' ]; do sleep 0.01; done; \
         [ -e '{stop}' ] && exit; \
         i=0; while [ \"$i\" -lt 8 ]; do printf '\\033[Hcommit-update-%02d' \"$i\"; i=$((i + 1)); done; \
         printf '\\033[999;1H\\033]2;commit-update\\033\\\\'; \
         while [ ! -e '{release}' ] && [ ! -e '{stop}' ]; do sleep 0.01; done; \
         [ -e '{stop}' ] && exit; \
         printf 'tail-after-pin\\n\\033]2;pinned-output\\033\\\\'; \
         while [ ! -e '{clear}' ] && [ ! -e '{stop}' ]; do sleep 0.01; done; \
         [ -e '{stop}' ] && exit; \
         printf '\\033[3J'; \
         cat '{prune_history}' || exit; \
         printf '\\033]2;pruned\\033\\\\'; \
         while [ ! -e '{pressure}' ] && [ ! -e '{stop}' ]; do sleep 0.01; done; \
         [ -e '{stop}' ] && exit; \
         printf '\\033]2;pressure-complete\\033\\\\'; \
         while [ ! -e '{stop}' ]; do sleep 0.01; done",
        preview = preview.display(),
        commit = commit.display(),
        release = release.display(),
        clear = clear.display(),
        prune_history = prune_history.display(),
        pressure = pressure.display(),
        stop = stop.display(),
    );
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(script)
            .spawn()?,
    );

    let mut first = attach()?;
    first.wait_title("history-ready")?;
    let presented_revision = first.frame.revision;
    fs::write(&preview, b"preview")?;
    first.wait_title("preview-update")?;
    assert!(first.frame.revision > presented_revision);
    write_message(
        first.reader.get_mut(),
        &ClientMessage::PreviewVertical {
            frame_revision: presented_revision,
            direction: session::VerticalDirection::Up,
        },
    )?;
    let ServerMessage::VerticalPreview(preview) = read_message(&mut first.reader)? else {
        return Err("continuous output prevented the stale preview from converging".into());
    };
    assert_eq!(preview.frame_revision, first.frame.revision);

    fs::write(&commit, b"commit")?;
    first.wait_title("commit-update")?;
    assert!(first.frame.revision > preview.frame_revision);
    write_message(
        first.reader.get_mut(),
        &ClientMessage::ScrollVertical {
            frame_revision: preview.frame_revision,
            rows: -6,
        },
    )?;
    let ServerMessage::ScrollOutcome(session::ScrollOutcome::Viewport {
        requested_rows: -6,
        applied_rows: -6,
        frame,
        ..
    }) = read_message(&mut first.reader)?
    else {
        return Err("large viewport movement expanded beyond one result".into());
    };
    assert!(frame.revision > first.frame.revision);
    first.frame = *frame;
    let pinned = first.frame.clone();

    fs::write(&release, b"release")?;
    first.wait_title("pinned-output")?;
    assert_eq!(first.frame.rows, pinned.rows);
    assert!(!frame_text(&first.frame).contains("tail-after-pin"));
    let detached = first.frame.clone();
    drop(first);

    let mut second = attach()?;
    assert_eq!(second.frame, detached);
    second.request_frame(&ClientMessage::Key(KeyEvent {
        action: KeyAction::Press,
        key: PhysicalKey::A,
        modifiers: Modifiers::empty(),
        consumed_modifiers: Modifiers::empty(),
        composing: false,
        text: Some("x".into()),
        unshifted_codepoint: Some('x'),
    }))?;
    assert!(frame_text(&second.frame).contains("tail-after-pin"));

    fs::write(&clear, b"clear")?;
    // The prune phase's hang bound scales with its PTY workload.
    second.wait_title_within("pruned", Duration::from_millis(30) * PRUNE_LINES)?;
    second.request_frame(&ClientMessage::Resize(SurfaceSize {
        cols: 40,
        rows: 12,
        screen_width: 320,
        screen_height: 192,
        cell_width: 8,
        cell_height: 16,
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    }))?;
    assert_eq!(
        (second.frame.dimensions.cols, second.frame.dimensions.rows),
        (40, 12)
    );

    let preview = second.preview(session::VerticalDirection::Up)?;
    let session::PreviewOutcome::Viewport {
        cols: 40,
        edge_reached: false,
        rows,
    } = preview.outcome
    else {
        return Err("reflowed preview did not expose a row window".into());
    };
    assert_eq!(rows.len(), 12);
    let entering_top = rows
        .into_iter()
        .next()
        .ok_or("reflowed preview row window was empty")?;
    second.wheel(session::MouseButton::Four)?;
    assert_eq!(second.frame.rows[0], entering_top);

    let started = Instant::now();
    for _ in 0..31 {
        second.wheel(session::MouseButton::Four)?;
    }
    let wheel_elapsed = started.elapsed();
    let frame_bytes =
        session::encode_server_message(&ServerMessage::Frame(Box::new(second.frame.clone())))?
            .len();
    eprintln!(
        "viewport measurement: 32 wheel round trips in {wheel_elapsed:?}; complete ORBS frame {frame_bytes} bytes"
    );
    assert!(wheel_elapsed < HANG);

    let wheel = encode_client_message(&ClientMessage::Mouse(session::MouseEvent {
        action: session::MouseAction::Press,
        button: Some(session::MouseButton::Four),
        modifiers: Modifiers::empty(),
        x: 1.0,
        y: 1.0,
    }))?;
    let slow = second.reader.get_mut();
    slow.write_all(&wheel)
        .map_err(|error| format!("start slow-reader pressure: {error}"))?;
    slow.set_nonblocking(true)?;
    match slow.write_all(&wheel.repeat((PRESSURE_WHEELS - 1) as usize)) {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        result => result?,
    }
    fs::write(&pressure, b"pressure")?;
    let mut busy = connect_with_read_bound(&socket, Instant::now() + HANG, HANG)?;
    write_message(&mut busy, &ClientMessage::Hello)?;
    let reply = read_message(&mut busy).map_err(|error| format!("pressure contender: {error}"))?;
    assert_eq!(reply, ServerMessage::Busy);
    drop(busy);
    drop(second);
    // Orbit can drain the old client's queued wheel requests before it answers Hello.
    let reattach_bound = Duration::from_millis(10) * PRESSURE_WHEELS;
    let mut third = Client::attach_with_bounds(&socket, reattach_bound, reattach_bound)
        .map_err(|error| format!("reattach after pressure: {error}"))?;
    third.reader.get_ref().set_read_timeout(Some(HANG))?;
    third.wait_title("pressure-complete")?;

    fs::write(&stop, b"stop")?;
    drop(third);
    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn conformance_c5_authoritative_input_modes_and_resize_survive_detach() -> TestResult {
    let dir = TestDir::new("input-modes")?;
    let socket = dir.0.join("orbit.sock");
    let first_done = dir.0.join("first-done");
    let kitty_done = dir.0.join("kitty-done");
    let release = dir.0.join("release");
    let modes_off = dir.0.join("modes-off");
    let size = dir.0.join("size");
    let result = dir.0.join("result");
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "stty -echo -icanon -icrnl min 1 time 0; \
                 printf '\\033[?1h\\033[?1000h\\033[?1006h\\033[?1004h\\033[?2004h\\033]2;input-modes-on\\033\\\\'; \
                 dd bs=1 count=34 of=\"$ORBIT_DIR/first\" 2>/dev/null; \
                 stty size > \"$ORBIT_SIZE\"; printf done > \"$ORBIT_FIRST_DONE\"; \
                 printf '\\033[>11u\\033]2;kitty-on\\033\\\\'; \
                 dd bs=1 count=9 of=\"$ORBIT_DIR/kitty\" 2>/dev/null; \
                 printf done > \"$ORBIT_KITTY_DONE\"; \
                 while [ ! -e \"$ORBIT_RELEASE\" ]; do sleep 0.01; done; \
                 printf '\\033[<u\\033[?1l\\033[?1000l\\033[?1006l\\033[?1004l\\033[?2004l\\033]2;input-modes-off\\033\\\\'; \
                 printf done > \"$ORBIT_MODES_OFF\"; \
                 dd bs=1 count=7 of=\"$ORBIT_DIR/second\" 2>/dev/null; \
                 stty min 0 time 1; dd bs=1 count=1 of=\"$ORBIT_DIR/extra\" 2>/dev/null; \
                 if [ -s \"$ORBIT_DIR/extra\" ]; then printf duplicate > \"$ORBIT_RESULT\"; exit 1; fi; \
                 printf ok > \"$ORBIT_RESULT\"",
            )
            .env("ORBIT_DIR", &dir.0)
            .env("ORBIT_FIRST_DONE", &first_done)
            .env("ORBIT_KITTY_DONE", &kitty_done)
            .env("ORBIT_RELEASE", &release)
            .env("ORBIT_MODES_OFF", &modes_off)
            .env("ORBIT_SIZE", &size)
            .env("ORBIT_RESULT", &result)
            .spawn()?,
    );

    let mut first = Client::attach(&socket)?;
    first.wait_title("input-modes-on")?;
    first.request(&ClientMessage::Resize(SurfaceSize {
        cols: 100,
        rows: 40,
        screen_width: 920,
        screen_height: 740,
        cell_width: 9,
        cell_height: 17,
        padding_top: 30,
        padding_bottom: 30,
        padding_left: 10,
        padding_right: 10,
    }))?;
    first.text("q", Modifiers::ALT)?;
    first.key(KeyAction::Press, PhysicalKey::ARROW_UP, Modifiers::empty())?;
    first.request(&ClientMessage::Mouse(session::MouseEvent {
        action: session::MouseAction::Press,
        button: Some(session::MouseButton::Left),
        modifiers: Modifiers::SHIFT,
        x: 915.0,
        y: 725.0,
    }))?;
    first.request(&ClientMessage::Focus(FocusEvent::Gained))?;
    first.paste(b"a\nb".to_vec())?;
    assert_eq!(wait_file_text(&first_done)?, "done");
    assert_eq!(
        fs::read(dir.0.join("first"))?,
        b"q\x1bOA\x1b[<4;100;40M\x1b[I\x1b[200~a\nb\x1b[201~"
    );
    assert_eq!(wait_file_text(&size)?.trim(), "40 100");

    first.wait_title("kitty-on")?;
    first.key(KeyAction::Release, PhysicalKey::ENTER, Modifiers::SHIFT)?;
    assert_eq!(wait_file_text(&kitty_done)?, "done");
    assert_eq!(fs::read(dir.0.join("kitty"))?, b"\x1b[13;2:3u");
    drop(first);

    fs::write(&release, b"release")?;
    assert_eq!(wait_file_text(&modes_off)?, "done");
    let mut second = Client::attach(&socket)?;
    second.wait_title("input-modes-off")?;
    assert_eq!(
        (second.frame.dimensions.cols, second.frame.dimensions.rows),
        (100, 40)
    );
    second.text("z", Modifiers::empty())?;
    second.key(KeyAction::Press, PhysicalKey::ARROW_UP, Modifiers::empty())?;
    second.request(&ClientMessage::Mouse(session::MouseEvent {
        action: session::MouseAction::Press,
        button: Some(session::MouseButton::Left),
        modifiers: Modifiers::empty(),
        x: 1.0,
        y: 1.0,
    }))?;
    second.request(&ClientMessage::Focus(FocusEvent::Gained))?;
    second.key(KeyAction::Release, PhysicalKey::ENTER, Modifiers::empty())?;
    second.paste(b"c\nd".to_vec())?;

    assert_eq!(wait_file_text(&result)?, "ok");
    assert_eq!(fs::read(dir.0.join("second"))?, b"z\x1b[Ac\rd");
    drop(second);
    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn conformance_c2_parser_state_and_terminal_replies_survive_client_failure() -> TestResult {
    let dir = TestDir::new("terminal-authority")?;
    let socket = dir.0.join("orbit.sock");
    let begin = dir.0.join("begin");
    let partial = dir.0.join("partial");
    let release = dir.0.join("release");
    let answered = dir.0.join("answered");
    let check_duplicate = dir.0.join("check-duplicate");
    let result = dir.0.join("result");
    let stop = dir.0.join("stop");
    let mut server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "stty -echo -icanon min 1 time 0; \
                 while [ ! -e \"$ORBIT_BEGIN\" ]; do sleep 0.01; done; \
                 printf '\\033[?104'; printf partial > \"$ORBIT_PARTIAL\"; \
                 while [ ! -e \"$ORBIT_RELEASE\" ]; do sleep 0.01; done; \
                 printf '9h\\033[?25l\\033[H\\033[6n'; \
                 reply=$(dd bs=1 count=6 2>/dev/null); \
                 if [ \"$reply\" != \"$(printf '\\033[1;1R')\" ]; then printf wrong > \"$ORBIT_RESULT\"; exit 1; fi; \
                 printf answered > \"$ORBIT_ANSWERED\"; printf '\\033]2;authoritative-reply\\033\\\\'; \
                 while [ ! -e \"$ORBIT_CHECK_DUPLICATE\" ]; do sleep 0.01; done; \
                 stty min 0 time 1; extra=$(dd bs=1 count=1 2>/dev/null); stty sane; \
                 if [ -n \"$extra\" ]; then printf duplicate > \"$ORBIT_RESULT\"; exit 1; fi; \
                 printf once > \"$ORBIT_RESULT\"; \
                 while [ ! -e \"$ORBIT_STOP\" ]; do sleep 0.01; done; \
                 printf '\\033[?1049l'",
            )
            .env("ORBIT_BEGIN", &begin)
            .env("ORBIT_PARTIAL", &partial)
            .env("ORBIT_RELEASE", &release)
            .env("ORBIT_ANSWERED", &answered)
            .env("ORBIT_CHECK_DUPLICATE", &check_duplicate)
            .env("ORBIT_RESULT", &result)
            .env("ORBIT_STOP", &stop)
            .spawn()?,
    );

    let mut first = Client::attach(&socket)?;
    let initial_revision = first.frame.revision;
    fs::write(&begin, b"begin")?;
    assert_eq!(wait_file_text(&partial)?, "partial");
    while first.frame.revision == initial_revision {
        if let ServerMessage::Frame(frame) = read_message(&mut first.reader)? {
            first.frame = *frame;
        }
    }
    drop(first);

    fs::write(&release, b"release")?;
    assert_eq!(wait_file_text(&answered)?, "answered");
    let mut second = Client::attach(&socket)?;
    second.wait_title("authoritative-reply")?;
    assert_eq!(second.frame.screen, Screen::Alternate);
    assert!(!second.frame.cursor.visible);
    fs::write(&check_duplicate, b"check")?;
    assert_eq!(wait_file_text(&result)?, "once");

    fs::write(&stop, b"stop")?;
    let exit_code = loop {
        match read_message(&mut second.reader)? {
            ServerMessage::Frame(frame) => second.frame = *frame,
            ServerMessage::Exited { code } => break code,
            _ => {}
        }
    };
    assert_eq!(exit_code, 0);
    assert_eq!(second.frame.screen, Screen::Primary);
    drop(second);
    assert!(wait_bounded(&mut server)?.success());
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn stale_socket_and_safe_signal_shutdown() -> TestResult {
    let dir = TestDir::new("cleanup")?;
    let runtime = dir.0.join("eon-orbit");
    fs::create_dir(&runtime)?;
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700))?;
    let socket = runtime.join("orbit.sock");
    drop(UnixListener::bind(&socket)?);
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;

    let server = spawn_default_server(&dir.0)?;
    let aborted = connect_bounded(&socket, Instant::now() + HANG)?;
    aborted.shutdown(Shutdown::Read)?;
    drop(aborted);
    let mut client = Client::attach(&socket)?;
    let shell_pid_file = dir.0.join("shell.pid");
    client.paste(format!(
        "printf '%s\\n' \"$$\" > {}",
        shell_pid_file.display()
    ))?;
    client.enter()?;
    let shell_pid = wait_file_text(&shell_pid_file)?.trim().parse()?;
    let foreground_pid_file = dir.0.join("foreground.pid");
    let foreground_release = dir.0.join("foreground-release");
    let _release_on_drop = ReleaseOnDrop(&foreground_release);
    // The shell can miss the release file if teardown removes the directory first.
    client.paste(format!(
        "sh -c 'trap \"\" HUP; echo $$ > \"{}\"; printf \"\\033]2;foreground-ready\\033\\\\\"; \
         while [ -d \"{}\" ] && [ ! -e \"{}\" ]; do sleep 0.01; done'",
        foreground_pid_file.display(),
        dir.0.display(),
        foreground_release.display()
    ))?;
    client.enter()?;
    client.wait_title("foreground-ready")?;
    let foreground_pid = fs::read_to_string(&foreground_pid_file)?
        .trim()
        .parse::<u32>()?;
    let foreground_start = process_start_identity(foreground_pid)?;
    let _foreground_cleanup = ProcessCleanup(Some((foreground_pid, foreground_start)));
    let mode = fs::metadata(&socket)?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    assert!(server.shutdown()?.success());
    assert!(!socket.exists());
    wait_process_gone(shell_pid)?;
    assert!(process_identity_matches(foreground_pid, foreground_start));
    fs::write(&foreground_release, b"release")?;
    wait_process_gone(foreground_pid)?;

    fs::write(&socket, b"do not remove")?;
    let mut refused = spawn_default_server(&dir.0)?;
    assert!(!wait_bounded(&mut refused)?.success());
    assert_eq!(fs::read(&socket)?, b"do not remove");

    fs::remove_file(&socket)?;
    let replaced = spawn_default_server(&dir.0)?;
    drop(Client::attach(&socket)?);
    fs::remove_file(&socket)?;
    let _replacement = UnixListener::bind(&socket)?;
    assert!(replaced.shutdown()?.success());
    assert!(socket.exists(), "server removed a replacement socket");
    Ok(())
}

#[test]
fn shutdown_hups_the_unreaped_direct_child() -> TestResult {
    let dir = TestDir::new("direct-child-hup")?;
    let socket = dir.0.join("orbit.sock");
    let child_pid_file = dir.0.join("child.pid");
    let hup_marker = dir.0.join("hup");
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("/bin/sh")
            .arg("-c")
            .arg(
                "trap 'printf hup > \"$ORBIT_HUP_MARKER\"; exit 0' HUP; \
                 printf '%s\n' \"$$\" > \"$ORBIT_CHILD_PID\"; \
                 while :; do sleep 0.01; done",
            )
            .env("ORBIT_CHILD_PID", &child_pid_file)
            .env("ORBIT_HUP_MARKER", &hup_marker)
            .spawn()?,
    );

    wait_file_text(&child_pid_file)?;
    assert!(server.shutdown()?.success());
    assert_eq!(fs::read_to_string(&hup_marker)?, "hup");
    Ok(())
}

#[test]
#[cfg(target_os = "linux")]
fn shutdown_escalates_foreground_and_permits_a_detached_process() -> TestResult {
    let require_setsid = "command -v setsid >/dev/null || exit 127;";
    if !Command::new("bash")
        .args(["-c", require_setsid])
        .status()?
        .success()
    {
        return Err("setsid is missing from PATH. Run this test through eon-test".into());
    }

    let dir = TestDir::new("portable-shutdown")?;
    let socket = dir.0.join("orbit.sock");
    let initial_pid_file = dir.0.join("initial.pid");
    let detached_pid_file = dir.0.join("detached.pid");
    let foreground_pid_file = dir.0.join("foreground.pid");
    let mut unrelated = Server(Command::new("sleep").arg("60").spawn()?);
    let server = Server(
        server_command()
            .arg(&socket)
            .arg("--")
            .arg("bash")
            .arg("-c")
            .arg(format!(
                "{require_setsid} trap '' HUP; set -m; printf '%s\\n' \"$$\" > \"$ORBIT_INITIAL_PID\"; \
                 setsid --fork /bin/sh -c 'printf \"%s\\n\" \"$$\" > \"$ORBIT_DETACHED_PID\"; exec sleep 60' </dev/null >/dev/null 2>&1; \
                 while [ ! -s \"$ORBIT_DETACHED_PID\" ]; do sleep 0.01; done; \
                 /bin/sh -c 'trap \"\" HUP; printf \"%s\\n\" \"$$\" > \"$ORBIT_FOREGROUND_PID\"; exec sleep 60'",
            ))
            .env("ORBIT_INITIAL_PID", &initial_pid_file)
            .env("ORBIT_DETACHED_PID", &detached_pid_file)
            .env("ORBIT_FOREGROUND_PID", &foreground_pid_file)
            .spawn()?,
    );

    let initial_pid = wait_file_text(&initial_pid_file)?.trim().parse()?;
    let detached_pid = wait_file_text(&detached_pid_file)?.trim().parse()?;
    let foreground_pid = wait_file_text(&foreground_pid_file)?.trim().parse()?;
    let detached_start = process_start_identity(detached_pid)?;
    let _detached_cleanup = ProcessCleanup(Some((detached_pid, detached_start)));
    assert_eq!(
        process_group_and_session(initial_pid)?,
        (initial_pid, initial_pid)
    );
    assert_eq!(process_group_and_session(foreground_pid)?.0, foreground_pid);
    assert_eq!(process_group_and_session(detached_pid)?.1, detached_pid);
    assert!(server.shutdown()?.success());
    wait_process_gone(initial_pid)?;
    wait_process_gone(foreground_pid)?;
    assert!(process_identity_matches(detached_pid, detached_start));
    assert!(unrelated.0.try_wait()?.is_none());
    Ok(())
}

#[test]
fn simultaneous_stale_socket_claim_has_one_reachable_owner() -> TestResult {
    let dir = TestDir::new("stale-socket-claim")?;
    let attempts = if std::env::var_os("ORBIT_MEMCHECK").is_some() {
        1
    } else {
        25
    };

    for attempt in 0..attempts {
        let socket = dir.0.join(format!("orbit-{attempt}.sock"));
        let first_ready = dir.0.join(format!("first-{attempt}.ready"));
        let second_ready = dir.0.join(format!("second-{attempt}.ready"));
        let release = dir.0.join(format!("release-{attempt}"));
        drop(UnixListener::bind(&socket)?);
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;

        let mut first = Server(
            gated_server_command(&first_ready, &release)
                .arg(&socket)
                .arg("--")
                .arg("/bin/sh")
                .spawn()?,
        );
        let mut second = Server(
            gated_server_command(&second_ready, &release)
                .arg(&socket)
                .arg("--")
                .arg("/bin/sh")
                .spawn()?,
        );
        assert_eq!(wait_file_text(&first_ready)?, "ready");
        assert_eq!(wait_file_text(&second_ready)?, "ready");
        fs::write(&release, b"release")?;

        let deadline = Instant::now() + HANG;
        let timeout = format!("both stale-socket contenders remained alive on attempt {attempt}");
        let (loser_status, first_lost) = poll_until(deadline, || -> TestResult<_> {
            if let Some(status) = first.0.try_wait()? {
                return Ok(Break((status, true)));
            }
            if let Some(status) = second.0.try_wait()? {
                return Ok(Break((status, false)));
            }
            Ok(Continue(timeout.clone().into()))
        })?;
        let (loser, winner) = if first_lost {
            (&mut first, &mut second)
        } else {
            (&mut second, &mut first)
        };
        assert!(
            !loser_status.success(),
            "losing stale-socket contender succeeded"
        );
        let mut error = String::new();
        loser
            .0
            .stderr
            .take()
            .ok_or("losing stale-socket contender has no stderr")?
            .read_to_string(&mut error)?;
        assert!(
            error.contains("socket claim already in progress")
                || error.contains("server already listening"),
            "unexpected stale-socket loser error: {error:?}"
        );
        drop(Client::attach(&socket)?);
        terminate(winner)?;
        assert!(wait_bounded(winner)?.success());
        assert!(!socket.exists());
    }
    Ok(())
}

#[test]
fn signal_during_startup_removes_socket() -> TestResult {
    let dir = TestDir::new("startup-signal")?;
    let socket = dir.0.join("orbit.sock");
    let server = spawn_server(&socket)?;
    poll_file(&socket, Instant::now() + HANG, || {
        fs::symlink_metadata(&socket).map(Some)
    })?;

    assert!(server.shutdown()?.success());
    assert!(!socket.exists());
    Ok(())
}

#[test]
fn managed_run_survives_launcher_loss_and_has_one_replacement_owner() -> TestResult {
    let dir = TestDir::new("managed-owner")?;
    let socket = dir.0.join("orbit.sock");
    let mut record_path = socket.as_os_str().to_os_string();
    record_path.push(".record");
    let record_path = PathBuf::from(record_path);
    let orbit_pid_path = dir.0.join("orbit.pid");
    let pty_pid_path = dir.0.join("pty.pid");
    let work = dir.0.join("work");
    let done = dir.0.join("done");

    let mut orbit = server_command();
    orbit
        .arg(&socket)
        .args([
            "--management-v11",
            "terminal-1",
            "run-1",
            "component-1",
            "--",
            "/bin/sh",
            "-c",
            "printf '%s' \"$$\" > \"$ORBIT_PTY_PID.tmp\" && mv \"$ORBIT_PTY_PID.tmp\" \"$ORBIT_PTY_PID\"; \
             while [ ! -e \"$ORBIT_WORK\" ]; do sleep 0.01; done; \
             printf '\\033]2;survived\\033\\\\'; \
             printf survived > \"$ORBIT_DONE.tmp\" && mv \"$ORBIT_DONE.tmp\" \"$ORBIT_DONE\"; \
             while :; do sleep 1; done",
        ])
        .env("ORBIT_PTY_PID", &pty_pid_path)
        .env("ORBIT_WORK", &work)
        .env("ORBIT_DONE", &done);

    let mut launcher = Command::new("/bin/sh");
    launcher
        .arg("-c")
        .arg(
            "\"$@\" & orbit=$!; \
             printf '%s' \"$orbit\" > \"$ORBIT_PID.tmp\" && mv \"$ORBIT_PID.tmp\" \"$ORBIT_PID\"; \
             wait \"$orbit\"",
        )
        .arg("orbit-launcher")
        .arg(orbit.get_program())
        .args(orbit.get_args())
        .envs(
            orbit
                .get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .env("ORBIT_PID", &orbit_pid_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut launcher = launcher
        .spawn()
        .map_err(|error| io_context("spawn orbit launcher", Path::new("/bin/sh"), error))?;

    let orbit_pid = wait_file_text(&orbit_pid_path)?.parse::<u32>()?;
    let mut cleanup = ProcessCleanup(None);
    let identity = match wait_management_record(&record_path)? {
        ManagementRecord::Live(identity) => identity,
        record => return Err(format!("expected live management record, got {record:?}").into()),
    };
    assert_eq!(identity.process_id, orbit_pid);
    assert!(process_identity_matches(orbit_pid, identity.process_start));
    cleanup.0 = Some((orbit_pid, identity.process_start));
    drop(ProcessCleanup(Some((
        orbit_pid,
        identity.process_start + 1,
    ))));
    let pty_pid = wait_file_text(&pty_pid_path)?.parse::<u32>()?;
    #[cfg(target_os = "linux")]
    check_child_fds(pty_pid, &listener_socket_targets(orbit_pid, &dir.0, 2)?)?;

    let mut wrong_identity = identity.clone();
    wrong_identity.process_start += 1;
    let (response, rejected) = acquire_management(&record_path, &wrong_identity)?;
    assert!(matches!(
        response,
        ManagementServerMessage::Failure(ref failure)
            if failure.code == ManagementFailureCode::InvalidIdentity
    ));
    rejected.wait_eof("wait for rejected management connection EOF")?;

    let (response, mut initial_manager) = acquire_management(&record_path, &identity)?;
    assert_eq!(response, ManagementServerMessage::Lease(identity.clone()));
    allow_this_process(&mut initial_manager)?;
    let initial_revision = Client::attach(&socket)?.frame.revision;

    rustix::process::kill_process(Pid::from_child(&launcher), Signal::KILL)
        .map_err(|error| format!("kill launcher pid {}: {error}", launcher.id()))?;
    assert!(
        !launcher
            .wait()
            .map_err(|error| format!("wait for launcher pid {}: {error}", launcher.id()))?
            .success()
    );
    initial_manager.release()?;

    fs::write(&work, b"continue")
        .map_err(|error| io_context("write work release marker", &work, error))?;
    assert_eq!(wait_file_text(&done)?, "survived");

    let barrier = Arc::new(Barrier::new(3));
    let mut attempts = Vec::new();
    for _ in 0..2 {
        let barrier = Arc::clone(&barrier);
        let record_path = record_path.clone();
        let identity = identity.clone();
        attempts.push(thread::spawn(move || {
            barrier.wait();
            acquire_management(&record_path, &identity).map_err(|error| error.to_string())
        }));
    }
    barrier.wait();

    let mut winner = None;
    let mut busy = 0;
    for attempt in attempts {
        let (response, client) = attempt
            .join()
            .map_err(|_| "management race thread panicked")?
            .map_err(|error| format!("management race acquire failed: {error}"))?;
        match response {
            ManagementServerMessage::Lease(current) => {
                assert_eq!(current, identity);
                assert!(winner.replace(client).is_none(), "two leases were granted");
            }
            ManagementServerMessage::Busy => busy += 1,
            response => return Err(format!("unexpected lease-race response: {response:?}").into()),
        }
    }
    assert_eq!(busy, 1);
    let mut winner = winner.ok_or("management race produced no lease winner")?;
    assert_eq!(
        winner.request(&ManagementClientMessage::Status)?,
        ManagementServerMessage::Status(identity.clone())
    );

    allow_this_process(&mut winner)?;
    let mut presentation = Client::attach(&socket)?;
    presentation.wait_title("survived")?;
    assert!(presentation.frame.revision > initial_revision);
    assert_eq!(identity.process_id, orbit_pid);
    assert!(process_identity_matches(orbit_pid, identity.process_start));
    assert!(rustix::process::test_kill_process(positive_pid(pty_pid).unwrap()).is_ok());

    winner.send(&ManagementClientMessage::Stop)?;
    drop(winner);
    wait_process_gone(orbit_pid)?;
    let ManagementRecord::Tombstone(stopped) = wait_management_record(&record_path)? else {
        return Err("accepted stop did not publish a tombstone".into());
    };
    assert_eq!(stopped.identity, identity);
    assert_eq!(stopped.reason, TerminationReason::ExplicitStop);
    assert_eq!(stopped.outcome, ProcessOutcome::Signal(libc::SIGHUP));
    wait_process_gone(pty_pid)?;
    cleanup.disarm();
    assert!(!socket.exists());
    assert!(!identity.management.path.is_empty());
    assert!(!PathBuf::from(std::ffi::OsString::from_vec(identity.management.path)).exists());
    assert!(record_path.exists());
    Ok(())
}

#[test]
fn management_authority_negatives_fail_closed_without_stopping_session() -> TestResult {
    let dir = TestDir::new("management-deny")?;
    let socket = dir.0.join("orbit.sock");
    let mut record_path = socket.as_os_str().to_os_string();
    record_path.push(".record");
    let record_path = PathBuf::from(record_path);
    let natural_exit = dir.0.join("natural-exit");
    let server = Server(
        server_command()
            .arg(&socket)
            .args([
                "--management-v11",
                "terminal-1",
                "run-negative",
                "component-negative",
                "--",
                "/bin/sh",
                "-c",
                "while [ ! -e \"$ORBIT_NATURAL_EXIT\" ]; do sleep 0.01; done; exit 23",
            ])
            .env("ORBIT_NATURAL_EXIT", &natural_exit)
            .spawn()?,
    );
    let identity = match wait_management_record(&record_path)
        .map_err(|error| format!("initial management record: {error}"))?
    {
        ManagementRecord::Live(identity) => identity,
        record => return Err(format!("expected live management record, got {record:?}").into()),
    };
    let management_path = PathBuf::from(std::ffi::OsString::from_vec(
        identity.management.path.clone(),
    ));

    let silent = connect_bounded(&management_path, Instant::now() + Duration::from_secs(5))?;
    set_management_timeouts(&silent, &management_path, Duration::from_secs(5))?;
    wait_eof(silent, &management_path, "wait for silent peer EOF")?;
    let (response, lease) = acquire_management(&record_path, &identity)?;
    assert_eq!(response, ManagementServerMessage::Lease(identity.clone()));
    lease.release()?;

    let mut malformed = connect_bounded(&management_path, Instant::now() + HANG)?;
    set_management_timeouts(&malformed, &management_path, HANG)?;
    let mut oversized = [0; management::HEADER_BYTES];
    oversized[..4].copy_from_slice(b"ORBM");
    oversized[4..6].copy_from_slice(&management::VERSION.to_le_bytes());
    oversized[6] = 2;
    oversized[8..12].copy_from_slice(&(management::MAX_MESSAGE_BYTES as u32).to_le_bytes());
    malformed.write_all(&oversized)?;
    assert!(matches!(
        read_management_message(&mut malformed)?,
        ManagementServerMessage::Failure(ref failure)
            if failure.code == ManagementFailureCode::InvalidRequest
    ));
    wait_eof(malformed, &management_path, "wait for malformed peer EOF")?;

    fs::set_permissions(&record_path, fs::Permissions::from_mode(0o640))?;
    let (response, rejected) = acquire_management(&record_path, &identity)?;
    assert!(matches!(
        response,
        ManagementServerMessage::Failure(ref failure)
            if failure.code == ManagementFailureCode::InvalidIdentity
    ));
    rejected.wait_eof("wait for management record mode refusal EOF")?;
    fs::set_permissions(&record_path, fs::Permissions::from_mode(0o600))?;

    let (response, lease) = acquire_management(&record_path, &identity)?;
    assert_eq!(response, ManagementServerMessage::Lease(identity.clone()));
    lease.release()?;

    fs::remove_file(&socket)?;
    let replacement = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    let (response, rejected) = acquire_management(&record_path, &identity)?;
    assert!(matches!(
        response,
        ManagementServerMessage::Failure(ref failure)
            if failure.code == ManagementFailureCode::InvalidIdentity
    ));
    rejected.wait_eof("wait for replacement endpoint refusal EOF")?;

    fs::write(&natural_exit, b"exit")?;
    assert_eq!(server.wait()?.code(), Some(23));
    assert!(socket.exists(), "replacement endpoint was removed");
    assert!(!management_path.exists());
    let ManagementRecord::Tombstone(tombstone) = wait_management_record(&record_path)
        .map_err(|error| format!("terminal management record: {error}"))?
    else {
        return Err("natural exit did not publish a tombstone".into());
    };
    assert_eq!(tombstone.reason, TerminationReason::NaturalExit);
    assert_eq!(tombstone.outcome, ProcessOutcome::ExitCode(23));
    drop(replacement);
    Ok(())
}

fn pty_window_size(terminal: &Path) -> TestResult<[u16; 4]> {
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOCTTY)
        .open(terminal)?;
    let size = rustix::termios::tcgetwinsize(&opened)?;
    Ok([size.ws_row, size.ws_col, size.ws_xpixel, size.ws_ypixel])
}

fn spawn_deccolm(
    name: &str,
    cols: u16,
    rows: u16,
    body: &str,
) -> TestResult<(TestDir, Server, Client, PathBuf)> {
    let dir = TestDir::new(name)?;
    let socket = dir.0.join("orbit.sock");
    let script =
        format!("stty -echo; tty > \"$1/tty\"; printf '\\033]0;READY\\007'; {body}; exit 7");
    let server = Server(
        server_command()
            .arg(&socket)
            .args(["--", "/bin/sh", "-c", &script, "sh"])
            .arg(&dir.0)
            .spawn()?,
    );
    let mut client = Client::attach(&socket)?;
    client.wait_title("READY")?;
    assert_eq!(client.dims(), (80, 24));
    let tty = PathBuf::from(fs::read_to_string(dir.0.join("tty"))?.trim_end());
    client.request_frame(&ClientMessage::Resize(SurfaceSize {
        cols,
        rows,
        screen_width: u32::from(cols) * 10,
        screen_height: u32::from(rows) * 18,
        cell_width: 10,
        cell_height: 18,
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    }))?;
    assert_eq!(client.dims(), (cols, rows));
    assert_eq!(pty_window_size(&tty)?, [rows, cols, cols * 10, rows * 18]);
    Ok((dir, server, client, tty))
}

fn finish_deccolm(mut client: Client, server: Server) -> TestResult {
    client.enter()?;
    let deadline = Instant::now() + HANG;
    loop {
        match read_message_by(deadline, &mut client.reader)? {
            ServerMessage::Exited { code: 7 } => break,
            ServerMessage::Frame(frame) => client.frame = *frame,
            other => return Err(format!("unexpected exit message: {other:?}").into()),
        }
    }
    drop(client);
    assert_eq!(server.wait()?.code(), Some(7));
    Ok(())
}

#[test]
fn deccolm_past_max_cells_keeps_orbit_alive() -> TestResult {
    let (_dir, mut server, mut client, tty) = spawn_deccolm(
        "deccolm-max-cells",
        50,
        800,
        "IFS= read -r _; printf '\\033[?40h\\033[?3h\\033]0;SWITCHED\\007'; IFS= read -r _",
    )?;
    assert!(server.0.try_wait()?.is_none());

    client.enter()?;
    client.wait_title("SWITCHED")?;
    assert!(server.0.try_wait()?.is_none());
    assert_eq!(client.dims(), (125, 800));
    assert_eq!(pty_window_size(&tty)?, [800, 50, 500, 14_400]);
    finish_deccolm(client, server)
}

#[test]
fn deccolm_narrow_click_does_not_fail_with_terminal_error() -> TestResult {
    let (dir, server, mut client, tty) = spawn_deccolm(
        "deccolm-pointer",
        100,
        24,
        "IFS= read -r _; printf '\\033[?40h\\033[?3lhello world\\033]0;SWITCHED80\\007'; \
         IFS= read -r _; printf '\\033[?40h\\033[?3h\\033[1;106Hwide\\033]0;SWITCHED132\\007'; \
         IFS= read -r _; stty -icanon min 1 time 0; printf '\\033[?1000h\\033[?1006h\\033]0;MOUSE132\\007'; \
         dd bs=1 count=11 of=\"$1/mouse\" 2>/dev/null; stty icanon; printf '\\033]0;MOUSE_READ\\007'; \
         IFS= read -r _",
    )?;
    let press = |client: &mut Client, x, time_ns| {
        client.select(SelectionAction::Begin {
            frame_revision: client.frame.revision,
            position: SelectionPosition { x, y: 9.0 },
            time_ns,
            modifiers: Modifiers::empty(),
        })
    };
    let double_click = |client: &mut Client, x, time_ns: u64, expected: &str| -> TestResult {
        let finish = SelectionAction::Finish {
            position: SelectionPosition { x, y: 9.0 },
            modifiers: Modifiers::empty(),
        };
        for (dt, copied) in [(0, false), (100_000_000, true)] {
            press(client, x, time_ns + dt)?;
            client.finish_selection(finish, copied)?;
        }
        assert_eq!(client.copy()?, Ok(expected.into()));
        Ok(())
    };
    press(&mut client, 855.0, 1_000_000_000)?;
    client.select(SelectionAction::Cancel)?;

    client.enter()?;
    client.wait_title("SWITCHED80")?;
    assert_eq!(client.dims(), (80, 24));
    assert_eq!(pty_window_size(&tty)?, [24, 100, 1000, 432]);

    let err = press(&mut client, 855.0, 2_000_000_000).unwrap_err();
    assert!(err.to_string().contains("code: InvalidInput"), "{err}");
    double_click(&mut client, 5.0, 3_000_000_000, "hello")?;

    client.enter()?;
    client.wait_title("SWITCHED132")?;
    assert_eq!(client.dims(), (132, 24));
    assert_eq!(pty_window_size(&tty)?, [24, 100, 1000, 432]);
    double_click(&mut client, 1055.0, 4_000_000_000, "wide")?;

    client.enter()?;
    client.wait_title("MOUSE132")?;
    client.request(&ClientMessage::Mouse(session::MouseEvent {
        action: session::MouseAction::Press,
        button: Some(session::MouseButton::Left),
        modifiers: Modifiers::empty(),
        x: 1055.0,
        y: 9.0,
    }))?;
    client.wait_title("MOUSE_READ")?;
    assert_eq!(fs::read(dir.0.join("mouse"))?, b"\x1b[<0;106;1M");
    finish_deccolm(client, server)
}
