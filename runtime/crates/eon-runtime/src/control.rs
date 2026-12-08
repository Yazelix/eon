use super::{
    diagnostics::DiagnosticLog,
    subscriptions::Subscriber,
    supervisor::{LaunchMode, effective_uid, request_id, validate_private_directory},
    workspace,
};
use eon_process::socket::{self, StaleSocketError, bound_io, connect_unix_stream};
pub(super) use eon_process::socket::{
    SocketIdentity, StreamSocketProbe, probe_stream_socket, socket_identity_from,
};
use eon_workspace_protocol::stop;
use eon_workspace_protocol::v53::{
    Action, Error as ProtocolError, Failure, HEADER_BYTES, LifecycleResponse, MAX_DETAIL_BYTES,
    Request, Response, Runtime, SendTarget, VERSION, WorkspaceAction, declared_message_len,
    declared_response_len, decode_lifecycle_response, decode_request, decode_response,
    encode_lifecycle_response, encode_request, encode_response,
};
use orbit_protocol::management::{terminal_number, valid_run_id};
use rustix::event::{PollFd, PollFlags};
use std::{
    collections::VecDeque,
    fs,
    io::{ErrorKind, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) use eon_workspace_protocol::{CONTROL_TIMEOUT, STOP_TIMEOUT};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// How long one client's request read or reply write stall may last.
pub(super) const CLIENT_IO_TIMEOUT: Duration = Duration::from_millis(250);
/// Overall budget to drain one reply before dropping the client; non-shutdown
/// replies on the control listener drain incrementally in the poll loop so
/// slow readers do not stall other clients.
pub(super) const REPLY_DEADLINE: Duration = Duration::from_secs(2);
/// Fixed protocol limits published in EON-C11: cap queued replies per client
/// (`EON_TERMINAL` or peer PID) and across all clients.
const MAX_CLIENT_REPLIES: usize = 16;
const MAX_CLIENT_BYTES: usize = 16 * 1024 * 1024;
const MAX_PENDING_REPLIES: usize = 64;
const MAX_PENDING_BYTES: usize = 64 * 1024 * 1024;
/// Internal write-quantum bounds (Rule 6: fixed scheduling constants).
const REPLY_WRITE_CHUNK: usize = 64 * 1024;
const TURN_WRITE_BUDGET: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EndpointFailureKind {
    Starting,
    Dead,
    Incompatible,
    InvalidAction,
    Unreachable,
    /// This process may not connect, so nothing is known about the window.
    Denied,
    Corrupt,
}

#[derive(Debug)]
pub(super) struct EndpointFailure {
    pub(super) kind: EndpointFailureKind,
    pub(super) detail: String,
    /// The EONW version an incompatible supervisor reported, when it did.
    pub(super) protocol: Option<u16>,
    /// Whether the whole request was written before the failure, so the
    /// supervisor may have carried it out.
    pub(super) dispatched: bool,
}

impl EndpointFailure {
    pub(super) fn new(kind: EndpointFailureKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
            protocol: None,
            dispatched: false,
        }
    }

    fn incompatible(protocol: u16, detail: String) -> Self {
        Self {
            protocol: Some(protocol),
            ..Self::new(EndpointFailureKind::Incompatible, detail)
        }
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "snapshot payloads are already heap-owned"
)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) enum ControlResponse {
    Workspace(Response),
    Lifecycle(LifecycleResponse),
}

/// What a control client sent: the Reserved Stop of a generation, or a
/// versioned request.
#[derive(Debug, PartialEq)]
pub(super) enum Incoming {
    Stop(String),
    Request(Request),
}

/// What the supervisor does with a request: reply and close the connection,
/// shutting down after a stopping reply, or keep the connection for an
/// event subscription (EON-C39).
#[expect(
    clippy::large_enum_variant,
    reason = "the supervisor sends the reply by value"
)]
pub(super) enum Dispatched {
    Reply(ControlResponse, bool),
    /// The answer to a Reserved Stop, in its own framing.
    Stop(stop::Reply, bool),
    Subscribe(Box<Subscriber>),
    Deferred,
}

impl From<(ControlResponse, bool)> for Dispatched {
    fn from((response, shutdown): (ControlResponse, bool)) -> Self {
        Self::Reply(response, shutdown)
    }
}

/// A stopping client's reply, held until the listener is dropped.
pub(super) struct ShutdownReply(UnixStream, Option<Vec<u8>>);

impl ShutdownReply {
    pub(super) fn finish<L>(listeners: L, reply: Option<Self>) {
        drop(listeners);
        let Some(mut reply) = reply else {
            return;
        };
        if let Some(encoded) = &reply.1 {
            super::diagnostics::bench_trace("reply_begin", encoded.len());
            write_reply(&mut reply.0, encoded, Instant::now() + REPLY_DEADLINE);
        }
        super::diagnostics::bench_trace("reply_end", "");
    }
}

/// A served control client.
pub(super) enum Accepted {
    /// No client was waiting.
    None,
    /// No descriptor or buffer was available; log once and back off.
    Exhausted(String),
    Replied,
    Shutdown(ShutdownReply),
    /// The subscriber's connection, now its own.
    Subscribed(UnixStream, Box<Subscriber>),
    Deferred(UnixStream),
}

#[cfg(test)]
impl Accepted {
    pub(super) fn finish_shutdown(self) -> bool {
        let Self::Shutdown(reply) = self else {
            return false;
        };
        ShutdownReply::finish((), Some(reply));
        true
    }
}

pub(super) fn send_action(
    socket: &Path,
    action: Action,
) -> Result<ControlResponse, EndpointFailure> {
    send_action_from(Ok(socket), None, action)
}

/// Sends an action on behalf of the calling terminal `caller`, if any. The
/// action is validated before the endpoint, which may already be known missing.
pub(super) fn send_action_from(
    socket: Result<&Path, EndpointFailure>,
    caller: Option<String>,
    action: Action,
) -> Result<ControlResponse, EndpointFailure> {
    let action = prepare_action(caller, action)?;
    send_prepared_action(connect_control(socket?)?, action, None)
}

pub(super) fn validate_action(
    caller: Option<String>,
    action: Action,
) -> Result<(), EndpointFailure> {
    prepare_action(caller, action).map(|_| ())
}

/// Read-only discovery shares one deadline across connection, framing and decoding.
pub(super) fn send_action_from_until(
    socket: &Path,
    caller: Option<String>,
    action: Action,
    deadline: Instant,
) -> Result<ControlResponse, EndpointFailure> {
    let action = prepare_action(caller, action)?;
    time_left(deadline)?;
    let stream = connect_control(socket)?;
    send_prepared_action(stream, action, Some(deadline))
}

pub(super) fn missing_endpoint(socket: &Path) -> EndpointFailure {
    EndpointFailure::new(
        EndpointFailureKind::Dead,
        format!("endpoint {} is missing", socket.display()),
    )
}

pub(super) fn connect_control(socket: &Path) -> Result<UnixStream, EndpointFailure> {
    let metadata = match fs::symlink_metadata(socket) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(missing_endpoint(socket));
        }
        Err(error) => {
            return Err(EndpointFailure::new(
                EndpointFailureKind::Corrupt,
                format!("cannot inspect endpoint {}: {error}", socket.display()),
            ));
        }
    };
    if !crate::private_file::owned(&metadata, crate::private_file::Kind::Socket) {
        return Err(EndpointFailure::new(
            EndpointFailureKind::Corrupt,
            format!(
                "endpoint {} must be an owned mode-0600 Unix socket",
                socket.display()
            ),
        ));
    }

    let stream = connect_unix_stream(socket).map_err(|error| connect_failure(socket, &error))?;
    bound_io(&stream, stream.set_read_timeout(Some(CONTROL_TIMEOUT)))
        .and_then(|()| bound_io(&stream, stream.set_write_timeout(Some(CONTROL_TIMEOUT))))
        .map_err(|error| {
            EndpointFailure::new(
                EndpointFailureKind::Corrupt,
                format!("cannot configure supervisor connection: {error}"),
            )
        })?;
    // Darwin AF_UNIX defaults to 8 KiB; size to TURN_WRITE_BUDGET for large replies.
    let _ = rustix::net::sockopt::set_socket_recv_buffer_size(&stream, TURN_WRITE_BUDGET);
    Ok(stream)
}

pub(super) fn connect_failure(socket: &Path, error: &std::io::Error) -> EndpointFailure {
    let kind = match error.kind() {
        std::io::ErrorKind::NotFound => EndpointFailureKind::Dead,
        std::io::ErrorKind::TimedOut => EndpointFailureKind::Unreachable,
        std::io::ErrorKind::PermissionDenied => EndpointFailureKind::Denied,
        // A live stream socket that fails a connect is starting (before
        // listen(2)) or busy (a full accept queue: macOS refuses, Linux
        // fails fast with TimedOut).
        _ if matches!(
            probe_stream_socket(socket),
            Ok(StreamSocketProbe::LiveStream)
        ) =>
        {
            EndpointFailureKind::Unreachable
        }
        std::io::ErrorKind::ConnectionRefused => EndpointFailureKind::Dead,
        _ => EndpointFailureKind::Corrupt,
    };
    let path = socket.display();
    let detail = match kind {
        EndpointFailureKind::Denied => format!(
            "this process may not open the Eon socket at {path}. A sandbox probably blocks it. \
             The window may still be running. This request was not sent."
        ),
        _ => format!("cannot connect to supervisor at {path}: {error}"),
    };
    EndpointFailure::new(kind, detail)
}

/// What to do next. None after a denied connect: no other `eon` may connect either.
pub(super) fn advice(kind: EndpointFailureKind, outside: bool) -> &'static str {
    match kind {
        EndpointFailureKind::Denied => "",
        _ if outside => "; run `eon window ls` to inspect running windows",
        _ => "; use the terminal's own `eon` from its PATH",
    }
}

pub(super) fn send_action_on(
    stream: UnixStream,
    caller: Option<String>,
    action: Action,
) -> Result<ControlResponse, EndpointFailure> {
    send_prepared_action(stream, prepare_action(caller, action)?, None)
}

fn is_lifecycle(action: &Action) -> bool {
    matches!(
        action,
        Action::Workspace(
            WorkspaceAction::InspectRuntime
                | WorkspaceAction::InspectPresentation
                | WorkspaceAction::Present { .. }
                | WorkspaceAction::ReloadPresentation { .. }
        )
    )
}

fn prepare_action(
    caller: Option<String>,
    action: Action,
) -> Result<(bool, Vec<u8>, Duration), EndpointFailure> {
    let timeout = if matches!(
        action,
        Action::Workspace(WorkspaceAction::ReloadPresentation { .. })
    ) {
        // Candidate, previous and own-build admission, plus bounded child teardown.
        eon_workspace_protocol::PRESENTATION_ADMISSION_TIMEOUT
            .saturating_mul(3)
            .saturating_add(eon_workspace_protocol::SESSION_CLEANUP_TIMEOUT.saturating_mul(4))
            .saturating_add(Duration::from_secs(1))
    } else {
        CONTROL_TIMEOUT
    };
    let lifecycle = is_lifecycle(&action);
    let request = encode_request(&Request {
        id: request_id(),
        caller,
        action,
    })
    .map_err(|error| {
        EndpointFailure::new(
            EndpointFailureKind::InvalidAction,
            format!("cannot encode Eon action: {error}"),
        )
    })?;
    Ok((lifecycle, request, timeout))
}

