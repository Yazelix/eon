fn focus_report(window_focused: bool) -> FocusReport {
    FocusReport {
        window_focused,
        terminal: None,
    }
}

fn focus_frame(window_focused: bool) -> Vec<u8> {
    eon_workspace_protocol::v52::encode_focus_report(&focus_report(window_focused)).unwrap()
}

use super::*;
use crate::launch;
#[cfg(target_os = "linux")]
use eon_workspace_protocol::v52::{Pane, Tab};

#[test]
#[cfg(target_os = "linux")]
#[ignore = "starts its own isolated Wayland compositor; needs EON_VENUS_TEST_SWAY and EON_VENUS_TEST_LIBRARY_PATH"]
fn window_menu_application_routes_input_and_lifecycle() {
    use std::{fs, os::unix::fs::DirBuilderExt};
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    if std::env::var_os("EON_VENUS_TEST_MENU_CHILD").is_none() {
        let root = std::env::temp_dir().join(format!("venus-menu-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let config = root.join("sway.conf");
        fs::write(&config, "output * resolution 800x600\nxwayland disable\n").unwrap();
        let mut compositor = Command::new(std::env::var_os("EON_VENUS_TEST_SWAY").unwrap())
            .args(["-c"])
            .arg(&config)
            .env("XDG_RUNTIME_DIR", &root)
            .env("WLR_BACKENDS", "headless")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .env("WLR_RENDERER", "pixman")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let socket = loop {
            if let Some(socket) = fs::read_dir(&root)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .find(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("wayland-") && !name.ends_with(".lock")
                })
            {
                break socket.path();
            }
            assert!(
                Instant::now() < deadline,
                "private compositor did not start"
            );
            thread::sleep(Duration::from_millis(50));
        };
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "application::tests::native::window_menu_application_routes_input_and_lifecycle",
                "--nocapture",
            ])
            .env("EON_VENUS_TEST_MENU_CHILD", "1")
            .env("XDG_RUNTIME_DIR", &root)
            .env("WAYLAND_DISPLAY", socket)
            .env(
                "LD_LIBRARY_PATH",
                std::env::var_os("EON_VENUS_TEST_LIBRARY_PATH").unwrap(),
            )
            .output()
            .unwrap();
        compositor.kill().unwrap();
        compositor.wait().unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    struct Probe(Application);
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let app = &mut self.0;
            let mut snapshot = super::chrome::quit_snapshot();
            snapshot.busy = Some(super::chrome::busy_p1());
            let mut peer = snapshot.running.as_ref().unwrap().this.clone();
            peer.window = Some("01234567".into());
            let action = WindowMenuAction::peer(&peer);
            snapshot.running.as_mut().unwrap().others = Some(vec![peer]);
            app.workspace_model
                .apply(eon_workspace_protocol::v52::Response::Snapshot(snapshot));
            app.set_window_menu(true);
            app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Pressed,
                false,
                Some(WindowMenuAction::Quit),
            );
            assert_eq!(app.window_menu.pressed, Some(WindowMenuAction::Quit));
            assert!(app.handle_window_menu_key(&ShortcutKey {
                physical_key: PhysicalKey::Code(KeyCode::Escape),
                state: ElementState::Pressed,
                repeat: false,
            }));
            assert!(!app.window_menu.open);
            assert!(app.window_menu.pressed.is_none());
            app.set_window_menu(true);
            app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Released,
                false,
                Some(WindowMenuAction::Quit),
            );
            assert!(app.close_prompt.is_none() && !event_loop.exiting());
            assert!(app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Pressed,
                true,
                None
            ));
            assert!(!app.window_menu.open);
            assert!(app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Released,
                false,
                None
            ));
            app.set_window_menu(true);
            app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Pressed,
                false,
                Some(WindowMenuAction::Quit),
            );
            assert!(app.close_prompt.is_none());
            app.handle_window_menu_button(
                MouseButton::Left,
                ElementState::Released,
                false,
                Some(WindowMenuAction::Detach),
            );
            assert!(app.close_prompt.is_none() && !event_loop.exiting());
            app.activate_window_action(WindowMenuAction::Quit);
            assert!(matches!(
                app.close_prompt.as_ref().map(|prompt| &prompt.target),
                Some(PromptTarget::QuitWindow)
            ));
            app.close_prompt = None;
            app.set_window_menu(true);
            app.activate_window_action(action.clone());
            assert!(
                matches!(app.close_prompt.as_ref().map(|prompt| &prompt.target), Some(PromptTarget::QuitOtherWindow(target)) if *target == action)
            );
            app.close_prompt = None;
            app.set_window_menu(true);
            app.activate_window_action(WindowMenuAction::Detach);
            app.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
            assert!(event_loop.exiting());
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let arguments = launch::launch_arguments([OsString::from("/unused-orbit.sock")], None).unwrap();
    let mut probe = Probe(Application::new(
        arguments,
        EventSink::Winit(event_loop.create_proxy()),
    ));
    event_loop.run_app(&mut probe).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display"]
