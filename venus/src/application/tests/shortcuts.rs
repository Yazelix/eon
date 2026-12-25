use super::*;
use crate::application::shortcuts::{
    ALT_SHIFT, CTRL_ALT, CTRL_SHIFT, FIXED_SHORTCUTS, NativeShortcutTrigger, ShortcutSide,
    command_q_for, native_modifiers, native_pointer_shortcut_for, shortcut_groups_for,
};
use eon_workspace_protocol::shortcuts::PAIRED_ROWS;
use eon_workspace_protocol::v53::{InvokeIntent, Side, Tab};

use crate::transport::tests::{
    FakeEon, TestSocket, popup_event, subscribed, workspace_snapshot, write_response,
    write_subscription,
};
use eon_workspace_protocol::v53 as workspace;
use std::{os::unix::net::UnixListener, sync::mpsc};
use winit::keyboard::ModifiersState;

fn shortcut_application() -> Application {
    let mut app = Application::new(
        crate::launch::launch_arguments(["--workspace", "eon.sock"].map(OsString::from), None)
            .unwrap(),
        EventSink(Arc::new(|_| true)),
    );
    app.window_focused = true;
    app
}

fn shortcut_workspace() -> (TestSocket, FakeEon, Application, mpsc::Receiver<()>) {
    let socket = TestSocket::new();
    let eon = FakeEon::new(UnixListener::bind(&socket.path).unwrap());
    let (wake, waits) = mpsc::channel();
    let mut app = shortcut_application();
    app.workspace_transport = Some(WorkspaceTransport::start_with_refresh(
        socket.path.clone(),
        Duration::from_secs(30),
        move || {
            let _ = wake.send(());
        },
    ));
    (socket, eon, app, waits)
}

fn shortcut_key(app: &mut Application, code: KeyCode, state: ElementState, repeat: bool) -> bool {
    app.handle_shortcut_key(&ShortcutKey {
        physical_key: PhysicalKey::Code(code),
        state,
        repeat,
    })
}

fn apply_first_answer(app: &mut Application, waits: &mpsc::Receiver<()>) {
    loop {
        waits.recv_timeout(super::PEER_TIMEOUT).unwrap();
        let events = app.drain_workspace_events();
        let answered = events
            .iter()
            .any(|event| matches!(event, WorkspaceEvent::Answered { ticket: 0, .. }));
        app.apply_workspace_events(events);
        if answered {
            return;
        }
    }
}

#[test]
fn workspace_shortcuts_dispatch_before_repaint() {
    use super::chrome::{busy_p1, stack_snapshot};
    use ElementState::{Pressed, Released};
    use KeyCode::*;
    use ModifiersState as M;

    let (_socket, mut eon, mut app, waits) = shortcut_workspace();
    let mut opened = workspace_snapshot();
    show_test_popup(&mut opened);
    let mut empty = opened.clone();
    empty.tabs[0].selected_popup = None;
    empty.tabs[0].popups.clear();
    let apply = |app: &mut Application, snapshot: &Snapshot| {
        app.workspace_model
            .apply(workspace::Response::Snapshot(snapshot.clone()));
    };
    let press = |app: &mut Application, modifiers, code| {
        app.input.set_modifiers(modifiers);
        assert!(shortcut_key(app, code, Pressed, false), "{code:?} press");
        assert!(shortcut_key(app, code, Released, false), "{code:?} release");
    };
    let publish =
        |app: &mut Application| app.presentation.publish(app.presentation.candidate(None));
    let toggle = |instance: Option<&str>| WorkspaceAction::InvokePopup {
        tab: "t1".into(),
        entry: "project".into(),
        expected_instance: instance.map(str::to_owned),
        intent: InvokeIntent::Toggle,
    };
    eon.answer_refresh(&empty);
    apply(&mut app, &empty);
    publish(&mut app);
    press(&mut app, M::ALT, KeyZ);
    let (mut opening, action) = eon.exchange();
    assert_eq!(action, toggle(None));
    write_response(&mut opening, &opened);
    apply_first_answer(&mut app, &waits);
    app.window = Some(WindowState {
        renderer: super::noop_renderer(),
        scale_factor: 1.0,
        native: Box::new(RuneWindow {
            output: Cell::new(true),
            dialog_font: RefCell::new(Some(crate::rune_candidate::dialog::test_font().1)),
            ..RuneWindow::default()
        }),
    });
    press(&mut app, M::ALT | M::SHIFT, KeyB);
    assert!(!app.presentation.has_presented_geometry());
    press(&mut app, M::ALT, KeyZ);
    let common = WorkspaceAction::Workspace;
    let marker = common(CommonAction::Inspect);
    let mut check_actions = |app: &mut Application, expected: &[WorkspaceAction]| {
        assert!(app.queue_workspace(marker.clone()));
        for expected in expected.iter().chain([&marker]) {
            let (mut stream, action) = eon.exchange();
            assert_eq!(&action, expected);
            write_response(&mut stream, &empty);
        }
    };
    check_actions(&mut app, &[toggle(Some("u1"))]);

    let columns = stack_snapshot(&[&["p1", "p2"], &["p3"]]);
    apply(&mut app, &columns);
    for code in [KeyM, KeyH, KeyL] {
        press(&mut app, M::CONTROL | M::ALT, code);
    }
    assert!(app.workspace_model.notice().is_none());
    press(&mut app, M::ALT, Digit1);
    for repeat in [false, true, true] {
        assert!(shortcut_key(&mut app, KeyJ, Pressed, repeat));
    }
    assert!(shortcut_key(&mut app, KeyJ, Released, false));
    let focus = |direction| common(CommonAction::Focus(direction));
    let mut expected = vec![
        common(CommonAction::FocusId("t1".into())),
        focus(WorkspaceDirection::Down),
    ];
    for (region, key, direction) in [
        (WorkspaceFocus::Tabs, ArrowRight, WorkspaceDirection::Right),
        (WorkspaceFocus::Panes, ArrowUp, WorkspaceDirection::Up),
        (
            WorkspaceFocus::PaneAction(PaneHeaderAction::Close),
            ArrowDown,
            WorkspaceDirection::Down,
        ),
        (
            WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(0)),
            ArrowUp,
            WorkspaceDirection::Up,
        ),
    ] {
        app.workspace_focus = region;
        press(&mut app, M::empty(), key);
        expected.push(focus(direction));
    }
    check_actions(&mut app, &expected);
    app.workspace_focus = WorkspaceFocus::Terminal;
    app.warning_close_last_tab = true;
    let mut dialogs = stack_snapshot(&[&["p1"]]);
    dialogs.busy = Some(busy_p1());
    let mut close = dialogs.clone();
    for (tab, code) in [("t1", Enter), ("t2", Space)] {
        close.tabs[0].id = tab.into();
        close.active_tab = tab.into();
        apply(&mut app, &close);
        publish(&mut app);
        app.workspace_focus = WorkspaceFocus::Header(WorkspaceHeaderControl::CloseTab);
        assert!(shortcut_key(&mut app, code, Pressed, false));
        if code == Space {
            press(&mut app, M::empty(), Enter);
        }
        let dialog = app.dialog_scene().unwrap();
        let prompt = app.close_prompt.as_mut().unwrap();
        prompt.presented(Some(dialog.kind()), Instant::now(), 0);
        app.workspace_focus = WorkspaceFocus::Terminal;
        if code == Enter {
            assert!(shortcut_key(&mut app, Enter, Pressed, true));
        }
        assert!(shortcut_key(&mut app, code, Released, false));
        assert!(app.close_prompt.is_some());
        check_actions(&mut app, &[]);
        press(&mut app, M::empty(), Enter);
        let close = common(CommonAction::CloseTab { tab: tab.into() });
        check_actions(&mut app, &[close]);
    }
    app.presentation.invalidate();
    let window = app.window.take();
    assert!(!app.workspace_key_admitted(false), "no window");
    press(&mut app, M::ALT, KeyJ);
    app.window = window;
    let guards: [fn(&mut Application); 6] = [
        |app: &mut Application| app.window_focused = false,
        |app: &mut Application| app.window_occluded = true,
        |app: &mut Application| app.initial_scale_pending = true,
        |app: &mut Application| {
            app.workspace_model.mark_unavailable("offline", false);
        },
        |app: &mut Application| app.render_notice = Some("failed".into()),
        |app: &mut Application| app.window.as_ref().unwrap().renderer.lose_device_for_test(),
    ];
    for (row, configure) in guards.into_iter().enumerate() {
        configure(&mut app);
        assert!(!app.workspace_key_admitted(false), "admission row {row}");
        press(&mut app, M::ALT, KeyJ);
        app.workspace_focus = WorkspaceFocus::Tabs;
        press(&mut app, M::empty(), ArrowRight);
        app.workspace_focus = WorkspaceFocus::Terminal;
        app.window_focused = true;
        app.window_occluded = false;
        app.initial_scale_pending = false;
        app.render_notice = None;
        apply(&mut app, &columns);
    }
    check_actions(&mut app, &[]);

    app.window.as_mut().unwrap().renderer = super::noop_renderer();
    apply(&mut app, &dialogs);
    for (modifiers, code) in [
        (M::ALT, KeyW),
        (M::ALT | M::SHIFT, KeyW),
        (M::ALT | M::SHIFT, KeyQ),
    ] {
        press(&mut app, modifiers, code);
        let dialog = app.dialog_scene().unwrap();
        app.input.set_modifiers(M::empty());
        assert!(shortcut_key(&mut app, Enter, Pressed, false));
        let prompt = app.close_prompt.as_mut().unwrap();
        prompt.presented(Some(dialog.kind()), Instant::now(), 0);
        assert!(shortcut_key(&mut app, Enter, Pressed, true));
        assert!(shortcut_key(&mut app, Enter, Released, false));
        assert!(app.close_prompt.is_some(), "held Enter keeps the prompt");
        check_actions(&mut app, &[]);
        if code != KeyQ {
            press(&mut app, M::empty(), Escape);
        }
    }
    press(&mut app, M::empty(), Enter);
    assert!(matches!(app.quit, QuitProgress::Stopping(_)));
}