fn send_prepared_action(
    mut stream: UnixStream,
    (lifecycle, request, timeout): (bool, Vec<u8>, Duration),
    deadline: Option<Instant>,
) -> Result<ControlResponse, EndpointFailure> {
    let deadline = deadline.unwrap_or_else(|| Instant::now() + timeout);
    write_until(&mut stream, &request, deadline)?;
    // A supervisor carries out only a whole frame, so a failure from here on
    // may follow the request's effect: a reply in another version does not
    // say the request was refused.
    read_response(stream, lifecycle, deadline, Instant::now).map_err(|mut error| {
        error.dispatched = true;
        error
    })
}

fn read_response(
    mut source: impl Source,
    lifecycle: bool,
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
) -> Result<ControlResponse, EndpointFailure> {
    let mut response = vec![0; HEADER_BYTES];
    read_exact_before(&mut source, &mut response, deadline, &mut now)
        .map_err(|error| io_endpoint_failure(error, "cannot read Eon action result"))?;
    let length = declared_response_len(&response).map_err(protocol_endpoint_failure)?;
    response.resize(length, 0);
    let header_at = now();
    let deadline = deadline.min(header_at + REPLY_DEADLINE);
    let (mut stalled, mut idle) = (false, Duration::ZERO);
    let body = &mut response[HEADER_BYTES..];
    read_timed(&mut source, body, deadline, header_at, now, |gap| {
        stalled |= gap >= CLIENT_IO_TIMEOUT;
        idle += gap;
    })
    .map_err(|err| {
        let k = err.kind();
        let eof = matches!(k, ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset);
        let late = stalled || idle >= REPLY_DEADLINE - CLIENT_IO_TIMEOUT;
        if k == ErrorKind::TimedOut || (eof && late) {
            EndpointFailure::new(EndpointFailureKind::Unreachable, "reply timed out")
        } else {
            io_endpoint_failure(err, "cannot read Eon action result")
        }
    })?;
    if lifecycle {
        decode_lifecycle_response(&response).map(ControlResponse::Lifecycle)
    } else {
        decode_response(&response).map(ControlResponse::Workspace)
    }
    .map_err(protocol_endpoint_failure)
}

/// Sends the Reserved Stop of `generation` on `stream` (EON-C11). The reply's
/// first six bytes say whether its supervisor answered it.
pub(super) fn send_stop_on(
    stream: UnixStream,
    generation: &str,
) -> Result<stop::Reply, EndpointFailure> {
    send_stop_until(stream, generation, Instant::now() + STOP_TIMEOUT)
}

fn send_stop_until(
    mut stream: UnixStream,
    generation: &str,
    deadline: Instant,
) -> Result<stop::Reply, EndpointFailure> {
    let request = stop::encode_request(generation).map_err(|error| {
        EndpointFailure::new(
            EndpointFailureKind::InvalidAction,
            format!("cannot encode Eon Stop: {error}"),
        )
    })?;
    write_until(&mut stream, &request, deadline)?;
    #[cfg(test)]
    record_stop_frame(&request);
    let mut reply = vec![0; stop::HEADER_BYTES];
    read_until(&mut stream, &mut reply, deadline)?;
    let invalid = |error: stop::Error| {
        EndpointFailure::new(
            EndpointFailureKind::Corrupt,
            format!("invalid Stop reply: {error}"),
        )
    };
    match stop::version(&reply) {
        Some(_) if stop::is_reserved(&reply) => {}
        Some(version) => {
            return Err(EndpointFailure::new(
                EndpointFailureKind::Corrupt,
                format!(
                    "supervisor of EONW {version} answered the reserved Stop in its \
                     versioned framing"
                ),
            ));
        }
        None => {
            return Err(EndpointFailure::new(
                EndpointFailureKind::Corrupt,
                "supervisor's Stop reply is not an EONW message",
            ));
        }
    }
    let length = stop::reply_len(&reply).map_err(invalid)?;
    reply.resize(length, 0);
    read_until(&mut stream, &mut reply[stop::HEADER_BYTES..], deadline)?;
    #[cfg(test)]
    record_stop_frame(&reply);
    stop::decode_reply(&reply).map_err(invalid)
}

#[cfg(test)]
fn record_stop_frame(bytes: &[u8]) {
    if let Some(path) = std::env::var_os("EON_TEST_STOP_WIRE_TRACE") {
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
    }
}

fn write_until(
    stream: &mut UnixStream,
    mut bytes: &[u8],
    deadline: Instant,
) -> Result<(), EndpointFailure> {
    while !bytes.is_empty() {
        bound_io(stream, stream.set_write_timeout(Some(time_left(deadline)?)))
            .map_err(|error| io_endpoint_failure(error, "cannot bound Eon action"))?;
        match stream.write(bytes) {
            Ok(0) => {
                return Err(io_endpoint_failure(
                    std::io::ErrorKind::WriteZero.into(),
                    "cannot send Eon action",
                ));
            }
            Ok(written) => bytes = &bytes[written..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(io_endpoint_failure(error, "cannot send Eon action")),
        }
    }
    Ok(())
}

fn read_until(
    source: &mut impl Source,
    bytes: &mut [u8],
    deadline: Instant,
) -> Result<(), EndpointFailure> {
    read_exact_before(source, bytes, deadline, Instant::now)
        .map_err(|error| io_endpoint_failure(error, "cannot read Eon action result"))
}

fn time_left(deadline: Instant) -> Result<Duration, EndpointFailure> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| {
            EndpointFailure::new(
                EndpointFailureKind::Unreachable,
                "supervisor inspection deadline exceeded",
            )
        })
}

fn io_endpoint_failure(error: std::io::Error, context: &str) -> EndpointFailure {
    let kind = if matches!(
        error.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ) {
        EndpointFailureKind::Unreachable
    } else {
        EndpointFailureKind::Corrupt
    };
    EndpointFailure::new(kind, format!("{context}: {error}"))
}

fn protocol_endpoint_failure(error: ProtocolError) -> EndpointFailure {
    match error {
        ProtocolError::UnsupportedVersion { version } => EndpointFailure::incompatible(
            version,
            format!(
                "supervisor uses EONW {version}, this Eon uses EONW {VERSION}; the Eon \
                 build that started it can attach it, and this Eon sends it the Reserved Stop"
            ),
        ),
        _ => EndpointFailure::new(
            EndpointFailureKind::Corrupt,
            format!("invalid EONW response: {error}"),
        ),
    }
}

fn runtime_response(response: ControlResponse) -> Result<Runtime, EndpointFailure> {
    match response {
        ControlResponse::Lifecycle(LifecycleResponse::Runtime(runtime)) => Ok(runtime),
        ControlResponse::Lifecycle(LifecycleResponse::Failure(failure))
            if matches!(
                failure.code.as_str(),
                "unsupported-version" | "malformed-action"
            ) =>
        {
            Err(EndpointFailure::new(
                EndpointFailureKind::Incompatible,
                format!(
                    "supervisor does not support generation inspection: {}",
                    failure.detail
                ),
            ))
        }
        ControlResponse::Lifecycle(LifecycleResponse::Failure(failure)) => {
            Err(EndpointFailure::new(
                EndpointFailureKind::Corrupt,
                format!(
                    "supervisor rejected generation inspection: {}",
                    failure.detail
                ),
            ))
        }
        _ => Err(EndpointFailure::new(
            EndpointFailureKind::Corrupt,
            "supervisor returned the wrong EONW result for generation inspection",
        )),
    }
}

pub(super) fn probe_generation_runtime(socket: &Path) -> Result<Runtime, EndpointFailure> {
    validated_runtime(probe_presentable_runtime(socket)?)
}

/// Inspects one generation for `caller`, the terminal running the command,
/// which its busy terminals then leave out (EON-C11).
pub(super) fn probe_generation_runtime_from(
    socket: &Path,
    caller: Option<String>,
) -> Result<Runtime, EndpointFailure> {
    validated_runtime(runtime_response(send_action_from(
        Ok(socket),
        caller,
        Action::Workspace(WorkspaceAction::InspectRuntime),
    )?)?)
}

pub(super) fn probe_generation_runtime_until(
    socket: &Path,
    deadline: Instant,
) -> Result<Runtime, EndpointFailure> {
    validated_runtime(runtime_response(send_action_from_until(
        socket,
        None,
        Action::Workspace(WorkspaceAction::InspectRuntime),
        deadline,
    )?)?)
}

fn validated_runtime(runtime: Runtime) -> Result<Runtime, EndpointFailure> {
    if runtime.workspace_protocol != VERSION {
        return Err(EndpointFailure::incompatible(
            runtime.workspace_protocol,
            format!(
                "supervisor reports EONW {}, current Eon requires EONW {}",
                runtime.workspace_protocol, VERSION
            ),
        ));
    }
    Ok(runtime)
}

pub(super) fn probe_presentable_runtime(socket: &Path) -> Result<Runtime, EndpointFailure> {
    runtime_response(send_action(
        socket,
        Action::Workspace(WorkspaceAction::InspectPresentation),
    )?)
}

pub(super) fn probe_launch_mode(socket: &Path) -> Result<LaunchMode, EndpointFailure> {
    match send_action(socket, Action::Workspace(WorkspaceAction::Inspect))? {
        ControlResponse::Workspace(Response::Snapshot(_)) => Ok(LaunchMode::Workspace),
        ControlResponse::Workspace(Response::Failure(failure))
            if failure.code == "session-unavailable" =>
        {
            Ok(LaunchMode::Terminal)
        }
        ControlResponse::Workspace(Response::Failure(failure)) => Err(EndpointFailure::new(
            if failure.code == "unsupported-version" {
                EndpointFailureKind::Incompatible
            } else {
                EndpointFailureKind::Corrupt
            },
            format!(
                "supervisor rejected launch-mode inspection: {}",
                failure.detail
            ),
        )),
        ControlResponse::Workspace(
            Response::Ended(_)
            | Response::Confirm(_)
            | Response::Text(_)
            | Response::Sent(_)
            | Response::History(_)
            | Response::Editing(_),
        )
        | ControlResponse::Lifecycle(_) => Err(EndpointFailure::new(
            EndpointFailureKind::Corrupt,
            "supervisor returned the wrong EONW result for launch-mode inspection",
        )),
    }
}

/// Under the lifecycle lock, reclaim only an owned socket with no live peer.
pub(super) fn remove_stale_socket(path: &Path, what: &str) -> Result<(), String> {
    socket::remove_stale_socket(path, effective_uid(), None)
        .map_err(|error| stale_socket_error(path, Some(what), error))
}

pub(super) fn remove_stale_editor_socket(path: &Path) -> Result<(), String> {
    remove_stale_editor_socket_with(path, validate_private_directory)
}

fn remove_stale_editor_socket_with(
    path: &Path,
    validate_parent: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(stale_socket_error(path, None, StaleSocketError::Inspect(e))),
    };
    validate_parent(path.parent().expect("Editor socket has a parent"))?;
    reclaim_observed(path, &meta, None)
}

fn reclaim_observed(path: &Path, meta: &fs::Metadata, what: Option<&str>) -> Result<(), String> {
    socket::remove_stale_socket_observed(path, meta, effective_uid(), None)
        .map_err(|error| stale_socket_error(path, what, error))
}

