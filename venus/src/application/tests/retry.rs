use super::*;
use std::io::BufRead;

fn fail(code: FailureCode, detail: &str) -> ServerMessage {
    ServerMessage::Failure(session::Failure {
        code,
        detail: detail.into(),
    })
}

#[test]
fn superseded_preview_preserves_the_current_gesture_without_a_notice() {
    let mut app = test_app(&["orbit.sock"], None);
    app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
    let scroll = &mut app.terminal.terminal_scroll;
    scroll.push_lines(1.0, 20.0);
    assert!(scroll.next_request(None, 1, None, 20.0, None).is_some());
    scroll.frame_arrived(Instant::now());
    let retry = scroll.preview_retry_at().unwrap();
    app.handle_transport(TransportEvent::Server(fail(
        FailureCode::PreviewSuperseded,
        "scroll preview superseded",
    )));
    assert_eq!(app.terminal.terminal_scroll.preview_retry_at(), Some(retry));
    assert!(app.terminal.model.notice().is_none());
}

#[test]
fn orbit_retry_schedule_is_bounded_and_resettable() {
    let now = Instant::now();
    let mut retry = OrbitRetry::default();

    for delay in [250, 500, 1_000, 2_000, 4_000, 5_000, 5_000] {
        retry.schedule(now);
        assert_eq!(retry.deadline, Some(now + Duration::from_millis(delay)));
        retry.schedule(now + Duration::from_millis(1));
        assert_eq!(retry.deadline, Some(now + Duration::from_millis(delay)));
        assert!(!retry.take_due(now + Duration::from_millis(delay - 1)));
        assert!(retry.take_due(now + Duration::from_millis(delay)));
    }

    retry.schedule(now);
    retry.reset();
    assert_eq!(retry.deadline, None);
    retry.schedule(now);
    assert_eq!(retry.deadline, Some(now + Duration::from_millis(250)));
}

fn test_app(args: &[&str], admission: Option<&str>) -> Application {
    let args = crate::launch::launch_arguments(
        args.iter().map(OsString::from),
        admission.map(OsString::from),
    )
    .unwrap();
    Application::new(args, EventSink(Arc::new(|_| true)))
}

#[test]
fn orbit_retry_retires_previous_terminal_interaction() {
    let mut app = test_app(&["orbit.sock"], None);
    let now = Instant::now();
    app.terminal.orbit_retry.schedule(now);
    app.terminal
        .selection_scroll
        .edge(Some(session::VerticalDirection::Up), now, None);
    app.terminal.pending_return_to_live = true;
    app.terminal
        .deferred_selection
        .push_back(ClientMessage::Selection(SelectionAction::Cancel));
    app.terminal.selection_gate.finish_sent();
    let key = winit::keyboard::PhysicalKey::Code(KeyCode::KeyA);
    app.input.commit_key(key, ElementState::Pressed);

    let _input = Transport::capture_next();
    app.retry_orbit(app.terminal.orbit_retry.deadline.unwrap());

    assert!(app.terminal.transport.is_some());
    assert_eq!(
        (
            app.terminal.selection_scroll.next,
            app.terminal.pending_return_to_live,
            app.terminal.deferred_selection.len(),
            &app.terminal.selection_gate,
            app.input.held_keys(),
            app.input
                .suppresses_retired_key(key, ElementState::Released, false),
        ),
        (None, false, 0, &SelectionGate::Ready, 0, true),
        "retry must retire selection, viewport and key state from the previous attachment"
    );
}

