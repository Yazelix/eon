//! Keeps the control socket answering while a terminal start waits for its
//! new Orbit (eon-pimct).
//!
//! The supervisor serves every request on one loop thread, and a terminal
//! start runs inside the operation that needs it, with the workspace
//! mutably borrowed. While a start waits, the pump accepts clients: reads it
//! can answer exactly are answered from a capture of the state taken before
//! the operation, and every other request is held, in arrival order, for the
//! loop to serve once the operation ends. Without a capture every request is
//! held, so nothing is ever answered from state that may be wrong.

use super::{
    admission::{self, Principal},
    control::{self, Client, ControlResponse, Dispatched, Incoming, PendingReplies},
    diagnostics::{DiagnosticLog, bench_trace, bench_tracing},
    managed_environment::TerminalAccess,
};
use eon_workspace_protocol::v53::{
    Action, BusyTerminals, LifecycleResponse, Request, Response, WorkspaceAction,
};
use std::{
    collections::VecDeque,
    io,
    os::unix::net::{UnixListener, UnixStream},
    sync::Arc,
    time::Instant,
};

/// Clients held at once; later ones stay in the kernel's listen backlog, as
/// every client did before the pump.
const HELD_LIMIT: usize = 32;
const HOLD_TRACE_ATTEMPTS: u8 = 40;

/// The replies to the reads a capture answers, as normal dispatch gives them
/// in the state before the operation that starts a terminal.
pub(super) struct Capture {
    /// A callerless `Inspect`.
    pub(super) shown: Response,
    /// A caller-bearing `Inspect`, by the caller's workspace id.
    pub(super) workspaces: Vec<(String, Response)>,
    /// Each live caller identity (`EON_TERMINAL`) and its workspace id.
    pub(super) callers: Vec<(String, String)>,
    /// A callerless `InspectRuntime` or `InspectPresentation`, when known.
    pub(super) runtime: Option<LifecycleResponse>,
    /// The busy terminals once every idle reply is stale (EON-C11 fails
    /// closed), and the instant the first one goes stale.
    pub(super) stale_busy: Option<BusyTerminals>,
    pub(super) fresh_until: Option<Instant>,
}

impl Capture {
    /// The reply to `request` at `now`, or `None` when it must be held.
    pub(super) fn answer(&self, request: &Request, now: Instant) -> Option<ControlResponse> {
        let stale = self.fresh_until.is_some_and(|until| now >= until);
        let snapshot = |reply: &Response| {
            let mut reply = reply.clone();
            if stale && let Response::Snapshot(snapshot) = &mut reply {
                snapshot.busy = self.stale_busy.clone();
            }
            ControlResponse::Workspace(reply)
        };
        let Action::Workspace(action) = &request.action else {
            return None;
        };
        match (action, request.caller.as_deref()) {
            (WorkspaceAction::Inspect, None) => Some(snapshot(&self.shown)),
            (WorkspaceAction::Inspect, Some(caller)) => {
                let (_, workspace) = self.callers.iter().find(|(id, _)| id == caller)?;
                let (_, reply) = self.workspaces.iter().find(|(id, _)| id == workspace)?;
                Some(snapshot(reply))
            }
            (WorkspaceAction::InspectRuntime | WorkspaceAction::InspectPresentation, None) => {
                let mut reply = self.runtime.clone()?;
                if stale && let LifecycleResponse::Runtime(runtime) = &mut reply {
                    runtime.busy = self.stale_busy.clone();
                }
                Some(ControlResponse::Lifecycle(reply))
            }
            _ => None,
        }
    }
}

/// The control socket's server while a start waits; see the module text.
#[derive(Default)]
pub(super) struct StartPump {
    pub(crate) durability: crate::supervisor::durability::Durability,
    /// A clone of the supervisor's non-blocking control listener; `None`
    /// before it exists and in unit fixtures, where waiting only sleeps.
    listener: Option<UnixListener>,
    pending: PendingReplies,
    capture: Option<Capture>,
    held: VecDeque<Client>,
    log: Option<Arc<DiagnosticLog>>,
    hold_trace_retries: u8,
}

impl StartPump {
    pub(super) fn new(
        listener: Option<UnixListener>,
        pending: PendingReplies,
        log: Arc<DiagnosticLog>,
    ) -> Self {
        Self {
            listener,
            pending,
            log: Some(log),
            ..Self::default()
        }
    }

