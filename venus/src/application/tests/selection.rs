use super::*;

#[test]
fn stalled_link_dispatcher_is_bounded_and_reaped() {
    let child = Command::new("sleep").arg("30").spawn().unwrap();
    let pid = child.id();
    let now = Instant::now();
    let mut opener = LinkOpener {
        child,
        deadline: now + Duration::from_secs(10),
    };
    assert!(opener.poll(now).is_none());
    assert!(
        opener
            .poll(now + Duration::from_secs(10))
            .unwrap()
            .unwrap_err()
            .contains("timed out")
    );
    drop(opener);
    // Signal 0 reaches an unreaped zombie and fails once the child is reaped.
    let status = Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    let reaped = !status.success();
    assert!(reaped, "dispatcher must be reaped");
}

#[test]
fn link_success_notice_clears_on_its_own_and_failures_persist() {
    let now = Instant::now();
    let mut opener = LinkOpener {
        child: Command::new("true").spawn().unwrap(),
        deadline: now + Duration::from_secs(10),
    };
    let handed = loop {
        if let Some(result) = opener.poll(now) {
            break result;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(handed, Ok("Link handed to the desktop handler."));
    let mut links = LinkInteraction::default();
    links.show_notice(handed.unwrap(), true, now, 0);
    let deadline = links.notice_deadline().unwrap();
    assert_eq!(deadline, now + LINK_SUCCESS_NOTICE);
    assert!(!links.expire_notice(deadline - Duration::from_millis(1)));
    assert!(
        links.expire_notice(deadline),
        "success clears with no input"
    );
    assert_eq!((links.notice(), links.notice_deadline()), (None, None));
    links.show_notice("Could not open link.", false, now, 0);
    assert!(!links.expire_notice(now + Duration::from_secs(3600)));
    assert_eq!(links.notice(), Some("Could not open link."));
}

#[test]
fn hyperlink_actions_require_current_presentation_and_safe_exact_uri() {
    let mut presentation = PresentationState::default();
    let first = presentation.candidate(Some(7));
    assert!(!presentation.is_current(first));
    presentation.publish(first);
    assert!(presentation.is_current(first));
    presentation.content_changed();
    assert!(!presentation.is_current(first));
    let second = presentation.candidate(Some(8));
    assert!(!presentation.is_current(second));
    presentation.publish(second);
    assert!(presentation.is_current(second));
    presentation.unpublish();
    assert!(!presentation.is_current(second));
    presentation.invalidate();
    presentation.publish(first);
    assert!(!presentation.is_current(first));

    for uri in [
        "https://example.com/exact?x=%26&y=2#part",
        "HTTP://localhost:8080/",
        "https://[::1]:443/a",
    ] {
        assert_eq!(validate_open_uri(uri), Ok(()), "{uri}");
    }
    for uri in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https:///bad",
        "https://user@example.com/",
        "https://example.com\\@evil.test",
        "https://example.com/%zz",
        "https://example.com/%0",
        "https://example.com/\n",
        "https://example.com/\u{202e}",
        "https://[bad]/",
        "https://example.com:99999/",
        "https://-bad.example/",
        "https://example.com/ space",
    ] {
        assert!(validate_open_uri(uri).is_err(), "{uri:?}");
    }
    assert!(validate_open_uri(&format!("https://example.com/{}", "x".repeat(4096))).is_err());
    assert!(validate_copy_uri("file:///tmp/a").is_ok());
    assert!(validate_copy_uri("https://example.com/\n").is_err());
    let target = "https://example.com/\u{202e}abc";
    assert_eq!(
        link_hint_for(NativePlatform::Linux, target, &[], false),
        "https://example.com/\\u{202e}abc\nCtrl+click Open · Ctrl+Shift+C Copy"
    );
    let copy_modifiers = copy_paste_modifiers(NATIVE_PLATFORM);
    assert!(link_copy_shortcut(
        PhysicalKey::Code(KeyCode::KeyC),
        copy_modifiers,
        &[],
        false,
        true,
    ));
    assert!(!link_copy_shortcut(
        PhysicalKey::Code(KeyCode::KeyC),
        copy_modifiers,
        &[],
        true,
        true,
    ));
    for key in [
        KeyCode::KeyO,
        KeyCode::Tab,
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::Enter,
        KeyCode::NumpadEnter,
        KeyCode::Escape,
    ] {
        assert!(!link_copy_shortcut(
            PhysicalKey::Code(key),
            copy_modifiers,
            &[],
            false,
            true,
        ));
    }
}

#[test]
fn revision_bound_selection_waits_for_a_recovered_surface() {
    let mouse = ClientMessage::Mouse(orbit_protocol::session::MouseEvent {
        action: orbit_protocol::session::MouseAction::Motion,
        button: None,
        modifiers: orbit_protocol::session::Modifiers::empty(),
        x: 0.0,
        y: 0.0,
    });
    let selection = ClientMessage::Selection(SelectionAction::Begin {
        frame_revision: 7,
        position: orbit_protocol::session::SelectionPosition { x: 0.0, y: 0.0 },
        time_ns: 0,
        modifiers: orbit_protocol::session::Modifiers::empty(),
    });

    assert!(can_follow_implicit_resize(&mouse));
    assert!(!can_follow_implicit_resize(&selection));
}

#[test]
fn copy_is_revision_free_but_waits_for_selection_finish() {
    use winit::event::ElementState::{Pressed, Released};

    let copy = ClientMessage::Selection(SelectionAction::Copy);
    assert!(selection_presentation_is_ready(&copy, false));
    assert!(!copy_is_ready(true, Pressed, false));
    assert!(copy_is_ready(false, Pressed, false));
    assert!(!copy_is_ready(false, Pressed, true));
    assert!(!copy_is_ready(false, Released, false));
}

#[test]
fn key_release_does_not_dismiss_clipboard_result() {
    let key = |action| {
        ClientMessage::Key(session::KeyEvent {
            action,
            key: session::PhysicalKey::UNIDENTIFIED,
            modifiers: session::Modifiers::empty(),
            consumed_modifiers: session::Modifiers::empty(),
            composing: false,
            text: None,
            unshifted_codepoint: None,
        })
    };

    assert!(!dismisses_clipboard_notice(
        LocalNoticeSource::Resize,
        &key(session::KeyAction::Press)
    ));
    assert!(!dismisses_clipboard_notice(
        LocalNoticeSource::Input,
        &key(session::KeyAction::Release)
    ));
    assert!(dismisses_clipboard_notice(
        LocalNoticeSource::Input,
        &key(session::KeyAction::Press)
    ));
}

#[test]
fn clipboard_failure_outranks_stale_link_notice() {
    assert_eq!(
        status_notice(Some("paste failed"), Some("link copied")),
        Some("paste failed")
    );
}

#[test]
fn clipboard_results_are_attributed_without_copying_terminal_cells() {
    use NativeClipboard::{Both, Standard};

    assert_eq!(
        clipboard_notice(Standard, Ok::<(), &str>(())),
        "Text copied to the native clipboard."
    );
    assert_eq!(
        clipboard_notice(Both, Ok::<(), &str>(())),
        "Text copied to the native clipboard and primary selection."
    );
    assert_eq!(
        clipboard_notice(Standard, Err("display unavailable")),
        "Venus could not write the native clipboard: display unavailable"
    );
}

#[test]
fn deferred_selection_preserves_order_bounds_and_cancel_ownership() {
    let begin = |revision| {
        ClientMessage::Selection(SelectionAction::Begin {
            frame_revision: revision,
            position: orbit_protocol::session::SelectionPosition { x: 1.0, y: 2.0 },
            time_ns: 3,
            modifiers: orbit_protocol::session::Modifiers::empty(),
        })
    };
    let finish = ClientMessage::Selection(SelectionAction::Finish {
        position: orbit_protocol::session::SelectionPosition { x: 1.0, y: 2.0 },
        modifiers: orbit_protocol::session::Modifiers::empty(),
    });
    let mut pending = VecDeque::from([
        begin(1),
        finish.clone(),
        begin(1),
        finish.clone(),
        ClientMessage::Selection(SelectionAction::Copy),
    ]);

    let first = take_deferred_selection(&mut pending, 7);
    assert!(matches!(
        first.as_slice(),
        [
            ClientMessage::Selection(SelectionAction::Begin {
                frame_revision: 7,
                ..
            }),
            ClientMessage::Selection(SelectionAction::Finish { .. })
        ]
    ));
    assert!(matches!(
        pending.front(),
        Some(ClientMessage::Selection(SelectionAction::Begin { .. }))
    ));

    assert_eq!(take_deferred_selection(&mut pending, 8).len(), 2);
    assert_eq!(
        take_deferred_selection(&mut pending, 9),
        [ClientMessage::Selection(SelectionAction::Copy)]
    );
    assert!(pending.is_empty());

    pending.resize(
        MAX_DEFERRED_SELECTION_MESSAGES,
        ClientMessage::Selection(SelectionAction::Copy),
    );
    assert!(!queue_deferred_selection(
        &mut pending,
        ClientMessage::Selection(SelectionAction::Copy)
    ));

    let local_begin = VecDeque::from([ClientMessage::Selection(SelectionAction::Copy), begin(1)]);
    let server_finish = VecDeque::from([finish]);
    let ready = SelectionGate::Ready;
    let empty = VecDeque::new();
    assert!(!pointer_sequence_needs_cancel(&ready, true, &local_begin));
    assert!(pointer_sequence_needs_cancel(&ready, false, &server_finish));
    assert!(pointer_sequence_needs_cancel(
        &SelectionGate::AwaitingFinish,
        false,
        &empty
    ));
    assert!(pointer_sequence_needs_cancel(&ready, true, &empty));
    assert!(!pointer_sequence_needs_cancel(&ready, false, &empty));
}

#[test]
fn selection_gate_waits_for_finish_and_its_authoritative_presentation() {
    let mut gate = SelectionGate::Ready;

    assert!(gate.admits(7));
    gate.finish_sent();
    assert!(!gate.admits(7));

    gate.finish_received(8);
    assert!(!gate.admits(7));
    assert!(gate.admits(8));

    gate.finish_sent();
    gate.finish_received(8);
    assert!(gate.admits(9));
}

fn paste_app(events: EventSink) -> Application {
    let args = crate::launch::launch_arguments(["orbit.sock".into()], None).unwrap();
    let mut app = Application::new(args, events);
    super::install_noop_window(&mut app);
    app.window_focused = true;
    app
}

fn attach_paste_peer(app: &mut Application, name: &str) -> (super::OrbitPeer, UnixStream) {
    let peer = super::OrbitPeer::new(name);
    app.start_orbit(peer.socket.clone());
    let stream = peer.accept();
    app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
    (peer, stream)
}

fn finish_test_paste(app: &mut Application, text: &str) {
    let event = UserEvent::PasteRead(Ok(ClientMessage::Paste(text.as_bytes().to_vec())));
    app.handle_user_event(event, |_, _| {});
}

#[test]
fn paste_during_quiet_reattach_shows_a_refusal() {
    let mut app = paste_app(EventSink::Host(Arc::new(|_| true)));
    let snapshot = super::chrome::quit_snapshot();
    app.workspace_model
        .apply(WorkspaceResponse::Snapshot(snapshot));
    let (peer, mut old) = attach_paste_peer(&mut app, "paste");
    assert!(app.begin_paste());
    assert!(!app.begin_paste());
    assert!(app.status().contains("already pending"));
    assert!(super::terminal_input_through_marker(&mut app, &old).is_empty());

    app.resync_terminal_images();
    assert!(app.status().is_empty());
    assert!(!app.begin_paste());
    assert_eq!(
        app.status(),
        "Venus could not paste from the native clipboard: no focused terminal is ready to receive paste."
    );
    let current = peer.accept();
    app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
    assert!(!app.begin_paste());
    finish_test_paste(&mut app, "late");
    assert_eq!(old.read(&mut [0]).unwrap(), 0);
    assert!(super::terminal_input_through_marker(&mut app, &current).is_empty());

    assert!(app.begin_paste());
    finish_test_paste(&mut app, "界");
    finish_test_paste(&mut app, "extra completion");
    assert_eq!(
        super::terminal_input_through_marker(&mut app, &current),
        [ClientMessage::Paste("界".as_bytes().to_vec())]
    );
}

#[test]
fn a_paste_retires_when_terminal_eligibility_is_interrupted() {
    let mut app = paste_app(EventSink::Host(Arc::new(|_| true)));
    let (_peer, stream) = attach_paste_peer(&mut app, "paste-eligibility");
    let unlocked = super::chrome::stack_snapshot(&[&["p1"]]);
    app.workspace_model
        .apply(WorkspaceResponse::Snapshot(unlocked.clone()));
    let mut locked = unlocked.clone();
    locked.input_locked = true;
    type Transition = fn(&mut Application);
    let cases: [(&str, Transition); 3] = [
        ("native focus", |app| {
            app.route_window_event(WindowEvent::Focused(false));
            app.route_window_event(WindowEvent::Focused(true));
        }),
        ("chrome focus", |app| {
            app.set_workspace_focus(WorkspaceFocus::Sidebar);
            app.set_workspace_focus(WorkspaceFocus::Terminal);
        }),
        ("dialog", |app| {
            app.change_dialog(|app| app.shortcut_viewer.open = true);
            app.change_dialog(|app| app.shortcut_viewer.open = false);
        }),
    ];
    for (cause, transition) in cases {
        assert!(app.begin_paste(), "{cause}");
        app.dispatch(transition);
        finish_test_paste(&mut app, cause);
        let input = super::terminal_input_through_marker(&mut app, &stream);
        assert!(input.is_empty(), "{cause}");
    }

    assert!(app.begin_paste());
    let batch = [locked, unlocked]
        .map(|snapshot| WorkspaceEvent::Response(WorkspaceResponse::Snapshot(snapshot)));
    app.dispatch(|app| app.apply_workspace_events(batch.into()));
    finish_test_paste(&mut app, "retired by lock");
    assert!(super::terminal_input_through_marker(&mut app, &stream).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_paste_read_leaves_the_event_loop_free() {
    use std::sync::mpsc;

    let (events, inbox) = mpsc::channel();
    let mut app = paste_app(EventSink::Host(Arc::new(move |event| {
        events.send(event).is_ok()
    })));
    let (_peer, _stream) = attach_paste_peer(&mut app, "paste-worker");
    assert!(app.begin_paste());
    let (entered, started) = mpsc::channel();
    let (release, wait) = mpsc::channel::<()>();
    let owner = thread::current().id();
    app.read_winit_paste(move || {
        let off_loop = thread::current().id() != owner;
        entered.send(off_loop).unwrap();
        if off_loop {
            wait.recv().unwrap();
        }
        Err("provider unavailable".into())
    });
    let watchdog = Duration::from_secs(5);
    let off_loop = started.recv_timeout(watchdog).unwrap();
    assert!(off_loop, "read ran on the event loop");
    app.handle_user_event(
        UserEvent::WindowCommandFailed("another event".into()),
        |_, _| {},
    );
    assert_eq!(app.terminal.model.notice(), Some("another event"));
    release.send(()).unwrap();
    let result = std::iter::from_fn(|| inbox.recv_timeout(watchdog).ok())
        .find(|event| matches!(event, UserEvent::PasteRead(_)))
        .expect("one clipboard completion");
    app.handle_user_event(result, |_, _| {});
    assert!(app.status().ends_with("provider unavailable"));
    assert!(app.begin_paste());
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_paste_pipe_discards_partial_text_and_preserves_eof() {
    let (pipe, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"prefix").unwrap();
    let deadline = Instant::now() + Duration::from_millis(10);
    let result = clipboard_paste_message(ClipboardPipe { pipe, deadline });
    assert_eq!(result, Err(CLIPBOARD_UNAVAILABLE.into()));
    drop(writer);

    let (pipe, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"complete").unwrap();
    drop(writer);
    let mut ready = ClipboardPipe {
        pipe,
        deadline: Instant::now(),
    };
    let expired = ready.read(&mut [0]).unwrap_err();
    assert_eq!(expired.kind(), io::ErrorKind::TimedOut);
    ready.deadline = Instant::now() + Duration::from_secs(5);
    assert_eq!(
        clipboard_paste_message(ready),
        Ok(ClientMessage::Paste(b"complete".to_vec()))
    );
}

#[test]
fn native_clipboard_text_becomes_one_bounded_semantic_paste() {
    let text = "first\n界\0second";
    assert_eq!(
        clipboard_paste_message(text.as_bytes()),
        Ok(ClientMessage::Paste(text.as_bytes().to_vec()))
    );
    assert_eq!(
        clipboard_paste_message(&b""[..]).unwrap_err(),
        "The native clipboard contains no text"
    );
    let mut oversized = io::Cursor::new(vec![b'x'; session::MAX_PASTE_BYTES + 2]);
    assert_eq!(
        clipboard_paste_message(&mut oversized).unwrap_err(),
        format!(
            "Native clipboard text exceeds the {} byte paste limit",
            session::MAX_PASTE_BYTES
        )
    );
    assert_eq!(oversized.position(), session::MAX_PASTE_BYTES as u64 + 1);
    assert_eq!(
        clipboard_paste_message(&[0xff][..]).unwrap_err(),
        "stream did not contain valid UTF-8"
    );
    assert_eq!(
        clipboard_paste_notice("display unavailable"),
        "Venus could not paste from the native clipboard: display unavailable"
    );
}

#[test]
fn clipboard_effects_preserve_native_targets() {
    use NativeClipboard::{Both, Primary, Standard};

    assert!(matches!(
        native_clipboard_for(
            NativePlatform::Linux,
            &ClipboardEffect::SelectionCopy {
                location: ClipboardLocation::Selection,
                text: String::new(),
            }
        ),
        Both
    ));
    assert!(matches!(
        native_clipboard_for(
            NativePlatform::Linux,
            &ClipboardEffect::SelectionCopy {
                location: ClipboardLocation::Standard,
                text: String::new(),
            }
        ),
        Standard
    ));
    assert!(matches!(
        native_clipboard_for(
            NativePlatform::Linux,
            &ClipboardEffect::TerminalWrite {
                location: ClipboardLocation::Selection,
                text: String::new(),
            }
        ),
        Primary
    ));
    for effect in [
        ClipboardEffect::SelectionCopy {
            location: ClipboardLocation::Selection,
            text: String::new(),
        },
        ClipboardEffect::SelectionCopy {
            location: ClipboardLocation::Primary,
            text: String::new(),
        },
        ClipboardEffect::TerminalWrite {
            location: ClipboardLocation::Standard,
            text: String::new(),
        },
    ] {
        assert_eq!(
            native_clipboard_for(NativePlatform::Macos, &effect),
            Standard
        );
    }
}
