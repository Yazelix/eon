use super::*;
use crate::application::tests::script;
use crate::application::tests::{
    OrbitPeer, PEER_TIMEOUT, assert_reattach_hides_scene, busy_window_snapshot, noop_renderer,
    show_test_popup, text_frame,
};
use crate::rune_candidate::fixture_messages;
use crate::rune_candidate::offscreen_frame;
use crate::rune_candidate::rune_host::grid_view;
use eon_workspace_protocol::v52::{Response, Sidebar, Snapshot};
use std::{ffi::OsString, os::unix::fs::PermissionsExt, sync::mpsc};
use winit::{
    event::{DeviceId, Touch, TouchPhase},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
};

/// A lane that records what it is asked, in order; `quit` is the app-level end.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<&'static str>>>);

impl Recorder {
    fn push(&self, call: &'static str) {
        self.0.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().clone()
    }
}

impl Lane for Recorder {
    fn request_attention(&self) {
        self.push("attention");
    }

    fn focus(&self) {
        self.push("focus");
    }

    fn close(&self) {
        self.push("close");
    }
}

fn new_control(recorder: &Recorder) -> Control<Recorder> {
    let quit = recorder.clone();
    Control::new(move || quit.push("quit"))
}

/// Feeds `input` to the production presentation control reader through `control`.
fn feed(control: &Control<Recorder>, input: &[u8]) {
    run_presentation_control(input, |event| control.control(event));
}

#[test]
fn present_present_eof_reach_one_lane_in_order() {
    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.bind(recorder.clone());
    control.admit(true);
    feed(&control, b"present\npresent\n");
    assert_eq!(recorder.calls(), ["attention", "attention", "close"]);
}

#[test]
fn an_unadmitted_or_partial_present_never_requests_attention_and_eof_still_closes() {
    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.bind(recorder.clone());
    // A focused window, or none yet: Present asks nothing (VEN-C14).
    control.admit(false);
    feed(&control, b"present\n");
    assert_eq!(recorder.calls(), ["close"]);

    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.bind(recorder.clone());
    control.admit(true);
    feed(&control, b"present\npres");
    assert_eq!(
        recorder.calls(),
        ["attention", "close"],
        "a partial command is EOF"
    );
}

#[test]
fn eof_before_the_window_exists_ends_the_app() {
    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.admit(true);
    feed(&control, b"present\n");
    assert_eq!(recorder.calls(), ["quit"]);
}

#[test]
fn venus_follows_presents_with_its_own_exit_on_the_same_lane() {
    // A healthy Venus exit follows the control thread's Presents on the same lane.
    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.bind(recorder.clone());
    control.admit(true);
    assert!(control.control(UserEvent::Present));
    control.exit();
    assert_eq!(recorder.calls(), ["attention", "close"]);
    control.quit();
    assert_eq!(recorder.calls(), ["attention", "close", "quit"]);

    let live = new_control(&recorder);
    live.bind(recorder.clone());
    live.quit();
    live.exit();
    assert_eq!(recorder.calls(), ["attention", "close", "quit", "quit"]);
}

pub(super) fn host_before_window(
    arguments: &[&str],
    admission: &str,
    quit: impl Fn() + Send + Sync + 'static,
) -> Host {
    let arguments = crate::launch::launch_arguments(
        arguments.iter().map(OsString::from),
        Some(admission.into()),
    )
    .unwrap();
    let native = App::new(AppSpec::new(
        "test",
        (960.0, 600.0),
        || unreachable!(),
        |_, _| grid_view(),
    ));
    Host::new(
        Application::new(arguments, EventSink(Arc::new(|_| true))),
        native.handle(),
        Arc::new(Control::new(quit)),
        Rc::default(),
        None,
    )
}

/// A Rune host on a GPU-less device, whose first frame has made Venus's window.
fn host(arguments: &[&str], admission: &str, quit: impl Fn() + Send + Sync + 'static) -> Host {
    let mut host = host_before_window(arguments, admission, quit);
    host.create_window(
        noop_renderer(),
        SlotGeometry::new([0.0, 0.0, 960.0, 600.0], 1.0),
    );
    host
}

fn activate_a11y(rt: &mut rune::Runtime<Host>) -> rune::AccessibilityLink {
    let mut link = rune::AccessibilityLink::new();
    link.activate();
    link.service(rt, "Venus");
    link
}

/// A workspace window running g7 with p1 busy, before admission, so no attachment starts.
fn busy_host(quit: impl Fn() + Send + Sync + 'static) -> Host {
    let mut host = host(&["--workspace", "eon.sock"], "stdin-ready-focus-v2", quit);
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            busy_window_snapshot(b"p1.sock".to_vec()),
        )));
    host
}

fn quit_prompt_open(app: &Application) -> bool {
    app.close_prompt
        .as_ref()
        .is_some_and(|prompt| matches!(prompt.target, PromptTarget::QuitWindow))
}

fn escape(app: &mut Application) {
    for state in [ElementState::Pressed, ElementState::Released] {
        app.handle_shortcut_key(&ShortcutKey {
            physical_key: PhysicalKey::Code(KeyCode::Escape),
            state,
            repeat: false,
        });
    }
}

/// VEN-C8 through the Rune close-request hook: every native request defers to Venus; a close
/// request opens the quit prompt, and so does the next one after Escape; while a Stop is in
/// flight it does nothing. True when `close` met every step.
fn second_quit_is_kept(mut close: impl FnMut(&mut Host, &mut Tx) -> CloseResponse) -> bool {
    let ended = Recorder::default();
    let mut host = busy_host({
        let ended = ended.clone();
        move || ended.push("quit")
    });
    let mut tx = Tx::default();
    let first = close(&mut host, &mut tx) == CloseResponse::Defer && quit_prompt_open(&host.app);
    escape(&mut host.app);
    let cancelled = !quit_prompt_open(&host.app);
    let second = close(&mut host, &mut tx) == CloseResponse::Defer && quit_prompt_open(&host.app);
    escape(&mut host.app);
    host.app.quit = QuitProgress::Stopping(1);
    let held = close(&mut host, &mut tx) == CloseResponse::Defer
        && !quit_prompt_open(&host.app)
        && host.app.quit == QuitProgress::Stopping(1);
    first && cancelled && second && held && ended.calls().is_empty()
}

#[test]
fn a_second_close_request_quits_again_and_a_coalesced_mapping_fails() {
    assert!(second_quit_is_kept(on_close_request));
    // The naive mapping merges every later request into the first.
    let mut asked = false;
    assert!(!second_quit_is_kept(|host, tx| {
        if std::mem::replace(&mut asked, true) {
            CloseResponse::Defer
        } else {
            on_close_request(host, tx)
        }
    }));
}

fn as_close(response: QuitResponse) -> CloseResponse {
    match response {
        QuitResponse::Defer => CloseResponse::Defer,
        QuitResponse::Quit => CloseResponse::Close,
    }
}

fn snapshot_event(snapshot: Snapshot) -> WorkspaceEvent {
    WorkspaceEvent::Response(Response::Snapshot(snapshot))
}

/// VEN-C8 through native macOS Quit: the close request's policy, and Quit (a yes to AppKit) only
/// for a Venus that is exiting anyway.
#[test]
fn macos_quit_follows_the_close_policy_and_quits_only_an_exiting_venus() {
    let mut tx = Tx::default();
    // Busy: the prompt asks, a repeat keeps it, Escape cancels, a Stop in flight holds.
    assert!(second_quit_is_kept(|host, tx| as_close(on_quit_request(
        host, tx
    ))));
    let mut host = busy_host(|| panic!("a busy window quit"));
    for _ in 0..2 {
        assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Defer);
        assert!(quit_prompt_open(&host.app));
    }
    // Idle: the next snapshot decides, and a repeat meanwhile waits for it too.
    let mut idle = busy_window_snapshot(b"p1.sock".to_vec());
    idle.busy.as_mut().unwrap().terminals.clear();
    let mut host = busy_host(|| panic!("an idle window quit before its Stop"));
    host.app.handle_workspace(snapshot_event(idle));
    for _ in 0..2 {
        assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Defer);
        assert_eq!(host.app.quit, QuitProgress::Pending);
    }
    // A failed Stop leaves the window, and the next Quit detaches and ends Venus.
    let ended = Recorder::default();
    let mut host = busy_host({
        let ended = ended.clone();
        move || ended.push("quit")
    });
    host.app.quit = QuitProgress::Stopping(1);
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Failure(
            eon_workspace_protocol::v52::Failure {
                code: "stop-incomplete".into(),
                detail: "window cleanup is incomplete".into(),
            },
        )));
    host.app.handle_workspace(WorkspaceEvent::Answered {
        ticket: 1,
        accepted: false,
        popup: None,
    });
    assert!(host.app.window.is_some() && host.app.workspace_model.unavailable());
    assert!(host.app.quit == QuitProgress::Idle && ended.calls().is_empty());
    assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Quit);
    assert_eq!(ended.calls(), ["quit"]);
    // Standalone Orbit, a workspace without a running window, and either before the first
    // frame, detach; so does a Quit for a window that is closing or whose renderer failed.
    let standalone = [&["orbit.sock"][..], &["--workspace", "eon.sock"]];
    for (arguments, framed) in standalone.into_iter().flat_map(|a| [(a, false), (a, true)]) {
        let ended = Recorder::default();
        let quit = {
            let ended = ended.clone();
            move || ended.push("quit")
        };
        let mut host = match framed {
            true => self::host(arguments, "stdin-ready-focus-v2", quit),
            false => host_before_window(arguments, "stdin-ready-focus-v2", quit),
        };
        assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Quit);
        assert_eq!(ended.calls(), ["quit"], "{arguments:?} framed {framed}");
    }
    for closing in [true, false] {
        let mut host = busy_host(|| {});
        (host.closing, host.failed) = (closing, !closing);
        assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Quit);
        assert!(!quit_prompt_open(&host.app));
    }
    // A busy workspace admitted at startup asks before its first frame.
    let mut host = host_before_window(&["--workspace", "eon.sock"], "stdin-ready-focus-v2", || {
        panic!("a busy window quit before its first frame")
    });
    host.app
        .handle_workspace(snapshot_event(busy_window_snapshot(b"p1.sock".to_vec())));
    assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Defer);
    assert!(quit_prompt_open(&host.app));
}

/// A native reopen focuses a shown window on its lane and leaves a hidden or minimized one to
/// Rune's default; an exiting window takes neither. Present never focuses (VEN-C14).
#[test]
fn reopen_focuses_a_shown_window_and_leaves_the_rest_to_rune() {
    let mut tx = Tx::default();
    // (shown, the host's state, Rune's default skipped); only a shown live window is focused.
    type Setup = fn(&mut Host);
    let cases: [(bool, Setup, bool); 5] = [
        (true, |_| {}, false),
        (false, |_| {}, false),
        (true, |host| host.closing = true, true),
        (true, |host| host.failed = true, true),
        (true, |host| host.control.exit(), true),
    ];
    for (has_visible, state, handled) in cases {
        let calls = if has_visible && !handled {
            vec!["focus"]
        } else {
            vec![]
        };
        let recorder = Recorder::default();
        let control = new_control(&recorder);
        control.bind(recorder.clone());
        let mut host = busy_host(|| {});
        state(&mut host);
        let reopen = on_reopen_with(&mut host, has_visible, &mut tx, |_| control.focus());
        assert_eq!((reopen, recorder.calls()), (handled, calls));
        assert!(!quit_prompt_open(&host.app) && host.app.quit == QuitProgress::Idle);
    }
    let recorder = Recorder::default();
    let control = new_control(&recorder);
    control.bind(recorder.clone());
    control.admit(true);
    assert!(control.control(UserEvent::Present));
    control.exit();
    control.focus();
    assert_eq!(recorder.calls(), ["attention", "close"]);
}

#[test]
fn command_q_release_waits_for_post_running_turn_boundary_then_stops() {
    let standalone = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    assert!(!standalone.step_command_q("poll", |op| panic!("standalone {op}")));
    let (ws, log) = (busy_host(|| {}), Recorder::default());
    let step = |ev: &str, r| ws.step_command_q(ev, |op| (log.push(op), r).1);
    assert_eq!([step("poll", false), step("poll", false)], [true, true]);
    assert!((0..6).all(|_| !step("poll", true)) && !step("redraw", true));
    assert_eq!(log.calls(), ["run", "run", "run", "rel", "sync"]);
    let quiet = |es: [&str; 4]| es.map(|e| step(e, true)) == [false; 4];
    assert!(step("sync", true) && quiet(["poll", "redraw", "poll", "redraw"]));
    assert_eq!(log.calls(), ["run", "run", "run", "rel", "sync", "sync"]);
    assert!(quiet(["sync", "poll", "redraw", "sync"]));
    assert_eq!(log.calls()[5..], ["sync", "rel"]);
}

#[test]
fn a_close_request_without_a_running_window_detaches_on_the_lane() {
    let ended = Recorder::default();
    let mut host = host(&["--workspace", "eon.sock"], "stdin-ready-focus-v2", {
        let ended = ended.clone();
        move || ended.push("quit")
    });
    let mut tx = Tx::default();
    assert_eq!(on_close_request(&mut host, &mut tx), CloseResponse::Defer);
    // No window handle in this test, so the lane's end is the app quit.
    assert_eq!(ended.calls(), ["quit"]);
    assert_eq!(host.app.quit, QuitProgress::Idle);
}

#[test]
fn native_close_detaches_when_runtime_cannot_complete_stop() {
    for failed_stop in [false, true] {
        let ended = Recorder::default();
        let mut h = busy_host({
            let ended = ended.clone();
            move || ended.push("quit")
        });
        let (workspace, actions) = WorkspaceTransport::capture();
        h.app.workspace_transport = Some(workspace);
        if failed_stop {
            h.app.quit = QuitProgress::Stopping(7);
            h.app.handle_workspace(WorkspaceEvent::Answered {
                ticket: 7,
                accepted: false,
                popup: None,
            });
            h.app
                .handle_workspace(WorkspaceEvent::Response(Response::Failure(
                    eon_workspace_protocol::v52::Failure {
                        code: "stop-incomplete".into(),
                        detail: "window cleanup is incomplete".into(),
                    },
                )));
            assert_eq!(
                h.app.workspace_model.notice(),
                Some(match NATIVE_PLATFORM {
                    NativePlatform::Linux => "Quit did not finish; press Alt+Shift+Q to retry.",
                    NativePlatform::Macos => "Quit did not finish; press Option+Shift+Q to retry.",
                })
            );
        } else {
            h.app.handle_workspace(WorkspaceEvent::Unavailable {
                notice: "Eon is not answering.".into(),
                detail: None,
            });
        }

        assert!(ended.calls().is_empty());
        assert_eq!(
            on_close_request(&mut h, &mut Tx::default()),
            CloseResponse::Defer
        );
        assert_eq!(ended.calls(), ["quit"]);
        assert!(h.app.close_prompt.is_none());
        assert!(actions.try_recv().is_err());
    }
}

#[test]
fn window_loss_exits_without_quit_or_a_second_close() {
    let ended = Recorder::default();
    let mut host = busy_host({
        let ended = ended.clone();
        move || ended.push("quit")
    });
    on_close(&mut host, &mut Tx::default());
    assert!(!quit_prompt_open(&host.app), "window loss is not Quit");
    assert_eq!(host.app.quit, QuitProgress::Idle);
    assert!(ended.calls().is_empty(), "Rune is already closing it");
}

#[test]
fn raw_window_loss_retires_the_lane_and_quits_once() {
    let spec = || AppSpec::new("test", (960.0, 600.0), || (), |_, _| grid_view());
    let (_, lane) = App::new(spec()).window(rune::WindowSpec::new("session", spec()));
    for (has_window, error) in [(true, None), (false, None), (true, Some("pending error"))] {
        let ended = Recorder::default();
        let quit = {
            let ended = ended.clone();
            move || ended.push("quit")
        };
        let mut host = if has_window {
            busy_host(quit)
        } else {
            host_before_window(&["orbit.sock"], "stdin-ready-focus-v2", quit)
        };
        host.control.bind(lane.clone());
        host.app.fatal_error = error.map(str::to_owned);
        assert!(host.native_event(&WindowEvent::Destroyed, || Ok(()), &mut Tx::default()));
        assert!(host.closing && host.control.lane().is_none());
        assert_eq!(host.failure.get().as_deref(), error);
        host.native_event(&WindowEvent::Destroyed, || Ok(()), &mut Tx::default());
        assert_eq!(ended.calls(), ["quit"]);
        assert_eq!(host.app.quit, QuitProgress::Idle);
        assert!(!quit_prompt_open(&host.app));
    }
}

#[test]
fn ready_waits_for_the_window_to_enter_an_output() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let geometry = |has_output| Geometry {
        size: (960, 600),
        scale: 1.0,
        has_output,
    };
    host.apply_geometry(geometry(false));
    assert!(!host.app.window.as_ref().unwrap().native.has_output());
    host.app.end_turn();
    assert!(host.app.initial_scale_pending, "no output, no readiness");
    host.apply_geometry(geometry(true));
    assert!(host.app.window.as_ref().unwrap().native.has_output());
    host.app.end_turn();
    assert!(
        !host.app.initial_scale_pending,
        "admitted once in an output"
    );
    assert!(host.app.fatal_error.is_none());
}

#[test]
fn startup_factory_bounds_only_split_windows_to_the_smallest_output() {
    let display = |size, scale, position| rune::Display {
        id: None,
        name: None,
        position,
        size,
        scale,
        primary: position == (0, 0),
    };
    let displays = [
        display((3840, 2160), 2.0, (1280, 0)),
        display((1280, 800), 1.0, (0, 0)),
    ];
    for (split, width) in [(false, 1600.0), (true, 1280.0)] {
        let mut application = startup_width_host(1 + usize::from(split), None).app;
        application.supervised = false;
        let fonts = FontSetup::new(&application.fonts).unwrap();
        startup_window(
            application,
            (fonts, None),
            Arc::default(),
            PhysicalSize::new(1600, 600),
            &displays,
            Failure::default(),
            |spec| {
                assert_eq!(spec.size, (width, 600.0), "split={split}");
                App::new(spec)
            },
        )
        .unwrap();
    }
}

#[test]
fn startup_split_bounds_native_requests_without_delaying_readiness() {
    for (split, has_output, scale, bound, capped) in [
        (true, false, 1.0, Some(1280), None),
        (true, true, 1.0, None, None),
        (true, true, 1.0, Some(1500), None),
        (false, true, 1.0, Some(1280), None),
        (true, true, 1.0, Some(1280), None),
        (true, true, 2.0, Some(1280), Some(true)),
        (false, true, 2.0, Some(1280), Some(false)),
    ] {
        let mut host = startup_width_host(1 + usize::from(split), bound);
        let geometry = Geometry {
            size: (1460, 600),
            scale,
            has_output,
        };
        let mut requested = None;
        host.apply_geometry_with(geometry, |_, size| {
            requested = Some(size);
            Ok(())
        });
        assert_eq!(requested.is_some(), capped.is_some());
        if let (Some((width, height)), Some(capped)) = (requested, capped) {
            assert!(height > 0.0);
            if capped {
                assert_eq!(width, 1280.0);
            } else {
                assert!(width > 1280.0);
            }
        }
        assert_eq!(host.geometry, Some(geometry));
        // A resize reply and a redraw are both still absent on this turn.
        poll(&mut host, 0.0, &mut Tx::default());
        assert_eq!(host.app.initial_scale_pending, !has_output);
        assert!(host.app.fatal_error.is_none());
    }
}

fn startup_width_host(count: usize, bound: Option<u32>) -> Host {
    let mut host = busy_host(|| {});
    host.app.columns = Some(140);
    if count > 1 {
        let mut snapshot = host.app.workspace_model.snapshot().unwrap().clone();
        let tab = &mut snapshot.tabs[0];
        for i in 2..=count {
            let mut other = tab.columns[0].clone();
            other.expanded = format!("p{i}");
            other.panes[0].id = other.expanded.clone();
            other.panes[0].session = format!("s{i}");
            other.panes[0].endpoint = format!("p{i}.sock").into_bytes();
            tab.columns.push(other);
        }
        host.app.workspace_model.apply(Response::Snapshot(snapshot));
        if let Some(bound) = bound {
            host.startup_width.set(bound).unwrap();
        }
    }
    host
}

/// At scale 2, four 99-cell columns fill 8192 px beside a closed sidebar, and 91 is the largest
/// request that fits beside an open one.
#[test]
fn startup_split_past_the_surface_limit_opens_clamped() {
    let mut failures = Vec::new();
    for (sidebar, columns, bound, width) in [
        (Sidebar::Closed, 99, None, Some(4096.0)),
        (Sidebar::Closed, 100, None, Some(4096.0)),
        (Sidebar::Closed, 101, Some(1280), Some(1280.0)),
        (Sidebar::Open, 91, None, Some(4064.0)),
        (Sidebar::Open, 92, None, Some(4096.0)),
        (Sidebar::Closed, 900, None, None),
    ] {
        let mut host = startup_width_host(4, bound);
        host.app.columns = Some(columns);
        let mut snapshot = host.app.workspace_model.snapshot().unwrap().clone();
        snapshot.sidebar = sidebar;
        host.app.workspace_model.apply(Response::Snapshot(snapshot));
        let mut requested = None;
        let mut geometry = NATIVE;
        geometry.scale = 2.0;
        host.apply_geometry_with(geometry, |_, size| {
            requested = Some(size.0);
            Ok(())
        });
        let failure = host.failure.get();
        if requested != width || failure.is_some() != width.is_none() {
            failures.push(format!("{sidebar:?} {columns}: {requested:?} {failure:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn startup_writes_ready_with_an_unanswered_display_cache() {
    let mut host = startup_width_host(2, None);
    let geometry = Geometry {
        size: (1460, 600),
        scale: 2.0,
        has_output: true,
    };
    // No producer will answer the cache during this turn.
    host.apply_geometry_with(geometry, |_, _| Ok(()));
    let (mut reader, mut writer) = UnixStream::pair().unwrap();
    reader.set_nonblocking(true).unwrap();
    host.app
        .admit_initial_scale(geometry.has_output, &mut writer)
        .unwrap();
    let mut ready = [0; 8];
    std::io::Read::read_exact(&mut reader, &mut ready).unwrap();
    assert_eq!(&ready, b"ready-v1");
    assert!(host.startup_width.get().is_none());
}

#[test]
fn facts_before_the_first_frame_apply_once_the_window_exists() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let window = host.app.window.take().unwrap();
    on_focus(&mut host, true, &mut Tx::default());
    host.apply_geometry(Geometry {
        size: (960, 600),
        scale: 1.0,
        has_output: true,
    });
    assert!(!host.app.window_focused);
    let WindowState { renderer, .. } = window;
    host.create_window(renderer, SlotGeometry::new([0.0, 0.0, 960.0, 600.0], 1.0));
    assert!(host.app.window_focused);
    assert!(host.app.window.as_ref().unwrap().native.has_output());
}

#[test]
fn the_control_thread_presents_only_while_venus_admits_it() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let mut tx = Tx::default();
    host.finish(&mut tx);
    assert!(
        host.control.admitted.load(Ordering::Acquire),
        "shown, unfocused"
    );
    on_focus(&mut host, true, &mut tx);
    assert!(!host.control.admitted.load(Ordering::Acquire), "focused");
}

#[test]
fn native_settings_reach_rune_once_per_change() {
    use CursorIcon::{Default as Arrow, Pointer};
    use WindowEvent::{CursorLeft, RedrawRequested};

    let mut h = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    h.apply_geometry(NATIVE);
    on_focus(&mut h, true, &mut Tx::default());

    let metrics = h.app.window.as_ref().unwrap().renderer.metrics();
    let dims = surface_size(PhysicalSize::new(960, 600), metrics).unwrap();
    let mut base_frame = None;
    for mut msg in grid_fixture(0, dims) {
        if let ServerMessage::Frame(f) = &mut msg {
            f.title = INITIAL_TITLE.into();
            f.rows[0].cells[0].hyperlink = "https://example.com".into();
            base_frame = Some(f.clone());
        }
        h.app.terminal.model.apply(msg).unwrap();
    }
    let mut frame = base_frame.unwrap();
    let mut apply_frame = |h: &mut Host, title: &str| {
        frame.revision += 1;
        frame.title = title.into();
        h.app
            .terminal
            .model
            .apply(ServerMessage::Frame(frame.clone()))
            .unwrap();
        h.app.refresh_client_view();
    };

    let mut titles = Vec::<String>::new();
    let finish_titles = |h: &mut Host, titles: &mut Vec<String>| {
        let mut tx = Tx::default();
        let deadline = h.app.pending_deadline();
        h.finish_with_title(&mut tx, deadline, |tx, title| {
            titles.push(title.clone());
            tx.set_title(title);
        });
    };

    // Initial title matches AppSpec (`INITIAL_TITLE`): repeated initial refreshes send 0 requests.
    h.app.refresh_client_view();
    finish_titles(&mut h, &mut titles);
    assert_eq!(titles.len(), 0, "the initial title is already applied");
    for _ in 0..3 {
        apply_frame(&mut h, INITIAL_TITLE);
        finish_titles(&mut h, &mut titles);
    }
    assert_eq!(titles.len(), 0, "repeated initial titles send 0 requests");

    // First real title change sends 1 request; 4 identical refreshes send 0 more.
    apply_frame(&mut h, "Alpha");
    finish_titles(&mut h, &mut titles);
    assert_eq!(titles, ["Alpha"]);
    for _ in 0..4 {
        apply_frame(&mut h, "Alpha");
        finish_titles(&mut h, &mut titles);
    }
    assert_eq!(titles, ["Alpha"], "repeated identical titles send 0 extra");

    // A-B-A within one turn before finish sends 0 requests.
    apply_frame(&mut h, "Beta");
    apply_frame(&mut h, "Alpha");
    finish_titles(&mut h, &mut titles);
    assert_eq!(titles, ["Alpha"], "an A-B-A drain writes no title");

    // Second real title change sends 1 request; 3 identical refreshes send 0 more.
    apply_frame(&mut h, "Beta");
    finish_titles(&mut h, &mut titles);
    assert_eq!(titles, ["Alpha", "Beta"]);
    for _ in 0..3 {
        apply_frame(&mut h, "Beta");
        finish_titles(&mut h, &mut titles);
    }
    assert_eq!(
        titles,
        ["Alpha", "Beta"],
        "2 title changes -> exactly 2 native tx.set_title requests"
    );

    // Present the hyperlink frame so pointer hit-testing is live, then count final native
    // `window.set_cursor` calls through `dispatch_native_window_event`.
    let id = prepare(&mut h);
    present(&mut h, id);
    let mut cursors = Vec::<CursorIcon>::new();
    let send_event = |h: &mut Host, cursors: &mut Vec<CursorIcon>, event: WindowEvent| {
        let mut tx = Tx::default();
        dispatch_native_window_event(
            h,
            &event,
            || 1.0,
            || Ok(()),
            |icon| cursors.push(icon),
            &mut tx,
        )
    };
    let dev = DeviceId::dummy();
    let link = metrics.padding + 1.0;
    let plain = metrics.padding + metrics.width * 4.0;
    let at = |x, y| WindowEvent::CursorMoved {
        device_id: dev,
        position: PhysicalPosition::new(f64::from(x), f64::from(y)),
    };
    let mods = |s: ModifiersState| WindowEvent::ModifiersChanged(s.into());
    let open = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };

    // First draw sets Default once; repeats over plain text send 0 extra requests.
    send_event(&mut h, &mut cursors, RedrawRequested);
    assert_eq!(cursors, [Arrow]);
    for _ in 0..3 {
        send_event(&mut h, &mut cursors, RedrawRequested);
        send_event(&mut h, &mut cursors, at(plain, link));
    }
    assert_eq!(cursors, [Arrow]);

    // Hovering the link with the open modifier changes to Pointer once; repeats send 0 extra.
    send_event(&mut h, &mut cursors, at(link, link));
    assert_eq!(cursors, [Arrow]);
    send_event(&mut h, &mut cursors, mods(open));
    assert_eq!(cursors, [Arrow, Pointer]);
    for _ in 0..3 {
        send_event(&mut h, &mut cursors, at(link, link));
        send_event(&mut h, &mut cursors, mods(open));
        send_event(&mut h, &mut cursors, RedrawRequested);
    }
    assert_eq!(cursors, [Arrow, Pointer]);

    // Releasing the modifier, re-pressing it, and leaving the window emit 1 request per change.
    send_event(&mut h, &mut cursors, mods(ModifiersState::empty()));
    send_event(&mut h, &mut cursors, mods(ModifiersState::empty()));
    assert_eq!(cursors, [Arrow, Pointer, Arrow]);
    send_event(&mut h, &mut cursors, mods(open));
    send_event(&mut h, &mut cursors, mods(open));
    assert_eq!(cursors, [Arrow, Pointer, Arrow, Pointer]);
    send_event(&mut h, &mut cursors, CursorLeft { device_id: dev });
    send_event(&mut h, &mut cursors, CursorLeft { device_id: dev });
    assert_eq!(cursors, [Arrow, Pointer, Arrow, Pointer, Arrow]);

    // A-B-A cursor oscillation within a turn before native dispatch emits 0 extra requests.
    let window = h.rune_window().unwrap();
    window.cursor.set(Some(Pointer));
    window.cursor.set(Some(Arrow));
    send_event(&mut h, &mut cursors, RedrawRequested);
    assert_eq!(
        cursors,
        [Arrow, Pointer, Arrow, Pointer, Arrow],
        "an A-B-A drain writes no cursor"
    );

    // Destroyed suppresses pending cursor writes.
    h.rune_window().unwrap().cursor.set(Some(Pointer));
    send_event(&mut h, &mut cursors, WindowEvent::Destroyed);
    assert_eq!(cursors, [Arrow, Pointer, Arrow, Pointer, Arrow]);
}

#[test]
fn link_copy_completion_releases_the_slot_and_respects_notice_ownership() {
    let mut h = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let serial = h.app.workspace_model.notice_serial();
    h.app.links.notice_generation = 2;
    h.rune_window().unwrap().clipboard_writes.set(3);

    h.app.link_copied(1, serial, true);
    h.app.link_copied(2, serial.wrapping_add(1), true);
    assert_eq!(h.app.links.notice(), None);
    assert_eq!(h.rune_window().unwrap().clipboard_writes.get(), 1);

    h.app.link_copied(2, serial, true);
    assert_eq!(h.rune_window().unwrap().clipboard_writes.get(), 0);
    assert_eq!(h.app.links.notice(), Some("Link copied."));
    assert!(h.app.links.notice_deadline().is_some());
}

#[test]
fn rune_host_pointer_cursor_follows_links_chrome_and_leave() {
    use CursorIcon::{Default as Arrow, Pointer};
    use WindowEvent::{CursorLeft, RedrawRequested};
    let mut h = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    h.apply_geometry(NATIVE);
    on_focus(&mut h, true, &mut Tx::default());
    let m = h.app.window.as_ref().unwrap().renderer.metrics();
    for mut msg in grid_fixture(0, surface_size(PhysicalSize::new(960, 600), m).unwrap()) {
        if let ServerMessage::Frame(f) = &mut msg {
            f.rows[0].cells[0].hyperlink = "https://example.com".into();
        }
        h.app.terminal.model.apply(msg).unwrap();
    }
    let id = prepare(&mut h);
    present(&mut h, id);
    let send = |h: &mut Host, e| h.dispatch_window_event(&e, || 1.0, || Ok(()), &mut Tx::default());
    let (dev, p) = (DeviceId::dummy(), m.padding + 1.0);
    let at = |x, y| WindowEvent::CursorMoved {
        device_id: dev,
        position: PhysicalPosition::new(f64::from(x), f64::from(y)),
    };
    let mods = |s: ModifiersState| WindowEvent::ModifiersChanged(s.into());
    let open = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    assert_eq!(send(&mut h, RedrawRequested), (false, Some(Arrow)));
    assert_eq!(send(&mut h, at(p, p)).1, None);
    assert_eq!(send(&mut h, mods(open)).1, Some(Pointer));
    assert_eq!(send(&mut h, at(p, p)).1, None);
    assert_eq!(send(&mut h, mods(open)).1, None);
    assert_eq!(send(&mut h, mods(ModifiersState::empty())).1, Some(Arrow));
    assert_eq!(send(&mut h, mods(open)).1, Some(Pointer));
    assert_eq!(send(&mut h, CursorLeft { device_id: dev }).1, Some(Arrow));
    assert_eq!(send(&mut h, at(p, p)).1, Some(Pointer));
    on_focus(&mut h, false, &mut Tx::default());
    assert_eq!(send(&mut h, RedrawRequested), (false, Some(Arrow)));
    assert_eq!(send(&mut h, RedrawRequested), (false, None));
    let snap = busy_window_snapshot(vec![]);
    h.app.workspace_model.apply(Response::Snapshot(snap));
    h.app.set_window_menu(true);
    let metrics = h.app.window.as_ref().unwrap().renderer.metrics();
    let dlg = Rc::new(h.app.dialog_scene_with(&CellText(metrics)).unwrap());
    let r = dlg.menu_rows().last().unwrap().rect;
    let receipt = DialogReceipt {
        generation: h.rune_window().unwrap().dialog_generation.get(),
        bounds: dlg.bounds,
        kind: DialogKindTag::WindowMenu,
    };
    h.rune_window().unwrap().dialog_receipt.set(Some(receipt));
    h.app.dialog = Some(dlg);
    let hit = at(r.left + 1.0, r.top + 1.0);
    assert_eq!(send(&mut h, hit.clone()).1, Some(Pointer));
    assert_eq!(send(&mut h, hit).1, None);
    h.window_event(at(0.0, 0.0));
    assert!(!h.finish(&mut Tx::default()));
    assert_eq!(h.rune_window().unwrap().take_cursor(), Some(Arrow));
    h.rune_window().unwrap().cursor.set(Some(Pointer));
    assert_eq!(send(&mut h, WindowEvent::Destroyed).1, None);
}

#[test]
fn notice_covering_a_link_keeps_hover_and_open_working() {
    use WindowEvent::{CursorMoved, ModifiersChanged, MouseInput};
    let mut h = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    h.apply_geometry(NATIVE);
    on_focus(&mut h, true, &mut Tx::default());
    let m = h.app.window.as_ref().unwrap().renderer.metrics();
    let size = surface_size(PhysicalSize::new(960, 600), m).unwrap();
    let row = usize::from(size.rows) - 1;
    let uri = "mailto:eon-y2vhr@example.invalid";
    for mut msg in grid_fixture(0, size) {
        if let ServerMessage::Frame(f) = &mut msg {
            f.rows[row].cells[0].hyperlink = uri.into();
        }
        h.app.terminal.model.apply(msg).unwrap();
    }
    assert!(h.app.workspace_model.reject_action("Eon refused"));
    h.app.refresh_client_view();
    let id = prepare(&mut h);
    present(&mut h, id);
    let point = (
        m.padding + m.width * 0.5,
        m.padding + (row as f32 + 0.5) * m.height,
    );
    let rect = h.app.window.as_ref().unwrap().renderer.notice_rect(None);
    assert!(
        rect.contains(point.0, point.1),
        "notice {rect:?} must cover link point {point:?}"
    );
    let send = |h: &mut Host, e| h.dispatch_window_event(&e, || 1.0, || Ok(()), &mut Tx::default());
    let dev = DeviceId::dummy();
    send(
        &mut h,
        CursorMoved {
            device_id: dev,
            position: PhysicalPosition::new(f64::from(point.0), f64::from(point.1)),
        },
    );
    assert_eq!(
        h.app.links.focus.as_ref().map(|f| f.uri.as_str()),
        Some(uri)
    );
    let status = h.app.status();
    let escaped = uri.escape_default().to_string();
    assert!(
        status.contains(&escaped) && !status.contains("Eon refused"),
        "status {status:?} must hint the covered link"
    );
    let id = prepare(&mut h);
    present(&mut h, id);
    let rect = h.app.window.as_ref().unwrap().renderer.notice_rect(None);
    assert!(
        !rect.contains(point.0, point.1),
        "notice {rect:?} must move off link point {point:?}"
    );
    let open = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    send(&mut h, ModifiersChanged(open.into()));
    for state in [ElementState::Pressed, ElementState::Released] {
        send(
            &mut h,
            MouseInput {
                device_id: dev,
                state,
                button: MouseButton::Left,
            },
        );
    }
    assert_eq!(
        h.app.links.notice(),
        Some("Only HTTP and HTTPS links can be opened. Copy other targets explicitly.")
    );
}

#[test]
fn a_busy_pane_title_change_keeps_the_hovered_link_and_its_held_click() {
    use WindowEvent::{CursorMoved, ModifiersChanged, RedrawRequested};
    let mut h = busy_host(|| {});
    h.apply_geometry(NATIVE);
    on_focus(&mut h, true, &mut Tx::default());
    h.app.initial_scale_pending = false;
    let window = h.app.window.as_ref().unwrap();
    let m = window.renderer.metrics();
    let size = surface_size(window.grid_screen().unwrap(), m).unwrap();
    let viewport = window.native.layout.borrow().selected().unwrap().viewport;
    for mut msg in grid_fixture(0, size) {
        if let ServerMessage::Frame(f) = &mut msg {
            f.rows[0].cells[0].hyperlink = "mailto:eon-73u77@example.invalid".into();
        }
        h.app.terminal.model.apply(msg).unwrap();
    }
    let id = prepare(&mut h);
    present(&mut h, id);
    let send = |h: &mut Host, e| {
        h.dispatch_window_event(&e, || 1.0, || Ok(()), &mut Tx::default())
            .1
    };
    let moved = CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(
            f64::from(viewport.left + m.padding + m.width * 0.5),
            f64::from(viewport.top + m.padding + m.height * 0.5),
        ),
    };
    let open = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    send(&mut h, moved);
    let hand = send(&mut h, ModifiersChanged(open.into()));
    assert_eq!(hand, Some(CursorIcon::Pointer));
    // A program's title names its pane and its busy terminal in one snapshot.
    let retitle = |h: &mut Host, title: &str| {
        let hovered = h.app.links.focus.clone();
        let mut next = h.app.workspace_model.snapshot().unwrap().clone();
        next.tabs[0].columns[0].panes[0].label = title.into();
        next.busy.as_mut().unwrap().terminals[0].name = title.into();
        h.app.handle_workspace(snapshot_event(next));
        let placed = h.app.presentation.has_presented_geometry();
        assert!(placed, "{title}: a title moves nothing");
        assert_eq!(send(h, RedrawRequested), None, "the hand must stay");
        let id = prepare(h);
        present(h, id);
        assert!(h.app.links.focus == hovered, "{title}: the link must stay");
    };

    retitle(&mut h, "p1  Hovered");
    left(&mut h, ElementState::Pressed);
    retitle(&mut h, "p1  Held");
    left(&mut h, ElementState::Released);
    assert_eq!(
        h.app.links.notice(),
        Some("Only HTTP and HTTPS links can be opened. Copy other targets explicitly.")
    );
}

