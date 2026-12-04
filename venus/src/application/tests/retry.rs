use super::*;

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
    Application::new(args, EventSink::Host(Arc::new(|_| true)))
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
        app.handle_column_transport(0, TransportEvent::Server(ServerMessage::Busy));

        let status = app.status_for(false, app.presentation_candidate(None));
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
    use orbit_protocol::session::Failure;

    for (code, suppressed) in [
        (FailureCode::InvalidInput, false),
        (FailureCode::Protocol, true),
        (FailureCode::Terminal, true),
    ] {
        assert_eq!(
            server_failure_suppresses_retry(&ServerMessage::Failure(Failure {
                code,
                detail: "bounded".into(),
            })),
            suppressed
        );
    }
}

#[test]
fn retryable_loss_records_state_independently_of_retry_policy() {
    use orbit_protocol::session::Failure;

    let attached = || {
        let mut model = SessionModel::new();
        model.apply(ServerMessage::Attached).unwrap();
        model
    };
    let fail = |model: &mut SessionModel, code, detail: &str| {
        model
            .apply(ServerMessage::Failure(Failure {
                code,
                detail: detail.into(),
            }))
            .unwrap();
    };
    let mut suppressed = attached();
    fail(&mut suppressed, FailureCode::Terminal, "request rejected");
    assert_eq!(
        suppressed.notice(),
        Some("Orbit terminal failure: request rejected")
    );
    suppressed.apply(ServerMessage::Accepted).unwrap();
    assert_eq!(suppressed.notice(), None);
    fail(
        &mut suppressed,
        FailureCode::InvalidInput,
        "later rejected input",
    );
    assert_eq!(
        suppressed.notice(),
        Some("Orbit rejected input: later rejected input")
    );

    assert!(!apply_retryable_loss(
        &mut suppressed,
        "Orbit closed the local session".into(),
        true,
    ));
    assert!(matches!(
        suppressed.connection(),
        ConnectionState::Lost { detail } if detail == "Orbit closed the local session"
    ));
    assert!(!suppressed.is_attached());
    assert_eq!(suppressed.notice(), None);

    let mut protocol_failure = attached();
    fail(
        &mut protocol_failure,
        FailureCode::Protocol,
        "invalid mouse coordinates",
    );
    protocol_failure.set_venus_notice(LocalNoticeSource::Input, "late local notice");
    assert!(!apply_retryable_loss(
        &mut protocol_failure,
        "Orbit closed the local session".into(),
        true,
    ));
    assert_eq!(
        protocol_failure.notice(),
        Some("Orbit protocol failure: invalid mouse coordinates")
    );
    assert!(matches!(
        protocol_failure.connection(),
        ConnectionState::Lost { .. }
    ));

    let mut eligible = attached();
    assert!(apply_retryable_loss(
        &mut eligible,
        "Cannot read from Orbit: connection reset".into(),
        false,
    ));
    assert!(matches!(
        eligible.connection(),
        ConnectionState::Lost { detail }
            if detail == "Cannot read from Orbit: connection reset"
    ));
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

#[test]
fn reattach_hides_cached_terminal_from_winit_draw_and_accessibility() {
    use accesskit::ActivationHandler;
    let mut app = test_app(&["--workspace", "eon.sock"], Some("stdin-focus-v2"));
    install_noop_window(&mut app);
    app.window_focused = true;
    let _peer = Transport::capture_next();
    app.handle_workspace(WorkspaceEvent::Response(WorkspaceResponse::Snapshot(
        chrome::stack_snapshot(&[&["p1"]]),
    )));
    assert_reattach_hides_scene(
        &mut app,
        |app| app,
        (16, 1),
        true,
        |app, _| {
            app.render();
            assert_eq!(app.render_notice, None);
            let (a11y, _) = app.window.as_mut().unwrap().native.accessibility().unwrap();
            a11y.activation().request_initial_tree().unwrap()
        },
    );
}