fn stale_socket_error(path: &Path, what: Option<&str>, error: StaleSocketError) -> String {
    use StaleSocketError as E;
    let shown = path.display();
    match what {
        None => {
            let detail = match error {
                E::NotOwnedSocket => "expected an owned socket".into(),
                E::LiveStream => "the socket may still be listening".into(),
                E::LiveDatagram => "the path is a Unix datagram socket".into(),
                E::Changed => "the socket changed before cleanup".into(),
                E::Inspect(e) | E::Probe(e) | E::Remove(e) => e.to_string(),
            };
            format!("cannot remove Editor socket {shown}: {detail}")
        }
        Some(what) => match error {
            E::Inspect(e) => format!("cannot inspect {what} path {shown}: {e}"),
            E::NotOwnedSocket => format!("{what} path {shown} must be an owned Unix socket"),
            E::LiveStream => format!("an Eon supervisor is already active at {shown}"),
            E::LiveDatagram => format!("{what} path {shown} is a Unix datagram socket"),
            E::Probe(e) => format!("cannot inspect {what} socket {shown}: {e}"),
            E::Changed => format!(
                "cannot remove stale {what} socket {shown}: {shown} changed before publication or cleanup"
            ),
            E::Remove(e) => format!("cannot remove stale {what} socket {shown}: {e}"),
        },
    }
}

/// A private Unix listener at `path`: it refuses a live owner, replaces only
/// an owned dead socket, binds mode 0600 and nonblocking, and on drop removes
/// the socket only while it is still the one it bound. `eon.sock` and
/// `update.sock` share these steps.
pub(super) struct PrivateListener {
    listener: UnixListener,
    path: PathBuf,
    identity: (u64, u64),
    cleanup: bool,
}

impl PrivateListener {
    /// `what` names the socket in errors, such as "Eon control".
    pub(super) fn bind(path: &Path, what: &str) -> Result<Self, String> {
        if !crate::platform::socket_path_fits(path) {
            return Err(format!(
                "{what} socket path {} exceeds this platform's socket path limit",
                path.display()
            ));
        }
        remove_stale_socket(path, what)?;
        let listener = UnixListener::bind(path)
            .map_err(|error| format!("cannot bind {what} socket {}: {error}", path.display()))?;
        let identity = socket_identity(path)?
            .ok_or_else(|| format!("{what} socket {} disappeared", path.display()))?;
        let private = Self {
            listener,
            path: path.into(),
            identity: (identity.0, identity.1),
            cleanup: true,
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("cannot protect {what} socket {}: {error}", path.display()))?;
        private
            .listener
            .set_nonblocking(true)
            .map_err(|error| format!("cannot configure {what} socket: {error}"))?;
        Ok(private)
    }

    pub(super) fn inherited(listener: UnixListener, path: PathBuf, identity: (u64, u64)) -> Self {
        Self {
            listener,
            path,
            identity,
            cleanup: false,
        }
    }

    pub(super) fn enable_cleanup(&mut self) {
        self.cleanup = true;
    }

    pub(super) fn identity(&self) -> (u64, u64) {
        self.identity
    }

    /// Where the listener is bound.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn listener(&self) -> &UnixListener {
        &self.listener
    }
}

impl Drop for PrivateListener {
    fn drop(&mut self) {
        if self.cleanup {
            let _ = socket::unlink_owned_socket(&self.path, &mut Some(self.identity));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ClientKey {
    Caller(String),
    Peer(libc::pid_t),
    Unknown,
}

struct PendingReply {
    stream: UnixStream,
    client: ClientKey,
    bytes: Vec<u8>,
    written: usize,
    progress: Instant,
    deadline: Instant,
}

#[derive(Clone, Default)]
pub(super) struct PendingReplies(Arc<Mutex<VecDeque<PendingReply>>>);

impl PendingReplies {
    pub(super) fn flush_len(&self) -> usize {
        let mut queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
        flush_queue(&mut queue);
        queue.len()
    }

    pub(super) fn admit_client(&self, client: Client) -> Option<Client> {
        if let Ok(Incoming::Request(req)) = &client.incoming
            && self.is_saturated(&client.key())
        {
            send_overloaded(client.stream, is_lifecycle(&req.action), Instant::now());
            return None;
        }
        Some(client)
    }

    fn is_saturated(&self, key: &ClientKey) -> bool {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        flush_queue(&mut q);
        let (mut bytes, mut cn, mut cb) = (0usize, 0usize, 0usize);
        for e in q.iter() {
            bytes = bytes.saturating_add(e.bytes.len());
            if &e.client == key {
                (cn, cb) = (cn + 1, cb.saturating_add(e.bytes.len()));
            }
        }
        q.len() >= MAX_PENDING_REPLIES
            || bytes >= MAX_PENDING_BYTES
            || cn >= MAX_CLIENT_REPLIES
            || cb >= MAX_CLIENT_BYTES
    }

    fn send(&self, mut stream: UnixStream, client: ClientKey, bytes: Vec<u8>, now: Instant) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        // Darwin AF_UNIX defaults to 8 KiB (PIPSIZ); raise for replies exceeding it.
        if bytes.len() > 8 * 1024 {
            let _ = rustix::net::sockopt::set_socket_send_buffer_size(&stream, TURN_WRITE_BUDGET);
        }
        let deadline = now + REPLY_DEADLINE;
        if let Some(written) = write_step(&mut stream, &bytes, now, deadline)
            && written < bytes.len()
        {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(PendingReply {
                    stream,
                    client,
                    bytes,
                    written,
                    progress: now,
                    deadline,
                });
        }
    }

    /// Polls `listener` (`POLLIN`) and queued replies (`POLLOUT`) until `until`.
    /// Returns `Ok(true)` immediately on listener readiness, else `Ok(false)`.
    pub(super) fn wait(
        &self,
        listener: Option<&UnixListener>,
        until: Instant,
    ) -> Result<bool, rustix::io::Errno> {
        loop {
            let now = Instant::now();
            let left = until.saturating_duration_since(now);
            if left.is_zero() {
                return Ok(false);
            }
            let mut queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if listener.is_none() && queue.is_empty() {
                return Ok(false);
            }
            let wait = queue
                .iter()
                .map(|r| r.deadline.min(r.progress + CLIENT_IO_TIMEOUT))
                .min()
                .map_or(left, |t| t.saturating_duration_since(now).min(left));
            let mut fds: Vec<_> = listener
                .map(|l| PollFd::new(l, PollFlags::IN))
                .into_iter()
                .chain(queue.iter().map(|e| PollFd::new(&e.stream, PollFlags::OUT)))
                .collect();
            let polled = rustix::event::poll(&mut fds, Some(&poll_timeout(wait)))?;
            if listener.is_some() && !fds[0].revents().is_empty() {
                return Ok(true);
            }
            if !queue.is_empty() {
                flush_queue(&mut queue);
            } else if polled == 0 {
                return Ok(false);
            }
        }
    }

    /// Drains queued replies up to `REPLY_DEADLINE`.
    pub(super) fn drain(&self) {
        let until = Instant::now() + REPLY_DEADLINE;
        while self.flush_len() > 0 && Instant::now() < until {
            if matches!(self.wait(None, until), Err(e) if e != rustix::io::Errno::INTR) {
                break;
            }
        }
    }
}

fn flush_queue(queue: &mut VecDeque<PendingReply>) {
    flush_queue_with(queue, Instant::now);
}

fn flush_queue_with(queue: &mut VecDeque<PendingReply>, mut now_fn: impl FnMut() -> Instant) {
    let mut budget = TURN_WRITE_BUDGET;
    let mut blocked = VecDeque::new();
    while budget > 0 {
        let Some(mut reply) = queue.pop_front() else {
            break;
        };
        let now = now_fn();
        let rest = &reply.bytes[reply.written..];
        let cap = rest.len().min(budget);
        match write_step(&mut reply.stream, &rest[..cap], now, reply.deadline) {
            Some(0) if now < reply.deadline.min(reply.progress + CLIENT_IO_TIMEOUT) => {
                blocked.push_back(reply);
            }
            Some(n) if n > 0 => {
                reply.written += n;
                reply.progress = now;
                budget = budget.saturating_sub(n);
                if reply.written < reply.bytes.len() {
                    queue.push_back(reply);
                }
            }
            _ => {}
        }
    }
    queue.append(&mut blocked);
}

pub(super) struct ControlListener(pub(super) PrivateListener, pub(super) PendingReplies);

impl ControlListener {
    pub(super) fn bind(path: &Path) -> Result<Self, String> {
        PrivateListener::bind(path, "Eon control").map(Self::from_private)
    }

    pub(super) fn from_private(listener: PrivateListener) -> Self {
        Self(listener, PendingReplies::default())
    }

    /// Where the listener is bound.
    pub(super) fn path(&self) -> &Path {
        self.0.path()
    }

    pub(super) fn start_pump(&self, log: Arc<DiagnosticLog>) -> super::start_pump::StartPump {
        let listener = self.0.listener().try_clone().ok();
        super::start_pump::StartPump::new(listener, self.1.clone(), log)
    }

    pub(super) fn flush_idle(&self) -> bool {
        self.1.flush_len() == 0
    }

    pub(super) fn accept<D: Into<Dispatched>>(
        &self,
        dispatch: impl FnOnce(Incoming, Option<(libc::pid_t, libc::uid_t)>) -> D,
    ) -> Result<Accepted, String> {
        self.1.flush_len();
        match self.0.listener().accept() {
            Ok((stream, _)) => {
                super::diagnostics::bench_trace("accept", "");
                Ok(read_client(stream).map_or(Accepted::Replied, |client| {
                    self.serve_client(client, dispatch)
                }))
            }
            // A client that disconnected before accept ends nothing.
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::ConnectionAborted => Ok(Accepted::None),
                _ => {
                    let detail = format!("cannot accept Eon control client: {error}");
                    match error.raw_os_error() {
                        Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM) => {
                            Ok(Accepted::Exhausted(detail))
                        }
                        _ => Err(detail),
                    }
                }
            },
        }
    }

    pub(super) fn serve_client<D: Into<Dispatched>>(
        &self,
        client: Client,
        dispatch: impl FnOnce(Incoming, Option<(libc::pid_t, libc::uid_t)>) -> D,
    ) -> Accepted {
        match self.1.admit_client(client) {
            Some(client) => dispatch_client(client, dispatch, Some(&self.1)),
            None => Accepted::Replied,
        }
    }

    /// Waits up to `cap` for a client while draining queued replies, returning
    /// as soon as a client connects, a signal arrives, or `cap` elapses.
    pub(super) fn wait_for_client(&self, cap: Duration, log: &DiagnosticLog) {
        let until = Instant::now() + cap;
        match self.1.wait(Some(self.0.listener()), until) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => {
                log.note_once(&format!("cannot poll Eon control socket: {error}"));
                super::sessions::sleep_until(until);
            }
        }
    }
}

#[cfg(test)]
fn handle_client<D: Into<Dispatched>>(
    stream: UnixStream,
    dispatch: impl FnOnce(Incoming, Option<(libc::pid_t, libc::uid_t)>) -> D,
) -> Accepted {
    read_client(stream).map_or(Accepted::Replied, |client| {
        dispatch_client(client, dispatch, None)
    })
}