#[test]
fn requests_drained_during_a_user_event_reach_the_host_once() {
    let ended = Recorder::default();
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", {
        let ended = ended.clone();
        move || ended.push("quit")
    });
    // Application's drain hands out what is pending; the host's callback must not put it back,
    // or the drain never ends (a workspace catch-up with a popup shown drains this way).
    host.app.native_requests.redraw = true;
    host.app.native_requests.exit = true;
    let mut requested = NativeRequests::default();
    host.app.apply_native_requests(collect(&mut requested));
    assert!(host.app.native_requests.take().is_none());
    assert_eq!(requested.take(), Some(NativeRequest::Redraw));
    assert_eq!(requested.take(), Some(NativeRequest::Exit));
    assert_eq!(requested.take(), None);
    host.user_event(UserEvent::Exit, &mut Tx::default());
    assert_eq!(ended.calls(), ["quit"], "Exit reaches the lane once");
}

#[test]
fn a_failed_first_frame_exits_with_its_error_instead_of_spinning() {
    let ended = Recorder::default();
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", {
        let ended = ended.clone();
        move || ended.push("quit")
    });
    host.app.window = None;
    host.fail("no slot".into());
    assert_eq!(
        ended.calls(),
        ["quit"],
        "the exit is asked for from the frame"
    );
    assert_eq!(host.failure.get().as_deref(), Some("no slot"));
    assert!(
        !poll(&mut host, 0.0, &mut Tx::default()),
        "no busy wake after a failed frame"
    );
}

#[test]
fn present_is_admitted_before_ready_v1_can_be_read() {
    // A supervisor may present the moment ready-v1 arrives, so the window is admitted as soon as
    // it exists, before the turn that writes ready-v1.
    let host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    assert!(host.app.initial_scale_pending, "ready-v1 not yet written");
    assert!(host.control.admitted.load(Ordering::Acquire));
}

#[test]
fn poll_sleeps_at_rest_and_wakes_for_a_redraw() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(Geometry {
        size: (960, 600),
        scale: 1.0,
        has_output: true,
    });
    let mut tx = Tx::default();
    let rested = (0..4).any(|_| !poll(&mut host, 0.0, &mut tx));
    assert!(rested, "an admitted, drawn window rests");
    host.rune_window().unwrap().request_redraw();
    assert!(
        poll(&mut host, 0.0, &mut tx),
        "a redraw request wakes the view"
    );
}

#[test]
fn idle_workspace_refreshes_do_not_request_a_rune_frame() {
    for (focused, inbox) in [(true, false), (false, false), (true, true)] {
        let mut host = busy_host(|| {});
        host.app.bar_items.clear();
        host.app.initial_scale_pending = false;
        host.apply_geometry(NATIVE);
        on_focus(&mut host, focused, &mut Tx::default());
        host.app.set_attention_inbox(inbox);
        host.finish(&mut Tx::default());
        assert!(!host.app.window_occluded);

        let (workspace, _actions) = WorkspaceTransport::capture();
        host.app.workspace_transport = Some(workspace);
        let snapshot = host.app.workspace_model.snapshot().unwrap().clone();
        let mut changed = snapshot.clone();
        changed.workspaces[0].name = Some("Updated workspace".into());
        let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        for (snapshot, redraw) in [
            (snapshot.clone(), false),
            (snapshot, false),
            (changed.clone(), true),
            (changed, false),
        ] {
            rt.state
                .app
                .workspace_transport
                .as_ref()
                .unwrap()
                .queue(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
            let stale = rt.update_if(|host, tx| host.user_event(UserEvent::Workspace, tx));
            assert_eq!(
                stale, redraw,
                "workspace wake with focused={focused} inbox={inbox}"
            );
            if stale {
                rt.frame(0.0);
            }
        }
    }
}

#[test]
fn a_scale_change_at_the_same_size_resizes_the_grid() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let geometry = |scale| Geometry {
        size: (960, 600),
        scale,
        has_output: true,
    };
    host.apply_geometry(geometry(1.0));
    host.app.end_turn();
    assert!(!host.app.initial_scale_pending);
    let before = host.app.window.as_ref().unwrap().renderer.metrics();
    host.apply_geometry(geometry(2.0));
    let state = host.app.window.as_ref().unwrap();
    assert_eq!(state.scale_factor, 2.0);
    assert_ne!(
        state.renderer.metrics(),
        before,
        "cell metrics follow the new scale"
    );
}

#[test]
fn equal_window_events_leave_refresh_and_pending_close_alone() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.window_event(WindowEvent::Focused(true));
    host.finish(&mut Tx::default());
    host.app.pending_close = Some(PendingClose {
        pane: "p1".into(),
        ticket: 1,
        consented: false,
        answer: None,
    });
    for event in [
        WindowEvent::Focused(true),
        WindowEvent::Occluded(false),
        WindowEvent::ModifiersChanged(Default::default()),
        WindowEvent::Ime(winit::event::Ime::Preedit(String::new(), None)),
        WindowEvent::CursorLeft {
            device_id: DeviceId::dummy(),
        },
    ] {
        host.window_event(event);
        assert!(!host.finish(&mut Tx::default()));
        assert!(host.app.pending_close.is_some());
    }
    host.window_event(WindowEvent::Focused(false));
    assert!(host.finish(&mut Tx::default()));
    assert!(host.app.pending_close.is_none());
}

#[test]
fn a_warm_workspace_is_reused_until_native_geometry_changes() {
    let mut host = busy_host(|| {});
    let before = host.app.workspace_scene().unwrap();
    host.window_event(WindowEvent::ModifiersChanged(Default::default()));
    host.app.refresh_client_view();
    assert!(Rc::ptr_eq(&before, &host.app.workspace_scene().unwrap()));

    let half = Geometry {
        size: (480, 600),
        ..NATIVE
    };
    host.apply_geometry(half);
    let resized = host.app.workspace_scene().unwrap();
    assert!(resized.pane_viewport.width < before.pane_viewport.width);
    host.apply_geometry(half);
    let receipt = prepare(&mut host);
    assert!(Rc::ptr_eq(&resized, &host.app.workspace_scene().unwrap()));
    let slot = root_slot(half.size, half.scale as f32);
    present_at(&mut host, slot, receipt);
    let mut rt = rune::Runtime::new(host, view, (480.0, 600.0), rune::Env::new(true, 1.0));
    let mut link = rune::AccessibilityLink::new();
    rt.frame(0.0);
    assert!(rt.state.frames.a11y.borrow().is_none());
    assert!(!has_tabs(&rt.accessibility_tree()));
    link.activate();
    assert!(link.service(&mut rt, "Venus").is_none());
    rt.frame(0.0);
    assert!(
        has_tabs(&link.service(&mut rt, "Venus").unwrap()),
        "warm activation publishes the painted tabs"
    );
    rt.invalidate();
    rt.frame(0.0);
    let unchanged = link.service(&mut rt, "Venus");
    assert!(unchanged.is_none_or(|update| update.nodes.is_empty()));

    let before = rt.accessibility_tree();
    assert_ne!(before.focus, before.tree.unwrap().root);
    let key = before
        .nodes
        .iter()
        .find_map(|(_, node)| {
            (node.role() == accesskit::Role::Button
                && node.supports_action(accesskit::Action::Focus))
            .then_some(node.author_id()?.to_owned())
        })
        .unwrap();
    let repaint: fn(&mut Host) = |host| host.app.presentation.content_changed();
    for (change, retains_tabs) in [
        (repaint, true),
        (|host| host.app.set_attention_inbox(true), true),
        (|host| host.app.presentation.unpublish(), false),
        (
            |host| {
                assert!(
                    host.frames
                        .report(FrameOutcome::Skipped, Some(FrameSkip::Covered))
                );
                host.receive_frame(&mut Tx::default());
            },
            false,
        ),
        (|host| host.withdraw_surface(false), false),
        (
            |host| {
                host.app
                    .handle_transport(TransportEvent::RetryableLoss("drop".into()));
            },
            false,
        ),
        (
            |host| {
                host.app
                    .set_orbit_attachment(Some(b"p2.sock".to_vec()), false)
            },
            false,
        ),
        (
            |host| assert!(host.raw_geometry(Some((481, 600)), None)),
            false,
        ),
    ] {
        assert!(rt.accessibility_action(&key, accesskit::Action::Focus, None));
        change(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        assert_eq!(rt.state.app.workspace_focus, WorkspaceFocus::Terminal);
        let after = rt.accessibility_tree();
        assert_eq!(has_tabs(&after), retains_tabs, "pending repaint admission");
        if retains_tabs {
            assert_eq!(after.focus, before.focus);
        }
        rt.state.app.set_attention_inbox(false);
        rt.state.apply_geometry(half);
        let receipt = prepare(&mut rt.state);
        present_at(&mut rt.state, slot, receipt);
        rt.invalidate();
        rt.frame(0.0);
    }
}

struct FixedLocalTime;
impl Drop for FixedLocalTime {
    fn drop(&mut self) {
        TEST_LOCAL_TIME.with(|time| time.replace(None));
    }
}

fn fixed_local_time() -> FixedLocalTime {
    let at = jiff::Timestamp::from_second(1_800_014_400)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(0)));
    TEST_LOCAL_TIME.with(|time| time.replace(Some(at)));
    FixedLocalTime
}

struct A11yConsumer {
    link: rune::AccessibilityLink,
    tree: accesskit_consumer::Tree,
    alerts: crate::accessibility::tests::StatusAlerts,
}

impl A11yConsumer {
    fn activate(rt: &mut rune::Runtime<Host>) -> Self {
        let mut link = activate_a11y(rt);
        rt.frame(0.0);
        let tree = accesskit_consumer::Tree::new(
            link.service(rt, "Venus").expect("initial a11y update"),
            true,
        );
        Self {
            link,
            tree,
            alerts: Default::default(),
        }
    }

    fn sync(&mut self, rt: &mut rune::Runtime<Host>) {
        if let Some(update) = self.link.service(rt, "Venus") {
            self.tree
                .update_and_process_changes(update, &mut self.alerts);
        }
    }

    fn redraw(&mut self, rt: &mut rune::Runtime<Host>) {
        rt.invalidate();
        rt.frame(0.0);
        self.sync(rt);
    }

    fn steps(&mut self, rig: &mut HeadingRig, count: usize, mut check: impl FnMut(&Self)) {
        for _ in 0..count {
            rig.poll();
            self.sync(&mut rig.rt);
            check(self);
            rig.render(false);
            self.sync(&mut rig.rt);
            check(self);
            report_drawn(&mut rig.rt);
            self.sync(&mut rig.rt);
            check(self);
        }
    }

    fn any(&self, mut pred: impl FnMut(&accesskit_consumer::NodeRef) -> bool) -> bool {
        let mut stack = vec![self.tree.state().root()];
        while let Some(node) = stack.pop() {
            if pred(&node) {
                return true;
            }
            stack.extend(node.children());
        }
        false
    }

    fn has_tabs(&self) -> bool {
        self.any(|node| node.label().as_deref() == Some("Eon session tabs"))
    }

    fn has_modal(&self) -> bool {
        self.any(|node| node.data().is_modal())
    }

    fn has_key(&self, key: &str) -> bool {
        self.any(|node| node.data().author_id() == Some(key))
    }

    fn focus_not_root(&self) -> accesskit_consumer::NodeRef<'_> {
        let state = self.tree.state();
        let focus = state.focus().expect("consumer has focus");
        assert_ne!(focus.id(), state.root_id(), "focus fell to window root");
        focus
    }

    fn focus_key(&self) -> Option<String> {
        self.focus_not_root().data().author_id().map(str::to_owned)
    }
}

fn rebuild_workspace(app: &mut Application, bump: bool) {
    app.workspace_update |= LAYOUT_WORKSPACE;
    if bump {
        app.presentation.content_changed();
    }
    app.refresh_client_view();
}

fn report_drawn(rt: &mut rune::Runtime<Host>) {
    assert!(rt.state.frames.report(FrameOutcome::Drawn, None));
    rt.update_if(Host::receive_frame);
}

#[test]
fn a_painted_inbox_keeps_its_accessibility_tree_until_the_next_frame_commits() {
    use crate::PaneHeaderAction;
    let _clock = fixed_local_time();
    let mut host = busy_host(|| {});
    host.app
        .window
        .as_mut()
        .unwrap()
        .renderer
        .enable_hosted_headings();
    host.rune_window()
        .unwrap()
        .dialog_font
        .replace(Some(dialog::test_font().1));
    host.apply_geometry(NATIVE);
    host.app.initial_scale_pending = false;
    host.app.bar_items.clear();
    let close = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close).key();
    host.app.set_attention_inbox(true);
    let receipt = prepare(&mut host);
    let headings = window_headings(&host).unwrap();
    host.rune_window().unwrap().bind_headings(&headings);
    present(&mut host, receipt);
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    let mut reader = A11yConsumer::activate(&mut rt);
    assert!(reader.has_modal() && !reader.has_tabs() && !reader.has_key(&close));
    reader.focus_not_root();

    let check_retained_modal = |rt: &mut rune::Runtime<Host>, reader: &mut A11yConsumer| {
        reader.redraw(rt);
        reader.focus_not_root();
        assert!(reader.has_modal() && !reader.has_tabs() && !reader.has_key(&close));
    };
    let commit = |rt: &mut rune::Runtime<Host>, reader: &mut A11yConsumer| {
        let receipt = prepare(&mut rt.state);
        present(&mut rt.state, receipt);
        reader.sync(rt);
        reader.focus_not_root();
        reader.redraw(rt);
    };

    escape(&mut rt.state.app);
    assert!(!rt.state.app.attention_inbox.open);
    check_retained_modal(&mut rt, &mut reader);

    rebuild_workspace(&mut rt.state.app, true);
    check_retained_modal(&mut rt, &mut reader);

    let rejected = prepare(&mut rt.state);
    rt.state.app.presentation.content_changed();
    present(&mut rt.state, rejected);
    assert!(rt.state.app.presentation.presented.is_none());
    check_retained_modal(&mut rt, &mut reader);

    let stale_ws = prepare(&mut rt.state);
    rebuild_workspace(&mut rt.state.app, false);
    present(&mut rt.state, stale_ws);
    assert!(rt.state.app.presentation.presented.is_some());
    check_retained_modal(&mut rt, &mut reader);

    commit(&mut rt, &mut reader);
    assert!(reader.has_tabs() && !reader.has_modal() && reader.has_key(&close));
    assert_eq!(reader.focus_not_root().role(), accesskit::Role::Tab);
    let tab_key = reader.focus_key().unwrap();

    rt.state.app.set_attention_inbox(true);
    reader.redraw(&mut rt);
    assert!(reader.has_tabs() && reader.has_key(&close));
    assert_eq!(reader.focus_key().as_deref(), Some(tab_key.as_str()));
    commit(&mut rt, &mut reader);
    assert!(reader.has_modal() && !reader.has_key(&close));
    reader.focus_not_root();

    // Exception (eon-gymjh): jump-close intentionally leaves projected_focus None until answered.
    let (ws, _queued) = WorkspaceTransport::capture();
    rt.state.app.workspace_transport = Some(ws);
    rt.state.app.activate_inbox_row("t1".into(), "p1".into());
    check_retained_modal(&mut rt, &mut reader);
    commit(&mut rt, &mut reader);
    assert!(reader.has_tabs());
    assert_eq!(
        reader.tree.state().focus_id(),
        Some(reader.tree.state().root_id())
    );
}

#[test]
fn heading_focus_follows_the_shown_tree_across_the_inbox() {
    use crate::PaneHeaderAction;
    let _clock = fixed_local_time();
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt.state.app.bar_items.clear();
    rig.rt.state.window_event(WindowEvent::Focused(true));
    let close = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close).key();
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    rig.frames(4);
    let mut reader = A11yConsumer::activate(&mut rig.rt);
    assert!(rig.attested() && rig.rt.state.app.next_age.is_none());
    assert!(rig.rt.state.app.next_dialog_age.is_none());
    assert!(reader.has_tabs() && reader.has_key(&close));
    assert_eq!(reader.focus_key().as_deref(), Some(close.as_str()));

    let check_retained_heading = |rt: &mut rune::Runtime<Host>, reader: &mut A11yConsumer| {
        reader.sync(rt);
        assert!(reader.has_tabs() && !reader.has_modal() && reader.has_key(&close));
        assert_eq!(reader.focus_key().as_deref(), Some(close.as_str()));
    };
    let check_retained_modal =
        |rt: &mut rune::Runtime<Host>, reader: &mut A11yConsumer, focus: &str| {
            reader.sync(rt);
            assert!(reader.has_modal() && !reader.has_tabs() && !reader.has_key(&close));
            assert_eq!(reader.focus_key().as_deref(), Some(focus));
        };

    // Moving focus off a heading must not blur before the receipt commits (Opus blocker).
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::Terminal);
    rig.poll();
    check_retained_heading(&mut rig.rt, &mut reader);
    rig.render(false);
    check_retained_heading(&mut rig.rt, &mut reader);
    report_drawn(&mut rig.rt);
    reader.sync(&mut rig.rt);
    reader.focus_not_root();
    reader.redraw(&mut rig.rt);
    assert_eq!(reader.focus_not_root().role(), accesskit::Role::Tab);
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    reader.steps(&mut rig, 2, |r| {
        r.focus_not_root();
        assert!(r.has_tabs());
    });
    assert_eq!(reader.focus_key().as_deref(), Some(close.as_str()));

    rig.rt.state.app.set_attention_inbox(true);
    rig.poll();
    rig.render(false);
    check_retained_heading(&mut rig.rt, &mut reader);

    rebuild_workspace(&mut rig.rt.state.app, false);
    report_drawn(&mut rig.rt);
    check_retained_heading(&mut rig.rt, &mut reader);
    reader.redraw(&mut rig.rt);
    assert!(rig.rt.state.app.presentation.presented.is_some());
    check_retained_heading(&mut rig.rt, &mut reader);

    rig.poll();
    rig.render(false);
    check_retained_heading(&mut rig.rt, &mut reader);
    report_drawn(&mut rig.rt);
    // 2c(a): guard assertion before any rt.frame commit.
    check_retained_heading(&mut rig.rt, &mut reader);

    // 2c(b): post-receipt rebuild before mid-frame commit without poll (Opus S1 + Codex B1).
    rebuild_workspace(&mut rig.rt.state.app, false);
    reader.redraw(&mut rig.rt);
    check_retained_heading(&mut rig.rt, &mut reader);

    let check_transition = |r: &A11yConsumer| {
        r.focus_not_root();
        assert!(r.has_modal() || r.has_tabs());
    };
    reader.steps(&mut rig, 4, check_transition);
    assert!(reader.has_modal() && !reader.has_key(&close));
    assert!(rig.rt.state.app.next_dialog_age.is_none());
    let inbox_focus = reader.focus_key().unwrap();
    assert_ne!(inbox_focus, close);

    // Close-direction post-receipt rebuild before commit stays on modal focus, then restores Close.
    escape(&mut rig.rt.state.app);
    rig.poll();
    rig.render(false);
    check_retained_modal(&mut rig.rt, &mut reader, &inbox_focus);
    report_drawn(&mut rig.rt);
    check_retained_modal(&mut rig.rt, &mut reader, &inbox_focus);
    rebuild_workspace(&mut rig.rt.state.app, false);
    rig.poll();
    reader.redraw(&mut rig.rt);
    check_retained_modal(&mut rig.rt, &mut reader, &inbox_focus);
    reader.steps(&mut rig, 2, check_transition);
    assert_eq!(reader.focus_key().as_deref(), Some(close.as_str()));

    // Reopen, then Escape + pane label refresh rebinds headings without topology change (Codex B1).
    rig.rt.state.app.set_attention_inbox(true);
    reader.steps(&mut rig, 2, check_transition);
    let inbox_focus = reader.focus_key().unwrap();
    escape(&mut rig.rt.state.app);
    let mut renamed = rig.rt.state.app.workspace_model.snapshot().unwrap().clone();
    renamed.tabs[0].columns[0].panes[0].label = "p1!".into();
    rig.rt.state.app.handle_workspace(snapshot_event(renamed));
    rig.poll();
    rig.render(false);
    check_retained_modal(&mut rig.rt, &mut reader, &inbox_focus);

    // First recovery receipt: headings rebound and unattested, yet published tree keeps valid focus.
    report_drawn(&mut rig.rt);
    check_retained_modal(&mut rig.rt, &mut reader, &inbox_focus);
    assert!(!rig.attested());
    reader.redraw(&mut rig.rt);
    assert!(reader.has_tabs() && !reader.has_modal());
    assert_eq!(reader.focus_not_root().role(), accesskit::Role::Tab);

    // Subsequent frames attest the rebound headings and return focus to Close with no root jump.
    reader.steps(&mut rig, 3, |r| {
        r.focus_not_root();
        assert!(r.has_tabs() && !r.has_modal());
    });
    assert!(rig.attested());
    assert_eq!(reader.focus_key().as_deref(), Some(close.as_str()));
}

/// A Rune modal unmount must not restore a stale heading focus as a focus action: the confirmed
/// Stack close keeps its pending request and focus on the terminal, and Runtime's updated answer
/// re-opens the changed prompt (EON-C8).
#[test]
fn a_rune_modal_unmount_keeps_a_pending_stack_close_and_terminal_focus() {
    use super::super::tests::chrome::close_scope;
    use crate::{HeadingAction, WorkspaceFocus};

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt.state.app.bar_items.clear();
    rig.rt.state.window_event(WindowEvent::Focused(true));
    let (transport, queued) = WorkspaceTransport::capture();
    rig.rt.state.app.workspace_transport = Some(transport);
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(2, 1, false, false),
        )));
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(0)));
    rig.frames(4);
    assert!(rig.attested(), "the Stack 1 close heading did not attest");
    let heading = HeadingTarget::Heading(HeadingAction::CloseStack(0)).key();
    assert_eq!(ax_focus(&rig.rt).as_deref(), Some(heading.as_str()));

    // Return asks Runtime first, whose answer opens Close Stack 1?.
    dialog_enter(&mut rig.rt.state.app);
    let first = queued.try_recv().expect("heading request").1.unwrap();
    let scope = close_scope("p1");
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Confirm(scope.clone())));
    rig.rt.state.app.handle_workspace(WorkspaceEvent::Answered {
        ticket: first,
        accepted: false,
        popup: None,
    });
    rig.frames(3);
    let close_req = |runs: &[&str]| {
        Outgoing::Action(WorkspaceAction::CloseColumn {
            pane: "p1".into(),
            consent: Some(CloseConsent {
                generation: "g7".into(),
                runs: runs.iter().map(|run| run.to_string()).collect(),
                end: CloseEnd::Column,
            }),
        })
    };
    let backdate = CONFIRM_DELAY + Duration::from_millis(1);
    let age_prompt = |app: &mut Application| {
        let shown = app.close_prompt.as_mut().unwrap().shown.as_mut().unwrap();
        shown.at = shown.at.checked_sub(backdate).unwrap();
        app.turns = shown.turn.wrapping_add(2);
    };
    assert!(matches!(
        rig.rt.state.app.close_prompt.as_ref().map(|p| &p.target),
        Some(PromptTarget::CloseColumn { changed: false, .. })
    ));
    age_prompt(&mut rig.rt.state.app);

    // Confirm with Return: send_close moves focus to Terminal and requests the consented close.
    dialog_enter(&mut rig.rt.state.app);
    let (confirmed, ticket) = queued.try_recv().expect("confirmed request");
    assert_eq!(confirmed, close_req(&["run-p1"]));
    let ticket = ticket.unwrap();
    rig.frames(2);
    assert!(
        rig.rt.state.app.pending_close.is_some(),
        "pending close lost"
    );
    assert_eq!(rig.rt.state.app.workspace_focus, WorkspaceFocus::Terminal);
    assert!(rig.rt.state.app.focused_heading().is_none());
    assert_ne!(ax_focus(&rig.rt), Some(heading.clone()));

    // Runtime's updated Confirm + Answered re-open the prompt as changed on the same generation
    // with fresh, distinct terminal and run IDs.
    let mut updated = scope.clone();
    updated.terminals[0].target.terminal = "terminal-p1-next".into();
    updated.terminals[0].run = "run-p1-next".into();
    updated.terminals.extend(close_scope("p2").terminals);
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Confirm(updated.clone())));
    rig.rt.state.app.handle_workspace(WorkspaceEvent::Answered {
        ticket,
        accepted: false,
        popup: None,
    });
    let Some(PromptTarget::CloseColumn {
        changed: true,
        scope: shown,
    }) = rig.rt.state.app.close_prompt.as_ref().map(|p| &p.target)
    else {
        panic!("changed CloseColumn prompt missing");
    };
    let (terms, runs): (Vec<_>, Vec<_>) = shown
        .terminals
        .iter()
        .map(|t| (t.target.terminal.as_str(), t.run.as_str()))
        .unzip();
    assert_eq!(terms, ["terminal-p1-next", "terminal-p2"]);
    assert_eq!(runs, ["run-p1-next", "run-p2"]);
    assert_eq!(shown, &updated);
    rig.frames(3);
    let app = &rig.rt.state.app;
    let dialog = app.dialog_scene().expect("changed prompt dialog");
    let kind = dialog.kind();
    assert!(matches!(
        kind,
        DialogKind::CloseStack {
            terminals: 2,
            changed: true,
            ..
        }
    ));
    assert!(kind.subtitle().contains("This Stack changed."));
    assert!(kind.subtitle().contains("stops 2 terminals."));
    assert_eq!(dialog.groups[0].rows[0].action, "p1  shell");
    assert_eq!(dialog.groups[0].rows[1].action, "p2  shell");

    // Re-confirming the changed prompt keeps the same generation with only the new run IDs.
    age_prompt(&mut rig.rt.state.app);
    dialog_enter(&mut rig.rt.state.app);
    let (reconfirmed, ticket) = queued.try_recv().expect("reconfirmed request");
    assert_eq!(reconfirmed, close_req(&["run-p1-next", "run-p2"]));
    rig.rt.state.app.handle_workspace(WorkspaceEvent::Answered {
        ticket: ticket.unwrap(),
        accepted: true,
        popup: None,
    });

    // Genuine AT focus still moves Venus's focus to the heading outside a modal unmount.
    rig.frames(4);
    assert!(rig.attested());
    assert!(
        rig.rt
            .accessibility_action(&heading, accesskit::Action::Focus, None)
    );
    rig.frame();
    assert_eq!(
        rig.rt.state.app.workspace_focus,
        WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(0))
    );
}

/// Opening the Window menu from a focused heading must blur first, focus its first row and
/// save no heading to restore, so dismissing it leaves focus and pending work alone.
#[test]
fn window_menu_open_from_a_focused_heading_blurs_it_before_focusing_the_menu() {
    use crate::{PaneHeaderAction, WorkspaceFocus};

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt.state.app.eon_icon = Some(Arc::from(vec![0_u8; 16 * 16 * 4]));
    rig.rt.state.window_event(WindowEvent::Focused(true));
    let focus = WorkspaceFocus::PaneAction(PaneHeaderAction::Close);
    rig.rt.state.app.set_workspace_focus(focus);
    rig.frames(4);
    let heading = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close).key();
    assert_eq!(ax_focus(&rig.rt).as_deref(), Some(heading.as_str()));

    let scene = rig.rt.state.app.workspace_scene().unwrap();
    let rect = scene
        .window_menu
        .as_ref()
        .expect("window menu control")
        .rect;
    let point = PhysicalPosition::new(f64::from(centre(rect).0), f64::from(centre(rect).1));
    rig.rt.state.app.cursor = point;
    for state in [ElementState::Pressed, ElementState::Released] {
        let mouse = WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        rig.rt
            .update(|host, tx| assert!(host.native_event(&mouse, || Ok(()), tx)));
    }
    assert!(rig.rt.state.app.window_menu.open);
    rig.frames(2);
    assert_eq!(ax_focus(&rig.rt).as_deref(), Some("window-menu-detach"));
    assert_eq!(rig.rt.state.app.workspace_focus, WorkspaceFocus::Terminal);
    assert!(rig.rt.state.app.focused_heading().is_none());

    // Dismissing the menu must not restore the stale heading or wipe pending state.
    escape(&mut rig.rt.state.app);
    assert!(!rig.rt.state.app.window_menu.open);
    rig.rt.state.app.pending_close = Some(PendingClose {
        pane: "p1".into(),
        ticket: 7,
        consented: false,
        answer: None,
    });
    rig.frames(3);
    assert!(rig.rt.state.app.pending_close.is_some());
    assert_eq!(rig.rt.state.app.workspace_focus, WorkspaceFocus::Terminal);
    assert!(ax_focus(&rig.rt).is_none());
}

#[test]
fn a_workspace_wake_projects_the_last_snapshot_and_recovers_focus_in_one_build() {
    let mut host = busy_host(|| {});
    let app = &mut host.app;
    app.initial_scale_pending = false;
    app.workspace_focus = WorkspaceFocus::Header(WorkspaceHeaderControl::WindowMenu);
    let mut first = app.workspace_model.snapshot().unwrap().clone();
    first.tabs[0].directory = "/intermediate".into();
    let mut last = first.clone();
    last.tabs[0].directory = "/final".into();
    last.running = None;
    let events =
        [first, last].map(|snapshot| WorkspaceEvent::Response(Response::Snapshot(snapshot)));
    WORKSPACE_BUILDS.with(|calls| calls.set(0));
    app.dispatch(|app| app.apply_workspace_events(events.into()));
    assert_eq!(WORKSPACE_BUILDS.with(|calls| calls.get()), 1);
    let scene = app.workspace_scene().unwrap();
    assert!(scene.tabs[0].label().contains("final"));
    assert!(scene.window_menu.is_none());
    assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);
}

#[test]
fn unrelated_snapshots_preserve_warm_dialogs_and_the_next_sidebar_scroll() {
    use eon_workspace_protocol::v52::{
        Attention, AttentionState, QuotaFailure, QuotaFailureReason,
    };
    let mut host = busy_host(|| {});
    host.window_event(WindowEvent::Resized(PhysicalSize::new(1280, 600)));
    let app = &mut host.app;
    let mut next = app.workspace_model.snapshot().unwrap().clone();
    let tab = &mut next.tabs[0];
    tab.attention_rollup = Some(AttentionState::Unavailable);
    let mut row = tab.columns[0].panes[0].clone();
    row.attention = Some(Attention {
        state: AttentionState::Unavailable,
        record: None,
    });
    tab.columns[0].panes = (1..=20)
        .map(|index| {
            let mut row = row.clone();
            row.id = format!("p{index}");
            row
        })
        .collect();
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next.clone())));
    app.initial_scale_pending = false;
    app.sidebar_scroll = 42.0;
    app.build_workspace(true, true);
    next.busy = None;
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next.clone())));
    let scene = app.workspace_scene().unwrap();
    let sidebar = scene.sidebar().unwrap();
    let metrics = app.window.as_ref().unwrap().renderer.metrics();
    app.cursor =
        PhysicalPosition::new(f64::from(sidebar.left + 5.0), f64::from(sidebar.top + 30.0));
    let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -21.0));
    assert_eq!(
        sidebar_wheel(&scene, app.cursor, delta, metrics),
        Some(63.0)
    );
    app.presentation.publish(app.presentation.candidate(None));
    host.window_event(WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta,
        phase: TouchPhase::Moved,
    });
    let app = &mut host.app;
    assert_eq!(app.sidebar_scroll, 42.0);
    app.set_shortcut_viewer(true);
    app.dialog = app.dialog_scene();
    DIALOG_BUILDS.with(|calls| calls.set(0));
    next.codex_quota_failure = Some(QuotaFailure {
        at: 1,
        reason: QuotaFailureReason::Deadline,
    });
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next)));
    app.pointer_outside_viewer();
    assert_eq!(DIALOG_BUILDS.with(|calls| calls.get()), 0);
}

#[test]
fn peer_updates_leave_closed_menu_geometry_published() {
    let mut host = busy_host(|| {});
    host.rune_window()
        .unwrap()
        .dialog_font
        .replace(Some(dialog::test_font().1));
    let app = &mut host.app;
    app.initial_scale_pending = false;
    app.presentation.publish(app.presentation.candidate(None));
    let scene = app.workspace_scene().unwrap();
    let mut next = app.workspace_model.snapshot().unwrap().clone();
    next.running.as_mut().unwrap().others = Some(Vec::new());
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next.clone())));
    assert!(app.presentation.has_presented_geometry());
    assert!(Rc::ptr_eq(&scene, &app.workspace_scene().unwrap()));
    app.set_window_menu(true);
    let before = app.dialog.as_ref().unwrap().menu_rows().count();
    let running = next.running.as_mut().unwrap();
    running.others = Some(vec![running.this.clone()]);
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next)));
    assert_eq!(app.dialog_scene().unwrap().menu_rows().count(), before + 1);
    assert!(Rc::ptr_eq(&scene, &app.workspace_scene().unwrap()));
}

#[test]
fn rune_inbox_updates_and_resize_do_not_build_the_legacy_dialog() {
    let mut host = busy_host(|| {});
    host.app.set_attention_inbox(true);
    DIALOG_BUILDS.with(|calls| calls.set(0));
    host.window_event(WindowEvent::Resized(PhysicalSize::new(900, 600)));
    assert_eq!(DIALOG_BUILDS.with(|calls| calls.get()), 0);
}

