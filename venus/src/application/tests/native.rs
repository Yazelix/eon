fn focus_report(window_focused: bool) -> FocusReport {
    FocusReport {
        window_focused,
        terminal: None,
    }
}

fn focus_frame(window_focused: bool) -> Vec<u8> {
    eon_workspace_protocol::v53::encode_focus_report(&focus_report(window_focused)).unwrap()
}

use super::*;
use crate::launch;
#[test]
fn renderer_failure_uses_non_gpu_diagnostics_until_success() {
    let failure = "Venus renderer failure: the Venus glyph atlas is full";
    let mut notice = Some(failure.to_owned());
    assert_eq!(
        window_title(Some("Orbit title"), notice.as_deref()),
        failure
    );

    assert!(notice.take().is_some());
    assert_eq!(
        window_title(Some("Orbit title"), notice.as_deref()),
        "Orbit title"
    );
    assert_eq!(window_title(Some(""), None), "Venus");
}

#[test]
fn presentation_control_emits_complete_commands_then_exit() {
    let mut events = Vec::new();

    run_presentation_control(&b"ignored\npresent\npart"[..], |event| {
        events.push(match event {
            UserEvent::Present => "present",
            UserEvent::Exit => "exit",
            _ => panic!("unexpected presentation control event"),
        });
        true
    });

    assert_eq!(events, ["present", "exit"]);
}

/// A writer that names each write as it begins, then holds it until the test
/// releases it.
struct GatedWriter {
    started: std::sync::mpsc::Sender<Vec<u8>>,
    release: std::sync::mpsc::Receiver<()>,
}

impl Write for GatedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.started.send(bytes.to_vec()).unwrap();
        self.release.recv().unwrap();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn keyboard_focus_projection_tracks_ownership_attachments_and_coalesces() {
    let mut snapshot = super::chrome::stack_snapshot(&[&["p1", "p2"]]);
    let mut workspace = WorkspaceModel::default();
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    let mut view = TerminalView::new(None);
    view.active_endpoint = Some(b"/tmp/p1.sock".to_vec());
    view.active_endpoint_live = true;
    view.model.apply(ServerMessage::Attached).unwrap();
    let mailbox = Arc::new(FocusMailbox::default());
    let reporter = FocusReporter {
        mailbox: Arc::clone(&mailbox),
    };
    for (native, focus, dialog, expected) in [
        (true, WorkspaceFocus::Terminal, false, Some("session-p1")),
        (false, WorkspaceFocus::Terminal, false, None),
        (true, WorkspaceFocus::Tabs, false, None),
        (true, WorkspaceFocus::Panes, false, None),
        (true, WorkspaceFocus::Sidebar, false, None),
        (
            true,
            WorkspaceFocus::Header(WorkspaceHeaderControl::NewTab),
            false,
            None,
        ),
        (true, WorkspaceFocus::Terminal, true, None),
    ] {
        let report = keyboard_focus_report(native, focus, dialog, &workspace, &view);
        assert_eq!(report.window_focused, native);
        assert_eq!(
            report.terminal.as_deref(),
            expected,
            "{focus:?}, dialog={dialog}"
        );
        reporter.report(report);
    }
    let project = |workspace: &WorkspaceModel, view: &TerminalView| {
        keyboard_focus_report(true, WorkspaceFocus::Terminal, false, workspace, view)
    };
    view.model.prepare_reconnect();
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "detached attachment"
    );
    view.model.apply(ServerMessage::Attached).unwrap();
    view.active_endpoint = None;
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "missing endpoint"
    );
    view.active_endpoint = Some(b"/tmp/p1.sock".to_vec());
    snapshot.tabs[0].columns[0].panes[0].live = false;
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "offline pane"
    );
    snapshot.tabs[0].columns[0].panes[0].live = true;
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    workspace.mark_unavailable("supervisor unavailable", false);
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "unavailable workspace"
    );
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));

    snapshot.tabs[0].selected_pane = Some("p2".into());
    snapshot.tabs[0].columns[0].expanded = "p2".into();
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "stale pane attachment"
    );
    view.active_endpoint = Some(b"/tmp/p2.sock".to_vec());
    let pane = project(&workspace, &view);
    assert_eq!(pane.terminal.as_deref(), Some("session-p2"));
    reporter.report(pane);

    super::show_test_popup(&mut snapshot);
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "popup not attached yet"
    );
    view.active_endpoint = Some(b"/tmp/popup.sock".to_vec());
    let popup = project(&workspace, &view);
    assert_eq!(popup.terminal.as_deref(), Some("popup-session"));
    reporter.report(popup);
    snapshot.tabs[0].selected_popup = None;
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "hidden popup attachment"
    );
    view.active_endpoint = Some(b"/tmp/p2.sock".to_vec());
    assert_eq!(
        project(&workspace, &view).terminal.as_deref(),
        Some("session-p2")
    );

    let mut second = super::chrome::stack_snapshot(&[&["p3"]]).tabs.remove(0);
    second.id = "t2".into();
    snapshot.tabs.push(second);
    snapshot.active_tab = "t2".into();
    workspace.apply(eon_workspace_protocol::v53::Response::Snapshot(snapshot));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "stale tab attachment"
    );
    view.active_endpoint = Some(b"/tmp/p3.sock".to_vec());
    let latest = project(&workspace, &view);
    assert_eq!(latest.terminal.as_deref(), Some("session-p3"));
    reporter.report(latest.clone());

    // The actual writer emits only the latest projected state queued before it runs.
    let (started, frames) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        send_focus(
            &mailbox,
            GatedWriter {
                started,
                release: held,
            },
        )
    });
    let bytes = frames.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        eon_workspace_protocol::v53::decode_focus_report(&bytes).unwrap(),
        latest
    );
    drop(reporter);
    release.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(frames.try_recv().is_err(), "an obsolete focus was emitted");
}

