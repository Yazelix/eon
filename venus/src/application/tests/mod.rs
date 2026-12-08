use super::*;
use eon_workspace_protocol::v52::{Popup, PopupKey, Shortcut, Snapshot};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::os::unix::{fs::DirBuilderExt, net::UnixListener};

pub(super) mod chrome;
pub(super) mod native;
mod retry;
mod selection;
mod shortcuts;

/// The probe window's generation, which the Reserved Stop carries.
pub(super) const GENERATION_G7: &str = "g1-00000000000000000000000000000007";

/// A workspace snapshot whose one window, g7, is running with p1 (at `endpoint`) busy: a close
/// request asks before it quits (VEN-C8).
pub(super) fn busy_window_snapshot(endpoint: Vec<u8>) -> Snapshot {
    use eon_workspace_protocol::v52::{
        self as workspace, BusyTerminal, BusyTerminals, Pane, RunningWindows, Tab, TargetId,
        TerminalTarget, WindowEntry, WindowState,
    };
    workspace::Snapshot {
        checkpoint_failure: None,
        recovery: None,
        focus: None,
        released_shortcuts: Default::default(),
        input_locked: false,
        input_lock: crate::fixture_input_lock(),
        generation: "g1-00000000000000000000000000000001".into(),
        created_build: "g1-00000000000000000000000000000001".into(),
        active_build: "g1-00000000000000000000000000000001".into(),
        workspace: "s1".into(),
        active_workspace: "s1".into(),
        workspaces: vec![workspace::WorkspaceInfo {
            id: "s1".into(),
            persistent_id: Some("s1".into()),
            registration_error: None,
            name: None,
            tab_count: 1,
            attention: None,
            recency: 0,
        }],
        active_tab: "t1".into(),
        geometry: workspace::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: vec![],
        tabs: vec![Tab {
            inert: false,
            id: "t1".into(),
            directory: b"/tmp".to_vec(),
            pending: false,
            selected_pane: Some("p1".into()),
            selected_popup: None,
            columns: vec![workspace::Column {
                panes: vec![Pane {
                    stopped_reason: None,
                    label: "p1".into(),
                    pinned_name: None,
                    tag: None,
                    id: "p1".into(),
                    session: "s1".into(),
                    endpoint,
                    live: true,
                    attention: None,
                }],
                expanded: "p1".into(),
            }],
            popups: vec![],
            attention_rollup: None,
        }],
        codex_quota: None,
        claude_quota: None,
        google_quota: None,
        google_quota_failure: None,
        codex_quota_failure: None,
        claude_quota_failure: None,
        running: Some(RunningWindows {
            this: WindowEntry {
                created_build: Some("g1-00000000000000000000000000000001".into()),
                active_build: Some("g1-00000000000000000000000000000001".into()),
                window: None,
                generation: GENERATION_G7.into(),
                name: None,
                started_at: None,
                live_terminals: Some(3),
                state: WindowState::Live,
            },
            others: None,
            omitted: 0,
        }),
        busy: Some(BusyTerminals {
            terminals: vec![BusyTerminal {
                target: TerminalTarget {
                    workspace: "s1".into(),
                    tab: "t1".into(),
                    id: TargetId::Pane("p1".into()),
                    terminal: "s1".into(),
                },
                name: "p1".into(),
            }],
            omitted: 0,
        }),
        sidebar: workspace::Sidebar::Open,
        attention_queue: Vec::new(),
    }
}

#[test]
fn presented_scene_timing_does_not_follow_a_column_across_focus_switches() {
    let mut terminal = TerminalView::new(None);
    let mut columns = [TerminalView::new(None)];
    terminal.model.record_scene_build_ns(5);
    terminal.model.record_scene_build_ns(6);
    columns[0].model.record_scene_build_ns(17);
    assert_eq!(take_scene_build_ns(&mut terminal, &mut columns), 28);
    std::mem::swap(&mut terminal, &mut columns[0]);
    columns[0].model.record_scene_build_ns(0);
    assert_eq!(
        take_scene_build_ns(&mut terminal, &mut columns),
        0,
        "switching focus must not charge a previously presented background scene again"
    );
    columns[0].model.record_scene_build_ns(23);
    assert_eq!(
        take_scene_build_ns(&mut terminal, &mut columns),
        23,
        "new background scene work belongs to this window presentation"
    );
    std::mem::swap(&mut terminal, &mut columns[0]);
    assert_eq!(take_scene_build_ns(&mut terminal, &mut columns), 0);
}