fn typography_without_grid_waits_for_and_validates_workspace_geometry() {
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    struct Probe(Application);
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.0.resumed(event_loop);
            assert!(self.0.window.is_none(), "wait for workspace geometry");
            self.0
                .workspace_model
                .apply(eon_workspace_protocol::v52::Response::Snapshot(Snapshot {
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
                    workspaces: vec![eon_workspace_protocol::v52::WorkspaceInfo {
                        id: "s1".into(),
                        persistent_id: Some("s1".into()),
                        registration_error: None,
                        name: None,
                        tab_count: 1,
                        attention: None,
                        recency: 0,
                    }],
                    active_tab: "t1".into(),
                    geometry: eon_workspace_protocol::v52::PopupGeometry {
                        side_margin: 8.0,
                        vertical_margin: 4.0,
                    },
                    entries: Vec::new(),
                    tabs: vec![Tab {
                        inert: false,
                        pending: false,
                        selected_popup: None,
                        popups: Vec::new(),
                        id: "t1".into(),
                        directory: b"/tmp".to_vec(),
                        selected_pane: Some("p1".into()),
                        columns: vec![eon_workspace_protocol::v52::Column {
                            panes: vec![Pane {
                                stopped_reason: None,
                                label: "p1".into(),
                                pinned_name: None,
                                tag: None,
                                id: "p1".into(),
                                session: "s1".into(),
                                endpoint: b"/unused-orbit.sock".to_vec(),
                                live: true,
                                attention: None,
                            }],
                            expanded: "p1".into(),
                        }],
                        attention_rollup: None,
                    }],
                    codex_quota: None,
                    claude_quota: None,
                    google_quota: None,
                    google_quota_failure: None,
                    codex_quota_failure: None,
                    claude_quota_failure: None,
                    running: None,
                    busy: None,
                    sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                    attention_queue: Vec::new(),
                }));
            self.0.resumed(event_loop);
            assert!(self.0.window.is_none());
            assert!(self.0.terminal.transport.is_none());
            assert!(
                self.0
                    .fatal_error
                    .as_deref()
                    .is_some_and(|error| { error.contains("initial terminal dimensions") })
            );
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let arguments = launch::launch_arguments(
        ["--font-size", "96", "--line-height", "3", "--workspace"]
            .into_iter()
            .map(OsString::from)
            .chain([std::env::temp_dir()
                .join("venus-unavailable-typography-workspace.sock")
                .into_os_string()]),
        None,
    )
    .unwrap();
    let mut probe = Probe(Application::new(
        arguments,
        EventSink::Winit(event_loop.create_proxy()),
    ));
    event_loop.run_app(&mut probe).unwrap();
    assert!(probe.0.fatal_error.is_some());
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer; use fractional output scale"]
fn native_initial_grid_survives_compositor_scale_admission() {
    native_startup(true);
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer; use fractional output scale"]
fn native_font_only_startup_completes_without_input() {
    native_startup(false);
}

#[cfg(target_os = "linux")]
fn native_startup(explicit_grid: bool) {
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    struct Probe {
        app: Application,
        explicit_grid: bool,
        checked: bool,
        admission: UnixStream,
        readiness: UnixStream,
    }
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
            // A renderer/window alone cannot admit startup without native output entry.
            self.app
                .admit_initial_scale(false, &mut self.admission)
                .unwrap();
            self.readiness.set_nonblocking(true).unwrap();
            assert_eq!(
                self.readiness.read(&mut [0; 8]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            self.readiness.set_nonblocking(false).unwrap();
            assert!(self.app.initial_scale_pending);
            assert!(self.app.terminal.transport.is_none());
        }
        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
            assert!(
                !matches!(event, UserEvent::Exit),
                "native startup must complete without a test timer or user input"
            );
            self.app.user_event(event_loop, event);
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            if self.app.initial_scale_pending {
                assert!(
                    self.app.terminal.transport.is_none(),
                    "attach only after native size admission"
                );
            }
            self.app.window_event(event_loop, id, event);
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            let output_admitted = self
                .app
                .window
                .as_ref()
                .is_some_and(|state| state.native.has_output());
            self.app
                .admit_initial_scale(output_admitted, &mut self.admission)
                .unwrap();
            self.app.about_to_wait(event_loop);
            if self.app.initial_scale_pending {
                return;
            }
            let mut ready = [0; 8];
            self.readiness.read_exact(&mut ready).unwrap();
            assert_eq!(&ready, b"ready-v1");
            // Observe the reporting owner against focus delivered by this private native window.
            self.app.focus_reporter =
                admit_presentation(&mut self.admission, false, true, self.app.window_focused)
                    .unwrap();
            assert!(self.app.focus_reporter.is_some());
            let expected = focus_frame(self.app.window_focused);
            let mut focus = vec![0; expected.len()];
            self.readiness.read_exact(&mut focus).unwrap();
            assert_eq!(focus, expected);
            eprintln!("native focus report: {}", self.app.window_focused);
            assert!(self.app.terminal.transport.is_some());
            assert!(
                !self.app.initial_scale_pending,
                "admission clears the fallback wake"
            );
            let state = self
                .app
                .window
                .as_ref()
                .expect("the configured native window opens");
            let size = surface_size(state.renderer.size(), state.renderer.metrics()).unwrap();
            if self.explicit_grid {
                assert_eq!((size.cols, size.rows), (100, 30));
            } else {
                assert_eq!(
                    state.renderer.size(),
                    LogicalSize::new(960.0, 600.0).to_physical::<u32>(state.scale_factor)
                );
            }
            self.checked = true;
            event_loop.exit();
        }
    }
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let arguments = launch::launch_arguments(
        [
            "--application-id",
            "venus-typography-proof",
            "--no-decorations",
            "--font-size",
            "20",
            "--line-height",
            "1.5",
        ]
        .into_iter()
        .chain(
            explicit_grid
                .then_some(["--columns", "100", "--rows", "30"])
                .into_iter()
                .flatten(),
        )
        .map(OsString::from)
        .chain([std::env::temp_dir()
            .join("venus-unavailable-typography.sock")
            .into_os_string()]),
        None,
    )
    .unwrap();
    let (admission, readiness) = UnixStream::pair().unwrap();
    readiness
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut app = Application::new(arguments, EventSink::Winit(event_loop.create_proxy()));
    app.startup_admission = true;
    let mut probe = Probe {
        app,
        admission,
        readiness,
        explicit_grid,
        checked: false,
    };
    let proxy = event_loop.create_proxy();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        if stopped.recv_timeout(Duration::from_secs(5))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            let _ = proxy.send_event(UserEvent::Exit);
        }
    });
    event_loop.run_app(&mut probe).unwrap();
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(probe.checked);
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn live_output_keeps_application_input_admitted_before_repaint() {
    use eon_workspace_protocol::v52 as workspace;
    use orbit_protocol::{Dimensions, Screen};
    use std::{
        os::unix::net::{UnixListener, UnixStream},
        sync::{Barrier, mpsc},
    };
    use winit::{
        event::{DeviceId, TouchPhase},
        platform::wayland::EventLoopBuilderExtWayland,
    };

    fn check_sidebar_wheel_bursts(
        app: &mut Application,
        event_loop: &ActiveEventLoop,
        id: WindowId,
    ) {
        let mut snapshot = app.workspace_model.snapshot().unwrap().clone();
        let tab = &mut snapshot.tabs[0];
        let pane = tab.columns[0].panes[0].clone();
        tab.columns = vec![workspace::Column {
            expanded: "sidebar-0".into(),
            panes: (0..20)
                .map(|index| {
                    let mut pane = pane.clone();
                    pane.id = format!("sidebar-{index}");
                    pane.live = false;
                    pane.attention = Some(workspace::Attention {
                        state: workspace::AttentionState::Unavailable,
                        record: None,
                    });
                    pane
                })
                .collect(),
        }];
        tab.selected_pane = Some("sidebar-0".into());
        tab.attention_rollup = Some(workspace::AttentionState::Unavailable);
        snapshot.active_tab = tab.id.clone();
        snapshot.sidebar = workspace::Sidebar::Open;
        app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
            snapshot,
        )));
        app.window_event(
            event_loop,
            id,
            WindowEvent::Resized(PhysicalSize::new(2400, 600)),
        );
        app.render();
        assert!(app.presentation.has_presented_geometry());
        let metrics = app.window.as_ref().unwrap().renderer.metrics();
        let card = app.workspace_scene().unwrap().sidebar().unwrap();
        app.cursor =
            PhysicalPosition::new(f64::from(card.left + 10.0), f64::from(card.top + 100.0));
        let focus = app.workspace_focus;
        app.terminal
            .terminal_scroll
            .push_lines(1.0, f64::from(metrics.height));
        let wheel = |app: &mut Application, delta| {
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseWheel {
                    device_id: DeviceId::dummy(),
                    delta,
                    phase: TouchPhase::Moved,
                },
            )
        };
        let mut expected = app.sidebar_scroll;
        for delta in [
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -0.25)),
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -0.25)),
            MouseScrollDelta::LineDelta(0.0, -1.0),
            MouseScrollDelta::LineDelta(0.0, -1.0),
        ] {
            expected += list_scroll_delta(delta, metrics.height);
            wheel(app, delta);
            assert_eq!(
                app.sidebar_scroll, expected,
                "every delta before redraw must reach the sidebar"
            );
            assert!(
                !app.presentation.has_presented_geometry(),
                "row activation waits for repaint"
            );
            assert_eq!(app.workspace_focus, focus);
            assert!(
                !app.terminal
                    .terminal_scroll
                    .active(app.terminal.pending_viewport)
            );
        }
        app.window_event(
            event_loop,
            id,
            WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state: ElementState::Pressed,
                button: MouseButton::Left,
            },
        );
        assert_eq!(
            app.workspace_focus, focus,
            "stale row geometry cannot activate"
        );
        app.set_shortcut_viewer(true);
        wheel(app, MouseScrollDelta::LineDelta(0.0, -1.0));
        assert_eq!(
            app.sidebar_scroll, expected,
            "an open dialog takes the wheel first"
        );
        app.set_shortcut_viewer(false);
    }

    fn linked_frame(revision: u64, uri: &str) -> TransportEvent {
        use orbit_protocol::{Cell, CellStyle, CellWidth, Row, StyleColor, Underline};
        let TransportEvent::Server(ServerMessage::Frame(mut frame)) =
            frame(revision, Screen::Alternate)
        else {
            unreachable!()
        };
        frame.dimensions = Dimensions { cols: 2, rows: 1 };
        let cell = Cell {
            width: CellWidth::Wide,
            text: "界".into(),
            hyperlink: uri.into(),
            style: CellStyle {
                foreground: StyleColor::None,
                background: StyleColor::None,
                underline_color: StyleColor::None,
                underline: Underline::None,
                bold: false,
                italic: false,
                faint: false,
                blink: false,
                inverse: false,
                invisible: false,
                strikethrough: false,
                overline: false,
                selected: false,
                protected: false,
            },
        };
        frame.rows = vec![Row {
            wrapped: false,
            wrap_continuation: false,
            cells: vec![
                cell.clone(),
                Cell {
                    width: CellWidth::SpacerTail,
                    text: String::new(),
                    ..cell
                },
            ],
        }];
        TransportEvent::Server(ServerMessage::Frame(frame))
    }

    fn check_host_drain_and_deadlines(
        app: &mut Application,
        event_loop: &ActiveEventLoop,
        root: &std::path::Path,
    ) {
        app.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
        let socket = root.join("column.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let (wake, woken) = mpsc::channel();
        let mut column = TerminalView::new(Some(socket.clone()));
        column.transport = Some(Transport::start(socket.clone(), move || {
            let _ = wake.send(());
        }));
        assert!(app.column_views.is_empty());
        app.column_views.push(column);
        let (mut server, _) = listener.accept().unwrap();
        for event in [
            TransportEvent::Server(ServerMessage::Attached),
            linked_frame(1, ""),
        ] {
            let TransportEvent::Server(message) = event else {
                unreachable!()
            };
            server
                .write_all(&session::encode_server_message(&message).unwrap())
                .unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            woken
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("column output wakes the host without input");
            app.drain_transport_events(|_, _| panic!("this fixture has no popup"));
            if app.column_views[0].model.scene().is_some() {
                break;
            }
        }
        assert_eq!(app.column_views[0].model.scene().unwrap().revision, 1);
        let mut requests = Vec::new();
        app.apply_native_requests(|app, request| {
            requests.push(request);
            app.apply_winit_request(event_loop, request);
        });
        assert_eq!(
            requests,
            [NativeRequest::Redraw],
            "column output requests one native redraw"
        );
        let identity = app.presentation.candidate(app.presented_revision());
        app.drain_transport_events(|_, _| panic!("this fixture has no popup"));
        app.apply_native_requests(|_, request| panic!("empty drain requested {request:?}"));
        assert_eq!(
            app.presentation.candidate(app.presented_revision()),
            identity
        );

        let bar_items = std::mem::take(&mut app.bar_items);
        let now = Instant::now();
        assert_eq!(app.advance_deadlines(now), None, "an idle host can sleep");
        app.terminal
            .orbit_retry
            .schedule(now + Duration::from_secs(1));
        app.column_views[0].orbit_retry.schedule(now);
        assert_eq!(app.advance_deadlines(now), Some(now + INITIAL_RETRY_DELAY));
        app.initial_scale_pending = true;
        assert_eq!(
            app.advance_deadlines(now),
            Some(now + ANIMATION_FRAME_INTERVAL),
            "native admission still has its bounded wake"
        );
        app.initial_scale_pending = false;
        app.terminal.orbit_retry.reset();
        // A retry uses the host's supplied wake, including when no unrelated input arrives.
        let (wake, woken) = mpsc::channel();
        let previous_wake = app.transport_wake.clone();
        let native_wake = previous_wake.clone();
        app.transport_wake = Arc::new(move || {
            let _ = wake.send(());
            native_wake();
        });
        app.column_views[0].transport = None;
        app.column_views[0].orbit_retry.deadline = Some(now);
        app.advance_deadlines(now);
        let mut retry_server = listener.accept().unwrap().0;
        retry_server
            .write_all(&session::encode_server_message(&ServerMessage::Attached).unwrap())
            .unwrap();
        woken
            .recv_timeout(Duration::from_secs(5))
            .expect("retried column wakes the supplied host");
        app.drain_transport_events(|_, _| panic!("this fixture has no popup"));
        assert!(app.column_views[0].model.is_attached());
        app.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
        drop(retry_server);
        app.transport_wake = previous_wake;
        app.column_views.clear();
        app.bar_items = bar_items;
        drop(server);
        drop(listener);
        std::fs::remove_file(socket).unwrap();
    }

    struct Probe {
        app: Application,
        listener: UnixListener,
        stream: Option<UnixStream>,
        actions: mpsc::Receiver<WorkspaceAction>,
        checked: bool,
        idle_redraws: usize,
        idle_drained: bool,
        idle_checked: bool,
        idle_timer: Option<thread::JoinHandle<()>>,
    }
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.create_window(event_loop).unwrap();
            self.stream = Some(self.listener.accept().unwrap().0);
            self.app
                .handle_transport(TransportEvent::Server(ServerMessage::Attached));
            assert!(
                self.app.status().is_empty(),
                "normal workspace attachment must not announce its first-frame wait"
            );
            self.app.handle_transport(frame(1, Screen::Primary));
            let address = self.listener.local_addr().unwrap();
            check_host_drain_and_deadlines(
                &mut self.app,
                event_loop,
                address.as_pathname().unwrap().parent().unwrap(),
            );
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            let redraw = matches!(event, WindowEvent::RedrawRequested);
            self.app.window_event(event_loop, id, event);
            if self.checked {
                if redraw {
                    self.idle_redraws += 1;
                }
                return;
            }
            if self.app.presented_revision() != Some(1) {
                return;
            }
            let app = &mut self.app;
            let pending_redraw = std::mem::take(&mut app.native_requests.redraw);
            let focused = std::mem::replace(&mut app.window_focused, true);
            assert!(
                app.workspace_focus == WorkspaceFocus::Terminal
                    && app.terminal.model.is_attached()
                    && !app.dialog_open()
            );
            app.handle_window_event(id, WindowEvent::Ime(Ime::Preedit(String::new(), None)));
            assert!(
                !app.native_requests.redraw,
                "unchanged IME preedit refreshed the view"
            );
            app.handle_window_event(id, WindowEvent::Ime(Ime::Enabled));
            let Some(WindowState {
                native: NativeWindow::Winit { ime, .. },
                ..
            }) = &app.window
            else {
                panic!("expected a native Wayland window");
            };
            assert!(ime.ready, "IME must be active before opening the menu");
            app.window_menu.open = true;
            assert!(app.dialog_open() && app.dialog_scene().is_none());
            app.refresh_client_view();
            let Some(WindowState {
                native: NativeWindow::Winit { ime, .. },
                ..
            }) = &app.window
            else {
                panic!("expected a native Wayland window");
            };
            assert!(
                !ime.ready,
                "an open menu suppresses IME even without a drawable scene"
            );
            app.window_menu.open = false;
            app.window_focused = focused;
            app.refresh_client_view();
            app.native_requests.redraw = pending_redraw;
            let device_id = DeviceId::dummy();
            let scene = app.workspace_scene().unwrap();
            let terminal = PhysicalPosition::new(
                f64::from(scene.terminal.left + 30.0),
                f64::from(scene.terminal.top + 30.0),
            );
            let tab = scene.tabs[1].rect;
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: terminal,
                },
            );
            let generation = app.presentation.generation;
            app.handle_transport(frame(2, Screen::Primary));
            // Exercise the actual handlers in the output-to-presentation gap.
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseWheel {
                    device_id,
                    delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 8.0)),
                    phase: TouchPhase::Started,
                },
            );
            assert!(
                app.terminal.terminal_scroll.phase_active,
                "first wheel event was dropped after output"
            );
            app.handle_transport(frame(3, Screen::Primary));
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseWheel {
                    device_id,
                    delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0)),
                    phase: TouchPhase::Ended,
                },
            );
            assert!(
                !app.terminal.terminal_scroll.phase_active,
                "gesture End was dropped after output"
            );
            assert!(app.send_workspace(CommonAction::Focus(WorkspaceDirection::Right)));
            assert_eq!(
                self.actions.recv_timeout(Duration::from_secs(2)).unwrap(),
                WorkspaceAction::Workspace(CommonAction::Focus(WorkspaceDirection::Right))
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(
                        f64::from(tab.left + 2.0),
                        f64::from(tab.top + 2.0),
                    ),
                },
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                },
            );
            assert_eq!(
                self.actions.recv_timeout(Duration::from_secs(2)).unwrap(),
                WorkspaceAction::Workspace(CommonAction::FocusId("t2".into()))
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: terminal,
                },
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                },
            );
            app.handle_transport(frame(4, Screen::Primary));
            assert!(
                app.input.is_selecting(),
                "selection did not start: {:?}, resize {:?}, terminal {:?}",
                app.terminal.model.notice(),
                app.terminal.last_resize,
                app.terminal_size()
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(terminal.x + 20.0, terminal.y),
                },
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Released,
                    button: MouseButton::Left,
                },
            );
            assert!(
                app.terminal.deferred_selection.is_empty(),
                "live output deferred the gesture"
            );
            assert_eq!(app.terminal.selection_gate, SelectionGate::AwaitingFinish);
            assert!(
                app.presentation.generation > generation,
                "renderer cache must refresh"
            );
            assert_eq!(
                app.presented_revision(),
                Some(1),
                "unpainted content is not presented"
            );
            app.handle_transport(TransportEvent::Server(ServerMessage::SelectionFinished {
                frame_revision: 4,
            }));
            assert_eq!(
                app.terminal.selection_gate,
                SelectionGate::AwaitingPresentation(4)
            );
            app.render();
            assert_eq!(app.presented_revision(), Some(4));
            assert_eq!(app.terminal.selection_gate, SelectionGate::Ready);

            let unchanged = app.workspace_model.snapshot().unwrap().clone();
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Failure(
                workspace::Failure {
                    checkpoint: None,
                    code: "notice".into(),
                    detail: "temporary notice".into(),
                },
            )));
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                unchanged,
            )));
            assert_eq!(
                app.presented_revision(),
                Some(4),
                "an unchanged snapshot that retains a notice must keep presented geometry"
            );

            // A workspace poll can skip intermediate pane selections.
            // Extra headers must resize the retained attachment too.
            let previous_size = app.terminal.last_resize.unwrap();
            let mut snapshot = app.workspace_model.snapshot().unwrap().clone();
            app.terminal.active_endpoint =
                Some(snapshot.tabs[0].columns[0].panes[0].endpoint.clone());
            app.terminal.active_endpoint_live = true;
            snapshot.tabs[0].columns[0].panes.push(Pane {
                stopped_reason: None,
                label: "p3".into(),
                pinned_name: None,
                tag: None,
                id: "p3".into(),
                session: "s3".into(),
                endpoint: b"/unused/p3.sock".to_vec(),
                live: false,
                attention: None,
            });
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                snapshot,
            )));
            let resized = surface_size(
                app.terminal_size().unwrap(),
                app.window.as_ref().unwrap().renderer.metrics(),
            )
            .unwrap();
            assert!(resized.rows < previous_size.rows);

            let stream = self.stream.as_mut().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut messages = Vec::new();
            loop {
                let mut header = [0; session::HEADER_BYTES];
                match stream.read_exact(&mut header) {
                    Ok(()) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        break;
                    }
                    Err(error) => panic!("input transport failed: {error}"),
                }
                let mut bytes = Vec::from(header);
                bytes.resize(session::client_message_len(&header).unwrap().unwrap(), 0);
                stream
                    .read_exact(&mut bytes[session::HEADER_BYTES..])
                    .unwrap();
                messages.push(session::decode_client_message(&bytes).unwrap());
            }
            assert!(
                messages
                    .iter()
                    .any(|message| matches!(message, ClientMessage::PreviewVertical { .. }))
            );
            assert!(
                messages.contains(&ClientMessage::Resize(resized)),
                "changed pane geometry did not resize the retained attachment"
            );
            let selections: Vec<_> = messages
                .into_iter()
                .filter_map(|message| match message {
                    ClientMessage::Selection(action) => Some(action),
                    _ => None,
                })
                .collect();
            assert!(
                matches!(
                    selections.as_slice(),
                    [
                        SelectionAction::Begin {
                            frame_revision: 1,
                            ..
                        },
                        SelectionAction::Update { .. },
                        SelectionAction::Finish { .. },
                    ]
                ),
                "unexpected selection wire sequence: {selections:?}"
            );

            // Geometry and attachment transitions still require a real presentation.
            app.handle_transport(frame(5, Screen::Alternate));
            assert_eq!(app.presented_revision(), None);
            assert!(!app.send_workspace(CommonAction::Focus(WorkspaceDirection::Right)));
            app.render();
            assert_eq!(app.presented_revision(), Some(5));
            app.window_event(
                event_loop,
                id,
                WindowEvent::Resized(PhysicalSize::new(900, 600)),
            );
            assert_eq!(app.presented_revision(), None);
            app.render();
            app.window_focused = true;
            app.links.pointer_inside = true;
            app.handle_transport(linked_frame(6, "https://example.com/6"));
            let workspace = app.workspace_scene().unwrap();
            let metrics = app.window.as_ref().unwrap().renderer.metrics();
            app.cursor = PhysicalPosition::new(
                f64::from(workspace.terminal.left + metrics.padding + metrics.width * 1.5),
                f64::from(workspace.terminal.top + metrics.padding + metrics.height * 0.5),
            );
            app.input
                .set_modifiers(winit::keyboard::ModifiersState::CONTROL);
            app.inspect_pointer_link(app.workspace_scene().as_deref());
            assert!(
                app.focused_link().is_some() && app.current_link().is_none(),
                "unpresented target is inert"
            );
            assert!(
                !app.handle_link_button(
                    ElementState::Pressed,
                    MouseButton::Left,
                    app.workspace_scene().as_deref()
                ),
                "an unpresented target cannot capture a press"
            );
            let highlighted =
                |app: &Application| app.links.shown.as_ref().map(|link| (link.row, link.column));
            app.render();
            assert_eq!(app.focused_link().unwrap().uri, "https://example.com/6");
            assert_eq!(highlighted(app), Some((0, 0)));
            // No notice disables links: the hover, hint and click below run
            // under a workspace notice, which the hovered link's hint outranks.
            app.workspace_model
                .apply(workspace::Response::Failure(workspace::Failure {
                    checkpoint: None,
                    code: "no-attention".into(),
                    detail: "No agent needs attention.".into(),
                }));
            app.render();
            assert_eq!(highlighted(app), Some((0, 0)), "a notice keeps the hover");
            assert!(app.status().contains("https://example.com/6"));
            // Output that keeps the target over the same cells keeps its
            // hover, hint and captured click, frame after frame.
            let kept = "file:///kept-across-output";
            app.handle_transport(linked_frame(7, kept));
            app.render();
            assert!(app.handle_link_button(
                ElementState::Pressed,
                MouseButton::Left,
                app.workspace_scene().as_deref()
            ));
            for revision in 8..11 {
                app.handle_transport(linked_frame(revision, kept));
                assert!(app.status().contains(kept), "output must not hide the hint");
                app.render();
                assert_eq!(
                    highlighted(app),
                    Some((0, 0)),
                    "output must not blink the hover"
                );
            }
            assert!(app.handle_link_button(
                ElementState::Released,
                MouseButton::Left,
                app.workspace_scene().as_deref()
            ));
            assert_eq!(
                app.links.notice(),
                Some("Only HTTP and HTTPS links can be opened. Copy other targets explicitly."),
                "a click across output revisions must activate its kept target"
            );
            app.links.focus = None;
            app.links.notice = None;
            assert!(app.workspace_model.notice().is_some());
            app.activate_accessible_link(0, 0, false);
            let refused = "Only HTTP and HTTPS links can be opened. Copy other targets explicitly.";
            assert_eq!(
                app.status(),
                refused,
                "a link result outranks an older notice"
            );
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Failure(
                workspace::Failure {
                    checkpoint: None,
                    code: "no-attention".into(),
                    detail: "Nothing is waiting.".into(),
                },
            )));
            assert_eq!(
                app.status(),
                "Nothing is waiting.",
                "a newer notice outranks it"
            );
            assert!(app.workspace_model.dismiss_no_attention());
            assert_eq!(
                app.status(),
                refused,
                "an older failure returns when the notice clears"
            );
            let now = Instant::now();
            app.links.show_notice(
                "Link handed to the desktop handler.",
                true,
                now,
                app.workspace_model.notice_serial(),
            );
            app.about_to_wait(event_loop);
            assert!(
                matches!(
                    event_loop.control_flow(),
                    ControlFlow::WaitUntil(at) if at <= now + LINK_SUCCESS_NOTICE
                ),
                "a success notice schedules its own wakeup"
            );
            app.links.show_notice(
                "Link handed to the desktop handler.",
                true,
                Instant::now() - LINK_SUCCESS_NOTICE,
                app.workspace_model.notice_serial(),
            );
            app.about_to_wait(event_loop);
            assert!(
                app.links.notice.is_none(),
                "a success clears at its deadline"
            );
            app.inspect_pointer_link(app.workspace_scene().as_deref());
            // Metadata repaints bar and sidebar controls, not the terminal link beneath a
            // still pointer. Exercise pane and popup with the sidebar both visible and hidden.
            let original_snapshot = app.workspace_model.snapshot().unwrap().clone();
            let original_size = app.window.as_ref().unwrap().renderer.size();
            let original_cursor = app.cursor;
            app.window_event(
                event_loop,
                id,
                WindowEvent::Resized(PhysicalSize::new(2000, 900)),
            );
            for (popup, sidebar_open) in
                [(false, true), (true, true), (false, false), (true, false)]
            {
                let mut snapshot = original_snapshot.clone();
                snapshot.sidebar = if sidebar_open {
                    workspace::Sidebar::Open
                } else {
                    workspace::Sidebar::Closed
                };
                if popup {
                    show_test_popup(&mut snapshot);
                    snapshot.tabs[0].popups[0].endpoint =
                        app.terminal.active_endpoint.clone().unwrap();
                }
                app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                    snapshot.clone(),
                )));
                let workspace = app.workspace_scene().unwrap();
                assert_eq!(workspace.sidebar().is_some(), sidebar_open);
                let metrics = app.window.as_ref().unwrap().renderer.metrics();
                app.cursor = PhysicalPosition::new(
                    f64::from(workspace.terminal.left + metrics.padding + metrics.width * 1.5),
                    f64::from(workspace.terminal.top + metrics.padding + metrics.height * 0.5),
                );
                app.render();
                let focus = app.links.focus.clone();
                use winit::keyboard::ModifiersState;
                for (modifiers, expected) in [
                    (ModifiersState::empty(), CursorIcon::Default),
                    (ModifiersState::CONTROL, CursorIcon::Pointer),
                    (ModifiersState::empty(), CursorIcon::Default),
                    (ModifiersState::SHIFT, CursorIcon::Default),
                    (
                        ModifiersState::CONTROL | ModifiersState::SHIFT,
                        CursorIcon::Default,
                    ),
                    (ModifiersState::CONTROL, CursorIcon::Pointer),
                    (ModifiersState::CONTROL, CursorIcon::Pointer),
                ] {
                    let previous = app.input.modifiers();
                    let generation = app.presentation.generation;
                    app.native_requests.redraw = false;
                    app.handle_window_event(id, WindowEvent::ModifiersChanged(modifiers.into()));
                    assert_eq!(
                        app.native_requests.redraw,
                        app.input.modifiers() != previous,
                        "only a modifier change refreshes the view"
                    );
                    assert_eq!(
                        app.presentation.generation, generation,
                        "modifiers alone change no presented content"
                    );
                    assert_eq!(app.links.focus, focus, "modifiers keep the hovered target");
                    assert_eq!(
                        app.window.as_ref().unwrap().effects.cursor,
                        Some(expected),
                        "the window cursor follows modifiers"
                    );
                }
                app.links.focus = None;
                assert_eq!(app.pointer_icon(false, None), CursorIcon::Default);
                app.links.focus = focus.clone();
                assert!(app.handle_link_button(
                    ElementState::Pressed,
                    MouseButton::Left,
                    app.workspace_scene().as_deref()
                ));
                for progress in [1, 2, 3] {
                    snapshot.tabs[0].columns[0].panes[0].attention = Some(workspace::Attention {
                        state: workspace::AttentionState::Working,
                        record: Some(workspace::AttentionRecord {
                            progress: Some(progress),
                            app: "claude".into(),
                            name: String::new(),
                            title: String::new(),
                            message: String::new(),
                            kind: None,
                            changed_at: 0,
                            stale: false,
                            others: 0,
                        }),
                    });
                    app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                        snapshot.clone(),
                    )));
                    assert_eq!(app.presentation.has_presented_geometry(), !sidebar_open);
                    assert_eq!(app.links.focus, focus, "sidebar progress must keep hover");
                    assert!(matches!(app.links.pressed, Some(LinkPress::Live(_))));
                    assert_eq!(app.current_link().unwrap().uri, kept);
                    app.render();
                    assert_eq!(highlighted(app), Some((0, 0)));
                }
                let mut codex = snapshot.clone();
                codex.codex_quota = Some(workspace::CodexQuota {
                    state: workspace::CodexQuotaState::Fresh,
                    observed_at: 1,
                    windows: Vec::new(),
                });
                let mut claude = codex.clone();
                claude.claude_quota = Some(workspace::ClaudeQuota {
                    state: workspace::ClaudeQuotaState::Fresh,
                    observed_at: 1,
                    windows: Vec::new(),
                });
                let mut combined = claude.clone();
                combined.codex_quota.as_mut().unwrap().observed_at += 1;
                combined.claude_quota.as_mut().unwrap().observed_at += 1;
                combined.tabs[0].columns[0].panes[0]
                    .attention
                    .as_mut()
                    .unwrap()
                    .record
                    .as_mut()
                    .unwrap()
                    .progress = Some(4);
                for snapshot in [codex, claude, combined, snapshot] {
                    app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                        snapshot,
                    )));
                    assert!(
                        !app.presentation.has_presented_geometry(),
                        "quota controls wait for repaint"
                    );
                    assert_eq!(app.links.focus, focus, "quota refresh must keep hover");
                    assert!(matches!(app.links.pressed, Some(LinkPress::Live(_))));
                    assert_eq!(app.current_link().unwrap().uri, kept);
                    app.render();
                    assert_eq!(highlighted(app), Some((0, 0)));
                }
                app.links.notice = None;
                assert!(app.handle_link_button(
                    ElementState::Released,
                    MouseButton::Left,
                    app.workspace_scene().as_deref()
                ));
                assert_eq!(
                    app.links.notice(),
                    Some(refused),
                    "the captured click must activate its kept target"
                );
            }
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                original_snapshot,
            )));
            app.cursor = original_cursor;
            app.window_event(event_loop, id, WindowEvent::Resized(original_size));
            app.render();
            // A target replaced by output retires its press for good, even
            // when it returns before the next frame.
            let press = |app: &mut Application, state| {
                assert!(app.handle_link_button(
                    state,
                    MouseButton::Left,
                    app.workspace_scene().as_deref()
                ));
            };
            press(app, ElementState::Pressed);
            app.handle_transport(linked_frame(11, "file:///replaced"));
            assert!(app.focused_link().is_none());
            app.handle_transport(linked_frame(12, kept));
            press(app, ElementState::Released);
            assert!(
                app.link_opener.is_none() && app.links.notice.is_none(),
                "a captured click cannot cross a frame replacement"
            );
            assert_eq!(app.focused_link().unwrap().uri, kept);
            // The hover follows a successor while the retired press is held.
            app.render();
            press(app, ElementState::Pressed);
            app.handle_transport(linked_frame(13, "file:///successor"));
            app.render();
            assert_eq!(app.focused_link().unwrap().uri, "file:///successor");
            assert_eq!(highlighted(app), Some((0, 0)));
            press(app, ElementState::Released);
            assert!(app.links.notice.is_none());
            // A presentation change retires a press over an unchanged target.
            press(app, ElementState::Pressed);
            app.presentation.invalidate();
            app.render();
            press(app, ElementState::Released);
            assert!(
                app.links.notice.is_none(),
                "a presentation change retires a captured press"
            );
            app.handle_transport(linked_frame(14, ""));
            app.render();
            assert_eq!(
                highlighted(app),
                None,
                "an overwritten target loses its hover"
            );
            app.handle_transport(linked_frame(15, "file:///modifier-mismatch"));
            app.render();
            let link = app.links.focus.clone().map(LinkPress::Live);
            app.input
                .set_modifiers(winit::keyboard::ModifiersState::empty());
            app.links.pressed = link.clone();
            assert!(app.handle_link_button(
                ElementState::Released,
                MouseButton::Left,
                app.workspace_scene().as_deref()
            ));
            assert!(
                app.links.notice.is_none(),
                "a link release without Ctrl must not activate its target"
            );
            app.links.pressed = link.clone();
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseWheel {
                    device_id,
                    delta: MouseScrollDelta::LineDelta(0.0, 1.0),
                    phase: TouchPhase::Moved,
                },
            );
            assert!(
                app.links.pressed.is_none(),
                "scroll input must retire a captured link press immediately"
            );
            app.links.pressed = link.clone();
            app.cursor = PhysicalPosition::new(0.0, 0.0);
            assert!(!app.handle_link_button(
                ElementState::Pressed,
                MouseButton::Left,
                app.workspace_scene().as_deref()
            ));
            assert!(
                app.links.pressed.is_none(),
                "a fresh ordinary press must retire a missed link release"
            );
            app.links.pressed = link.clone();
            app.set_workspace_focus(WorkspaceFocus::Panes);
            assert!(
                app.links.pressed.is_none(),
                "leaving terminal focus must retire a captured link press"
            );
            app.set_workspace_focus(WorkspaceFocus::Terminal);
            let size = surface_size(
                app.terminal_size().unwrap(),
                app.window.as_ref().unwrap().renderer.metrics(),
            )
            .unwrap();
            let TransportEvent::Server(ServerMessage::Frame(mut scrolled)) = linked_frame(16, "")
            else {
                unreachable!()
            };
            let mut blank = scrolled.rows[0].cells[0].clone();
            blank.width = orbit_protocol::CellWidth::Narrow;
            blank.text.clear();
            blank.hyperlink.clear();
            scrolled.dimensions = Dimensions {
                cols: size.cols,
                rows: size.rows,
            };
            scrolled.screen = Screen::Primary;
            scrolled.scroll_position = orbit_protocol::ScrollPosition {
                rows_from_live: 12,
                history_rows: 12,
            };
            scrolled.rows = vec![
                orbit_protocol::Row {
                    wrapped: false,
                    wrap_continuation: false,
                    cells: vec![blank; usize::from(size.cols)],
                };
                usize::from(size.rows)
            ];
            let mut tick_frame = scrolled.clone();
            tick_frame.revision = 17;
            tick_frame.scroll_position.rows_from_live = 13;
            tick_frame.scroll_position.history_rows = 13;
            app.handle_transport(TransportEvent::Server(ServerMessage::Frame(scrolled)));
            assert!(
                app.scrollback_rect(app.workspace_scene().as_deref())
                    .is_none()
            );
            app.render();
            let pill = app
                .scrollback_rect(app.workspace_scene().as_deref())
                .expect("the presented scrollback pill is actionable");
            assert!(
                app.send(ClientMessage::Selection(SelectionAction::Autoscroll {
                    direction: session::VerticalDirection::Up,
                    position: session::SelectionPosition { x: 1.0, y: 1.0 },
                }))
            );
            assert!(!app.send(ClientMessage::ScrollVertical {
                frame_revision: 16,
                rows: -1
            }));
            assert_eq!(
                app.terminal.pending_viewport,
                Some(PendingViewportRequest::SelectionTick(
                    session::VerticalDirection::Up
                ))
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(
                        f64::from(pill.left + 1.0),
                        f64::from(pill.top + pill.height / 2.0),
                    ),
                },
            );
            for event in [
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                },
                WindowEvent::MouseWheel {
                    device_id,
                    delta: MouseScrollDelta::LineDelta(0.0, 1.0),
                    phase: TouchPhase::Moved,
                },
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Released,
                    button: MouseButton::Left,
                },
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                },
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Released,
                    button: MouseButton::Left,
                },
            ] {
                app.window_event(event_loop, id, event);
            }
            let stream = self.stream.as_mut().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let mut returns = || {
                let mut count = 0;
                loop {
                    let mut header = [0; session::HEADER_BYTES];
                    if stream.read_exact(&mut header).is_err() {
                        break;
                    }
                    let mut bytes = Vec::from(header);
                    bytes.resize(session::client_message_len(&header).unwrap().unwrap(), 0);
                    stream
                        .read_exact(&mut bytes[session::HEADER_BYTES..])
                        .unwrap();
                    count += usize::from(
                        session::decode_client_message(&bytes).unwrap()
                            == ClientMessage::ReturnToLive,
                    );
                }
                count
            };
            assert_eq!(returns(), 0, "return waits for the outstanding tick");
            let response = ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
                requested_rows: -1,
                applied_rows: -1,
                frame: tick_frame,
                next: orbit_protocol::session::PreviewOutcome::Viewport {
                    cols: size.cols,
                    edge_reached: true,
                    rows: Vec::new(),
                },
            });
            session::encode_server_message(&response).expect("canonical Orbit scroll response");
            app.handle_transport(TransportEvent::Server(response));
            assert!(
                app.terminal.model.is_attached(),
                "{:?}",
                app.terminal.model.connection()
            );
            assert_eq!(
                returns(),
                1,
                "the pill sends one semantic action after the tick"
            );
            assert!(app.send(ClientMessage::ScrollVertical {
                frame_revision: 17,
                rows: -1
            }));
            assert!(
                !app.send(ClientMessage::Selection(SelectionAction::Autoscroll {
                    direction: session::VerticalDirection::Up,
                    position: session::SelectionPosition { x: 1.0, y: 1.0 },
                }))
            );
            assert!(app.send(ClientMessage::ReturnToLive));
            assert_eq!(returns(), 0, "return waits for an ordinary scroll batch");
            app.handle_transport(TransportEvent::Server(ServerMessage::Failure(
                orbit_protocol::session::Failure {
                    code: FailureCode::InvalidInput,
                    detail: "deferred batch rejected".into(),
                },
            )));
            assert!(
                app.terminal.model.is_attached(),
                "{:?}",
                app.terminal.model.connection()
            );
            assert_eq!(returns(), 1, "return follows the rejected scroll batch");
            assert!(app.send(ClientMessage::ScrollVertical {
                frame_revision: 17,
                rows: -1
            }));
            assert!(
                !app.send(ClientMessage::Selection(SelectionAction::Autoscroll {
                    direction: session::VerticalDirection::Up,
                    position: session::SelectionPosition { x: 1.0, y: 1.0 },
                }))
            );
            assert!(app.send(ClientMessage::ReturnToLive));
            assert_eq!(returns(), 0);
            app.handle_transport(TransportEvent::InvalidInput("bad input".into()));
            assert!(app.terminal.model.is_attached());
            assert_eq!(returns(), 0, "a local failure cancels the queued return");
            let original_transport = app.terminal.transport.take().unwrap();
            let socket =
                std::env::temp_dir().join(format!("venus-admission-{}.sock", std::process::id()));
            let listener = UnixListener::bind(&socket).unwrap();
            let resume_writer = Arc::new(Barrier::new(2));
            let writer_gate = Arc::clone(&resume_writer);
            let (paused, writer_paused) = mpsc::channel();
            app.terminal.transport = Some(Transport::start(socket.clone(), move || {
                paused.send(()).unwrap();
                writer_gate.wait();
            }));
            let (blocked_stream, _) = listener.accept().unwrap();
            let transport = app.terminal.transport.as_ref().unwrap();
            // Hold the writer in its encoding-error wake so Full cannot race a dequeue.
            transport
                .send(ClientMessage::ScrollVertical {
                    frame_revision: 17,
                    rows: 0,
                })
                .unwrap();
            writer_paused.recv_timeout(Duration::from_secs(3)).unwrap();
            let mut admission = Ok(());
            for _ in 0..512 {
                admission = transport.send(ClientMessage::ReturnToLive);
                if admission.is_err() {
                    break;
                }
            }
            assert_eq!(admission, Err(crate::SendError::Full));
            let requests = [
                ClientMessage::ScrollVertical {
                    frame_revision: 17,
                    rows: -1,
                },
                ClientMessage::Selection(SelectionAction::Autoscroll {
                    direction: session::VerticalDirection::Up,
                    position: session::SelectionPosition { x: 1.0, y: 1.0 },
                }),
            ];
            for request in &requests {
                assert!(!app.send(request.clone()));
                assert_eq!(app.terminal.pending_viewport, None);
            }
            resume_writer.wait();
            blocked_stream.shutdown(std::net::Shutdown::Both).unwrap();
            drop(blocked_stream);
            drop(listener);
            std::fs::remove_file(&socket).unwrap();
            app.terminal.transport = Some(Transport::start(socket, || {}));
            let deadline = Instant::now() + Duration::from_secs(3);
            while app
                .terminal
                .transport
                .as_ref()
                .unwrap()
                .send(ClientMessage::ReturnToLive)
                != Err(crate::SendError::Closed)
            {
                assert!(
                    Instant::now() < deadline,
                    "transport closes after connect failure"
                );
                thread::sleep(Duration::from_millis(1));
            }
            for request in requests {
                assert!(!app.send(request));
                assert_eq!(app.terminal.pending_viewport, None);
            }
            app.terminal.transport = Some(original_transport);
            let snapshot = app.workspace_model.snapshot().unwrap().clone();
            app.links.pressed = link.clone();
            app.handle_workspace(WorkspaceEvent::Unavailable {
                notice: "Cannot reach Eon.".into(),
                detail: None,
            });
            assert_eq!(app.presented_revision(), None);
            assert!(
                !matches!(app.links.pressed, Some(LinkPress::Live(_))),
                "the presentation change must retire its captured press"
            );
            app.workspace_model
                .apply(workspace::Response::Snapshot(snapshot));
            app.refresh_client_view();

            app.window_event(
                event_loop,
                id,
                WindowEvent::Resized(PhysicalSize::new(100, 600)),
            );
            let scene = app.workspace_scene().unwrap();
            assert!(scene.tab_scroll_limit() > 0.0);
            for position in [
                PhysicalPosition::new(10.0, 1.0),
                PhysicalPosition::new(
                    f64::from(scene.tabs[0].rect.right() + 1.0),
                    f64::from(scene.tab_viewport.height / 2.0),
                ),
            ] {
                app.tab_scroll = 0.0;
                app.presentation.invalidate();
                app.render();
                app.cursor = position;
                assert_eq!(
                    app.workspace_scene()
                        .unwrap()
                        .hit_test(position.x as f32, position.y as f32),
                    None
                );
                app.window_event(
                    event_loop,
                    id,
                    WindowEvent::MouseWheel {
                        device_id,
                        delta: MouseScrollDelta::LineDelta(0.0, -1.0),
                        phase: TouchPhase::Moved,
                    },
                );
                assert!(
                    app.tab_scroll > 0.0,
                    "wheel over tab-strip gaps must scroll tabs"
                );
            }
            // A healthy workspace handoff keeps only cosmetic position,
            // including when several selections arrive before a frame.
            app.window_event(
                event_loop,
                id,
                WindowEvent::Resized(PhysicalSize::new(960, 600)),
            );
            app.window_focused = true;
            let animation_active = |app: &Application| {
                app.window
                    .as_ref()
                    .unwrap()
                    .renderer
                    .cursor_animation_active()
            };
            let root = self.listener.local_addr().unwrap();
            let root = root.as_pathname().unwrap().parent().unwrap();
            let sockets = [
                root.join("tail-a.sock"),
                root.join("tail-b.sock"),
                root.join("tail-popup.sock"),
            ];
            let listeners = sockets
                .each_ref()
                .map(|socket| UnixListener::bind(socket).unwrap());
            let mut snapshot = app.workspace_model.snapshot().unwrap().clone();
            for (tab, socket) in snapshot.tabs.iter_mut().zip(&sockets) {
                tab.columns[0].panes[0].endpoint = socket.clone().into_os_string().into_vec();
            }
            app.workspace_socket = Some(root.join("workspace.sock"));
            app.terminal.active_endpoint_live = true;
            let cursor_frame = |revision, x| {
                let TransportEvent::Server(ServerMessage::Frame(mut frame)) =
                    linked_frame(revision, "https://example.invalid/tail")
                else {
                    unreachable!()
                };
                for cell in &mut frame.rows[0].cells {
                    cell.width = orbit_protocol::CellWidth::Narrow;
                    cell.text = "x".into();
                }
                frame.cursor.visible = true;
                frame.cursor.viewport = Some(orbit_protocol::CursorViewport {
                    x,
                    y: 0,
                    at_wide_tail: false,
                });
                TransportEvent::Server(ServerMessage::Frame(frame))
            };
            app.handle_transport(cursor_frame(1024, 0));
            app.render();
            let mut streams = Vec::new();
            for index in [1, 0, 1, 0] {
                snapshot.active_tab = snapshot.tabs[index].id.clone();
                app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                    snapshot.clone(),
                )));
                streams.push(listeners[index].accept().unwrap().0);
                assert!(app.terminal.model.scene().is_none());
                app.render();
                assert!(!animation_active(app));
                assert!(app.next_animation.is_none());
                app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
                app.render();
                assert!(app.terminal.model.scene().is_none());
                if streams.len() == 1 {
                    app.handle_transport(cursor_frame(1, 1));
                    app.render();
                    assert!(animation_active(app));
                    thread::sleep(Duration::from_millis(20));
                    app.render();
                }
            }
            app.handle_transport(cursor_frame(1, 0));
            app.render();
            assert!(animation_active(app));
            app.handle_transport(TransportEvent::Lost("cursor proof disconnect".into()));
            assert!(!animation_active(app));
            assert!(app.next_animation.is_none());
            // Recovery may display the last complete Scene while waiting,
            // but its first fresh cursor must snap after a real failure.
            app.terminal.model.prepare_reconnect();
            app.render();
            app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
            app.render();
            app.handle_transport(cursor_frame(1, 1));
            app.render();
            assert!(!animation_active(app));
            // A retained failure Scene is static even if its layout moves,
            // and cannot seed continuity into another attachment.
            app.handle_transport(TransportEvent::Lost("cursor layout disconnect".into()));
            app.render();
            let mut header = snapshot.tabs[0].columns[0].panes[0].clone();
            header.id = "offline-header".into();
            header.session = "offline-session".into();
            header.live = false;
            snapshot.tabs[0].columns[0].panes.insert(0, header);
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                snapshot.clone(),
            )));
            app.render();
            assert!(
                !animation_active(app),
                "a retained failure frame must not animate"
            );
            snapshot.active_tab = snapshot.tabs[1].id.clone();
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                snapshot,
            )));
            streams.push(listeners[1].accept().unwrap().0);
            app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
            app.render();
            app.handle_transport(cursor_frame(1, 0));
            app.render();
            assert!(
                !animation_active(app),
                "a failed attachment must not seed a healthy handoff"
            );
            app.set_orbit_attachment(Some(b"replacement".to_vec()), false);
            assert!(app.status().contains("selected Eon pane is offline"));
            assert_eq!(app.presented_revision(), None);
            assert!(
                app.pointer_link(app.links.unshifted, app.workspace_scene().as_deref())
                    .is_none()
            );
            check_sidebar_wheel_bursts(app, event_loop, id);
            let mut attached = app.workspace_model.snapshot().unwrap().clone();
            let mut popup_only = attached.clone();
            popup_only.active_tab = popup_only.tabs[0].id.clone();
            show_test_popup(&mut popup_only);
            popup_only.tabs[0].columns.clear();
            popup_only.tabs[0].selected_pane = None;
            let popup_endpoint = sockets[2].clone().into_os_string().into_vec();
            popup_only.tabs[0].popups[0]
                .endpoint
                .clone_from(&popup_endpoint);
            let snapshot_event =
                |snapshot| WorkspaceEvent::Response(workspace::Response::Snapshot(snapshot));
            app.bar_items.clear();
            app.next_clock = None;
            app.next_reading = None;
            app.next_disk = None;
            app.next_gpu = None;
            app.handle_workspace(snapshot_event(popup_only.clone()));
            streams.push(listeners[2].accept().unwrap().0);
            assert!(app.terminal.transport.is_some());
            assert!(app.terminal.model.scene().is_none());
            assert_eq!(
                app.workspace_model.active_attachment(),
                Some((popup_endpoint.as_slice(), true))
            );
            assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);
            app.set_workspace_focus(WorkspaceFocus::Tabs);
            attached.active_tab.clone_from(&attached.tabs[1].id);
            app.handle_workspace(snapshot_event(attached.clone()));
            streams.push(listeners[1].accept().unwrap().0);
            assert_eq!(app.workspace_focus, WorkspaceFocus::Tabs);
            app.handle_workspace(snapshot_event(popup_only));
            streams.push(listeners[2].accept().unwrap().0);
            assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);
            // An offline pane leaves no reconnect cause once these Orbit sockets go.
            attached.tabs[1].columns[0].panes[0].live = false;
            app.handle_workspace(snapshot_event(attached));
            drop(streams);
            drop(listeners);
            for socket in sockets {
                std::fs::remove_file(socket).unwrap();
            }
            self.checked = true;
            let proxy = self.app.events.clone();
            self.idle_timer = Some(thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                proxy.send(UserEvent::Transport);
                thread::sleep(Duration::from_millis(150));
                proxy.send(UserEvent::Exit);
            }));
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if self.checked {
                self.app.about_to_wait(event_loop);
                assert_eq!(event_loop.control_flow(), ControlFlow::Wait);
            }
        }

        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
            if self.checked && matches!(event, UserEvent::Transport) {
                self.app.user_event(event_loop, event);
                self.idle_drained = true;
                return;
            }
            if matches!(event, UserEvent::Exit) {
                assert!(
                    self.idle_drained,
                    "the idle host drains an empty transport wake"
                );
                assert_eq!(
                    self.idle_redraws, 1,
                    "no redraw after the idle scene settles"
                );
                self.app.window_focused = false;
                let mut requests = Vec::new();
                run_presentation_control(&b"present\npresent\npart"[..], |event| {
                    let exit = matches!(event, UserEvent::Exit);
                    let mut native = |app: &mut Application, request| {
                        requests.push(request);
                        app.apply_winit_request(event_loop, request);
                    };
                    self.app.handle_user_event(event, &mut native);
                    self.app.apply_native_requests(&mut native);
                    assert_eq!(
                        event_loop.exiting(),
                        exit,
                        "attention must be issued before native exit"
                    );
                    true
                });
                assert_eq!(
                    requests,
                    [
                        NativeRequest::Present,
                        NativeRequest::Present,
                        NativeRequest::Exit
                    ]
                );
                self.idle_checked = true;
            }
        }
    }

    let root = std::env::temp_dir().join(format!("venus-live-input-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let orbit_socket = root.join("orbit.sock");
    let workspace_socket = root.join("workspace.sock");
    let listener = UnixListener::bind(&orbit_socket).unwrap();
    let workspace_listener = UnixListener::bind(&workspace_socket).unwrap();
    let snapshot = Snapshot {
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
        workspaces: vec![eon_workspace_protocol::v52::WorkspaceInfo {
            id: "s1".into(),
            persistent_id: Some("s1".into()),
            registration_error: None,
            name: None,
            tab_count: 2,
            attention: None,
            recency: 0,
        }],
        active_tab: "t1".into(),
        geometry: eon_workspace_protocol::v52::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: Vec::new(),
        tabs: (1..=2)
            .map(|index| Tab {
                inert: false,
                pending: false,
                selected_popup: None,
                popups: Vec::new(),
                id: format!("t{index}"),
                directory: b"/tmp".to_vec(),
                selected_pane: Some(format!("p{index}")),
                columns: vec![eon_workspace_protocol::v52::Column {
                    panes: vec![Pane {
                        stopped_reason: None,
                        label: format!("p{index}"),
                        pinned_name: None,
                        tag: None,
                        id: format!("p{index}"),
                        session: format!("s{index}"),
                        endpoint: root
                            .join(format!("pane-{index}.sock"))
                            .into_os_string()
                            .into_vec(),
                        live: true,
                        attention: None,
                    }],
                    expanded: format!("p{index}"),
                }],
                attention_rollup: None,
            })
            .collect(),
        codex_quota: None,
        claude_quota: None,
        google_quota: None,
        google_quota_failure: None,
        codex_quota_failure: None,
        claude_quota_failure: None,
        running: None,
        busy: None,
        sidebar: eon_workspace_protocol::v52::Sidebar::Open,
        attention_queue: Vec::new(),
    };
    let response = workspace::Response::Snapshot(snapshot.clone());
    let (sender, actions) = mpsc::channel();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            loop {
                let (mut stream, _) = workspace_listener.accept().unwrap();
                let mut header = [0; workspace::HEADER_BYTES];
                stream.read_exact(&mut header).unwrap();
                let mut bytes = Vec::from(header);
                bytes.resize(workspace::declared_message_len(&header).unwrap(), 0);
                stream
                    .read_exact(&mut bytes[workspace::HEADER_BYTES..])
                    .unwrap();
                let action = workspace::decode_request(&bytes).unwrap().action;
                // Closing a subscription leaves Venus refreshing on its interval.
                if matches!(action, WorkspaceAction::Subscribe { .. }) {
                    continue;
                }
                stream
                    .write_all(&workspace::encode_response(&response).unwrap())
                    .unwrap();
                if action != WorkspaceAction::Workspace(CommonAction::Inspect) {
                    sender.send(action).unwrap();
                    break;
                }
            }
        }
    });
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let mut app = Application::new(
        launch::launch_arguments(
            [
                "--font-family",
                "DejaVu Sans Mono",
                "--font-size",
                "20",
                "--line-height",
                "1.5",
            ]
            .into_iter()
            .map(OsString::from)
            .chain([orbit_socket.into_os_string()]),
            None,
        )
        .unwrap(),
        EventSink::Winit(event_loop.create_proxy()),
    );
    // This input fixture supplies its own attachment and frames; native
    // startup admission has separate coverage.
    app.initial_scale_pending = false;
    assert!(app.status().starts_with("Connecting to Orbit"));
    app.workspace_model
        .apply(workspace::Response::Snapshot(snapshot));
    assert!(
        app.status().is_empty(),
        "normal workspace attachment must not announce its connection"
    );
    app.workspace_transport = Some(WorkspaceTransport::start(workspace_socket, || {}));
    let mut probe = Probe {
        app,
        listener,
        stream: None,
        actions,
        checked: false,
        idle_redraws: 0,
        idle_drained: false,
        idle_checked: false,
        idle_timer: None,
    };
    event_loop.run_app(&mut probe).unwrap();
    assert!(probe.checked);
    assert!(probe.idle_checked);
    probe.idle_timer.take().unwrap().join().unwrap();
    drop(probe);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn renderer_failure_uses_non_gpu_diagnostics_until_success() {
    let mut notice = None;
    let mut presentation = PresentationState::default();
    let candidate = presentation.candidate(Some(7));
    presentation.publish(candidate);
    let mut titles = Vec::new();
    let mut diagnostics = Vec::new();
    let mut alerts = 0;

    for error in ["the Venus glyph atlas is full", "a later renderer failure"] {
        if record_render_failure(
            &mut notice,
            &mut presentation,
            error,
            |title| titles.push(title.to_owned()),
            |message| diagnostics.push(format!("venus: {message}")),
        )
        .is_some()
        {
            alerts += 1;
        }
    }

    let failure = "Venus renderer failure: the Venus glyph atlas is full";
    assert!(!presentation.has_presented_geometry());
    assert_eq!(titles, [failure]);
    assert_eq!(diagnostics, [format!("venus: {failure}")]);
    assert_eq!(alerts, 1);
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
fn launch_values_project_to_native_window_attributes() {
    let parse = |arguments: &[&str]| {
        launch::launch_arguments(arguments.iter().map(OsString::from), None).unwrap()
    };

    let default = parse(&[]);
    let attributes = window_attributes(
        default.decorations,
        default.background_opacity,
        default.background_blur,
    );
    assert!(attributes.decorations && !attributes.transparent && !attributes.blur);

    for value in ["0", "0.88", "1"] {
        let parsed = parse(&[
            "--no-decorations",
            "--background-opacity",
            value,
            "--background-blur",
            "--workspace",
            "eon.sock",
        ]);
        let attributes = window_attributes(
            parsed.decorations,
            parsed.background_opacity,
            parsed.background_blur,
        );
        assert!(attributes.blur);
        assert_eq!(attributes.transparent, value != "1");
    }
}

#[test]
fn cursor_animation_deadline_stops_when_inactive_unfocused_or_occluded() {
    let now = Instant::now();
    let mut deadline = None;

    assert!(!update_animation_deadline(true, true, &mut deadline, now));
    assert_eq!(deadline, Some(now + ANIMATION_FRAME_INTERVAL));
    assert!(update_animation_deadline(
        true,
        true,
        &mut deadline,
        now + ANIMATION_FRAME_INTERVAL,
    ));
    assert_eq!(
        deadline,
        Some(now + ANIMATION_FRAME_INTERVAL.saturating_mul(2))
    );

    for (active, focused, occluded) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let allowed = cursor_animation_allowed(focused, occluded);
        assert!(!update_animation_deadline(
            active,
            allowed,
            &mut deadline,
            now,
        ));
        assert_eq!(deadline, None);
    }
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
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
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
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
        snapshot.clone(),
    ));
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "offline pane"
    );
    snapshot.tabs[0].columns[0].panes[0].live = true;
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
        snapshot.clone(),
    ));
    workspace.mark_unavailable("supervisor unavailable", false);
    assert!(
        project(&workspace, &view).terminal.is_none(),
        "unavailable workspace"
    );
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
        snapshot.clone(),
    ));

    snapshot.tabs[0].selected_pane = Some("p2".into());
    snapshot.tabs[0].columns[0].expanded = "p2".into();
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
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
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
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
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(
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
    workspace.apply(eon_workspace_protocol::v52::Response::Snapshot(snapshot));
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
        eon_workspace_protocol::v52::decode_focus_report(&bytes).unwrap(),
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
        eon_workspace_protocol::v52::decode_focus_report(&frame()).unwrap(),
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
        EventSink::Host(Arc::new(|_| true)),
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
    let state = app.window.as_ref().unwrap();
    let before_loss = state.effects.ime_sends;
    state.renderer.lose_device_for_test();
    app.render();
    let composition_cleared = app.input.preedit().is_empty();
    app.route_window_event(WindowEvent::Focused(false));
    app.route_window_event(WindowEvent::Focused(true));
    app.handle_transport(frame(3));
    let after_focus_and_output = app.window.as_ref().unwrap().effects.ime_sends;
    app.route_window_event(resize(962));
    app.render();
    assert!(app.terminal.model.is_attached());
    app.send(key(session::KeyAction::Release, None));
    app.route_window_event(ime("落"));
    app.complete_paste(Ok(ClientMessage::Paste(b"late".to_vec())));
    assert_eq!(
        text_through_marker(&mut app),
        [],
        "terminal text leaked after loss"
    );
    assert!(composition_cleared && app.input.preedit().is_empty());
    assert_eq!(after_focus_and_output, before_loss + 1);
    let effects = &app.window.as_ref().unwrap().effects;
    assert_eq!(effects.ime, Some((false, None)));
    // VEN-C2 resends once on resize, even when permission stays false.
    assert_eq!(effects.ime_sends, after_focus_and_output + 1);
    assert_eq!(
        app.render_notice.as_deref(),
        Some("Venus renderer failure: the Venus GPU device was lost")
    );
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
#[cfg(target_os = "linux")]
fn wayland_ime_publishes_latest_rectangle_on_present_and_reentry() {
    let mut ime = WaylandIme::new(1.0);
    let physical = |scale| {
        (
            PhysicalPosition::new(20.0 * scale, 40.0 * scale),
            PhysicalSize::new(12.0 * scale, 8.0 * scale),
        )
    };
    let logical = (LogicalPosition::new(20, 40), LogicalSize::new(12, 8));

    ime.update(true, Some(physical(1.0)));
    assert_eq!(ime.presented(), None);
    assert!(ime.enabled());
    assert_eq!(ime.presented(), Some(logical));
    ime.update(true, Some(physical(1.0)));
    assert_eq!(ime.presented(), None);
    // Native leave alone leaves the eligible caret available for a later enter.
    assert!(ime.enabled());
    assert_eq!(ime.presented(), Some(logical));
    ime.update(true, None);
    assert_eq!(ime.presented(), None);
    ime.update(true, Some(physical(1.0)));
    assert_eq!(ime.presented(), Some(logical));

    ime.scale_factor = 2.0;
    ime.update(true, Some(physical(2.0)));
    assert_eq!(ime.presented(), None);
    for x in [46.0, 48.0, 44.0] {
        ime.update(
            true,
            Some((PhysicalPosition::new(x, 80.0), physical(2.0).1)),
        );
    }
    assert_eq!(
        ime.presented(),
        Some((LogicalPosition::new(22, 40), logical.1))
    );
    assert_eq!(ime.presented(), None);
    ime.update(false, Some(physical(2.0)));
    assert_eq!(ime.presented(), None);
    ime.update(true, Some(physical(2.0)));
    assert_eq!(ime.presented(), None);
    assert!(ime.enabled());
    assert_eq!(ime.presented(), Some(logical));
}

#[test]
#[cfg(target_os = "linux")]
fn wayland_ime_matches_winit_physical_rounding_at_fractional_scale() {
    let mut ime = WaylandIme::new(1.2);
    ime.update(
        true,
        Some((
            PhysicalPosition::new(12.55, 24.0),
            PhysicalSize::new(12.55, 12.0),
        )),
    );
    assert!(ime.enabled());
    assert_eq!(
        ime.presented(),
        Some((LogicalPosition::new(11, 20), LogicalSize::new(11, 10)))
    );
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
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn quit_prompt_refreshes_and_a_stop_in_flight_holds_enter() {
    use eon_workspace_protocol::v52::{self as workspace, BusyTerminals};
    use winit::keyboard::ModifiersState;

    run_quit_probe("quit", |app, event_loop, busy, actions, _| {
        let described = described_dialog;
        // Alt+Shift+Q opens the quit prompt while p1 is busy.
        app.input
            .set_modifiers(ModifiersState::ALT | ModifiersState::SHIFT);
        assert!(press_shortcut(app, event_loop, KeyCode::KeyQ));
        assert!(release_shortcut(app, event_loop, KeyCode::KeyQ));
        app.input.set_modifiers(ModifiersState::empty());
        assert!(quit_prompt_open(app));
        let asked = described(app);
        assert_eq!(asked.as_ref(), app.dialog_scene().as_deref());
        assert!(press_shortcut(app, event_loop, KeyCode::Enter));
        assert!(release_shortcut(app, event_loop, KeyCode::Enter));
        assert!(quit_prompt_open(app));
        assert_eq!(app.quit, QuitProgress::Idle);

        // p1's command ends: only `busy` changes, and the prompt is drawn and described again.
        let generation = app.presentation.generation;
        let mut idle = busy.clone();
        idle.busy = Some(BusyTerminals {
            terminals: vec![],
            omitted: 0,
        });
        app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
            idle,
        )));
        assert!(
            app.presentation.generation > generation,
            "the prompt is redrawn"
        );
        assert_ne!(described(app), asked);
        assert_eq!(
            described(app).as_ref(),
            app.dialog_scene().as_deref(),
            "AccessKit reads the new prompt"
        );

        // A fresh Enter after the dialog actually draws sends one Stop.
        app.render();
        assert!(app.close_prompt.as_ref().unwrap().shown.is_some());
        assert!(press_shortcut(app, event_loop, KeyCode::Enter));
        assert!(release_shortcut(app, event_loop, KeyCode::Enter));
        assert!(app.close_prompt.is_none());
        let QuitProgress::Stopping(ticket) = app.quit else {
            panic!("Enter queues the Stop");
        };
        assert_eq!(actions.recv_timeout(Duration::from_secs(5)), Ok(stop_g7()));
        // While it is in flight, another Enter is taken by the shortcut chain, so it reaches
        // no terminal, and sends no second Stop.
        assert!(press_shortcut(app, event_loop, KeyCode::Enter));
        assert!(release_shortcut(app, event_loop, KeyCode::Enter));
        assert_eq!(app.quit, QuitProgress::Stopping(ticket));
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());
        // Alt+Shift+D still detaches.
        app.input
            .set_modifiers(ModifiersState::ALT | ModifiersState::SHIFT);
        assert!(press_shortcut(app, event_loop, KeyCode::KeyD));
        assert!(event_loop.exiting());
    });
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn a_close_request_quits_as_alt_shift_q_does() {
    use eon_workspace_protocol::v52::{self as workspace, BusyTerminals};

    run_quit_probe("close", |app, event_loop, busy, actions, terminal| {
        let id = app.window.as_ref().unwrap().native.id().unwrap();
        let close = |app: &mut Application| {
            app.window_event(event_loop, id, WindowEvent::CloseRequested);
        };
        let show = |app: &mut Application, snapshot: &workspace::Snapshot| {
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                snapshot.clone(),
            )));
        };

        let escape = |app: &mut Application| {
            assert!(press_shortcut(app, event_loop, KeyCode::Escape));
            assert!(release_shortcut(app, event_loop, KeyCode::Escape));
        };
        let mut idle = busy.clone();
        idle.busy = Some(BusyTerminals {
            terminals: vec![],
            omitted: 0,
        });

        // While p1 is busy, a close request opens the quit prompt and the window stays.
        close(app);
        assert!(quit_prompt_shown(app));
        assert!(!event_loop.exiting());
        // A second close request leaves the prompt open.
        close(app);
        assert!(quit_prompt_shown(app));
        // p1's command ends while the prompt is open: the prompt still owns the answer, so
        // another close and the snapshots after it send no Stop without Enter.
        show(app, &idle);
        close(app);
        show(app, &idle);
        assert!(quit_prompt_shown(app));
        assert_eq!(app.quit, QuitProgress::Idle);
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());
        assert!(!event_loop.exiting());
        // Esc cancels, stopping nothing.
        escape(app);
        assert!(app.close_prompt.is_none());
        assert_eq!(app.dialog_scene(), None);
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());

        // A close request over the attention inbox or Shortcuts shows the quit prompt in its
        // place, and Esc answers the prompt. The dialog changes once, so the attached terminal
        // never regains focus in between.
        show(app, &busy);
        app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
        app.window_event(event_loop, id, WindowEvent::Focused(true));
        terminal_focus(terminal);
        app.set_attention_inbox(true);
        assert_eq!(terminal_focus(terminal), [session::FocusEvent::Lost]);
        close(app);
        assert!(!app.attention_inbox.open);
        assert!(quit_prompt_shown(app));
        assert!(terminal_focus(terminal).is_empty(), "no focus-in between");
        escape(app);
        assert_eq!(app.dialog_scene(), None);
        assert_eq!(terminal_focus(terminal), [session::FocusEvent::Gained]);
        app.set_shortcut_viewer(true);
        close(app);
        assert!(!app.shortcut_viewer.open);
        assert!(quit_prompt_shown(app));
        escape(app);
        assert_eq!(app.dialog_scene(), None);
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());

        // While every terminal is idle, a close request quits without asking once the next
        // snapshot confirms it, and the window stays until the Stop is answered.
        show(app, &idle);
        close(app);
        assert_eq!(app.quit, QuitProgress::Pending);
        show(app, &idle);
        assert!(app.close_prompt.is_none());
        let QuitProgress::Stopping(ticket) = app.quit else {
            panic!("the close request queues the Stop");
        };
        assert_eq!(actions.recv_timeout(Duration::from_secs(5)), Ok(stop_g7()));
        assert!(!event_loop.exiting());

        // The Stop fails; without a running-windows summary (eonbase) a close request detaches.
        app.handle_workspace(WorkspaceEvent::Answered {
            ticket,
            accepted: false,
            popup: None,
        });
        let mut eonbase = idle;
        eonbase.running = None;
        show(app, &eonbase);
        close(app);
        assert!(event_loop.exiting());
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());
    });
}