#[test]
fn focus_writer_keeps_latest_without_blocking_native_reporting() {
    let mailbox = Arc::new(FocusMailbox::default());
    let reporter = FocusReporter {
        mailbox: Arc::clone(&mailbox),
    };
    let (started, writes) = std::sync::mpsc::channel();
    let (release, held) = std::sync::mpsc::channel();
    let worker = {
        let mailbox = Arc::clone(&mailbox);
        thread::spawn(move || {
            send_focus(
                &mailbox,
                GatedWriter {
                    started,
                    release: held,
                },
            )
        })
    };
    let frame = || {
        writes
            .recv_timeout(Duration::from_secs(10))
            .expect("a focus write began")
    };

    reporter.report(focus_report(true));
    assert_eq!(frame(), focus_frame(true));
    // While that write is held, reports return at once and keep only the
    // latest focus.
    let (returned, reported) = std::sync::mpsc::channel();
    thread::spawn(move || {
        reporter.report(focus_report(true));
        reporter.report(focus_report(false));
        returned.send(reporter).unwrap();
    });
    let reporter = reported
        .recv_timeout(Duration::from_secs(10))
        .expect("a report waited for the held write");
    assert_eq!(mailbox.lock().focused, Some(focus_report(false)));
    release.send(()).unwrap();
    assert_eq!(frame(), focus_frame(false));
    release.send(()).unwrap();

    // A repeated focus writes nothing once taken.
    reporter.report(focus_report(false));
    while mailbox.lock().focused.is_some() {
        thread::yield_now();
    }
    reporter.report(focus_report(true));
    assert_eq!(frame(), focus_frame(true), "a repeated focus was written");
    release.send(()).unwrap();
    let terminal_focus = FocusReport {
        window_focused: true,
        terminal: Some("terminal-7".into()),
    };
    reporter.report(terminal_focus.clone());
    assert_eq!(
        eon_workspace_protocol::v53::decode_focus_report(&frame()).unwrap(),
        terminal_focus
    );
    release.send(()).unwrap();
    drop(reporter);
    worker.join().unwrap().unwrap();
}

/// A writer that is interrupted before each write and then takes at most
/// three bytes, sending what it holds after each.
struct ShortWriter {
    written: Vec<u8>,
    interrupted: bool,
    progress: std::sync::mpsc::Sender<Vec<u8>>,
}