#[test]
fn quota_clock_changes_settle_without_the_clock_chip() {
    use eon_workspace_protocol::v52::{CodexQuota, CodexQuotaState, QuotaWindow};
    let mut host = busy_host(|| {});
    let app = &mut host.app;
    app.bar_items = vec![BarItem::CodexQuota5h];
    let start = jiff::Timestamp::from_second(1_800_014_400).unwrap();
    let local = |at: jiff::Timestamp, offset| {
        at.to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(offset)))
    };
    TEST_LOCAL_TIME.with(|time| time.replace(Some(local(start, 0))));
    let reset = start
        .checked_add(jiff::SignedDuration::from_hours(1))
        .unwrap();
    let mut next = app.workspace_model.snapshot().unwrap().clone();
    next.codex_quota = Some(CodexQuota {
        observed_at: start.as_second() as u64,
        state: CodexQuotaState::Fresh,
        windows: vec![QuotaWindow {
            duration_minutes: 300,
            remaining_percent: 50,
            resets_at: Some(reset.as_second() as u64),
            scope: None,
        }],
    });
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(next)));
    app.initial_scale_pending = false;
    let before = app.workspace_scene().unwrap().quotas[0].tooltip.clone();
    let tick = Instant::now();
    TEST_LOCAL_TIME.with(|time| time.replace(Some(local(start, 1))));
    assert_eq!(
        app.advance_deadlines(tick),
        tick.checked_add(Duration::from_secs(3600))
    );
    assert_ne!(app.workspace_scene().unwrap().quotas[0].tooltip, before);
    let later = start
        .checked_add(jiff::SignedDuration::from_mins(30))
        .unwrap();
    TEST_LOCAL_TIME.with(|time| time.replace(Some(local(later, 1))));
    assert_eq!(
        app.advance_deadlines(tick),
        tick.checked_add(Duration::from_secs(1800))
    );
    TEST_LOCAL_TIME.with(|time| time.replace(Some(local(reset, 1))));
    app.advance_deadlines(tick);
    assert!(
        app.workspace_scene().unwrap().quotas[0]
            .tooltip
            .contains("Has reset")
    );
    TEST_LOCAL_TIME.with(|time| time.replace(None));
}

#[test]
fn output_loss_withdraws_input_and_regain_redraws_at_the_same_size() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let on_output = Geometry {
        size: (960, 600),
        scale: 1.0,
        has_output: true,
    };
    host.apply_geometry(on_output);
    host.finish(&mut Tx::default());
    host.frames.staged.set(Some(Receipt {
        identity: host.app.presentation.candidate(Some(1)),
        target: host.identity,
        attachments: host.attachments(&host.rune_window().unwrap().layout.borrow()),
        drawn: 1 << SELECTED,
        headings: 0,
    }));
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
    assert!(host.app.presentation.has_presented_geometry());

    host.apply_geometry(Geometry {
        has_output: false,
        ..on_output
    });
    assert!(!host.app.presentation.has_presented_geometry());
    host.finish(&mut Tx::default());
    host.apply_geometry(on_output);
    assert!(
        host.finish(&mut Tx::default()),
        "output entry needs a fresh draw"
    );
    assert!(!host.app.presentation.has_presented_geometry());
}

#[test]
fn fatal_failure_withdraws_admission_and_releases_the_renderer() {
    let ended = Recorder::default();
    let mut host = busy_host({
        let ended = ended.clone();
        move || ended.push("quit")
    });
    host.app
        .presentation
        .publish(host.app.presentation.candidate(Some(1)));
    host.fail("first renderer error".into());
    host.fail("later error".into());
    host.native_event(&WindowEvent::Destroyed, || Ok(()), &mut Tx::default());
    assert_eq!(host.failure.get().as_deref(), Some("first renderer error"));
    assert!(!host.control.admitted.load(Ordering::Acquire));
    assert!(!host.app.presentation.has_presented_geometry());
    assert!(host.app.window.is_none());
    assert_eq!(host.app.quit, QuitProgress::Idle);
    assert_eq!(ended.calls(), ["quit"]);
}

const NATIVE: Geometry = Geometry {
    size: (960, 600),
    scale: 1.0,
    has_output: true,
};
const FULL: Geometry = Geometry {
    size: (1280, 800),
    ..NATIVE
};
const HALF: Geometry = Geometry {
    size: (640, 800),
    ..NATIVE
};

fn native_slot() -> SlotGeometry {
    SlotGeometry::new([0.0, 0.0, 960.0, 600.0], 1.0)
}

fn prepare(host: &mut Host) -> PresentationIdentity {
    host.prepare_workspace_frame(0.0).unwrap()
}

fn stage(host: &mut Host, identity: PresentationIdentity) {
    stage_at(host, native_slot(), identity);
}

/// Simulates an already attested draw receipt at the supplied native target.
fn stage_at(host: &mut Host, slot: SlotGeometry, identity: PresentationIdentity) {
    if host.raw.is_none()
        && host.geometry.is_some_and(|geometry| {
            geometry.has_output && root_slot(geometry.size, geometry.scale as f32) == slot
        })
        && (identity.revision.is_some() || host.app.terminal.model.current_scene().is_none())
    {
        host.frames.staged.set(Some(Receipt {
            identity,
            target: host.identity,
            attachments: host.attachments(&host.rune_window().unwrap().layout.borrow()),
            drawn: 1 << SELECTED,
            headings: 0,
        }));
    }
}

fn present(host: &mut Host, identity: PresentationIdentity) {
    present_at(host, native_slot(), identity);
}

fn present_at(host: &mut Host, slot: SlotGeometry, identity: PresentationIdentity) {
    stage_at(host, slot, identity);
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
}

#[test]
fn a_presented_frame_traces_the_places_the_response_bench_uses() {
    let (mut host, ..) = dialog_host(NATIVE);
    let mut trace = |inbox: bool, count: usize| {
        let ids: Vec<_> = (1..=count).map(|id| format!("p{id}")).collect();
        let panes: Vec<_> = ids.iter().map(String::as_str).collect();
        let mut snapshot = crate::application::tests::chrome::stack_snapshot(&[&panes, &["q1"]]);
        snapshot.tabs = vec![snapshot.tabs[0].clone(); count];
        let tabs = snapshot.tabs.iter_mut().zip(&ids);
        tabs.for_each(|(tab, id)| tab.id = id.replace('p', "t"));
        snapshot.active_tab = format!("t{count}");
        host.app.handle_workspace(snapshot_event(snapshot));
        host.app.set_attention_inbox(inbox);
        let receipt = prepare(&mut host);
        host.app.set_shortcut_viewer(!inbox);
        let ((), rows) = crate::transport::capture_bench_trace(|| present(&mut host, receipt));
        host.app.set_shortcut_viewer(false);
        let targets = rows.iter().filter(|row| row.0 == "target");
        let split = targets.map(|row| row.1.split_once(' ').unwrap());
        let (names, rects): (Vec<_>, Vec<_>) = split.unzip();
        let view = host.frames.painted.take().unwrap();
        let work = view.workspace.as_ref().unwrap();
        let tabs = work.tabs.iter().map(|tab| (tab.rect, work.tab_viewport));
        let panes = work.column_panes().flat_map(|(panes, _)| panes);
        let panes = panes.map(|pane| (pane.rect, work.header_viewport));
        let shown = tabs.chain(panes).filter_map(|(r, v)| r.intersection(v));
        let mut places: Vec<_> = shown.chain(work.controls.iter().map(|c| c.rect)).collect();
        places.extend(view.dialog.iter().map(|dialog| dialog.bounds));
        places.extend(view.dialog.iter().flat_map(|d| &d.filters).map(|f| f.rect));
        let row = |r: &SceneRect| format!("{} {} {} {}", r.left, r.top, r.width, r.height);
        assert_eq!(rects[1..], places.iter().map(row).collect::<Vec<_>>());
        names.join(" ")
    };
    let bar = "terminal tab-t1 tab-t2 pane-p1 pane-p2 pane-q1 control-NewTab control-Shortcuts control-CloseTab";
    let filters = "filter-All filter-NeedsInput filter-Error filter-Finished";
    assert_eq!(trace(true, 2), format!("{bar} dialog {filters}"));
    assert_eq!(trace(false, 2), bar);
    let names = trace(false, 40);
    assert!(!["tab-t1 ", "pane-p40"].iter().any(|n| names.contains(n)));
}

#[test]
fn skips_withdraw_only_the_input_their_reason_requires() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    host.app.window_focused = true;
    host.app.initial_scale_pending = false;
    let receipt = host.app.presentation.candidate(Some(1));
    present(&mut host, receipt);
    host.app.presentation.popup_close = Some(PopupClose::Ready);
    let copy = ClientMessage::Selection(SelectionAction::Copy);
    host.app.terminal.deferred_selection.push_back(copy.clone());

    for outcome in [FrameOutcome::Unchanged, FrameOutcome::Skipped] {
        stage(&mut host, receipt);
        assert!(!host.frames.report(outcome, Some(FrameSkip::Timeout)));
        assert!(host.frames.staged.get().is_none());
        assert!(host.app.presentation.is_current(receipt));
        assert_eq!(host.app.terminal.deferred_selection.len(), 1);
    }
    host.app.terminal.terminal_scroll.phase_active = true;
    host.app.terminal.pending_viewport = Some(PendingViewportRequest::Scroll {
        rows: 1,
        cancelled: false,
    });
    host.app.links.unshifted = true;
    assert!(
        host.frames
            .report(FrameOutcome::Skipped, Some(FrameSkip::Covered))
    );
    host.receive_frame(&mut Tx::default());
    assert!(!host.app.presentation.has_presented_geometry());
    assert!(!host.app.workspace_key_admitted(false));
    assert!(host.app.presentation.popup_close.is_none());
    assert!(!host.app.presentation.terminal_presented);
    assert_eq!(host.app.terminal.deferred_selection.len(), 1);
    assert!(!host.app.terminal.terminal_scroll.phase_active);
    assert_eq!(
        host.app.terminal.pending_viewport,
        Some(PendingViewportRequest::Scroll {
            rows: 1,
            cancelled: true
        })
    );
    assert!(!host.app.links.unshifted);

    host.app.presentation.publish(receipt);
    host.app.presentation.popup_close = Some(PopupClose::Ready);
    assert!(host.frames.report(FrameOutcome::Skipped, None));
    assert!(
        !host
            .frames
            .report(FrameOutcome::Skipped, Some(FrameSkip::Covered))
    );
    host.receive_frame(&mut Tx::default());
    assert!(host.app.presentation.popup_close.is_none());
    assert!(!host.app.presentation.terminal_presented);
    assert!(
        host.app.terminal.deferred_selection.is_empty(),
        "the surface withdrawal wins"
    );
    let epoch = host.app.presentation.epoch;
    assert!(
        host.frames
            .report(FrameOutcome::Skipped, Some(FrameSkip::Surface))
    );
    host.receive_frame(&mut Tx::default());
    assert_eq!(
        host.app.presentation.epoch, epoch,
        "the same surface stays withdrawn"
    );
    present(&mut host, receipt);
    assert!(
        !host.app.presentation.has_presented_geometry(),
        "late old receipt"
    );
    assert!(!host.app.workspace_key_admitted(false));
    host.app.take_quit_step(Some(QuitStep::Ask));
    let fresh = host.app.presentation.candidate(Some(1));
    present(&mut host, fresh);
    assert!(host.app.presentation.is_current(fresh));
    assert!(
        !host
            .app
            .close_prompt
            .as_ref()
            .unwrap()
            .accepts_enter(Instant::now(), 0)
    );
    host.app.presentation.unpublish();
    assert!(host.app.workspace_key_admitted(false));
    host.rune_window().unwrap().output.set(false);
    assert!(!host.app.workspace_key_admitted(false));
    host.rune_window().unwrap().output.set(true);
    assert!(host.app.workspace_key_admitted(false));
    host.withdraw_surface(false);
    assert!(!host.app.workspace_key_admitted(false));
}

#[test]
fn resize_and_occlusion_supersede_queued_frames_and_moved_slots_never_admit() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let initial = host.app.presentation.candidate(Some(1));
    stage(&mut host, initial);
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.apply_geometry(Geometry {
        size: (800, 600),
        ..NATIVE
    });
    host.receive_frame(&mut Tx::default());
    assert!(!host.app.presentation.has_presented_geometry());
    let changed = host.app.presentation.candidate(Some(2));
    stage(&mut host, changed);
    assert!(
        host.frames.staged.get().is_none(),
        "a provisional slot is too wide"
    );

    host.apply_geometry(NATIVE);
    let current = host.app.presentation.candidate(Some(2));
    stage(&mut host, current);
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    on_visibility(&mut host, false, &mut Tx::default());
    host.receive_frame(&mut Tx::default());
    assert!(!host.app.presentation.has_presented_geometry());
    on_visibility(&mut host, true, &mut Tx::default());
    let current = host.app.presentation.candidate(Some(2));
    present(&mut host, current);
    assert!(host.app.presentation.is_current(current));

    let mismatch = || Some("p1 expected viewport [0, 0, 960, 600], drew [0, 0, 800, 600]".into());
    assert!(host.observe_mismatch(SELECTED, mismatch()));
    assert!(!host.observe_mismatch(SELECTED, mismatch()));
    assert!(!host.observe_mismatch(SELECTED, mismatch()));
    assert!(!host.failed);
    host.observe_mismatch(SELECTED, None);
    assert!(host.observe_mismatch(SELECTED, mismatch()));
}

/// A canonical Orbit peer with the Rune host's wake lane.
struct Peer {
    orbit: OrbitPeer,
    wakes: mpsc::Receiver<()>,
}

impl Peer {
    fn new(host: &mut Host, name: &str) -> Self {
        let orbit = OrbitPeer::new(name);
        let (wake, wakes) = mpsc::sync_channel(1);
        host.app.transport_wake = Arc::new(move || {
            let _ = wake.try_send(());
        });
        host.app.start_orbit(orbit.socket.clone());
        Self { orbit, wakes }
    }

    fn send(
        &self,
        mut stream: &UnixStream,
        host: &mut Host,
        messages: impl IntoIterator<Item = ServerMessage>,
        settled: impl Fn(&Host) -> bool,
    ) {
        for message in messages {
            stream
                .write_all(&session::encode_server_message(&message).unwrap())
                .unwrap();
        }
        let deadline = Instant::now() + PEER_TIMEOUT;
        while !settled(host) {
            self.wakes
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            host.user_event(UserEvent::Transport, &mut Tx::default());
        }
    }
}

fn grid_at(host: &Host, geometry: Geometry) -> SurfaceSize {
    let metrics = host
        .app
        .window
        .as_ref()
        .unwrap()
        .renderer
        .metrics_at_scale(geometry.scale);
    surface_size(PhysicalSize::new(geometry.size.0, geometry.size.1), metrics).unwrap()
}

fn grid_fixture(step: usize, size: SurfaceSize) -> Vec<ServerMessage> {
    let mut messages = fixture_messages(step);
    if let Some(ServerMessage::Frame(frame)) = messages.last_mut() {
        let (cols, rows) = (size.cols, size.rows);
        let blank = frame.rows.last().unwrap().cells.last().unwrap().clone();
        for row in &mut frame.rows {
            row.cells.resize(usize::from(cols), blank.clone());
        }
        let blank_row = frame.rows.last().unwrap().clone();
        frame.rows.resize(usize::from(rows), blank_row);
        frame.dimensions = orbit_protocol::Dimensions { cols, rows };
    }
    messages
}

#[test]
fn slot_scene_receipts_follow_submitted_slots_and_keep_pre_resize_dimensions() {
    let attached = || {
        let mut model = SessionModel::new();
        for message in fixture_messages(0) {
            model.apply(message).unwrap();
        }
        model
    };
    let terminal = attached();
    let peer = attached();
    let peer_mark = layout::FIRST_PEER;
    let slot = |mark, column| layout::Slot {
        mark,
        pane: String::new(),
        column,
        viewport: SceneRect {
            width: 1.0,
            height: 1.0,
            ..SceneRect::default()
        },
        clip: None,
        card: None,
    };
    let layout = Layout {
        slots: vec![slot(SELECTED, None), slot(peer_mark, Some(2))],
        ..Layout::default()
    };
    let mut models = [None; PARTS];
    models[SELECTED as usize] = Some(&terminal);
    let selected = 1 << SELECTED;
    let both = selected | (1 << peer_mark);
    let primary = format!("terminal {} 1 80 24", terminal.image_attachment().unwrap());
    assert_eq!(
        slot_scenes(&layout, models, both),
        [primary.clone(), "column-2 none".into()]
    );
    models[peer_mark as usize] = Some(&peer);
    assert_eq!(
        slot_scenes(&layout, models, selected),
        [primary.clone(), "column-2 none".into()]
    );
    assert_eq!(
        slot_scenes(&layout, models, both),
        [
            primary,
            format!("column-2 {} 1 80 24", peer.image_attachment().unwrap())
        ]
    );
    let frames = FrameHandoff {
        slot_scenes: Some(RefCell::new(slot_scenes(&layout, models, both))),
        ..FrameHandoff::default()
    };
    frames.discard();
    assert!(frames.slot_scenes.unwrap().into_inner().is_empty());
}

fn attach_fixture(peer: &Peer, stream: &UnixStream, host: &mut Host, geometry: Geometry) {
    let frames = grid_fixture(0, grid_at(host, geometry));
    peer.send(stream, host, frames, |host| {
        host.app.terminal.model.scene().is_some()
    });
}

fn selection_begin(frame_revision: u64) -> ClientMessage {
    ClientMessage::Selection(SelectionAction::Begin {
        frame_revision,
        position: session::SelectionPosition { x: 0.0, y: 0.0 },
        time_ns: 0,
        modifiers: session::Modifiers::empty(),
    })
}

#[test]
fn an_idle_drawn_receipt_flushes_the_new_revision_without_requesting_a_redraw() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let peer = Peer::new(&mut host, "receipt");
    let private_root = peer.orbit.socket.parent().unwrap();
    assert_ne!(private_root, std::env::temp_dir());
    assert_eq!(
        private_root.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    let candidate = prepare(&mut host);
    host.finish(&mut Tx::default());
    host.app
        .terminal
        .deferred_selection
        .push_back(selection_begin(0));
    stage(&mut host, candidate);
    assert!(
        !host.app.presentation.has_presented_geometry(),
        "encoding is too early"
    );
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    assert!(
        !host.receive_frame(&mut Tx::default()),
        "quiet receipt update"
    );
    assert!(host.app.presentation.is_current(candidate));
    assert!(host.app.terminal.deferred_selection.is_empty());
    let deadline = Instant::now() + PEER_TIMEOUT;
    loop {
        let message = OrbitPeer::read(&stream);
        if let ClientMessage::Selection(_) = message {
            assert_eq!(message, selection_begin(1));
            break;
        }
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn another_withdrawal_discards_intervening_selection_without_sending_another_cancel() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let peer = Peer::new(&mut host, "withdraw");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    let candidate = prepare(&mut host);
    present(&mut host, candidate);
    host.app.terminal.selection_gate.finish_sent();
    assert!(host.raw_geometry(Some((800, 600)), None));
    assert!(
        !host.app.presentation.has_presented_geometry(),
        "a raw resize withdraws before the idle report"
    );

    for withdraw in [
        (|host: &mut Host| {
            host.apply_geometry(Geometry {
                size: (800, 600),
                ..NATIVE
            })
        }) as fn(&mut Host),
        |host| assert!(host.raw_geometry(Some((960, 600)), None)),
        // Back at the applied size before any frame: input queued meanwhile is still stale.
        |host| assert!(host.raw_geometry(Some((800, 600)), None)),
        |host| on_visibility(host, false, &mut Tx::default()),
        |host| {
            assert!(
                host.frames
                    .report(FrameOutcome::Skipped, Some(FrameSkip::Surface))
            );
            host.receive_frame(&mut Tx::default());
        },
    ] {
        host.app.send_or_defer_selection(selection_begin(1), false);
        assert!(host.app.input.is_selecting());
        withdraw(&mut host);
        assert!(host.app.terminal.deferred_selection.is_empty());
        assert!(!host.app.input.is_selecting());
    }
    on_visibility(&mut host, true, &mut Tx::default());
    host.apply_geometry(NATIVE);
    host.app.terminal.selection_gate = SelectionGate::Ready;
    let fresh = prepare(&mut host);
    present(&mut host, fresh);
    assert!(host.app.send(ClientMessage::ReturnToLive));
    let mut selections = Vec::new();
    let deadline = Instant::now() + PEER_TIMEOUT;
    loop {
        match OrbitPeer::read(&stream) {
            ClientMessage::Selection(selection) => selections.push(selection),
            ClientMessage::ReturnToLive => break,
            _ => {}
        }
        assert!(Instant::now() < deadline);
    }
    assert_eq!(selections, [SelectionAction::Cancel]);
}

/// The resize and coordinate actions the peer reads up to a `ReturnToLive` marker.
fn actions_until_marker(host: &mut Host, stream: &UnixStream) -> Vec<ClientMessage> {
    assert!(host.app.send(ClientMessage::ReturnToLive));
    let mut actions = Vec::new();
    loop {
        match OrbitPeer::read(stream) {
            ClientMessage::ReturnToLive => return actions,
            message @ (ClientMessage::Resize(_)
            | ClientMessage::PreviewVertical { .. }
            | ClientMessage::ScrollVertical { .. }
            | ClientMessage::Mouse(_)
            | ClientMessage::Paste(_)
            | ClientMessage::Selection(_)) => actions.push(message),
            _ => {}
        }
    }
}

#[test]
fn native_input_keeps_touch_and_cancelled_wheel_phases() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let peer = Peer::new(&mut host, "native-phases");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    let candidate = prepare(&mut host);
    present(&mut host, candidate);
    actions_until_marker(&mut host, &stream);
    let mut tx = Tx::default();
    assert!(host.native_event(
        &WindowEvent::ModifiersChanged(ModifiersState::SHIFT.into()),
        || Ok(()),
        &mut tx
    ));
    assert_eq!(host.app.input.modifiers(), session::Modifiers::SHIFT);
    assert!(host.native_event(
        &WindowEvent::Touch(Touch {
            device_id: DeviceId::dummy(),
            phase: TouchPhase::Cancelled,
            location: PhysicalPosition::new(4.0, 4.0),
            force: None,
            id: 1,
        }),
        || Ok(()),
        &mut tx,
    ));
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
        assert!(host.native_event(
            &WindowEvent::MouseWheel {
                device_id: DeviceId::dummy(),
                delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 90.0)),
                phase,
            },
            || Ok(()),
            &mut tx,
        ));
        assert_eq!(
            host.app.terminal.terminal_scroll.phase_active,
            phase == TouchPhase::Started
        );
        assert_eq!(host.app.terminal.terminal_scroll.velocity, 0.0);
    }
    assert!(matches!(
        actions_until_marker(&mut host, &stream).as_slice(),
        [ClientMessage::PreviewVertical {
            frame_revision: 1,
            ..
        }]
    ));
    assert!(!host.native_event(&WindowEvent::Focused(false), || Ok(()), &mut tx));
}

#[test]
fn ime_caret_uses_logical_points_and_enables_with_a_hidden_cursor() {
    let window = RuneWindow::default();
    let area = (
        PhysicalPosition::new(60.0, 42.0),
        PhysicalSize::new(20.0, 26.0),
    );
    window.sync_ime(true, Some(area));
    assert_eq!(
        ime_rect(window.ime_area.get().unwrap(), 2.0),
        [30.0, 21.0, 10.0, 13.0]
    );
    window.sync_ime(true, None);
    assert!(window.ime_area.get().is_some());
    window.sync_ime(false, Some(area));
    assert!(window.ime_area.get().is_none());
}

/// Every order of four events against a model of the native text input. Rune switches it as it
/// draws a frame or gets focus, winit queues that, and earlier text can arrive while it is off.
/// x: another terminal, a: attach, b: blur or focus, d: frame, c: covered frame, t: text,
/// u: a view built but not drawn, l: another seat leaves. Only in rows, p: a preedit that is never
/// committed, i: a commit with no preedit before it, r: the same terminal again. A frame's receipt
/// comes with the next event, before its input, as `Host::begin` takes it.
/// AppKit instead sends `Enabled` with the first marked text, even while the input is off.
/// In a row with - the last text is refused. In any other a composition starts and is delivered.
fn no_stale_text(mac: bool, rows: &str, events: &str, tail: &str) {
    use winit::event::Ime;

    let mut host = host(&["--workspace", "eon.sock"], "stdin-ready-focus-v2", || {});
    host.app.initial_scale_pending = false;
    host.apply_geometry(NATIVE);
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    // One pane ID throughout, so only the endpoint, never the layout, tells terminals apart.
    let mut snapshot = crate::application::tests::chrome::stack_snapshot(&[&["p0"]]);
    let (mut changes, mut receivers) = (0, Vec::new());
    // Rune keeps its last view until Venus asks for a new one: here, the change that a view
    // with a caret was built after.
    let (mut redraw, mut built, covered) = (true, None, Some(FrameSkip::Covered));
    // The change whose view last turned the text input on, and switches Venus has yet to hear
    // of. AppKit has marked text from the first text until the input goes off.
    let (mut on, mut owner, mut marked, mut switches) = (false, 0, false, Vec::new());
    let mut run = |events: &str| {
        let (mut sent, mut composing) = (false, false);
        for (last, event) in format!("t{events}").chars().zip(events.chars()) {
            redraw |= rt.state.receive_frame(&mut Tx::default());
            // winit delivers switches before text, but after a receipt or a focus turn's frame.
            if !"xc".contains(event) && (last != 'b' || event != 'd') {
                for switch in switches.drain(..) {
                    rt.state.window_event(WindowEvent::Ime(switch));
                }
                if !on && !mac || "tpi".contains(event) {
                    if event != 'i' {
                        if mac && !std::mem::replace(&mut marked, true) {
                            rt.state.window_event(WindowEvent::Ime(Ime::Enabled));
                        }
                        let preedit = Ime::Preedit("x".into(), None);
                        rt.state.window_event(WindowEvent::Ime(preedit));
                        composing = !rt.state.app.input.preedit().is_empty();
                        assert!(owner == changes || !composing, "{events}");
                    }
                    if event != 'p' {
                        let commit = Ime::Commit("x".into());
                        rt.state.window_event(WindowEvent::Ime(commit));
                    }
                }
            }
            // Pointer input uses the published frame, so it goes when the draw mark does.
            let drawn = rt.state.rune_window().unwrap().drawn.get();
            assert!(drawn != 0 || !rt.state.app.presentation.has_presented_geometry());
            if "du".contains(event)
                && std::mem::take(&mut redraw) | rt.state.finish(&mut Tx::default())
            {
                rt.invalidate();
                rt.frame(0.0);
                built = rt.ime_area.map(|_| changes);
            }
            let host = &mut rt.state;
            let mut want = on.then_some(owner);
            match event {
                'x' => {
                    changes += 1;
                    snapshot.tabs[0].columns[0].panes[0].endpoint = format!("{changes}").into();
                    receivers.push((changes, Transport::capture_next()));
                    let answer = Response::Snapshot(snapshot.clone());
                    host.app.handle_workspace(WorkspaceEvent::Response(answer));
                }
                'r' => {
                    receivers.push((changes, Transport::capture_next()));
                    let endpoint = host.app.terminal.active_endpoint.clone();
                    host.app.set_orbit_attachment(endpoint, true);
                }
                'a' if !host.app.terminal.model.is_attached() => host
                    .app
                    .handle_transport(TransportEvent::Server(ServerMessage::Attached)),
                'b' => {
                    host.window_event(WindowEvent::Focused(!host.app.window_focused));
                    want = built.filter(|_| host.app.window_focused);
                }
                'd' => {
                    want = built.filter(|_| host.app.window_focused);
                    if host.app.terminal.model.is_attached() {
                        let identity = host.app.presentation.candidate(None);
                        stage(host, identity);
                        host.frames.report(FrameOutcome::Drawn, None);
                    }
                }
                'l' => host.window_event(WindowEvent::Ime(Ime::Disabled)),
                'c' => _ = host.frames.report(FrameOutcome::Skipped, covered),
                _ => {}
            }
            if want.is_some() != on {
                if !mac || on && std::mem::take(&mut marked) {
                    switches.push([Ime::Enabled, Ime::Disabled][usize::from(on)].clone());
                }
                (on, owner) = (!on, want.unwrap_or(owner));
            }
            sent = false;
            receivers.retain(|(terminal, receiver)| {
                let messages: Vec<_> = receiver.try_iter().collect();
                if messages.iter().any(|m| matches!(m, ClientMessage::Key(_))) {
                    assert_eq!((*terminal, owner), (changes, changes), "{events}");
                    sent = true;
                }
                *terminal + 1 >= changes
            });
        }
        (sent, composing)
    };
    run("xb");
    for row in rows.split(' ') {
        assert_eq!(run(tail), (true, true), "before {row}");
        let arrives = !row.starts_with('-');
        assert_eq!(run(row), (arrives, arrives), "{row}");
    }
    for order in 0..events.len().pow(4) {
        let event = |step| events.as_bytes()[order / events.len().pow(step) % events.len()];
        let events: String = (0..4).map(|step| char::from(event(step))).collect();
        run(&events);
        let refocus = ["", "b"][events.matches('b').count() % 2];
        let tail = format!("{refocus}{tail}");
        assert_eq!(run(&tail), (true, true), "after {events}");
    }
}

#[test]
fn no_stale_input_method_text_follows_a_change_of_terminal_and_input_always_returns() {
    let rows = "-xat -xaddxat -bxabdt -xadut xadddt xaddcddddt lt xaddlt rat";
    no_stale_text(false, rows, "xabdctu", "adddddt");
}

/// AppKit may need one refused text, and the off and on that follow it, before text returns.
#[test]
fn no_stale_input_method_text_follows_a_change_of_terminal_with_appkit() {
    let rows = "-xat -xaddxat -xadtdt xadddt xadtdtddt xadpdpddt xadpdiddt rat";
    no_stale_text(true, rows, "xabdct", "adddddtddt");
}

#[test]
fn paste_requires_current_focus_attachment_and_device() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    on_focus(&mut host, true, &mut Tx::default());
    let peer = Peer::new(&mut host, "paste-admission");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    actions_until_marker(&mut host, &stream);
    let arm = |host: &mut Host| assert!(host.app.begin_paste());
    let finish = |host: &mut Host, text: &str| {
        host.user_event(
            UserEvent::PasteRead(paste_result(Outcome::Text(text.into()))),
            &mut Tx::default(),
        )
    };
    arm(&mut host);
    host.app.paste_clipboard();
    assert!(host.app.status().contains("already pending"));
    on_focus(&mut host, false, &mut Tx::default());
    on_focus(&mut host, true, &mut Tx::default());
    assert!(host.app.reading_paste);
    finish(&mut host, "old focus");
    arm(&mut host);
    host.app.attachments += 2;
    finish(&mut host, "old selection");
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    arm(&mut host);
    finish(&mut host, "current");
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::Paste(b"current".to_vec())]
    );

    for text in [String::new(), "x".repeat(session::MAX_PASTE_BYTES + 1)] {
        arm(&mut host);
        finish(&mut host, &text);
        assert!(host.app.terminal.model.notice().is_some());
    }
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    // Reaching the native paste path would report the overlapping read.
    arm(&mut host);
    let prior = host.app.terminal.model.notice().map(str::to_owned);
    let window = host.app.window.as_ref().unwrap();
    window.renderer.lose_device_for_test();
    host.app.paste_clipboard();
    assert_eq!(host.app.terminal.model.notice(), prior.as_deref());
}

#[test]
fn clipboard_read_outcomes_map_to_bounded_paste_results() {
    let payload = "first\n界\0second";
    assert_eq!(
        paste_result(Outcome::Text(payload.into())),
        Ok(ClientMessage::Paste(payload.as_bytes().to_vec()))
    );
    for (outcome, error) in [
        (
            Outcome::Empty,
            "The native clipboard contains no text".to_owned(),
        ),
        (
            Outcome::NonText,
            "The native clipboard contains no text".to_owned(),
        ),
        (
            Outcome::TooLarge,
            format!(
                "Native clipboard text exceeds the {} byte paste limit",
                session::MAX_PASTE_BYTES
            ),
        ),
        (
            Outcome::InvalidUtf8,
            "stream did not contain valid UTF-8".to_owned(),
        ),
        (
            Outcome::Unavailable,
            "Native clipboard text is unavailable".to_owned(),
        ),
    ] {
        assert_eq!(paste_result(outcome), Err(error));
    }
}

#[test]
fn a_clipboard_completion_follows_the_originating_column() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.app
        .terminal
        .model
        .apply(ServerMessage::Attached)
        .unwrap();
    let attachment = host.app.terminal.model.image_attachment().unwrap();
    let column = std::mem::replace(&mut host.app.terminal, TerminalView::new(None));
    host.app.column_views.push(column);
    clipboard_written(&mut host.app, attachment, NativeClipboard::Both, false);
    assert!(host.app.terminal.model.notice().is_none());
    assert!(
        host.app.column_views[0]
            .model
            .notice()
            .unwrap()
            .contains("could not write")
    );
}

fn wheel(host: &mut Host) {
    host.window_event(WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, 1.0),
        phase: TouchPhase::Moved,
    });
}

fn move_to_terminal(host: &mut Host) {
    host.window_event(WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(120.0, 300.0),
    });
}

fn left(host: &mut Host, state: ElementState) {
    host.window_event(WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button: MouseButton::Left,
    });
}

fn dialog_runtime() -> (rune::Runtime<Host>, wgpu::Device, wgpu::Queue) {
    let (host, device, queue) = dialog_host(FULL);
    (dialog_test_runtime(host, FULL.size), device, queue)
}

fn dialog_host(geometry: Geometry) -> (Host, wgpu::Device, wgpu::Queue) {
    let mut host = busy_host(|| panic!("dialog probe must keep preview alive"));
    let (device, queue) = wgpu::Device::noop(&Default::default());
    let (fonts, font) = dialog::test_font();
    let size = geometry.size;
    let mut renderer = Renderer::hosted(
        device.clone(),
        queue.clone(),
        rune::render::OFFSCREEN_FORMAT_LINEAR,
        size,
        geometry.scale,
        fonts,
    )
    .unwrap();
    renderer.enable_workspace_slots(None);
    host.app.window.as_mut().unwrap().renderer = renderer;
    host.rune_window().unwrap().dialog_font.replace(Some(font));
    host.apply_geometry(geometry);
    (host, device, queue)
}

fn dialog_test_runtime(host: Host, size: (u32, u32)) -> rune::Runtime<Host> {
    let mut rt = rune::Runtime::new(
        host,
        view,
        (size.0 as f32, size.1 as f32),
        rune::Env::new(true, 1.0),
    );
    rt.set_srgb_blend(false);
    rt.track_marks = true;
    rt.window_focus(true);
    rt
}

fn encode_dialog(
    rt: &mut rune::Runtime<Host>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    refuse: bool,
) {
    let size = rt.state.geometry.unwrap().size;
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let mut ui = rune::render::Renderer::new(device, format);
    ui.set_srgb_blend(false);
    let target = rune::render::Offscreen::with_format(device, size.0, size.1, format);
    let mut compositor = HostCompositor::new(&rt.state.frames);
    rt.state.finish(&mut Tx::default());
    rt.invalidate();
    rt.frame(0.0);
    offscreen_frame(
        (device, queue),
        &mut ui,
        rt,
        (size, &target),
        (0.0, false),
        |frame| {
            frame.rt.state.identity = Some((frame.device_key(), format));
            compositor.render(frame);
            if refuse {
                assert!(frame.rt.state.frames.dialog_staged.get().is_some());
                assert!(frame.rt.marks.pop().is_some());
                compositor.render(frame);
            }
        },
    );
}

fn complete_dialog(host: &mut Host) {
    host.frames.report(FrameOutcome::Drawn, None);
    host.complete_frame();
}

fn dialog_enter(app: &mut Application) {
    for state in [ElementState::Pressed, ElementState::Released] {
        assert!(app.handle_shortcut_key(&ShortcutKey {
            physical_key: PhysicalKey::Code(KeyCode::Enter),
            state,
            repeat: false,
        }));
    }
}