fn send_overloaded(mut stream: UnixStream, lifecycle: bool, now: Instant) {
    let e = failure(
        "supervisor-unavailable",
        "too many control replies are in flight",
    );
    let bytes = if lifecycle {
        encode_lifecycle_response(&LifecycleResponse::Failure(e))
    } else {
        encode_response(&Response::Failure(e))
    };
    if let Ok(bytes) = bytes
        && stream.set_nonblocking(true).is_ok()
    {
        let _ = write_step(&mut stream, &bytes, now, now + REPLY_DEADLINE);
    }
}

pub(super) fn dispatch_client<D: Into<Dispatched>>(
    client: Client,
    dispatch: impl FnOnce(Incoming, Option<(libc::pid_t, libc::uid_t)>) -> D,
    pending: Option<&PendingReplies>,
) -> Accepted {
    let key = client.key();
    let dispatched = match client.incoming {
        Ok(incoming) => dispatch(incoming, client.peer).into(),
        Err(unread) => unread,
    };
    finish_client(client.stream, dispatched, pending.map(|p| (p, key)))
}

/// An accepted control client whose request has been read: the request, or
/// the one reply a request that could not be read gets.
pub(super) struct Client {
    pub(super) stream: UnixStream,
    pub(super) incoming: Result<Incoming, Dispatched>,
    pub(super) peer: Option<(libc::pid_t, libc::uid_t)>,
}

impl Client {
    fn key(&self) -> ClientKey {
        let caller = match &self.incoming {
            Ok(Incoming::Request(r)) => r.caller.as_deref(),
            _ => None,
        };
        caller
            .map(|c| ClientKey::Caller(c.into()))
            .or_else(|| self.peer.map(|(p, _)| ClientKey::Peer(p)))
            .unwrap_or(ClientKey::Unknown)
    }
}

/// Reads one accepted client's whole request within `CLIENT_IO_TIMEOUT` of
/// its accept, however its bytes arrive (EON-C11); `None` when the
/// connection cannot be configured, which leaves it unserved.
pub(super) fn read_client(mut stream: UnixStream) -> Option<Client> {
    let deadline = Instant::now() + CLIENT_IO_TIMEOUT;
    let peer = super::platform::peer_identity(&stream).ok();
    // Accepted sockets inherit the listener's nonblocking mode on macOS.
    stream.set_nonblocking(false).ok()?;
    let incoming = read_incoming(&mut stream, deadline);
    Some(Client {
        stream,
        incoming,
        peer,
    })
}

/// Writes `dispatched`'s reply to a read client, or hands its connection
/// over to a subscription or a deferred completion.
fn finish_client(
    mut stream: UnixStream,
    dispatched: Dispatched,
    pending: Option<(&PendingReplies, ClientKey)>,
) -> Accepted {
    let unrepresentable = |error: String| {
        failure(
            "unrepresentable-state",
            format!("cannot encode Eon session result: {error}"),
        )
    };
    let (encoded, inline, shutdown) = match dispatched {
        Dispatched::Reply(response, shutdown) => {
            let encoded = match &response {
                ControlResponse::Workspace(response) => encode_response(response),
                ControlResponse::Lifecycle(response) => encode_lifecycle_response(response),
            }
            .or_else(|error| {
                encode_response(&Response::Failure(unrepresentable(error.to_string())))
            })
            .ok();
            (encoded, shutdown, shutdown)
        }
        Dispatched::Stop(reply, shutdown) => (
            stop::encode_reply(&reply)
                .or_else(|error| {
                    stop::encode_reply(&stop_failure(unrepresentable(error.to_string())))
                })
                .ok(),
            true,
            shutdown,
        ),
        // The supervisor writes to a subscriber without waiting.
        Dispatched::Subscribe(subscriber) => return Accepted::Subscribed(stream, subscriber),
        Dispatched::Deferred => return Accepted::Deferred(stream),
    };
    if shutdown {
        return Accepted::Shutdown(ShutdownReply(stream, encoded));
    }
    if let Some(encoded) = encoded {
        super::diagnostics::bench_trace("reply_begin", encoded.len());
        match pending {
            Some((pending, key)) if !inline => pending.send(stream, key, encoded, Instant::now()),
            _ => write_reply(&mut stream, &encoded, Instant::now() + REPLY_DEADLINE),
        }
    }
    super::diagnostics::bench_trace("reply_end", "");
    Accepted::Replied
}

pub(super) fn complete(stream: UnixStream, response: ControlResponse) {
    finish_client(stream, Dispatched::Reply(response, false), None);
}

/// `failure` as a Reserved Stop reply.
pub(super) fn stop_failure(failure: Failure) -> stop::Reply {
    stop::Reply::Failure {
        code: failure.code,
        detail: failure.detail,
    }
}

/// One nonblocking write step of at most `REPLY_WRITE_CHUNK`. Returns
/// `Some(n)` (`0` on `WouldBlock`) or `None` when closed or past `deadline`.
fn write_step(
    stream: &mut UnixStream,
    remaining: &[u8],
    now: Instant,
    deadline: Instant,
) -> Option<usize> {
    if now >= deadline {
        return None;
    }
    let chunk = &remaining[..remaining.len().min(REPLY_WRITE_CHUNK)];
    loop {
        match stream.write(chunk) {
            Ok(0) => return None,
            Ok(n) => return Some(n),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Some(0),
            Err(_) => return None,
        }
    }
}

fn poll_timeout(wait: Duration) -> rustix::event::Timespec {
    let millis = if wait.is_zero() {
        0
    } else {
        wait.as_millis().max(1) as i64
    };
    rustix::event::Timespec {
        tv_sec: millis / 1000,
        tv_nsec: millis % 1000 * 1_000_000,
    }
}

/// Writes `reply` until `deadline`, and drops the client once it has accepted
/// nothing for `CLIENT_IO_TIMEOUT`.
pub(super) fn write_reply(stream: &mut UnixStream, reply: &[u8], deadline: Instant) {
    if stream.set_nonblocking(true).is_err() {
        return;
    }
    let (mut written, mut progress) = (0, Instant::now());
    while written < reply.len() {
        let now = Instant::now();
        match write_step(stream, &reply[written..], now, deadline) {
            None => return,
            Some(n) if n > 0 => {
                written += n;
                progress = now;
                continue;
            }
            Some(_) => {}
        }
        let wait = deadline
            .min(progress + CLIENT_IO_TIMEOUT)
            .saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return;
        }
        let mut writable = [PollFd::new(stream, PollFlags::OUT)];
        let _ = rustix::event::poll(&mut writable, Some(&poll_timeout(wait)));
    }
    #[cfg(test)]
    tests::after_write_reply(reply);
}

/// Reads one request. The Reserved Stop is recognised before any version
/// check and answered in its own framing, whatever this build's EONW
/// (EON-C11).
#[expect(clippy::result_large_err, reason = "the error becomes the only reply")]
fn read_incoming(stream: &mut impl Source, deadline: Instant) -> Result<Incoming, Dispatched> {
    let incomplete = |error| {
        failure(
            "malformed-action",
            format!("cannot read complete EONW request: {error}"),
        )
    };
    let workspace = |failure| {
        Dispatched::Reply(
            ControlResponse::Workspace(Response::Failure(failure)),
            false,
        )
    };
    let reserved = |failure| Dispatched::Stop(stop_failure(failure), false);
    let mut read = |bytes: &mut [u8]| read_exact_before(stream, bytes, deadline, Instant::now);
    let mut message = vec![0; HEADER_BYTES];
    read(&mut message).map_err(|error| workspace(incomplete(error)))?;
    if stop::is_reserved(&message) {
        let malformed =
            |error: stop::Error| reserved(failure("malformed-action", error.to_string()));
        let length = stop::request_len(&message).map_err(malformed)?;
        message.resize(length, 0);
        read(&mut message[HEADER_BYTES..]).map_err(|error| reserved(incomplete(error)))?;
        return stop::decode_request(&message)
            .map(Incoming::Stop)
            .map_err(malformed);
    }
    let length =
        declared_message_len(&message).map_err(|error| workspace(protocol_failure(error)))?;
    message.resize(length, 0);
    read(&mut message[HEADER_BYTES..]).map_err(|error| workspace(incomplete(error)))?;
    let request = decode_request(&message).map_err(|error| workspace(protocol_failure(error)))?;
    match &request.action {
        Action::SendTerminal {
            target:
                SendTarget::Focused {
                    expected_terminal: Some(terminal),
                },
            ..
        } if terminal_number(terminal).is_none() => Err(workspace(failure(
            "malformed-action",
            "expected terminal must be a canonical terminal-N ID",
        ))),
        Action::CloseColumn {
            consent: Some(consent),
            ..
        } if !consent.runs.iter().all(|run| valid_run_id(run)) => Err(workspace(failure(
            "malformed-action",
            "close consent requires canonical run- IDs",
        ))),
        _ => Ok(Incoming::Request(request)),
    }
}

fn protocol_failure(error: ProtocolError) -> Failure {
    let code = if matches!(error, ProtocolError::UnsupportedVersion { .. }) {
        "unsupported-version"
    } else {
        "malformed-action"
    };
    failure(code, error.to_string())
}

pub(super) fn report_failure(failure: &Failure, format: impl Into<Format>) -> Result<i32, String> {
    match format.into() {
        Format::Human => eprint!("{}", workspace::failure_human(failure)),
        Format::Json => write_stdout(workspace::failure_json(failure))?,
        Format::Item => write_stdout(workspace::json_text(
            &workspace::object! { error: workspace::failure_object(failure) },
        ))?,
    }
    Ok(failure_status(&failure.code).into())
}

/// How a command reports: human text, a versioned JSON root, or a root's item (EON-C10).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Format {
    Human,
    Json,
    Item,
}

impl Format {
    pub(super) fn item(json: bool) -> Self {
        if json { Self::Item } else { Self::Human }
    }
}

impl From<bool> for Format {
    fn from(json: bool) -> Self {
        if json { Self::Json } else { Self::Human }
    }
}

// Documented command exit statuses (EON-C10).
const FAILED: u8 = 1;
const USAGE: u8 = 2;
const MISSING: u8 = 3;
const UNREACHABLE: u8 = 4;
const TYPING: u8 = 5;

pub(super) fn failure_status(code: &str) -> u8 {
    match code {
        "invalid-tab" | "malformed-action" | "invalid-text" | "invalid-key" | "input-too-large"
        | "unread-stdin" | "invalid-arguments" => USAGE,
        "unknown-tab" | "unknown-pane" | "unknown-id" | "unknown-terminal" | "unknown-popup"
        | "stale-popup" | "stale-target" | "unknown-generation" | "unknown-caller"
        | "unknown-session" | "unknown-window" | "unknown-target" => MISSING,
        "ambiguous-window-id" | "target-gone" => MISSING,
        "missing-supervisor"
        | "supervisor-unavailable"
        | "reload-refused"
        | "reload-presentation-failed"
        | "reload-rollback-failed" => UNREACHABLE,
        "person-typing" => TYPING,
        _ => FAILED,
    }
}

/// A failed command: the message to report and its documented exit status.
#[derive(Debug)]
pub struct Error {
    pub status: u8,
    pub message: String,
}