impl Write for ShortWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.interrupted = !self.interrupted;
        if self.interrupted {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let count = bytes.len().min(3);
        self.written.extend_from_slice(&bytes[..count]);
        self.progress.send(self.written.clone()).unwrap();
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn interrupted_and_short_focus_writes_still_send_complete_frames() {
    let mailbox = Arc::new(FocusMailbox::default());
    let reporter = FocusReporter {
        mailbox: Arc::clone(&mailbox),
    };
    let (progress, written) = std::sync::mpsc::channel();
    let worker = {
        let mailbox = Arc::clone(&mailbox);
        thread::spawn(move || {
            send_focus(
                &mailbox,
                ShortWriter {
                    written: Vec::new(),
                    interrupted: false,
                    progress,
                },
            )
        })
    };
    let until = |length: usize| loop {
        let written = written
            .recv_timeout(Duration::from_secs(10))
            .expect("a focus write progressed");
        if written.len() >= length {
            return written;
        }
    };
    reporter.report(focus_report(true));
    assert_eq!(until(focus_frame(true).len()), focus_frame(true));
    reporter.report(focus_report(false));
    assert_eq!(
        until(2 * focus_frame(true).len()),
        [focus_frame(true), focus_frame(false)].concat()
    );
    drop(reporter);
    worker.join().unwrap().unwrap();
}

#[test]
fn a_failed_focus_report_closes_only_its_direction() {
    let (venus, mut eon) = UnixStream::pair().unwrap();
    // Fill the return direction so that the report's write times out.
    venus
        .set_write_timeout(Some(Duration::from_millis(1)))
        .unwrap();
    let mut filled = 0;
    while let Ok(count) = (&venus).write(&[0; 4096]) {
        filled += count;
    }
    let mailbox = Arc::new(FocusMailbox::default());
    let reporter = FocusReporter {
        mailbox: Arc::clone(&mailbox),
    };
    reporter.report(focus_report(true));
    let output = venus.try_clone().unwrap();
    thread::spawn(move || report_focus(&mailbox, output))
        .join()
        .unwrap();

    // Eon reads what was written, then the end of reports.
    eon.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut returned = Vec::new();
    eon.read_to_end(&mut returned).unwrap();
    assert_eq!(returned, vec![0; filled]);
    // Presentation control still reads Eon's commands.
    eon.write_all(b"present\n").unwrap();
    let mut command = [0; 8];
    (&venus).read_exact(&mut command).unwrap();
    assert_eq!(&command, b"present\n");
    drop(reporter);
}

#[test]
fn focus_reporting_follows_admission() {
    // What Venus writes on its stdout, given how many frames it should hold.
    let admit = |admission, workspace, focused| {
        let (mut venus, mut eon) = UnixStream::pair().unwrap();
        eon.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let reporter = admit_presentation(&mut venus, admission, workspace, focused).unwrap();
        let mut written = vec![
            0;
            usize::from(admission) * 8
                + usize::from(workspace) * focus_frame(focused).len()
        ];
        eon.read_exact(&mut written).unwrap();
        let reports = reporter.is_some();
        drop((reporter, venus));
        eon.read_to_end(&mut written).unwrap();
        (written, reports)
    };
    // A focus that arrived before admission is reported after readiness.
    assert_eq!(
        admit(true, true, true),
        ([b"ready-v1".to_vec(), focus_frame(true)].concat(), true)
    );
    assert_eq!(
        admit(false, true, false),
        (focus_frame(false).to_vec(), true)
    );
    // eonbase reports readiness alone, or nothing.
    assert_eq!(admit(true, false, true), (b"ready-v1".to_vec(), false));
    assert_eq!(admit(false, false, true), (Vec::new(), false));

    // Failed readiness starts no reports.
    let (mut venus, eon) = UnixStream::pair().unwrap();
    drop(eon);
    assert!(admit_presentation(&mut venus, true, true, true).is_err());
}

#[test]
fn blinking_starts_with_a_complete_visible_phase_after_idle() {
    let now = Instant::now();
    let mut visible = false;
    let mut deadline = Some(now);

    assert!(!update_blink(false, &mut visible, &mut deadline, now));
    assert_eq!((visible, deadline), (true, None));
    assert!(!update_blink(true, &mut visible, &mut deadline, now));
    assert_eq!((visible, deadline), (true, Some(now + BLINK_INTERVAL)));
}

#[test]
fn occlusion_stops_blinking_until_a_fresh_visible_phase_on_reveal() {
    let args = launch::launch_arguments(["orbit.sock".into()], None).unwrap();
    let mut app = Application::new(args, EventSink(Arc::new(|_| true)));
    super::install_noop_window(&mut app);
    let mut frame = text_frame("", "x", (1, 1));
    frame.rows[0].cells[0].style.blink = true;
    let model = &mut app.terminal.model;
    model.apply(ServerMessage::Attached).unwrap();
    model.apply(ServerMessage::Frame(Box::new(frame))).unwrap();

    let start = Instant::now();
    app.advance_deadlines(start);
    let off = start + BLINK_INTERVAL;
    app.advance_deadlines(off);
    assert!(!app.blink_visible);

    app.handle_window_event(WindowEvent::Occluded(true));
    assert_eq!((app.blink_visible, app.next_blink), (true, None));
    app.handle_window_event(WindowEvent::Occluded(false));
    let reveal = off + BLINK_INTERVAL / 2;
    app.advance_deadlines(reveal);
    assert_eq!(app.next_blink, Some(reveal + BLINK_INTERVAL));
    assert!(app.blink_visible);

    app.handle_window_event(WindowEvent::Occluded(true));
    app.advance_deadlines(reveal + BLINK_INTERVAL);
    assert_eq!((app.blink_visible, app.next_blink), (true, None));
}

#[test]
fn spinner_turns_at_most_ten_times_a_second_and_only_while_shown() {
    let now = Instant::now();
    let mut deadline = None;

    assert!(!update_spinner(true, &mut deadline, now));
    let late = now + SPINNER_INTERVAL * 3;
    assert!(update_spinner(true, &mut deadline, late));
    assert_eq!(deadline, Some(late + SPINNER_INTERVAL));
    assert!(!update_spinner(
        true,
        &mut deadline,
        late + SPINNER_INTERVAL - Duration::from_millis(1)
    ));
    assert!(!update_spinner(false, &mut deadline, late));
    assert_eq!(deadline, None);

    // Polled every millisecond for two seconds, the badge steps every 100 ms: ten frames, one
    // braille cycle, a second.
    let turns = (0..=2000u64)
        .filter(|&ms| update_spinner(true, &mut deadline, now + Duration::from_millis(ms)))
        .collect::<Vec<_>>();
    assert_eq!(turns.len(), 20);
    assert!(turns.windows(2).all(|pair| pair[1] - pair[0] == 100));
}

#[test]
fn ime_requires_current_attached_terminal_but_always_cleans_up() {
    assert!(!ime_allowed(false, WorkspaceFocus::Terminal, true));
    assert!(!ime_allowed(true, WorkspaceFocus::Panes, true));
    assert!(!ime_allowed(true, WorkspaceFocus::Terminal, false));
    assert!(ime_allowed(true, WorkspaceFocus::Terminal, true));
    assert!(ime_reaches_terminal(false, &Ime::Disabled));
    assert!(!ime_reaches_terminal(false, &Ime::Commit("ignored".into())));
    assert!(ime_reaches_terminal(true, &Ime::Commit("accepted".into())));
}

#[test]
fn gpu_loss_withdraws_terminal_text_from_a_live_attachment() {
    use orbit_protocol::Screen;

    let orbit = super::OrbitPeer::new("loss");
    let mut app = Application::new(
        launch::launch_arguments([orbit.socket.clone().into_os_string()], None).unwrap(),
        EventSink(Arc::new(|_| true)),
    );
    app.start_orbit(orbit.socket.clone());
    let stream = orbit.accept();
    let frame = |revision| frame(revision, Screen::Primary);
    let resize = |width| WindowEvent::Resized(PhysicalSize::new(width, 600));
    super::install_noop_window(&mut app);
    app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
    app.route_window_event(WindowEvent::Focused(true));

    let key = |action, text| super::terminal_test_key(session::PhysicalKey::X, action, text);
    let press = key(session::KeyAction::Press, Some("x"));
    let text_through_marker =
        |app: &mut Application| super::terminal_input_through_marker(app, &stream);
    let ime = |text: &str| WindowEvent::Ime(Ime::Commit(text.into()));
    assert!(!app.presentation.has_presented_geometry());
    app.send(press.clone());
    app.route_window_event(ime("界"));

    app.handle_transport(frame(1));
    app.presentation
        .publish(app.presentation.candidate(Some(1)));
    app.handle_transport(frame(2));
    assert_eq!(app.presentation.presented_revision(), Some(1));
    app.send(press.clone());

    app.route_window_event(resize(961));
    assert!(!app.presentation.has_presented_geometry());
    app.send(press.clone());
    let before = text_through_marker(&mut app);
    assert!(
        matches!(&before[..], [first, ClientMessage::Key(commit), before_repaint, withdrawn]
        if [first, before_repaint, withdrawn].iter().all(|key| *key == &press)
            && commit.text.as_deref() == Some("界"))
    );

    app.route_window_event(WindowEvent::Ime(Ime::Preedit("x".into(), None)));
    assert!(app.begin_paste());
    let state = app.window.as_ref().unwrap();
    state.renderer.lose_device_for_test();
    app.refresh_client_view();
    assert!(app.reading_paste && app.paste_target.is_none());
    let notice = app.terminal.model.notice().map(str::to_owned);
    assert!(!app.begin_paste());
    assert_eq!(app.terminal.model.notice(), notice.as_deref());
    app.route_window_event(WindowEvent::Focused(false));
    app.route_window_event(WindowEvent::Focused(true));
    app.handle_transport(frame(3));
    app.route_window_event(resize(962));
    app.refresh_client_view();
    assert!(app.terminal.model.is_attached());
    app.send(key(session::KeyAction::Release, None));
    app.route_window_event(ime("落"));
    assert!(!app.send(ClientMessage::Paste(b"late".to_vec())));
    assert_eq!(
        text_through_marker(&mut app),
        [],
        "terminal text leaked after loss"
    );
    assert_eq!(app.window.as_ref().unwrap().native.ime_area.get(), None);
    app.route_window_event(WindowEvent::CloseRequested);
    assert!(app.native_requests.exit);
}

#[test]
fn native_ime_refreshes_only_for_changed_composition_or_notice() {
    let mut input = InputState::default();
    let mut model = SessionModel::new();
    let mut apply = |event| native_ime_message(&mut input, &mut model, event);
    assert_eq!(apply(Ime::Enabled), (None, false));
    assert_eq!(apply(Ime::Preedit(String::new(), None)), (None, false));
    assert_eq!(apply(Ime::Preedit("界".into(), None)), (None, true));
    assert_eq!(
        apply(Ime::Preedit("界".into(), Some((0, 3)))),
        (None, false)
    );
    assert_eq!(apply(Ime::Preedit(String::new(), None)), (None, true));
    assert_eq!(apply(Ime::Preedit(String::new(), None)), (None, false));
    assert_eq!(apply(Ime::Commit(String::new())), (None, false));
    assert_eq!(apply(Ime::Preedit("界".into(), None)), (None, true));
    assert!(matches!(
        apply(Ime::Commit("界".into())),
        (Some(ClientMessage::Key(_)), true)
    ));
    assert_eq!(apply(Ime::Disabled), (None, false));
    assert_eq!(apply(Ime::Preedit("界".into(), None)), (None, true));
    assert_eq!(apply(Ime::Disabled), (None, true));
}

#[test]
fn rejected_native_ime_commit_uses_the_input_notice_owner() {
    let mut input = InputState::default();
    let mut model = SessionModel::new();
    let rejected = "x".repeat(session::MAX_KEY_TEXT_BYTES + 1);

    assert_eq!(
        native_ime_message(&mut input, &mut model, Ime::Commit(rejected.clone())),
        (None, true)
    );
    assert_eq!(
        model.notice(),
        Some(
            "Venus could not encode input: native input method commit is not accepted semantic key text"
        )
    );
    assert_eq!(
        native_ime_message(&mut input, &mut model, Ime::Commit(rejected)),
        (None, false)
    );

    assert!(matches!(
        native_ime_message(&mut input, &mut model, Ime::Commit("界".into())),
        (Some(ClientMessage::Key(_)), false)
    ));
    assert!(model.clear_venus_notice(LocalNoticeSource::Input));
    assert_eq!(model.notice(), None);
}

#[test]
fn orbit_focus_requires_window_and_terminal_focus() {
    assert!(terminal_focused(true, WorkspaceFocus::Terminal));
    assert!(!terminal_focused(false, WorkspaceFocus::Terminal));
    assert!(!terminal_focused(true, WorkspaceFocus::Tabs));
    assert!(!terminal_focused(true, WorkspaceFocus::Panes));
}

#[test]
fn orbit_focus_follows_column_and_popup_switches() {
    use super::chrome::JumpRig;
    use eon_workspace_protocol::v53::Response;
    use session::FocusEvent::{Gained, Lost};

    // Helix reloads files changed on disk when its terminal regains focus (eon-laoe4), so the
    // terminal that loses the selection sees Lost and the one that gains it sees Gained.
    let [gained, lost] = [Gained, Lost].map(|event| vec![ClientMessage::Focus(event)]);
    let switched = (lost.clone(), gained.clone());
    let args = launch::launch_arguments(["orbit.sock".into()], None).unwrap();
    let mut app = Application::new(args, EventSink(Arc::new(|_| true)));
    super::install_noop_window(&mut app);
    let (workspace, _queued) = WorkspaceTransport::capture();
    app.workspace_transport = Some(workspace);
    let focus = |orbit: &std::sync::mpsc::Receiver<ClientMessage>| {
        let sent = orbit.try_iter();
        sent.filter(|message| matches!(message, ClientMessage::Focus(_)))
            .collect::<Vec<_>>()
    };
    let mut snapshot = super::chrome::stack_snapshot(&[&["p1"]]);
    let mut current = JumpRig::attach_to(&mut app, snapshot.clone());
    app.route_window_event(WindowEvent::Focused(true));
    assert_eq!(focus(&current), gained);

    // Another visible column keeps its view, so switching columns swaps views without reattaching.
    let mut columns = super::chrome::stack_snapshot(&[&["p1"], &["p2"]]);
    let mut other = Transport::capture_next();
    let show = |app: &mut Application, snapshot: &Snapshot| {
        app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            snapshot.clone(),
        )));
    };
    show(&mut app, &columns);
    app.handle_view_transport(Some(0), TransportEvent::Server(ServerMessage::Attached));
    assert_eq!(focus(&other), lost, "an unselected column lacks focus");
    for pane in ["p2", "p1"] {
        columns.tabs[0].selected_pane = Some(pane.into());
        show(&mut app, &columns);
        assert_eq!((focus(&current), focus(&other)), switched, "{pane}");
        std::mem::swap(&mut current, &mut other);
    }

    // No column view is kept under a popup, so showing, hiding and reshowing it each attach anew.
    super::show_test_popup(&mut snapshot);
    for popup in [Some("u1"), None, Some("u1")] {
        snapshot.tabs[0].selected_popup = popup.map(Into::into);
        let incoming = JumpRig::attach_to(&mut app, snapshot.clone());
        assert_eq!((focus(&current), focus(&incoming)), switched, "{popup:?}");
        current = incoming;
    }
    app.route_window_event(WindowEvent::Focused(false));
    app.route_window_event(WindowEvent::Focused(true));
    assert_eq!(focus(&current), [lost, gained].concat());
}