#[test]
fn rapid_sessions_key_confirms_the_exact_picker_before_its_first_paint() {
    for (early, opens, already_shown, between) in [
        (true, true, false, None),
        (false, true, false, None),
        (true, false, false, None),
        (true, true, true, None),
        (true, true, false, Some(KeyCode::AltLeft)),
        (true, true, false, Some(KeyCode::KeyU)),
    ] {
        let (_socket, mut eon, mut app, waits) = shortcut_workspace();
        app.input
            .set_modifiers(ModifiersState::ALT | ModifiersState::SHIFT);
        let mut empty = workspace_snapshot();
        let mut popup = empty.tabs[0].popups.pop().unwrap();
        empty.entries[0].id = "sessions".into();
        empty.entries[0].shortcut = PopupKey::Bound(Shortcut {
            modifiers: workspace::ALT | workspace::SHIFT,
            key: "KeyS".into(),
        });
        popup.entry = "sessions".into();
        let tab = empty.active_tab.clone();
        let instance = popup.id.clone();
        let mut opened = empty.clone();
        opened.tabs[0].selected_popup = Some(instance.clone());
        opened.tabs[0].popups.push(popup);
        let initial = if already_shown { &opened } else { &empty };
        app.workspace_model
            .apply(workspace::Response::Snapshot(initial.clone()));
        app.presentation.publish(app.presentation.candidate(None));

        let reply = |stream: &mut UnixStream, response| {
            stream
                .write_all(&workspace::encode_response(&response).unwrap())
                .unwrap();
        };
        eon.answer_refresh(initial);
        let press = |app: &mut Application| {
            for state in [ElementState::Pressed, ElementState::Released] {
                assert!(shortcut_key(app, KeyCode::KeyS, state, false));
            }
        };
        let invoke = |expected_instance| WorkspaceAction::InvokePopup {
            tab: tab.clone(),
            entry: "sessions".into(),
            expected_instance,
            intent: InvokeIntent::Toggle,
        };
        press(&mut app);
        let (mut opening, action) = eon.exchange();
        assert_eq!(action, invoke(already_shown.then(|| instance.clone())));
        if early {
            if let Some(code) = between {
                assert!(!shortcut_key(&mut app, code, ElementState::Pressed, false));
                // A fresh invocation needs geometry, while a retained follow-up can wait.
                app.presentation.invalidate();
            }
            press(&mut app);
            if !already_shown && between.is_none() {
                press(&mut app);
            }
        }
        reply(
            &mut opening,
            if opens {
                workspace::Response::Snapshot(opened.clone())
            } else {
                workspace::Response::Failure(workspace::Failure {
                    checkpoint: None,
                    code: "popup-start".into(),
                    detail: "test refused the opening".into(),
                })
            },
        );
        apply_first_answer(&mut app, &waits);
        if !early {
            app.presentation.invalidate();
            press(&mut app);
        }
        let sentinel = WorkspaceAction::Workspace(CommonAction::FocusId("p1".into()));
        assert!(app.queue_workspace(sentinel.clone()));
        if opens && !already_shown && between != Some(KeyCode::KeyU) {
            let (mut confirmation, action) = eon.exchange();
            assert_eq!(action, invoke(Some(instance)));
            reply(
                &mut confirmation,
                workspace::Response::Snapshot(empty.clone()),
            );
        }
        let (mut last, action) = eon.exchange();
        assert_eq!(action, sentinel);
        reply(&mut last, workspace::Response::Snapshot(empty));
    }
}

const PEER_GEN_A: &str = "g1-11111111111111111111111111111111";

fn native_cmd(script: &TestScript) -> WindowCommand {
    WindowCommand::new(script.0.clone(), [])
}

fn peer_quit_fixture() -> (Snapshot, workspace::WindowEntry, WindowMenuAction) {
    let mut snapshot = super::chrome::quit_snapshot();
    let mut window = snapshot.running.as_ref().unwrap().this.clone();
    window.window = Some("w-01234567".into());
    window.generation = PEER_GEN_A.into();
    snapshot.running.as_mut().unwrap().others = Some(vec![window.clone()]);
    let action = WindowMenuAction::peer(&window);
    (snapshot, window, action)
}

#[test]
fn new_window_shortcut_invokes_the_supplied_eon_command() {
    let shortcut = native_key_shortcut_for(
        NativePlatform::Linux,
        PhysicalKey::Code(KeyCode::KeyN),
        ALT_SHIFT,
        &[],
    )
    .unwrap();
    assert_eq!(shortcut.action, NativeShortcutAction::NewWindow);
    assert!(
        shortcut_groups_for(
            NativePlatform::Linux,
            &[],
            eon_workspace_protocol::v53::Sidebar::Open,
            true
        )
        .iter()
        .flat_map(|group| &group.rows)
        .any(|row| row.shortcut == "Alt+Shift+N" && row.action == "Open new Eon window")
    );

    let failing = script(
        "failing",
        "#!/bin/sh\nprintf '%s|%s' \"$1\" \"$2\" >&2\nexit 7\n",
    );
    let error = run_new_window(&native_cmd(&failing)).unwrap_err();
    assert!(error.contains("window|new"), "{error}");
    let json_failure = script(
        "json-failure",
        "#!/bin/sh\nprintf '%s' '{\"error\":{\"code\":\"stop-failed\",\"detail\":\"the supervisor refused Stop\"}}'\nexit 1\n",
    );
    assert!(
        run_new_window(&native_cmd(&json_failure))
            .unwrap_err()
            .contains("the supervisor refused Stop")
    );
    let succeeding = script("succeeding", "#!/bin/sh\nexit 0\n");
    assert_eq!(run_new_window(&native_cmd(&succeeding)), Ok(()));
}

#[test]
fn peer_quit_dispatches_generation_bound_stop() {
    let (mut snapshot, mut window, action) = peer_quit_fixture();
    let peer = script(
        "peer",
        "#!/bin/sh\nprintf '%s|%s|%s|%s|%s|%s' \"$1\" \"$2\" \"$3\" \"$4\" \"$5\" \"$6\" >&2\nexit 7\n",
    );
    // Answers `window ls --json` so edge reaches `window stop` and fails for
    // omitting `--generation` (which would stop a concurrent sibling).
    let race_peer = script(
        "race-peer",
        &format!(
            "#!/bin/sh\nif [ \"$#|$1|$2|$3\" = '3|window|ls|--json' ]; then printf '%s' '{{\"windows\":[{{\"id\":\"w-01234567\",\"generation\":\"{PEER_GEN_A}\"}}]}}'; exit 0; fi\nif [ \"$#|$1|$2|$3|$4|$5|$6\" = '6|window|stop|w-01234567|--generation|{PEER_GEN_A}|--json' ]; then exit 0; fi\nprintf 'unbound stop would hit sibling: %s' \"$*\" >&2\nexit 9\n"
        ),
    );
    assert_eq!(
        stop_other_window(&native_cmd(&race_peer), &snapshot, &action),
        Ok(())
    );
    let stop_err = |snapshot: &Snapshot, action: &WindowMenuAction| {
        stop_other_window(&native_cmd(&peer), snapshot, action).unwrap_err()
    };
    let expected_args = format!("window|stop|w-01234567|--generation|{PEER_GEN_A}|--json");
    assert!(stop_err(&snapshot, &action).contains(&expected_args));

    // Sibling generations, same independent namespace as this window, and omitted
    // peers still dispatch the exact generation-bound Stop without listing first.
    let mut sibling = window.clone();
    sibling.generation = "g1-22222222222222222222222222222222".into();
    let running = snapshot.running.as_mut().unwrap();
    running.others.as_mut().unwrap().push(sibling);
    running.this.window = window.window.clone();
    running.omitted = 1;
    assert!(stop_err(&snapshot, &action).contains(&expected_args));

    // Self-target compares the full `(window, generation)` pair: same generation in
    // another namespace is allowed, while matching both fields refuses before exec.
    let running = snapshot.running.as_mut().unwrap();
    running.this.window = Some("w-99999999".into());
    running.this.generation = PEER_GEN_A.into();
    assert!(stop_err(&snapshot, &action).contains(&expected_args));
    snapshot.running.as_mut().unwrap().this.window = window.window.clone();
    assert!(stop_err(&snapshot, &action).contains("this window"));

    // A default-namespace peer passes its full typed lifetime ID and `--generation`,
    // and a stale confirmation refuses before exec.
    let running = snapshot.running.as_mut().unwrap();
    running.this.window = None;
    running.this.generation = "g1-00000000000000000000000000000007".into();
    running.omitted = 0;
    window.window = None;
    running.others = Some(vec![window.clone()]);
    let action = WindowMenuAction::peer(&window);
    assert!(stop_err(&snapshot, &action).contains(&format!(
        "window|stop|w-{PEER_GEN_A}|--generation|{PEER_GEN_A}|--json"
    )));
    snapshot.running.as_mut().unwrap().others.as_mut().unwrap()[0]
        .generation
        .push('2');
    assert!(stop_err(&snapshot, &action).contains("confirmed generation"));
}

