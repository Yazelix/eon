use super::*;
use crate::application::tests::script;
use crate::application::tests::{
    OrbitPeer, PEER_TIMEOUT, busy_window_snapshot, noop_renderer, show_test_popup,
};
use crate::rune_candidate::fixture_messages;
use crate::rune_candidate::offscreen_frame;
use crate::rune_candidate::rune_host::grid_view;
use eon_workspace_protocol::v51::Response;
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
        Application::new(arguments, EventSink::Host(Arc::new(|_| true))),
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

#[test]
fn macos_quit_defers_to_the_same_close_policy() {
    let mut host = busy_host(|| {});
    let mut tx = Tx::default();
    assert_eq!(on_quit_request(&mut host, &mut tx), QuitResponse::Defer);
    assert!(quit_prompt_open(&host.app));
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
        assert!(host.native_event(&WindowEvent::Destroyed, &mut Tx::default()));
        assert!(host.closing && host.control.lane().is_none());
        assert_eq!(host.failure.get().as_deref(), error);
        host.native_event(&WindowEvent::Destroyed, &mut Tx::default());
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
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    let title = |host: &Host| host.rune_window().unwrap().take_title();
    host.app.refresh_client_view();
    assert_eq!(title(&host).as_deref(), Some("Venus"));
    host.app.refresh_client_view();
    assert_eq!(title(&host), None, "an equal title reached Rune again");
    host.app.render_notice = Some("render failed".into());
    host.app.refresh_client_view();
    assert_eq!(title(&host).as_deref(), Some("render failed"));
    let effects = &host.app.window.as_ref().unwrap().effects;
    assert!(effects.cursor.is_some() && effects.ime.is_some());
    let (sent, size) = (
        effects.ime_sends,
        host.app.window.as_ref().unwrap().renderer.size(),
    );
    host.app
        .handle_window_event(window_id(), WindowEvent::Resized(size));
    assert_eq!(
        host.app.window.as_ref().unwrap().effects.ime_sends,
        sent + 1,
        "an applied resize sends only the IME setting again"
    );
    assert_eq!(title(&host), None);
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
    prepare(&mut host);
    assert!(Rc::ptr_eq(&resized, &host.app.workspace_scene().unwrap()));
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
    use eon_workspace_protocol::v51::{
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
    use eon_workspace_protocol::v51::{CodexQuota, CodexQuotaState, QuotaWindow};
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
    host.native_event(&WindowEvent::Destroyed, &mut Tx::default());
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
        && (identity.revision.is_some() || host.app.terminal_scene_for_presentation().is_none())
    {
        host.frames.staged.set(Some(Receipt {
            identity,
            target: host.identity,
            attachments: host.attachments(&host.rune_window().unwrap().layout.borrow()),
            drawn: 1 << SELECTED,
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
    host.app.next_animation = Some(Instant::now());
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
    assert!(host.app.next_animation.is_none());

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
    assert!(!host.native_event(&WindowEvent::Focused(false), &mut tx));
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

#[test]
fn paste_requires_current_focus_attachment_and_device() {
    let mut host = host(&["orbit.sock"], "stdin-ready-focus-v2", || {});
    host.apply_geometry(NATIVE);
    on_focus(&mut host, true, &mut Tx::default());
    let peer = Peer::new(&mut host, "paste-admission");
    let stream = peer.orbit.accept();
    attach_fixture(&peer, &stream, &mut host, NATIVE);
    actions_until_marker(&mut host, &stream);
    let arm = |host: &Host| {
        let window = host.rune_window().unwrap();
        window.reading_paste.set(true);
        window.paste_target.set(paste_target(&host.app));
    };
    let finish = |host: &mut Host, text: &str| {
        host.user_event(
            UserEvent::RuneClipboard(Clipboard::Read(Outcome::Text(text.into()))),
            &mut Tx::default(),
        )
    };
    arm(&host);
    assert!(read_clipboard(&mut host.app));
    assert!(
        host.app
            .terminal
            .model
            .notice()
            .unwrap()
            .contains("already pending")
    );
    on_focus(&mut host, false, &mut Tx::default());
    on_focus(&mut host, true, &mut Tx::default());
    assert!(host.rune_window().unwrap().reading_paste.get());
    finish(&mut host, "old focus");
    arm(&host);
    host.app.attachments += 2;
    finish(&mut host, "old selection");
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    arm(&host);
    finish(&mut host, "current");
    assert_eq!(
        actions_until_marker(&mut host, &stream),
        [ClientMessage::Paste(b"current".to_vec())]
    );

    for text in [String::new(), "x".repeat(session::MAX_PASTE_BYTES + 1)] {
        arm(&host);
        finish(&mut host, &text);
        assert!(host.app.terminal.model.notice().is_some());
    }
    assert!(actions_until_marker(&mut host, &stream).is_empty());

    // Reaching the native paste path would report the overlapping read.
    arm(&host);
    let prior = host.app.terminal.model.notice().map(str::to_owned);
    let window = host.app.window.as_ref().unwrap();
    window.renderer.lose_device_for_test();
    host.app.paste_clipboard();
    assert_eq!(host.app.terminal.model.notice(), prior.as_deref());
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
    complete_clipboard(
        &mut host.app,
        Clipboard::Written(attachment, NativeClipboard::Both, false),
    );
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
        rune::render::OFFSCREEN_FORMAT,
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
    let format = rune::render::OFFSCREEN_FORMAT;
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
    let body = format!(
        "#!/bin/sh\nif [ \"$*\" = 'window ls --json' ]; then\n  printf '%s\\n' '{{\"windows\":[{{\"id\":\"12345678\",\"generation\":\"{generation}\"}}]}}'\nelse\n  printf '%s\\n' \"$*\" >&2\n  exit 1\nfi\n"
    );
    let executable = script("peer-quit", &body);
    rt.state.app.new_window_executable = Some(WindowCommand::new(executable.0.clone(), []));
    let (send, receive) = mpsc::channel();
    rt.state.app.events = EventSink::Host(Arc::new(move |event| send.send(event).is_ok()));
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
    assert!(
        matches!(&event, UserEvent::WindowCommandFailed(detail) if detail.ends_with("window stop 12345678 --json"))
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
    peer.window = Some("12345678".into());
    peer.generation = generation.into();
    let action = WindowMenuAction::peer(&peer);
    let mut peers = vec![peer.clone()];
    peers.extend(
        (1..count).map(|i| eon_workspace_protocol::v51::WindowEntry {
            window: Some(format!("{i:08x}")),
            generation: format!("g1-{i:032x}"),
            ..peer.clone()
        }),
    );
    running.others = Some(peers);
    running.omitted = u16::from(count > 1);
    snapshot.entries = vec![eon_workspace_protocol::v51::PopupEntry {
        id: "commands".into(),
        label: "Commands".into(),
        shortcut: eon_workspace_protocol::v51::PopupKey::Unbound,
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
    let hover = WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: point(&WindowMenuAction::Quit),
    };
    rt.update(|host, tx| assert!(host.native_event(&hover, tx)));
    rt.frame(0.0);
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
    rt.state.app.scroll_dialog(reveal - row.rect.height / 2.0);
    encode_dialog(&mut rt, &device, &queue, false);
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
        host.app.terminal_scene_for_presentation().is_some()
    });
    host.app
        .activate_workspace_header(WorkspaceHeaderControl::Shortcuts);

    let mut rt = dialog_test_runtime(host, NATIVE.size);
    encode_dialog(&mut rt, &device, &queue, true);
    let tree = rt.accessibility_tree();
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
    assert!(rt.state.app.next_animation.is_none());
    assert!(!draw(&mut rt, 0.05, Some("cursor-rest.png"), false));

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

fn compose_test_workspace(mut host: Host, setup: impl FnOnce(&mut Host)) -> Host {
    let (size, format) = (NATIVE.size, rune::render::OFFSCREEN_FORMAT);
    let (device, queue) = wgpu::Device::noop(&Default::default());
    let mut renderer = Renderer::hosted(
        device.clone(),
        queue.clone(),
        format,
        size,
        NATIVE.scale,
        FontSetup::with_directories(&FontSettings::default(), None).unwrap(),
    )
    .unwrap();
    renderer.enable_workspace_slots(None);
    host.app.window.as_mut().unwrap().renderer = renderer;
    host.app.initial_scale_pending = false;
    host.apply_geometry(NATIVE);
    setup(&mut host);
    let mut rt = rune::Runtime::new(
        host,
        |host, cx| host.view(cx.env().scale),
        (size.0 as f32, size.1 as f32),
        rune::Env::new(true, 1.0),
    );
    rt.track_marks = true;
    rt.frame(0.0);
    let target = rune::render::Offscreen::with_format(&device, size.0, size.1, format);
    let mut ui = rune::render::Renderer::new(&device, format);
    ui.set_srgb_blend(false);
    let mut compositor = HostCompositor::new(&rt.state.frames);
    offscreen_frame(
        (&device, &queue),
        &mut ui,
        &mut rt,
        (size, &target),
        (0.0, false),
        |frame| {
            frame.rt.state.identity = Some((frame.device_key(), format));
            compositor.render(frame);
        },
    );
    rt.state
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
    assert!(host.frames.dialog_staged.get().is_some());
    click(host);
    assert!(host.app.window_menu.open);
    assert!(host.frames.report(FrameOutcome::Drawn, None));
    host.receive_frame(&mut Tx::default());
    click(host);
    assert!(quit_prompt_open(&host.app));
}

#[test]
fn live_popup_outline_overlap_uses_held_paint_without_quitting() {
    let host = compose_test_workspace(busy_host(|| {}), |host| {
        let mut snapshot = busy_window_snapshot(b"p1.sock".to_vec());
        show_test_popup(&mut snapshot);
        snapshot.sidebar = eon_workspace_protocol::v51::Sidebar::Closed;
        host.app
            .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snapshot)));
        let workspace = host.app.workspace_scene().unwrap();
        let renderer = &mut host.app.window.as_mut().unwrap().renderer;
        renderer.enable_header_pilot(true);
        // Cache the font decision so this fallback test needs no platform font catalog.
        let title = header_pilot::Title {
            source: "Files".into(),
            origin: [32.0, 100.0],
            clip: workspace.chrome,
            scale: 1.0,
            size: 16.0,
            weight: 400.0,
            line_height: 20.0,
            color: Color::from(orbit_protocol::Rgb::default()),
        };
        host.popup_header = Some(PopupHeader {
            face: glyphon::fontdb::ID::dummy(),
            bytes: Arc::default(),
            workspace: Some(workspace),
            verified: Some(title.clone()),
            title: Some(title),
        });
        prepare(host);
        let paint = &mut host.app.window.as_mut().unwrap().renderer.header_paint;
        assert!(!paint.outline.is_empty());
        paint.title = None;
        paint.overlap = true;
    });
    assert_eq!(host.failure.get(), None);
    let paint = &host.app.window.as_ref().unwrap().renderer.header_paint;
    assert!(paint.outline.is_empty() && !paint.overlap);
    assert!(host.popup_header.unwrap().title.is_none());
    assert_ne!(host.frames.staged.get().unwrap().drawn & (1 << OVERLAY), 0);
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
    use eon_workspace_protocol::v51::{Column, Sidebar, decode_response, encode_response};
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
            |layout, _| layout.view(|slot| u64::from(slot.mark)),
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
                            eon_workspace_protocol::v51::Pane {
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
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            origin: [0.0; 2],
                            size: [width, height],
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

#[test]
#[ignore = "needs an isolated Vulkan or Metal adapter, see venus/docs/DEVELOPMENT.md"]
fn partitioned_workspace_pixels_match_the_full_venus_painter() {
    use eon_workspace_protocol::v51::{Column, Sidebar};

    let gpu = rune::render::Gpu::headless();
    let size = (1280, 800);
    let format = rune::render::OFFSCREEN_FORMAT;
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
        panes: vec![eon_workspace_protocol::v51::Pane {
            id: "p2".into(),
            label: "p2".into(),
            session: "s2".into(),
            endpoint: b"/tmp/unused-rune-readback-p2.sock".to_vec(),
            ..pane
        }],
    });
    let mut runtime = rune::Runtime::new(
        host,
        |host, cx| host.view(cx.env().scale),
        (1280.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    let mut ui = rune::render::Renderer::new(&gpu.device, format);
    ui.set_srgb_blend(false);
    let mut compositor = HostCompositor::new(&runtime.state.frames);
    let mut parent = renderer();
    let read = |paint: &mut dyn FnMut(&mut wgpu::CommandEncoder, &wgpu::TextureView)| {
        let target = rune::render::Offscreen::with_format(&gpu.device, size.0, size.1, format);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        paint(&mut encoder, &target.view);
        target.copy(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        target.read(&gpu.device)
    };
    let mut read_preview = |runtime: &mut rune::Runtime<Host>| {
        read(&mut |encoder, target| {
            let mut frame = rune::Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                target,
                encoder,
                format,
                ui: &mut ui,
                rt: runtime,
                size,
                dt: 0.0,
                update_ms: 0.0,
            };
            frame.rt.state.identity = Some((frame.device_key(), format));
            compositor.render_frame(&mut frame).unwrap();
        })
    };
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
        let preview = read_preview(&mut runtime);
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
        let workspace = app.workspace_scene().unwrap();
        let columns = column_scenes(&app.workspace_model, &app.column_views, Some(&workspace));
        let status = app.status_for(true, app.presentation_candidate(Some(&workspace)));
        parent
            .prepare_workspace_slots(
                app.terminal.model.scene(),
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
        let expected = read(&mut |encoder, view| {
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
        });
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
                read_preview(&mut runtime) != expected,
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
            .handle_column_transport(0, TransportEvent::Server(message));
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