pub(crate) fn frame(revision: u64, screen: orbit_protocol::Screen) -> TransportEvent {
    use orbit_protocol::{Capabilities, Colors, Cursor, CursorShape, Dimensions, Frame, Rgb};

    TransportEvent::Server(ServerMessage::Frame(Box::new(Frame {
        revision,
        dimensions: Dimensions { cols: 0, rows: 0 },
        screen,
        scroll_position: orbit_protocol::ScrollPosition::default(),
        title: format!("output {revision}"),
        working_directory: String::new(),
        capabilities: Capabilities { hyperlinks: true },
        colors: Colors {
            background: Rgb::BLACK,
            foreground: Rgb::BLACK,
            cursor: None,
            palette: [Rgb::BLACK; orbit_protocol::PALETTE_LEN],
        },
        cursor: Cursor {
            visible: false,
            blinking: false,
            password_input: false,
            shape: CursorShape::Block,
            viewport: None,
        },
        rows: Vec::new(),
        graphics: None,
    })))
}

#[test]
fn gpu_deadline_stops_when_occluded_and_refreshes_on_visibility() {
    let now = Instant::now();
    let mut next = Some(now - Duration::from_secs(1));
    assert!(!gpu_reading_due(true, true, &mut next, now));
    assert_eq!(next, None);
    assert!(gpu_reading_due(true, false, &mut next, now));
    assert_eq!(next, Some(now + READING_INTERVAL));
    assert!(!gpu_reading_due(true, false, &mut next, now));
    assert!(!gpu_reading_due(
        true,
        true,
        &mut next,
        now + Duration::from_secs(1)
    ));
    assert_eq!(next, None);
    assert!(gpu_reading_due(
        true,
        false,
        &mut next,
        now + Duration::from_secs(1)
    ));
    assert!(!gpu_reading_due(false, false, &mut next, now));
    assert_eq!(next, None);
}