#[test]
fn a_refused_image_resyncs_once_until_its_placements_change_or_the_budget_gains_room() {
    let shown = vec![SceneRect {
        left: 1.0,
        top: 2.0,
        width: 4.0,
        height: 2.0,
    }];
    let mut allowance = RefusalResync::default();
    assert!(!allowance.admit(None, shown.clone(), 100));
    // The budget still has no room: a reattach would be refused again.
    assert!(!allowance.admit(Some(ImageResync::NoRoom), shown.clone(), 100));
    assert!(allowance.admit(Some(ImageResync::Refused), shown.clone(), 100));
    // Reattaching frees the old attachment's textures before the next refusal, which is the
    // budget the allowance waits to see improve.
    assert!(!allowance.admit(None, shown.clone(), 40));
    assert!(!allowance.admit(Some(ImageResync::NoRoom), shown.clone(), 60));
    assert!(!allowance.admit(Some(ImageResync::Refused), shown.clone(), 60));
    assert!(allowance.admit(Some(ImageResync::Refused), shown.clone(), 59));
    // Spent again; a change of the terminal's placements renews it.
    assert!(!allowance.admit(Some(ImageResync::Refused), shown.clone(), 59));
    let resized = vec![SceneRect {
        height: 3.0,
        ..shown[0]
    }];
    assert!(allowance.admit(Some(ImageResync::Refused), resized, 59));
}

#[test]
fn workspace_recovery_requires_the_same_selected_live_endpoint() {
    let first = b"/run/eon/terminal-1.sock";
    let second = b"/run/eon/terminal-2.sock";

    assert!(retry_is_allowed(false, None, None));
    assert!(retry_is_allowed(true, Some((first, true)), Some(first)));
    assert!(!retry_is_allowed(true, Some((first, false)), Some(first)));
    assert!(!retry_is_allowed(true, Some((second, true)), Some(first)));
}

#[test]
fn only_supervised_orbit_busy_is_retryable() {
    let detail =
        "An earlier client still holds this terminal, or this window is not admitted yet; retrying";
    for supervised in [true, false] {
        let mut app = test_app(&["orbit.sock"], supervised.then_some("stdin-focus-v2"));
        app.column_views.push(TerminalView::new(None));
        app.handle_transport(TransportEvent::Server(ServerMessage::Busy));
        app.handle_view_transport(Some(0), TransportEvent::Server(ServerMessage::Busy));

        let status = app.status_for(false, app.presentation_candidate());
        let column = &app.column_views[0];
        assert_eq!(app.terminal.orbit_retry.deadline.is_some(), supervised);
        assert_eq!(column.orbit_retry.deadline.is_some(), supervised);
        if supervised {
            assert_eq!(status, format!("Orbit connection lost: {detail}"));
            assert!(matches!(
                column.model.connection(),
                ConnectionState::Lost { detail: actual } if actual == detail
            ));
        } else {
            assert_eq!(status, "Orbit already has an attached presentation client.");
            assert!(matches!(column.model.connection(), ConnectionState::Busy));
        }
    }
    assert!(!managed_busy_is_retryable(
        true,
        &TransportEvent::Server(ServerMessage::Accepted),
    ));
}

#[test]
fn protocol_and_terminal_failures_do_not_become_socket_retries() {
    for (code, suppressed) in [
        (FailureCode::InvalidInput, false),
        (FailureCode::Protocol, true),
        (FailureCode::Terminal, true),
    ] {
        assert_eq!(
            server_failure_suppresses_retry(&fail(code, "bounded")),
            suppressed
        );
    }
}

const EOF: &str = "Orbit closed the local session";

#[test]
fn retryable_loss_records_state_independently_of_retry_policy() {
    use ConnectionState::Lost;
    use FailureCode::{InvalidInput, Protocol, Terminal};
    let attached = || {
        let mut model = SessionModel::new();
        model.apply(ServerMessage::Attached).unwrap();
        model
    };
    let send_fail = |model: &mut SessionModel, code, detail: &str| {
        model.apply(fail(code, detail)).unwrap();
    };
    let mut suppressed = attached();
    send_fail(&mut suppressed, Terminal, "request rejected");
    let terminal = Some("Orbit terminal failure: request rejected");
    assert_eq!(suppressed.notice(), terminal);
    suppressed.apply(ServerMessage::Accepted).unwrap();
    assert_eq!(suppressed.notice(), None);
    send_fail(&mut suppressed, InvalidInput, "later rejected input");
    let invalid = Some("Orbit rejected input: later rejected input");
    assert_eq!(suppressed.notice(), invalid);

    let mut protocol = attached();
    send_fail(&mut protocol, Protocol, "invalid mouse coordinates");
    protocol.set_venus_notice(LocalNoticeSource::Input, "late local notice");
    let protocol_notice = Some("Orbit protocol failure: invalid mouse coordinates");
    let reset = "Cannot read from Orbit: connection reset";
    for (mut model, detail, retry_suppressed, notice) in [
        (suppressed, EOF, true, None),
        (protocol, EOF, true, protocol_notice),
        (attached(), reset, false, None),
    ] {
        let retry = apply_retryable_loss(&mut model, detail.into(), retry_suppressed);
        assert_eq!(retry, !retry_suppressed);
        assert!(matches!(model.connection(), Lost { detail: actual } if actual == detail));
        assert!(!model.is_attached());
        assert_eq!(model.notice(), notice);
    }
}