    /// Answers reads from `capture` until [`Self::disarm`].
    pub(super) fn arm(&mut self, capture: Option<Capture>) {
        self.capture = capture;
    }

    /// Ends the operation's capture; held clients stay held.
    pub(super) fn disarm(&mut self) {
        self.capture = None;
    }

    #[cfg(test)]
    pub(super) fn armed(&self) -> bool {
        self.capture.is_some()
    }

    /// Whether it holds no client and no start capture.
    pub(super) fn is_idle(&self) -> bool {
        self.held.is_empty() && self.capture.is_none()
    }

    /// Flushes queued control replies and reports whether none remain.
    pub(super) fn replies_idle(&self) -> bool {
        self.pending.flush_len() == 0
    }

    /// Takes an admitted connection, leaving deferred structural requests in order.
    pub(super) fn publication_client(&self) -> Option<Client> {
        self.pending.flush_len();
        if self.held.len() >= HELD_LIMIT {
            return None;
        }
        let (stream, _) = self.listener.as_ref()?.accept().ok()?;
        self.pending.admit_client(control::read_client(stream)?)
    }

    pub(super) fn reply(&self, client: Client, reply: Option<ControlResponse>) {
        // Publication already checked capacity and may have applied the action.
        control::dispatch_client(client, |_, _| (reply.unwrap(), false), Some(&self.pending));
    }

    pub(super) fn has_deferred_clients(&self) -> bool {
        !self.held.is_empty()
    }

    pub(super) fn defer_client(&mut self, client: Client) {
        self.held.push_back(client);
    }

    /// A Stop that cancels publication must run before any deferred change.
    /// Refuse it in Reserved Stop framing before it can affect the worker.
    pub(super) fn defer_stop(
        &mut self,
        client: Client,
        principal: Principal,
        access: TerminalAccess,
    ) {
        let Ok(Incoming::Stop(generation)) = &client.incoming else {
            unreachable!("only Reserved Stop reaches this path")
        };
        if let Err(error) = admission::admit(principal, None, admission::STOP, access) {
            control::dispatch_client(
                client,
                |_, _| Dispatched::Stop(control::stop_failure(error), false),
                Some(&self.pending),
            );
        } else if self.observe_stop_while_writing(generation) {
            self.held.push_front(client);
        } else {
            self.defer_client(client);
        }
    }

    /// The oldest held client, except an admitted Stop that cancelled publication.
    pub(super) fn next_held(&mut self) -> Option<Client> {
        self.held.pop_front()
    }