pub(in crate::application) fn peer_quit_after_first_present(action: WindowMenuAction) {
    let (mut rt, device, queue) = dialog_runtime();
    let generation = "g1-11111111111111111111111111111111";
    let peer = set_menu_peer(&mut rt.state, generation, 1);
    assert_eq!(peer, action);
    let body = "#!/bin/sh\nprintf '%s\\n' \"$*\" >&2\nexit 1\n";
    let executable = script("peer-quit", body);
    rt.state.app.new_window_executable = Some(WindowCommand::new(executable.0.clone(), []));
    let (send, receive) = mpsc::channel();
    rt.state.app.events = EventSink(Arc::new(move |event| send.send(event).is_ok()));
    rt.state.app.set_window_menu(true);
    encode_dialog(&mut rt, &device, &queue, false);
    complete_dialog(&mut rt.state);
    rt.state.app.activate_window_action(peer);
    for (index, valid) in [false, true, false, true].into_iter().enumerate() {
        let mut font = rt.state.rune_window().unwrap().dialog_font.borrow_mut();
        font.as_mut().unwrap().reject_face_for_test();
        drop(font);
        rt.state.finish(&mut Tx::default());
        encode_dialog(&mut rt, &device, &queue, false);
        assert_eq!(rt.state.frames.dialog_staged.get().is_some(), valid);
        complete_dialog(&mut rt.state);
        if !valid {
            dialog_enter(&mut rt.state.app);
            let prompt_open = rt.state.app.close_prompt.is_some();
            assert!(prompt_open, "early peer Quit at {index}");
            assert!(receive.try_recv().is_err());
        }
    }
    dialog_enter(&mut rt.state.app);
    assert!(rt.state.app.close_prompt.is_none());
    let event = receive.recv_timeout(PEER_TIMEOUT).unwrap();
    let expected = format!("window stop w-12345678 --generation {generation} --json");
    assert!(
        matches!(&event, UserEvent::WindowCommandFailed(detail) if detail.ends_with(&expected)),
        "{event:?}"
    );
    rt.state.user_event(event, &mut Tx::default());
    assert!(rt.state.app.terminal.model.notice().is_some());
    rt.state.app.set_window_menu(true);
    assert!(rt.state.app.window_menu.open);
}

#[test]
fn rune_close_receipt_admits_only_the_drawn_prompt() {
    use accesskit::{Action::Click, Role::AlertDialog};
    let (mut rt, device, queue) = dialog_runtime();
    let mut scope = super::super::tests::chrome::close_scope("p1");
    scope.terminals.resize(257, scope.terminals[0].clone());
    let mut snapshot = busy_window_snapshot(b"p1.sock".to_vec());
    let busy = snapshot.busy.as_mut().unwrap();
    busy.terminals.resize(32, busy.terminals[0].clone());
    busy.omitted = 1;
    rt.state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
    let tab = "t1".to_string();
    for (target, kind) in [
        (
            PromptTarget::CloseTab {
                tab: tab.clone(),
                action: WorkspaceAction::Workspace(CommonAction::CloseTab { tab }),
            },
            DialogKindTag::CloseLastTab,
        ),
        (PromptTarget::QuitWindow, DialogKindTag::QuitWindow),
        (
            PromptTarget::CloseColumn {
                scope,
                changed: true,
            },
            DialogKindTag::CloseStack,
        ),
    ] {
        rt.state
            .app
            .change_dialog(|app| app.close_prompt = Some(ClosePrompt::new(target)));
        assert!(rt.state.rune_window().unwrap().ime_area.get().is_none());
        encode_dialog(&mut rt, &device, &queue, false);
        let receipt = rt.state.frames.dialog_staged.get().unwrap();
        assert_eq!(receipt.kind, kind);
        let tree = rt.accessibility_tree();
        let mut nodes = tree.nodes.iter();
        assert!(nodes.clone().any(|(_, node)| node.role() == AlertDialog));
        assert!(!nodes.any(|(_, node)| node.supports_action(Click)));
        for (outcome, skip, tag) in [
            (FrameOutcome::Unchanged, None, kind),
            (FrameOutcome::Skipped, Some(FrameSkip::Timeout), kind),
            (FrameOutcome::Drawn, None, DialogKindTag::WindowMenu),
            (FrameOutcome::Drawn, None, kind),
            (FrameOutcome::Skipped, Some(FrameSkip::Timeout), kind),
            (FrameOutcome::Unchanged, None, kind),
        ] {
            let host = &mut rt.state;
            let before = host.app.close_prompt.as_ref().unwrap().shown;
            host.frames.dialog_staged.set(Some(DialogReceipt {
                kind: tag,
                ..receipt
            }));
            host.frames.report(outcome, skip);
            host.complete_frame();
            let after = host.app.close_prompt.as_ref().unwrap().shown;
            let drawn = outcome == FrameOutcome::Drawn && tag == kind;
            assert_eq!(after.is_some(), before.is_some() || drawn);
            if before.is_some() {
                assert_eq!(before, after);
                assert!(host.app.presented_rune_dialog(kind).is_some());
            } else if after.is_none() || kind == DialogKindTag::CloseStack {
                dialog_enter(&mut host.app);
                assert!(host.app.close_prompt.is_some());
            }
        }
        let host = &mut rt.state;
        let shown = host.app.close_prompt.as_ref().unwrap().shown.unwrap();
        if kind == DialogKindTag::CloseStack {
            let due = shown.at + CONFIRM_DELAY;
            for turn in 0..=2 {
                host.app.turns = shown.turn.wrapping_add(turn);
                let prompt = host.app.close_prompt.as_ref().unwrap();
                assert!(!prompt.accepts_enter(due - Duration::from_millis(1), host.app.turns));
                assert_eq!(prompt.accepts_enter(due, host.app.turns), turn == 2);
                assert_eq!(host.app.pending_deadline(), (turn < 2).then_some(due));
            }
        }
        escape(&mut host.app);
    }
}

fn set_menu_peer(host: &mut Host, generation: &str, count: usize) -> WindowMenuAction {
    let mut snapshot = host.app.workspace_model.snapshot().unwrap().clone();
    let running = snapshot.running.as_mut().unwrap();
    let mut peer = running.this.clone();
    peer.window = Some("w-12345678".into());
    peer.generation = generation.into();
    let action = WindowMenuAction::peer(&peer);
    let mut peers = vec![peer.clone()];
    peers.extend(
        (1..count).map(|i| eon_workspace_protocol::v52::WindowEntry {
            window: Some(format!("w-{i:08x}")),
            generation: format!("g1-{i:032x}"),
            ..peer.clone()
        }),
    );
    running.others = Some(peers);
    running.omitted = u16::from(count > 1);
    snapshot.entries = vec![eon_workspace_protocol::v52::PopupEntry {
        id: "commands".into(),
        label: "Commands".into(),
        shortcut: eon_workspace_protocol::v52::PopupKey::Unbound,
    }];
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
    action
}

#[test]
fn rune_menu_keeps_pointer_and_accessible_actions_on_the_drawn_identity() {
    use accesskit::{Action, Role};
    let (mut rt, device, queue) = dialog_runtime();
    let peer = set_menu_peer(&mut rt.state, "g1-11111111111111111111111111111111", 32);
    let key = dialog::menu_action_key(&peer);
    rt.state.app.set_window_menu(true);
    encode_dialog(&mut rt, &device, &queue, false);
    let tree = rt.accessibility_tree();
    for key in [key.as_str(), "window-menu-updates"] {
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.author_id() == Some(key)
                && node.role() == Role::Button
                && node.supports_action(Action::Click)
        }));
    }
    let check_focus = |rt: &rune::Runtime<Host>, key: &str, action: &WindowMenuAction| {
        let tree = rt.accessibility_tree();
        let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(focused.1.author_id(), Some(key));
        assert_eq!(rt.state.app.window_menu.highlighted.as_ref(), Some(action));
    };
    for action in [Action::Click, Action::Focus] {
        assert!(rt.accessibility_action(&key, action, None));
        rt.frame(0.0);
        assert!(rt.state.app.window_menu.open);
    }
    check_focus(&rt, "window-menu-detach", &WindowMenuAction::Detach);
    complete_dialog(&mut rt.state);
    assert!(rt.accessibility_action(&key, Action::Focus, None));
    rt.frame(0.0);
    check_focus(&rt, &key, &peer);
    assert!(rt.accessibility_action("window-menu-quit", Action::Focus, None));
    rt.update(|host, tx| on_visibility(host, false, tx));
    rt.frame(0.0);
    check_focus(&rt, &key, &peer);
    rt.update(|host, tx| on_visibility(host, true, tx));
    encode_dialog(&mut rt, &device, &queue, false);
    complete_dialog(&mut rt.state);
    let generation = |host: &Host| {
        host.app
            .presented_rune_dialog(DialogKindTag::WindowMenu)
            .unwrap()
            .generation
    };
    let before = generation(&rt.state);
    let dialog = rt.state.app.dialog_scene().unwrap();
    let point = |action| {
        let r = dialog
            .menu_rows()
            .find(|row| row.menu_action.as_ref() == Some(action))
            .unwrap()
            .rect;
        PhysicalPosition::new(f64::from(r.left + 1.0), f64::from(r.top + 1.0))
    };
    DIALOG_BUILDS.with(|calls| calls.set(0));
    dialog::VIEW_BUILDS.set(0);
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(dialog::VIEW_BUILDS.get(), 0);
    let hover = WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: point(&WindowMenuAction::Quit),
    };
    rt.update(|host, tx| assert!(host.native_event(&hover, || Ok(()), tx)));
    rt.frame(0.0);
    assert_eq!(dialog::VIEW_BUILDS.get(), 1);
    check_focus(&rt, "window-menu-quit", &WindowMenuAction::Quit);
    assert_eq!(DIALOG_BUILDS.with(Cell::get), 0);
    assert_eq!(generation(&rt.state), before);
    rt.state.app.cursor = point(&peer);
    left(&mut rt.state, ElementState::Pressed);
    encode_dialog(&mut rt, &device, &queue, false);
    complete_dialog(&mut rt.state);
    assert_eq!(rt.state.app.window_menu.pressed.as_ref(), Some(&peer));
    assert!(rt.accessibility_action(&key, Action::Click, None));
    let replacement = set_menu_peer(&mut rt.state, "g1-22222222222222222222222222222222", 32);
    rt.frame(0.0);
    encode_dialog(&mut rt, &device, &queue, false);
    complete_dialog(&mut rt.state);
    left(&mut rt.state, ElementState::Released);
    assert!(rt.state.app.window_menu.open);
    assert!(!rt.accessibility_action(&key, Action::Click, None));
    assert!(rt.accessibility_action(&dialog::menu_action_key(&replacement), Action::Click, None));
    rt.frame(0.0);
    assert!(matches!(
        &rt.state.app.close_prompt.as_ref().unwrap().target,
        PromptTarget::QuitOtherWindow(action) if *action == replacement
    ));
    escape(&mut rt.state.app);
    rt.state.app.set_window_menu(true);
    let scene = rt.state.app.dialog_scene().unwrap();
    let row = scene.menu_rows().last().unwrap();
    let action = row.menu_action.as_ref().unwrap();
    let reveal = scene.menu_action_scroll(action);
    assert!(reveal > row.rect.height);
    dialog::VIEW_BUILDS.set(0);
    rt.state.app.scroll_dialog(reveal - row.rect.height / 2.0);
    encode_dialog(&mut rt, &device, &queue, false);
    assert_eq!(dialog::VIEW_BUILDS.get(), 1);
    complete_dialog(&mut rt.state);
    let key = dialog::menu_action_key(action);
    assert!(rt.accessibility_action(&key, Action::Focus, None));
    rt.frame(0.0);
    check_focus(&rt, &key, action);
    let scroll = rt.state.app.window_menu.scroll;
    assert_eq!(scroll, reveal, "AT Focus must reveal the row");
}

#[test]
fn shortcut_viewer_dismissal_requires_a_draw_even_without_a_terminal_slot() {
    let mut host = busy_host(|| panic!("dialog must keep the preview alive"));
    host.apply_geometry(FULL);
    let (_, font) = dialog::test_font();
    host.rune_window().unwrap().dialog_font.replace(Some(font));
    host.app
        .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);
    let scene = host.app.dialog.clone().unwrap();
    assert_eq!(
        scene.max_scroll, 0.0,
        "the default catalog fits at 1280×800"
    );
    DIALOG_BUILDS.with(|calls| calls.set(0));
    host.finish(&mut Tx::default());
    assert_eq!(DIALOG_BUILDS.with(|calls| calls.get()), 0);
    host.app.cursor = PhysicalPosition::new(0.0, 0.0);
    left(&mut host, ElementState::Pressed);
    left(&mut host, ElementState::Released);
    assert!(
        host.app.rune_dialog_open(),
        "prepared geometry cannot dismiss"
    );

    let generation = host.rune_window().unwrap().dialog_generation.get();
    let receipt = DialogReceipt {
        generation,
        bounds: scene.bounds,
        kind: DialogKindTag::Shortcuts,
    };
    for (outcome, skip) in [
        (FrameOutcome::Skipped, Some(FrameSkip::Timeout)),
        (FrameOutcome::Skipped, Some(FrameSkip::Covered)),
    ] {
        host.frames.dialog_staged.set(Some(receipt));
        host.frames.report(outcome, skip);
        host.receive_frame(&mut Tx::default());
        assert!(!host.app.pointer_outside_viewer());
    }
    host.frames.dialog_staged.set(Some(receipt));
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
    assert!(host.app.pointer_outside_viewer());
    assert!(!host.app.presentation.has_presented_geometry());
    left(&mut host, ElementState::Pressed);
    assert!(!host.app.rune_dialog_open());
    assert_eq!(host.app.shortcut_viewer.dismissal, Some(MouseButton::Left));
    left(&mut host, ElementState::Released);
    assert_eq!(host.app.shortcut_viewer.dismissal, None);

    let slash = |app: &mut Application, state, repeat| {
        app.handle_shortcut_key(&ShortcutKey {
            physical_key: PhysicalKey::Code(KeyCode::Slash),
            state,
            repeat,
        })
    };
    host.app.input.set_modifiers(ModifiersState::ALT);
    assert!(slash(&mut host.app, ElementState::Pressed, false));
    host.app.input.set_modifiers(ModifiersState::empty());
    assert!(slash(&mut host.app, ElementState::Pressed, true));
    assert!(slash(&mut host.app, ElementState::Released, false));
    assert_eq!(host.app.dialog.as_ref().unwrap().bounds, scene.bounds);

    let mut locked = host.app.workspace_model.snapshot().unwrap().clone();
    locked.input_locked = true;
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(locked)));
    assert!(matches!(
        host.app.dialog.as_ref().unwrap().kind(),
        DialogKind::Shortcuts { locked: true }
    ));
    escape(&mut host.app);
    host.app.input.set_modifiers(ModifiersState::ALT);
    slash(&mut host.app, ElementState::Pressed, false);
    slash(&mut host.app, ElementState::Released, false);
    assert!(!host.app.rune_dialog_open());
    host.app
        .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);
    assert!(host.app.rune_dialog_open());
    // The trace names what Rune drew, although the viewer closes before the frame completes.
    for (viewer, drew) in [(true, Some(receipt)), (true, None), (false, None)] {
        host.app.set_shortcut_viewer(viewer);
        let frame = prepare(&mut host);
        host.frames.dialog_staged.set(drew);
        host.app.set_shortcut_viewer(false);
        let show = || present_at(&mut host, root_slot(FULL.size, 1.0), frame);
        let ((), mut rows) = crate::transport::capture_bench_trace(show);
        rows.retain(|row| row.0 == "present" || row.1.starts_with("dialog "));
        assert_eq!(rows.len(), 1 + usize::from(drew.is_some()), "{rows:?}");
    }
}

#[test]
fn a_refused_dialog_splice_keeps_the_live_grid_and_captures_the_press() {
    let (mut host, device, queue) = dialog_host(NATIVE);
    let peer = Peer::new(&mut host, "dialog-splice");
    let stream = peer.orbit.accept();
    host.app.prepare_workspace();
    let metrics = host.app.window.as_ref().unwrap().renderer.metrics();
    let grid = surface_size(host.app.terminal_size().unwrap(), metrics).unwrap();
    peer.send(&stream, &mut host, grid_fixture(0, grid), |host| {
        host.app.terminal.model.current_scene().is_some()
    });
    host.app
        .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);

    let mut rt = dialog_test_runtime(host, NATIVE.size);
    dialog::VIEW_BUILDS.set(0);
    rt.frame(0.0);
    assert_eq!(dialog::VIEW_BUILDS.get(), 1);
    assert!(rt.presented("binding-0-0").is_none());
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(dialog::VIEW_BUILDS.get(), 1);
    let _link = activate_a11y(&mut rt);
    encode_dialog(&mut rt, &device, &queue, true);
    assert_eq!(dialog::VIEW_BUILDS.get(), 2);
    assert!(rt.presented("binding-0-0").is_some());
    let tree = rt.accessibility_tree();
    use accesskit::Role;
    let dialogs = tree.nodes.iter().filter(|(_, n)| n.role() == Role::Dialog);
    assert_eq!(dialogs.count(), 1);
    assert!(
        tree.nodes
            .iter()
            .any(|(id, node)| { *id == tree.focus && node.role() == accesskit::Role::Dialog })
    );
    let host = &mut rt.state;
    assert!(host.frames.dialog_staged.get().is_none());
    assert!(host.frames.staged.get().is_some());
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
    let _ = actions_until_marker(host, &stream);
    move_to_terminal(host);
    left(host, ElementState::Pressed);
    left(host, ElementState::Released);
    assert!(host.app.rune_dialog_open());
    assert!(actions_until_marker(host, &stream).is_empty());
    host.rune_window()
        .unwrap()
        .dialog_font
        .borrow_mut()
        .as_mut()
        .unwrap()
        .reject_face_for_test();
    host.finish(&mut Tx::default());
    assert!(host.rune_window().unwrap().dialog_receipt.get().is_none());
    assert!(host.app.dialog.as_ref().unwrap().groups.is_empty());
    escape(&mut host.app);
    assert!(!host.app.rune_dialog_open());
    left(host, ElementState::Pressed);
    assert!(actions_until_marker(host, &stream).iter().any(|message| {
        matches!(
            message,
            ClientMessage::Selection(SelectionAction::Begin { .. })
        )
    }));
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    assert_eq!(tree.focus, tree.tree.unwrap().root);
}

#[test]
fn an_undrawn_inbox_captures_pointer_without_activating_a_filter() {
    let mut host = busy_host(|| {});
    host.rune_window()
        .unwrap()
        .dialog_font
        .replace(Some(dialog::test_font().1));
    host.apply_geometry(NATIVE);
    host.app.set_attention_inbox(true);
    let dialog = host.app.dialog_scene().unwrap();
    let rect = dialog
        .filters
        .iter()
        .find(|chip| !chip.selected)
        .unwrap()
        .rect;
    let frame = host.app.presentation.candidate(Some(1));
    present(&mut host, frame);
    host.window_event(WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(
            f64::from(rect.left + rect.width / 2.0),
            f64::from(rect.top + rect.height / 2.0),
        ),
    });
    left(&mut host, ElementState::Pressed);
    left(&mut host, ElementState::Released);
    assert!(host.app.attention_inbox.open);
    assert_eq!(host.app.attention_inbox.filter, AttentionFilter::All);
    assert!(!host.app.input.is_selecting());

    let receipt = prepare(&mut host);
    present(&mut host, receipt);
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    let _link = activate_a11y(&mut rt);
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, node)| node.is_modal()));
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.role() == accesskit::Role::TabList)
    );
    let key = tree
        .nodes
        .iter()
        .find_map(|(_, node)| {
            node.label()?
                .starts_with(AttentionFilter::NeedsInput.label())
                .then(|| node.author_id())
                .flatten()
        })
        .unwrap();
    assert!(rt.accessibility_action(key, accesskit::Action::Focus, None));
    rt.frame(0.0);
    assert_eq!(
        rt.state.app.attention_inbox.filter,
        AttentionFilter::NeedsInput
    );
}

fn preview_rows(cols: u16, rows: Vec<orbit_protocol::Row>) -> session::PreviewOutcome {
    session::PreviewOutcome::Viewport {
        cols,
        rows,
        edge_reached: false,
    }
}

fn upward_preview(frame_revision: u64, outcome: session::PreviewOutcome) -> ServerMessage {
    ServerMessage::VerticalPreview(session::VerticalPreview {
        frame_revision,
        direction: session::VerticalDirection::Up,
        outcome,
    })
}

#[test]
fn heading_controls_refuse_a_non_srgb_target() {
    for (format, refusal) in [
        (wgpu::TextureFormat::Rgba8UnormSrgb, None),
        (
            wgpu::TextureFormat::Rgba8Unorm,
            Some("Rune draws heading controls only on an sRGB target"),
        ),
    ] {
        let mut host = host_before_window(&["orbit.sock"], "stdin-ready-focus-v2", || {});
        let (device, queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let mut fonts = FontSetup::with_directories(&host.app.fonts, None).unwrap();
        host.dialog_font = Some(fonts.rune_dialog_font().unwrap());
        host.fonts = Some(fonts);
        host.apply_geometry(FULL);
        let frames = Rc::clone(&host.frames);
        let mut compositor = HostCompositor::new(&frames);
        let size @ (width, height) = FULL.size;
        let mut rt = rune::Runtime::new(
            host,
            view,
            (width as f32, height as f32),
            Default::default(),
        );
        rt.set_srgb_blend(false);
        let target = rune::render::Offscreen::with_format(&device, width, height, format);
        let mut ui = rune::render::Renderer::new(&device, format);
        ui.set_srgb_blend(false);
        rt.frame(0.0);
        let _ = offscreen_frame(
            (&device, &queue),
            &mut ui,
            &mut rt,
            (size, &target),
            (0.0, false),
            |frame| compositor.render(frame),
        );
        assert_eq!(rt.state.failure.get().as_deref(), refusal, "{format:?}");
    }
}

#[test]
fn hosted_cursor_tail_follows_the_frame_clock() {
    let mut host = host_before_window(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let proof = std::env::var_os("EON_RUNE_PROOF_DIR").map(PathBuf::from);
    let (device, queue) = proof.as_ref().map_or_else(
        || wgpu::Device::noop(&wgpu::DeviceDescriptor::default()),
        |_| {
            let gpu = rune::render::Gpu::headless();
            eprintln!("cursor tail capture adapter: {:?}", gpu.adapter.get_info());
            (gpu.device, gpu.queue)
        },
    );
    let fonts = std::env::var_os("EON_VENUS_FONT_DIRS");
    host.fonts = Some(FontSetup::with_directories(&host.app.fonts, fonts.as_deref()).unwrap());
    host.apply_geometry(FULL);
    on_focus(&mut host, true, &mut Tx::default());
    let frames = Rc::clone(&host.frames);
    let mut compositor = HostCompositor::new(&frames);
    let size @ (width, height) = FULL.size;
    let mut rt = rune::Runtime::new(
        host,
        view,
        (width as f32, height as f32),
        rune::Env::new(true, 1.0),
    );
    rt.set_srgb_blend(false);
    rt.track_marks = true;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = rune::render::Offscreen::with_format(&device, width, height, format);
    let mut ui = rune::render::Renderer::new(&device, format);
    ui.set_srgb_blend(false);
    let mut draw = |rt: &mut rune::Runtime<Host>, dt, capture, shift_slot| {
        rt.invalidate();
        rt.frame(dt);
        if shift_slot {
            let slot = rt
                .instances
                .iter_mut()
                .find(|instance| {
                    instance.kind() == Some(rune::render::Kind::Effect)
                        && instance.border[0] == (EFFECT_BASE + SELECTED) as f32
                })
                .unwrap();
            slot.rect[0] += 1.0;
        }
        let capture = proof.as_ref().zip(capture);
        let pixels = offscreen_frame(
            (&device, &queue),
            &mut ui,
            rt,
            (size, &target),
            (dt, capture.is_some()),
            |frame| compositor.render(frame),
        );
        if let Some((out, name)) = capture {
            rune::render::write_png(&out.join(name), width, height, &pixels.unwrap()).unwrap();
        }
        let host = &mut rt.state;
        assert_eq!(host.failure.get(), None);
        if frames.report(FrameOutcome::Drawn, None) {
            host.receive_frame(&mut Tx::default());
        }
        compositor.animating()
    };
    let scheduler = HostCompositor::new(&frames);
    let mut tx = Tx::default();
    assert!(!draw(&mut rt, 0.0, None, false));
    let mut grid = grid_fixture(0, grid_at(&rt.state, FULL)).into_iter();
    let model = &mut rt.state.app.terminal.model;
    model.apply(grid.next().unwrap()).unwrap();
    let ServerMessage::Frame(mut frame) = grid.next().unwrap() else {
        unreachable!()
    };
    frame.scroll_position.history_rows = 10;
    let (cols, rows) = (frame.dimensions.cols, vec![frame.rows[0].clone()]);
    let mut jump = |host: &mut Host| {
        let cursor = frame.cursor.viewport.as_mut().unwrap();
        cursor.x = if cursor.x == 2 { 4 } else { 2 };
        frame.revision += 1;
        let model = &mut host.app.terminal.model;
        model.apply(ServerMessage::Frame(frame.clone())).unwrap();
        frame.revision
    };
    jump(&mut rt.state);
    let tick = 1.0 / 120.0;
    assert!(!draw(&mut rt, tick, None, false));
    jump(&mut rt.state);
    assert!(
        draw(&mut rt, tick, None, false),
        "a configured hosted cursor must animate after moving"
    );
    assert!(draw(&mut rt, 0.016, Some("cursor-motion.png"), false));
    poll(&mut rt.state, 0.0, &mut tx);
    assert!(!draw(&mut rt, 0.05, Some("cursor-rest.png"), false));
    // The window-level notice of GPU recovery's software fallback, at 1280×800.
    rt.state.app.software_notice = true;
    draw(&mut rt, 0.05, Some("software-fallback-1280x800.png"), false);
    rt.state.app.software_notice = false;

    for skip in [Some(FrameSkip::Covered), Some(FrameSkip::Surface), None] {
        jump(&mut rt.state);
        assert!(draw(&mut rt, tick, None, false));
        if let Some(skip) = skip {
            assert!(frames.report(FrameOutcome::Skipped, Some(skip)));
            assert!(!scheduler.animating(), "{skip:?} before any new draw");
            rt.state.receive_frame(&mut tx);
        } else {
            on_visibility(&mut rt.state, false, &mut tx);
            assert!(!scheduler.animating(), "occlusion before any new draw");
            on_visibility(&mut rt.state, true, &mut tx);
        }
        assert!(!draw(&mut rt, tick, None, false));
    }

    let frame_revision = jump(&mut rt.state);
    assert!(draw(&mut rt, tick, None, false));
    let app = &mut rt.state.app;
    let height = f64::from(app.window.as_ref().unwrap().renderer.metrics().height);
    let scroll = &mut app.terminal.terminal_scroll;
    scroll.push_pixels(height / 8.0, TouchPhase::Started, Instant::now(), height);
    let preview = upward_preview(frame_revision, preview_rows(cols, rows));
    app.terminal.model.apply(preview).unwrap();
    assert_ne!(app.terminal_scroll_offset(), 0.0);
    assert!(!draw(&mut rt, tick, None, false), "fractional scroll");
    rt.state.app.cancel_terminal_scroll();
    assert!(!draw(&mut rt, tick, None, false), "scroll ended");

    let app = &mut rt.state.app;
    let renderer = &mut app.window.as_mut().unwrap().renderer;
    renderer.suspend_cursor_animation();
    app.terminal.model = SessionModel::new();
    assert!(!draw(&mut rt, tick, None, false));
    let model = &mut rt.state.app.terminal.model;
    model.apply(ServerMessage::Attached).unwrap();
    jump(&mut rt.state);
    assert!(draw(&mut rt, tick, None, false), "healthy cursor handoff");

    assert!(
        !draw(&mut rt, tick, None, true),
        "a moved slot cannot animate"
    );
    assert_eq!(rt.state.app.presented_revision(), None);
}

#[test]
fn rune_draws_the_menu_and_admits_its_click_only_after_the_dialog_receipt() {
    let (mut rt, device, queue) = dialog_runtime();
    rt.state.app.set_window_menu(true);
    encode_dialog(&mut rt, &device, &queue, false);
    let host = &mut rt.state;
    let dialog = host.app.dialog_scene().unwrap();
    let rect = dialog
        .menu_rows()
        .find(|row| row.menu_action == Some(WindowMenuAction::Quit))
        .and_then(|row| row.rect.intersection(dialog.content))
        .unwrap();
    host.app.cursor = PhysicalPosition::new(
        f64::from(rect.left + rect.width / 2.0),
        f64::from(rect.top + rect.height / 2.0),
    );
    let click = |host: &mut Host| {
        left(host, ElementState::Pressed);
        left(host, ElementState::Released);
    };
    assert_ne!(host.frames.staged.get().unwrap().drawn & (1 << OVERLAY), 0);
    let r = host.frames.dialog_staged.get().unwrap().bounds;
    click(host);
    assert!(host.app.window_menu.open);
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    let (_, out) = crate::transport::capture_bench_trace(|| host.receive_frame(&mut Tx::default()));
    let row = format!("dialog {} {} {} {}", r.left, r.top, r.width, r.height);
    assert!(out.contains(&("target".into(), row)));
    click(host);
    assert!(quit_prompt_open(&host.app));
}

#[test]
fn fractional_scroll_draws_continuously_through_commit_and_retires_on_withdrawal() {
    use orbit_protocol::{Rgb, StyleColor};
    use session::{ScrollOutcome, VerticalDirection};

    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let peer = Peer::new(&mut host, "fractional-scroll");
    let stream = peer.orbit.accept();
    let size = grid_at(&host, NATIVE);
    let mut messages = grid_fixture(0, size);
    let Some(ServerMessage::Frame(frame)) = messages.last_mut() else {
        unreachable!()
    };
    frame.scroll_position.history_rows = 10;
    let mut frame = frame.clone();
    peer.send(&stream, &mut host, messages, |host| {
        host.app.terminal.model.rows_from_live() == Some(0)
    });
    let shown = prepare(&mut host);
    present(&mut host, shown);
    move_to_terminal(&mut host);
    actions_until_marker(&mut host, &stream);

    fn renderer(host: &Host) -> &Renderer {
        &host.app.window.as_ref().unwrap().renderer
    }
    let metrics = renderer(&host).metrics();
    let paint = |host: &Host, color| renderer(host).test_text_placement(color);
    let ink = frame.colors.palette[2];
    let original = paint(&host, ink).unwrap().0;
    let rgb = |r, g, b| Rgb { r, g, b };
    let entering_ink = rgb(0xc7, 0x39, 0x87);
    let next_ink = rgb(0xf5, 0x32, 0x82);
    let mut entering = frame.rows[0].clone();
    let mut next = entering.clone();
    entering.cells[0].style.foreground = StyleColor::Rgb(entering_ink);
    next.cells[0].style.foreground = StyleColor::Rgb(next_ink);
    let cols = frame.dimensions.cols;
    let viewport = |rows| preview_rows(cols, rows);
    let step = |host: &mut Host, fraction: f32, phase| {
        let delta = PhysicalPosition::new(0.0, f64::from(metrics.height * fraction / 2.0));
        host.window_event(WindowEvent::MouseWheel {
            device_id: DeviceId::dummy(),
            delta: MouseScrollDelta::PixelDelta(delta),
            phase,
        });
    };
    step(&mut host, 0.5, TouchPhase::Started);
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::PreviewVertical {
            frame_revision: 1,
            direction: VerticalDirection::Up
        }]
    );
    peer.send(
        &stream,
        &mut host,
        [upward_preview(
            1,
            viewport(vec![entering.clone(), next.clone()]),
        )],
        |host| host.app.terminal.model.scroll_preview().is_some(),
    );
    assert_eq!(prepare(&mut host).revision, Some(1));
    assert_eq!(host.app.presented_revision(), Some(1));
    assert!(actions_until_marker(&mut host, &stream).is_empty());
    assert!((paint(&host, ink).unwrap().0 - original - metrics.height / 2.0).abs() < 0.01);
    let (top, clip_top) = paint(&host, entering_ink).unwrap();
    assert!(top < metrics.padding);
    assert_eq!(clip_top, (metrics.padding - 0.5).ceil() as i32);

    step(&mut host, 0.75, TouchPhase::Moved);
    assert_eq!(
        OrbitPeer::read(&stream),
        ClientMessage::ScrollVertical {
            frame_revision: 1,
            rows: -1
        }
    );
    assert_eq!(prepare(&mut host).revision, Some(1));
    let before = paint(&host, entering_ink).unwrap().0;
    frame.revision = 2;
    frame.scroll_position.rows_from_live = 1;
    frame.rows.rotate_right(1);
    frame.rows[0] = entering;
    peer.send(
        &stream,
        &mut host,
        [ServerMessage::ScrollOutcome(ScrollOutcome::Viewport {
            requested_rows: -1,
            applied_rows: -1,
            next: viewport(vec![next]),
            frame,
        })],
        |host| host.app.terminal.model.rows_from_live() == Some(1),
    );
    assert_eq!(host.app.presented_revision(), None);
    let replacement = prepare(&mut host);
    assert_eq!(replacement.revision, Some(2));
    assert!((paint(&host, entering_ink).unwrap().0 - before).abs() < 0.01);
    present(&mut host, replacement);
    assert_eq!(host.app.presented_revision(), Some(2));
    assert!(paint(&host, next_ink).is_some());
    host.withdraw_surface(false);
    assert_eq!(host.app.presented_revision(), None);
    let readmitted = prepare(&mut host);
    assert_eq!(readmitted.revision, Some(2));
    assert!((paint(&host, entering_ink).unwrap().0 - before + metrics.height / 4.0).abs() < 0.01);
    assert_eq!(paint(&host, next_ink), None);
}

#[test]
fn withdrawn_frames_stop_scroll_even_after_a_late_preview() {
    for (name, outcome, skip) in [
        (
            "surface-scroll",
            FrameOutcome::Skipped,
            Some(FrameSkip::Surface),
        ),
        ("undrawn-scroll", FrameOutcome::Drawn, None),
    ] {
        let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
        host.apply_geometry(NATIVE);
        on_focus(&mut host, true, &mut Tx::default());
        let peer = Peer::new(&mut host, name);
        let stream = peer.orbit.accept();
        attach_fixture(&peer, &stream, &mut host, NATIVE);
        let shown = prepare(&mut host);
        present(&mut host, shown);
        actions_until_marker(&mut host, &stream);

        let now = Instant::now();
        let height = f64::from(host.app.window.as_ref().unwrap().renderer.metrics().height);
        let motion = &mut host.app.terminal.terminal_scroll;
        motion.push_pixels(height / 8.0, TouchPhase::Started, now, height);
        motion.push_pixels(
            height / 8.0,
            TouchPhase::Ended,
            now + Duration::from_millis(20),
            height,
        );
        host.app.drive_terminal_scroll();
        let direction = session::VerticalDirection::Up;
        assert_eq!(
            actions_until_marker(&mut host, &stream),
            [ClientMessage::PreviewVertical {
                frame_revision: 1,
                direction
            }]
        );
        let velocity = host.app.terminal.terminal_scroll.velocity;
        assert!(velocity > 0.0);
        assert!(
            !host
                .frames
                .report(FrameOutcome::Skipped, Some(FrameSkip::Timeout))
        );
        assert_eq!(host.app.terminal.terminal_scroll.velocity, velocity);

        assert!(host.frames.report(outcome, skip));
        host.receive_frame(&mut Tx::default());
        peer.send(
            &stream,
            &mut host,
            [ServerMessage::VerticalPreview(session::VerticalPreview {
                frame_revision: 1,
                direction,
                outcome: session::PreviewOutcome::TerminalRouted,
            })],
            |host| host.app.terminal.model.scroll_preview().is_some(),
        );
        host.app.advance_deadlines(now + Duration::from_secs(1));
        host.app.drive_terminal_scroll();
        wheel(&mut host);
        assert_eq!(host.app.presented_revision(), None);
        assert_eq!(host.app.terminal.terminal_scroll.velocity, 0.0);
        assert!(actions_until_marker(&mut host, &stream).is_empty());

        let matching = prepare(&mut host);
        present(&mut host, matching);
        wheel(&mut host);
        assert!(matches!(
            actions_until_marker(&mut host, &stream).as_slice(),
            [ClientMessage::Mouse(_)
                | ClientMessage::PreviewVertical {
                    frame_revision: 1,
                    ..
                }]
        ));
    }
}