#[test]
fn attachment_revision_collision_waits_for_the_new_generation() {
    let mut presentation = PresentationState::default();
    let attachment_a = presentation.candidate(Some(1));
    presentation.publish(attachment_a);
    assert_eq!(presentation.presented_revision(), Some(1));

    presentation.invalidate();
    let attachment_b = presentation.candidate(Some(1));
    assert_ne!(attachment_b, attachment_a);
    assert_eq!(presentation.presented_revision(), None);

    presentation.publish(attachment_b);
    assert_eq!(presentation.presented_revision(), Some(1));
}

struct Reap(std::process::Child);
impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_peer_helper(socket: &std::path::Path, original: bool) -> Reap {
    let h = "application::tests::retry::replacement_peer_helper";
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", h, "--nocapture", "-q"]);
    cmd.env("EON_REPLACE_SOCK", socket);
    if original {
        cmd.env("EON_PEER_ORIGINAL", "1").stdin(Stdio::piped());
    }
    let mut child = Reap(cmd.stdout(Stdio::piped()).spawn().unwrap());
    let (rtx, ready) = std::sync::mpsc::channel();
    let out = io::BufReader::new(child.0.stdout.take().unwrap());
    thread::spawn(move || {
        for line in out.lines().map_while(std::result::Result::ok) {
            if line.ends_with("READY") {
                let _ = rtx.send(());
            }
        }
    });
    ready.recv_timeout(PEER_TIMEOUT).expect("helper READY");
    child
}

fn waking_app(
    sock: impl Into<OsString>,
    sup: bool,
) -> (Application, std::sync::mpsc::Receiver<()>) {
    let (tx, wakes) = std::sync::mpsc::channel();
    let mut args: Vec<OsString> = vec![sock.into()];
    let mode = sup.then(|| OsString::from("stdin-focus-v2"));
    if sup {
        args.insert(0, "--workspace".into());
    }
    let args = crate::launch::launch_arguments(args, mode).unwrap();
    let sink = EventSink(Arc::new(move |_| tx.send(()).is_ok() || true));
    (Application::new(args, sink), wakes)
}

fn wait_app(
    app: &mut Application,
    rx: &std::sync::mpsc::Receiver<()>,
    done: impl Fn(&Application) -> bool,
) {
    while !done(app) {
        rx.recv_timeout(PEER_TIMEOUT).unwrap();
        app.drain_transport_events(|_, _| unreachable!());
    }
}

fn send_frame(stream: &mut UnixStream, rev: u64) {
    let frame = ServerMessage::Frame(Box::new(crate::transport::tests::encodable_frame(rev)));
    for msg in [ServerMessage::Attached, frame] {
        let _ = stream.write_all(&session::encode_server_message(&msg).unwrap());
    }
}