pub(super) fn show_test_popup(snapshot: &mut Snapshot) {
    // Alt+Z's Project shows the tab's Files pair, the popup it lists.
    snapshot.entries = vec![
        PopupEntry {
            id: "project".into(),
            label: "Quick search".into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: eon_workspace_protocol::v52::ALT,
                key: "KeyZ".into(),
            }),
        },
        PopupEntry {
            id: "files".into(),
            label: "Files".into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: eon_workspace_protocol::v52::ALT | eon_workspace_protocol::v52::SHIFT,
                key: "KeyY".into(),
            }),
        },
    ];
    snapshot.tabs[0].popups = vec![Popup {
        stopped_reason: None,
        catalog_missing: false,
        launch_directory: None,
        saved_label: None,
        id: "u1".into(),
        entry: "files".into(),
        session: "popup-session".into(),
        endpoint: b"/tmp/popup.sock".to_vec(),
        attention: None,
    }];
    snapshot.tabs[0].selected_popup = Some("u1".into());
}

pub(super) const PEER_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct TestScript(pub(super) PathBuf);

impl Drop for TestScript {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(super) fn script(name: &str, body: &str) -> TestScript {
    use std::time::SystemTime;
    let stamp = SystemTime::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let filename = format!("venus-{}-{stamp}-{name}", std::process::id());
    let path = TestScript(std::env::temp_dir().join(filename));
    // A child writes the script so parallel tests cannot inherit a writable descriptor.
    let save = "umask 077; printf '%s' \"$1\" > \"$0\" && chmod 700 \"$0\"";
    let status = Command::new("/bin/sh")
        .args(["-c", save])
        .arg(&path.0)
        .arg(body)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
    path
}

/// A canonical Orbit peer on a private socket with bounded reads.
pub(super) struct OrbitPeer {
    listener: UnixListener,
    pub(super) socket: PathBuf,
}

impl OrbitPeer {
    pub(super) fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("vr-{:x}-{name}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let socket = root.join("o");
        let listener = UnixListener::bind(&socket).unwrap_or_else(|error| {
            let _ = std::fs::remove_dir(&root);
            panic!("bind private Orbit peer: {error}");
        });
        listener.set_nonblocking(true).unwrap();
        Self { listener, socket }
    }

    pub(super) fn accept(&self) -> UnixStream {
        let stream = Self::accept_stream(&self.listener);
        assert_eq!(Self::read(&stream), ClientMessage::Hello);
        stream
    }

    pub(super) fn accept_stream(listener: &UnixListener) -> UnixStream {
        let deadline = Instant::now() + PEER_TIMEOUT;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // macOS inherits nonblocking mode from the listener.
                    stream.set_nonblocking(false).unwrap();
                    Self::bound_io(&stream, stream.set_read_timeout(Some(PEER_TIMEOUT))).unwrap();
                    Self::bound_io(&stream, stream.set_write_timeout(Some(PEER_TIMEOUT))).unwrap();
                    return stream;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2));
                }
                other => panic!("Orbit client did not connect: {other:?}"),
            }
        }
    }

    fn bound_io(stream: &UnixStream, set: io::Result<()>) -> io::Result<()> {
        let err = match set {
            Err(e) if e.raw_os_error() == Some(rustix::io::Errno::INVAL.raw_os_error()) => e,
            other => return other,
        };
        // macOS rejects setsockopt after peer close; HUP confirms I/O will not block.
        let mut fd = [PollFd::new(stream, PollFlags::IN)];
        while let Err(rustix::io::Errno::INTR) = poll(&mut fd, Some(&Timespec::default())) {}
        if fd[0].revents().contains(PollFlags::HUP) {
            return Ok(());
        }
        Err(err)
    }

    pub(super) fn read(mut stream: &UnixStream) -> ClientMessage {
        let mut packet = vec![0; session::HEADER_BYTES];
        stream.read_exact(&mut packet).unwrap();
        packet.resize(session::client_message_len(&packet).unwrap().unwrap(), 0);
        stream
            .read_exact(&mut packet[session::HEADER_BYTES..])
            .unwrap();
        session::decode_client_message(&packet).unwrap()
    }
}

impl Drop for OrbitPeer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_dir(self.socket.parent().unwrap());
    }
}

pub(super) fn noop_renderer() -> Renderer {
    let fonts = FontSetup::with_directories(&FontSettings::default(), None).unwrap();
    let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
    Renderer::hosted(
        device,
        queue,
        wgpu::TextureFormat::Rgba8Unorm,
        (960, 600),
        1.0,
        fonts,
    )
    .unwrap()
}