/// Replays both intervals in the Step 2 native resize sentinel.
#[test]
fn a_raw_resize_withdraws_input_until_a_draw_of_the_applied_grid() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let full_slot = SlotGeometry::new([0.0, 0.0, 1280.0, 800.0], 1.0);
    let half_slot = SlotGeometry::new([0.0, 0.0, 640.0, 800.0], 1.0);
    host.apply_geometry(FULL);
    let peer = Peer::new(&mut host, "raw");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, FULL);
    let presented = prepare(&mut host);
    present_at(&mut host, full_slot, presented);
    actions_until_marker(&mut host, &stream);
    assert!(
        !host.raw_geometry(Some(FULL.size), None),
        "a configure repeat"
    );
    assert!(host.app.presentation.is_current(presented));
    let cell = f64::from(host.app.window.as_ref().unwrap().renderer.metrics().height);
    host.app.terminal.terminal_scroll.push_lines(1.0, cell);

    assert!(host.raw_geometry(Some(HALF.size), None));
    host.app.drive_terminal_scroll();
    wheel(&mut host);
    let early = prepare(&mut host);
    present_at(&mut host, half_slot, early);
    assert!(
        !host.app.presentation.has_presented_geometry(),
        "Drawn before the idle report"
    );
    wheel(&mut host);
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    host.apply_geometry(HALF);
    let resized = grid_at(&host, HALF);
    assert_eq!((resized.screen_width, resized.screen_height), (640, 800));
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::Resize(resized)]
    );
    let old_grid = prepare(&mut host);
    present_at(&mut host, half_slot, old_grid);
    wheel(&mut host);
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [],
        "the old grid must not admit wheel input after applied geometry"
    );
    assert!(!host.app.presentation.has_presented_geometry());
    move_to_terminal(&mut host);
    left(&mut host, ElementState::Pressed);
    left(&mut host, ElementState::Released);
    assert!(host.app.terminal.deferred_selection.is_empty());
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    peer.send(&stream, &mut host, grid_fixture(1, resized), |host| {
        host.app.terminal.model.scene().unwrap().revision == 2
    });
    wheel(&mut host);
    left(&mut host, ElementState::Pressed);
    left(&mut host, ElementState::Released);
    assert!(host.app.terminal.deferred_selection.is_empty());
    assert!(actions_until_marker(&mut host, &stream).is_empty());
    let qualifying = prepare(&mut host);
    present_at(&mut host, half_slot, qualifying);
    assert!(host.app.presentation.is_current(qualifying));
    wheel(&mut host);
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::PreviewVertical {
            frame_revision: 2,
            direction: session::VerticalDirection::Up,
        }]
    );
}

#[test]
fn a_one_pixel_boundary_keeps_orbit_and_selection_on_the_applied_grid() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let current = grid_at(&host, NATIVE);
    let boundary = u32::from(current.cols) * current.cell_width + current.padding_left * 2;
    let rounded = Geometry {
        size: (boundary - 1, NATIVE.size.1),
        ..NATIVE
    };
    let applied = Geometry {
        size: (boundary, NATIVE.size.1),
        ..NATIVE
    };
    host.apply_geometry(applied);
    let prepared = root_slot(applied.size, 1.0);
    assert_eq!(
        host.app.terminal_size(),
        Some(PhysicalSize::new(boundary, 600))
    );
    let peer = Peer::new(&mut host, "rounding");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, rounded);
    let required = grid_at(&host, applied);
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::Resize(required)]
    );

    let candidate = prepare(&mut host);
    present_at(&mut host, prepared, candidate);
    assert_eq!(host.app.presented_revision(), None);

    peer.send(&stream, &mut host, grid_fixture(1, required), |host| {
        host.app.terminal.model.scene().unwrap().revision == 2
    });
    let candidate = prepare(&mut host);
    present_at(&mut host, prepared, candidate);
    assert!(host.app.presentation.is_current(candidate));
    host.app.cursor = PhysicalPosition::new(120.0, 300.0);
    left(&mut host, ElementState::Pressed);
    assert!(matches!(
        actions_until_marker(&mut host, &stream).as_slice(),
        [ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 2,
            ..
        })]
    ));
}

#[test]
fn compatible_output_keeps_the_displayed_selection_revision_until_raw_resize() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let peer = Peer::new(&mut host, "compatible");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    let displayed = prepare(&mut host);
    present(&mut host, displayed);
    actions_until_marker(&mut host, &stream);

    let size = grid_at(&host, NATIVE);
    peer.send(&stream, &mut host, grid_fixture(1, size), |host| {
        host.app.terminal.model.scene().unwrap().revision == 2
    });
    assert_eq!(host.app.presented_revision(), Some(1));
    move_to_terminal(&mut host);
    actions_until_marker(&mut host, &stream);
    left(&mut host, ElementState::Pressed);
    assert!(matches!(
        actions_until_marker(&mut host, &stream).as_slice(),
        [ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: 1,
            ..
        })]
    ));

    assert!(host.raw_geometry(Some((959, 600)), None));
    assert!(host.raw_geometry(Some(NATIVE.size), None));
    let matching = prepare(&mut host);
    present(&mut host, matching);
    left(&mut host, ElementState::Released);
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::Selection(SelectionAction::Cancel)]
    );
}

#[test]
fn raw_geometry_holds_admission_through_one_pixel_and_returns_with_the_window() {
    fn present_current(host: &mut Host, slot: SlotGeometry) -> PresentationIdentity {
        let identity = host.app.presentation.candidate(Some(1));
        present_at(host, slot, identity);
        identity
    }
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    present_current(&mut host, native_slot());
    // Even a one-pixel raw change withdraws the last applied geometry.
    assert!(host.raw_geometry(Some((959, 600)), None));
    present_current(&mut host, SlotGeometry::new([0.0, 0.0, 959.0, 600.0], 1.0));
    assert!(
        !host.app.presentation.has_presented_geometry(),
        "drawn before the idle report"
    );
    host.finish(&mut Tx::default());
    // Back within the burst: the idle report sees no change, so the host asks for the frame.
    assert!(host.raw_geometry(Some(NATIVE.size), None));
    assert!(host.finish(&mut Tx::default()), "a fresh draw");
    let back = present_current(&mut host, native_slot());
    assert!(host.app.presentation.is_current(back));

    assert!(host.raw_geometry(None, Some(2.0)));
    assert!(
        host.raw_geometry(Some(NATIVE.size), None),
        "a same-size Resized keeps the pending scale"
    );
    present_current(&mut host, native_slot());
    assert!(!host.app.presentation.has_presented_geometry());
    assert!(host.raw_geometry(None, Some(1.0)));
    let back = present_current(&mut host, native_slot());
    assert!(host.app.presentation.is_current(back));
}

#[test]
fn initial_admission_waits_for_current_applied_geometry() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let next = Geometry {
        size: (961, 601),
        ..NATIVE
    };
    assert!(host.raw_geometry(Some(next.size), None));
    host.app.end_turn();
    assert!(host.app.initial_scale_pending);
    assert!(host.app.terminal.transport.is_none());
    host.apply_geometry(next);
    host.app.end_turn();
    assert!(!host.app.initial_scale_pending);
    assert!(host.app.terminal.transport.is_some());
}

#[test]
fn occluded_resize_and_scale_reach_orbit_before_a_new_draw() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(FULL);
    host.app.initial_scale_pending = false;
    let peer = Peer::new(&mut host, "covered-layout");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, FULL);
    let original = prepare(&mut host);
    let original_slot = root_slot(FULL.size, FULL.scale as f32);
    present_at(&mut host, original_slot, original);
    actions_until_marker(&mut host, &stream);
    on_visibility(&mut host, false, &mut Tx::default());
    for geom in [
        Geometry {
            size: (980, 801),
            ..FULL
        },
        Geometry {
            size: (980, 801),
            scale: 1.25,
            ..FULL
        },
    ] {
        host.apply_geometry(geom);
        assert_eq!(
            actions_until_marker(&mut host, &stream),
            [ClientMessage::Resize(grid_at(&host, geom))]
        );
        host.apply_geometry(geom);
        assert!(actions_until_marker(&mut host, &stream).is_empty());
        present_at(&mut host, original_slot, original);
        assert!(!host.app.presentation.has_presented_geometry());
    }
}

#[test]
fn canonical_workspace_slots_follow_snapshot_zoom_and_popup_without_motion() {
    use eon_workspace_protocol::v52::{Column, Sidebar, decode_response, encode_response};
    use rune::{
        Env, Runtime,
        render::{EffectSite, Kind},
    };

    for seed in 0_u64..8 {
        let mut host = busy_host(|| {});
        let mut state = seed;
        let mut previous = Layout::default();
        let mut rt = Runtime::new(
            previous.clone(),
            |layout, _| layout.view(|slot| u64::from(slot.mark), [rune::el(), rune::el()]),
            (1.0, 1.0),
            Env::new(true, 1.0),
        );
        host.app.initial_scale_pending = false;
        let mut history = Vec::new();
        for step in 0..32 {
            state = state.wrapping_mul(6364136223846793005_u64).wrapping_add(1);
            let choice = (state >> 32) as usize;
            let (count, popup, zoom, expanded) = if seed == 0 && step < 12 {
                [
                    (0, false, false, false),
                    (0, true, false, false),
                    (1, false, false, false),
                    (2, false, false, false),
                    (3, false, false, false),
                    (4, false, false, false),
                    (4, false, false, true),
                    (4, false, true, true),
                    (4, true, false, true),
                    (4, false, true, true),
                    (4, false, false, true),
                    (3, false, false, false),
                ][step]
            } else {
                let count = choice % 5;
                let popup = (choice >> 4) & 3 == 0;
                (
                    count,
                    popup,
                    count > 1 && !popup && choice & 8 != 0,
                    choice & 64 != 0,
                )
            };
            let scale = [1.0, 1.25, 1.5, 2.0][(choice >> 8) & 3];
            let geometry = Geometry {
                size: (4097 + (choice & 1) as u32, 2161),
                scale,
                ..FULL
            };
            history.push((count, popup, zoom, expanded, geometry));
            host.apply_geometry(geometry);

            let mut snapshot = busy_window_snapshot(b"/tmp/unused-rune-peer.sock".to_vec());
            snapshot.sidebar = Sidebar::Closed;
            snapshot.busy = None;
            snapshot.running = None;
            let pane = snapshot.tabs[0].columns[0].panes[0].clone();
            let mut expected = Vec::new();
            let tab = &mut snapshot.tabs[0];
            tab.columns = (0..count)
                .map(|index| {
                    let panes = (0..2)
                        .map(|offset| {
                            let id = format!("p{}", index * 2 + offset + 1);
                            eon_workspace_protocol::v52::Pane {
                                label: id.clone(),
                                session: format!("s{}", index * 2 + offset + 1),
                                endpoint: format!("/tmp/unused-rune-{id}.sock").into_bytes(),
                                id,
                                ..pane.clone()
                            }
                        })
                        .collect::<Vec<_>>();
                    let expanded = panes[usize::from(expanded && index + 1 == count)]
                        .id
                        .clone();
                    expected.push(expanded.clone());
                    Column { panes, expanded }
                })
                .collect();
            tab.selected_pane = expected.last().cloned();
            if popup || count == 0 {
                show_test_popup(&mut snapshot);
                if popup {
                    expected = vec!["u1".into()];
                } else {
                    // The tab retains a hidden popup and has no selected terminal.
                    snapshot.tabs[0].selected_popup = None;
                }
            }
            let bytes = encode_response(&Response::Snapshot(snapshot)).unwrap();
            host.app
                .handle_workspace(WorkspaceEvent::Response(decode_response(&bytes).unwrap()));
            if !popup && host.app.zoomed() != zoom {
                host.app.toggle_zoom();
            }
            if zoom {
                expected = expected.split_off(expected.len() - 1);
            }
            assert_eq!(
                host.app.column_views.len(),
                if popup { 0 } else { count.saturating_sub(1) },
                "seed {seed}, actions {history:?}"
            );
            let layout = host.rune_window().unwrap().layout.borrow().as_ref().clone();
            assert_eq!(
                layout
                    .slots
                    .iter()
                    .map(|slot| &slot.pane)
                    .collect::<Vec<_>>(),
                expected.iter().collect::<Vec<_>>(),
                "seed {seed}, actions {history:?}"
            );
            if layout != previous {
                assert_eq!(host.rune_window().unwrap().drawn.get(), 0);
            }
            let (width, height) = geometry.size;
            let scale = scale as f32;
            rt.set_viewport((width as f32 / scale, height as f32 / scale), scale);
            rt.update(|current, tx| {
                *current = layout.clone();
                tx.animated();
            });
            rt.frame(0.0);
            assert!(
                !rt.instances
                    .iter()
                    .any(|instance| instance.kind() == Some(Kind::Layer)),
                "animating a terminal effect isolates it in a layer, seed {seed}, actions {history:?}"
            );
            let mut marks = Vec::new();
            for (index, instance) in rt.instances.iter().enumerate() {
                if instance.kind() != Some(Kind::Effect) {
                    continue;
                }
                let mark = instance.border[0] as u32 - EFFECT_BASE;
                marks.push(mark);
                let Some(slot) = layout.slots.iter().find(|slot| slot.mark == mark) else {
                    assert!(matches!(mark, BACKDROP | OVERLAY));
                    continue;
                };
                assert!(
                    slot.attests(
                        &EffectSite {
                            index: index as u32,
                            instance,
                            mark: EFFECT_BASE + mark,
                            data: instance.uv,
                            scale: instance.params[3],
                            opacity: 1.0,
                            slant: 0.0,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            origin: [0.0; 2],
                            size: [width, height],
                            scissor: [0, 0, width, height],
                            in_layer: false,
                            srgb_blend: false,
                            backdrop: None,
                            fade_stops: [0.0; 2],
                        },
                        u64::from(mark)
                    ),
                    "seed {seed}, actions {history:?}, slot {slot:?}, instance {instance:?}"
                );
                assert_eq!(instance.params[3], scale);
            }
            assert_eq!(
                marks,
                std::iter::once(BACKDROP)
                    .chain(
                        layout
                            .slots
                            .iter()
                            .filter(|slot| slot.clip.is_some())
                            .map(|slot| slot.mark)
                    )
                    .chain(std::iter::once(OVERLAY))
                    .collect::<Vec<_>>(),
                "seed {seed}, actions {history:?}"
            );
            previous = layout;
        }
    }
}

/// Reads back what `paint` draws into a fresh offscreen target `size` big.
fn read_back(
    gpu: &rune::render::Gpu,
    size: (u32, u32),
    paint: &mut dyn FnMut(&mut wgpu::CommandEncoder, &wgpu::TextureView),
) -> Vec<u8> {
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let target = rune::render::Offscreen::with_format(&gpu.device, size.0, size.1, format);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    paint(&mut encoder, &target.view);
    target.copy(&mut encoder);
    gpu.queue.submit([encoder.finish()]);
    target.read(&gpu.device)
}

/// The GPU parity tests' two sides at one size: the Rune host's composited frame and the full
/// Venus painter's.
struct Readback<'a> {
    gpu: &'a rune::render::Gpu,
    size: (u32, u32),
    ui: rune::render::Renderer,
    compositor: HostCompositor,
}

impl<'a> Readback<'a> {
    fn new(gpu: &'a rune::render::Gpu, size: (u32, u32), runtime: &rune::Runtime<Host>) -> Self {
        let mut ui =
            rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT_LINEAR);
        ui.set_srgb_blend(false);
        let compositor = HostCompositor::new(&runtime.state.frames);
        Self {
            gpu,
            size,
            ui,
            compositor,
        }
    }

    fn rune(&mut self, runtime: &mut rune::Runtime<Host>) -> Vec<u8> {
        let Self {
            gpu,
            size,
            ui,
            compositor,
        } = self;
        read_back(gpu, *size, &mut |encoder, target| {
            let mut frame = rune::Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                target,
                encoder,
                format: rune::render::OFFSCREEN_FORMAT_LINEAR,
                ui,
                rt: runtime,
                size: *size,
                dt: 0.0,
                update_ms: 0.0,
            };
            frame.rt.state.identity =
                Some((frame.device_key(), rune::render::OFFSCREEN_FORMAT_LINEAR));
            compositor.render_frame(&mut frame).unwrap();
        })
    }

    /// What `parent` paints of `app`'s workspace as presentation `revision`.
    fn venus(&self, parent: &mut Renderer, app: &Application, revision: u64) -> Vec<u8> {
        let workspace = app.workspace_scene().unwrap();
        let columns = column_scenes(&app.workspace_model, &app.column_views, Some(&workspace));
        let status = app.status_for(true, app.presentation_candidate());
        parent.set_scrollback_label(app.visible_scrollback_label(Some(&workspace)));
        parent
            .prepare_workspace_slots(
                app.terminal.model.current_scene(),
                (None, 0.0),
                Some(&workspace),
                &columns,
                None,
                app.workspace_focus,
                &status,
                (app.blink_visible, Some(0.0)),
                "",
                revision,
                [None; PARTS],
            )
            .unwrap();
        read_back(self.gpu, self.size, &mut |encoder, view| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            parent.draw_hosted(&mut pass).unwrap();
        })
    }
}

#[test]
#[ignore = "needs an isolated Vulkan or Metal adapter, see venus/docs/DEVELOPMENT.md"]
fn partitioned_workspace_pixels_match_the_full_venus_painter() {
    use eon_workspace_protocol::v52::{Column, Sidebar};

    let gpu = rune::render::Gpu::headless();
    let size = (1280, 800);
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let mut host = busy_host(|| {});
    let look = crate::render::HostedLook {
        background_opacity: 0.8,
        pane_frames: true,
        ..crate::render::HOSTED_LOOK
    };
    let renderer = || {
        Renderer::hosted_with_look(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            size,
            1.0,
            FontSetup::new(&FontSettings::default()).unwrap(),
            look,
        )
        .unwrap()
    };
    let mut candidate = renderer();
    candidate.enable_workspace_slots(None);
    host.app.window.as_mut().unwrap().renderer = candidate;
    host.app.initial_scale_pending = false;
    host.apply_geometry(FULL);
    let mut snapshot = busy_window_snapshot(b"/tmp/unused-rune-readback-p1.sock".to_vec());
    snapshot.sidebar = Sidebar::Closed;
    let pane = snapshot.tabs[0].columns[0].panes[0].clone();
    snapshot.tabs[0].columns.push(Column {
        expanded: "p2".into(),
        panes: vec![eon_workspace_protocol::v52::Pane {
            id: "p2".into(),
            label: "p2".into(),
            session: "s2".into(),
            endpoint: b"/tmp/unused-rune-readback-p2.sock".to_vec(),
            ..pane
        }],
    });
    let mut runtime = rune::Runtime::new(host, view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    runtime.set_srgb_blend(false);
    let mut readback = Readback::new(&gpu, size, &runtime);
    let mut parent = renderer();
    for popup in [false, true] {
        if popup {
            show_test_popup(&mut snapshot);
        }
        let host = &mut runtime.state;
        host.app
            .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
                snapshot.clone(),
            )));
        let revision = host.app.presentation.generation;
        let layout = host.rune_window().unwrap().layout.borrow().as_ref().clone();
        let metrics = host.app.window.as_ref().unwrap().renderer.metrics();
        for slot in &layout.slots {
            let grid = surface_size(rect_screen(slot.viewport), metrics).unwrap();
            for mut message in grid_fixture(0, grid)
                .into_iter()
                .chain(grid_fixture(4, grid))
            {
                if let ServerMessage::Frame(frame) = &mut message
                    && let Some(graphics) = &mut frame.graphics
                    && let Some(image) = graphics.placements.first_mut()
                {
                    image.col = i32::from(grid.cols) - 1;
                    image.row = i32::from(grid.rows) - 2;
                }
                let model = if slot.column.is_some() {
                    &mut host.app.column_views[0].model
                } else {
                    &mut host.app.terminal.model
                };
                if let Some(ModelEffect::Resource(mut resource)) = model.apply(message).unwrap() {
                    if slot.column.is_some() {
                        for pixel in resource.pixels.as_chunks_mut::<4>().0 {
                            pixel.swap(0, 2);
                        }
                    }
                    parent
                        .upload_image(resource.clone(), &Default::default())
                        .unwrap();
                    host.app.apply_image_effect(ModelEffect::Resource(resource));
                }
            }
        }
        runtime.invalidate();
        runtime.frame(0.0);
        let preview = readback.rune(&mut runtime);
        let app = &runtime.state.app;
        let views = || std::iter::once(&app.terminal).chain(&app.column_views);
        parent.sweep_images(
            views()
                .filter_map(|view| view.model.image_attachment())
                .collect(),
            Default::default(),
            &image_references(views()),
        );
        let receipt = runtime.state.frames.staged.get().expect("draw receipt");
        let peer = if popup { 0 } else { 1 << layout::FIRST_PEER };
        assert_eq!(receipt.drawn, peer | (1 << SELECTED) | (1 << OVERLAY));
        let resident = app.window.as_ref().unwrap().renderer.image_resident();
        assert_eq!(resident, if popup { 1 } else { 2 } * 64 * 64 * 4);
        let expected = readback.venus(&mut parent, app, revision);
        let workspace = app.workspace_scene().unwrap();
        if let Some(dir) = std::env::var_os("EON_RUNE_PROOF_DIR") {
            for (host, pixels) in [("rune", &preview), ("winit", &expected)] {
                let path = PathBuf::from(&dir).join(format!("workspace-{popup}-{host}.png"));
                rune::render::write_png(&path, size.0, size.1, pixels).unwrap();
            }
        }
        let different = preview
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
            .filter(|(rune, parent)| rune != parent)
            .count();
        assert_eq!(different, 0, "whole window, popup {popup}");
        let hit = |host: &Host, slot: &layout::Slot| {
            let clip = slot.clip.unwrap();
            let native = &host.app.window.as_ref().unwrap().native;
            native
                .workspace_hit(
                    &workspace,
                    clip.left + clip.width / 2.0,
                    clip.top + clip.height / 2.0,
                )
                .map(|hit| match hit {
                    WorkspaceHit::Terminal => "terminal",
                    WorkspaceHit::ColumnTerminal("p2") => "peer",
                    _ => "chrome",
                })
        };
        assert!(hit(&runtime.state, layout.selected().unwrap()).is_none());
        assert!(runtime.state.frames.report(FrameOutcome::Drawn, None));
        runtime.state.receive_frame(&mut Tx::default());
        assert_eq!(
            hit(&runtime.state, layout.selected().unwrap()),
            Some("terminal")
        );
        if let Some(peer) = layout.peer(1) {
            assert_eq!(hit(&runtime.state, peer), Some("peer"));
            let before = runtime
                .instances
                .iter_mut()
                .find(|instance| {
                    instance.kind() == Some(rune::render::Kind::Effect)
                        && instance.border[0] == (EFFECT_BASE + SELECTED) as f32
                })
                .unwrap();
            before.clip[0] = layout.selected().unwrap().clip.unwrap().left + 1.0;
            assert!(
                readback.rune(&mut runtime) != expected,
                "the one-pixel clip red control"
            );
            let staged = runtime.state.frames.staged.get().expect("sibling receipt");
            assert_eq!(staged.drawn, (1 << OVERLAY) | (1 << peer.mark));
            assert_eq!(staged.identity.revision, None);
            assert!(!runtime.state.failed);
        }
    }
}

#[test]
fn refused_image_reattach_presents_only_the_new_attachment_on_the_same_renderer() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let slot = SlotGeometry::new([0.0, 0.0, 1280.0, 800.0], 1.0);
    host.apply_geometry(FULL);
    let size = grid_at(&host, FULL);
    let peer = Peer::new(&mut host, "resync");
    let first = peer.orbit.accept();

    let mut upload = grid_fixture(4, size);
    let ServerMessage::Frame(mut image_frame) = upload.pop().unwrap() else {
        unreachable!()
    };
    let ServerMessage::ResourceAnnounce(announcement) = &upload[0] else {
        unreachable!()
    };
    let budget = u64::from(announcement.width) * u64::from(announcement.height) * 4;
    let window = host.app.window.as_mut().unwrap();
    window.renderer.set_test_image_budget(budget);
    let renderer = &window.renderer as *const Renderer;
    host.app.column_views.push(TerminalView::new(None));
    for message in grid_fixture(0, size)
        .into_iter()
        .chain(grid_fixture(4, size))
    {
        host.app
            .handle_view_transport(Some(0), TransportEvent::Server(message));
    }
    let at_revision = |revision| {
        move |host: &Host| {
            host.app
                .terminal
                .model
                .scene()
                .is_some_and(|scene| scene.revision == revision)
        }
    };
    peer.send(
        &first,
        &mut host,
        grid_fixture(0, size)
            .into_iter()
            .chain(grid_fixture(4, size)),
        at_revision(5),
    );
    let old = prepare(&mut host);
    present_at(&mut host, slot, old);
    assert_eq!(host.app.presented_revision(), Some(5));
    let old_graphics = host.app.terminal.model.scene().unwrap().graphics.clone();
    let referenced =
        image_references(std::iter::once(&host.app.terminal).chain(&host.app.column_views));
    let image_renderer = &mut host.app.window.as_mut().unwrap().renderer;
    assert_eq!(image_renderer.image_resident(), budget);
    assert_eq!(
        image_renderer.image_resync(
            old_graphics.attachment,
            &old_graphics.placements,
            &referenced
        ),
        Some(ImageResync::NoRoom)
    );
    assert!(image_renderer.test_image_marker(&old_graphics));

    host.app.column_views.clear();
    host.app.sweep_images();
    assert_eq!(
        host.app.window.as_ref().unwrap().renderer.image_resident(),
        0
    );
    let retained = prepare(&mut host);
    assert!(host.app.terminal.images_resyncing);
    assert_eq!(
        retained.revision, None,
        "retained scenes cannot admit old input"
    );
    present_at(&mut host, slot, old);
    assert!(!host.app.presentation.has_presented_geometry());
    present_at(&mut host, slot, retained);
    assert_eq!(host.app.presented_revision(), None);

    let second = peer.orbit.accept();
    image_frame.revision = 6;
    image_frame.graphics.as_mut().unwrap().placements[0].state = PlacementState::Pending;
    peer.send(
        &second,
        &mut host,
        [
            ServerMessage::Attached,
            ServerMessage::Frame(image_frame.clone()),
        ],
        at_revision(6),
    );
    let fresh = prepare(&mut host);
    let pending = host.app.terminal.model.scene().unwrap().graphics.clone();
    assert_ne!(old_graphics.attachment, pending.attachment);
    assert!(
        host.app
            .window
            .as_mut()
            .unwrap()
            .renderer
            .test_image_marker(&pending)
    );
    assert_eq!(
        host.app
            .window
            .as_ref()
            .unwrap()
            .renderer
            .next_marker_deadline(),
        None
    );
    present_at(&mut host, slot, fresh);
    assert_eq!(host.app.presented_revision(), Some(6));

    image_frame.revision = 7;
    image_frame.graphics.as_mut().unwrap().placements[0].state = PlacementState::Ready;
    peer.send(
        &second,
        &mut host,
        upload
            .iter()
            .cloned()
            .chain([ServerMessage::Frame(image_frame.clone())]),
        at_revision(7),
    );
    let fresh = prepare(&mut host);
    present_at(&mut host, slot, fresh);
    assert_eq!(host.app.presented_revision(), Some(7));
    let replacement = host.app.terminal.model.scene().unwrap().graphics.clone();
    let current_renderer = &mut host.app.window.as_mut().unwrap().renderer;
    assert_eq!(current_renderer as *const Renderer, renderer);
    assert_eq!(current_renderer.image_resident(), budget);
    assert!(!current_renderer.test_image_marker(&replacement));

    // Refuse a second resource while the replacement is still referenced. When
    // the frame switches to it, the same target sizes and residency spend no further reattach.
    for message in &mut upload {
        match message {
            ServerMessage::ResourceAnnounce(message) => message.resource += 1,
            ServerMessage::ResourceChunk(message) => message.resource += 1,
            _ => unreachable!(),
        }
    }
    image_frame.revision = 8;
    image_frame.graphics.as_mut().unwrap().placements[0].resource += 1;
    peer.send(
        &second,
        &mut host,
        upload
            .into_iter()
            .chain([ServerMessage::Frame(image_frame)]),
        at_revision(8),
    );
    for _ in 0..2 {
        assert_eq!(prepare(&mut host).revision, Some(8));
        assert_eq!(
            host.app.terminal.model.image_attachment(),
            Some(pending.attachment)
        );
        assert_eq!(
            host.app.window.as_ref().unwrap().renderer.image_resident(),
            budget
        );
    }

    host.app.fatal_error = Some("terminal failure with a resident image".into());
    let turns = host.app.turns;
    host.user_event(UserEvent::Transport, &mut Tx::default());
    assert!(!poll(&mut host, 0.0, &mut Tx::default()));
    assert_eq!(
        host.app.turns, turns,
        "no deadline or retry work after failure"
    );
    assert!(host.app.terminal.transport.is_none());
    assert!(host.app.window.is_none());
    assert_eq!(host.app.presented_revision(), None);
    assert_eq!(host.app.quit, QuitProgress::Idle);
}

/// Feeds one Resized bucket of [productive, no-op, unknown] counts per second, then one productive
/// event to close the last; `step` runs after each second.
fn feed_buckets(storms: &mut Storms, buckets: &[[u32; 3]], mut step: impl FnMut(u64)) {
    let (at, outcomes) = (
        Instant::now(),
        [Effect::Productive, Effect::NoOp, Effect::Unknown],
    );
    for (second, bucket) in (0..).zip(buckets.iter().chain([&[1, 0, 0]])) {
        let now = at + Duration::from_secs(second);
        for (outcome, &count) in outcomes.into_iter().zip(bucket) {
            (0..count).for_each(|_| storms.count(Kind::Resized, outcome, now));
        }
        step(second);
    }
}

fn writing_to(writer: mpsc::SyncSender<Storm>) -> Storms {
    let writer = Some(writer);
    Storms {
        writer,
        ..Storms::default()
    }
}

/// The warnings these buckets raise, queued instead of written.
fn storms(buckets: &[[u32; 3]]) -> Vec<Storm> {
    let (writer, warnings) = mpsc::sync_channel(64);
    let mut storms = writing_to(writer);
    feed_buckets(&mut storms, buckets, |_| {});
    warnings.try_iter().collect()
}

#[test]
fn no_op_storms_warn_after_two_full_buckets_at_most_once_a_minute() {
    let storm = (Kind::Resized, [0, 256, 0], [13, 256, 0]);
    assert_eq!(storms(&[[0, 256, 0], [13, 256, 0]]), [storm]);
    assert_eq!(storms(&[[0, 256, 0]]), []); // one bucket
    assert_eq!(storms(&[[0, 255, 0], [0, 256, 0]]), []);
    assert_eq!(storms(&[[15, 265, 0], [14, 266, 0]]), []); // 94.6%
    assert_eq!(storms(&[[14, 266, 0], [14, 266, 0]]).len(), 1); // 95%
    assert_eq!(storms(&[[0, 256, 1], [0, 256, 0]]), []); // an unknown
    assert_eq!(storms(&[[0, 256, 0], [0; 3], [0, 256, 0]]), []); // a skip
    assert_eq!(storms(&[[0, 256, 0]; 61]).len(), 1);
    assert_eq!(storms(&[[0, 256, 0]; 62]).len(), 2);
}

#[test]
fn a_stalled_writer_never_blocks_and_drops_later_warnings() {
    let ((entered, writing), (release, released)) = (mpsc::channel(), mpsc::channel::<()>());
    let (sent, lines) = mpsc::channel();
    let mut storms = writing_to(storm_writer(move |line| {
        entered.send(()).unwrap();
        let _ = released.recv();
        sent.send(String::from_utf8_lossy(line).into_owned())
            .unwrap();
    }));
    // Warnings close buckets 1, 61 and 121; the first is in the writer before the others.
    feed_buckets(&mut storms, &[[0, 256, 0]; 122], |second| {
        if second == 2 {
            writing.recv().unwrap();
        }
    });
    drop((release, storms));
    let lines: Vec<_> = lines.iter().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|line| line.len() < 256 && line.ends_with('\n'))
    );
    let first = "venus: WARN event storm: Resized no-ops 256/256 then 256/256 in two consecutive";
    assert!(lines[0].starts_with(first), "{}", lines[0]);
}

#[test]
fn raw_events_count_once_with_venus_outcomes() {
    use Effect::*;
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let at = Instant::now();
    let counted = |host: &mut Host, event: WindowEvent, scale: f64| {
        let (kind, before) = (Kind::of(&event) as usize, host.storms.current);
        host.raw(&event, || scale, at);
        let added: [u32; 3] =
            std::array::from_fn(|i| host.storms.current[kind][i] - before[kind][i]);
        assert_eq!(added.iter().sum::<u32>(), 1, "{event:?} counts once");
        [Productive, NoOp, Unknown][added.iter().position(|&n| n == 1).unwrap()]
    };
    let resized = |width| WindowEvent::Resized(PhysicalSize::new(width, 600));
    let moved = || WindowEvent::Moved(PhysicalPosition::new(0, 0));
    assert_eq!(counted(&mut host, resized(960), 1.0), Unknown); // nothing applied
    let before = host.storms.current;
    host.apply_geometry(NATIVE);
    host.window_event(WindowEvent::Focused(true));
    assert_eq!(host.storms.current, before); // typed callbacks are no ingress
    let modifiers = WindowEvent::ModifiersChanged(Default::default());
    let ime = WindowEvent::Ime(winit::event::Ime::Commit("a".into()));
    for (event, scale, outcome) in [
        (resized(960), 1.0, NoOp),
        (resized(800), 1.0, Productive),
        (resized(800), 1.0, NoOp),
        (resized(960), 1.0, Productive),
        (moved(), 1.0, Unknown),
        (moved(), 2.0, Productive),
        (moved(), 1.0, Productive),
        (modifiers, 1.0, Unknown),
        (ime, 1.0, Unknown),
        (WindowEvent::Focused(false), 1.0, Unknown),
    ] {
        assert_eq!(counted(&mut host, event, scale), outcome);
    }
    host.latch_failure("lost".into());
    assert_eq!(counted(&mut host, resized(960), 1.0), Unknown);
}

#[test]
fn counting_costs_under_half_a_microsecond_per_event() {
    // A warning that a run's storm raises goes nowhere: the writer's receiver is gone.
    let mut storms = writing_to(mpsc::sync_channel(1).0);
    let (kind, outcome) = std::hint::black_box((Kind::Resized, Effect::NoOp));
    let mut run = |on: bool| {
        let start = Instant::now();
        for _ in 0..100_000 {
            if std::hint::black_box(on) {
                storms.count(kind, outcome, Instant::now());
            }
        }
        std::hint::black_box(&storms.current);
        start.elapsed()
    };
    let mut deltas: Vec<_> = (0..11)
        .map(|_| run(true).saturating_sub(run(false)))
        .collect();
    deltas.sort();
    println!("median detector cost per 100,000 events: {:?}", deltas[5]);
    assert!(deltas[5] <= Duration::from_millis(50), "{deltas:?}");
}

/// A workspace host composing headings on a GPU-less device: each step runs one Rune frame and
/// the host compositor, as Rune's frame loop does.
struct HeadingRig {
    rt: rune::Runtime<Host>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    ui: rune::render::Renderer,
    size: (u32, u32),
    target: rune::render::Offscreen,
    compositor: HostCompositor,
    /// The window's drawn bits after the last frame rendered, before its receipt.
    rendered: u8,
}

impl HeadingRig {
    fn new(host: Host) -> Self {
        Self::capturing(host, true)
    }

    /// A rig whose renderer captures heading controls for Rune, or paints them itself.
    fn capturing(host: Host, headings: bool) -> Self {
        Self::capturing_at(host, headings, NATIVE)
    }