#[test]
fn retry_distinguishes_same_endpoint_from_replacement() {
    use std::{fs, os::unix::fs::*};
    let peer = OrbitPeer::new("retry");
    let (mut app, wakes) = waking_app(&peer.socket, false);
    let rev = |a: &Application| a.terminal.model.scene().map(|s| s.revision);
    let due = |a: &Application| a.terminal.orbit_retry.deadline.is_some();
    for n in [1, 2] {
        if n == 1 {
            app.start_orbit(peer.socket.clone());
        } else {
            let meta = || fs::symlink_metadata(&peer.socket).unwrap();
            let before = (meta().mode(), meta().ctime(), meta().ctime_nsec());
            let perm = fs::Permissions::from_mode(before.0 ^ 0o040);
            fs::set_permissions(&peer.socket, perm).unwrap();
            assert_ne!((meta().mode(), meta().ctime(), meta().ctime_nsec()), before);
            app.retry_orbit(app.terminal.orbit_retry.deadline.unwrap());
        }
        let mut s = peer.accept();
        send_frame(&mut s, n);
        wait_app(&mut app, &wakes, |a| rev(a) == Some(n));
        assert!(app.terminal.model.is_attached() && app.terminal.orbit_retry.deadline.is_none());
        drop(s);
        wait_app(&mut app, &wakes, due);
    }
    fs::remove_file(&peer.socket).unwrap();
    let mut child = spawn_peer_helper(&peer.socket, false);
    app.retry_orbit(app.terminal.orbit_retry.deadline.unwrap());
    let done = |a: &Application| a.terminal.transport.is_none() || rev(a) == Some(3);
    wait_app(&mut app, &wakes, done);
    let status = child.0.wait().unwrap();
    assert_ne!(status.code(), Some(2), "replacement received Hello");
    assert!(status.success(), "replacement helper failed: {status}");
    let conn = app.terminal.model.connection();
    assert!(matches!(conn, ConnectionState::Replaced { .. }));
    assert_eq!(rev(&app), Some(2));
    assert_eq!(app.terminal.orbit_retry.deadline, None);
}

#[test]
fn replacement_after_peer_crash_shows_recovery_notice() {
    let peer = OrbitPeer::new("crash");
    let workspace = peer.socket.with_file_name("eon.sock");
    let endpoint = peer.socket.as_os_str().as_encoded_bytes().to_vec();
    let mut snap = busy_window_snapshot(endpoint.clone());
    snap.running.as_mut().unwrap().this.window = Some("w-0a1b2c3d".into());
    let snap_event = || WorkspaceEvent::Response(WorkspaceResponse::Snapshot(snap.clone()));
    std::fs::remove_file(&peer.socket).unwrap();
    let mut original = spawn_peer_helper(&peer.socket, true);
    let (mut app, wakes) = waking_app(workspace.clone(), true);
    install_noop_window(&mut app);
    app.handle_workspace(snap_event());
    assert_eq!(app.workspace_socket.as_deref(), Some(workspace.as_path()));
    assert_eq!(app.terminal.active_endpoint, Some(endpoint));
    let rev = |a: &Application| a.terminal.model.scene().map(|s| s.revision);
    let current = |a: &Application| a.terminal.model.current_scene().is_some();
    wait_app(&mut app, &wakes, current);
    let pin = app.terminal.endpoint_identity;
    assert_eq!(pin.map(|p| p.0), Some(original.0.id()));
    original.0.kill().unwrap();
    original.0.wait().unwrap();
    let due_at = |a: &Application| a.terminal.orbit_retry.deadline.is_some();
    wait_app(&mut app, &wakes, due_at);
    let due = app.terminal.orbit_retry.deadline.unwrap();
    std::fs::remove_file(&peer.socket).unwrap();
    let mut replacement = spawn_peer_helper(&peer.socket, false);
    app.retry_orbit(due);
    wait_app(&mut app, &wakes, |a| a.terminal.transport.is_none());
    let exit = replacement.0.wait().unwrap();
    assert_ne!(exit.code(), Some(2), "replacement received Hello");
    assert!(exit.success(), "replacement helper failed: {exit}");
    assert_eq!(app.terminal.endpoint_identity, pin);
    assert!(app.terminal.transport.is_none() && app.terminal.orbit_retry.deadline.is_none());
    assert_eq!(rev(&app), Some(1));
    assert!(!current(&app));
    assert!(!app.send(ClientMessage::ReturnToLive));
    let want = format!(
        "Orbit connection lost: Orbit endpoint at {} was replaced. Detach this window ({}), then \
         run `eon window attach w-0a1b2c3d`.",
        peer.socket.display(),
        detach_chord(&[]).unwrap()
    );
    assert_eq!(app.status(), want);
    app.handle_workspace(snap_event());
    assert!(app.terminal.transport.is_none() && app.terminal.orbit_retry.deadline.is_none());
    assert_eq!(app.status(), want);
}