/// An empty Orbit frame at `revision`.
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

/// A press outside the shortcut viewer, over the presented terminal, closes it and restores
/// terminal focus; that press and its release, from any button, reach no terminal and send no
/// workspace action. A press inside keeps the viewer open. The same presses with the viewer
/// closed do reach the terminal.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn a_press_outside_the_shortcut_viewer_closes_it_and_reaches_nothing() {
    use winit::{event::DeviceId, keyboard::ModifiersState};

    run_quit_probe("viewer-press", |app, event_loop, _, actions, terminal| {
        let id = app.window.as_ref().unwrap().native.id().unwrap();
        let device_id = DeviceId::dummy();
        let move_to = |app: &mut Application, (x, y): (f32, f32)| {
            let position = PhysicalPosition::new(f64::from(x), f64::from(y));
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position,
                },
            );
        };
        let mouse = |app: &mut Application, button, state| {
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state,
                    button,
                },
            );
        };
        let click = |app: &mut Application, at, button| {
            move_to(app, at);
            mouse(app, button, ElementState::Pressed);
            mouse(app, button, ElementState::Released);
        };
        let sent = || {
            std::iter::from_fn(|| terminal.recv_timeout(Duration::from_millis(300)).ok())
                .collect::<Vec<_>>()
        };
        app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
        app.handle_transport(frame(1, orbit_protocol::Screen::Primary));
        app.render();
        assert_eq!(app.presentation.presented_revision(), Some(1));
        app.window_event(event_loop, id, WindowEvent::Focused(true));
        sent();
        let screen = app.workspace_scene().unwrap().terminal;
        let outside = (screen.right() - 4.0, screen.top + screen.height / 2.0);
        assert!(screen.contains(outside.0, outside.1));
        let buttons = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];
        for button in buttons {
            app.input.set_modifiers(ModifiersState::ALT);
            assert!(press_shortcut(app, event_loop, KeyCode::Slash));
            assert!(release_shortcut(app, event_loop, KeyCode::Slash));
            app.input.set_modifiers(ModifiersState::empty());
            assert!(app.shortcut_viewer.open);
            assert_eq!(sent(), [ClientMessage::Focus(session::FocusEvent::Lost)]);
            let bounds = app.dialog_scene().unwrap().bounds;
            assert!(!bounds.contains(outside.0, outside.1), "{bounds:?}");

            let inside = (
                bounds.left + bounds.width / 2.0,
                bounds.top + bounds.height / 2.0,
            );
            click(app, inside, button);
            assert!(
                app.shortcut_viewer.open,
                "{button:?} inside closed the viewer"
            );
            assert_eq!(sent(), [], "{button:?} inside reached the terminal");

            move_to(app, outside);
            mouse(app, button, ElementState::Pressed);
            assert!(
                !app.shortcut_viewer.open,
                "{button:?} outside kept the viewer"
            );
            mouse(app, button, ElementState::Released);
            assert_eq!(
                sent(),
                [ClientMessage::Focus(session::FocusEvent::Gained)],
                "{button:?} reached the terminal"
            );
            assert!(actions.recv_timeout(Duration::from_millis(300)).is_err());
        }
        // The fixture sees terminal input: with the viewer closed, each press reaches it, as a
        // press of that button or, for the left one, the start of a selection.
        for (button, expected) in buttons.into_iter().zip([
            session::MouseButton::Left,
            session::MouseButton::Middle,
            session::MouseButton::Right,
        ]) {
            click(app, outside, button);
            let messages = sent();
            assert!(
                messages.iter().any(|message| match message {
                    ClientMessage::Mouse(event) => {
                        event.action == session::MouseAction::Press
                            && event.button == Some(expected)
                    }
                    ClientMessage::Selection(SelectionAction::Begin { .. }) => {
                        button == MouseButton::Left
                    }
                    _ => false,
                }),
                "{button:?} with the viewer closed sent {messages:?}"
            );
        }
        event_loop.exit();
    });
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn a_close_request_detaches_while_the_workspace_is_unavailable() {
    run_quit_probe("unavailable", |app, event_loop, _, actions, _| {
        let id = app.window.as_ref().unwrap().native.id().unwrap();
        app.handle_workspace(WorkspaceEvent::Unavailable {
            notice: "Eon is not answering.".into(),
            detail: None,
        });
        app.window_event(event_loop, id, WindowEvent::CloseRequested);
        assert!(event_loop.exiting());
        assert!(app.close_prompt.is_none());
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());
    });
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn a_close_request_detaches_after_a_failed_stop() {
    use eon_workspace_protocol::v52::{self as workspace, BusyTerminals};

    run_quit_probe("failed-stop", |app, event_loop, busy, actions, _| {
        let id = app.window.as_ref().unwrap().native.id().unwrap();
        let mut idle = busy;
        idle.busy = Some(BusyTerminals {
            terminals: vec![],
            omitted: 0,
        });
        let show = |app: &mut Application, response: workspace::Response| {
            app.handle_workspace(WorkspaceEvent::Response(response));
        };
        show(app, workspace::Response::Snapshot(idle.clone()));
        app.window_event(event_loop, id, WindowEvent::CloseRequested);
        show(app, workspace::Response::Snapshot(idle));
        let QuitProgress::Stopping(ticket) = app.quit else {
            panic!("the close request queues the Stop");
        };
        assert_eq!(actions.recv_timeout(Duration::from_secs(5)), Ok(stop_g7()));
        // The Stop fails, and Eon refuses every refresh until a Stop completes: another close
        // detaches instead of sending the failing Stop again.
        app.handle_workspace(WorkspaceEvent::Answered {
            ticket,
            accepted: false,
            popup: None,
        });
        show(
            app,
            workspace::Response::Failure(workspace::Failure {
                checkpoint: None,
                code: "stop-incomplete".into(),
                detail: "window cleanup is incomplete; retry `eon window stop 00000007`".into(),
            }),
        );
        assert_eq!(
            app.workspace_model.notice(),
            Some("Quit did not finish; press Alt+Shift+Q to retry.")
        );
        assert!(!event_loop.exiting());
        app.window_event(event_loop, id, WindowEvent::CloseRequested);
        assert!(event_loop.exiting());
        assert!(actions.recv_timeout(Duration::from_millis(750)).is_err());
    });
}