impl Error {
    /// The `error.code` of this status in EON-C10's JSON error.
    pub(super) fn code(&self) -> &'static str {
        match self.status {
            USAGE => "invalid-arguments",
            MISSING => "unknown-target",
            UNREACHABLE => "supervisor-unavailable",
            _ => "command-failed",
        }
    }

    pub(super) fn usage(message: impl Into<String>) -> Self {
        Self {
            status: USAGE,
            message: message.into(),
        }
    }

    pub(super) fn missing(message: impl Into<String>) -> Self {
        Self {
            status: MISSING,
            message: message.into(),
        }
    }

    pub(super) fn unreachable(message: impl Into<String>) -> Self {
        Self {
            status: UNREACHABLE,
            message: message.into(),
        }
    }
}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Self {
            status: FAILED,
            message,
        }
    }
}

/// What stdout takes (EON-C10): nothing once a write failed, no JSON error once a stream began.
pub(super) static STDOUT: AtomicU8 = AtomicU8::new(0);
pub(super) const STDOUT_STREAM: u8 = 1;
pub(super) const STDOUT_FAILED: u8 = 2;
pub(super) const STDOUT_GONE: u8 = 3; // Its reader left (EON-C39).

/// An error to report in a Stop result, unless it is stdout's own failure, which stands.
pub(super) fn stdout_intact(error: String) -> Result<String, String> {
    let intact = STDOUT.load(Relaxed) != STDOUT_FAILED;
    if intact { Ok(error) } else { Err(error) }
}

pub(super) fn stdout_failure(error: &std::io::Error) -> String {
    STDOUT.store(STDOUT_FAILED, Relaxed);
    format!("cannot write stdout: {error}")
}

pub(super) fn write_stdout(output: impl AsRef<[u8]>) -> Result<(), String> {
    if STDOUT.load(Relaxed) == STDOUT_FAILED {
        return Err("cannot write stdout after it failed".into());
    }
    let mut out = std::io::stdout().lock();
    match out.write_all(output.as_ref()).and_then(|()| out.flush()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(stdout_failure(&error)),
    }
}

pub(super) fn failure(code: impl Into<String>, detail: impl Into<String>) -> Failure {
    let mut detail = detail.into();
    detail.truncate(detail.floor_char_boundary(MAX_DETAIL_BYTES));
    if detail.is_empty() {
        detail = "unspecified Eon session failure".into();
    }
    Failure {
        checkpoint: None,
        code: code.into(),
        detail,
    }
}

pub(super) use crate::private_file::object as socket_identity;

/// A stream whose next read waits at most a given time.
pub(crate) trait Source {
    fn read_within(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize>;
}

impl Source for UnixStream {
    fn read_within(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        // A peer that wrote and closed may refuse the option on Darwin; its
        // bytes are still there to read.
        let read_timeout = super::update::option(
            self.set_read_timeout(Some(timeout)),
            "einval-on-read-timeout",
        );
        bound_io(self, read_timeout)?;
        self.read(buffer)
    }
}

/// Fills `buffer` before `deadline`, whatever the reads' pace: each read
/// waits only the time left, so a peer that trickles bytes cannot extend the
/// deadline. Times out with `TimedOut`, ends early with `UnexpectedEof`.
pub(crate) fn read_exact_before(
    source: &mut impl Source,
    buffer: &mut [u8],
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
) -> std::io::Result<()> {
    read_timed(source, buffer, deadline, now(), now, |_| {})
}

fn read_timed(
    source: &mut impl Source,
    buffer: &mut [u8],
    deadline: Instant,
    mut last: Instant,
    mut now: impl FnMut() -> Instant,
    mut between_reads: impl FnMut(Duration),
) -> std::io::Result<()> {
    let mut filled = 0;
    while filled < buffer.len() {
        let start = now();
        between_reads(start - last);
        let left = deadline.saturating_duration_since(start);
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        match source.read_within(&mut buffer[filled..], left) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(read) if read == buffer.len() - filled => return Ok(()),
            Ok(read) => filled += read,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                return Err(ErrorKind::TimedOut.into());
            }
            Err(error) => return Err(error),
        }
        last = now();
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_history(bytes: usize) -> Response {
    use eon_workspace_protocol::v53::{Screen, TargetId, TerminalHistory, TerminalTarget};
    Response::History(TerminalHistory {
        target: TerminalTarget {
            workspace: "s1".into(),
            tab: "t1".into(),
            id: TargetId::Pane("p1".into()),
            terminal: "terminal-1".into(),
        },
        caller: None,
        revision: 1,
        screen: Screen::Primary,
        rows: 24,
        columns: 80,
        title: String::new(),
        directory: Vec::new(),
        omitted_lines: 0,
        cut_bytes: 0,
        text: "a".repeat(bytes),
    })
}

#[cfg(test)]
pub(crate) fn test_send(socket: &Path, caller: Option<&str>, action: Action) -> UnixStream {
    let mut s = connect_control(socket).unwrap();
    let req = prepare_action(caller.map(str::to_owned), action).unwrap().1;
    s.write_all(&req).unwrap();
    s
}

#[cfg(test)]
pub(crate) fn test_read_paced(s: &mut UnixStream, step: usize, pace_ms: u64) -> Vec<u8> {
    let (mut got, mut buf, mut next) = (Vec::new(), [0u8; 64 * 1024], step);
    let limit = step.min(buf.len());
    while let Ok(n @ 1..) = s.read(&mut buf[..limit]) {
        got.extend_from_slice(&buf[..n]);
        if got.len() >= next {
            std::thread::sleep(Duration::from_millis(pace_ms));
            next = got.len() + step;
        }
    }
    got
}

#[cfg(test)]
pub(super) mod tests {
    use super::{
        Accepted, Action, ControlListener, ControlResponse as CR, Dispatched, Incoming,
        LifecycleResponse as LR, REPLY_DEADLINE, Response, Source, WorkspaceAction as WA,
        read_response, socket_identity,
    };
    use crate::supervisor::temporary_directory;
    use rustix::net::sockopt as so;
    use std::{
        cell::Cell,
        fs,
        io::{self, Read, Write},
        os::unix::fs::PermissionsExt,
        os::unix::net::{UnixListener, UnixStream},
        thread,
        time::{Duration, Instant},
    };
    thread_local! {
        static AFTER_STOP: std::cell::RefCell<Option<std::sync::mpsc::Receiver<()>>> =
            const { std::cell::RefCell::new(None) };
    }
    pub(crate) fn hold_after_stop_reply(rx: std::sync::mpsc::Receiver<()>) {
        AFTER_STOP.with(|slot| *slot.borrow_mut() = Some(rx));
    }
    pub(super) fn after_write_reply(reply: &[u8]) {
        if super::stop::is_reserved(reply)
            && let Some(rx) = AFTER_STOP.with(|slot| slot.borrow_mut().take())
        {
            let _ = rx.recv();
        }
    }