#[test]
fn replacement_notice_names_only_this_launch_mode_recovery() {
    let replaced = |args: &[&str], mode| {
        let mut app = test_app(args, mode);
        app.handle_transport(TransportEvent::Replaced("R".into()));
        app
    };
    let step = |app: &Application| app.status().replace("Orbit connection lost: R. ", "");
    let supervised = Some("stdin-focus-v2");
    assert_eq!(step(&replaced(&["o"], None)), "Reopen Venus to reconnect.");
    // eonbase supervises Venus but hands it the Orbit socket, never a workspace.
    let socket = format!("/r/generations/{GENERATION_G7}/orbit.sock");
    let known = format!("Close this window, then run `eonbase attach {GENERATION_G7}`.");
    assert_eq!(step(&replaced(&[&socket], supervised)), known);
    let unknown = "Close this window, then run `eonbase attach`.";
    assert_eq!(step(&replaced(&["/r/x/o"], supervised)), unknown);
    // The default namespace has no window ID, so its generation names the window. The step
    // follows the shortcuts that work now, not those at the refusal.
    let mut app = test_app(&["--workspace", "w"], supervised);
    install_noop_window(&mut app);
    let mut snap = busy_window_snapshot(vec![]);
    let id = format!("w-{GENERATION_G7}");
    let chord = detach_chord(&[]).unwrap();
    let detach = format!("Detach this window ({chord}), then run `eon window attach {id}`.");
    // The unlock key is the live setting, here Alt+Shift+P.
    snap.input_lock.key = "KeyP".into();
    let unlock = detach.replace(
        "Detach",
        &format!("Unlock input ({}), detach", chord.replace('D', "P")),
    );
    let reload = format!("Run `eon window reload {id}` in another pane of this window.");
    let event = |s: &Snapshot| WorkspaceEvent::Response(WorkspaceResponse::Snapshot(s.clone()));
    app.handle_workspace(event(&snap));
    app.handle_transport(TransportEvent::Replaced("R".into()));
    let mut check = |snap: &Snapshot, want: &str| {
        app.native_requests.redraw = false;
        app.handle_workspace(event(snap));
        assert!(app.native_requests.redraw);
        assert_eq!(step(&app), want);
    };
    snap.input_locked = true;
    check(&snap, &unlock);
    snap.input_locked = false;
    check(&snap, &detach);
    show_test_popup(&mut snap);
    snap.tabs[0].selected_popup = None;
    if let PopupKey::Bound(shortcut) = &mut snap.entries[1].shortcut {
        shortcut.key = "KeyD".into();
    }
    check(&snap, &reload);
    snap.input_locked = true;
    check(&snap, &reload);
}

#[test]
fn replacement_peer_helper() {
    if let Ok(socket) = std::env::var("EON_REPLACE_SOCK") {
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        println!("READY");
        let mut stream = OrbitPeer::accept_stream(&listener);
        if std::env::var("EON_PEER_ORIGINAL").is_ok() {
            assert_eq!(OrbitPeer::read(&stream), ClientMessage::Hello);
            send_frame(&mut stream, 1);
            let _ = io::stdin().read(&mut [0u8; 1]);
        } else if stream.read(&mut [0u8; 4]).unwrap() > 0 {
            send_frame(&mut stream, 3);
            std::process::exit(2);
        }
    }
}