    fn capturing_at(mut host: Host, headings: bool, geometry: Geometry) -> Self {
        let (size, format) = (geometry.size, rune::render::OFFSCREEN_FORMAT_LINEAR);
        let (device, queue) = wgpu::Device::noop(&Default::default());
        let mut fonts = FontSetup::with_directories(&FontSettings::default(), None).unwrap();
        let font = fonts.rune_dialog_font().unwrap();
        let mut renderer = Renderer::hosted(
            device.clone(),
            queue.clone(),
            format,
            size,
            geometry.scale,
            fonts,
        )
        .unwrap();
        renderer.enable_workspace_slots(None);
        if headings {
            renderer.enable_hosted_headings();
        }
        host.app.window.as_mut().unwrap().renderer = renderer;
        host.rune_window().unwrap().dialog_font.replace(Some(font));
        host.app.initial_scale_pending = false;
        host.apply_geometry(geometry);
        let mut rt = rune::Runtime::new(
            host,
            view,
            (
                size.0 as f32 / geometry.scale as f32,
                size.1 as f32 / geometry.scale as f32,
            ),
            rune::Env::new(true, geometry.scale as f32),
        );
        rt.track_marks = true;
        rt.set_srgb_blend(false);
        let target = rune::render::Offscreen::with_format(&device, size.0, size.1, format);
        let mut ui = rune::render::Renderer::new(&device, format);
        ui.set_srgb_blend(false);
        let compositor = HostCompositor::new(&rt.state.frames);
        Self {
            rt,
            device,
            queue,
            ui,
            size,
            target,
            compositor,
            rendered: 0,
        }
    }

    /// One poll and frame, then its completion as Rune's post-present hook reports it.
    fn frame(&mut self) {
        self.poll();
        self.draw(None, false);
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    fn settle(&mut self) {
        for _ in 0..8 {
            let (polled, drawn) = (self.poll(), self.draw(None, false));
            if !polled && !drawn {
                return;
            }
        }
        panic!("heading rig did not settle in 8 frames");
    }

    /// As Rune polls: the view rebuilds only when the poll or a frame asks for it.
    fn poll(&mut self) -> bool {
        self.rt.update_if(|host, tx| poll(host, 0.0, tx))
    }

    /// Rune's view and the host compositor. `skip` reports the frame skipped instead of drawn;
    /// `shift` binds a one-pixel-shifted capture after the view drew the real one, as a capture
    /// the view never drew.
    fn draw(&mut self, skip: Option<FrameSkip>, shift: bool) -> bool {
        self.render(shift);
        let outcome = if skip.is_some() {
            FrameOutcome::Skipped
        } else {
            FrameOutcome::Drawn
        };
        // As Rune's post-present hook does: inside an update, whose requests apply.
        self.rt.state.frames.report(outcome, skip) && self.rt.update_if(Host::receive_frame)
    }

    /// The view and compositor of one frame, whose receipt stays staged.
    fn render(&mut self, shift: bool) {
        let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
        self.rt.frame(0.0);
        if shift {
            let window = self.rt.state.rune_window().unwrap();
            let mut bound = window.headings.borrow_mut();
            let mut moved = (*bound.frame).clone();
            if let Some(control) = moved.controls.first_mut() {
                control.rect.left += 1.0;
            }
            let mut shifted = headings::Bound::new(Arc::new(moved));
            shifted.copy_witness(&bound);
            *bound = shifted;
        }
        let compositor = &mut self.compositor;
        offscreen_frame(
            (&self.device, &self.queue),
            &mut self.ui,
            &mut self.rt,
            (self.size, &self.target),
            (0.0, false),
            |frame| {
                // A later device leaves the identity stale, as device loss does.
                let identity = (frame.device_key(), format);
                frame.rt.state.identity.get_or_insert(identity);
                compositor.render(frame);
            },
        );
        self.rendered = self
            .rt
            .state
            .rune_window()
            .map_or(0, |window| window.drawn.get());
    }

    /// A replacement device in `format`, as device loss brings.
    fn lose_device(&mut self, format: wgpu::TextureFormat) {
        let ((width, height), (device, queue)) =
            (NATIVE.size, wgpu::Device::noop(&Default::default()));
        self.target = rune::render::Offscreen::with_format(&device, width, height, format);
        self.ui = rune::render::Renderer::new(&device, format);
        self.ui.set_srgb_blend(false);
        (self.device, self.queue) = (device, queue);
    }

    fn bound(&self) -> Arc<headings::HeadingFrame> {
        Arc::clone(&self.rt.state.rune_window().unwrap().headings.borrow().frame)
    }

    fn attested(&self) -> bool {
        self.rt.state.rune_window().unwrap().drawn.get() & (1 << HEADINGS) != 0
    }
}

fn centre(rect: SceneRect) -> (f32, f32) {
    (rect.left + rect.width / 2.0, rect.top + rect.height / 2.0)
}

fn control(frame: &headings::HeadingFrame, target: &HeadingTarget) -> headings::Control {
    frame
        .controls
        .iter()
        .find(|control| &control.target == target)
        .unwrap_or_else(|| panic!("no {target:?} in {:#?}", frame.controls))
        .clone()
}

#[test]
fn heading_controls_take_input_only_after_a_frame_attests_them() {
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    let frame = rig.bound();
    assert!(
        !frame.controls.is_empty(),
        "the hosted build captured no heading"
    );
    // The first view drew the previous (empty) binding: the capture binds without input.
    assert!(!rig.attested());
    let pane = frame
        .controls
        .iter()
        .find_map(|control| match &control.target {
            HeadingTarget::Pane(id) if control.state == headings::ControlState::Interactive => {
                Some(id.clone())
            }
            _ => None,
        })
        .expect("a visible pane title");
    let title = control(&frame, &HeadingTarget::Pane(pane.clone()));
    let (x, y) = centre(title.rect);
    let hit = |rig: &HeadingRig| {
        let host = &rig.rt.state;
        let workspace = host.app.workspace_scene().unwrap();
        let native = &host.app.window.as_ref().unwrap().native;
        native
            .workspace_hit(&workspace, x, y)
            .map(|hit| format!("{hit:?}"))
    };
    assert_eq!(hit(&rig), None, "an unattested title takes the pointer");
    rig.frame();
    assert!(rig.attested(), "the bound headings did not attest");
    assert_eq!(hit(&rig), Some(format!("Pane({pane:?})")));
    // The Rune tree carries the title as a button with Venus's label.
    let tree = rig.rt.accessibility_tree();
    assert!(
        tree.nodes.iter().any(|(_, node)| {
            node.role() == accesskit::Role::Button && node.label() == Some(title.label.as_str())
        }),
        "no accessible title {:?}",
        title.label
    );
    // An idle frame keeps the attestation and binding.
    rig.frame();
    assert!(rig.attested());
    assert!(Arc::ptr_eq(&frame, &rig.bound()));
}

#[test]
fn a_heading_drawn_off_its_rect_never_attests() {
    use rune::render::Kind;

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    let window = rig.rt.state.rune_window().unwrap();
    let bound = window.headings.borrow();
    assert_eq!(
        headings::attest(&bound, &rig.rt.instances, &rig.rt.marks),
        Ok(())
    );
    // The same instances against a capture one pixel off: the witness rejects it even when
    // every clip still fits.
    for shift in [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] {
        let mut moved = (*bound.frame).clone();
        let control = moved
            .controls
            .iter_mut()
            .find(|control| control.state == headings::ControlState::Interactive)
            .unwrap();
        control.rect.left += shift[0];
        control.rect.width += shift[2] - shift[0];
        let mut shifted = headings::Bound::new(Arc::new(moved));
        shifted.copy_witness(&bound);
        assert!(headings::attest(&shifted, &rig.rt.instances, &rig.rt.marks).is_err());
    }
    // The witnesses stand, but a glyph clipped narrower than its run, or any heading instance
    // drawn inside a layer, is not the capture.
    let glyph = rig
        .rt
        .marks
        .iter()
        .zip(&rig.rt.instances)
        .position(|(&mark, instance)| {
            mark >= headings::HEADING_MARK_BASE && instance.kind() == Some(Kind::Glyph)
        })
        .unwrap();
    let mut narrow = rig.rt.instances.clone();
    narrow[glyph].clip[2] -= 1.0;
    assert!(headings::attest(&bound, &narrow, &rig.rt.marks).is_err());
    let (mut layered, mut marks) = (rig.rt.instances.clone(), rig.rt.marks.clone());
    for (at, kind) in [(glyph + 1, Kind::LayerEnd), (glyph, Kind::Layer)] {
        let mut scope = rig.rt.instances[glyph];
        scope.params[1] = f32::from(kind as u8);
        layered.insert(at, scope);
        marks.insert(at, 0);
    }
    assert!(headings::attest(&bound, &layered, &marks).is_err());
}

/// Whether `new` only narrows `old`, as a model independent of `Bound::narrow`: the same scale
/// and face, and its controls in order among `old`'s, each the same or gone from Interactive to
/// Inert.
fn narrows(old: &headings::HeadingFrame, new: &headings::HeadingFrame) -> bool {
    use headings::ControlState::{Inert, Interactive};
    let mut rest = old.controls.iter();
    old.scale == new.scale
        && old.face_problem == new.face_problem
        && new.controls.iter().all(|kept| {
            rest.any(|was| {
                let mut inert = was.clone();
                inert.state = Inert;
                was == kept || (was.state == Interactive && inert == *kept)
            })
        })
}

/// The author key of the node Rune's accessibility tree reports focused.
fn ax_focus(rt: &rune::Runtime<Host>) -> Option<String> {
    let tree = rt.accessibility_tree();
    let focus = tree.focus;
    tree.nodes
        .iter()
        .find(|(id, _)| *id == focus)
        .and_then(|(_, node)| node.author_id().map(str::to_owned))
}

fn ax_focus_label(rt: &rune::Runtime<Host>) -> Option<String> {
    let tree = rt.accessibility_tree();
    let focus = tree.focus;
    tree.nodes
        .iter()
        .find(|(id, _)| *id == focus)
        .and_then(|(_, node)| node.label().map(str::to_owned))
}

fn has_tabs(tree: &accesskit::TreeUpdate) -> bool {
    tree.nodes
        .iter()
        .any(|(_, n)| n.label() == Some("Eon session tabs"))
}

/// Every AccessKit action, to compare whole action sets.
const ALL_ACTIONS: [accesskit::Action; 22] = {
    use accesskit::Action::*;
    [
        Click,
        Focus,
        Blur,
        Collapse,
        Expand,
        CustomAction,
        Decrement,
        Increment,
        HideTooltip,
        ShowTooltip,
        ReplaceSelectedText,
        ScrollDown,
        ScrollLeft,
        ScrollRight,
        ScrollUp,
        ScrollIntoView,
        ScrollToPoint,
        SetScrollOffset,
        SetTextSelection,
        SetSequentialFocusNavigationStartingPoint,
        SetValue,
        ShowContextMenu,
    ]
};

/// The rest of the recorded D3 gap (eon-yp6vg.79, eon-yp6vg.81): a title scrolled out of the
/// header keeps its whole pane rect as Rune's bounds, where Winit's node has none.
#[test]
fn a_scrolled_out_rune_title_keeps_its_unclipped_bounds() {
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(1, 40, false, false),
        )));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    let workspace = rig.rt.state.app.workspace_scene().unwrap();
    let pane = workspace
        .panes
        .iter()
        .find(|pane| pane.rect.intersection(workspace.header_viewport).is_none())
        .expect("a title scrolled out of the header");
    let target = HeadingTarget::Pane(pane.id.clone());
    let frame = rig.bound();
    assert_eq!(
        control(&frame, &target).state,
        headings::ControlState::Reserved
    );
    let tree = rig.rt.accessibility_tree();
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(target.key().as_str()))
        .unwrap();
    let bounds = node.bounds().unwrap();
    let rect = pane.rect;
    assert_eq!(
        [bounds.x0, bounds.y0, bounds.x1, bounds.y1].map(|value| value as f32),
        [rect.left, rect.top, rect.right(), rect.bottom()]
    );
}

#[test]
fn rune_heading_accessibility_matches_winit_and_routes_only_admitted_actions() {
    use crate::{PaneHeaderAction, WorkspaceFocus};
    use accesskit::{Action, Role};
    use headings::ControlState::{Disabled, Hidden, Inert};

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    let frame = rig.bound();
    let close = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close);
    // Rune's focus follows Venus's to a heading only once a frame attests it.
    let mut waiting = HeadingRig::capturing_at(busy_host(|| {}), true, FULL);
    let mut attention_snap = waiting
        .rt
        .state
        .app
        .workspace_model
        .snapshot()
        .unwrap()
        .clone();
    attention_snap.sidebar = eon_workspace_protocol::v52::Sidebar::Open;
    attention_snap.tabs[0].columns[0].panes[0].attention =
        Some(eon_workspace_protocol::v52::Attention {
            state: eon_workspace_protocol::v52::AttentionState::NeedsInput,
            record: Some(eon_workspace_protocol::v52::AttentionRecord {
                kind: None,
                progress: None,
                app: "claude-code".into(),
                name: String::new(),
                title: "Review".into(),
                message: "Allow edits?".into(),
                changed_at: 1,
                stale: false,
                others: 0,
            }),
        });
    attention_snap.tabs[0].attention_rollup =
        Some(eon_workspace_protocol::v52::AttentionState::NeedsInput);
    waiting
        .rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(attention_snap)));
    waiting.rt.state.app.bar_items.clear();
    waiting.rt.state.window_event(WindowEvent::Focused(true));
    waiting.frame();
    waiting
        .rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    assert_eq!(ax_focus(&waiting.rt), None);
    // Its ring changes the capture once more before a frame attests it. A Focus Rune delivers
    // meanwhile is refused, and Rune's focus does not stay on the control.
    let title = HeadingTarget::Pane("p1".into());
    waiting.poll();
    waiting.render(false);
    assert!(!waiting.attested());
    assert!(
        waiting
            .rt
            .accessibility_action(&title.key(), Action::Focus, None)
    );
    // Rune handles the action on its next frame, whose receipt stays staged.
    waiting.render(false);
    assert_eq!(ax_focus(&waiting.rt), None);
    waiting.frames(4);
    assert!(waiting.attested());
    assert_eq!(ax_focus(&waiting.rt), Some(close.key()));
    // The Shortcuts viewer keeps Rune's focus while it is open, through a rebind behind it, and
    // closing it puts the focus back on the heading.
    waiting
        .rt
        .state
        .app
        .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);
    for shift in [false, true, false, false] {
        waiting.poll();
        waiting.draw(None, shift);
        assert_eq!(waiting.rt.presented_focus_key(), Some("eon-dialog"));
    }
    escape(&mut waiting.rt.state.app);
    waiting.frames(4);
    assert!(waiting.attested());
    assert_eq!(ax_focus(&waiting.rt), Some(close.key()));
    // The window menu's modal holds Rune's focus off the heading, and closing it gives it back.
    waiting.rt.state.app.set_window_menu(true);
    waiting.frames(2);
    assert_ne!(ax_focus(&waiting.rt), Some(close.key()));
    waiting.rt.state.app.set_window_menu(false);
    waiting.frames(4);
    assert_eq!(ax_focus(&waiting.rt), Some(close.key()));
    // The Attention inbox, which Venus paints, has no Rune modal: the host takes the focus off.
    waiting.rt.state.app.set_attention_inbox(true);
    waiting.frames(2);
    assert!(waiting.rt.state.app.attention_inbox.open);
    assert_eq!(ax_focus(&waiting.rt), None);
    // A Focus on the heading behind it is refused and leaves Rune's focus off the heading.
    let rt = &mut waiting.rt;
    assert!(rt.accessibility_action(&close.key(), Action::Focus, None));
    waiting.frame();
    assert_eq!(ax_focus(&waiting.rt), None);
    waiting.rt.state.app.set_attention_inbox(false);
    waiting.frames(4);
    assert_eq!(ax_focus(&waiting.rt), Some(close.key()));
    let (ws, queued) = WorkspaceTransport::capture();
    waiting.rt.state.app.workspace_transport = Some(ws);
    let _link = activate_a11y(&mut waiting.rt);
    let heading = WorkspaceFocus::PaneAction(PaneHeaderAction::Close);
    let has_ring = |w: &HeadingRig| {
        w.rt.instances
            .iter()
            .zip(&w.rt.marks)
            .any(|(i, &m)| m >= headings::HEADING_MARK_BASE && i.border != [0.0; 4])
    };
    let painted = |w: &HeadingRig| {
        let win = w.rt.state.app.window.as_ref().unwrap();
        win.renderer.test_painted_focus()
    };
    let clock = |w: &HeadingRig| {
        let scene = w.rt.state.app.workspace_scene().unwrap();
        scene.clock.as_ref().unwrap().label.clone()
    };
    let minute = |secs| {
        jiff::Timestamp::from_second(secs)
            .unwrap()
            .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(0)))
    };
    for (start, clock_tick) in [
        (WorkspaceFocus::Tabs, false),
        (WorkspaceFocus::Sidebar, false),
        (heading, false),
        (heading, true),
    ] {
        if clock_tick {
            waiting.rt.state.app.bar_items = vec![BarItem::Clock];
            TEST_LOCAL_TIME.with(|time| time.replace(Some(minute(1_800_014_400))));
            waiting.settle();
        }
        if start == WorkspaceFocus::Sidebar {
            waiting.rt.state.app.focus_sidebar_rows();
        } else {
            waiting.rt.state.app.set_workspace_focus(start);
        }
        waiting.frames(4);
        let before = ax_focus(&waiting.rt).unwrap();
        let before_label = ax_focus_label(&waiting.rt).unwrap();
        if start == WorkspaceFocus::Sidebar {
            assert!(
                before_label.contains("Allow edits?"),
                "expected focused sidebar row, got {before_label}"
            );
        }
        waiting.rt.state.app.set_attention_inbox(true);
        waiting.frames(1);
        let app = &mut waiting.rt.state.app;
        app.activate_inbox_row("t1".into(), "p1".into());
        let ticket = queued.try_recv().unwrap().1.unwrap();
        if clock_tick {
            // A bar-timer workspace rebuild before Frame 2 must still settle with tabs.
            waiting.frame();
            let before_clock = clock(&waiting);
            TEST_LOCAL_TIME.with(|time| time.replace(Some(minute(1_800_014_460))));
            waiting.rt.state.app.next_clock = None;
            waiting.poll();
            assert_ne!(clock(&waiting), before_clock);
            waiting.draw(None, false);
        } else {
            waiting.rt.state.app.render_notice = Some("pending jump notice".into());
        }
        waiting.settle();
        let tree = waiting.rt.accessibility_tree();
        assert!(has_tabs(&tree));
        assert_eq!(tree.focus, tree.tree.unwrap().root);
        assert!(!has_ring(&waiting));
        assert_eq!(painted(&waiting), Some(WorkspaceFocus::Terminal));
        if !clock_tick {
            assert!(tree.nodes.iter().any(|(_, n)| {
                n.role() == Role::Alert && n.label() == Some("pending jump notice")
            }));
            waiting.rt.state.app.render_notice = None;
        }
        let rejected = WorkspaceEvent::Answered {
            ticket,
            accepted: false,
            popup: None,
        };
        waiting.rt.state.app.handle_workspace(rejected);
        waiting.frames(4);
        assert_eq!(has_ring(&waiting), start == heading);
        assert_eq!(painted(&waiting), Some(start));
        assert_eq!(ax_focus(&waiting.rt).as_deref(), Some(&*before));
        assert_eq!(ax_focus_label(&waiting.rt).as_deref(), Some(&*before_label));
    }
    TEST_LOCAL_TIME.with(|time| time.replace(None));
    let tree = rig.rt.accessibility_tree();
    let node = |key: &str| {
        tree.nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(key))
            .map(|(_, node)| node)
    };
    for control in &frame.controls {
        let key = control.target.key();
        if control.state == Inert || matches!(control.target, HeadingTarget::Title(_)) {
            assert!(
                node(&key).is_none_or(|node| node.role() != Role::Button),
                "{key} is not a control"
            );
            continue;
        }
        let node = node(&key).unwrap_or_else(|| panic!("{key} is not in the tree"));
        assert_eq!(node.role(), Role::Button, "{key}");
        assert_eq!(node.label(), Some(control.label.as_str()), "{key}");
        assert_eq!(node.description(), control.description.as_deref(), "{key}");
        let disabled = matches!(control.state, Disabled | Hidden);
        assert_eq!(node.is_disabled(), disabled, "{key}");
        // Winit's whole action sets: none when disabled, Click alone for Return to live.
        let expected: &[Action] = match (disabled, &control.target) {
            (true, _) => &[],
            (false, HeadingTarget::ReturnToLive) => &[Action::Click],
            (false, _) => &[Action::Click, Action::Focus],
        };
        let actions: Vec<_> = ALL_ACTIONS
            .into_iter()
            .filter(|action| node.supports_action(*action))
            .collect();
        assert_eq!(actions, expected, "{key}");
        // The recorded gap (D3 option 1, eon-yp6vg.79 and eon-yp6vg.81 before .54): a Rune
        // pane title reports neither its selection nor its expansion, which Winit sets.
        assert_eq!(
            (node.is_selected(), node.is_expanded()),
            (None, None),
            "{key}"
        );
    }
    let zoom = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Zoom);
    assert_eq!(
        control(&frame, &zoom).state,
        Disabled,
        "one pane cannot zoom"
    );
    assert!(
        !rig.rt
            .accessibility_action(&zoom.key(), Action::Click, None)
    );
    // Focus on the focused pane's Close moves Venus's focus there and nowhere else.
    let focus = |rig: &HeadingRig| rig.rt.state.app.workspace_focus;
    assert_ne!(
        focus(&rig),
        WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
    );
    assert!(
        rig.rt
            .accessibility_action(&close.key(), Action::Focus, None)
    );
    rig.frame();
    assert_eq!(
        focus(&rig),
        WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
    );
    // A blur, and Rune's echo of the host-synced focus, change nothing.
    rig.rt
        .accessibility_action(&close.key(), Action::Blur, None);
    rig.frame();
    rig.frame();
    assert_eq!(
        focus(&rig),
        WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
    );
    // The blur Rune reports when Venus moves its focus away never takes it back.
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::Terminal);
    rig.frame();
    rig.frame();
    assert_eq!(focus(&rig), WorkspaceFocus::Terminal);
    // No heading acts under a dialog.
    rig.rt.state.app.set_window_menu(true);
    rig.frame();
    rig.rt
        .accessibility_action(&title.key(), Action::Click, None);
    rig.frame();
    assert!(rig.rt.state.app.window_menu.open);
    assert_ne!(focus(&rig), WorkspaceFocus::Panes);
    // Even an action Rune delivers past the menu: Close's Click would move focus first.
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    rig.rt
        .update(|host, tx| heading_act(host, &close, true, tx));
    assert_eq!(
        focus(&rig),
        WorkspaceFocus::PaneAction(PaneHeaderAction::Close)
    );
}

/// VEN-C8 (eon-sb4zq): Rune's tree reads side-by-side columns' headings left to right,
/// whichever column is selected.
#[test]
fn rune_heading_accessibility_reads_columns_left_to_right() {
    for selected in ["p1", "p3"] {
        let mut rig = HeadingRig::new(busy_host(|| {}));
        let mut snapshot = heading_snapshot(2, 2, false, false);
        snapshot.tabs[0].selected_pane = Some(selected.into());
        let event = WorkspaceEvent::Response(Response::Snapshot(snapshot));
        rig.rt.state.app.handle_workspace(event);
        rig.frames(3);
        assert!(rig.attested());
        let (frame, tree) = (rig.bound(), rig.rt.accessibility_tree());
        let workspace = rig.rt.state.app.workspace_scene().unwrap();
        let lefts: Vec<_> = workspace.column_cards().map(|card| card.0.left).collect();
        let nodes: std::collections::HashMap<_, _> =
            tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
        let (mut pending, mut columns) = (vec![tree.tree.unwrap().root], Vec::new());
        while let Some(node) = pending.pop().map(|id| nodes[&id]) {
            pending.extend(node.children().iter().rev());
            let key = node.author_id().unwrap_or_default();
            if let Some(control) = frame.controls.iter().find(|c| c.target.key() == key) {
                let x = centre(control.rect).0;
                columns.push((
                    lefts.iter().filter(|&&left| left <= x).count(),
                    key.to_owned(),
                ));
            }
        }
        let read: Vec<_> = columns.iter().map(|(column, _)| *column).collect();
        assert!(
            read.contains(&1) && read.contains(&2),
            "{selected}: {columns:?}"
        );
        assert!(read.is_sorted(), "{selected} selected reads {columns:?}");
    }

    // Independent pane-heading, unavailable-action, disabled-zoom, and stack-close labels,
    // ordering, and Focus vs Click routing on the Rune heading path.
    use crate::{HeadingAction, PaneHeaderAction};
    use accesskit::{Action, Role};

    let mut rig = HeadingRig::new(busy_host(|| {}));
    let mut snap = heading_snapshot(3, 1, false, false);
    snap.tabs[0].selected_pane = Some("p2".into());
    snap.tabs[0].columns[0].panes[0].label = "p1  offline".into();
    snap.tabs[0].columns[0].panes[0].live = false;
    snap.tabs[0].columns[1].panes[0].label = "p2  Review · ../repo".into();
    snap.tabs[0].columns[1].panes[0].live = true;
    let extra = eon_workspace_protocol::v52::Pane {
        id: "p4".into(),
        label: "p4  unavailable".into(),
        pinned_name: None,
        tag: None,
        session: "s4".into(),
        endpoint: b"/tmp/p4.sock".to_vec(),
        live: false,
        attention: None,
    };
    snap.tabs[0].columns[2].panes.insert(0, extra);
    snap.tabs[0].columns[2].panes[1].label = "p3  unavailable".into();
    snap.tabs[0].columns[2].panes[1].live = false;
    snap.tabs[0].columns[2].expanded = "p3".into();
    let (ws, queued) = WorkspaceTransport::capture();
    rig.rt.state.app.workspace_transport = Some(ws);
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snap)));
    let _link = activate_a11y(&mut rig.rt);
    rig.rt.state.window_event(WindowEvent::Focused(true));
    rig.frames(4);
    assert!(rig.attested());
    let tree = rig.rt.accessibility_tree();
    let nodes: std::collections::HashMap<_, _> =
        tree.nodes.iter().map(|(id, node)| (*id, node)).collect();
    let mut order = Vec::new();
    let mut pending = vec![tree.tree.unwrap().root];
    while let Some(node) = pending.pop().map(|id| nodes[&id]) {
        pending.extend(node.children().iter().rev());
        if let Some(key) = node.author_id() {
            order.push((key.to_owned(), node));
        }
    }
    let find = |key: &str| {
        order
            .iter()
            .position(|(k, _)| k == key)
            .map(|pos| (pos, order[pos].1))
            .unwrap_or_else(|| panic!("missing heading {key}"))
    };
    assert_eq!(
        find(&HeadingTarget::Pane("p1".into()).key()).1.label(),
        Some("p1  offline")
    );
    assert_eq!(
        find(&HeadingTarget::Pane("p2".into()).key()).1.label(),
        Some("p2  Review · ../repo")
    );
    let close_p3 = HeadingTarget::PaneAction("p3".into(), PaneHeaderAction::Close);
    let zoom_p4 = HeadingTarget::PaneAction("p4".into(), PaneHeaderAction::Zoom);
    assert_eq!(
        find(&close_p3.key()).1.label(),
        Some("Close pane p3  unavailable")
    );
    assert_eq!(
        find(&zoom_p4.key()).1.label(),
        Some("Zoom pane p4  unavailable")
    );
    assert!(find(&zoom_p4.key()).1.supports_action(Action::Click));
    assert!(find(&zoom_p4.key()).1.supports_action(Action::Focus));

    // Columns read left-to-right with each Close Stack button grouped at the end of its column,
    // separating Focus from Click.
    let mut column_positions = Vec::new();
    for (index, (panes, expanded)) in [
        (vec!["p1"], "p1"),
        (vec!["p2"], "p2"),
        (vec!["p4", "p3"], "p3"),
    ]
    .into_iter()
    .enumerate()
    {
        for pane in panes {
            column_positions.push(find(&HeadingTarget::Pane(pane.into()).key()).0);
        }
        let close = HeadingTarget::Heading(HeadingAction::CloseStack(index));
        let key = close.key();
        let (close_pos, close_node) = find(&key);
        column_positions.push(close_pos);
        assert_eq!(close_node.role(), Role::Button);
        assert_eq!(
            close_node.label(),
            Some(format!("Close Stack {}", index + 1).as_str())
        );
        assert!(close_node.supports_action(Action::Click));
        assert!(close_node.supports_action(Action::Focus));
        assert!(rig.rt.accessibility_action(&key, Action::Focus, None));
        rig.frames(3);
        assert_eq!(
            rig.rt.state.app.workspace_focus,
            WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(index))
        );
        assert!(queued.try_recv().is_err(), "Focus does not dispatch close");
        assert!(rig.rt.accessibility_action(&key, Action::Click, None));
        rig.frame();
        assert_eq!(
            queued.try_recv().unwrap().0,
            Outgoing::Action(WorkspaceAction::CloseColumn {
                pane: expanded.into(),
                consent: None,
            })
        );
    }
    assert!(
        column_positions.windows(2).all(|w| w[0] < w[1]),
        "columns and Close Stack buttons read left to right: {column_positions:?}"
    );

    // A lone pane's Zoom button is disabled and ignores Click.
    let lone = heading_snapshot(1, 1, false, false);
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(lone)));
    rig.frames(4);
    assert!(rig.attested());
    let lone_tree = rig.rt.accessibility_tree();
    let zoom_p1 = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Zoom).key();
    let zoom_node = &lone_tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(zoom_p1.as_str()))
        .unwrap()
        .1;
    assert!(zoom_node.is_disabled());
    assert!(!zoom_node.supports_action(Action::Click));
}

#[test]
fn rune_hide_buttons_publish_their_bounds_and_route_actions() {
    use crate::HeadingAction::{HidePopup, HideSidebar};
    use accesskit::{Action, Rect, Role};
    use eon_workspace_protocol::v52::PopupTarget;

    for (action, label, snapshot, request) in [
        (
            HideSidebar,
            "Hide agent sidebar",
            heading_snapshot(1, 1, false, true),
            WorkspaceAction::SetSidebar { open: false },
        ),
        (
            HidePopup,
            "Hide popup Files",
            heading_snapshot(1, 1, true, false),
            WorkspaceAction::DismissPopup(PopupTarget {
                tab: "t1".into(),
                instance: "u1".into(),
            }),
        ),
    ] {
        let mut rig = HeadingRig::capturing_at(busy_host(|| {}), true, FULL);
        let (transport, queued) = WorkspaceTransport::capture();
        rig.rt.state.app.workspace_transport = Some(transport);
        rig.rt
            .state
            .app
            .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
        let _link = activate_a11y(&mut rig.rt);
        rig.rt.state.window_event(WindowEvent::Focused(true));
        rig.frames(4);
        assert!(rig.attested());

        let key = HeadingTarget::Heading(action).key();
        let tree = rig.rt.accessibility_tree();
        let (_, button) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(key.as_str()))
            .unwrap_or_else(|| panic!("missing {label} in Rune accessibility tree"));
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some(label));
        let workspace = rig.rt.state.app.workspace_scene().unwrap();
        let [left, top, right, bottom] = workspace
            .heading_action(action)
            .unwrap()
            .covered()
            .edges()
            .map(f64::from);
        assert_eq!(button.bounds(), Some(Rect::new(left, top, right, bottom)));

        assert!(button.supports_action(Action::Focus));
        assert!(rig.rt.accessibility_action(&key, Action::Focus, None));
        rig.frames(3);
        assert_eq!(ax_focus(&rig.rt).as_deref(), Some(key.as_str()));
        assert!(queued.try_recv().is_err());
        assert!(button.supports_action(Action::Click));
        assert!(rig.rt.accessibility_action(&key, Action::Click, None));
        rig.frame();
        assert_eq!(queued.try_recv().unwrap().0, Outgoing::Action(request));
    }
}

#[test]
fn rune_alerts_stay_assertive_beside_terminal_and_when_standalone() {
    use accesskit::{Live, Role};

    // Standalone window with terminal and a notice: terminal stays exposed beside assertive alert.
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.app.initial_scale_pending = false;
    host.apply_geometry(NATIVE);
    let _peer = Transport::capture_next();
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    let _link = activate_a11y(&mut rt);
    rt.frame(0.0);
    let window = rt.state.rune_window().unwrap();
    let viewport = window.layout.borrow().selected().unwrap().viewport;
    let metrics = rt.state.app.window.as_ref().unwrap().renderer.metrics();
    let size = surface_size(rect_screen(viewport), metrics).unwrap();
    rt.state
        .app
        .handle_transport(TransportEvent::Server(ServerMessage::Attached));
    rt.state
        .app
        .handle_transport(TransportEvent::Server(ServerMessage::Frame(Box::new(
            text_frame("shell", "terminal-content", (size.cols, size.rows)),
        ))));
    rt.state.app.render_notice = Some("renderer failure".into());
    let id = prepare(&mut rt.state);
    assert!(id.revision.is_some());
    present_at(&mut rt.state, native_slot(), id);
    rt.invalidate();
    rt.frame(0.0);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Terminal && n.label() == Some("shell"))
    );
    // VEN-C1 records the native text gap, so check the painted text and its canonical data.
    assert!(
        rt.state
            .app
            .window
            .as_ref()
            .unwrap()
            .renderer
            .test_has_drawn_text("terminal-content")
    );
    assert_eq!(
        rt.state
            .app
            .terminal
            .model
            .current_scene()
            .unwrap()
            .accessible_text()
            .trim(),
        "terminal-content"
    );
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.role() == Role::Alert
            && n.label() == Some("renderer failure")
            && n.live() == Some(Live::Assertive)
    }));

    // Standalone window after Orbit loss: no workspace and no terminal, assertive alert stays.
    rt.state.app.render_notice = None;
    rt.state
        .app
        .handle_transport(TransportEvent::Lost("drop".into()));
    let id = prepare(&mut rt.state);
    assert!(id.revision.is_none());
    present_at(&mut rt.state, native_slot(), id);
    rt.invalidate();
    rt.frame(0.0);
    let lost = rt.accessibility_tree();
    assert!(lost.nodes.iter().all(|(_, n)| n.role() != Role::Terminal));
    assert!(
        lost.nodes
            .iter()
            .all(|(_, n)| n.label() != Some("Eon session tabs"))
    );
    assert!(
        lost.nodes.iter().any(|(_, n)| {
            n.role() == Role::Alert
                && n.label() == Some("Orbit connection lost: drop")
                && n.live() == Some(Live::Assertive)
        }),
        "alerts: {:?}",
        lost.nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Alert)
            .map(|(_, n)| (n.label(), n.value(), n.live()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_tooltip_taking_the_pill_keeps_the_hovered_hide_attested() {
    use crate::HeadingAction;

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(1, 2, true, false),
        )));
    let (peer, stream) = scroll_back(&mut rig.rt.state, "hide-pill");
    rig.rt.state.window_event(WindowEvent::Focused(true));
    rig.rt.state.window_event(WindowEvent::CursorEntered {
        device_id: DeviceId::dummy(),
    });
    rig.frames(3);
    assert!(rig.attested());
    let pill = |rig: &HeadingRig| {
        let frame = rig.bound();
        let pill = frame
            .controls
            .iter()
            .find(|control| control.target == HeadingTarget::ReturnToLive);
        pill.map(|pill| (pill.state, pill.rect))
    };
    let (state, pill_rect) = pill(&rig).unwrap();
    assert_eq!(state, headings::ControlState::Interactive);
    let label = control(&rig.bound(), &HeadingTarget::ReturnToLive).label;
    let pill_button = |rig: &HeadingRig| {
        let tree = rig.rt.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.role() == accesskit::Role::Button && node.label() == Some(label.as_str())
        })
    };
    assert!(pill_button(&rig));
    let hide = control(
        &rig.bound(),
        &HeadingTarget::Heading(HeadingAction::HidePopup),
    );
    let (x, y) = centre(hide.rect);
    rig.rt.state.window_event(WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(f64::from(x), f64::from(y)),
    });
    rig.frame();
    rig.frame();
    let binding = rig.rt.state.rune_window().unwrap().heading_binding.get();
    // A stationary pointer: the tooltip keeps the pill out of input (its capture drops it, a
    // narrowing), and Hide stays hovered, attested and live with no rebind.
    for _ in 0..6 {
        rig.frame();
        assert!(rig.attested());
        let renderer = &rig.rt.state.app.window.as_ref().unwrap().renderer;
        assert_eq!(
            renderer.heading_visual(&hide.target, true),
            headings::HOVERED
        );
        assert!(pill(&rig).is_none_or(|(state, _)| state == headings::ControlState::Inert));
        assert!(!pill_button(&rig), "Rune kept the covered pill a button");
    }
    assert_eq!(
        rig.rt.state.rune_window().unwrap().heading_binding.get(),
        binding
    );
    let scene = rig.rt.state.app.workspace_scene().unwrap();
    let native = &rig.rt.state.app.window.as_ref().unwrap().native;
    assert_eq!(
        native.workspace_hit(&scene, x, y),
        Some(WorkspaceHit::HeadingAction(HeadingAction::HidePopup))
    );
    // Off Hide the tooltip goes, the pill acts again, and its click returns to live.
    let (x, y) = centre(pill_rect);
    rig.rt.state.window_event(WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(f64::from(x), f64::from(y)),
    });
    rig.frames(3);
    assert!(rig.attested());
    assert_eq!(
        pill(&rig),
        Some((headings::ControlState::Interactive, pill_rect))
    );
    // A redraw nothing invalidated still shows what the last capture bound.
    rig.draw(None, false);
    assert!(pill_button(&rig), "Rune left the uncovered pill inert");
    left(&mut rig.rt.state, ElementState::Pressed);
    left(&mut rig.rt.state, ElementState::Released);
    let deadline = Instant::now() + PEER_TIMEOUT;
    while OrbitPeer::read(&stream) != ClientMessage::ReturnToLive {
        assert!(Instant::now() < deadline, "the pill click returns to live");
    }
    // Back at live output the pill leaves Rune's view and tree on the redraw after the capture
    // dropped it, and the headings stay attested.
    scroll(&peer, &stream, &mut rig.rt.state, 1, 0, false);
    rig.frame();
    assert_eq!(pill(&rig), None);
    rig.draw(None, false);
    assert!(rig.attested());
    assert!(
        !pill_button(&rig),
        "Rune kept the pill after returning to live"
    );
    // A snapshot that closes the popup takes its Hide out of hit testing before any rebind.
    rig.rt
        .state
        .app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(1, 2, false, false),
        )));
    let scene = rig.rt.state.app.workspace_scene().unwrap();
    let hide = HeadingTarget::Heading(HeadingAction::HidePopup);
    assert_eq!(super::super::heading_hit(&scene, &hide), None);
}