    #[test]
    fn client_deadlines_cover_admission_failed_files_and_failed_fallback() {
        use crate::{fixtures, supervisor::PANE_CLOSE_TIMEOUT, workspace::SessionOperation};
        use eon_workspace_protocol::{
            PRESENTATION_ADMISSION_TIMEOUT, SESSION_CLEANUP_TIMEOUT, TERMINAL_START_TIMEOUT,
        };
        const GENERATION: &str = "g1-0123456789abcdef0123456789abcdef";
        let startup = PRESENTATION_ADMISSION_TIMEOUT
            + TERMINAL_START_TIMEOUT * 2
            + SESSION_CLEANUP_TIMEOUT * 3;
        assert_eq!(super::CONTROL_TIMEOUT, startup + Duration::from_secs(1));
        assert_eq!(
            super::STOP_TIMEOUT,
            super::CONTROL_TIMEOUT + SESSION_CLEANUP_TIMEOUT
        );
        let (_, _, close_timeout) =
            super::prepare_action(None, super::Action::ClosePane { pane: "p1".into() }).unwrap();
        assert!(
            close_timeout
                > PANE_CLOSE_TIMEOUT
                    + SESSION_CLEANUP_TIMEOUT
                    + super::CLIENT_IO_TIMEOUT
                    + super::REPLY_DEADLINE
        );
        // Exact budgets are checked above; allow fixture scheduling slack in the exchange.
        const SCALE: u32 = 100;
        for stopping in [false, true] {
            let (stream, peer) = UnixStream::pair().unwrap();
            let (entered, ready) = std::sync::mpsc::channel();
            let client = thread::spawn(move || {
                let timeout = if stopping {
                    super::STOP_TIMEOUT
                } else {
                    super::CONTROL_TIMEOUT
                } / SCALE;
                let deadline = Instant::now() + timeout + Duration::from_secs(2);
                entered.send(()).unwrap();
                if stopping {
                    assert_eq!(
                        super::send_stop_until(stream, GENERATION, deadline).unwrap(),
                        eon_workspace_protocol::stop::Reply::Stopped {
                            generation: GENERATION.into(),
                            terminals: Vec::new(),
                        }
                    );
                } else {
                    let request = super::prepare_action(
                        None,
                        super::Action::Workspace(super::WorkspaceAction::Inspect),
                    )
                    .unwrap();
                    assert!(matches!(
                        super::send_prepared_action(stream, request, Some(deadline)).unwrap(),
                        super::ControlResponse::Workspace(super::Response::Failure(_))
                    ));
                }
            });
            ready.recv().unwrap();
            thread::sleep(PRESENTATION_ADMISSION_TIMEOUT / SCALE);
            let root = crate::supervisor::temporary_directory();
            let mut starts = 0;
            let workspace = crate::workspace::WorkspaceSet::pending(
                root.clone(),
                root.clone(),
                None,
                fixtures::inputs().defaults.popups,
                |_, _| {
                    Ok(super::super::managed_environment::PreparedCommand {
                        argv: vec!["fixture-files".into()],
                        listener: None,
                    })
                },
                |operation| {
                    assert!(matches!(operation, SessionOperation::Start { .. }));
                    starts += 1;
                    thread::sleep(TERMINAL_START_TIMEOUT / SCALE);
                    thread::sleep(SESSION_CLEANUP_TIMEOUT / SCALE);
                    Err("injected start and rollback failure".into())
                },
            );
            assert!(workspace.is_err());
            assert_eq!(
                starts, 2,
                "the Files failure must attempt the fallback pane"
            );
            // A failed bootstrap also closes its already admitted presentation.
            thread::sleep(SESSION_CLEANUP_TIMEOUT / SCALE);
            if stopping {
                thread::sleep(SESSION_CLEANUP_TIMEOUT / SCALE);
            }
            super::handle_client(peer, |incoming, _peer| match incoming {
                super::Incoming::Stop(generation) => super::Dispatched::Stop(
                    eon_workspace_protocol::stop::Reply::Stopped {
                        generation,
                        terminals: Vec::new(),
                    },
                    true,
                ),
                super::Incoming::Request(_) => (
                    super::ControlResponse::Workspace(super::Response::Failure(super::failure(
                        "terminal-start",
                        "injected failure",
                    ))),
                    false,
                )
                    .into(),
            })
            .finish_shutdown();
            client.join().unwrap();
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// EON-C36: a failure after the whole request was written may follow its
    /// effect, whatever the reply; an unwritten request never does.
    #[test]
    fn a_failure_is_dispatched_only_after_the_whole_request_is_written() {
        let request = || {
            let action = super::Action::Workspace(super::WorkspaceAction::InspectRuntime);
            super::prepare_action(None, action).unwrap()
        };
        let deadline = || Some(Instant::now() + Duration::from_secs(5));
        // The supervisor is gone before the request is written.
        let (stream, peer) = UnixStream::pair().unwrap();
        drop(peer);
        let failure = super::send_prepared_action(stream, request(), deadline()).unwrap_err();
        assert!(!failure.dispatched, "{}", failure.detail);
        // It reads the whole request, then answers in another EONW version.
        for answer in [None, Some(super::VERSION + 1), Some(super::VERSION)] {
            let (stream, mut peer) = UnixStream::pair().unwrap();
            let written = request().1.len();
            let server = thread::spawn(move || {
                let mut bytes = vec![0; written];
                peer.read_exact(&mut bytes).unwrap();
                let Some(version) = answer else { return };
                let mut reply =
                    super::encode_response(&super::Response::Failure(super::failure("busy", "x")))
                        .unwrap();
                reply[4..6].copy_from_slice(&version.to_le_bytes());
                // A truncated reply of this version fails after dispatch.
                reply.truncate(if version == super::VERSION {
                    14
                } else {
                    reply.len()
                });
                peer.write_all(&reply).unwrap();
            });
            let failure = super::send_prepared_action(stream, request(), deadline()).unwrap_err();
            server.join().unwrap();
            let incompatible = answer == Some(super::VERSION + 1);
            let expected_kind = if incompatible {
                super::EndpointFailureKind::Incompatible
            } else {
                super::EndpointFailureKind::Corrupt
            };
            assert_eq!(failure.kind, expected_kind, "{}", failure.detail);
            assert!(failure.dispatched, "{}", failure.detail);
        }
    }

    #[test]
    fn handle_client_dispatches_buffered_request_after_peer_closes() {
        let (stream, mut peer) = UnixStream::pair().unwrap();
        let request = super::Request {
            id: "r1".into(),
            caller: None,
            action: super::Action::Workspace(super::WorkspaceAction::InspectRuntime),
        };
        peer.write_all(&super::encode_request(&request).unwrap())
            .unwrap();
        drop(peer);

        assert!(
            super::handle_client(stream, |received, _peer| {
                assert_eq!(received, super::Incoming::Request(request));
                (
                    super::ControlResponse::Workspace(super::Response::Failure(super::failure(
                        "stopped", "done",
                    ))),
                    true,
                )
            })
            .finish_shutdown()
        );
    }

    /// A versioned reply to the Reserved Stop names its supervisor's EONW
    /// and is no Stop result.
    #[test]
    fn a_versioned_stop_reply_is_no_stop_result() {
        use eon_workspace_protocol::stop;
        const GENERATION: &str = "g1-0123456789abcdef0123456789abcdef";
        let answer = |version: u16| {
            let (stream, mut peer) = UnixStream::pair().unwrap();
            let server = std::thread::spawn(move || {
                let mut request = [0; stop::REQUEST_BYTES];
                peer.read_exact(&mut request).unwrap();
                let mut reply = super::encode_response(&super::Response::Failure(super::failure(
                    "unsupported-version",
                    "not this EONW",
                )))
                .unwrap();
                reply[4..6].copy_from_slice(&version.to_le_bytes());
                peer.write_all(&reply).unwrap();
            });
            let answer = super::send_stop_on(stream, GENERATION);
            server.join().unwrap();
            answer
        };
        for version in [1, super::VERSION + 1] {
            let Err(failure) = answer(version) else {
                panic!("EONW {version} gave a Stop result");
            };
            assert_eq!(failure.kind, super::EndpointFailureKind::Corrupt);
            assert!(
                failure.detail.contains(&format!("EONW {version}")),
                "{}",
                failure.detail
            );
        }
    }

    /// The supervisor recognises the Reserved Stop before its version check
    /// and answers it, and anything that goes wrong with it, in its framing.
    #[test]
    fn handle_client_answers_the_reserved_stop_in_its_framing() {
        use eon_workspace_protocol::stop;
        const GENERATION: &str = "g1-0123456789abcdef0123456789abcdef";
        let exchange = |request: &[u8], reply: Option<stop::Reply>| {
            let (stream, mut peer) = UnixStream::pair().unwrap();
            peer.write_all(request).unwrap();
            peer.shutdown(std::net::Shutdown::Write).unwrap();
            let dispatched = std::cell::Cell::new(false);
            let accepted = super::handle_client(stream, |received, _peer| {
                dispatched.set(true);
                assert_eq!(received, super::Incoming::Stop(GENERATION.into()));
                super::Dispatched::Stop(reply.clone().unwrap(), true)
            });
            let shutdown = accepted.finish_shutdown();
            let mut received = Vec::new();
            peer.read_to_end(&mut received).unwrap();
            (dispatched.get(), shutdown, stop::decode_reply(&received))
        };
        let request = stop::encode_request(GENERATION).unwrap();
        let stopped = stop::Reply::Stopped {
            generation: GENERATION.into(),
            terminals: vec!["terminal-1".into()],
        };
        assert_eq!(
            exchange(&request, Some(stopped.clone())),
            (true, true, Ok(stopped))
        );
        // A forged length is refused from the header alone, which is all
        // the peer sends: unread bytes would reset the connection on close.
        let mut forged = request[..stop::HEADER_BYTES].to_vec();
        forged[8] = 36;
        let (dispatched, shutdown, reply) = exchange(&forged, None);
        assert!(!dispatched && !shutdown);
        assert!(
            matches!(&reply, Ok(stop::Reply::Failure { code, .. }) if code == "malformed-action"),
            "{reply:?}"
        );
        let (dispatched, _, reply) = exchange(&request[..30], None);
        assert!(!dispatched);
        assert!(
            matches!(&reply, Ok(stop::Reply::Failure { code, .. }) if code == "malformed-action"),
            "{reply:?}"
        );
    }

    #[test]
    fn handle_client_waits_for_request_on_a_nonblocking_stream() {
        let (stream, mut peer) = UnixStream::pair().unwrap();
        stream.set_nonblocking(true).unwrap();
        let request = super::Request {
            id: "r1".into(),
            caller: None,
            action: super::Action::Workspace(super::WorkspaceAction::Inspect),
        };
        let encoded = super::encode_request(&request).unwrap();
        let response = super::Response::Failure(super::failure("test-response", "done"));
        let expected = super::encode_response(&response).unwrap();
        let peer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            peer.write_all(&encoded).unwrap();
            let mut received = vec![0; expected.len()];
            peer.read_exact(&mut received).unwrap();
            assert_eq!(received, expected);
        });

        let shutdown = super::handle_client(stream, |received, _peer| {
            assert_eq!(received, super::Incoming::Request(request));
            (super::ControlResponse::Workspace(response), true)
        })
        .finish_shutdown();
        let peer_result = peer.join();
        assert!(shutdown, "delayed request was not dispatched");
        peer_result.unwrap();
    }

    /// C18: a client that dribbles its request, each byte well inside
    /// `CLIENT_IO_TIMEOUT` of the last, still has one whole-request budget
    /// from its accept. It gets the one failure reply and its request never
    /// dispatches, however it later completes; the Reserved Stop is bounded
    /// alike.
    #[test]
    fn a_dribbling_request_is_bounded_by_one_whole_request_deadline() {
        use eon_workspace_protocol::stop;
        let action = super::encode_request(&super::Request {
            id: "d".repeat(100),
            caller: None,
            action: super::Action::Workspace(super::WorkspaceAction::Inspect),
        })
        .unwrap();
        let reserved = stop::encode_request("g1-0123456789abcdef0123456789abcdef").unwrap();
        for request in [action, reserved] {
            let (stream, mut peer) = UnixStream::pair().unwrap();
            let pace = super::CLIENT_IO_TIMEOUT / 3;
            let dribble = pace * (request.len() - super::HEADER_BYTES) as u32;
            let client = thread::spawn(move || {
                peer.write_all(&request[..super::HEADER_BYTES]).unwrap();
                for byte in &request[super::HEADER_BYTES..] {
                    thread::sleep(pace);
                    if peer.write_all(&[*byte]).is_err() {
                        break;
                    }
                }
                // Bytes the window never read may reset the connection
                // before its reply is read; what arrives is that reply.
                let mut reply = Vec::new();
                let _ = peer.read_to_end(&mut reply);
                reply
            });
            let start = Instant::now();
            let accepted = super::handle_client(stream, |_, _peer| -> super::Dispatched {
                panic!("a request read past its deadline was dispatched")
            });
            let held = start.elapsed();
            assert!(!accepted.finish_shutdown());
            assert!(held < dribble, "{held:?} of {dribble:?}");
            let reply = client.join().unwrap();
            if !reply.is_empty() {
                let code = match super::decode_response(&reply) {
                    Ok(super::Response::Failure(failure)) => failure.code,
                    _ => match stop::decode_reply(&reply) {
                        Ok(stop::Reply::Failure { code, .. }) => code,
                        other => panic!("{other:?}"),
                    },
                };
                assert_eq!(code, "malformed-action");
            }
        }
    }

    struct Reader<F>(F);
    impl<F: FnMut(&mut [u8], Duration) -> io::Result<usize>> Source for Reader<F> {
        fn read_within(&mut self, buf: &mut [u8], t: Duration) -> io::Result<usize> {
            (self.0)(buf, t)
        }
    }

    #[test]
    fn only_pauses_between_body_reads_count_as_client_stalls() {
        use super::EndpointFailureKind::{Corrupt, Unreachable};
        let frame = super::encode_response(&super::test_history(1)).unwrap();
        let (header, body) = frame.split_at(super::HEADER_BYTES);
        for close in [None, Some(io::ErrorKind::ConnectionReset)] {
            for (first, step, reads, end, expected) in [
                (0, 0, 1, 250, Corrupt),
                (350, 0, 1, 0, Unreachable),
                (0, 250, 1, 0, Unreachable),
                (0, 200, 8, 0, Corrupt),
                (0, 200, 9, 0, Unreachable),
            ] {
                for (paused, kind) in [(false, Corrupt), (true, expected)] {
                    let start = Instant::now();
                    let (clock, mut last) = (Cell::new(start), start);
                    let bytes = body[..reads].chunks(1).map(|byte| (byte, step));
                    let mut parts = std::iter::once((header, first)).chain(bytes);
                    let src = Reader(|buf: &mut [u8], _| {
                        let (mut part, ms) = parts.next().unwrap_or((&[], end));
                        clock.set(clock.get() + Duration::from_millis(ms));
                        match (part, close) {
                            ([], Some(kind)) => Err(kind.into()),
                            _ => part.read(buf),
                        }
                    });
                    // Report completion before advancing through a client pause.
                    let now = || {
                        let at = std::mem::replace(&mut last, clock.get());
                        if paused { at } else { clock.get() }
                    };
                    let err = read_response(src, false, start + REPLY_DEADLINE, now).unwrap_err();
                    assert_eq!(err.kind, kind, "{paused} {first}/{step}/{reads}/{end}");
                    match kind {
                        Unreachable => assert_eq!(err.detail, "reply timed out"),
                        _ => assert!(err.detail.starts_with("cannot read Eon action result:")),
                    }
                }
            }
        }
    }