/// The focus changes Venus reported to the attached terminal since the last call.
#[cfg(target_os = "linux")]
fn terminal_focus(terminal: &std::sync::mpsc::Receiver<ClientMessage>) -> Vec<session::FocusEvent> {
    std::iter::from_fn(|| terminal.recv_timeout(Duration::from_millis(300)).ok())
        .filter_map(|message| match message {
            ClientMessage::Focus(event) => Some(event),
            _ => None,
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn stop_g7() -> Outgoing {
    Outgoing::Stop {
        generation: GENERATION_G7.into(),
    }
}

/// Whether the quit prompt is the dialog shown, and AccessKit describes it. The attention inbox
/// draws over every other dialog and has filter chips; the prompt draws over Shortcuts.
#[cfg(target_os = "linux")]
fn quit_prompt_shown(app: &Application) -> bool {
    let shown = app.dialog_scene();
    quit_prompt_open(app)
        && !app.attention_inbox.open
        && shown
            .as_ref()
            .is_some_and(|dialog| dialog.filters.is_empty())
        && described_dialog(app).as_ref() == shown.as_deref()
}

#[cfg(target_os = "linux")]
fn described_dialog(app: &Application) -> Option<DialogScene> {
    match &app.window.as_ref()?.native {
        NativeWindow::Winit { accessibility, .. } => accessibility.dialog(),
        NativeWindow::Rune(_) => None,
    }
}

#[cfg(target_os = "linux")]
fn quit_prompt_open(app: &Application) -> bool {
    app.close_prompt
        .as_ref()
        .is_some_and(|prompt| matches!(prompt.target, PromptTarget::QuitWindow))
}

/// Drives the production shortcut chain, as winit's key events do.
#[cfg(target_os = "linux")]
fn press_shortcut(app: &mut Application, event_loop: &ActiveEventLoop, code: KeyCode) -> bool {
    let consumed = app.handle_shortcut_key(&ShortcutKey {
        physical_key: PhysicalKey::Code(code),
        state: ElementState::Pressed,
        repeat: false,
    });
    app.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
    consumed
}

#[cfg(target_os = "linux")]
fn release_shortcut(app: &mut Application, event_loop: &ActiveEventLoop, code: KeyCode) -> bool {
    let consumed = app.handle_shortcut_key(&ShortcutKey {
        physical_key: PhysicalKey::Code(code),
        state: ElementState::Released,
        repeat: false,
    });
    app.apply_native_requests(|app, request| app.apply_winit_request(event_loop, request));
    consumed
}

/// Two quick popup toggles answered in one batch, hidden then shown again, replace the popup's
/// attachment with a new one on the same endpoint. Orbit frames drained for the old attachment
/// before that batch must not reach the new one, which is still connecting: one would mark it
/// lost and drop its transport.
#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn a_quick_popup_hide_and_show_keeps_the_popup_attached() {
    run_quit_probe("popup-toggle", |app, event_loop, busy, _, _| {
        use eon_workspace_protocol::v52 as workspace;
        use orbit_protocol::{
            Capabilities, Cell, CellStyle, CellWidth, Colors, Cursor, CursorShape, Dimensions,
            Frame, Rgb, Row, Screen, StyleColor, Underline,
        };
        use std::{
            io::{Read, Write},
            os::unix::net::{UnixListener, UnixStream},
            sync::mpsc,
        };

        fn read_hello(stream: &mut UnixStream) {
            let mut header = [0; session::HEADER_BYTES];
            stream.read_exact(&mut header).unwrap();
            let mut bytes = Vec::from(header);
            bytes.resize(session::client_message_len(&header).unwrap().unwrap(), 0);
            stream
                .read_exact(&mut bytes[session::HEADER_BYTES..])
                .unwrap();
            assert_eq!(
                session::decode_client_message(&bytes).unwrap(),
                ClientMessage::Hello
            );
        }

        let root = std::env::temp_dir().join(format!("venus-toggle-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut shown = busy.clone();
        // Only what EONW encodes for this window.
        (shown.running, shown.busy) = (None, None);
        super::show_test_popup(&mut shown);
        shown.tabs[0].popups[0].endpoint = root.join("popup.sock").into_os_string().into_vec();
        let mut hidden = shown.clone();
        hidden.tabs[0].selected_popup = None;

        // The popup's Orbit answers each attachment; the first also draws once when asked.
        let popup = UnixListener::bind(root.join("popup.sock")).unwrap();
        let (draw, drawing) = mpsc::channel::<()>();
        let (drew, drawn) = mpsc::channel::<()>();
        thread::spawn(move || {
            let mut held = Vec::new();
            for (index, stream) in popup.incoming().enumerate() {
                let Ok(mut stream) = stream else { return };
                read_hello(&mut stream);
                stream
                    .write_all(&session::encode_server_message(&ServerMessage::Attached).unwrap())
                    .unwrap();
                if index == 0 {
                    drawing.recv().unwrap();
                    let style = CellStyle {
                        foreground: StyleColor::None,
                        background: StyleColor::None,
                        underline_color: StyleColor::None,
                        underline: Underline::None,
                        bold: false,
                        italic: false,
                        faint: false,
                        blink: false,
                        inverse: false,
                        invisible: false,
                        strikethrough: false,
                        overline: false,
                        selected: false,
                        protected: false,
                    };
                    let frame = Frame {
                        revision: 1,
                        dimensions: Dimensions { cols: 1, rows: 1 },
                        screen: Screen::Alternate,
                        scroll_position: orbit_protocol::ScrollPosition::default(),
                        title: "yazi".into(),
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
                        rows: vec![Row {
                            wrapped: false,
                            wrap_continuation: false,
                            cells: vec![Cell {
                                width: CellWidth::Narrow,
                                text: "y".into(),
                                hyperlink: String::new(),
                                style,
                            }],
                        }],
                        graphics: None,
                    };
                    stream
                        .write_all(
                            &session::encode_server_message(&ServerMessage::Frame(Box::new(frame)))
                                .unwrap(),
                        )
                        .unwrap();
                    drew.send(()).unwrap();
                }
                held.push(stream);
            }
        });

        // Eon answers refreshes with the popup shown, the first action hiding it and the
        // second showing it again, and refuses subscriptions by closing them.
        let eon = UnixListener::bind(root.join("eon.sock")).unwrap();
        let (answered, answers) = mpsc::channel::<()>();
        {
            let (shown, hidden) = (shown.clone(), hidden.clone());
            thread::spawn(move || {
                let mut actions = 0;
                for stream in eon.incoming() {
                    let Ok(mut stream) = stream else { return };
                    let mut header = [0; workspace::HEADER_BYTES];
                    if stream.read_exact(&mut header).is_err() {
                        continue;
                    }
                    let mut bytes = Vec::from(header);
                    bytes.resize(workspace::declared_message_len(&header).unwrap(), 0);
                    stream
                        .read_exact(&mut bytes[workspace::HEADER_BYTES..])
                        .unwrap();
                    let snapshot = match workspace::decode_request(&bytes).unwrap().action {
                        WorkspaceAction::Subscribe { .. } => continue,
                        WorkspaceAction::Workspace(CommonAction::Inspect) => &shown,
                        _ => {
                            actions += 1;
                            if actions == 1 { &hidden } else { &shown }
                        }
                    };
                    let _ = stream.write_all(
                        &workspace::encode_response(&workspace::Response::Snapshot(
                            snapshot.clone(),
                        ))
                        .unwrap(),
                    );
                    if actions == 2 {
                        let _ = answered.send(());
                    }
                }
            });
        }
        app.workspace_transport = Some(WorkspaceTransport::start(root.join("eon.sock"), || {}));

        // The popup shows and its attachment is admitted.
        app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
            shown.clone(),
        )));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.terminal.model.is_attached() {
            assert!(Instant::now() < deadline, "the popup attaches");
            thread::sleep(Duration::from_millis(20));
            app.user_event(event_loop, UserEvent::Transport);
        }

        // Two toggles: Eon answers both before the window drains them, and the popup draws.
        let focus = |pane: &str| WorkspaceAction::Workspace(CommonAction::FocusId(pane.into()));
        let transport = app.workspace_transport.as_ref().unwrap();
        transport.send(focus("p1")).unwrap();
        transport.send(focus("p1")).unwrap();
        answers.recv_timeout(Duration::from_secs(5)).unwrap();
        draw.send(()).unwrap();
        drawn.recv_timeout(Duration::from_secs(5)).unwrap();
        // The workspace worker and the Orbit reader queue what they read.
        thread::sleep(Duration::from_millis(300));

        app.user_event(event_loop, UserEvent::Transport);
        assert_eq!(
            app.terminal.active_endpoint,
            Some(root.join("popup.sock").into_os_string().into_vec())
        );
        assert!(
            !matches!(
                app.terminal.model.connection(),
                ConnectionState::Lost { .. }
            ),
            "{:?}",
            app.terminal.model.connection()
        );
        assert!(app.terminal.transport.is_some(), "the popup stays attached");
        event_loop.exit();
        std::fs::remove_dir_all(root).unwrap();
    });
}

/// What a quit probe checks once the window is presented with the busy snapshot: the app,
/// its event loop, that snapshot, every action but Inspect that Venus sent, and every message
/// Venus sent its Orbit attachment.
#[cfg(target_os = "linux")]
type QuitCheck = fn(
    &mut Application,
    &ActiveEventLoop,
    eon_workspace_protocol::v52::Snapshot,
    &std::sync::mpsc::Receiver<Outgoing>,
    &std::sync::mpsc::Receiver<ClientMessage>,
);

/// Opens a native window on a recorded workspace whose snapshot has running window g7, with
/// p1 busy, and runs `check` once the window is presented. The check must end the event loop.
#[cfg(target_os = "linux")]
fn run_quit_probe(name: &str, check: QuitCheck) {
    use eon_workspace_protocol::v52 as workspace;
    use std::{os::unix::net::UnixListener, sync::mpsc};
    use winit::platform::wayland::EventLoopBuilderExtWayland;

    struct Probe {
        app: Application,
        busy: workspace::Snapshot,
        actions: mpsc::Receiver<Outgoing>,
        terminal: mpsc::Receiver<ClientMessage>,
        check: QuitCheck,
        checked: bool,
    }
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
        }
        fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
            if matches!(event, UserEvent::Exit) {
                event_loop.exit();
                return;
            }
            self.app.user_event(event_loop, event);
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            self.app.window_event(event_loop, id, event);
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.app.about_to_wait(event_loop);
            if !self.checked && !self.app.initial_scale_pending && self.app.window.is_some() {
                let app = &mut self.app;
                app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                    self.busy.clone(),
                )));
                app.render();
                assert!(app.presentation.has_presented_geometry());
                (self.check)(
                    app,
                    event_loop,
                    self.busy.clone(),
                    &self.actions,
                    &self.terminal,
                );
                self.checked = true;
            }
        }
    }

    let root = std::env::temp_dir().join(format!("venus-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let workspace_socket = root.join("workspace.sock");
    let listener = UnixListener::bind(&workspace_socket).unwrap();
    let (sender, actions) = mpsc::channel();
    // Answers refreshes and records every other action; nothing drains the answers.
    thread::spawn(move || {
        let failure = workspace::Response::Failure(workspace::Failure {
            checkpoint: None,
            code: "test".into(),
            detail: "recorded".into(),
        });
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut header = [0; workspace::HEADER_BYTES];
            if stream.read_exact(&mut header).is_err() {
                continue;
            }
            let mut bytes = Vec::from(header);
            if eon_workspace_protocol::stop::is_reserved(&header) {
                use eon_workspace_protocol::stop;
                bytes.resize(stop::request_len(&header).unwrap(), 0);
                stream
                    .read_exact(&mut bytes[workspace::HEADER_BYTES..])
                    .unwrap();
                let generation = stop::decode_request(&bytes).unwrap();
                let refused = stop::Reply::Failure {
                    code: "test".into(),
                    detail: "recorded".into(),
                };
                let _ = stream.write_all(&stop::encode_reply(&refused).unwrap());
                if sender.send(Outgoing::Stop { generation }).is_err() {
                    return;
                }
                continue;
            }
            bytes.resize(workspace::declared_message_len(&header).unwrap(), 0);
            stream
                .read_exact(&mut bytes[workspace::HEADER_BYTES..])
                .unwrap();
            let action = workspace::decode_request(&bytes).unwrap().action;
            // Closing a subscription leaves Venus refreshing on its interval.
            if matches!(action, WorkspaceAction::Subscribe { .. }) {
                continue;
            }
            let _ = stream.write_all(&workspace::encode_response(&failure).unwrap());
            if action != WorkspaceAction::Workspace(CommonAction::Inspect)
                && sender.send(action.into()).is_err()
            {
                return;
            }
        }
    });
    // The busy snapshot's p1 endpoint, which Venus attaches to; its messages are recorded.
    let orbit = UnixListener::bind(root.join("p1.sock")).unwrap();
    let (terminal_sender, terminal) = mpsc::channel();
    thread::spawn(move || {
        for stream in orbit.incoming() {
            let Ok(mut stream) = stream else { return };
            let sender = terminal_sender.clone();
            thread::spawn(move || {
                loop {
                    let mut header = [0; session::HEADER_BYTES];
                    if stream.read_exact(&mut header).is_err() {
                        return;
                    }
                    let Ok(Some(len)) = session::client_message_len(&header) else {
                        return;
                    };
                    let mut bytes = Vec::from(header);
                    bytes.resize(len, 0);
                    if stream
                        .read_exact(&mut bytes[session::HEADER_BYTES..])
                        .is_err()
                    {
                        return;
                    }
                    if let Ok(message) = session::decode_client_message(&bytes)
                        && sender.send(message).is_err()
                    {
                        return;
                    }
                }
            });
        }
    });
    let busy = busy_window_snapshot(root.join("p1.sock").into_os_string().into_vec());
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let mut app = Application::new(
        launch::launch_arguments(
            ["--font-family", "DejaVu Sans Mono", "--font-size", "20"]
                .into_iter()
                .map(OsString::from)
                .chain([root.join("orbit.sock").into_os_string()]),
            None,
        )
        .unwrap(),
        EventSink::Winit(event_loop.create_proxy()),
    );
    app.workspace_transport = Some(WorkspaceTransport::start(workspace_socket, || {}));
    let mut probe = Probe {
        app,
        busy,
        actions,
        terminal,
        check,
        checked: false,
    };
    let proxy = event_loop.create_proxy();
    let (stop, stopped) = mpsc::channel::<()>();
    let watchdog = thread::spawn(move || {
        if stopped.recv_timeout(Duration::from_secs(20)) == Err(mpsc::RecvTimeoutError::Timeout) {
            let _ = proxy.send_event(UserEvent::Exit);
        }
    });
    event_loop.run_app(&mut probe).unwrap();
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(probe.checked);
    drop(probe);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires an isolated native Wayland display and Vulkan renderer"]
fn pane_actions_wait_for_selection_and_cancel_on_local_input() {
    use AccessibilityTarget as Target;
    use WorkspaceFocus as Focus;
    use eon_workspace_protocol::v52 as workspace;
    use std::{fs, os::unix::net::UnixListener, sync::mpsc};
    use winit::{
        event::DeviceId, keyboard::ModifiersState, platform::wayland::EventLoopBuilderExtWayland,
    };

    struct Probe {
        app: Application,
        snapshot: Snapshot,
        actions: mpsc::Receiver<WorkspaceAction>,
        checked: bool,
    }
    impl ApplicationHandler<UserEvent> for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.create_window(event_loop).unwrap();
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            self.app.window_event(event_loop, id, event);
            if self.checked || !self.app.presentation.has_presented_geometry() {
                return;
            }
            self.checked = true;
            let app = &mut self.app;
            let device_id = DeviceId::dummy();
            let mouse = |app: &mut Application, state| {
                app.window_event(
                    event_loop,
                    id,
                    WindowEvent::MouseInput {
                        device_id,
                        state,
                        button: MouseButton::Left,
                    },
                );
            };
            let click = |app: &mut Application, rect: SceneRect| {
                app.cursor = PhysicalPosition::new(
                    f64::from(rect.left + rect.width / 2.0),
                    f64::from(rect.top + rect.height / 2.0),
                );
                mouse(app, ElementState::Pressed);
                mouse(app, ElementState::Released);
            };
            let accessible = |app: &mut Application, action, target: AccessibilityTarget| {
                use accesskit::ActivationHandler;
                let (accessibility, _) =
                    app.window.as_mut().unwrap().native.accessibility().unwrap();
                let tree = accessibility.activation().request_initial_tree().unwrap();
                let target_node = tree
                    .nodes
                    .into_iter()
                    .map(|(node, _)| node)
                    .find(|&node| {
                        accessibility
                            .action_target(node, accesskit::Action::Focus)
                            .as_ref()
                            == Some(&target)
                    })
                    .unwrap();
                app.user_event(
                    event_loop,
                    UserEvent::AccessKit(AccessKitEvent {
                        window_id: id,
                        window_event: AccessKitWindowEvent::ActionRequested(
                            accesskit::ActionRequest {
                                action,
                                target_tree: tree.tree_id,
                                target_node,
                                data: None,
                            },
                        ),
                    }),
                );
            };
            for focus in [Focus::Terminal, Focus::Sidebar] {
                app.set_workspace_focus(focus);
                for focused in [false, true] {
                    app.window_event(event_loop, id, WindowEvent::Focused(focused));
                    let scene = app.workspace_scene().unwrap();
                    for pane in &scene.panes {
                        let (target, _) = scene
                            .pane_action(&pane.id, PaneHeaderAction::Close)
                            .unwrap();
                        assert_eq!(
                            scene.hit_test(
                                target.left + target.width / 2.0,
                                target.top + target.height / 2.0,
                            ),
                            Some(if pane.selected {
                                WorkspaceHit::PaneAction(&pane.id, PaneHeaderAction::Close)
                            } else {
                                WorkspaceHit::Pane(&pane.id)
                            })
                        );
                    }
                }
            }
            app.set_workspace_focus(Focus::Terminal);
            app.window_event(
                event_loop,
                id,
                WindowEvent::Resized(PhysicalSize::new(1280, 800)),
            );
            app.render();
            let scene = app.workspace_scene().unwrap();
            let next_action = || self.actions.recv_timeout(Duration::from_secs(2)).unwrap();
            let focus_id = |id: &str| WorkspaceAction::Workspace(CommonAction::FocusId(id.into()));
            click(app, scene.tabs[0].rect);
            assert_eq!(next_action(), focus_id("t1"));
            assert_eq!(app.workspace_focus, Focus::Terminal);
            app.set_workspace_focus(Focus::Sidebar);
            app.render();
            let stack = HeadingAction::CloseStack(0);
            click(app, scene.heading_action(stack).unwrap());
            assert_eq!(
                next_action(),
                heading_request(&self.snapshot, stack).unwrap()
            );
            assert!(app.pending_close.is_some());
            assert_eq!(app.workspace_focus, Focus::Terminal);
            let shortcuts = WorkspaceHeaderControl::Shortcuts;
            let window_menu = WorkspaceHeaderControl::WindowMenu;
            click(app, scene.window_menu.as_ref().unwrap().rect);
            assert!(app.window_menu.open);
            assert!(press_shortcut(app, event_loop, KeyCode::Escape));
            release_shortcut(app, event_loop, KeyCode::Escape);
            assert_eq!(app.workspace_focus, Focus::Terminal);
            for key in [KeyCode::F6, KeyCode::F6, KeyCode::Tab] {
                assert!(press_shortcut(app, event_loop, key));
                release_shortcut(app, event_loop, key);
            }
            assert_eq!(app.workspace_focus, Focus::Header(window_menu));
            for key in [KeyCode::Enter, KeyCode::Escape] {
                assert!(press_shortcut(app, event_loop, key));
                release_shortcut(app, event_loop, key);
            }
            assert!(!app.window_menu.open);
            assert_eq!(app.workspace_focus, Focus::Header(window_menu));
            app.render();
            for (target, focus, selected) in [
                (Target::Tab("t1".into()), Focus::Tabs, "t1"),
                (Target::Pane("p1".into()), Focus::Panes, "p1"),
            ] {
                for (action, expected) in [
                    (accesskit::Action::Focus, focus),
                    (accesskit::Action::Click, Focus::Terminal),
                ] {
                    accessible(app, action, target.clone());
                    assert_eq!(next_action(), focus_id(selected));
                    assert_eq!(app.workspace_focus, expected);
                }
            }
            for (target, focus) in [
                (
                    Target::HeaderControl {
                        control: shortcuts,
                        activate: false,
                    },
                    Focus::Header(shortcuts),
                ),
                (
                    Target::HeadingAction {
                        action: stack,
                        activate: false,
                    },
                    Focus::HeadingAction(stack),
                ),
                (
                    Target::SidebarRow {
                        target: "p1".into(),
                        activate: false,
                    },
                    Focus::Sidebar,
                ),
                (
                    Target::PaneAction {
                        pane: "p1".into(),
                        action: PaneHeaderAction::Zoom,
                        activate: false,
                    },
                    Focus::PaneAction(PaneHeaderAction::Zoom),
                ),
            ] {
                accessible(app, accesskit::Action::Focus, target.clone());
                assert_eq!(app.workspace_focus, focus);
                accessible(app, accesskit::Action::Click, target);
                assert_eq!(app.workspace_focus, Focus::Terminal);
                match focus {
                    Focus::Header(_) => {
                        assert!(app.shortcut_viewer.open);
                        app.set_shortcut_viewer(false);
                    }
                    Focus::HeadingAction(_) => assert_eq!(
                        next_action(),
                        heading_request(&self.snapshot, stack).unwrap()
                    ),
                    Focus::Sidebar => assert_eq!(
                        next_action(),
                        WorkspaceAction::FocusAttention {
                            tab: "t1".into(),
                            target: "p1".into()
                        }
                    ),
                    Focus::PaneAction(_) => {
                        assert!(app.zoomed());
                        app.toggle_zoom();
                    }
                    _ => unreachable!(),
                }
                app.render();
            }
            app.set_workspace_focus(Focus::HeadingAction(stack));
            app.toggle_zoom();
            assert_eq!(app.workspace_focus, Focus::Terminal);
            app.toggle_zoom();
            app.render();
            let (button, _) = app
                .workspace_scene()
                .unwrap()
                .pane_action("p2", PaneHeaderAction::Close)
                .unwrap();
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(
                        f64::from(button.left + button.width / 2.0),
                        f64::from(button.top + button.height / 2.0),
                    ),
                },
            );
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                },
            );
            assert!(app.header_press.is_none());
            assert_eq!(app.workspace_focus, Focus::Terminal);
            assert_eq!(next_action(), focus_id("p2"));
            let mut selected = self.snapshot.clone();
            selected.tabs[0].selected_pane = Some("p2".into());
            selected.tabs[0].columns[0].expanded = "p2".into();
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                selected,
            )));
            app.render();
            mouse(app, ElementState::Released);
            assert!(
                self.actions.try_recv().is_err(),
                "the first release cannot close"
            );
            let (button, _) = app
                .workspace_scene()
                .unwrap()
                .pane_action("p2", PaneHeaderAction::Close)
                .unwrap();
            app.set_workspace_focus(Focus::Sidebar);
            app.render();
            click(app, button);
            assert_eq!(app.workspace_focus, Focus::Terminal);
            assert_eq!(
                next_action(),
                WorkspaceAction::ClosePane { pane: "p2".into() }
            );
            // The real transport queues FocusId; replies are delivered explicitly in wire order.
            for cancel in 0..5 {
                app.set_shortcut_viewer(false);
                app.input.set_modifiers(ModifiersState::empty());
                app.zoom = None;
                app.set_workspace_focus(Focus::Terminal);
                app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                    self.snapshot.clone(),
                )));
                app.render();
                // AccessKit can still activate Zoom on a pane whose mouse buttons are hidden.
                accessible(
                    app,
                    accesskit::Action::Click,
                    Target::PaneAction {
                        pane: "p2".into(),
                        action: PaneHeaderAction::Zoom,
                        activate: false,
                    },
                );
                assert_eq!(next_action(), focus_id("p2"));
                let ticket = app
                    .pending_pane
                    .as_ref()
                    .expect("semantic activation queues delayed zoom")
                    .ticket;
                assert!(!app.zoomed());
                match cancel {
                    1 => app.set_workspace_focus(Focus::Tabs),
                    2 => {
                        app.input.set_modifiers(ModifiersState::ALT);
                        assert!(press_shortcut(app, event_loop, KeyCode::Slash));
                        assert!(app.shortcut_viewer.open);
                        release_shortcut(app, event_loop, KeyCode::Slash);
                    }
                    3 => {
                        assert!(
                            !press_shortcut(app, event_loop, KeyCode::KeyA),
                            "ordinary text goes past the shortcut chain to the terminal"
                        );
                        release_shortcut(app, event_loop, KeyCode::KeyA);
                    }
                    4 => {
                        app.window_event(event_loop, id, WindowEvent::Ime(Ime::Commit("x".into())))
                    }
                    _ => {}
                }
                if cancel != 0 {
                    assert!(app.pending_pane.is_none(), "local interaction {cancel}");
                }
                let mut selected = self.snapshot.clone();
                selected.tabs[0].selected_pane = Some("p2".into());
                selected.tabs[0].columns[0].expanded = "p2".into();
                app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                    selected,
                )));
                assert!(
                    !app.zoomed(),
                    "a snapshot alone does not accept our request"
                );
                app.handle_workspace(WorkspaceEvent::Answered {
                    ticket,
                    accepted: true,
                    popup: None,
                });
                assert_eq!(
                    app.zoomed(),
                    cancel == 0,
                    "completion after local interaction {cancel}"
                );
                if cancel == 2 {
                    assert!(app.shortcut_viewer.open);
                }
                if cancel == 0 {
                    assert_eq!(app.workspace_focus, Focus::Terminal);
                }
            }
            app.set_shortcut_viewer(false);
            app.input.set_modifiers(ModifiersState::empty());
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                self.snapshot.clone(),
            )));
            app.set_workspace_focus(Focus::PaneAction(PaneHeaderAction::Close));
            app.render();
            assert!(press_shortcut(app, event_loop, KeyCode::Enter));
            release_shortcut(app, event_loop, KeyCode::Enter);
            assert_eq!(
                next_action(),
                WorkspaceAction::ClosePane { pane: "p1".into() }
            );
            assert_eq!(
                app.workspace_focus,
                Focus::Terminal,
                "Close must not leave Enter aimed at the next pane's Close"
            );
            let mut closed = self.snapshot.clone();
            closed.tabs[0].columns[0].panes.remove(0);
            closed.tabs[0].columns[0].expanded = "p2".into();
            closed.tabs[0].selected_pane = Some("p2".into());
            let close = Focus::PaneAction(PaneHeaderAction::Close);
            app.set_workspace_focus(close);
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                closed,
            )));
            assert!(!press_shortcut(app, event_loop, KeyCode::Enter));
            release_shortcut(app, event_loop, KeyCode::Enter);
            assert_eq!(app.workspace_focus, Focus::Terminal);
            app.set_workspace_focus(close);
            app.render();
            for key in [KeyCode::Enter, KeyCode::Escape] {
                assert!(press_shortcut(app, event_loop, key));
                release_shortcut(app, event_loop, key);
            }
            assert!(app.close_prompt.is_none());
            assert_eq!(app.workspace_focus, close);

            let mut stacked = self.snapshot.clone();
            for index in 3..=50 {
                let mut pane = stacked.tabs[0].columns[0].panes[0].clone();
                pane.id = format!("p{index}");
                pane.session = format!("s{index}");
                pane.label = format!("p{index}");
                pane.endpoint.extend(index.to_string().bytes());
                stacked.tabs[0].columns[0].panes.push(pane);
            }
            app.handle_workspace(WorkspaceEvent::Response(workspace::Response::Snapshot(
                stacked,
            )));
            app.set_workspace_focus(Focus::PaneAction(PaneHeaderAction::Close));
            app.render();
            let metrics = app.window.as_ref().unwrap().renderer.metrics();
            app.scroll_workspace(MouseScrollDelta::LineDelta(0.0, -1.0), false, metrics);
            assert!(app.pane_scroll > 0.0);
            assert!(
                app.workspace_scene()
                    .unwrap()
                    .pane_action("p1", PaneHeaderAction::Close)
                    .is_none()
            );
            assert_eq!(
                app.workspace_focus,
                Focus::Terminal,
                "scrolling a focused button away must return focus to the terminal"
            );
            event_loop.exit();
        }
    }
    let root = std::env::temp_dir().join(format!("venus-pane-actions-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let socket = root.join("workspace.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut snapshot = super::chrome::quit_snapshot();
    let running = &mut snapshot.running.as_mut().unwrap().this;
    running.generation.clone_from(&snapshot.generation);
    running.name = Some("Focus proof".into());
    running.started_at = Some(1);
    running.live_terminals = Some(2);
    snapshot.workspaces = vec![workspace::WorkspaceInfo {
        id: "s1".into(),
        persistent_id: Some("s1".into()),
        registration_error: None,
        name: None,
        tab_count: 1,
        attention: Some(workspace::AttentionState::Unavailable),
        recency: 0,
    }];
    snapshot.tabs = vec![Tab {
        inert: false,
        id: "t1".into(),
        directory: b"/tmp".to_vec(),
        pending: false,
        selected_pane: Some("p1".into()),
        selected_popup: None,
        columns: vec![workspace::Column {
            expanded: "p1".into(),
            panes: (1..=2)
                .map(|n| Pane {
                    stopped_reason: None,
                    id: format!("p{n}"),
                    label: format!("p{n}"),
                    pinned_name: None,
                    tag: None,
                    session: format!("s{n}"),
                    endpoint: root.join(format!("p{n}.sock")).into_os_string().into_vec(),
                    live: true,
                    attention: None,
                })
                .collect(),
        }],
        popups: vec![],
        attention_rollup: Some(workspace::AttentionState::Unavailable),
    }];
    snapshot.tabs[0].columns[0].panes[0].attention = Some(workspace::Attention {
        state: workspace::AttentionState::Unavailable,
        record: None,
    });
    let response =
        workspace::encode_response(&workspace::Response::Snapshot(snapshot.clone())).unwrap();
    let (sender, actions) = mpsc::channel();
    let server = thread::spawn(move || {
        for _ in 0..16 {
            loop {
                let (mut stream, _) = listener.accept().unwrap();
                let mut header = [0; workspace::HEADER_BYTES];
                stream.read_exact(&mut header).unwrap();
                let mut bytes = Vec::from(header);
                bytes.resize(workspace::declared_message_len(&header).unwrap(), 0);
                stream
                    .read_exact(&mut bytes[workspace::HEADER_BYTES..])
                    .unwrap();
                let action = workspace::decode_request(&bytes).unwrap().action;
                if matches!(action, WorkspaceAction::Subscribe { .. }) {
                    continue;
                }
                stream.write_all(&response).unwrap();
                if action != WorkspaceAction::Workspace(CommonAction::Inspect) {
                    sender.send(action).unwrap();
                    break;
                }
            }
        }
    });
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let arguments =
        launch::launch_arguments([root.join("unused-orbit.sock").into_os_string()], None).unwrap();
    let mut app = Application::new(arguments, EventSink::Winit(event_loop.create_proxy()));
    app.eon_icon = Some(vec![0; 16 * 16 * 4].into());
    app.initial_scale_pending = false;
    app.workspace_model
        .apply(workspace::Response::Snapshot(snapshot.clone()));
    app.workspace_transport = Some(WorkspaceTransport::start(socket, || {}));
    let mut probe = Probe {
        app,
        snapshot,
        actions,
        checked: false,
    };
    event_loop.run_app(&mut probe).unwrap();
    assert!(probe.checked);
    drop(probe);
    server.join().unwrap();
    fs::remove_dir_all(root).unwrap();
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
fn native_effects_reach_the_host_once_per_change() {
    #[derive(Clone, Copy)]
    enum Op {
        Title(&'static str),
        Cursor(CursorIcon),
        Ime(bool, Option<PhysicalCaretArea>),
        Resized,
        Enabled,
    }
    let area = |x: f64| Some((PhysicalPosition::new(x, 0.0), PhysicalSize::new(2.0, 1.0)));
    let ops = [
        Op::Title("a"),
        Op::Title("b"),
        Op::Cursor(CursorIcon::Default),
        Op::Cursor(CursorIcon::Pointer),
        Op::Ime(true, area(1.0)),
        Op::Ime(true, area(2.0)),
        Op::Ime(true, None),
        Op::Ime(false, area(1.0)),
        Op::Ime(false, area(2.0)),
        Op::Resized,
        Op::Enabled,
    ];
    // Reference: a level is sent when it differs from the last one sent since its epoch began; the
    // caret area is dropped while not allowed; an enable restarts only after a disallowed send.
    let mut sequence = Vec::new();
    for length in 1..=5u32 {
        for code in 0..ops.len().pow(length) {
            sequence.clear();
            let mut rest = code;
            for _ in 0..length {
                sequence.push(ops[rest % ops.len()]);
                rest /= ops.len();
            }
            let mut effects = NativeEffects::default();
            let (mut title, mut cursor, mut ime) = (None, None, None);
            for &op in &sequence {
                let (sent, expected) = match op {
                    Op::Title(value) => (effects.title(value), title.replace(value) != Some(value)),
                    Op::Cursor(icon) => (effects.cursor(icon), cursor.replace(icon) != Some(icon)),
                    Op::Ime(allowed, area) => {
                        let value = (allowed, area.filter(|_| allowed));
                        let sent = effects.ime(allowed, area);
                        assert!(sent.is_none_or(|sent| sent == value.1), "{:?}", value);
                        (sent.is_some(), ime.replace(value) != Some(value))
                    }
                    Op::Resized => {
                        effects.ime = None;
                        ime = None;
                        (false, false)
                    }
                    Op::Enabled => {
                        effects.ime_enabled();
                        if !matches!(ime, Some((true, _))) {
                            ime = None;
                        }
                        (false, false)
                    }
                };
                assert_eq!(sent, expected, "sequence {code} of length {length}");
            }
        }
    }
}