#[test]
fn peer_quit_surfaces_structured_cli_notices() {
    let (snapshot, _, action) = peer_quit_fixture();
    for (name, stdout, expected) in [
        (
            "gone-item",
            r#"{"schema_version":1,"windows":[{"window":"w-01234567","results":[{"error":{"code":"unknown-generation","detail":"window w-01234567 does not run generation g1-1111"}}]}]}"#,
            "Cannot quit that window: window w-01234567 does not run generation g1-1111. Inspect with eon window ls.",
        ),
        (
            "gone-top",
            r#"{"schema_version":1,"error":{"code":"unknown-window","detail":"window w-01234567 was not found"}}"#,
            "Cannot quit that window: window w-01234567 was not found. Inspect with eon window ls.",
        ),
        (
            "stop-failed-item",
            r#"{"schema_version":1,"windows":[{"window":"w-01234567","results":[{"error":{"code":"stop-failed","detail":"namespace is unsafe"}}]}]}"#,
            "Cannot quit another Eon window: namespace is unsafe",
        ),
    ] {
        let refused = script(
            name,
            &format!("#!/bin/sh\nprintf '%s' '{stdout}'\nprintf 'cleanup stderr' >&2\nexit 3\n"),
        );
        assert_eq!(
            stop_other_window(&native_cmd(&refused), &snapshot, &action).unwrap_err(),
            expected
        );
    }
}

#[test]
fn peer_quit_fails_closed_against_older_launcher() {
    let (snapshot, _, action) = peer_quit_fixture();
    let older_launcher = script(
        "older-launcher",
        "#!/bin/sh\nif [ \"$4\" = '--generation' ]; then printf '%s' 'usage: eon window stop ID [--json]' >&2; exit 2; fi\nprintf '%s' 'STOP RAN' >&2\nexit 0\n",
    );
    let error = stop_other_window(&native_cmd(&older_launcher), &snapshot, &action).unwrap_err();
    assert!(error.contains("usage: eon window stop"), "{error}");
}

#[test]
fn shortcut_viewer_uses_live_rows_and_captures_its_local_sequence() {
    let toggle = PhysicalKey::Code(KeyCode::KeyB);
    assert_eq!(
        native_key_shortcut(toggle, ALT_SHIFT, &[]).map(|shortcut| shortcut.action),
        Some(NativeShortcutAction::ToggleHints)
    );
    use orbit_protocol::session::Modifiers;

    let entries = vec![PopupEntry {
        id: "project".into(),
        label: "Money ops".into(),
        shortcut: PopupKey::Bound(Shortcut {
            modifiers: eon_workspace_protocol::v53::ALT,
            key: "KeyZ".into(),
        }),
    }];
    let groups = shortcut_groups_for(
        NativePlatform::Linux,
        &entries,
        eon_workspace_protocol::v53::Sidebar::Open,
        true,
    );
    let key_shortcut = |key, modifiers| {
        native_key_shortcut_for(NativePlatform::Linux, key, modifiers, &[]).unwrap()
    };
    let rows = groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| (row.shortcut.as_str(), row.action.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        groups
            .iter()
            .filter(|group| group.title != "Projects and tools")
            .map(|group| group.rows.len())
            .sum::<usize>(),
        FIXED_SHORTCUTS.len() - PAIRED_ROWS.len() + 2
    );
    let display_of = |action| {
        FIXED_SHORTCUTS
            .iter()
            .find(|shortcut| shortcut.action == action)
            .unwrap()
            .trigger
            .display_label_for(NativePlatform::Linux)
    };
    for shortcut in FIXED_SHORTCUTS {
        let display = shortcut.trigger.display_label_for(NativePlatform::Linux);
        // A paired arrow key is listed on its pair's one row.
        let (listed, description) = PAIRED_ROWS
            .iter()
            .find(|(first, second, _)| [*first, *second].contains(&shortcut.action))
            .map_or_else(
                || (display.clone(), shortcut.label),
                |(first, second, description)| {
                    (
                        format!("{} / {}", display_of(*first), display_of(*second)),
                        description,
                    )
                },
            );
        assert_eq!(
            rows.iter()
                .filter(|row| **row == (listed.as_str(), description))
                .count(),
            1,
            "{}",
            display
        );
        match shortcut.trigger {
            NativeShortcutTrigger::Key(name, modifiers) => {
                let code = [
                    KeyCode::Tab,
                    KeyCode::KeyH,
                    KeyCode::KeyL,
                    KeyCode::KeyK,
                    KeyCode::KeyJ,
                    KeyCode::KeyG,
                    KeyCode::KeyQ,
                    KeyCode::F6,
                    KeyCode::Escape,
                    KeyCode::ArrowLeft,
                    KeyCode::ArrowRight,
                    KeyCode::ArrowUp,
                    KeyCode::ArrowDown,
                    KeyCode::KeyM,
                    KeyCode::KeyT,
                    KeyCode::KeyW,
                    KeyCode::KeyZ,
                    KeyCode::KeyN,
                    KeyCode::KeyD,
                    KeyCode::Slash,
                    KeyCode::KeyB,
                ]
                .into_iter()
                .find(|code| format!("{code:?}") == name)
                .unwrap();
                assert!(std::ptr::eq(
                    key_shortcut(PhysicalKey::Code(code), native_modifiers(modifiers)),
                    shortcut
                ));
            }
            NativeShortcutTrigger::AltDigits => {
                for code in [KeyCode::Digit1, KeyCode::Digit9, KeyCode::Digit0] {
                    assert!(std::ptr::eq(
                        key_shortcut(PhysicalKey::Code(code), Modifiers::ALT),
                        shortcut
                    ));
                }
            }
            NativeShortcutTrigger::AltShiftDigits => {
                for code in [KeyCode::Digit1, KeyCode::Digit9, KeyCode::Digit0] {
                    assert!(std::ptr::eq(
                        key_shortcut(PhysicalKey::Code(code), ALT_SHIFT),
                        shortcut
                    ));
                }
            }
            NativeShortcutTrigger::Copy => {
                assert!(std::ptr::eq(
                    key_shortcut(PhysicalKey::Code(KeyCode::KeyC), CTRL_SHIFT),
                    shortcut
                ));
            }
            NativeShortcutTrigger::Paste => {
                for (code, modifiers) in [
                    (KeyCode::KeyV, CTRL_SHIFT),
                    (KeyCode::Paste, Modifiers::empty()),
                ] {
                    assert!(std::ptr::eq(
                        key_shortcut(PhysicalKey::Code(code), modifiers),
                        shortcut
                    ));
                }
            }
            NativeShortcutTrigger::Quit => assert!(std::ptr::eq(
                key_shortcut(PhysicalKey::Code(KeyCode::KeyQ), ALT_SHIFT),
                shortcut
            )),
            NativeShortcutTrigger::OpenLink => assert!(std::ptr::eq(
                native_pointer_shortcut_for(
                    NativePlatform::Linux,
                    MouseButton::Left,
                    Modifiers::CTRL,
                )
                .unwrap(),
                shortcut
            )),
        }
    }
    assert_eq!(
        rows.iter()
            .filter(|(shortcut, _)| *shortcut == "Alt+/")
            .count(),
        1
    );
    assert!(rows.contains(&("Ctrl+click", "Open link")));
    // A popup taking one arrow key lists both keys on their own rows again.
    let split = shortcut_groups_for(
        NativePlatform::Linux,
        &[PopupEntry {
            id: "arrow".into(),
            label: "Arrow".into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: 0,
                key: "ArrowLeft".into(),
            }),
        }],
        eon_workspace_protocol::v53::Sidebar::Open,
        true,
    );
    let split = split
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| row.shortcut.as_str())
        .collect::<Vec<_>>();
    assert!(split.contains(&"Left") && split.contains(&"Right"));
    assert!(split.contains(&"Up / Down"));
    assert!(rows.contains(&("Alt+Z", "Money ops")));
    assert!(
        shortcut_groups_for(
            NativePlatform::Linux,
            &[],
            eon_workspace_protocol::v53::Sidebar::Open,
            true
        )
        .iter()
        .flat_map(|group| &group.rows)
        .all(|row| row.action != "Money ops")
    );

    assert_eq!(
        shortcut_viewer_command(false, KeyCode::Slash, Modifiers::ALT, false),
        Some(ShortcutViewerCommand::Toggle)
    );
    assert_eq!(
        shortcut_viewer_command(false, KeyCode::Slash, Modifiers::ALT, true),
        None
    );
    assert_eq!(
        shortcut_viewer_command(true, KeyCode::Escape, Modifiers::empty(), false),
        Some(ShortcutViewerCommand::Close)
    );
    assert_eq!(
        shortcut_viewer_command(true, KeyCode::KeyA, Modifiers::empty(), false),
        None
    );
    assert_eq!(
        workspace_shortcut(
            KeyCode::Slash,
            Modifiers::ALT,
            &[],
            "t1",
            None,
            Sidebar::Open,
            Default::default()
        ),
        None
    );

    let mut input = InputState::default();
    let slash = PhysicalKey::Code(KeyCode::Slash);
    assert!(input.consumes_shortcut(slash, ElementState::Pressed, false, true));
    assert!(input.consumes_shortcut(slash, ElementState::Pressed, true, false));
    assert!(input.consumes_shortcut(slash, ElementState::Released, false, false));
}