#[test]
fn left_out_bar_items_are_never_read_and_never_wake_venus() {
    use BarItem::{Cpu, Disk, Gpu, Ram};
    use eon_workspace_protocol::v53::Response;
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_LOCAL_TIME.with(|time| time.replace(None));
            BAR_READS.with(|r| *r.borrow_mut() = None);
        }
    }
    let _restore = Restore;
    let fixed = jiff::Timestamp::from_second(1_793_804_400)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(-3)));
    TEST_LOCAL_TIME.with(|time| time.replace(Some(fixed)));
    let now = Instant::now();
    let tick = |items: &[&str]| {
        let mut args: Vec<OsString> = vec![
            "--workspace".into(),
            "eon.sock".into(),
            "--disk-path".into(),
            "/".into(),
        ];
        if items.is_empty() {
            args.push("--bar-empty".into());
        }
        for item in items {
            args.extend(["--bar-item".into(), (*item).into()]);
        }
        let args = crate::launch::launch_arguments(args, None).unwrap();
        let mut app = Application::new(args, EventSink(Arc::new(|_| true)));
        let snap = super::chrome::stack_snapshot(&[&["p1"]]);
        app.workspace_model.apply(Response::Snapshot(snap));
        BAR_READS.with(|r| *r.borrow_mut() = Some(Vec::new()));
        let deadline = app.advance_deadlines(now);
        let reads = BAR_READS.with(|r| std::mem::take(r.borrow_mut().as_mut().unwrap()));
        (app, deadline, reads)
    };
    let (r, d, g) = (
        Some(READING_INTERVAL),
        Some(DISK_INTERVAL),
        cfg!(target_os = "linux").then_some(READING_INTERVAL),
    );
    let m = Some(MINUTE);
    let gpu_reads: &[BarItem] = if cfg!(target_os = "linux") {
        &[Gpu]
    } else {
        &[]
    };
    for (items, reads, clock, next_clock, next_reading, next_disk, next_gpu, deadline) in [
        (&[][..], &[][..], false, None, None, None, None, None),
        (&["ram"][..], &[Ram][..], false, None, r, None, None, r),
        (&["cpu"][..], &[Cpu][..], false, None, r, None, None, r),
        (&["clock"][..], &[][..], true, m, None, None, None, m),
        (&["disk"][..], &[Disk][..], false, None, None, d, None, d),
        (&["gpu"][..], gpu_reads, false, None, None, None, g, g),
    ] {
        let (app, next_wake, actual_reads) = tick(items);
        let wait = |at: Option<Instant>| at.map(|due| due.duration_since(now));
        assert_eq!(actual_reads, reads, "{items:?}");
        assert_eq!(app.clock.is_some(), clock, "{items:?}");
        assert_eq!(wait(app.next_clock), next_clock, "{items:?}");
        assert_eq!(wait(app.next_reading), next_reading, "{items:?}");
        assert_eq!(wait(app.next_disk), next_disk, "{items:?}");
        assert_eq!(wait(app.next_gpu), next_gpu, "{items:?}");
        assert_eq!(wait(next_wake), deadline, "{items:?}");
        assert!(!app.disk_reading && !app.gpu_reading, "{items:?}");
    }
}