/// Device loss keeps the Rune headings: a replacement renderer captures them again and a frame
/// attests that capture, while a non-sRGB replacement target is refused.
#[test]
fn device_loss_rebuilds_the_rune_headings() {
    let mut rig = HeadingRig::new(busy_host(|| {}));
    for format in [
        rune::render::OFFSCREEN_FORMAT_LINEAR,
        wgpu::TextureFormat::Rgba8Unorm,
    ] {
        rig.frames(3);
        assert!(
            rig.attested(),
            "the headings never attested before the loss to {format:?}"
        );
        assert_eq!(Some(rig.bound()), window_headings(&rig.rt.state));
        rig.lose_device(format);
    }
    rig.frame();
    let refusal = "Rune draws heading controls only on an sRGB target";
    assert_eq!(rig.rt.state.failure.get().as_deref(), Some(refusal));
}

/// I9: once the headings attest, unchanged inputs request no redraw: no poll, frame or frame
/// receipt invalidates the view, and the compositor does not animate.
#[test]
fn idle_headings_request_no_redraw() {
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frames(4);
    let commits = rig.rt.stats.commits;
    for _ in 0..3 {
        assert!(rig.attested());
        assert_eq!(
            rig.rt.stats.commits, commits,
            "an idle frame rebuilt the view"
        );
        assert!(!rig.compositor.animating(), "an idle frame animated");
        assert!(
            !rig.rt.update_if(|host, tx| poll(host, 0.0, tx)),
            "an idle poll asked for a redraw"
        );
        rig.render(false);
        let reported = rig.rt.state.frames.report(FrameOutcome::Drawn, None);
        assert!(
            !reported || !rig.rt.update_if(Host::receive_frame),
            "an idle frame receipt asked for a redraw"
        );
    }
}

/// Attaches an Orbit peer to the host's selected terminal, one row back from live output; the
/// peer's stream reads what the host sends.
fn scroll_back(host: &mut Host, name: &str) -> (Peer, UnixStream) {
    let peer = Peer::new(host, name);
    let stream = peer.orbit.accept();
    scroll(&peer, &stream, host, 0, 1, false);
    (peer, stream)
}

/// Sends fixture `step` to the attached terminal `rows` rows back from live output, as the next
/// revision, with every cell selected or none; it answers a pending scroll, which commits it.
fn scroll(peer: &Peer, stream: &UnixStream, host: &mut Host, step: usize, rows: u64, select: bool) {
    let app = &host.app;
    let window = app.window.as_ref().unwrap();
    let screen = window.grid_screen().unwrap();
    let mut grid = grid_fixture(
        step,
        surface_size(screen, window.renderer.metrics()).unwrap(),
    );
    let Some(ServerMessage::Frame(frame)) = grid.last_mut() else {
        unreachable!()
    };
    frame.scroll_position.history_rows = 10;
    frame.scroll_position.rows_from_live = rows;
    let scene = app.terminal.model.current_scene();
    let revision = scene.map_or(0, |scene| scene.revision) + 1;
    frame.revision = revision;
    // Selected content hides the pill.
    for cell in frame.rows.iter_mut().flat_map(|row| &mut row.cells) {
        cell.style.selected = select;
    }
    if let Some(PendingViewportRequest::Scroll { rows, .. }) = app.terminal.pending_viewport {
        let Some(ServerMessage::Frame(frame)) = grid.pop() else {
            unreachable!()
        };
        let next = preview_rows(frame.dimensions.cols, frame.rows[..1].to_vec());
        grid.push(ServerMessage::ScrollOutcome(
            session::ScrollOutcome::Viewport {
                requested_rows: rows,
                applied_rows: rows,
                next,
                frame,
            },
        ));
    }
    peer.send(stream, host, grid, |host| {
        let scene = host.app.terminal.model.current_scene();
        scene.is_some_and(|scene| scene.revision == revision)
    });
}

/// VEN-C7 on the Rune path, unfocused: the terminal describes its committed scrollback distance,
/// and one return action leads back, from the pill Venus paints (at scale 2) or a hosted heading.
#[test]
fn scrollback_is_accessible_on_the_rune_path() {
    use accesskit::Action::Click;

    let standalone = || {
        let mut rig =
            HeadingRig::capturing(host(&["orbit.sock"], "stdin-ready-focus-v2", || {}), false);
        let scale = 2.0;
        rig.rt.state.apply_geometry(Geometry { scale, ..NATIVE });
        rig.rt.set_viewport((480.0, 300.0), 2.0);
        (rig, "10:0".to_owned())
    };
    let workspace = || {
        let mut rig = HeadingRig::new(busy_host(|| {}));
        let app = &mut rig.rt.state.app;
        app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(1, 2, true, false),
        )));
        // A bar reading would repaint the workspace, which rebuilds the tree by itself.
        app.bar_items.clear();
        (rig, HeadingTarget::ReturnToLive.key())
    };
    for (venus_pill, (mut rig, key)) in [(true, standalone()), (false, workspace())] {
        let _link = activate_a11y(&mut rig.rt);
        let (peer, stream) = scroll_back(&mut rig.rt.state, &format!("pill-{venus_pill}"));
        rig.frames(3);
        let at = |rig: &mut HeadingRig, rows, selected| {
            scroll(&peer, &stream, &mut rig.rt.state, 1, rows, selected);
            rig.frames(3);
        };
        // The returns that reach Orbit before a marker sent after a few more frames.
        let returned = |rig: &mut HeadingRig| {
            rig.frames(3);
            assert!(rig.rt.state.app.send(ClientMessage::Hello));
            let mut returns = 0;
            loop {
                match OrbitPeer::read(&stream) {
                    ClientMessage::Hello => return returns,
                    ClientMessage::ReturnToLive => returns += 1,
                    _ => {}
                }
            }
        };
        // The terminal alone carries the distance; no alert or other node repeats it.
        let described = |rig: &HeadingRig| {
            let tree = rig.rt.accessibility_tree();
            let nodes = || tree.nodes.iter().map(|(_, node)| node);
            let says = |node: &accesskit::Node, what: &str| {
                let mut texts = [node.label(), node.description()].into_iter().flatten();
                texts.any(|text| text.contains(what))
            };
            assert!(!nodes().any(|node| node.role() == accesskit::Role::Alert && says(node, "↓")));
            let mut nodes = nodes().filter(|node| says(node, "Scrollback"));
            let node = nodes.next()?;
            assert!(nodes.next().is_none());
            assert_eq!(node.role(), accesskit::Role::Terminal);
            node.description().map(str::to_owned)
        };
        let returns = |rig: &HeadingRig| {
            let tree = rig.rt.accessibility_tree();
            let nodes = tree.nodes.iter().map(|(_, node)| node);
            nodes
                .filter(|node| node.label() == Some("Return to live output"))
                .map(|node| {
                    assert_eq!(node.role(), accesskit::Role::Button);
                    assert!(node.supports_action(Click));
                    (node.author_id().map(str::to_owned), node.bounds())
                })
                .collect::<Vec<_>>()
        };
        let one_return = |rig: &HeadingRig| {
            let [(id, bounds)] = returns(rig).try_into().unwrap();
            assert_eq!(id, Some(key.clone()));
            let bounds = bounds.map(|b| [b.x0, b.y0, b.x1, b.y1]);
            if venus_pill {
                let window = rig.rt.state.app.window.as_ref().unwrap();
                let renderer = &window.renderer;
                let pill = renderer
                    .presented_scrollback_rect()
                    .expect("Venus paints the pill");
                // Rune bounds are logical: the physical pill over the scale.
                let edges = [pill.left, pill.top, pill.right(), pill.bottom()];
                let want = edges.map(|edge| f64::from(edge) / window.scale_factor);
                assert_eq!(bounds, Some(want));
            }
            bounds
        };
        let inputs = |rig: &HeadingRig| {
            let painted = rig.rt.state.frames.painted.borrow();
            let view = painted.as_ref().unwrap();
            let workspace = view.workspace.as_ref().map(Rc::as_ptr);
            (workspace, view.focus, view.status.clone())
        };
        let distance =
            |rows| format!("Scrollback: ↓ {rows} above live output (committed display rows)");
        assert_eq!(described(&rig), Some(distance("1 row")));
        let first = one_return(&rig);
        let before = inputs(&rig);
        at(&mut rig, 3, false);
        // Nothing else the bridge watches moved: the committed distance alone rebuilt the tree.
        assert_eq!(inputs(&rig), before);
        assert_eq!(described(&rig), Some(distance("3 rows")));
        let moved = one_return(&rig);
        assert!(!venus_pill || moved != first);
        if venus_pill {
            // A new scale moves the pill under the same label.
            rig.rt.state.apply_geometry(NATIVE);
            rig.rt.set_viewport((960.0, 600.0), 1.0);
            rig.frames(3);
            at(&mut rig, 3, false);
            assert_eq!(described(&rig), Some(distance("3 rows")));
            assert_ne!(one_return(&rig), moved);
        }
        // The terminal and its return actions, by the IDs a reader holds.
        let ids = |rig: &HeadingRig| {
            let tree = rig.rt.accessibility_tree();
            let nodes = tree.nodes.iter().filter(|(_, node)| {
                node.role() == accesskit::Role::Terminal
                    || node.label() == Some("Return to live output")
            });
            nodes.map(|(id, _)| *id).collect::<Vec<_>>()
        };
        let kept = (rig.rt.state.app.presentation.epoch, ids(&rig));
        assert_eq!(kept.1.len(), 2);
        // A committed scroll keeps the painted tree, its actions inert, until its frame lands.
        let app = &mut rig.rt.state.app;
        app.terminal.pending_viewport = Some(PendingViewportRequest::Scroll {
            rows: 1,
            cancelled: false,
        });
        scroll(&peer, &stream, &mut rig.rt.state, 1, 2, false);
        rig.poll();
        rig.render(false);
        assert_eq!(described(&rig), Some(distance("3 rows")));
        // The next frame runs this click before the receipt lands, and it sends nothing.
        assert!(rig.rt.accessibility_action(&key, Click, None));
        rig.render(false);
        assert_eq!(described(&rig), Some(distance("3 rows")));
        assert_eq!(returns(&rig).len(), 1);
        report_drawn(&mut rig.rt);
        rig.frames(3);
        assert_eq!(described(&rig), Some(distance("2 rows")));
        // The scroll moved the epoch; the nodes it did not replace keep their IDs.
        assert_ne!(rig.rt.state.app.presentation.epoch, kept.0);
        assert_eq!(ids(&rig), kept.1);
        one_return(&rig);
        assert_eq!(returned(&mut rig), 0, "the click before the receipt");
        // Selection hides the pill and its action; the distance stays.
        at(&mut rig, 2, true);
        assert_eq!(described(&rig), Some(distance("2 rows")));
        assert!(returns(&rig).is_empty());
        at(&mut rig, 2, false);
        assert!(rig.rt.accessibility_action(&key, Click, None));
        assert_eq!(returned(&mut rig), 1, "{key} returns to live once");
        if venus_pill {
            let renderer = &rig.rt.state.app.window.as_ref().unwrap().renderer;
            let (x, y) = centre(renderer.presented_scrollback_rect().unwrap());
            rig.rt.state.window_event(WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: PhysicalPosition::new(f64::from(x), f64::from(y)),
            });
            left(&mut rig.rt.state, ElementState::Pressed);
            left(&mut rig.rt.state, ElementState::Released);
            assert_eq!(returned(&mut rig), 1, "the pill click returns to live once");
        }
        at(&mut rig, 0, false);
        assert_eq!(described(&rig), None);
        assert!(returns(&rig).is_empty());
        assert!(!rig.rt.accessibility_action(&key, Click, None));
    }
}

#[test]
fn unfocused_terminal_title_change_updates_accesskit_node_name() {
    use accesskit::Role;
    let mut rig = HeadingRig::new(busy_host(|| {}));
    let _link = activate_a11y(&mut rig.rt);
    let app = &mut rig.rt.state.app;
    let snap = heading_snapshot(2, 1, false, false);
    app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snap)));
    app.bar_items.clear();
    app.terminal.transport = None;
    app.column_views[0].transport = None;
    app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
    rig.settle();
    let win = rig.rt.state.app.window.as_ref().unwrap();
    let g = surface_size(win.grid_screen().unwrap(), win.renderer.metrics()).unwrap();
    let slots = win.native.layout.borrow().slots.clone();
    assert!(slots.len() == 2 && slots.iter().all(|s| s.clip.is_some()));
    let step = |rig: &mut HeadingRig, rev, title, text, want: (bool, u64)| {
        let mut f = text_frame(title, text, (g.cols, g.rows));
        f.revision = rev;
        let msg = TransportEvent::Server(ServerMessage::Frame(Box::new(f)));
        rig.rt.state.app.handle_transport(msg);
        rig.poll();
        let (rebuilt, commits) = (rig.draw(None, false), rig.rt.stats.commits);
        rig.settle();
        let ns = rig.rt.accessibility_tree().nodes;
        let (id, n) = ns.iter().find(|x| x.1.role() == Role::Terminal).unwrap();
        assert_eq!(n.label(), Some(title));
        assert_eq!((rebuilt, rig.rt.stats.commits - commits), want);
        *id
    };
    let id = step(&mut rig, 1, "alpha", "line 1", (true, 1));
    assert_eq!(step(&mut rig, 2, "beta", "line 1", (true, 1)), id);
    assert_eq!(step(&mut rig, 3, "beta", "line 2", (false, 0)), id);
    rig.rt.state.window_event(WindowEvent::Focused(true));
    rig.rt.state.app.set_workspace_focus(WorkspaceFocus::Panes);
    rig.settle();
    assert_eq!(step(&mut rig, 4, "gamma", "line 2", (true, 1)), id);
}

/// What each heading press asks Eon for: a title focuses its own pane, Close closes the pane
/// it belongs to, a Stack Close first asks without consent, and a release away from the
/// pressed control asks nothing.
#[test]
fn heading_presses_send_eon_their_own_requests() {
    use crate::transport::tests::{FakeEon, TestSocket};
    use crate::{HeadingAction, PaneHeaderAction};
    use eon_workspace_protocol::v52::{Action as WorkspaceAction, WorkspaceAction as CommonAction};
    use std::os::unix::net::UnixListener;

    let socket = TestSocket::new();
    // Private, and within macOS's 104-byte socket paths under a long Nix TMPDIR.
    let private_root = socket.path.parent().unwrap();
    assert_eq!(
        private_root.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(socket.path.as_os_str().len() - std::env::temp_dir().as_os_str().len() < 40);
    let mut eon = FakeEon::new(UnixListener::bind(&socket.path).unwrap());
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.rt.state.app.workspace_transport = Some(WorkspaceTransport::start_with_refresh(
        socket.path.clone(),
        Duration::from_secs(30),
        || {},
    ));
    eon.answer_refresh(&heading_snapshot(2, 2, false, false));
    rig.rt.state.window_event(WindowEvent::Focused(true));
    rig.rt.state.window_event(WindowEvent::CursorEntered {
        device_id: DeviceId::dummy(),
    });
    let show = |rig: &mut HeadingRig, snapshot| {
        rig.rt
            .state
            .app
            .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
        rig.frames(3);
        assert!(rig.attested());
    };
    let point = |rig: &mut HeadingRig, target: &HeadingTarget| {
        let (x, y) = centre(control(&rig.bound(), target).rect);
        rig.rt.state.window_event(WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(f64::from(x), f64::from(y)),
        });
        // A hover shows a reserved button: its capture rebinds, then attests.
        rig.frames(3);
    };
    let press = |rig: &mut HeadingRig, target: &HeadingTarget, release: &HeadingTarget| {
        point(rig, target);
        left(&mut rig.rt.state, ElementState::Pressed);
        rig.frame();
        point(rig, release);
        left(&mut rig.rt.state, ElementState::Released);
        rig.frame();
    };
    let click = |rig: &mut HeadingRig, target: &HeadingTarget| press(rig, target, target);
    let snapshot = heading_snapshot(2, 2, false, false);
    show(&mut rig, snapshot);
    let title = HeadingTarget::Pane("p1".into());
    let close = HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close);
    let focus = WorkspaceAction::Workspace(CommonAction::FocusId("p1".into()));
    click(&mut rig, &title);
    assert_eq!(eon.exchange().1, focus);
    // Pressed on the selected pane's Close, released on p1's title: neither acts.
    let selected_close = HeadingTarget::PaneAction("p3".into(), PaneHeaderAction::Close);
    press(&mut rig, &selected_close, &title);
    click(&mut rig, &title);
    assert_eq!(eon.exchange().1, focus);
    // The unselected pane's Close, hidden but in the tree, closes that pane.
    assert!(
        rig.rt
            .accessibility_action(&close.key(), accesskit::Action::Click, None)
    );
    rig.frame();
    assert_eq!(
        eon.exchange().1,
        WorkspaceAction::ClosePane { pane: "p1".into() }
    );
    // A Stack Close asks Runtime first, with no consent.
    let stack = heading_snapshot(4, 2, false, false);
    let expected =
        crate::application::heading_request(&stack, HeadingAction::CloseStack(0)).unwrap();
    show(&mut rig, stack);
    click(
        &mut rig,
        &HeadingTarget::Heading(HeadingAction::CloseStack(0)),
    );
    let request = eon.exchange().1;
    assert!(matches!(
        request,
        WorkspaceAction::CloseColumn { consent: None, .. }
    ));
    assert_eq!(request, expected);
}

#[test]
fn heading_hover_and_press_redraw_rune_without_a_venus_rebuild() {
    use crate::PaneHeaderAction;

    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    let frame = rig.bound();
    fn renderer(rig: &HeadingRig) -> &Renderer {
        &rig.rt.state.app.window.as_ref().unwrap().renderer
    }
    let rebuilds = |rig: &HeadingRig| renderer(rig).grid_rebuilds;
    let point = |rig: &mut HeadingRig, (x, y): (f32, f32)| {
        rig.rt.state.window_event(WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(f64::from(x), f64::from(y)),
        });
        rig.frame();
    };
    rig.rt.state.window_event(WindowEvent::Focused(true));
    rig.rt.state.window_event(WindowEvent::CursorEntered {
        device_id: DeviceId::dummy(),
    });
    rig.frame();
    // What Rune drew of a control last frame: its instances, by its mark.
    let drawn = |rig: &HeadingRig, target: &HeadingTarget| {
        let index = frame.controls.iter().position(|c| &c.target == target);
        let mark = headings::HEADING_MARK_BASE + index.unwrap() as u32;
        let instances = rig.rt.instances.iter().zip(&rig.rt.marks);
        format!(
            "{:?}",
            instances.filter(|&(_, &m)| m == mark).collect::<Vec<_>>()
        )
    };
    let title = control(&frame, &HeadingTarget::Pane("p1".into()));
    // The selected title's ring follows keyboard focus into the pane titles and back.
    let focus = rig.rt.state.app.workspace_focus;
    let ringed = |rig: &mut HeadingRig, focus| {
        rig.rt.state.app.set_workspace_focus(focus);
        rig.frame();
        rig.frame();
        drawn(rig, &title.target)
    };
    let unringed = ringed(&mut rig, WorkspaceFocus::Terminal);
    assert_ne!(
        ringed(&mut rig, WorkspaceFocus::Panes),
        unringed,
        "Rune kept the focused title unringed"
    );
    ringed(&mut rig, focus);
    let before = rebuilds(&rig);
    let rest = drawn(&rig, &title.target);
    point(&mut rig, centre(title.rect));
    assert_eq!(
        renderer(&rig).heading_visual(&title.target, true),
        headings::HOVERED
    );
    assert_ne!(
        drawn(&rig, &title.target),
        rest,
        "Rune kept drawing the hovered title at rest"
    );
    rig.frames(3);
    assert_eq!(
        rebuilds(&rig),
        before,
        "a title hover or idle frame rebuilt Venus"
    );
    assert!(Arc::ptr_eq(&frame, &rig.bound()));
    assert!(rig.attested());
    // The only pane's Close: pressed while held, and its release asks for the final close.
    let close = control(
        &frame,
        &HeadingTarget::PaneAction("p1".into(), PaneHeaderAction::Close),
    );
    point(&mut rig, centre(close.rect));
    let hovered = drawn(&rig, &close.target);
    left(&mut rig.rt.state, ElementState::Pressed);
    rig.frame();
    assert_eq!(
        renderer(&rig).heading_visual(&close.target, true),
        headings::PRESSED
    );
    assert_ne!(
        drawn(&rig, &close.target),
        hovered,
        "Rune kept drawing the pressed Close as hovered"
    );
    assert!(rig.rt.state.app.dialog.is_none());
    left(&mut rig.rt.state, ElementState::Released);
    rig.frame();
    assert!(
        rig.rt.state.app.dialog.is_some(),
        "the last pane's Close asks first"
    );
}

/// A tab of `count` two-pane columns, with a shown popup and the Agents sidebar as asked.
fn heading_snapshot(
    count: usize,
    per_column: usize,
    popup: bool,
    sidebar: bool,
) -> eon_workspace_protocol::v52::Snapshot {
    use eon_workspace_protocol::v52::{Column, Sidebar};
    let mut snapshot = busy_window_snapshot(b"/tmp/unused-rune-peer.sock".to_vec());
    snapshot.sidebar = if sidebar {
        Sidebar::Open
    } else {
        Sidebar::Closed
    };
    snapshot.busy = None;
    snapshot.running = None;
    let pane = snapshot.tabs[0].columns[0].panes[0].clone();
    let tab = &mut snapshot.tabs[0];
    tab.columns = (0..count.max(1))
        .map(|index| {
            let panes = (0..per_column)
                .map(|offset| {
                    let id = format!("p{}", index * per_column + offset + 1);
                    eon_workspace_protocol::v52::Pane {
                        label: id.clone(),
                        session: format!("s{}", index * per_column + offset + 1),
                        endpoint: format!("/tmp/unused-rune-{id}.sock").into_bytes(),
                        id,
                        ..pane.clone()
                    }
                })
                .collect::<Vec<_>>();
            let expanded = panes[0].id.clone();
            Column { panes, expanded }
        })
        .collect();
    tab.selected_pane = tab.columns.last().map(|column| column.expanded.clone());
    if popup {
        show_test_popup(&mut snapshot);
    }
    snapshot
}

/// I1, I8 and I10 after a frame: heading points resolve only through the attested capture, and
/// an attested capture drew exactly where it says.
fn check_heading_frame(rig: &HeadingRig, context: &dyn Fn() -> String) {
    let host = &rig.rt.state;
    let native = host.rune_window().unwrap();
    let Some(workspace) = host.app.workspace_scene() else {
        return;
    };
    let bound = native.headings.borrow();
    let attested = native.drawn.get() & (1 << HEADINGS) != 0;
    if attested {
        assert_eq!(
            headings::attest(&bound, &rig.rt.instances, &rig.rt.marks),
            Ok(()),
            "{}",
            context()
        );
    }
    // I8: a shown pane control stays inside the header viewport.
    let viewport = workspace.header_viewport;
    for control in &bound.frame.controls {
        let reserved = matches!(
            control.state,
            headings::ControlState::Reserved | headings::ControlState::Hidden
        );
        if matches!(
            control.target,
            HeadingTarget::Pane(_) | HeadingTarget::PaneAction(..)
        ) && !reserved
        {
            let rect = control.rect;
            assert!(
                rect.left >= viewport.left.round()
                    && rect.top >= viewport.top.round()
                    && rect.right() <= viewport.right().round()
                    && rect.bottom() <= viewport.bottom().round(),
                "{:?} at {rect:?} leaves {viewport:?}: {}",
                control.target,
                context()
            );
        }
    }
    let host_native = &host.app.window.as_ref().unwrap().native;
    for control in &bound.frame.controls {
        let rect = control.rect;
        for (x, y) in [
            centre(rect),
            (rect.left, rect.top),
            (rect.right() - 0.5, rect.bottom() - 0.5),
            (rect.right() + 0.5, rect.top),
        ] {
            let hit = host_native.workspace_hit(&workspace, x, y);
            let expected = attested
                .then(|| bound.frame.hit(x, y))
                .flatten()
                .and_then(|target| heading_hit(&workspace, target));
            let heading = matches!(
                hit,
                Some(
                    WorkspaceHit::Pane(_)
                        | WorkspaceHit::PaneAction(..)
                        | WorkspaceHit::HeadingAction(_)
                )
            );
            if heading || expected.is_some() {
                assert_eq!(
                    hit,
                    expected,
                    "{:?} at {x},{y}: {}",
                    control.target,
                    context()
                );
            }
        }
        // The plan's disjoint regions: at an attested control's centre, Rune's hit is the one
        // Winit's hit order finds there, ahead of the menu, tabs, drag region and hints.
        let acts = control.state == headings::ControlState::Interactive
            && !matches!(
                control.target,
                HeadingTarget::Title(_) | HeadingTarget::ReturnToLive
            );
        if attested && acts && !host.app.dialog_open() {
            let (x, y) = centre(rect);
            assert_eq!(
                host_native.workspace_hit(&workspace, x, y),
                workspace.hit_test(x, y),
                "{:?} against Winit's hit order: {}",
                control.target,
                context()
            );
        }
    }
}

/// I10 before a view: a hovered or pressed control is the attested target under the pointer.
fn check_heading_hover(rig: &HeadingRig, context: &dyn Fn() -> String) {
    let host = &rig.rt.state;
    let native = host.rune_window().unwrap();
    let Some(workspace) = host.app.workspace_scene() else {
        return;
    };
    let renderer = &host.app.window.as_ref().unwrap().renderer;
    let (x, y) = (host.app.cursor.x as f32, host.app.cursor.y as f32);
    let attested = native.attested_headings();
    for control in &native.headings.borrow().frame.controls {
        if renderer.heading_visual(&control.target, true) == headings::REST {
            continue;
        }
        let frame = attested
            .as_ref()
            .unwrap_or_else(|| panic!("{:?} hovered unattested: {}", control.target, context()));
        assert_eq!(
            frame
                .hit(x, y)
                .and_then(|target| heading_hit(&workspace, target)),
            heading_hit(&workspace, &control.target),
            "{:?} hovered away from the pointer: {}",
            control.target,
            context()
        );
    }
}

#[test]
fn seeded_heading_steps_keep_input_on_attested_controls() {
    use accesskit::Action;
    use eon_workspace_protocol::v52::{decode_response, encode_response};

    for seed in 0_u64..8 {
        let mut rig = HeadingRig::new(busy_host(|| {}));
        rig.rt.state.window_event(WindowEvent::Focused(true));
        rig.rt.state.window_event(WindowEvent::CursorEntered {
            device_id: DeviceId::dummy(),
        });
        rig.frame();
        let mut state = seed;
        let mut history: Vec<String> = Vec::new();
        let mut pressed = false;
        for _ in 0..32 {
            state = state
                .wrapping_mul(6364136223846793005_u64)
                .wrapping_add(1442695040888963407);
            let choice = (state >> 33) as usize;
            let frame = rig.bound();
            let control = frame
                .controls
                .get((choice >> 4) % frame.controls.len().max(1))
                .cloned();
            let before_attested = rig.attested();
            let before_dialog = rig.rt.state.app.dialog_open();
            let effects = |rig: &HeadingRig| {
                let app = &rig.rt.state.app;
                (app.workspace_focus, app.zoomed(), app.dialog.is_some())
            };
            let before = effects(&rig);
            let layout =
                |rig: &HeadingRig| rig.rt.state.rune_window().unwrap().layout.borrow().clone();
            let before_layout = layout(&rig);
            // The slot and overlay bits this step's frame must keep, unless the layout moved.
            let kept = rig.rt.state.rune_window().unwrap().drawn.get() & !(1 << HEADINGS);
            let (mut skip, mut shift, mut ax) = (None, false, None);
            match choice % 9 {
                0 => {
                    let (count, popup, sidebar) = (
                        1 + (choice >> 8) % 4,
                        (choice >> 10).is_multiple_of(3),
                        (choice >> 12) & 1 == 0,
                    );
                    // Nine panes overflow the selected column's header, so titles scroll out.
                    let per_column = if (choice >> 14) & 1 == 0 { 2 } else { 9 };
                    let bytes = encode_response(&Response::Snapshot(heading_snapshot(
                        count, per_column, popup, sidebar,
                    )))
                    .unwrap();
                    rig.rt.state.app.handle_workspace(WorkspaceEvent::Response(
                        decode_response(&bytes).unwrap(),
                    ));
                    history.push(format!(
                        "snapshot {count}x{per_column} popup={popup} sidebar={sidebar}"
                    ));
                }
                1 | 2 => {
                    let (x, y) = control.as_ref().map_or((480.0, 300.0), |control| {
                        let rect = control.rect;
                        match (choice >> 12) % 4 {
                            0 => centre(rect),
                            1 => (rect.left, rect.top),
                            2 => (rect.right() - 0.5, rect.bottom() - 0.5),
                            _ => (rect.right() + 0.5, rect.top),
                        }
                    });
                    rig.rt.state.window_event(WindowEvent::CursorMoved {
                        device_id: DeviceId::dummy(),
                        position: PhysicalPosition::new(f64::from(x), f64::from(y)),
                    });
                    history.push(format!("move {x},{y}"));
                }
                3 => {
                    pressed = !pressed;
                    let state = if pressed {
                        ElementState::Pressed
                    } else {
                        ElementState::Released
                    };
                    left(&mut rig.rt.state, state);
                    history.push(format!("{state:?}"));
                }
                4 => {
                    if let Some(control) = &control {
                        let action =
                            [Action::Click, Action::Focus, Action::Blur][(choice >> 8) % 3];
                        rig.rt
                            .accessibility_action(&control.target.key(), action, None);
                        ax = Some((control.clone(), action));
                        history.push(format!("ax {action:?} {:?}", control.target));
                    }
                }
                5 => {
                    let open = !rig.rt.state.app.window_menu.open;
                    rig.rt.state.app.set_window_menu(open);
                    history.push(format!("menu {open}"));
                }
                6 => {
                    skip = Some(FrameSkip::Covered);
                    history.push("covered".into());
                }
                7 => {
                    shift = true;
                    history.push("shifted capture".into());
                }
                _ => {
                    let scale = [1.0, 1.25, 1.5, 2.0][(choice >> 8) % 4];
                    rig.rt.state.apply_geometry(Geometry { scale, ..NATIVE });
                    rig.rt
                        .set_viewport((960.0 / scale as f32, 600.0 / scale as f32), scale as f32);
                    history.push(format!("scale {scale}"));
                }
            }
            let context = || format!("seed {seed}: {history:?}");
            rig.poll();
            check_heading_hover(&rig, &context);
            rig.draw(skip, shift);
            check_heading_frame(&rig, &context);
            // I1 for accessibility: an action the host may not admit has no effect.
            if let Some((control, _)) = ax
                && (!before_attested || before_dialog || !frame.admits(&control.target))
            {
                assert_eq!(
                    effects(&rig),
                    before,
                    "inadmissible AX acted: {}",
                    context()
                );
            }
            if shift {
                assert!(
                    !rig.attested(),
                    "a capture the view never drew attested: {}",
                    context()
                );
            }
            // I3: a heading rebind withdraws the heading bit at once and leaves the terminal
            // slots drawn, even before the frame's receipt. A new capture that only narrows
            // the bound one keeps it.
            let narrowed = narrows(&frame, &rig.bound());
            if !Arc::ptr_eq(&frame, &rig.bound()) && !narrowed {
                assert_eq!(
                    rig.rendered & (1 << HEADINGS),
                    0,
                    "a rebind kept the heading bit: {}",
                    context()
                );
            }
            if skip.is_none() && layout(&rig) == before_layout {
                assert_eq!(
                    rig.rendered & kept,
                    kept,
                    "a heading rebind withdrew the slots or overlay: {}",
                    context()
                );
            }
        }
        // Liveness: with the menu closed and the pointer released, the capture attests.
        if pressed {
            left(&mut rig.rt.state, ElementState::Released);
        }
        rig.rt.state.app.set_window_menu(false);
        for _ in 0..3 {
            if rig.rt.state.app.dialog.is_some() {
                escape(&mut rig.rt.state.app);
            }
        }
        rig.frames(4);
        assert!(rig.attested(), "seed {seed}: {history:?}");
        check_heading_frame(&rig, &|| format!("seed {seed} settled: {history:?}"));
    }
}

#[test]
fn enter_presses_a_heading_only_once_its_capture_attests() {
    use crate::{PaneHeaderAction, WorkspaceFocus};
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    rig.rt
        .state
        .app
        .set_workspace_focus(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
    rig.frame();
    let enter = |rig: &mut HeadingRig| {
        for state in [ElementState::Pressed, ElementState::Released] {
            rig.rt.state.app.handle_shortcut_key(&ShortcutKey {
                physical_key: PhysicalKey::Code(KeyCode::Enter),
                state,
                repeat: false,
            });
        }
    };
    // A capture the view never drew withdraws the heading keys until a frame attests again.
    rig.poll();
    rig.draw(None, true);
    assert!(!rig.attested());
    enter(&mut rig);
    assert!(
        !rig.rt.state.app.dialog_open(),
        "Enter pressed an unattested Close"
    );
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    enter(&mut rig);
    assert!(
        rig.rt.state.app.dialog_open(),
        "the last pane's Close asks first"
    );
}

#[test]
fn a_receipt_of_an_earlier_binding_certifies_no_heading() {
    let mut rig = HeadingRig::new(busy_host(|| {}));
    rig.frame();
    rig.frame();
    assert!(rig.attested());
    // A frame drew the bound capture; Venus binds another before its receipt arrives.
    rig.poll();
    rig.render(false);
    assert_ne!(rig.rendered & (1 << HEADINGS), 0);
    let mut next = (*rig.bound()).clone();
    next.controls[0].rect.left += 1.0;
    let window = rig.rt.state.rune_window().unwrap();
    assert_eq!(
        window.bind_headings(&Arc::new(next)),
        headings::Binding::Rebound
    );
    assert!(!rig.attested());
    let host = &mut rig.rt.state;
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
    assert!(
        !rig.attested(),
        "the earlier binding's receipt certified the new capture"
    );
    assert_ne!(
        rig.rt.state.rune_window().unwrap().drawn.get() & (1 << OVERLAY),
        0
    );
}

/// One P1-GPU row: the workspace, its keyboard focus, and what the terminal and pointer do.
#[derive(Clone, Copy)]
struct Parity {
    columns: usize,
    panes: usize,
    popup: bool,
    sidebar: bool,
    focus: Option<crate::WorkspaceFocus>,
    /// The selected terminal one row back from live output, so it shows its pill.
    scroll: bool,
    /// Where the pointer rests on a pane heading, if anywhere.
    pointer: Option<Pointer>,
    size: (u32, u32),
}

/// A pointer on a pane heading: on the first pane's disabled Zoom (which shows a tooltip) or
/// title, or pressing the selected pane's Close (only the selected pane shows its buttons).
#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    DisabledZoom,
    Title,
    PressedClose,
}