    #[test]
    fn a_slow_history_reader_does_not_stall_a_second_client() {
        use eon_workspace_protocol::stop::Reply as SR;
        let root = crate::test_support::TempDir::new();
        let id = "g1-00000000000000000000000000000001";
        let socket = root.join("eon.sock");
        let control = ControlListener::bind(&socket).unwrap();
        let log = crate::diagnostics::DiagnosticLog::open_in(Ok(root.join("logs")), id, "eonbase");
        let full = super::test_history(8 << 20);
        let small = Response::Failure(super::failure("ok", "fast"));
        let (f, ss) = (full.clone(), small.clone());
        let server = thread::spawn(move || {
            loop {
                let acc = control
                    .accept(|inc, _| match inc {
                        Incoming::Stop(g) => {
                            let r = SR::Stopped {
                                generation: g,
                                terminals: vec![],
                            };
                            Dispatched::Stop(r, true)
                        }
                        Incoming::Request(r) if matches!(r.action, Action::Workspace(_)) => {
                            (CR::Workspace(ss.clone()), false).into()
                        }
                        Incoming::Request(_) => (CR::Workspace(f.clone()), false).into(),
                    })
                    .unwrap();
                match acc {
                    Accepted::Shutdown(reply) => {
                        super::ShutdownReply::finish(control, Some(reply));
                        break;
                    }
                    Accepted::None => control.wait_for_client(Duration::from_millis(25), &log),
                    _ => {}
                }
            }
        });
        let (dl, io) = (super::REPLY_DEADLINE, super::CLIENT_IO_TIMEOUT);
        for (step, pace_ms, bounds) in [
            (1 << 20, 25, None),
            (32 << 10, 20, Some((dl, dl + Duration::from_secs(1)))),
            (512 << 10, 350, Some((io, dl - io))),
        ] {
            let ((tx, rx), path) = (std::sync::mpsc::channel(), socket.clone());
            let slow = thread::spawn(move || {
                let t0 = Instant::now();
                let act = Action::ReadTerminalHistory {
                    target: "p1".into(),
                };
                let mut s = super::test_send(&path, None, act);
                let (bytes, mut notify) = (Cell::new(0), Some(tx));
                let src = Reader(|buf: &mut [u8], t| {
                    let lim = buf.len().min(step);
                    let n = s.read_within(&mut buf[..lim], t)?;
                    bytes.set(bytes.get() + n);
                    Ok(n)
                });
                let res = read_response(src, false, t0 + Duration::from_secs(10), || {
                    let at = Instant::now();
                    if bytes.get() >= step {
                        bytes.set(0);
                        if let Some(tx) = notify.take() {
                            tx.send(()).unwrap();
                        }
                        thread::sleep(Duration::from_millis(pace_ms));
                    }
                    at
                });
                (res, t0.elapsed())
            });
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let t0 = Instant::now();
            let reply = super::send_action(&socket, Action::Workspace(WA::Inspect)).unwrap();
            assert_eq!(reply, CR::Workspace(small.clone()));
            assert!(t0.elapsed() < Duration::from_millis(100));
            let (res, elapsed) = slow.join().unwrap();
            if let Some((lo, hi)) = bounds {
                let err = res.unwrap_err();
                assert_eq!(err.kind, super::EndpointFailureKind::Unreachable);
                assert_eq!(err.detail, "reply timed out");
                assert!(elapsed >= lo && elapsed < hi, "{elapsed:?}");
            } else {
                assert_eq!(res.unwrap(), CR::Workspace(full.clone()));
            }
        }
        super::send_stop_on(super::connect_control(&socket).unwrap(), id).unwrap();
        server.join().unwrap();
    }

    type Queue = std::collections::VecDeque<super::PendingReply>;
    type KeyFn<'a> = &'a dyn Fn(usize) -> super::ClientKey;
    type Spec = (usize, usize, bool);

    fn seed(q: &mut Queue, (n, sz, fill): Spec, t: Instant, k: KeyFn<'_>) -> Vec<UnixStream> {
        let (dl, bud) = (t + super::REPLY_DEADLINE, super::TURN_WRITE_BUDGET);
        (0..n)
            .map(|i| {
                let (mut stream, peer) = UnixStream::pair().unwrap();
                stream.set_nonblocking(true).unwrap();
                if !fill {
                    let _ = so::set_socket_send_buffer_size(&stream, bud);
                    let _ = so::set_socket_recv_buffer_size(&peer, bud);
                }
                while fill && stream.write(&[0u8; 64 * 1024]).is_ok() {}
                q.push_back(super::PendingReply {
                    stream,
                    client: k(i),
                    bytes: vec![0; sz],
                    written: 0,
                    progress: t,
                    deadline: dl,
                });
                peer
            })
            .collect()
    }

    impl ControlListener {
        pub(crate) fn stall_test_client(&self, caller: &str, until: Instant) -> Vec<UnixStream> {
            seed(
                &mut self.1.0.lock().unwrap(),
                (super::MAX_CLIENT_REPLIES, 64, true),
                until,
                &|_| super::ClientKey::Caller(caller.into()),
            )
        }
    }