#[test]
fn visible_pane_role_swaps_preserve_endpoint_pin_and_retry_state() {
    use eon_workspace_protocol::v53::Response::Snapshot;
    let peer = OrbitPeer::new("col");
    let p1 = b"/tmp/p1.sock".to_vec();
    let p2 = peer.socket.as_os_str().as_encoded_bytes().to_vec();
    let mut snap = busy_window_snapshot(p1.clone());
    let mut col = snap.tabs[0].columns[0].clone();
    (col.panes[0].id, col.panes[0].endpoint, col.expanded) = ("p2".into(), p2.clone(), "p2".into());
    snap.tabs[0].columns.push(col);
    let (mut app, wakes) = waking_app("/tmp/w.sock", true);
    app.workspace_model.apply(Snapshot(snap.clone()));
    app.terminal.active_endpoint = Some(p1);
    app.terminal.active_endpoint_live = true;
    app.reconcile_column_views();
    let mut attached = peer.accept();
    send_frame(&mut attached, 1);
    wait_app(&mut app, &wakes, |a| {
        a.column_views[0].endpoint_identity.is_some()
    });
    let (now, pin1) = (Instant::now(), Some(PeerIdentity(11, 101)));
    let pin2 = app.column_views[0].endpoint_identity;
    app.terminal.endpoint_identity = pin1;
    app.column_views[0].transport = None;
    drop(attached);
    app.terminal.orbit_retry.schedule(now);
    app.column_views[0].orbit_retry.schedule(now);
    let due = app.terminal.orbit_retry.deadline;
    snap.tabs[0].selected_pane = Some("p2".into());
    app.workspace_model.apply(Snapshot(snap));
    app.set_orbit_attachment(Some(p2.clone()), true);
    app.reconcile_column_views();
    let (t, c) = (&app.terminal, &app.column_views[0]);
    assert_eq!((t.endpoint_identity, t.orbit_retry.deadline), (pin2, due));
    assert_eq!((c.endpoint_identity, c.orbit_retry.deadline), (pin1, due));
    app.retry_orbit(due.unwrap());
    let mut busy = peer.accept();
    busy.write_all(&session::encode_server_message(&ServerMessage::Busy).unwrap())
        .unwrap();
    drop(busy);
    wait_app(&mut app, &wakes, |a| a.terminal.transport.is_none());
    assert_eq!(
        app.terminal.model.connection(),
        &ConnectionState::Lost {
            detail: MANAGED_BUSY_RETRY_DETAIL.into(),
        }
    );
    assert!(app.terminal.orbit_retry.deadline.is_some());
    assert_eq!(app.terminal.endpoint_identity, pin2);
    let column = &mut app.column_views[0];
    column.orbit_socket = Some("p1.sock".into());
    column.retry_suppressed = true;
    column.pending_return_to_live = true;
    let epoch = app.presentation.epoch;
    let _capture = Transport::capture_next();
    app.input
        .commit_key(PhysicalKey::Code(KeyCode::KeyA), ElementState::Pressed);
    app.advance_deadlines(due.unwrap());
    let column = &mut app.column_views[0];
    assert!(column.transport.is_some());
    assert!(!column.retry_suppressed);
    assert_eq!(column.endpoint_identity, pin1);
    column.model.apply(ServerMessage::Attached).unwrap();
    let frame = ServerMessage::Frame(Box::new(crate::transport::tests::encodable_frame(1)));
    column.model.apply(frame).unwrap();
    let background = |a: &Application| a.workspace_model.column_backgrounds(false, None)[0];
    assert_eq!(background(&app), None);
    install_noop_window(&mut app);
    app.defer_refresh = true;
    app.refresh_pending = false;
    app.native_requests.redraw = false;
    app.handle_view_transport(Some(0), TransportEvent::Server(ServerMessage::Accepted));
    assert_eq!(app.presentation.epoch, epoch);
    assert_eq!(app.input.held_keys(), 1);
    assert!(app.native_requests.redraw);
    assert!(!app.refresh_pending);
    assert!(background(&app).is_some());
    app.handle_view_transport(Some(0), TransportEvent::InvalidInput("bad".into()));
    let column = &app.column_views[0];
    assert!(column.pending_return_to_live);
    assert_eq!(
        column.model.notice(),
        Some("Venus could not encode input: bad")
    );
    let protocol_fail = TransportEvent::Server(fail(FailureCode::Protocol, "bad"));
    app.handle_view_transport(Some(0), protocol_fail);
    app.handle_view_transport(Some(0), TransportEvent::RetryableLoss("drop".into()));
    let column = &app.column_views[0];
    assert!(column.transport.is_none());
    assert_eq!(column.orbit_retry.deadline, None);
    assert_eq!(column.model.notice(), Some("Orbit protocol failure: bad"));
    app.set_orbit_attachment(Some(p2), false);
    assert_eq!(app.terminal.endpoint_identity, None);
}