#[test]
fn shortcut_viewer_closes_on_a_press_outside_and_captures_its_release() {
    use ElementState::{Pressed, Released};

    // A press inside the dialog keeps the viewer open and holds nothing.
    let mut dismissal = None;
    assert_eq!(
        viewer_button(&mut dismissal, MouseButton::Left, Pressed, false),
        ViewerButton::Pass
    );
    assert_eq!(dismissal, None);
    // A press outside closes it, and its release reaches no terminal, then the hold ends.
    for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
        assert_eq!(
            viewer_button(&mut dismissal, button, Pressed, true),
            ViewerButton::Dismiss
        );
        assert_eq!(dismissal, Some(button));
        let other = if button == MouseButton::Left {
            MouseButton::Right
        } else {
            MouseButton::Left
        };
        assert_eq!(
            viewer_button(&mut dismissal, other, Released, false),
            ViewerButton::Pass,
            "only the dismissing button's release is captured"
        );
        assert_eq!(
            viewer_button(&mut dismissal, button, Released, false),
            ViewerButton::Capture
        );
        assert_eq!(
            viewer_button(&mut dismissal, button, Released, false),
            ViewerButton::Pass
        );
    }
    // A release lost with focus leaves no hold on the next press of that button.
    viewer_button(&mut dismissal, MouseButton::Left, Pressed, true);
    assert_eq!(
        viewer_button(&mut dismissal, MouseButton::Left, Pressed, false),
        ViewerButton::Pass
    );
    assert_eq!(
        viewer_button(&mut dismissal, MouseButton::Left, Released, false),
        ViewerButton::Pass
    );
}

#[test]
fn macos_uses_command_for_standard_host_actions_only() {
    use orbit_protocol::session::Modifiers;

    let action = |key, modifiers| {
        native_key_shortcut_for(
            NativePlatform::Macos,
            PhysicalKey::Code(key),
            modifiers,
            &[],
        )
        .map(|shortcut| shortcut.action)
    };
    assert_eq!(
        action(KeyCode::KeyC, Modifiers::SUPER),
        Some(NativeShortcutAction::Copy)
    );
    assert_eq!(
        action(KeyCode::KeyV, Modifiers::SUPER),
        Some(NativeShortcutAction::Paste)
    );
    assert_eq!(action(KeyCode::KeyC, CTRL_SHIFT), None);
    assert_eq!(action(KeyCode::KeyV, CTRL_SHIFT), None);
    assert_eq!(
        action(KeyCode::KeyH, Modifiers::ALT),
        Some(NativeShortcutAction::Focus(ShortcutDirection::Left))
    );
    assert_eq!(
        action(KeyCode::KeyH, CTRL_ALT),
        Some(NativeShortcutAction::MovePaneSideways(ShortcutSide::Left))
    );
    assert_eq!(
        native_pointer_shortcut_for(NativePlatform::Macos, MouseButton::Left, Modifiers::SUPER,)
            .map(|shortcut| shortcut.action),
        Some(NativeShortcutAction::OpenLink)
    );
    assert!(
        native_pointer_shortcut_for(NativePlatform::Macos, MouseButton::Left, Modifiers::CTRL,)
            .is_none()
    );

    let rows = shortcut_groups_for(
        NativePlatform::Macos,
        &[],
        eon_workspace_protocol::v53::Sidebar::Open,
        true,
    )
    .into_iter()
    .flat_map(|group| group.rows)
    .map(|row| row.shortcut)
    .collect::<Vec<_>>();
    for label in [
        "Command+C",
        "Command+V or Paste",
        "Command+click",
        "Option+H",
        "Control+Option+H",
        "Option+/",
    ] {
        assert!(rows.iter().any(|row| row == label), "{label}");
    }
    assert_eq!(
        link_hint_for(NativePlatform::Macos, "https://example.com/", &[], false),
        "https://example.com/\nCommand+click Open · Command+C Copy"
    );

    for (platform, program, arguments) in [
        (
            NativePlatform::Linux,
            "gio",
            vec!["open", "--", "https://example.com/"],
        ),
        (
            NativePlatform::Macos,
            "/usr/bin/open",
            vec!["-u", "https://example.com/"],
        ),
    ] {
        let command = link_command(platform, "https://example.com/");
        assert_eq!(command.get_program().to_str(), Some(program));
        assert_eq!(
            command
                .get_args()
                .map(|argument| argument.to_str().unwrap())
                .collect::<Vec<_>>(),
            arguments
        );
    }
}