pub(super) fn text_frame(
    title: &str,
    text: &str,
    (cols, rows): (u16, u16),
) -> orbit_protocol::Frame {
    use orbit_protocol::{Cell, CellWidth, CursorViewport, Dimensions, Rgb, Row, Screen};
    let TransportEvent::Server(ServerMessage::Frame(mut frame)) = native::frame(1, Screen::Primary)
    else {
        unreachable!()
    };
    frame.title = title.into();
    frame.dimensions = Dimensions { cols, rows };
    frame.colors.foreground = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    frame.cursor.visible = true;
    frame.cursor.viewport = Some(CursorViewport {
        x: 0,
        y: 0,
        at_wide_tail: false,
    });
    let blank = Cell {
        width: CellWidth::Narrow,
        style: crate::plain_cell_style(),
        text: String::new(),
        hyperlink: String::new(),
    };
    let row = Row {
        wrapped: false,
        wrap_continuation: false,
        cells: vec![blank; usize::from(cols)],
    };
    frame.rows = vec![row; usize::from(rows)];
    for (cell, ch) in frame.rows[0].cells.iter_mut().zip(text.chars()) {
        cell.text = ch.to_string();
    }
    *frame
}

pub(super) fn assert_reattach_hides_scene<T>(
    host: &mut T,
    app: fn(&mut T) -> &mut Application,
    size: (u16, u16),
    check_value: bool,
    mut present: impl FnMut(&mut T, bool) -> accesskit::TreeUpdate,
) {
    let make = |title, text| {
        TransportEvent::Server(ServerMessage::Frame(Box::new(text_frame(
            title, text, size,
        ))))
    };
    let mut check = |host: &mut T, text: &str, title: &str, shown: bool| {
        let tree = present(host, shown);
        let r = &app(host).window.as_ref().unwrap().renderer;
        let ns = &tree.nodes;
        let has = |s| {
            ns.iter()
                .any(|(_, n)| n.label() == Some(s) || n.value().is_some_and(|v| v.contains(s)))
        };
        let term = ns
            .iter()
            .any(|(_, n)| n.role() == accesskit::Role::Terminal);
        let cursor = !r.last_dynamic_cursor_bytes.is_empty();
        assert_eq!(
            (r.test_has_drawn_text(text), cursor, has(title), term),
            (shown, shown, shown, shown)
        );
        assert!(!check_value || has(text) == shown);
        assert!(has("Eon session tabs"));
        tree
    };
    // Winit names an alert by value, Rune by label.
    let alerts = |tree: accesskit::TreeUpdate| {
        let nodes = tree.nodes.into_iter();
        let alerts = nodes.filter(|(_, n)| n.role() == accesskit::Role::Alert);
        alerts
            .map(|(_, n)| n.value().or(n.label()).unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    };
    app(host).handle_transport(TransportEvent::Server(ServerMessage::Attached));
    app(host).handle_transport(make("old-title", "OLD-SECRET"));
    check(host, "OLD-SECRET", "old-title", true);
    app(host).handle_transport(TransportEvent::RetryableLoss("drop".into()));
    // The lost attachment has no current Scene, yet its painted notice is the one alert.
    let tree = check(host, "OLD-SECRET", "old-title", false);
    assert_eq!(alerts(tree), ["Orbit connection lost: drop"]);
    let _retry = Transport::capture_next();
    let due = app(host).terminal.orbit_retry.deadline.unwrap();
    app(host).retry_orbit(due);
    app(host).handle_transport(TransportEvent::Server(ServerMessage::Attached));
    assert_eq!(app(host).terminal.model.scene().unwrap().revision, 1);
    assert!(alerts(check(host, "OLD-SECRET", "old-title", false)).is_empty());
    app(host).handle_transport(make("fresh-title", "FRESH-OUTPUT"));
    assert!(alerts(check(host, "FRESH-OUTPUT", "fresh-title", true)).is_empty());
}

pub(super) fn install_noop_window(app: &mut Application) {
    let mut renderer = noop_renderer();
    renderer.headless_present = true;
    let size = renderer.size();
    app.window = Some(WindowState {
        renderer,
        scale_factor: 1.0,
        native: Box::new(RuneWindow {
            output: Cell::new(true),
            accessibility: Some(Accessibility::new(size, false)),
            ..RuneWindow::default()
        }),
    });
    app.initial_scale_pending = false;
}

pub(super) fn terminal_input_through_marker(
    app: &mut Application,
    stream: &UnixStream,
) -> Vec<ClientMessage> {
    assert!(app.send(ClientMessage::ReturnToLive));
    std::iter::repeat_with(|| OrbitPeer::read(stream))
        .take_while(|message| *message != ClientMessage::ReturnToLive)
        .filter(|message| matches!(message, ClientMessage::Key(_) | ClientMessage::Paste(_)))
        .collect()
}

pub(super) fn terminal_test_key(
    key: session::PhysicalKey,
    action: session::KeyAction,
    text: Option<&str>,
) -> ClientMessage {
    ClientMessage::Key(session::KeyEvent {
        action,
        key,
        modifiers: session::Modifiers::empty(),
        consumed_modifiers: session::Modifiers::empty(),
        composing: false,
        text: text.map(str::to_owned),
        unshifted_codepoint: None,
    })
}