    #[test]
    fn a_reply_past_its_deadline_stops_even_while_the_client_takes_bytes() {
        use super::{CLIENT_IO_TIMEOUT as DT, REPLY_WRITE_CHUNK as CH, TURN_WRITE_BUDGET as BUD};
        let now = Instant::now();
        let dl = now + super::REPLY_DEADLINE;
        for (deadline, expected) in [(now, &b""[..]), (dl, b"reply")] {
            let (mut s, mut peer) = UnixStream::pair().unwrap();
            super::write_reply(&mut s, b"reply", deadline);
            drop(s);
            assert_eq!(super::test_read_paced(&mut peer, usize::MAX, 0), expected);
        }
        // Fake-clock stall window + round-robin TURN_WRITE_BUDGET quantum (zero sleep).
        let (mut q, unk): (Queue, KeyFn<'_>) = (Queue::new(), &|_| super::ClientKey::Unknown);
        let s = |q: &mut Queue, sp| seed(q, sp, now, unk);
        let _p = s(&mut q, (1, 64, true));
        super::flush_queue_with(&mut q, || now + DT - Duration::from_millis(1));
        assert_eq!(q.len(), 1);
        super::flush_queue_with(&mut q, || now + DT);
        assert!(q.is_empty());
        let _peers = s(&mut q, (36, 128 << 10, false));
        super::flush_queue_with(&mut q, || now);
        assert!(q.iter().all(|r| r.written <= CH));
        assert!(q.front().unwrap().written == 0 && q.back().unwrap().written > 0);
        // Probe realized kernel ceilings; verify inline chunk, then drain peer before SO_SNDBUF.
        let cs = so::socket_send_buffer_size(&q[0].stream).unwrap();
        let cr = so::socket_recv_buffer_size(&_peers[35]).unwrap();
        let cap = cs.min(cr);
        let d = crate::test_support::TempDir::new();
        let c = ControlListener::bind(&d.join("eon.sock")).unwrap();
        let mut peer = super::test_send(c.path(), None, Action::Workspace(WA::Inspect));
        c.accept(|_, _| (CR::Workspace(super::test_history(1 << 20)), false))
            .unwrap();
        let g = c.1.0.lock().unwrap();
        assert!(g[0].written > 0 && g[0].written <= CH && (cap < BUD || g[0].written == CH));
        peer.read_exact(&mut vec![0u8; g[0].written]).unwrap();
        assert!(so::socket_send_buffer_size(&g[0].stream).unwrap() >= cs);
        assert!(so::socket_recv_buffer_size(&peer).unwrap() >= cr);
        drop((g, peer));
        assert!(c.flush_idle());
        // Fresh [blocked, ready] queues: non-expired rotates; expired drops; ready multi-drains.
        for (at, len) in [(now, 2), (now + DT, 1)] {
            q.clear();
            let _p = (s(&mut q, (1, 64, true)), s(&mut q, (1, 1 << 20, false)));
            super::flush_queue_with(&mut q, || at);
            assert_eq!(q.len(), len);
            let w = q.iter().map(|r| r.written).max().unwrap();
            let z = q.iter().filter(|r| r.written == 0).count();
            assert!(len == 1 || (z == 1 && (w < BUD || (q[0].written, q[1].written) == (BUD, 0))));
            assert!(w > 0 && w <= BUD && (cap < BUD || w >= 2 * CH));
        }
        // Mixed-size [1 B, 4 x 128 KiB]: removes completed entry and clamps final write to budget.
        q.clear();
        let _p = (s(&mut q, (1, 1, false)), s(&mut q, (4, 2 * CH, false)));
        super::flush_queue_with(&mut q, || now);
        let offs: Vec<_> = q.iter().map(|r| r.written).collect();
        let total = 1 + offs.iter().sum::<usize>();
        assert!(q.len() == 4 && offs.iter().all(|&w| w > 0) && total <= BUD);
        assert!(cap < CH || (total == BUD && offs == [CH, CH, CH, CH - 1]));
        // Mid-turn clock crossing REPLY_DEADLINE stops expired entry and refreshes progress.
        q.clear();
        let _p = s(&mut q, (2, 1 << 20, false));
        let (t2, mut ticks) = (now + DT / 2, [now + DT / 4, now + DT / 2].into_iter());
        q[0].deadline = t2;
        super::flush_queue_with(&mut q, || ticks.next().unwrap_or(t2));
        assert!(q.len() == 1 && q[0].deadline == dl);
        assert!(q[0].progress == t2 && q[0].written > 0 && q[0].written < BUD);
    }

    fn large_snapshot(id: &str) -> Response {
        use crate::workspace::{IdAllocator, Session, WorkspaceSet};
        let d = std::path::PathBuf::from("/");
        let mk = |i| Session {
            id: format!("t{i}"),
            endpoint: d.join(format!("{i:0>3000}")),
        };
        let s = (1..=32).map(|i| (i, mk(i))).collect();
        let ids = IdAllocator::new(d.clone(), 0).unwrap();
        let p = crate::fixtures::inputs().defaults.popups;
        let mut snap = WorkspaceSet::registered_recovered(None, None, ids, d, None, s, p)
            .unwrap()
            .snapshot();
        (snap.generation, snap.created_build, snap.active_build) =
            (id.into(), id.into(), id.into());
        Response::Snapshot(snap)
    }

    #[test]
    fn pending_reply_saturation_refuses_cleanly_and_disconnects_clear() {
        use super::ClientKey::{Caller, Peer};
        use eon_workspace_protocol::stop::{self, Reply as SR};
        let root = crate::test_support::TempDir::new();
        let socket = root.join("eon.sock");
        let c = ControlListener::bind(&socket).unwrap();
        let dl = || Instant::now() + Duration::from_secs(5);
        let later = Instant::now() + Duration::from_secs(10);
        let id = "g1-00000000000000000000000000000001";
        let small = Response::Failure(super::failure("ok", "small"));
        let push = |caller: Option<&str>, r: Response| {
            let p = super::test_send(&socket, caller, Action::Workspace(WA::Inspect));
            c.accept(|_, _| (CR::Workspace(r), false)).unwrap();
            p
        };
        let sc = |n, sz, k: KeyFn<'_>| seed(&mut c.1.0.lock().unwrap(), (n, sz, true), later, k);
        let refuse = |caller| {
            for (act, lc) in [(WA::Inspect, false), (WA::InspectRuntime, true)] {
                let p = super::test_send(&socket, caller, Action::Workspace(act));
                let no = |_, _| -> Dispatched { panic!("must refuse") };
                c.accept(no).unwrap();
                let r = read_response(p, lc, dl(), Instant::now).unwrap();
                let ok = matches!(&r, CR::Workspace(Response::Failure(f)) | CR::Lifecycle(LR::Failure(f)) if f.code == "supervisor-unavailable");
                assert!(ok, "{r:?}");
            }
        };
        let send_stop = |reply: SR, sd| {
            let mut sp = super::connect_control(&socket).unwrap();
            sp.write_all(&stop::encode_request(id).unwrap()).unwrap();
            let d = Dispatched::Stop(reply.clone(), sd);
            assert_eq!(c.accept(|_, _| d).unwrap().finish_shutdown(), sd);
            let raw = super::test_read_paced(&mut sp, usize::MAX, 0);
            assert_eq!(stop::decode_reply(&raw).unwrap(), reply);
        };
        // Mid-reply disconnect clears immediately without waiting for timeout.
        let peer = push(None, super::test_history(1 << 20));
        assert!(!c.flush_idle());
        drop(peer);
        assert!(c.flush_idle());
        // Per-client caps (16 MiB bytes, 16 replies, Caller and callerless Peer): A refused, B ok.
        let pid = Peer(std::process::id() as libc::pid_t);
        for (n, sz, key, caller) in [
            (2, 8 << 20, Caller("a".into()), Some("a")),
            (super::MAX_CLIENT_REPLIES, 64, Caller("a".into()), Some("a")),
            (super::MAX_CLIENT_REPLIES, 64, pid, None),
        ] {
            let stalled = sc(n, sz, &|_| key.clone());
            refuse(caller);
            let peer = push(Some("b"), small.clone());
            let got = read_response(peer, false, dl(), Instant::now).unwrap();
            assert_eq!(got, CR::Workspace(small.clone()));
            drop(stalled);
            assert!(c.flush_idle());
        }
        // Mutating action whose > 64 KiB Snapshot crosses MAX_PENDING_BYTES is never refused.
        let mut stalled = sc(8, (8 << 20) - 128, &|i| Caller(format!("g{i}")));
        let snap = large_snapshot(id);
        assert!(super::encode_response(&snap).unwrap().len() > super::REPLY_WRITE_CHUNK);
        let close = Action::Workspace(WA::CloseTab { tab: "t1".into() });
        let p = super::test_send(&socket, Some("b"), close);
        c.accept(|_, _| {
            stalled.extend(sc(1, 2048, &|_| Caller("g8".into())));
            (CR::Workspace(snap.clone()), false)
        })
        .unwrap();
        drop(stalled);
        let reader = thread::spawn(move || read_response(p, false, dl(), Instant::now));
        c.1.drain();
        assert_eq!(reader.join().unwrap().unwrap(), CR::Workspace(snap));
        assert!(c.flush_idle());
        // Global ceilings (64 MiB bytes & 64 replies across distinct clients) + Stop under saturation.
        let stopped = SR::Stopped {
            generation: id.into(),
            terminals: vec![],
        };
        for (n, sz) in [(8, 8 << 20), (super::MAX_PENDING_REPLIES, 64)] {
            let stalled = sc(n, sz, &|i| Caller(format!("c{}", i % 8)));
            refuse(Some("z"));
            if n == super::MAX_PENDING_REPLIES {
                let inc = super::stop_failure(super::failure("stop-incomplete", "busy"));
                send_stop(inc, false);
                send_stop(stopped.clone(), true);
            }
            drop(stalled);
            assert!(c.flush_idle());
        }
    }

    #[test]
    fn discovery_deadline_covers_a_dribbling_response() {
        let root = temporary_directory();
        let socket = root.join("eon.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let deadline = Instant::now() + super::CLIENT_IO_TIMEOUT;
            assert!(super::read_incoming(&mut stream, deadline).is_ok());
            let response = super::encode_response(&super::Response::Failure(super::failure(
                "unknown-caller",
                "not owned",
            )))
            .unwrap();
            for byte in response {
                if stream.write_all(&[byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });
        let start = Instant::now();
        let error = super::send_action_from_until(
            &socket,
            Some("terminal-1.run".into()),
            super::Action::Workspace(super::WorkspaceAction::Inspect),
            start + Duration::from_millis(100),
        )
        .err()
        .unwrap();
        assert_eq!(error.kind, super::EndpointFailureKind::Unreachable);
        assert!(start.elapsed() < Duration::from_secs(2));
        server.join().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn workspace_refusals_use_the_existing_exit_status_classes() {
        for (code, expected) in [
            ("unknown-session", 3),
            ("ambiguous-session", 1),
            ("session-limit", 1),
            ("malformed-action", 2),
        ] {
            assert_eq!(
                super::report_failure(&super::failure(code, "refused"), true).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn listener_preserves_a_replacement_socket() {
        let root = temporary_directory();
        let socket = root.join("eon.sock");
        let control = ControlListener::bind(&socket).unwrap();
        fs::remove_file(&socket).unwrap();
        let _replacement = UnixListener::bind(&socket).unwrap();

        drop(control);

        assert!(socket.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_bound_socket_is_kept_until_closed() {
        let root = temporary_directory();
        let path = root.join("eon.sock");
        let socket =
            socket2::Socket::new(socket2::Domain::UNIX, socket2::Type::STREAM, None).unwrap();
        socket
            .bind(&socket2::SockAddr::unix(&path).unwrap())
            .unwrap();

        // A stream connect is refused before listen(), even on Linux.
        let rejected = ControlListener::bind(&path);
        assert!(matches!(rejected, Err(error) if error.contains("already active")));

        drop(socket);
        drop(ControlListener::bind(&path).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_live_listener_that_cannot_accept_is_unreachable() {
        use super::EndpointFailureKind::{Dead, Unreachable};
        use socket2::{Domain, SockAddr, Socket, Type};
        let root = temporary_directory();
        // Every system refuses a stream connect before listen(2).
        let bound = root.join("bound.sock");
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        socket.bind(&SockAddr::unix(&bound).unwrap()).unwrap();
        // A full accept queue: macOS refuses, Linux fails fast with TimedOut.
        let busy = root.join("busy.sock");
        let mut busy_guard = Some(eon_process::testing::busy_listener(&busy));
        let closed = root.join("closed.sock");
        drop(UnixListener::bind(&closed).unwrap());

        for (path, expected) in [(bound, Unreachable), (busy, Unreachable), (closed, Dead)] {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            let (sender, receiver) = std::sync::mpsc::channel();
            let target = path.clone();
            // Nonblocking connect fails fast, under a 10 s watchdog.
            let worker = thread::spawn(move || {
                let res = super::connect_control(&target)
                    .map(drop)
                    .map_err(|e| e.kind);
                let _ = sender.send(res);
            });
            let result = receiver.recv_timeout(Duration::from_secs(10));
            result.is_err().then(|| busy_guard.take());
            worker.join().unwrap();
            let result = result.expect("the control connect hung");
            assert_eq!(result, Err(expected), "{}", path.display());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bind_checks_path_limit_and_editor_cleanup_validates_parent() {
        let root = temporary_directory();
        let limit = crate::platform::SOCKET_PATH_BYTES;
        let over_limit = root.join("s".repeat(limit - root.as_os_str().len()));
        assert_eq!(over_limit.as_os_str().len(), limit + 1);
        fs::write(&over_limit, b"x").unwrap();
        assert!(
            ControlListener::bind(&over_limit).is_err_and(|e| e.contains("socket path limit"))
                && over_limit.exists()
        );

        let untrusted = root.join("public");
        fs::create_dir(&untrusted).unwrap();
        fs::set_permissions(&untrusted, fs::Permissions::from_mode(0o755)).unwrap();
        let missing = untrusted.join("editor.sock");
        let forbid = |_: &_| panic!("editor cleanup must not reclaim after inspect miss");
        super::remove_stale_editor_socket_with(&missing, forbid).unwrap();
        let err =
            super::remove_stale_editor_socket_with(&over_limit.join("e.sock"), forbid).unwrap_err();
        assert!(err.contains("cannot remove Editor socket"));
        drop(UnixListener::bind(&missing).unwrap());
        assert!(super::remove_stale_editor_socket(&missing).is_err() && missing.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_datagram_socket_is_kept_and_reported() {
        let root = temporary_directory();
        let path = root.join("eon.sock");
        let datagram = std::os::unix::net::UnixDatagram::bind(&path).unwrap();
        let observed = socket_identity(&path).unwrap().unwrap();

        let rejected = ControlListener::bind(&path);
        assert!(matches!(rejected, Err(error) if error.contains("is a Unix datagram socket")));
        assert_eq!(socket_identity(&path).unwrap(), Some(observed));

        drop(datagram);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_idle_wait_lasts_its_cap_unless_a_client_connects() {
        let root = temporary_directory();
        let socket = root.join("eon.sock");
        let control = std::sync::Arc::new(ControlListener::bind(&socket).unwrap());
        let log = crate::diagnostics::DiagnosticLog::open_in(
            Ok(root.join("logs")),
            "g1-00000000000000000000000000000001",
            "eonbase",
        );
        // (cap, when a client connects). With none the wait lasts its cap, less
        // timer rounding, and never returns at once (I4); a client 100 ms into a
        // 60 s wait ends it (I3). A wait that sleeps out its cap fails the second.
        for (cap, client) in [
            (Duration::from_millis(50), None),
            (Duration::from_secs(60), Some(Duration::from_millis(100))),
        ] {
            let (done, waited) = std::sync::mpsc::channel();
            let (control, log) = (control.clone(), log.clone());
            thread::spawn(move || {
                let started = Instant::now();
                control.wait_for_client(cap, &log);
                done.send(started.elapsed()).unwrap();
            });
            let _client = client.map(|delay| {
                thread::sleep(delay);
                UnixStream::connect(&socket).unwrap()
            });
            let elapsed = waited
                .recv_timeout(Duration::from_secs(10))
                .expect("the idle wait outlived its client");
            if client.is_none() {
                assert!(elapsed >= Duration::from_millis(20), "{elapsed:?}");
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn socket_removal_is_bound_to_the_observed_identity() {
        let root = temporary_directory();
        let socket = root.join("eon.sock");
        let shown = socket.display();
        let swap = |tag: &str| {
            fs::rename(&socket, root.join(tag)).unwrap();
            drop(UnixListener::bind(&socket).unwrap());
            socket_identity(&socket).unwrap()
        };
        drop(UnixListener::bind(&socket).unwrap());
        let first = fs::symlink_metadata(&socket).unwrap();
        let repl = swap("c.sock");
        let err = super::reclaim_observed(&socket, &first, Some("Eon control")).unwrap_err();
        let msg = format!(
            "cannot remove stale Eon control socket {shown}: {shown} changed before publication or cleanup"
        );
        assert_eq!((err, socket_identity(&socket).unwrap()), (msg, repl));
        let mut repl = None;
        let err = super::remove_stale_editor_socket_with(&socket, |p| {
            super::validate_private_directory(p)?;
            repl = swap("e.sock");
            Ok(())
        })
        .unwrap_err();
        let msg = format!("cannot remove Editor socket {shown}: the socket changed before cleanup");
        assert_eq!((err, socket_identity(&socket).unwrap()), (msg, repl));
        fs::remove_dir_all(root).unwrap();
    }
}