#[test]
fn structural_shortcuts_do_not_repeat_and_popup_focus_is_explicit() {
    let actions = [
        CommonAction::CreateTab,
        CommonAction::Move(WorkspaceDirection::Left),
        CommonAction::CloseTab { tab: "t1".into() },
    ]
    .map(WorkspaceAction::Workspace);
    for action in actions.into_iter().chain([
        WorkspaceAction::CreatePane {
            tab: None,
            argv: Vec::new(),
            focus: true,
        },
        WorkspaceAction::CreateColumn,
        WorkspaceAction::ClosePane { pane: "p1".into() },
        WorkspaceAction::MovePaneSideways(Side::Right),
    ]) {
        assert!(sends_workspace_shortcut(
            &action,
            ElementState::Pressed,
            false
        ));
        assert!(!sends_workspace_shortcut(
            &action,
            ElementState::Pressed,
            true
        ));
        assert!(!sends_workspace_shortcut(
            &action,
            ElementState::Released,
            false
        ));
    }
    assert!(sends_workspace_shortcut(
        &WorkspaceAction::Workspace(CommonAction::Focus(WorkspaceDirection::Right)),
        ElementState::Pressed,
        true
    ));
    let mut snapshot = Snapshot {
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
        workspaces: vec![eon_workspace_protocol::v53::WorkspaceInfo {
            id: "s1".into(),
            persistent_id: Some(format!("ps-{:048x}", 1)),
            registration_error: None,
            name: None,
            tab_count: 1,
            attention: None,
            recency: 0,
        }],
        active_tab: "t1".into(),
        geometry: eon_workspace_protocol::v53::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: vec![],
        tabs: vec![Tab {
            inert: false,
            id: "t1".into(),
            directory: b"/tmp".to_vec(),
            pending: true,
            selected_pane: None,
            selected_popup: None,
            columns: Vec::new(),
            popups: vec![],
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
        sidebar: eon_workspace_protocol::v53::Sidebar::Open,
        attention_queue: Vec::new(),
    };
    show_test_popup(&mut snapshot);
    // Alt+Z (Project) and Alt+Shift+Y (Files) both observe the tab's one Files
    // pair, which the runtime checks (EON-C18).
    for (focused, intent) in [(true, InvokeIntent::Toggle), (false, InvokeIntent::Focus)] {
        for (key, modifiers, entry) in [
            (
                KeyCode::KeyZ,
                orbit_protocol::session::Modifiers::ALT,
                "project",
            ),
            (KeyCode::KeyY, ALT_SHIFT, "files"),
        ] {
            let action = popup_shortcut(key, modifiers, &snapshot, focused).unwrap();
            assert_eq!(
                action,
                WorkspaceAction::InvokePopup {
                    tab: "t1".into(),
                    entry: entry.into(),
                    expected_instance: Some("u1".into()),
                    intent
                }
            );
            eon_workspace_protocol::v53::check_popup_action(&snapshot, &action).unwrap();
        }
        let action = popup_shortcut(
            KeyCode::KeyZ,
            orbit_protocol::session::Modifiers::ALT,
            &snapshot,
            focused,
        )
        .unwrap();
        eon_workspace_protocol::v53::check_popup_action(&snapshot, &action).unwrap();
        assert!(!sends_workspace_shortcut(
            &action,
            ElementState::Pressed,
            true
        ));
    }
    for key in [KeyCode::Escape, KeyCode::Tab, KeyCode::Enter, KeyCode::KeyC] {
        assert!(
            popup_shortcut(
                key,
                orbit_protocol::session::Modifiers::empty(),
                &snapshot,
                true
            )
            .is_none()
        );
    }
}

#[test]
fn attention_inbox_binding_opens_under_every_sidebar() {
    let mut released = ReleasedShortcuts::default();
    released.insert("Alt+Q").unwrap();
    for open in [true, false] {
        assert_eq!(
            attention_inbox_command(
                open,
                KeyCode::KeyQ,
                session::Modifiers::ALT,
                false,
                &[],
                released
            ),
            None
        );
    }
    for sidebar in [Sidebar::Open, Sidebar::Closed, Sidebar::Off] {
        assert!(
            shortcut_groups_for(NativePlatform::Linux, &[], sidebar, true)
                .iter()
                .flat_map(|group| &group.rows)
                .any(|row| row.shortcut == "Alt+Q" && row.action == "Show the attention inbox"),
            "Alt+Q must open the attention inbox under {sidebar:?}"
        );
    }
}

#[test]
fn attention_inbox_keeps_the_queue_filter_and_entry_across_refreshes() {
    use eon_workspace_protocol::v53::{
        Attention, AttentionState, PopupGeometry, QueueEntry, WorkspaceInfo,
    };
    use orbit_protocol::session::Modifiers;
    assert_eq!(
        attention_inbox_command(
            false,
            KeyCode::KeyQ,
            Modifiers::ALT,
            false,
            &[],
            Default::default()
        ),
        Some(AttentionInboxCommand::Toggle)
    );
    let mut snapshot = Snapshot {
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
        active_tab: "t3".into(),
        workspaces: vec![
            WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 2,
                attention: None,
                recency: 1,
            },
            WorkspaceInfo {
                id: "s2".into(),
                persistent_id: Some(format!("ps-{:048x}", 2)),
                registration_error: None,
                name: Some("Review".into()),
                tab_count: 1,
                attention: None,
                recency: 0,
            },
        ],
        tabs: ["t3", "t2"]
            .into_iter()
            .map(|id| Tab {
                inert: false,
                id: id.into(),
                directory: b"/work/site".to_vec(),
                pending: false,
                selected_pane: Some(id.replace('t', "p")),
                selected_popup: None,
                columns: vec![eon_workspace_protocol::v53::Column {
                    expanded: id.replace('t', "p"),
                    panes: vec![eon_workspace_protocol::v53::Pane {
                        stopped_reason: None,
                        id: id.replace('t', "p"),
                        label: id.replace('t', "p"),
                        pinned_name: None,
                        tag: None,
                        session: format!("terminal-{id}"),
                        endpoint: format!("/tmp/{id}.sock").into_bytes(),
                        live: true,
                        attention: None,
                    }],
                }],
                popups: Vec::new(),
                attention_rollup: None,
            })
            .collect(),
        geometry: PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: Vec::new(),
        codex_quota: None,
        claude_quota: None,
        google_quota: None,
        google_quota_failure: None,
        codex_quota_failure: None,
        claude_quota_failure: None,
        running: None,
        busy: None,
        sidebar: Sidebar::Off,
        attention_queue: [
            ("s2", "t4", "p4", AttentionState::NeedsInput),
            ("s1", "t2", "p2", AttentionState::Error),
            ("s1", "t3", "p3", AttentionState::Finished),
        ]
        .into_iter()
        .map(|(workspace, tab, target, state)| QueueEntry {
            workspace: workspace.into(),
            tab: tab.into(),
            target: target.into(),
            attention: Attention {
                state,
                record: Some(eon_workspace_protocol::v53::AttentionRecord {
                    kind: None,
                    progress: None,
                    app: "codex".into(),
                    name: String::new(),
                    title: target.into(),
                    message: String::new(),
                    changed_at: 0,
                    stale: false,
                    others: 0,
                }),
            },
        })
        .collect(),
    };
    let mut inbox = AttentionInboxState {
        open: true,
        ..AttentionInboxState::default()
    };
    inbox.select(&snapshot, 0);
    let scene = |inbox: &AttentionInboxState, snapshot: &Snapshot| {
        DialogScene::attention_inbox(
            snapshot,
            inbox.filter,
            inbox.target(),
            PhysicalSize::new(1000, 700),
            CellMetrics::for_scale(1.0),
            inbox.scroll,
            0,
        )
    };
    let dialog = scene(&inbox, &snapshot);
    assert_eq!(
        dialog
            .attention_rows
            .iter()
            .map(|row| row.target.as_str())
            .collect::<Vec<_>>(),
        ["p4", "p2", "p3"]
    );
    assert_eq!(
        dialog
            .filters
            .iter()
            .map(|chip| chip.count)
            .collect::<Vec<_>>(),
        [3, 1, 1, 1]
    );
    for _ in 0..2 {
        inbox.set_filter(&snapshot, inbox.filter.step(false));
    }
    assert_eq!(inbox.filter, AttentionFilter::Error);
    assert_eq!(scene(&inbox, &snapshot).attention_rows[0].target, "p2");
    let mut model = WorkspaceModel::default();
    model.apply(eon_workspace_protocol::v53::Response::Snapshot(
        snapshot.clone(),
    ));
    let index = inbox.index(&snapshot).unwrap();
    let mut tagged = snapshot.clone();
    tagged.tabs[1].columns[0].panes[0].tag = Some("work".into());
    assert!(labels_only_change(&snapshot, &tagged));
    assert_eq!(
        model.apply(eon_workspace_protocol::v53::Response::Snapshot(tagged)),
        (true, false)
    );
    let mut tag_presentation = PresentationState::default();
    inbox.scroll = 17.0;
    inbox.reconcile(model.snapshot().unwrap(), index);
    tag_presentation.invalidate();
    assert_eq!(inbox.filter, AttentionFilter::Error);
    assert_eq!(inbox.target(), Some(("t2", "p2")));
    assert_eq!(inbox.scroll, 17.0);
    snapshot = model.snapshot().unwrap().clone();
    snapshot.attention_queue[1].attention.record =
        Some(eon_workspace_protocol::v53::AttentionRecord {
            kind: None,
            progress: None,
            app: "codex".into(),
            name: String::new(),
            title: "Updated".into(),
            message: String::new(),
            changed_at: 1,
            stale: false,
            others: 0,
        });
    assert_eq!(
        model.apply(eon_workspace_protocol::v53::Response::Snapshot(
            snapshot.clone()
        )),
        (false, false),
        "queue-only updates leave workspace geometry alone"
    );
    let mut presentation = PresentationState::default();
    presentation.publish(presentation.candidate(None));
    inbox.reconcile(model.snapshot().unwrap(), index);
    presentation.invalidate();
    assert!(
        !presentation.has_presented_geometry(),
        "queue-only refresh retires dialog hit targets and redraws"
    );
    assert_eq!(inbox.filter, AttentionFilter::Error);
    assert_eq!(inbox.target(), Some(("t2", "p2")));
    assert_ne!(dialog, scene(&inbox, &snapshot));
    assert_eq!(
        inbox.activation(&presentation),
        None,
        "Enter must not jump to a replacement before redraw"
    );
    presentation.publish(presentation.candidate(None));
    assert_eq!(
        inbox.activation(&presentation),
        Some(WorkspaceAction::FocusAttention {
            tab: "t2".into(),
            target: "p2".into()
        })
    );
    for _ in 0..2 {
        inbox.set_filter(&snapshot, inbox.filter.step(true));
    }
    inbox.move_highlight(&snapshot, false);
    assert_eq!(inbox.target(), Some(("t2", "p2")));
    assert_eq!(
        attention_inbox_command(
            true,
            KeyCode::Enter,
            Modifiers::empty(),
            false,
            &[],
            Default::default()
        ),
        Some(AttentionInboxCommand::Activate)
    );
    let index = inbox.index(&snapshot).unwrap();
    snapshot.attention_queue.remove(1);
    inbox.reconcile(&snapshot, index);
    presentation.invalidate();
    assert_eq!(
        inbox.activation(&presentation),
        None,
        "the replacement is not presented yet"
    );
    presentation.publish(presentation.candidate(None));
    assert_eq!(
        inbox.activation(&presentation),
        Some(WorkspaceAction::FocusAttention {
            tab: "t3".into(),
            target: "p3".into()
        })
    );
    assert_eq!(
        inbox.target(),
        Some(("t3", "p3")),
        "the replacement keeps its old index"
    );
    snapshot.attention_queue.pop();
    inbox.reconcile(&snapshot, index);
    assert_eq!(
        inbox.target(),
        Some(("t4", "p4")),
        "else highlight the last row"
    );
    snapshot.attention_queue.clear();
    inbox.reconcile(&snapshot, 0);
    assert_eq!(inbox.target(), None);
    assert_eq!(AttentionFilter::All.step(true), AttentionFilter::Finished);
    // Every local key, its repeat and matching release are captured; no bytes are produced.
    let mut input = InputState::default();
    for code in [
        KeyCode::KeyQ,
        KeyCode::Slash,
        KeyCode::KeyV,
        KeyCode::ArrowDown,
        KeyCode::Enter,
    ] {
        let key = PhysicalKey::Code(code);
        assert!(input.consumes_shortcut(key, ElementState::Pressed, false, true));
        assert!(input.consumes_shortcut(key, ElementState::Pressed, true, false));
        assert!(input.consumes_shortcut(key, ElementState::Released, false, false));
    }
}

#[test]
fn quit_key_lists_hints_and_yields_to_a_popup() {
    let quit = PhysicalKey::Code(KeyCode::KeyQ);
    let action = |entries: &[PopupEntry]| {
        native_key_shortcut_for(NativePlatform::Linux, quit, ALT_SHIFT, entries)
            .map(|shortcut| shortcut.action)
    };
    assert_eq!(action(&[]), Some(NativeShortcutAction::Quit));
    assert_eq!(
        native_key_shortcut_for(
            NativePlatform::Linux,
            quit,
            orbit_protocol::session::Modifiers::ALT,
            &[]
        )
        .map(|shortcut| shortcut.action),
        Some(NativeShortcutAction::ToggleInbox)
    );
    let label = "Quit: close the window, stop its terminals";
    let rows = |platform, entries: &[PopupEntry], running| {
        shortcut_groups_for(platform, entries, Sidebar::Open, running)
            .into_iter()
            .filter(|group| group.title == "Host")
            .flat_map(|group| group.rows)
            .filter(|row| row.action.starts_with(label))
            .map(|row| (row.shortcut, row.action))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows(NativePlatform::Linux, &[], true),
        [("Alt+Shift+Q".into(), label.into())]
    );
    assert_eq!(
        rows(NativePlatform::Macos, &[], true),
        [("Option+Shift+Q or Command+Q".into(), label.into())]
    );
    // Command+Q is macOS's close request, not a Quit binding; Linux leaves Super+Q to the
    // terminal, and a popup on Command+Q takes it.
    let command = orbit_protocol::session::Modifiers::SUPER;
    assert!(command_q_for(NativePlatform::Macos, quit, command, &[]));
    assert!(!command_q_for(NativePlatform::Linux, quit, command, &[]));
    assert!(!command_q_for(
        NativePlatform::Macos,
        quit,
        command.union(orbit_protocol::session::Modifiers::SHIFT),
        &[]
    ));
    assert!(!command_q_for(NativePlatform::Macos, quit, ALT_SHIFT, &[]));
    let files = [PopupEntry {
        id: "files".into(),
        label: "Files".into(),
        shortcut: PopupKey::Bound(eon_workspace_protocol::v53::Shortcut {
            modifiers: eon_workspace_protocol::v53::SUPER,
            key: "KeyQ".into(),
        }),
    }];
    assert!(!command_q_for(NativePlatform::Macos, quit, command, &files));
    // On macOS the row names the one key a popup takes; the other still quits.
    let macos_quit = |entries: &[PopupEntry]| {
        native_key_shortcut_for(NativePlatform::Macos, quit, ALT_SHIFT, entries)
            .map(|shortcut| shortcut.action)
    };
    assert_eq!(macos_quit(&files), Some(NativeShortcutAction::Quit));
    assert_eq!(
        rows(NativePlatform::Macos, &files, true),
        [(
            "Option+Shift+Q or Command+Q".into(),
            format!("{label} (Command+Q overridden by Files)")
        )]
    );
    // A popup on Alt+Shift+Q takes the key and its hint.
    let monitor = [PopupEntry {
        id: "monitor".into(),
        label: "Monitor".into(),
        shortcut: PopupKey::Bound(eon_workspace_protocol::v53::Shortcut {
            modifiers: eon_workspace_protocol::v53::ALT | eon_workspace_protocol::v53::SHIFT,
            key: "KeyQ".into(),
        }),
    }];
    assert_eq!(action(&monitor), None);
    assert_eq!(
        rows(NativePlatform::Linux, &monitor, true),
        [(
            "Alt+Shift+Q".into(),
            format!("{label} (overridden by Monitor)")
        )]
    );
    assert_eq!(macos_quit(&monitor), None);
    assert!(command_q_for(
        NativePlatform::Macos,
        quit,
        command,
        &monitor
    ));
    assert_eq!(
        rows(NativePlatform::Macos, &monitor, true),
        [(
            "Option+Shift+Q or Command+Q".into(),
            format!("{label} (Option+Shift+Q overridden by Monitor)")
        )]
    );
    // Without a running-windows summary (eonbase) there is no Quit.
    assert!(rows(NativePlatform::Linux, &[], false).is_empty());
}

#[test]
fn literal_shortcut_defaults_preserve_both_platforms() {
    use std::fmt::Write;

    for (platform, expected) in [
        (
            NativePlatform::Linux,
            include_str!("../../../tests/fixtures/shortcuts-linux.txt"),
        ),
        (
            NativePlatform::Macos,
            include_str!("../../../tests/fixtures/shortcuts-macos.txt"),
        ),
    ] {
        let mut actual = String::from(
            "# d2afbb1 literal defaults and viewer rows; do not regenerate from the shared table.\n[actions]\n",
        );
        for descriptor in FIXED_SHORTCUTS {
            writeln!(
                actual,
                "{:?}\t{}",
                descriptor.action,
                descriptor.trigger.display_label_for(platform)
            )
            .unwrap();
        }
        actual.push_str("[viewer]\n");
        for group in shortcut_groups_for(
            platform,
            &[],
            eon_workspace_protocol::v53::Sidebar::Open,
            true,
        ) {
            writeln!(actual, "[{}]", group.title).unwrap();
            for row in group.rows {
                writeln!(actual, "{}\t{}", row.shortcut, row.action).unwrap();
            }
        }
        assert_eq!(actual, expected, "{platform:?} shortcut defaults changed");
        let direct = eon_workspace_protocol::shortcuts::effective_keymap(
            platform,
            &[],
            eon_workspace_protocol::v53::Sidebar::Open,
            true,
            true,
            Default::default(),
            (&crate::fixture_input_lock(), &crate::fixture_input_lock()),
        );
        let direct_viewer: Vec<(&str, Vec<(&str, &str)>)> = direct
            .groups
            .iter()
            .map(|g| {
                (
                    g.title.as_str(),
                    g.rows
                        .iter()
                        .map(|r| (r.shortcut.as_str(), r.label.as_str()))
                        .collect(),
                )
            })
            .collect();
        let venus_viewer = shortcut_groups_for(
            platform,
            &[],
            eon_workspace_protocol::v53::Sidebar::Open,
            true,
        );
        let venus_viewer: Vec<(&str, Vec<(&str, &str)>)> = venus_viewer
            .iter()
            .map(|g| {
                (
                    g.title.as_str(),
                    g.rows
                        .iter()
                        .map(|r| (r.shortcut.as_str(), r.action.as_str()))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(direct_viewer, venus_viewer);
    }
}

#[test]
fn ordinary_shortcuts_keep_exact_modifiers_and_native_paste_stays_unconditional() {
    use orbit_protocol::session::Modifiers;
    for platform in [NativePlatform::Linux, NativePlatform::Macos] {
        for extra in [
            Modifiers::CAPS_LOCK,
            Modifiers::NUM_LOCK,
            Modifiers::ALT_SIDE,
        ] {
            assert!(
                native_key_shortcut_for(
                    platform,
                    PhysicalKey::Code(KeyCode::KeyH),
                    Modifiers::ALT.union(extra),
                    &[]
                )
                .is_none()
            );
            assert_eq!(
                native_key_shortcut_for(platform, PhysicalKey::Code(KeyCode::Paste), extra, &[])
                    .map(|shortcut| shortcut.action),
                Some(NativeShortcutAction::Paste)
            );
        }
    }
}

#[test]
fn paste_while_scrolled_sends_one_unchanged_paste_per_gesture() {
    use ElementState::{Pressed, Released};
    use ModifiersState as M;
    use orbit_protocol::{Screen, ScrollPosition};

    let (chord, modifiers) = match NATIVE_PLATFORM {
        NativePlatform::Linux => ("Ctrl+Shift+V", M::CONTROL | M::SHIFT),
        NativePlatform::Macos => ("Command+V", M::SUPER),
    };
    for (gesture, code, modifiers) in [
        (chord, KeyCode::KeyV, modifiers),
        ("Native Paste with Alt", KeyCode::Paste, M::ALT),
    ] {
        let mut app = shortcut_application();
        super::install_noop_window(&mut app);
        let sent = Transport::capture_next();
        app.start_orbit("unused-orbit.sock".into());
        app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
        let TransportEvent::Server(ServerMessage::Frame(mut frame)) =
            super::native::frame(1, Screen::Primary)
        else {
            unreachable!();
        };
        frame.scroll_position = ScrollPosition {
            rows_from_live: 3,
            history_rows: 10,
        };
        app.handle_transport(TransportEvent::Server(ServerMessage::Frame(frame)));
        assert!(app.terminal.scrolled_back(), "{gesture}");
        sent.try_iter().for_each(drop);
        app.input.set_modifiers(modifiers);

        let bytes = "paste é界\nsecond line".as_bytes();
        let mut reads = 0;
        let handled =
            [(Pressed, false), (Pressed, true), (Released, false)].map(|(state, repeat)| {
                let event = ShortcutKey {
                    physical_key: PhysicalKey::Code(code),
                    state,
                    repeat,
                };
                app.handle_keyboard_shortcut(&event, false, |app| {
                    assert!(app.begin_paste(), "{gesture}");
                    reads += 1;
                    app.finish_paste(Ok(ClientMessage::Paste(bytes.to_vec())));
                })
            });
        assert_eq!(
            sent.try_iter().collect::<Vec<_>>(),
            [ClientMessage::Paste(bytes.to_vec())],
            "{gesture}"
        );
        assert_eq!(handled, [true; 3], "{gesture}");
        assert_eq!(reads, 1, "{gesture}");
    }
}

#[test]
fn a_held_repeat_never_reaches_the_workspace_behind_a_dialog() {
    use ElementState::{Pressed, Released};
    use eon_workspace_protocol::v53::Response;

    let mut app = shortcut_application();
    super::install_noop_window(&mut app);
    let (workspace, queued) = WorkspaceTransport::capture();
    app.workspace_transport = Some(workspace);
    app.workspace_model
        .apply(Response::Snapshot(super::chrome::stack_snapshot(&[&[
            "p1", "p2",
        ]])));
    app.workspace_focus = WorkspaceFocus::Tabs;
    let focus_right = Outgoing::Action(WorkspaceAction::Workspace(CommonAction::Focus(
        WorkspaceDirection::Right,
    )));
    type Dialog = (&'static str, fn(&mut Application, bool));
    let dialogs: [Dialog; 4] = [
        ("shortcuts", |app, open| app.set_shortcut_viewer(open)),
        ("inbox", |app, open| app.set_attention_inbox(open)),
        ("window menu", |app, open| app.set_window_menu(open)),
        ("close prompt", |app, open| {
            app.change_dialog(|app| {
                app.close_prompt = open.then(|| ClosePrompt::new(PromptTarget::QuitWindow));
            });
        }),
    ];
    for (name, toggle) in dialogs {
        // The held key's first press arrived before any dialog opened and was not captured.
        assert!(shortcut_key(&mut app, KeyCode::ArrowRight, Pressed, false));
        assert_eq!(queued.try_recv().unwrap().0, focus_right, "{name}");
        toggle(&mut app, true);
        assert!(app.dialog_open(), "{name}");
        for repeat in [true, true] {
            assert!(
                shortcut_key(&mut app, KeyCode::ArrowRight, Pressed, repeat),
                "{name} repeat"
            );
            assert!(
                queued.try_recv().is_err(),
                "{name}: held repeat reached the workspace"
            );
        }
        assert!(
            shortcut_key(&mut app, KeyCode::ArrowRight, Released, false),
            "{name} release"
        );
        assert!(
            queued.try_recv().is_err(),
            "{name}: held release reached the workspace"
        );
        toggle(&mut app, false);
        assert!(!app.dialog_open(), "{name} closed");
    }

    // Alt+Shift+N still bypasses the unlocked shortcut viewer (VEN-C20).
    app.new_window_executable = None;
    app.set_shortcut_viewer(true);
    app.input
        .set_modifiers(ModifiersState::ALT | ModifiersState::SHIFT);
    assert!(shortcut_key(&mut app, KeyCode::KeyN, Pressed, false));
    assert!(
        app.terminal
            .model
            .notice()
            .is_some_and(|notice| notice.contains("new Eon window"))
    );
    assert!(queued.try_recv().is_err());
    assert!(shortcut_key(&mut app, KeyCode::KeyN, Released, false));
    app.input.set_modifiers(ModifiersState::empty());
    app.set_shortcut_viewer(false);

    // Holding a scroll key inside the open viewer scrolls on every repeat (VEN-C20).
    app.set_shortcut_viewer(true);
    assert!(app.shortcut_viewer.open);
    assert_eq!(app.shortcut_viewer.scroll, 0.0);
    let prepare = |app: &mut Application| {
        let metrics = app.window.as_ref().unwrap().renderer.metrics();
        app.dialog = app
            .dialog_scene_with(&crate::CellText(metrics))
            .map(std::rc::Rc::new);
    };
    prepare(&mut app);
    assert!(shortcut_key(&mut app, KeyCode::ArrowDown, Pressed, false));
    let mut scroll = app.shortcut_viewer.scroll;
    assert!(scroll > 0.0);
    for _ in 0..2 {
        prepare(&mut app);
        assert!(shortcut_key(&mut app, KeyCode::ArrowDown, Pressed, true));
        assert!(app.shortcut_viewer.scroll > scroll);
        scroll = app.shortcut_viewer.scroll;
    }
    assert!(shortcut_key(&mut app, KeyCode::ArrowDown, Released, false));
    assert!(queued.try_recv().is_err());
    app.set_shortcut_viewer(false);
}

#[test]
fn input_lock_respects_key_ownership_and_the_focused_surface() {
    use eon_workspace_protocol::v53::{ALT, Response, SHIFT};

    let mut app = shortcut_application();
    let mut snapshot = super::chrome::stack_snapshot(&[&["p1"]]);
    snapshot.input_lock = Shortcut {
        key: "KeyP".into(),
        modifiers: ALT | SHIFT,
    };
    snapshot.released_shortcuts.insert("Alt+M").unwrap();
    let install = |app: &mut Application, snapshot: &Snapshot| {
        app.workspace_model
            .apply(Response::Snapshot(snapshot.clone()));
    };
    install(&mut app, &snapshot);
    let key = |app: &mut Application, code, mods, state, repeat| {
        app.input.set_modifiers(mods);
        shortcut_key(app, code, state, repeat)
    };
    use ElementState::{Pressed, Released};
    let none = ModifiersState::empty();
    let alt = ModifiersState::ALT;
    let shift_alt = alt | ModifiersState::SHIFT;

    // A lock arriving from the CLI cannot turn a held Eon shortcut into a terminal release.
    assert!(key(&mut app, KeyCode::Slash, alt, Pressed, false));
    assert!(app.shortcut_viewer.open);
    snapshot.input_locked = true;
    install(&mut app, &snapshot);
    assert!(key(&mut app, KeyCode::Slash, none, Released, false));
    for (code, mods) in [
        (KeyCode::KeyN, shift_alt),
        (KeyCode::Slash, alt),
        (KeyCode::KeyQ, alt),
        (KeyCode::KeyD, shift_alt),
    ] {
        assert!(key(&mut app, code, mods, Pressed, false));
        assert!(key(&mut app, code, none, Released, false));
        assert!(app.shortcut_viewer.open);
    }
    assert!(!app.native_requests.exit);
    assert!(key(&mut app, KeyCode::Escape, none, Pressed, false));
    assert!(!app.shortcut_viewer.open);
    assert!(key(&mut app, KeyCode::Escape, none, Released, false));

    // Every intercepted accelerator stays local while the inbox has focus.
    app.set_attention_inbox(true);
    for (code, mods) in [
        (KeyCode::KeyN, shift_alt),
        (KeyCode::Slash, alt),
        (KeyCode::KeyQ, alt),
    ] {
        assert!(key(&mut app, code, mods, Pressed, false));
        assert!(key(&mut app, code, none, Released, false));
        assert!(app.attention_inbox.open);
    }
    app.set_attention_inbox(false);

    // The same keys use ordinary terminal input when no dialog or chrome owns focus.
    show_test_popup(&mut snapshot);
    install(&mut app, &snapshot);
    for (code, mods) in [
        (KeyCode::KeyN, shift_alt),
        (KeyCode::Slash, alt),
        (KeyCode::KeyQ, alt),
        (KeyCode::KeyM, alt),
        (KeyCode::KeyH, alt),
        (KeyCode::KeyY, shift_alt),
        (KeyCode::KeyI, shift_alt),
        (KeyCode::F6, none),
    ] {
        assert!(!key(&mut app, code, mods, Pressed, false));
    }

    app.set_workspace_focus(WorkspaceFocus::Tabs);
    assert!(key(&mut app, KeyCode::F6, none, Pressed, false));
    assert_eq!(app.workspace_focus, WorkspaceFocus::Tabs);
    assert!(key(&mut app, KeyCode::Escape, none, Pressed, false));
    assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);

    app.quit = QuitProgress::Stopping(1);
    assert!(key(&mut app, KeyCode::Enter, none, Pressed, false));
    assert!(key(&mut app, KeyCode::Enter, none, Released, false));

    assert!(key(&mut app, KeyCode::KeyP, shift_alt, Pressed, false));
    assert!(key(&mut app, KeyCode::KeyP, shift_alt, Pressed, true));
    snapshot.input_locked = false;
    install(&mut app, &snapshot);
    assert!(key(&mut app, KeyCode::KeyP, none, Released, false));
    assert!(key(&mut app, KeyCode::Slash, alt, Pressed, false));
    assert!(app.shortcut_viewer.open);
}

#[test]
fn input_lock_repeat_stays_with_toggle_when_its_modifier_releases_first() {
    use eon_workspace_protocol::v53::{ALT, Attention, AttentionState, QueueEntry, Response};

    let mut app = shortcut_application();
    let mut snapshot = super::chrome::stack_snapshot(&[&["p1", "p2"]]);
    snapshot.input_lock = Shortcut {
        key: "ArrowDown".into(),
        modifiers: ALT,
    };
    snapshot.attention_queue = ["p1", "p2"]
        .into_iter()
        .map(|target| QueueEntry {
            workspace: snapshot.workspace.clone(),
            tab: snapshot.active_tab.clone(),
            target: target.into(),
            attention: Attention {
                state: AttentionState::NeedsInput,
                record: None,
            },
        })
        .collect();
    app.workspace_model.apply(Response::Snapshot(snapshot));
    app.set_attention_inbox(true);
    let send =
        |app: &mut Application, state, repeat| shortcut_key(app, KeyCode::ArrowDown, state, repeat);
    assert_eq!(app.attention_inbox.target(), Some(("t1", "p1")));
    app.input.set_modifiers(ModifiersState::ALT);
    assert!(send(&mut app, ElementState::Pressed, false));
    app.input.set_modifiers(ModifiersState::empty());
    assert!(send(&mut app, ElementState::Pressed, true));
    assert!(send(&mut app, ElementState::Released, false));
    assert_eq!(app.attention_inbox.target(), Some(("t1", "p1")));
    assert!(send(&mut app, ElementState::Pressed, false));
    assert_eq!(app.attention_inbox.target(), Some(("t1", "p2")));
}

#[test]
fn inspected_popup_close_dispatches_held_chord_without_rearming() {
    let mut after = workspace_snapshot();
    after.entries[0].id = "sessions".into();
    after.tabs[0].popups.clear();
    for entry in [None, Some("sessions")] {
        let (_socket, mut eon, mut app, _) = shortcut_workspace();
        eon.answer_refresh(&after);
        app.workspace_model
            .apply(WorkspaceResponse::Snapshot(after.clone()));
        app.presentation.popup_close = Some(PopupClose::Waiting(Some(1), entry.map(String::from)));
        app.presentation
            .publish(app.presentation.candidate(Some(1)));
        app.presentation.invalidate();
        app.handle_workspace(WorkspaceEvent::PopupCloseInspected(1));
        assert!(app.presentation.popup_close.is_none());

        assert!(app.queue_workspace(WorkspaceAction::Workspace(CommonAction::Inspect)));
        if let Some(entry) = entry {
            let (mut exchange, action) = eon.exchange();
            assert_eq!(
                action,
                WorkspaceAction::InvokePopup {
                    tab: "t1".into(),
                    entry: entry.into(),
                    expected_instance: None,
                    intent: InvokeIntent::Toggle,
                }
            );
            write_response(&mut exchange, &after);
        }
        eon.answer_refresh(&after);
    }
}

#[test]
fn popup_shortcut_dispatches_once_after_close_before_repaint() {
    use super::{OrbitPeer, terminal_input_through_marker as input, terminal_test_key};
    use ElementState::{Pressed, Released};
    use session::{KeyAction::Press, PhysicalKey as OrbitKey};
    use workspace::PopupChange::{Closed, Hidden};

    let inspect = WorkspaceAction::Workspace(CommonAction::Inspect);
    let mut misses = Vec::new();
    for (change, pending) in [(Closed, false), (Hidden, false), (Hidden, true)] {
        let transient = change == Closed;
        for (early, repaint, cancel) in
            (0..8).map(|order| (order & 1 != 0, order & 2 != 0, order & 4 != 0))
        {
            if early && !transient && !pending || cancel && (!early || !transient) {
                continue;
            }
            let old = OrbitPeer::new("popup-old");
            let restored = OrbitPeer::new("popup-restored");
            let (_socket, mut eon, mut app, waits) = shortcut_workspace();
            super::install_noop_window(&mut app);

            let (entry, code) = if transient {
                ("sessions", KeyCode::KeyS)
            } else {
                ("files", KeyCode::KeyY)
            };
            let mut before = workspace_snapshot();
            before.entries[0].id = entry.into();
            before.entries[0].shortcut = PopupKey::Bound(Shortcut {
                modifiers: workspace::ALT | workspace::SHIFT,
                key: format!("{code:?}"),
            });
            let tab = &mut before.tabs[0];
            tab.columns[0].panes[0].endpoint =
                restored.socket.as_os_str().as_encoded_bytes().to_vec();
            tab.popups[0].endpoint = old.socket.as_os_str().as_encoded_bytes().to_vec();
            tab.popups[0].entry = entry.into();
            let mut after = before.clone();
            after.tabs[0].popups.retain(|_| !transient);
            before.tabs[0].selected_popup = Some("u1".into());
            if pending {
                before.tabs[0].pending = true;
                before.tabs[0].selected_pane = None;
                before.tabs[0].columns.clear();
            }
            let drain = |app: &mut Application| {
                let events = app.workspace_transport.as_ref().unwrap().catch_up();
                let inspected = events.contains(&WorkspaceEvent::PopupCloseInspected(1));
                app.apply_workspace_events(events);
                inspected
            };
            let paint = |app: &mut Application, revision| {
                app.presentation
                    .publish(app.presentation.candidate(revision));
            };
            eon.answer_refresh(&before);
            waits.recv_timeout(super::PEER_TIMEOUT).unwrap();
            drain(&mut app);
            let departing = old.accept();
            app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
            paint(&mut app, Some(1));

            assert!(!shortcut_key(&mut app, KeyCode::Escape, Pressed, false));
            let escape = terminal_test_key(OrbitKey::ESCAPE, Press, None);
            assert!(app.send(escape.clone()));
            app.input
                .commit_key(PhysicalKey::Code(KeyCode::Escape), Pressed);
            assert_eq!(input(&mut app, &departing), [escape]);
            let mut subscription = eon.subscription();
            write_subscription(&mut subscription, &subscribed());
            let (mut earlier, _) = eon.exchange();
            if transient && early && !cancel {
                app.handle_transport(TransportEvent::Server(ServerMessage::Exited { code: 0 }));
            }
            write_subscription(&mut subscription, &popup_event(1, change, "u1"));
            let chord = |app: &mut Application| {
                if repaint {
                    drain(app);
                    paint(app, None);
                    if !early {
                        app.handle_transport(super::native::frame(
                            0,
                            orbit_protocol::Screen::Primary,
                        ));
                    }
                }
                app.input
                    .set_modifiers(ModifiersState::ALT | ModifiersState::SHIFT);
                for (state, repeat) in [(Pressed, false), (Pressed, true), (Released, false)] {
                    assert!(shortcut_key(app, code, state, repeat));
                }
            };
            if early {
                chord(&mut app);
                if cancel {
                    app.input.set_modifiers(ModifiersState::empty());
                    assert!(!shortcut_key(&mut app, KeyCode::KeyX, Pressed, false));
                    let text = terminal_test_key(OrbitKey::X, Press, Some("x"));
                    assert!(app.send(text.clone()));
                    assert_eq!(input(&mut app, &departing), [text]);
                }
            }
            write_response(&mut earlier, &before);
            let (mut refresh, action) = eon.exchange();
            assert_eq!(action, inspect);
            drain(&mut app);
            write_response(&mut refresh, &after);
            let mut inspected = !transient;
            while !inspected || app.workspace_model.snapshot() != Some(&after) {
                waits.recv_timeout(super::PEER_TIMEOUT).unwrap();
                inspected |= drain(&mut app);
            }
            let pane = restored.accept();
            app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
            assert!(shortcut_key(&mut app, KeyCode::Escape, Released, false));
            if !early {
                chord(&mut app);
            }
            assert!(input(&mut app, &pane).is_empty());
            paint(&mut app, Some(1));
            assert!(app.queue_workspace(inspect.clone()));
            let (mut exchange, actual) = eon.exchange();
            let invoke = WorkspaceAction::InvokePopup {
                tab: "t1".into(),
                entry: entry.into(),
                expected_instance: (!transient).then(|| "u1".into()),
                intent: InvokeIntent::Toggle,
            };
            let expected = if cancel { &inspect } else { &invoke };
            if &actual != expected {
                misses.push((change, pending, early, repaint, cancel, actual.clone()));
            }
            if actual != inspect {
                write_response(&mut exchange, &after);
                assert_eq!(eon.exchange().1, inspect);
            }
        }
    }
    assert!(misses.is_empty(), "{misses:?}");
}

#[test]
fn keycap_hint_dismisses_on_resolved_escape_and_preserves_key_pairing() {
    use ElementState::{Pressed, Released};
    use KeyCode as K;
    use session::{KeyAction, PhysicalKey as OrbitKey};
    use winit::keyboard::{NamedKey as N, NativeKey};

    let mut app = shortcut_application();
    super::install_noop_window(&mut app);
    let sent =
        super::chrome::JumpRig::attach_to(&mut app, super::chrome::stack_snapshot(&[&["p1"]]));
    let drain = || {
        sent.try_iter()
            .filter_map(|m| match m {
                ClientMessage::Key(e) => Some((e.key, e.action)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let open_hint = |app: &mut Application| {
        app.hint_popup.popup(None);
        assert!(app.hint_popup.popup(Some(0)));
        app.window.as_ref().unwrap().native.redraw.set(false);
    };
    let send = |app: &mut Application, code: K, logical: Key, state: ElementState| {
        let key = ShortcutKey {
            physical_key: PhysicalKey::Code(code),
            state,
            repeat: false,
        };
        app.handle_native_key(key, &logical, KeyLocation::Standard, None, logical.clone());
    };
    let unresolved = Key::Unidentified(NativeKey::Unidentified);
    let pair = |key| [(key, KeyAction::Press), (key, KeyAction::Release)];

    // Unresolved logical key + physical Escape falls back to Escape (VEN-C2),
    // dismisses the open keycap hint, and delivers paired press+release to the terminal.
    open_hint(&mut app);
    send(&mut app, K::Escape, unresolved.clone(), Pressed);
    assert_eq!(app.hint_popup.shown(), None);
    assert!(app.window.as_ref().unwrap().native.redraw.replace(false));
    assert_eq!(app.input.held_keys(), 1);
    send(&mut app, K::Escape, unresolved.clone(), Released);
    assert!(!app.window.as_ref().unwrap().native.redraw.replace(false));
    assert_eq!(app.input.held_keys(), 0);
    assert_eq!(drain(), pair(OrbitKey::ESCAPE));

    // In chrome focus, the same key dismisses the hint, returns focus, and pairs capture.
    open_hint(&mut app);
    app.set_workspace_focus(WorkspaceFocus::Tabs);
    send(&mut app, K::Escape, unresolved.clone(), Pressed);
    assert_eq!(app.hint_popup.shown(), None);
    assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);
    send(&mut app, K::Escape, unresolved, Released);
    assert_eq!(app.input.held_keys(), 0);
    assert!(drain().is_empty());

    // Named-key remaps follow the resolved key: caps:escape dismisses and pins Escape
    // across a level-changed release; caps:swapescape resolves to CapsLock and keeps it open.
    open_hint(&mut app);
    send(&mut app, K::CapsLock, Key::Named(N::Escape), Pressed);
    assert_eq!(app.hint_popup.shown(), None);
    send(&mut app, K::CapsLock, Key::Named(N::CapsLock), Released);
    assert_eq!(app.input.held_keys(), 0);
    assert_eq!(drain(), pair(OrbitKey::ESCAPE));

    open_hint(&mut app);
    send(&mut app, K::Escape, Key::Named(N::CapsLock), Pressed);
    assert_eq!(app.hint_popup.shown(), Some(0));
    assert!(!app.window.as_ref().unwrap().native.redraw.replace(false));
    send(&mut app, K::Escape, Key::Named(N::CapsLock), Released);
    assert_eq!(app.input.held_keys(), 0);
    assert_eq!(drain(), pair(OrbitKey::CAPS_LOCK));
}