#[test]
fn deliberate_popup_close_defers_orbit_loss_without_hiding_failures() {
    use {
        ConnectionState::Lost, TransportEvent::Server, WorkspaceEvent::*, chrome::JumpRig,
        eon_workspace_protocol::v53::Failure,
    };
    let base = busy_window_snapshot(b"/p1".to_vec());
    let mut shown = base.clone();
    show_test_popup(&mut shown);
    let toggle = invoke_popup(&shown, "files", true).unwrap();
    let focus_action = invoke_popup(&shown, "files", false).unwrap();
    let dismiss = heading_request(&shown, HeadingAction::HidePopup).unwrap();
    let WorkspaceAction::DismissPopup(target) = &dismiss else {
        unreachable!()
    };
    let setup = |attached: bool, action: &WorkspaceAction| {
        let mut app = test_app(&["--workspace", "eon.sock"], Some("stdin-focus-v2"));
        let (ws, _rx) = WorkspaceTransport::capture();
        app.workspace_transport = Some(ws);
        install_noop_window(&mut app);
        let _orbit = Transport::capture_next();
        app.handle_workspace(Response(WorkspaceResponse::Snapshot(shown.clone())));
        if attached {
            app.handle_transport(Server(ServerMessage::Attached));
            app.presentation
                .publish(app.presentation.candidate(Some(1)));
        }
        assert_eq!(app.queue_workspace_ticket(action.clone()), Some(0));
        app
    };

    let loss = |detail: &str| TransportEvent::RetryableLoss(detail.into());
    let reset = "Cannot read from Orbit: socket reset";
    // A quick close can end Orbit's session before Venus reads `Attached`.
    for (attached, detail) in [(true, EOF), (false, EOF), (false, reset)] {
        let lost = format!("Orbit connection lost: {detail}");
        let answer = |ticket, accepted, popup| Answered {
            ticket,
            accepted,
            popup,
        };
        let kept = answer(0, true, Some((shown.workspace.clone(), target.clone())));
        let refused = Response(WorkspaceResponse::Failure(Failure {
            checkpoint: None,
            code: "refused".into(),
            detail: "busy".into(),
        }));
        let unavailable = Unavailable {
            notice: "queue full".into(),
            detail: None,
        };
        let late = vec![answer(0, true, None), refused.clone()];
        let rejection = vec![refused, answer(0, false, None)];
        let overflow = || AnswersLostThrough(0);
        let dropped = vec![unavailable, overflow()];
        for (action, events, notice) in [
            (&toggle, vec![PopupClosed(1), answer(0, true, None)], ""),
            (&dismiss, vec![answer(0, true, None), PopupClosed(1)], ""),
            (&dismiss, vec![PopupClosed(1), answer(9, false, None)], ""),
            (&dismiss, vec![kept], &lost),
            (&dismiss, rejection, "Eon refused: busy"),
            (&dismiss, dropped, "queue full"),
            (&dismiss, late, "Eon refused: busy"),
            (&dismiss, vec![answer(0, false, None)], &lost),
            (&dismiss, vec![PopupClosed(1), overflow()], &lost),
        ] {
            for (before, after) in [(vec![], events.clone()), (events, vec![])] {
                let mut app = setup(attached, action);
                app.apply_workspace_events(before);
                app.handle_transport(loss(detail));
                let (ws, view) = (&app.workspace_model, &app.terminal);
                let focus = keyboard_focus_report(true, WorkspaceFocus::Terminal, false, ws, view);
                assert!(focus.terminal.is_none() && view.model.image_attachment().is_none());
                assert!(matches!(view.model.connection(), Lost { detail: d } if d == detail));
                if !after.is_empty() {
                    assert!(app.status().is_empty() && view.orbit_retry.deadline.is_none());
                }
                app.apply_workspace_events(after);
                assert_eq!(app.status(), notice, "{action:?}");
                if notice.is_empty() {
                    assert_eq!(app.presentation.popup_close.is_some(), attached);
                    assert!(app.terminal.orbit_retry.deadline.is_none());
                    let _orbit = JumpRig::attach_to(&mut app, base.clone());
                    assert!(app.status().is_empty());
                    assert!(app.terminal.active_endpoint.as_deref() == Some(b"/p1"));
                    app.handle_transport(loss(detail));
                    assert_eq!(app.status(), lost);
                }
                assert!(app.terminal.orbit_retry.deadline.is_some());
            }
        }
    }

    let busy = MANAGED_BUSY_RETRY_DETAIL;
    for (attached, action, detail) in [(true, &focus_action, EOF), (false, &dismiss, busy)] {
        let mut app = setup(attached, action);
        app.handle_transport(loss(detail));
        assert_eq!(app.status(), format!("Orbit connection lost: {detail}"));
        assert!(app.terminal.orbit_retry.deadline.is_some());
    }
    let protocol = || fail(FailureCode::Protocol, "bad");
    for (attached, failure) in [
        (true, ServerMessage::Attached),
        (true, protocol()),
        (false, protocol()),
    ] {
        let mut app = setup(attached, &dismiss);
        app.handle_transport(Server(failure));
        let shown = app.status();
        app.handle_transport(loss(EOF));
        assert!(!shown.is_empty() && app.status() == shown);
        assert!(app.terminal.orbit_retry.deadline.is_none());
    }
}