    /// Serves the control socket until `until`, the next instant a start
    /// checks its Orbit again.
    pub(super) fn wait(&mut self, until: Instant) {
        loop {
            if let Some(next) = self.hold_trace_retries.checked_sub(1) {
                let done = self.held.is_empty() || bench_trace("start_pump_hold", self.held.len());
                self.hold_trace_retries = if done { 0 } else { next };
            }
            let listener = self
                .listener
                .as_ref()
                .filter(|_| self.held.len() < HELD_LIMIT);
            match self.pending.wait(listener, until) {
                Ok(false) => return super::sessions::sleep_until(until),
                Ok(true) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => {
                    return self.pause(&format!("cannot poll Eon control socket: {error}"), until);
                }
            }
            let Some(listener) = listener else { return };
            match listener.accept() {
                Ok((stream, _)) => self.serve(stream),
                // A client that left between connect and accept ends nothing.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                            | io::ErrorKind::ConnectionAborted
                    ) => {}
                Err(error) => {
                    return self.pause(
                        &format!(
                            "cannot accept Eon control client while a terminal starts: {error}"
                        ),
                        until,
                    );
                }
            }
        }
    }

    /// Serves nothing more in this wait: waiting clients stay in the
    /// backlog, and the next wait tries again. Never fatal here; the loop's
    /// own accept reports a lasting error.
    fn pause(&self, detail: &str, until: Instant) {
        if let Some(log) = &self.log {
            log.note_once(detail);
        }
        super::sessions::sleep_until(until);
    }

    fn serve(&mut self, stream: UnixStream) {
        let Some(client) = control::read_client(stream) else {
            return;
        };
        if matches!(client.incoming, Ok(Incoming::Stop(_))) {
            // The private control socket grants owner authority; neither the
            // native principal's extra popup-key grant nor terminal_access
            // affects the ungoverned lifecycle Stop.
            self.defer_stop(client, Principal::Owner, TerminalAccess::None);
            return;
        }
        let now = Instant::now();
        let reply = match &client.incoming {
            Ok(Incoming::Request(req)) => self.capture.as_ref().and_then(|c| c.answer(req, now)),
            Ok(Incoming::Stop(_)) => unreachable!(),
            Err(_) => None,
        };
        if reply.is_some() || client.incoming.is_err() {
            if let Some(client) = self.pending.admit_client(client) {
                self.reply(client, reply);
            }
        } else {
            self.pending.flush_len();
            self.held.push_back(client);
            if bench_tracing() {
                self.hold_trace_retries = HOLD_TRACE_ATTEMPTS;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Capture, HELD_LIMIT, StartPump, bench_trace};
    use crate::{
        control::{Incoming, failure},
        test_support::TempDir,
    };
    use eon_workspace_protocol::v53::{
        Action, HEADER_BYTES, Request, Response, WorkspaceAction, declared_message_len,
        decode_response, encode_request,
    };
    use std::{
        io::{Read, Write},
        os::unix::net::{UnixListener, UnixStream},
        path::Path,
        time::{Duration, Instant},
    };

    fn pump(root: &Path) -> (UnixListener, StartPump) {
        let listener = UnixListener::bind(root.join("eon.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let pump = StartPump {
            listener: Some(listener.try_clone().unwrap()),
            ..StartPump::default()
        };
        (listener, pump)
    }

    fn send(root: &Path, id: &str, caller: Option<&str>, action: WorkspaceAction) -> UnixStream {
        let mut stream = UnixStream::connect(root.join("eon.sock")).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(
                &encode_request(&Request {
                    id: id.into(),
                    caller: caller.map(str::to_owned),
                    action: Action::Workspace(action),
                })
                .unwrap(),
            )
            .unwrap();
        stream
    }

    fn reply(stream: &mut UnixStream) -> Response {
        let mut message = vec![0; HEADER_BYTES];
        stream.read_exact(&mut message).unwrap();
        message.resize(declared_message_len(&message).unwrap(), 0);
        stream.read_exact(&mut message[HEADER_BYTES..]).unwrap();
        decode_response(&message).unwrap()
    }

    fn held_ids(pump: &mut StartPump) -> Vec<String> {
        std::iter::from_fn(|| pump.next_held())
            .map(|client| match client.incoming {
                Ok(Incoming::Request(request)) => request.id,
                _ => panic!("a held client is not a request"),
            })
            .collect()
    }

    fn named(detail: &str) -> Response {
        Response::Failure(failure("captured", detail))
    }

    fn capture() -> Capture {
        Capture {
            shown: named("shown"),
            workspaces: vec![("w1".into(), named("w1"))],
            callers: vec![("terminal-1.run".into(), "w1".into())],
            runtime: None,
            stale_busy: None,
            fresh_until: None,
        }
    }

    #[test]
    fn deferred_stop_checks_lifecycle_admission_before_queueing() {
        use crate::{
            admission::{Effect, Principal},
            control::Client,
            managed_environment::TerminalAccess,
        };
        use eon_workspace_protocol::stop;
        let mut pump = StartPump::default();
        let (mut client, server) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        pump.defer_stop(
            Client {
                stream: server,
                incoming: Ok(Incoming::Stop("g1-00000000000000000000000000000001".into())),
                peer: None,
            },
            Principal::Denying(Effect::Lifecycle),
            TerminalAccess::None,
        );
        assert!(pump.next_held().is_none());
        let mut bytes = vec![0; stop::HEADER_BYTES];
        client.read_exact(&mut bytes).unwrap();
        bytes.resize(stop::reply_len(&bytes).unwrap(), 0);
        client.read_exact(&mut bytes[stop::HEADER_BYTES..]).unwrap();
        assert!(matches!(
            stop::decode_reply(&bytes).unwrap(),
            stop::Reply::Failure { code, .. } if code == "not-granted"
        ));
    }

    #[test]
    fn without_a_capture_every_request_is_held_in_arrival_order() {
        let root = TempDir::new();
        let (_listener, mut pump) = pump(&root);
        let _clients =
            ["first", "second", "third"].map(|id| send(&root, id, None, WorkspaceAction::Inspect));
        pump.wait(Instant::now() + Duration::from_millis(300));
        // Untraced holds never arm retries; armed retries are bounded and clear when drained.
        assert!(!crate::diagnostics::bench_tracing() && !bench_trace("start_pump_hold", 1));
        assert_eq!(pump.hold_trace_retries, 0);
        pump.hold_trace_retries = 2;
        for expected in [1, 0, 0] {
            pump.wait(Instant::now());
            assert_eq!(pump.hold_trace_retries, expected);
        }
        pump.hold_trace_retries = 2;
        assert_eq!(held_ids(&mut pump), ["first", "second", "third"]);
        pump.wait(Instant::now());
        assert_eq!(pump.hold_trace_retries, 0);
    }

    #[test]
    fn a_capture_answers_its_reads_and_holds_the_rest() {
        let root = TempDir::new();
        let (_listener, mut pump) = pump(&root);
        pump.arm(Some(capture()));
        let mut shown = send(&root, "shown", None, WorkspaceAction::Inspect);
        let mut from_pane = send(
            &root,
            "pane",
            Some("terminal-1.run"),
            WorkspaceAction::Inspect,
        );
        let _clients = [
            send(
                &root,
                "stranger",
                Some("terminal-9.run"),
                WorkspaceAction::Inspect,
            ),
            send(&root, "runtime", None, WorkspaceAction::InspectRuntime),
            send(
                &root,
                "close",
                None,
                WorkspaceAction::CloseTab { tab: "t1".into() },
            ),
        ];
        pump.wait(Instant::now() + Duration::from_millis(300));
        assert_eq!(reply(&mut shown), named("shown"));
        assert_eq!(reply(&mut from_pane), named("w1"));
        assert_eq!(held_ids(&mut pump), ["stranger", "runtime", "close"]);
        // Disarmed, the same read is held.
        pump.disarm();
        let _late = send(&root, "late", None, WorkspaceAction::Inspect);
        pump.wait(Instant::now() + Duration::from_millis(300));
        assert_eq!(held_ids(&mut pump), ["late"]);
    }

    #[test]
    fn an_unreadable_request_is_answered_at_once() {
        let root = TempDir::new();
        let (_listener, mut pump) = pump(&root);
        let mut garbage = UnixStream::connect(root.join("eon.sock")).unwrap();
        garbage
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        garbage.write_all(&[0xff; HEADER_BYTES]).unwrap();
        pump.wait(Instant::now() + Duration::from_millis(400));
        assert!(matches!(reply(&mut garbage), Response::Failure(_)));
        assert!(pump.next_held().is_none());
    }

    #[test]
    fn held_clients_past_the_limit_stay_in_the_backlog() {
        let root = TempDir::new();
        let (listener, mut pump) = pump(&root);
        let _clients = (0..HELD_LIMIT + 3)
            .map(|index| send(&root, &format!("c{index}"), None, WorkspaceAction::Inspect))
            .collect::<Vec<_>>();
        let started = Instant::now();
        pump.wait(started + Duration::from_millis(500));
        // The wait runs to its end, sleeping once the queue is full.
        assert!(started.elapsed() >= Duration::from_millis(500));
        assert_eq!(held_ids(&mut pump).len(), HELD_LIMIT);
        let mut backlog = 0;
        while listener.accept().is_ok() {
            backlog += 1;
        }
        assert_eq!(backlog, 3);
    }

    #[test]
    fn a_pending_reply_drains_during_start_pump_wait() {
        use crate::control::*;
        let root = TempDir::new();
        let c = ControlListener::bind(&root.join("eon.sock")).unwrap();
        let log = crate::diagnostics::DiagnosticLog::open_in(Ok(root.join("logs")), "g1-0", "eon");
        let mut pump = c.start_pump(log);
        let full = test_history(1 << 20);
        let expected = eon_workspace_protocol::v53::encode_response(&full).unwrap();
        let mut slow = send(&root, "slow", None, WorkspaceAction::Inspect);
        assert!(
            c.accept(|_, _| (ControlResponse::Workspace(full), false))
                .is_ok()
        );
        assert!(!pump.replies_idle());
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let got = test_read_paced(&mut slow, 256 << 10, 10);
            let _ = done_tx.send(());
            got
        });
        let _held = send(&root, "held", None, WorkspaceAction::Inspect);
        let deadline = Instant::now() + Duration::from_secs(5);
        while done_rx.try_recv().is_err() && Instant::now() < deadline {
            pump.wait(Instant::now() + Duration::from_millis(100));
        }
        assert_eq!(reader.join().unwrap(), expected);
        assert!(pump.replies_idle());
        assert_eq!(held_ids(&mut pump), ["held"]);
    }
}