const PARITY: Parity = Parity {
    columns: 1,
    panes: 1,
    popup: false,
    sidebar: false,
    focus: None,
    scroll: false,
    pointer: None,
    size: (1280, 800),
};

/// The keyboard ring stroke pixels a frameless row may differ in (deviation D-ring): Rune
/// strokes the ring as an SDF border, Venus as row bands, and their curves anti-alias
/// differently. R1 measured 36 to 80; framed rows differ in none.
const RING_TOLERANCE: usize = 96;

/// The pixels of a row's rounded fills' curved ends (the pills') that may differ, for the same
/// reason as the ring (deviation D-ring). R2 measured 52 to 112, growing with the scale.
const CURVE_TOLERANCE: usize = 128;

/// The scales the parity rows run at. Both tolerances grow with the scale and hold at the
/// highest of these (desk 2026-12-01): a row above it fails rather than stretch them.
const PARITY_SCALES: [f64; 4] = [1.0, 1.25, 1.5, 2.0];

/// Polls, draws and reads back `count` frames, applying each receipt as Rune's post-present
/// hook does. The last frame's pixels.
fn present_frames(
    runtime: &mut rune::Runtime<Host>,
    readback: &mut Readback,
    count: usize,
) -> Vec<u8> {
    let mut pixels = Vec::new();
    for _ in 0..count {
        // As Rune polls and receives frames: the view rebuilds only when they ask for it.
        runtime.update_if(|host, tx| poll(host, 0.0, tx));
        runtime.frame(0.0);
        pixels = readback.rune(runtime);
        if runtime.state.frames.report(FrameOutcome::Drawn, None) {
            runtime.update_if(Host::receive_frame);
        }
    }
    pixels
}

/// One P1-GPU row: Rune's hosted headings against the full Venus painter on the same snapped
/// scene. Text runs are masked (their glyphs come from two rasterisers) and so are the
/// terminal slots, which `partitioned_workspace_pixels_match_the_full_venus_painter` owns.
/// Every other pixel must match, but for up to `ring_budget` keyboard ring stroke pixels and
/// [`CURVE_TOLERANCE`] pixels of rounded fill ends. Ink,
/// what a run adds to the same frame drawn without text, must lie inside its run's clip, and a
/// button glyph's must centre within one device pixel of Venus's. An error names what differed.
fn heading_parity(
    gpu: &rune::render::Gpu,
    look: crate::render::HostedLook,
    scale: f64,
    row: Parity,
    ring_budget: usize,
    name: &str,
) -> std::result::Result<(), String> {
    let highest = PARITY_SCALES[PARITY_SCALES.len() - 1];
    if scale > highest {
        return Err(format!(
            "{name}: scale {scale} is above {highest}, the highest the ring and curve tolerances hold at"
        ));
    }
    let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
    let size = row.size;
    let renderer = |fonts| {
        Renderer::hosted_with_look(
            gpu.device.clone(),
            gpu.queue.clone(),
            format,
            size,
            scale,
            fonts,
            look,
        )
        .unwrap()
    };
    let mut host = busy_host(|| {});
    let mut fonts = FontSetup::new(&FontSettings::default()).unwrap();
    let font = fonts.rune_dialog_font().unwrap();
    let mut candidate = renderer(fonts);
    candidate.enable_workspace_slots(None);
    candidate.enable_hosted_headings();
    host.app.window.as_mut().unwrap().renderer = candidate;
    host.rune_window().unwrap().dialog_font.replace(Some(font));
    host.app.initial_scale_pending = false;
    host.apply_geometry(Geometry {
        size,
        scale,
        has_output: true,
    });
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            heading_snapshot(row.columns, row.panes, row.popup, row.sidebar),
        )));
    if let Some(focus) = row.focus {
        host.app.set_workspace_focus(focus);
    }
    let _orbit = row.scroll.then(|| scroll_back(&mut host, name));
    let logical = (size.0 as f32 / scale as f32, size.1 as f32 / scale as f32);
    let mut runtime = rune::Runtime::new(host, view, logical, rune::Env::new(true, scale as f32));
    runtime.track_marks = true;
    runtime.set_srgb_blend(false);
    let mut readback = Readback::new(gpu, size, &runtime);
    // The first frame binds the capture; the next draws it.
    let mut preview = present_frames(&mut runtime, &mut readback, 3);
    let mut hovered = None;
    let mut pressed = None;
    if let Some(pointer) = row.pointer {
        use crate::PaneHeaderAction::{Close, Zoom};
        use headings::ControlState::{Disabled, Interactive};
        let frame = Arc::clone(&runtime.state.rune_window().unwrap().headings.borrow().frame);
        let (target, state) = match pointer {
            Pointer::DisabledZoom => (HeadingTarget::PaneAction("p1".into(), Zoom), Disabled),
            Pointer::Title => (HeadingTarget::Pane("p1".into()), Interactive),
            Pointer::PressedClose => {
                let selected = frame
                    .controls
                    .iter()
                    .find(|control| {
                        control.state == Interactive
                            && matches!(&control.target, HeadingTarget::PaneAction(_, Close))
                    })
                    .ok_or_else(|| format!("{name}: no shown Close"))?;
                (selected.target.clone(), Interactive)
            }
        };
        let control = frame
            .controls
            .iter()
            .find(|control| control.target == target)
            .ok_or_else(|| format!("{name}: no {}", target.key()))?;
        if control.state != state {
            return Err(format!("{name}: {} is {:?}", target.key(), control.state));
        }
        if let HeadingTarget::PaneAction(pane, Close) = &target {
            pressed = Some(pane.clone());
        }
        hovered = target.hover().map(|(focus, id)| (focus, id.to_owned()));
        let (x, y) = centre(control.rect);
        let host = &mut runtime.state;
        host.window_event(WindowEvent::Focused(true));
        host.window_event(WindowEvent::CursorEntered {
            device_id: DeviceId::dummy(),
        });
        host.window_event(WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(f64::from(x), f64::from(y)),
        });
        if pointer == Pointer::PressedClose {
            left(host, ElementState::Pressed);
        }
        preview = present_frames(&mut runtime, &mut readback, 3);
    }
    let native = runtime.state.rune_window().unwrap();
    if native.drawn.get() & (1 << HEADINGS) == 0 {
        return Err(format!("{name}: the headings never attested"));
    }
    let frame = Arc::clone(&native.headings.borrow().frame);
    let slots = native.layout.borrow().slots.clone();
    if row.scroll
        && !frame.controls.iter().any(|control| {
            control.target == HeadingTarget::ReturnToLive && control.floating == row.popup
        })
    {
        return Err(format!("{name}: no pill, floating {}", row.popup));
    }
    // The same frame without its text: ink is what text adds, whatever lies beneath it.
    let mut bare = (*frame).clone();
    for control in &mut bare.controls {
        control.text = None;
    }
    native
        .headings
        .replace(headings::Bound::new(Arc::new(bare)));
    runtime.invalidate();
    runtime.frame(0.0);
    let bare = readback.rune(&mut runtime);
    let app = &runtime.state.app;
    let mut parent = renderer(FontSetup::new(&FontSettings::default()).unwrap());
    let candidate = &app.window.as_ref().unwrap().renderer;
    parent.set_hovered_header(hovered);
    parent.set_pressed_pane_action(pressed.map(|pane| (pane, crate::PaneHeaderAction::Close)));
    if parent.header_interaction() != candidate.header_interaction() {
        return Err(format!(
            "{name}: the Venus painter's interaction {:?} is not the host's {:?}",
            parent.header_interaction(),
            candidate.header_interaction()
        ));
    }
    let expected = readback.venus(&mut parent, app, app.presentation.generation);
    let runs: Vec<_> = frame
        .controls
        .iter()
        .filter(|control| {
            !matches!(
                control.state,
                headings::ControlState::Reserved | headings::ControlState::Hidden
            )
        })
        .filter_map(|control| {
            let bounds = control.text.as_ref()?.bounds;
            // A button's glyph is centred in its target square; a title only needs ink.
            let square = control.surface.as_ref().map(|surface| surface.rect);
            Some((&control.target, bounds, square))
        })
        .collect();
    let inside = |rect: SceneRect, x: u32, y: u32| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        rect.contains(x, y)
    };
    let pixel = |image: &[u8], x: u32, y: u32| {
        let at = ((y * size.0 + x) * 4) as usize;
        [image[at], image[at + 1], image[at + 2], image[at + 3]]
    };
    let rings: Vec<(SceneRect, f32)> = frame
        .controls
        .iter()
        .filter_map(|control| control.surface.as_ref())
        .filter(|surface| surface.ring == Some(app.workspace_focus))
        .map(|surface| (surface.rect, surface.radius))
        .collect();
    let on_ring = |x: u32, y: u32| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        rings.iter().any(|&(ring, radius)| {
            let outside = |inset: f32| {
                x < ring.left + inset
                    || y < ring.top + inset
                    || x > ring.right() - inset
                    || y > ring.bottom() - inset
            };
            let corner = (x < ring.left + radius + 1.0 || x > ring.right() - radius - 1.0)
                && (y < ring.top + radius + 1.0 || y > ring.bottom() - radius - 1.0);
            !outside(-1.5) && (outside(1.5) || corner)
        })
    };
    // A rounded fill's curved ends, which the two rasterisers anti-alias differently too.
    let fills: Vec<(SceneRect, f32)> = frame
        .controls
        .iter()
        .filter_map(|control| control.surface.as_ref())
        .filter(|surface| surface.radius > 0.0 && surface.fill.iter().any(Option::is_some))
        .map(|surface| (surface.rect, surface.radius))
        .collect();
    let on_curve = |x: u32, y: u32| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        fills.iter().any(|&(fill, radius)| {
            x > fill.left - 1.5
                && y > fill.top - 1.5
                && x < fill.right() + 1.5
                && y < fill.bottom() + 1.5
                && (x < fill.left + radius + 1.0 || x > fill.right() - radius - 1.0)
                && (y < fill.top + radius + 1.0 || y > fill.bottom() - radius - 1.0)
        })
    };
    let floating: Vec<_> = frame
        .controls
        .iter()
        .filter(|control| control.floating)
        .map(|control| control.rect)
        .collect();
    let (mut ring_pixels, mut ring_delta) = (0, 0);
    let (mut curve_pixels, mut curve_delta) = (0, 0);
    let (mut different, mut stray) = (0, 0);
    let (mut first, mut first_stray) = (None, None);
    for y in 0..size.1 {
        for x in 0..size.0 {
            if runs.iter().any(|(_, bounds, _)| inside(*bounds, x, y)) {
                continue;
            }
            let rune = pixel(&preview, x, y);
            if rune != pixel(&bare, x, y) {
                stray += 1;
                first_stray.get_or_insert((x, y));
            }
            // A floating pill lies over a slot, and is compared.
            if slots
                .iter()
                .any(|slot| slot.clip.is_some_and(|clip| inside(clip, x, y)))
                && !floating.iter().any(|&rect| inside(rect, x, y))
            {
                continue;
            }
            let venus = pixel(&expected, x, y);
            if rune == venus {
                continue;
            }
            let delta = (0..4)
                .map(|channel| rune[channel].abs_diff(venus[channel]))
                .fold(0, u8::max);
            if on_ring(x, y) {
                ring_pixels += 1;
                ring_delta = ring_delta.max(delta);
            } else if on_curve(x, y) {
                curve_pixels += 1;
                curve_delta = curve_delta.max(delta);
            } else {
                different += 1;
                first.get_or_insert((x, y));
            }
        }
    }
    let mut problems = Vec::new();
    if different != 0 {
        problems.push(format!(
            "{different} unmasked pixels differ, first at {first:?}"
        ));
    }
    if stray != 0 {
        problems.push(format!(
            "{stray} pixels of text ink outside every run's clip, first at {first_stray:?}"
        ));
    }
    if curve_pixels > CURVE_TOLERANCE {
        problems.push(format!(
            "rounded fill ends differ in {curve_pixels} pixels (at most {curve_delta} per \
             channel), over the {CURVE_TOLERANCE} allowed"
        ));
    }
    if ring_pixels > ring_budget {
        problems.push(format!(
            "the ring stroke differs in {ring_pixels} pixels (at most {ring_delta} per \
             channel), over the {ring_budget} allowed"
        ));
    }
    // Each run's ink: present, and centred where Venus centres it.
    for (target, bounds, square) in &runs {
        let region = match square {
            Some(square) if !matches!(target, HeadingTarget::Pane(_)) => {
                square.intersection(*bounds).unwrap_or(*bounds)
            }
            _ => *bounds,
        };
        let centroid = |image: &[u8]| {
            let (left, top) = (region.left.ceil() as u32, region.top.ceil() as u32);
            let (right, bottom) = (
                region.right().floor() as u32,
                region.bottom().floor() as u32,
            );
            let (mut sum, mut count) = ((0.0, 0.0), 0.0);
            for y in top..bottom.min(size.1) {
                for x in left..right.min(size.0) {
                    if !on_ring(x, y) && pixel(image, x, y) != pixel(&bare, x, y) {
                        sum.0 += x as f64;
                        sum.1 += y as f64;
                        count += 1.0;
                    }
                }
            }
            (count > 0.0).then(|| (sum.0 / count, sum.1 / count))
        };
        match (centroid(&preview), centroid(&expected)) {
            (None, _) => problems.push(format!("{target:?} drew no ink")),
            (Some(_), None) if region != *bounds => {
                problems.push(format!("{target:?}: Venus drew no ink"));
            }
            (Some(rune), Some(venus))
                if region != *bounds
                    && ((rune.0 - venus.0).abs() > 1.0 || (rune.1 - venus.1).abs() > 1.0) =>
            {
                problems.push(format!(
                    "{target:?} ink centre {rune:.2?}, Venus {venus:.2?}"
                ));
            }
            _ => {}
        }
    }
    if let Some(dir) = std::env::var_os("EON_RUNE_PROOF_DIR") {
        for (host, pixels) in [("rune", &preview), ("winit", &expected)] {
            let path = PathBuf::from(&dir).join(format!("headings-{name}-{host}.png"));
            rune::render::write_png(&path, size.0, size.1, pixels).unwrap();
        }
    }
    if curve_pixels != 0 {
        eprintln!(
            "P1-GPU {name}: rounded fill ends differ in {curve_pixels} pixels, \
             at most {curve_delta} per channel"
        );
    }
    if ring_pixels != 0 {
        eprintln!(
            "P1-GPU {name}: the ring stroke differs in {ring_pixels} pixels, \
             at most {ring_delta} per channel"
        );
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!("{name}: {}", problems.join("; ")))
    }
}

#[test]
#[ignore = "needs an isolated Vulkan or Metal adapter, see venus/docs/DEVELOPMENT.md"]
fn rune_headings_match_the_venus_painter_outside_their_glyphs() {
    use crate::render::{HOSTED_LOOK, HostedLook, PanelHeading};
    use crate::{PaneHeaderAction, WorkspaceFocus};

    let gpu = rune::render::Gpu::headless();
    let looks = [
        (
            "connected",
            HostedLook {
                pane_frames: true,
                panel_heading: PanelHeading::Connected,
                ..HOSTED_LOOK
            },
            0,
        ),
        (
            "notch",
            HostedLook {
                pane_frames: true,
                panel_heading: PanelHeading::Notch,
                ..HOSTED_LOOK
            },
            0,
        ),
        ("frameless", HOSTED_LOOK, RING_TOLERANCE),
    ];
    let two = Parity {
        columns: 2,
        panes: 2,
        ..PARITY
    };
    let rows = [
        (
            "one-pane-zoom-tooltip",
            Parity {
                pointer: Some(Pointer::DisabledZoom),
                ..PARITY
            },
        ),
        (
            "hovered-title",
            Parity {
                pointer: Some(Pointer::Title),
                ..two
            },
        ),
        (
            "pressed-close",
            Parity {
                pointer: Some(Pointer::PressedClose),
                ..two
            },
        ),
        (
            "two-columns-ring",
            Parity {
                focus: Some(WorkspaceFocus::Panes),
                ..two
            },
        ),
        (
            "close-ring",
            Parity {
                focus: Some(WorkspaceFocus::PaneAction(PaneHeaderAction::Close)),
                ..two
            },
        ),
        (
            "header-pill",
            Parity {
                scroll: true,
                ..two
            },
        ),
        ("stack", Parity { columns: 4, ..two }),
        (
            "popup-floating-pill",
            Parity {
                panes: 2,
                popup: true,
                scroll: true,
                ..PARITY
            },
        ),
        (
            "sidebar-overflow",
            Parity {
                panes: 9,
                sidebar: true,
                ..PARITY
            },
        ),
        (
            "tiny",
            Parity {
                size: (640, 400),
                ..two
            },
        ),
    ];
    let mut failures = Vec::new();
    let mut passed = 0;
    for (look_name, look, ring_budget) in looks {
        for scale in PARITY_SCALES {
            for (row_name, row) in rows {
                let name = format!("{look_name}-{scale}-{row_name}");
                match heading_parity(&gpu, look, scale, row, ring_budget, &name) {
                    Ok(()) => passed += 1,
                    Err(problem) => failures.push(problem),
                }
            }
        }
    }
    // A scale above the tested ones fails instead of stretching the tolerances.
    let above = heading_parity(&gpu, HOSTED_LOOK, 2.5, two, RING_TOLERANCE, "above");
    if above.is_ok() {
        failures.push("a row above the highest tested scale passed".to_owned());
    }
    eprintln!(
        "P1-GPU heading rows: {passed} passed, {} failed",
        failures.len()
    );
    for failure in &failures {
        eprintln!("P1-GPU {failure}");
    }
    assert!(
        failures.is_empty(),
        "{} heading rows differ",
        failures.len()
    );
}

#[test]
fn configure_rune_window_wires_options_and_backdrop_from_launch_values() {
    #[derive(Default)]
    struct Spy {
        options: Option<WindowOptions>,
        backdrop: Option<WindowBackdrop>,
    }
    impl RuneWindowBuilder for Spy {
        fn window_options(mut self, options: WindowOptions) -> Self {
            assert!(self.options.replace(options).is_none());
            self
        }
        fn window_backdrop(mut self, backdrop: WindowBackdrop) -> Self {
            assert!(self.backdrop.replace(backdrop).is_none());
            self
        }
    }
    let configure = |args: &[&str]| {
        let parsed =
            crate::launch::launch_arguments(args.iter().map(OsString::from), None).unwrap();
        let app = Application::new(parsed, EventSink(Arc::new(|_| true)));
        let spy = configure_rune_window(Spy::default(), &app);
        (
            spy.options.expect("window_options called"),
            spy.backdrop.expect("window_backdrop called"),
        )
    };

    let (options, backdrop) = configure(&[]);
    assert!(!options.borderless && !options.transparent && options.min_size == Some((0.0, 0.0)));
    assert_eq!(backdrop, WindowBackdrop::None);

    for opacity in ["0", "0.88", "1"] {
        for (blur, expected) in [(false, WindowBackdrop::None), (true, WindowBackdrop::Blur)] {
            let mut args = vec![
                "--no-decorations",
                "--background-opacity",
                opacity,
                "--workspace",
                "eon.sock",
            ];
            if blur {
                args.push("--background-blur");
            }
            let (options, backdrop) = configure(&args);
            assert!(options.borderless && options.min_size == Some((0.0, 0.0)));
            assert_eq!(options.transparent, opacity != "1");
            assert_eq!(backdrop, expected);
        }
    }
}

#[test]
fn reattach_hides_cached_terminal_from_rune_draw_and_accessibility() {
    let mut host = host(&["--workspace", "eon.sock"], "stdin-focus-v2", || {});
    host.apply_geometry(NATIVE);
    let _peer = Transport::capture_next();
    let snap = busy_window_snapshot(b"p1.sock".to_vec());
    host.app
        .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snap)));
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    let _link = activate_a11y(&mut rt);
    rt.frame(0.0);
    let window = rt.state.rune_window().unwrap();
    let viewport = window.layout.borrow().selected().unwrap().viewport;
    let metrics = rt.state.app.window.as_ref().unwrap().renderer.metrics();
    let size = surface_size(rect_screen(viewport), metrics).unwrap();
    assert_reattach_hides_scene(
        &mut rt,
        |rt| &mut rt.state.app,
        (size.cols, size.rows),
        |rt, shown| {
            let id = prepare(&mut rt.state);
            assert_eq!(id.revision.is_some(), shown);
            present_at(&mut rt.state, native_slot(), id);
            rt.invalidate();
            rt.frame(0.0);
            rt.accessibility_tree()
        },
    );
}

#[test]
fn open_dialog_device_loss_recovery_lends_rt_text_without_initializing_measurer() {
    std::thread::spawn(|| {
        let (host, device1, queue1) = {
            let mut local = rune::text::TextSystem::new_local(&[], ("Inter", "ui-monospace"));
            rune::text::lend(&mut local, || dialog_host(NATIVE))
        };
        assert!(!rune::text::measurer_initialized());
        let mut rt = dialog_test_runtime(host, NATIVE.size);
        rt.update(|host, tx| {
            host.app
                .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);
            host.finish(tx);
        });
        encode_dialog(&mut rt, &device1, &queue1, false);
        assert!(rt.state.app.dialog.is_some() && !rune::text::measurer_initialized());

        // Replacement GPU triggers Host::renderer_ready -> withdraw_device -> prepare_rune_dialog.
        let (device2, queue2) = wgpu::Device::noop(&Default::default());
        let format = rune::render::OFFSCREEN_FORMAT_LINEAR;
        let mut ui = rune::render::Renderer::new(&device2, format);
        ui.set_srgb_blend(false);
        let target =
            rune::render::Offscreen::with_format(&device2, NATIVE.size.0, NATIVE.size.1, format);
        let mut compositor = HostCompositor::new(&rt.state.frames);
        offscreen_frame(
            (&device2, &queue2),
            &mut ui,
            &mut rt,
            (NATIVE.size, &target),
            (0.0, false),
            |f| {
                compositor.render(f);
            },
        );
        let w = rt.state.rune_window().unwrap();
        assert!(rt.state.app.dialog.is_some() && w.dialog_paint.borrow().is_some());
        assert!(!rune::text::measurer_initialized());
    })
    .join()
    .unwrap();
}

#[test]
fn eon_bar_empty_drag_reaches_rune_host_hook_and_ignores_non_bar_input() {
    let (mut rt, device, queue) = dialog_runtime();
    encode_dialog(&mut rt, &device, &queue, false);
    complete_dialog(&mut rt.state);
    let host = &mut rt.state;
    let ws = host.app.workspace_scene().unwrap();
    let mid = |r: SceneRect| {
        assert!(r.width > 0.0 && r.height > 0.0);
        PhysicalPosition::from((r.left + r.width / 2.0, r.top + r.height / 2.0))
    };
    let (bar_drag, bar_ctl) = (mid(ws.drag_region), mid(ws.controls[0].rect));
    let term = mid(ws.terminal);
    let (mut drags, mut tx, device_id) = (0usize, Tx::default(), DeviceId::dummy());
    let mut send = |host: &mut Host, ev, res| {
        assert!(host.native_event(
            &ev,
            || {
                drags += 1;
                res
            },
            &mut tx
        ));
        drags
    };
    let mv = |position| WindowEvent::CursorMoved {
        device_id,
        position,
    };
    let btn = |button, state| WindowEvent::MouseInput {
        device_id,
        state,
        button,
    };
    let (l, r) = (MouseButton::Left, MouseButton::Right);
    let (down, up) = (ElementState::Pressed, ElementState::Released);

    assert_eq!(send(host, mv(bar_drag), Ok(())), 0);
    assert_eq!(send(host, btn(r, down), Ok(())), 0);
    assert_eq!(send(host, btn(l, down), Ok(())), 1);
    assert!(matches!(host.app.header_press, Some(HeaderPress::Drag)));
    assert_eq!(send(host, btn(l, up), Ok(())), 1);
    assert!(host.app.header_press.is_none());

    // Bar controls and terminal clicks/drags must not trigger native window drag.
    let drag_end = (term.x + 24.0, term.y + 12.0).into();
    for ev in [mv(bar_ctl), btn(l, down), btn(l, up)] {
        assert_eq!(send(host, ev, Ok(())), 1);
    }
    for ev in [mv(term), btn(l, down), mv(drag_end), btn(l, up)] {
        assert_eq!(send(host, ev, Ok(())), 1);
    }

    // Rejected native drags report without failing the host; withdrawn chrome refuses drag.
    assert_eq!(send(host, mv(bar_drag), Ok(())), 1);
    let ignored = Err(winit::error::ExternalError::Ignored);
    assert_eq!(send(host, btn(l, down), ignored), 2);
    assert!(!host.failed && matches!(host.app.header_press, Some(HeaderPress::Drag)));
    host.withdraw_surface(false);
    assert_eq!(send(host, btn(l, down), Ok(())), 2);
}

/// A refused accessibility action opens, moves, forgets and sends nothing (eon-l2urc).
#[test]
fn accessibility_acts_only_on_the_open_dialog() {
    use crate::AccessibilityTarget::{self as A, HeaderControl};
    use WorkspaceHeaderControl::{CloseTab, Shortcuts, WindowMenu};
    let rig = |dialog: fn(&mut Application)| {
        let mut host = busy_host(|| {});
        let (transport, queued) = WorkspaceTransport::capture();
        host.app.workspace_transport = Some(transport);
        dialog(&mut host.app);
        host.apply_geometry(FULL);
        let receipt = prepare(&mut host);
        present_at(&mut host, root_slot(FULL.size, FULL.scale as f32), receipt);
        assert!(host.app.presentation.has_presented_geometry());
        (host, queued)
    };
    let state = |a: &Application| {
        let (inbox, viewer) = (a.attention_inbox.open, a.shortcut_viewer.open);
        let (menu, prompt) = (a.window_menu.open, a.close_prompt.is_some());
        let dialogs = [inbox, viewer, menu, prompt, quit_prompt_open(a)];
        let popup = a.presentation.popup_close.is_some();
        (dialogs, a.workspace_focus, a.pending_close.is_some(), popup)
    };
    let (action, activate) = (WindowMenuAction::Quit, true);
    let headers =
        [WindowMenu, Shortcuts, CloseTab].map(|control| HeaderControl { control, activate });
    let mut targets = Vec::from(headers);
    targets.push(A::WindowMenu { action, activate });
    targets.push(A::InboxRow {
        tab: "t1".into(),
        target: "p1".into(),
        activate,
    });
    let (mut host, queued) = rig(|_| {});
    host.app.accessibility_action(targets[3].clone(), true);
    host.app.accessibility_action(targets[4].clone(), true);
    host.app.accessibility_action(A::Tab("t1".into()), false);
    assert_eq!(host.app.workspace_focus, WorkspaceFocus::Tabs);
    let focus = WorkspaceAction::Workspace(CommonAction::FocusId("t1".into()));
    assert_eq!(queued.try_recv().unwrap().0, Outgoing::Action(focus));
    assert!(queued.try_recv().is_err());
    host.app.accessibility_action(targets[1].clone(), true);
    assert_eq!(state(&host.app).0, [false, true, false, false, false]);
    let opens: [fn(&mut Application); 4] = [
        |app| app.set_attention_inbox(true),
        |app| app.set_shortcut_viewer(true),
        |app| app.set_window_menu(true),
        Application::begin_quit,
    ];
    for ((dialog, shown), own) in opens.into_iter().zip([0, 1, 2, 4]).zip([4, 5, 3, 5]) {
        let (mut host, queued) = rig(dialog);
        let app = &mut host.app;
        app.workspace_focus = WorkspaceFocus::Tabs;
        app.request_stack_close("p1".into(), None);
        app.presentation.popup_close = Some(PopupClose::Ready);
        queued.try_iter().for_each(drop);
        let before = state(app);
        assert!(before.0[shown] && before.2 && before.3, "{shown}");
        for (index, target) in targets.iter().enumerate() {
            if index != own {
                app.accessibility_action(target.clone(), true);
                assert_eq!(state(app), before, "{target:?}");
                assert!(queued.try_recv().is_err(), "{target:?}");
            }
        }
        escape(app);
        assert_eq!(state(app).0, [false; 5]);
    }
}

#[test]
fn slow_notice_wiring_holds_through_answer_and_clears_after_hold() {
    use crate::model::SLOW_NOTICE;
    use WorkspaceEvent::{PopupHidden, Slow};
    // Timing counts from when the UI thread applies the event; if coalescing drops a snapshot
    // that would start the hold, the next applied completed-exchange snapshot starts it.
    let (mut t, ms, mut host) = (Instant::now(), Duration::from_millis, busy_host(|| {}));
    host.apply_geometry(NATIVE);
    host.app.initial_scale_pending = false;
    let mut snap = host.app.workspace_model.snapshot().unwrap().clone();
    let mut rt = rune::Runtime::new(host, view, (960.0, 600.0), rune::Env::new(true, 1.0));
    let mut reader = A11yConsumer::activate(&mut rt);
    let mut step = |rt: &mut rune::Runtime<Host>, draw: bool, w: [usize; 3]| {
        if draw {
            let r = prepare(&mut rt.state);
            present(&mut rt.state, r);
        }
        reader.redraw(rt);
        assert!(rt.state.app.workspace_model.notice() == (w[0] > w[2]).then_some(SLOW_NOTICE));
        assert_eq!(reader.alerts.0, w);
    };
    let ev = |rt: &mut rune::Runtime<Host>, e, at| rt.state.app.handle_workspace_at(e, at);
    ev(&mut rt, Slow, t);
    step(&mut rt, true, [1, 0, 0]);
    ev(&mut rt, PopupHidden(snap.clone()), t + ms(100));
    snap.tabs.push(snap.tabs[0].clone());
    snap.tabs[1].id = "t2".into();
    snap.active_tab = "t2".into();
    t += ms(4_000);
    ev(&mut rt, snapshot_event(snap.clone()), t);
    step(&mut rt, false, [1, 0, 0]);
    step(&mut rt, true, [1, 0, 0]);
    for dt in [2_150, 4_400, 3_200, 4_500] {
        if dt > 3_000 {
            ev(&mut rt, Slow, t);
        }
        t += ms(dt);
        snap.tabs[1].columns[0].panes[0].label.push('!');
        ev(&mut rt, snapshot_event(snap.clone()), t);
        step(&mut rt, true, [1, 0, 0]);
    }
    ev(&mut rt, snapshot_event(snap.clone()), t + ms(4_999));
    ev(&mut rt, PopupHidden(snap.clone()), t + ms(5_500));
    step(&mut rt, true, [1, 0, 0]);
    ev(&mut rt, snapshot_event(snap.clone()), t + ms(5_000));
    step(&mut rt, true, [1, 0, 1]);
    t += ms(8_000);
    ev(&mut rt, Slow, t);
    step(&mut rt, true, [2, 0, 1]);
    ev(&mut rt, snapshot_event(snap.clone()), t);
    ev(&mut rt, snapshot_event(snap), t + ms(5_000));
    step(&mut rt, true, [2, 0, 2]);
}

#[test]
fn standalone_startup_admits_ui_font_in_rune_and_falls_back_on_rejection() {
    let ui_dir = std::env::var_os("EON_VENUS_UI_FONT_DIR").expect("EON_VENUS_UI_FONT_DIR");
    let settings = crate::FontSettings {
        ui_default: Some("Open Sans".into()),
        ui_family: Some("Symbols Nerd Font Mono".into()),
        ..Default::default()
    };
    let (fonts, dialog) = FontSetup::admit_startup(&settings, None, Some(&ui_dir), false).unwrap();
    assert!(dialog.is_none() && fonts.sans_serif_family_name() == Some("Open Sans"));
    let w = fonts.ui_font_warning.as_deref().unwrap_or("");
    assert!(
        w.contains("Symbols Nerd Font Mono") && w.contains("Open Sans"),
        "{w}"
    );
    let mut args = crate::launch::launch_arguments([OsString::from("orbit.sock")], None).unwrap();
    args.fonts = settings;
    assert!(!Application::new(args, EventSink(Arc::new(|_| true))).initial_scale_pending);
}

fn inbox_host_with_timestamped_entry() -> Host {
    use eon_workspace_protocol::v52::{Attention, AttentionRecord, AttentionState, QueueEntry};
    let mut host = busy_host(|| {});
    host.app.bar_items.clear();
    let mut snapshot = host.app.workspace_model.snapshot().unwrap().clone();
    let changed_at = u64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let attention = Attention {
        state: AttentionState::NeedsInput,
        record: Some(AttentionRecord {
            kind: None,
            progress: None,
            app: "claude-code".into(),
            name: String::new(),
            title: "waiting".into(),
            message: String::new(),
            changed_at,
            stale: false,
            others: 0,
        }),
    };
    snapshot.sidebar = Sidebar::Closed;
    snapshot.tabs[0].attention_rollup = Some(AttentionState::NeedsInput);
    snapshot.tabs[0].columns[0].panes[0].attention = Some(attention.clone());
    snapshot.attention_queue = vec![QueueEntry {
        workspace: "s1".into(),
        tab: "t1".into(),
        target: "p1".into(),
        attention,
    }];
    host.app.handle_workspace(snapshot_event(snapshot));
    host.apply_geometry(NATIVE);
    host.app.initial_scale_pending = false;
    host.app.set_attention_inbox(true);
    prepare(&mut host);
    host
}

#[test]
fn expired_dialog_age_clears_without_zero_duration_spin() {
    let mut host = inbox_host_with_timestamped_entry();
    assert!(host.app.attention_inbox.open && host.app.dialog.is_some());
    assert!(host.app.next_age.is_none());
    let due = host.app.next_dialog_age.expect("prepare arms dialog age");
    let before = host.app.presentation.generation;

    let first = host.app.advance_deadlines(due);
    assert!(host.app.dialog.is_none());
    assert_eq!(host.app.presentation.generation, before + 1);
    assert!(first.is_none_or(|next| next > due), "deadline: {first:?}");
    assert_eq!(host.app.next_dialog_age, None);

    assert_eq!(host.app.advance_deadlines(due), None);
    assert_eq!(host.app.presentation.generation, before + 1);

    prepare(&mut host);
    assert!(host.app.dialog.is_some() && host.app.next_dialog_age.is_some());
}

#[test]
fn occlusion_and_device_withdrawal_clear_next_dialog_age() {
    let mut host = inbox_host_with_timestamped_entry();
    assert!(host.app.dialog.is_some());
    let due = host.app.next_dialog_age.expect("prepare arms dialog age");
    let mut tx = Tx::default();

    on_visibility(&mut host, false, &mut tx);
    assert!(host.app.window_occluded && host.app.next_dialog_age.is_none());
    assert_eq!(host.app.advance_deadlines(due), None);

    on_visibility(&mut host, true, &mut tx);
    assert!(!host.app.window_occluded && host.app.dialog.is_none());
    prepare(&mut host);
    let due = host.app.next_dialog_age.expect("reveal re-arms dialog age");

    host.withdraw_device();
    assert!(host.app.dialog.is_none() && host.app.next_dialog_age.is_none());
    assert_eq!(host.app.advance_deadlines(due), None);
}