#[test]
fn refresh_after_stale_dismissal_restores_loss_reporting_for_kept_popup() {
    let mut shown = busy_window_snapshot(b"/p1".to_vec());
    show_test_popup(&mut shown);
    shown.tabs[0].columns.clear();
    shown.tabs[0].selected_pane = None;
    shown.busy = None;
    let dismiss = heading_request(&shown, HeadingAction::HidePopup).unwrap();
    let refresh = || WorkspaceEvent::Response(WorkspaceResponse::Snapshot(shown.clone()));
    let unreachable = || WorkspaceEvent::Unavailable {
        notice: "Eon is away".into(),
        detail: None,
    };
    let eof = || TransportEvent::RetryableLoss(EOF.into());
    let lost = format!("Orbit connection lost: {EOF}");

    // With two closes, the answer to the older one leaves the newer one pending.
    for (closes, loss_pending, next, status) in [
        (1, true, refresh(), &*lost),
        (1, false, refresh(), &lost),
        (1, true, unreachable(), "Eon is away"),
        (1, true, WorkspaceEvent::AnswersLostThrough(0), &lost),
        (2, true, refresh(), ""),
        (2, true, unreachable(), "Eon is away"),
    ] {
        let mut app = test_app(&["--workspace", "eon.sock"], Some("stdin-focus-v2"));
        let (ws, _rx) = WorkspaceTransport::capture();
        app.workspace_transport = Some(ws);
        install_noop_window(&mut app);
        let _orbit = chrome::JumpRig::attach_to(&mut app, shown.clone());
        for ticket in 0..closes {
            assert_eq!(app.queue_workspace_ticket(dismiss.clone()), Some(ticket));
        }
        app.handle_workspace(refresh());
        if loss_pending {
            app.handle_transport(eof());
        }
        // Hide overflow suppresses the stale snapshot, leaving only the acknowledgement.
        app.handle_workspace(WorkspaceEvent::Answered {
            ticket: 0,
            accepted: true,
            popup: None,
        });
        assert!(app.status().is_empty() && app.terminal.orbit_retry.deadline.is_none());
        app.handle_workspace(next);
        if !loss_pending {
            app.handle_transport(eof());
        }
        assert_eq!(app.status(), status);
        assert_eq!(app.terminal.orbit_retry.deadline.is_some(), closes == 1);
    }
}
