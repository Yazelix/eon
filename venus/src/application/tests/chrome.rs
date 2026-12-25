use super::*;
use crate::application::shortcuts::{ALT_SHIFT, WORKSPACES_ENTRY};
use eon_workspace_protocol::v53::{InvokeIntent, Pane, Response, Tab};

#[test]
fn sidebar_wheel_routes_only_the_visible_card() {
    use eon_workspace_protocol::v53::{Attention, AttentionState, Column, Sidebar};
    let mut snapshot = quit_snapshot();
    snapshot.sidebar = Sidebar::Open;
    let pane = Pane {
        stopped_reason: None,
        id: "p1".into(),
        label: "p1".into(),
        pinned_name: None,
        tag: None,
        session: "terminal-p1".into(),
        endpoint: b"/run/p1".to_vec(),
        live: true,
        attention: Some(Attention {
            state: AttentionState::Unavailable,
            record: None,
        }),
    };
    let panes = (1..=14)
        .map(|index| {
            let mut pane = pane.clone();
            pane.id = format!("p{index}");
            pane
        })
        .collect();
    snapshot.tabs = vec![Tab {
        inert: false,
        id: "t1".into(),
        directory: b"/work".to_vec(),
        pending: false,
        selected_pane: Some("p1".into()),
        selected_popup: None,
        columns: vec![Column {
            expanded: "p1".into(),
            panes,
        }],
        popups: vec![],
        attention_rollup: Some(AttentionState::Unavailable),
    }];
    snapshot.active_tab = "t1".into();
    let metrics = CellMetrics::for_scale(1.0);
    let scene = WorkspaceScene::from_snapshot(
        &snapshot,
        PhysicalSize::new(1600, 450),
        metrics,
        0.0,
        0.0,
        |_, text| (text.into(), text.len() as f32 * metrics.width),
    );
    let card = scene.sidebar().unwrap();
    for point in [
        PhysicalPosition::new(f64::from(card.left + 1.0), f64::from(card.top + 1.0)),
        PhysicalPosition::new(
            f64::from(card.right() - 1.0),
            f64::from(card.bottom() - 1.0),
        ),
    ] {
        assert_eq!(
            sidebar_wheel(
                &scene,
                point,
                MouseScrollDelta::LineDelta(0.0, -1.0),
                metrics
            ),
            Some(3.0 * metrics.height)
        );
        assert_eq!(
            sidebar_wheel(
                &scene,
                point,
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -0.25)),
                metrics
            ),
            Some(0.25)
        );
        assert_eq!(
            sidebar_wheel(
                &scene,
                point,
                MouseScrollDelta::LineDelta(0.0, 1.0),
                metrics
            ),
            Some(0.0)
        );
        assert_eq!(
            sidebar_wheel(
                &scene,
                point,
                MouseScrollDelta::LineDelta(0.0, f32::NAN),
                metrics
            ),
            Some(0.0)
        );
    }
    assert_eq!(
        sidebar_wheel(
            &scene,
            PhysicalPosition::new(f64::from(card.right() + 10.0), f64::from(card.top + 10.0)),
            MouseScrollDelta::LineDelta(0.0, -1.0),
            metrics
        ),
        None
    );
    snapshot.sidebar = Sidebar::Closed;
    let hidden = WorkspaceScene::from_snapshot(
        &snapshot,
        PhysicalSize::new(1600, 450),
        metrics,
        0.0,
        0.0,
        |_, text| (text.into(), text.len() as f32 * metrics.width),
    );
    assert_eq!(
        sidebar_wheel(
            &hidden,
            PhysicalPosition::new(f64::from(card.left), f64::from(card.top)),
            MouseScrollDelta::LineDelta(0.0, -1.0),
            metrics
        ),
        None
    );
}

#[test]
fn close_prompt_asks_for_a_final_close() {
    use orbit_protocol::session::Modifiers;

    let pane = |id: &str| Pane {
        stopped_reason: None,
        label: id.into(),
        pinned_name: None,
        tag: None,
        id: id.into(),
        session: format!("terminal-{id}"),
        endpoint: id.as_bytes().to_vec(),
        live: true,
        attention: None,
    };
    let tab = |id: &str, panes: &[&str]| Tab {
        inert: false,
        id: id.into(),
        directory: b"/tmp".to_vec(),
        pending: false,
        selected_pane: panes.first().map(|pane| (*pane).into()),
        selected_popup: None,
        columns: vec![eon_workspace_protocol::v53::Column {
            panes: panes.iter().map(|id| pane(id)).collect(),
            expanded: panes
                .first()
                .map_or_else(String::new, |pane| (*pane).into()),
        }],
        popups: vec![],
        attention_rollup: None,
    };
    let snapshot = |tabs: Vec<Tab>| Snapshot {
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
            tab_count: tabs.len(),
            attention: None,
            recency: 0,
        }],
        active_tab: "t1".into(),
        geometry: eon_workspace_protocol::v53::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: vec![],
        tabs,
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
    let close_tab =
        |id: &str| WorkspaceAction::Workspace(CommonAction::CloseTab { tab: id.into() });
    let close_pane = |id: &str| WorkspaceAction::ClosePane { pane: id.into() };

    let one = snapshot(vec![tab("t1", &["p1"])]);
    assert_eq!(final_close_tab(&one, &close_tab("t1")), Some("t1".into()));
    assert_eq!(final_close_tab(&one, &close_pane("p1")), Some("t1".into()));
    assert_eq!(final_close_tab(&one, &close_tab("t2")), None);
    assert_eq!(
        final_close_tab(
            &one,
            &WorkspaceAction::Workspace(CommonAction::Focus(WorkspaceDirection::Left))
        ),
        None
    );
    // Runtime refuses a pane close under a popup, so it is not asked about.
    let mut covered = one.clone();
    show_test_popup(&mut covered);
    assert_eq!(final_close_tab(&covered, &close_pane("p1")), None);
    assert_eq!(
        final_close_tab(&covered, &close_tab("t1")),
        Some("t1".into())
    );
    let stacked = snapshot(vec![tab("t1", &["p1", "p2"])]);
    assert_eq!(final_close_tab(&stacked, &close_pane("p1")), None);
    let mut two = snapshot(vec![tab("t1", &["p1"]), tab("t2", &["p2"])]);
    two.active_tab = "t2".into();
    assert_eq!(final_close_tab(&two, &close_tab("t1")), None);
    assert_eq!(final_close_tab(&two, &close_pane("p1")), None);
    // With another workspace, closing the shown one's last tab asks too.
    let mut shared = one.clone();
    shared
        .workspaces
        .push(eon_workspace_protocol::v53::WorkspaceInfo {
            id: "s2".into(),
            persistent_id: Some(format!("ps-{:048x}", 2)),
            registration_error: None,
            name: None,
            tab_count: 1,
            attention: None,
            recency: 0,
        });
    assert_eq!(
        final_close_tab(&shared, &close_tab("t1")),
        Some("t1".into())
    );
    assert_eq!(
        final_close_tab(&shared, &close_pane("p1")),
        Some("t1".into())
    );
    // An open prompt is worded from each snapshot, so one that adds a workspace repaints
    // it as closing the shown workspace.
    let mut model = WorkspaceModel::default();
    model.apply(eon_workspace_protocol::v53::Response::Snapshot(one.clone()));
    let worded = |model: &WorkspaceModel| close_prompt_workspace(model.snapshot().unwrap());
    assert_eq!(worded(&model), None);
    assert_eq!(
        model.apply(eon_workspace_protocol::v53::Response::Snapshot(shared)),
        (true, false)
    );
    assert_eq!(worded(&model).as_deref(), Some("s1"));

    // The prompt keeps its close while the named tab and pane live, even when a tab appears
    // and becomes active.
    let prompt = |action| {
        ClosePrompt::new(PromptTarget::CloseTab {
            tab: "t1".into(),
            action,
        })
    };
    let tab_prompt = prompt(close_tab("t1"));
    assert_eq!(two.active_tab, "t2");
    assert!(matches!(
        &tab_prompt.target,
        PromptTarget::CloseTab { tab, action }
            if tab == "t1" && *action == close_tab("t1")
    ));
    assert!(tab_prompt.names_live_target(&two));
    let pane_prompt = prompt(close_pane("p1"));
    assert!(matches!(
        &pane_prompt.target,
        PromptTarget::CloseTab { tab, action }
            if tab == "t1" && *action == close_pane("p1")
    ));
    assert!(pane_prompt.names_live_target(&two));
    assert!(!prompt(close_pane("p1")).names_live_target(&snapshot(vec![tab("t1", &["p2"])])));
    assert!(!prompt(close_tab("t1")).names_live_target(&snapshot(vec![tab("t2", &["p2"])])));

    assert_eq!(
        close_prompt_answer(KeyCode::Enter, Modifiers::empty()),
        Some(true)
    );
    assert_eq!(
        close_prompt_answer(KeyCode::Escape, Modifiers::empty()),
        Some(false)
    );
    assert_eq!(close_prompt_answer(KeyCode::Enter, Modifiers::SHIFT), None);
    assert_eq!(close_prompt_answer(KeyCode::KeyY, Modifiers::empty()), None);

    // Alt+Shift+D detaches unless a configured popup takes the key.
    let detach = PhysicalKey::Code(KeyCode::KeyD);
    let files = [PopupEntry {
        id: "files".into(),
        label: "Files".into(),
        shortcut: PopupKey::Bound(Shortcut {
            modifiers: eon_workspace_protocol::v53::ALT | eon_workspace_protocol::v53::SHIFT,
            key: "KeyD".into(),
        }),
    }];
    assert_eq!(
        native_key_shortcut_for(NATIVE_PLATFORM, detach, ALT_SHIFT, &[])
            .map(|shortcut| shortcut.action),
        Some(NativeShortcutAction::Detach)
    );
    assert!(native_key_shortcut_for(NATIVE_PLATFORM, detach, ALT_SHIFT, &files).is_none());
    assert!(detach_chord(&[]).is_some());
    assert_eq!(detach_chord(&files), None);

    // After a failed Stop the window names the Quit chord that retries it, unless a configured
    // popup takes that key.
    #[cfg(target_os = "linux")]
    assert_eq!(
        stop_incomplete_notice(&[], false),
        "Quit did not finish; press Alt+Shift+Q to retry."
    );
    let agent = [PopupEntry {
        id: "agent".into(),
        label: "Agent".into(),
        shortcut: PopupKey::Bound(Shortcut {
            modifiers: eon_workspace_protocol::v53::ALT | eon_workspace_protocol::v53::SHIFT,
            key: "KeyQ".into(),
        }),
    }];
    assert_eq!(
        stop_incomplete_notice(&agent, false),
        "Quit did not finish."
    );
}

#[test]
fn zoom_names_the_tab_panes_columns_and_selected_pane() {
    let pane = |id: &str| Pane {
        stopped_reason: None,
        label: id.into(),
        pinned_name: None,
        tag: None,
        id: id.into(),
        session: format!("terminal-{id}"),
        endpoint: id.as_bytes().to_vec(),
        live: true,
        attention: None,
    };
    let column = |panes: &[&str]| eon_workspace_protocol::v53::Column {
        panes: panes.iter().map(|id| pane(id)).collect(),
        expanded: panes[0].into(),
    };
    let tab = |id: &str, selected: &str, columns| Tab {
        inert: false,
        pending: false,
        selected_popup: None,
        popups: Vec::new(),
        id: id.into(),
        directory: b"/tmp/eon".to_vec(),
        selected_pane: Some(selected.into()),
        columns,
        attention_rollup: None,
    };
    let snapshot = |active: &str, tabs: Vec<Tab>| Snapshot {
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
            tab_count: tabs.len(),
            attention: None,
            recency: 0,
        }],
        active_tab: active.into(),
        tabs,
        geometry: eon_workspace_protocol::v53::PopupGeometry {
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
        sidebar: eon_workspace_protocol::v53::Sidebar::Open,
        attention_queue: Vec::new(),
    };
    let two = |selected| {
        snapshot(
            "t1",
            vec![
                tab("t1", selected, vec![column(&["p1"]), column(&["p2"])]),
                tab("t2", "p9", vec![column(&["p8"]), column(&["p9"])]),
            ],
        )
    };
    let waiting = || PendingPaneAction {
        workspace: "s1".into(),
        tab: "t1".into(),
        pane: "p2".into(),
        ticket: 7,
        accepted: false,
        action: PaneHeaderAction::Zoom,
        activate: true,
    };
    let mut pending = waiting();
    assert_eq!(pending.update(Some(&two("p1")), None), None);
    assert_eq!(
        pending.update(Some(&two("p2")), Some((8, true))),
        None,
        "another request's answer must not zoom"
    );
    assert_eq!(
        pending.update(Some(&two("p2")), Some((7, true))),
        Some(true)
    );
    assert_eq!(
        waiting().update(Some(&two("p2")), Some((7, false))),
        Some(false)
    );
    assert_eq!(
        waiting().update(Some(&two("p1")), Some((7, true))),
        Some(false),
        "an accepted answer must still select the exact pane"
    );
    assert_eq!(waiting().update(None, None), Some(false));
    let mut displaced = two("p1");
    displaced.workspace = "s2".into();
    assert_eq!(waiting().update(Some(&displaced), None), Some(false));
    displaced = two("p1");
    displaced.active_tab = "t2".into();
    assert_eq!(waiting().update(Some(&displaced), None), Some(false));
    displaced = two("p1");
    show_test_popup(&mut displaced);
    assert_eq!(waiting().update(Some(&displaced), None), Some(false));
    displaced = two("p1");
    displaced.tabs[0]
        .columns
        .retain(|column| column.expanded != "p2");
    assert_eq!(waiting().update(Some(&displaced), None), Some(false));
    let zoom = zoom_target(&two("p2"));
    assert!(zoom.is_some());
    // Structural changes end zoom; a covering popup keeps its target.
    let mut grown = two("p2");
    grown.tabs[0].columns[1].panes.push(pane("p3"));
    assert_ne!(zoom_target(&grown), zoom);
    let mut covered = two("p2");
    covered.tabs[0].selected_popup = Some("u1".into());
    assert_eq!(zoom_target(&covered), zoom);
    // Another selected pane, column count or active tab ends it.
    assert_ne!(zoom_target(&two("p1")), zoom);
    let mut wider = two("p2");
    wider.tabs[0].columns.push(column(&["p4"]));
    assert_ne!(zoom_target(&wider), zoom);
    let mut other_tab = two("p2");
    other_tab.active_tab = "t2".into();
    assert_ne!(zoom_target(&other_tab), zoom);
    let mut stack = column(&["p1", "p2", "p3"]);
    stack.expanded = "p2".into();
    let mut single = snapshot("t1", vec![tab("t1", "p2", vec![stack])]);
    let middle = zoom_target(&single);
    assert!(middle.is_some(), "a one-column stack can zoom");
    let mut reordered = single.clone();
    reordered.tabs[0].columns[0].panes.swap(0, 2);
    assert_ne!(zoom_target(&reordered), middle);
    let mut closed = single.clone();
    closed.tabs[0].columns[0].panes.pop();
    assert_ne!(zoom_target(&closed), middle);
    let mut labels = single.clone();
    labels.tabs[0].columns[0].panes[0].tag = Some("work".into());
    assert_eq!(zoom_target(&labels), middle);
    labels.tabs[0].columns[0].panes[0].label = "p1  Review · ../repo".into();
    labels.tabs[0].columns[0].panes[0].pinned_name = Some("Review".into());
    assert_eq!(zoom_target(&labels), middle);
    let mut status = single.clone();
    status.tabs[0].columns[0].panes[0].live = false;
    assert_eq!(zoom_target(&status), middle);
    for (key, direction, selected) in [
        (KeyCode::KeyJ, WorkspaceDirection::Down, "p3"),
        (KeyCode::KeyK, WorkspaceDirection::Up, "p1"),
    ] {
        assert_eq!(
            workspace_shortcut(
                key,
                session::Modifiers::ALT,
                &[],
                "t1",
                Some("p2"),
                eon_workspace_protocol::v53::Sidebar::Open,
                Default::default()
            ),
            Some(WorkspaceAction::Workspace(CommonAction::Focus(direction)))
        );
        single.tabs[0].selected_pane = Some(selected.into());
        single.tabs[0].columns[0].expanded = selected.into();
        assert_ne!(zoom_target(&single), middle);
    }
    // One pane has nothing to zoom.
    assert_eq!(
        zoom_target(&snapshot(
            "t1",
            vec![tab("t1", "p1", vec![column(&["p1"])])]
        )),
        None
    );
}

#[test]
fn output_keeps_presented_geometry_until_a_structural_transition() {
    let mut presentation = PresentationState::default();
    let workspace_a = presentation.candidate(Some(7));
    presentation.publish(workspace_a);
    assert!(presentation.has_presented_geometry());

    presentation.content_changed();
    let output = presentation.candidate(Some(8));
    assert!(output.generation > workspace_a.generation);
    assert!(presentation.has_presented_geometry());
    assert_eq!(presentation.presented_revision(), Some(7));
    presentation.publish(workspace_a);
    assert_eq!(presentation.presented_revision(), Some(7));
    presentation.publish(output);
    assert_eq!(presentation.presented_revision(), Some(8));

    presentation.invalidate();
    let workspace_b = presentation.candidate(Some(7));
    assert!(!presentation.has_presented_geometry());
    presentation.publish(workspace_a);
    assert!(!presentation.has_presented_geometry());

    presentation.publish(workspace_b);
    assert!(presentation.has_presented_geometry());
    presentation.unpublish();
    assert!(!presentation.has_presented_geometry());

    presentation.publish(workspace_b);
    assert!(presentation.has_presented_geometry());
}

#[test]
fn accessibility_tab_click_reveals_the_pane_and_focus_selects_the_tab() {
    let mut snapshot = stack_snapshot(&[&["p1", "p2"]]);
    show_test_popup(&mut snapshot);
    for (target, click, admitted, expected_focus, expected_action) in [
        (
            AccessibilityTarget::Tab("t1".into()),
            true,
            true,
            Some(WorkspaceFocus::Terminal),
            Some(CommonAction::FocusId("p1".into())),
        ),
        (
            AccessibilityTarget::Tab("t1".into()),
            false,
            true,
            Some(WorkspaceFocus::Tabs),
            Some(CommonAction::FocusId("t1".into())),
        ),
        (
            AccessibilityTarget::Pane("pane-3".into()),
            false,
            false,
            None,
            Some(CommonAction::FocusId("pane-3".into())),
        ),
        (
            AccessibilityTarget::Terminal,
            false,
            true,
            Some(WorkspaceFocus::Terminal),
            None,
        ),
    ] {
        let request = accessibility_workspace_request(target, click, Some(&snapshot));
        let mut queued = None;
        let focus = accessibility_workspace_focus(request, |action| {
            queued = Some(action);
            admitted
        });
        assert_eq!((focus, queued), (expected_focus, expected_action));
    }
}

#[test]
fn workspace_chrome_preserves_terminal_release_pairing() {
    use ElementState::{Pressed, Released};

    for (workspace, terminal_hit, state, current, expected) in [
        (true, false, Pressed, true, false),
        (true, false, Released, false, true),
        (true, true, Pressed, true, true),
        (false, false, Pressed, true, true),
        (false, false, Pressed, false, false),
    ] {
        assert_eq!(
            button_reaches_terminal(workspace, terminal_hit, state, current),
            expected
        );
    }
}

#[test]
fn scrollback_pill_leaves_a_held_selection_its_pointer() {
    let pill = Some(SceneRect {
        left: 100.0,
        top: 10.0,
        width: 50.0,
        height: 20.0,
    });
    for (pill, x, y, selecting, expected) in [
        (pill, 120.0, 20.0, false, true),
        (pill, 120.0, 20.0, true, false),
        (pill, 20.0, 20.0, false, false),
        (None, 120.0, 20.0, false, false),
    ] {
        assert_eq!(
            pill_takes_pointer(pill, PhysicalPosition::new(x, y), selecting),
            expected,
            "pointer at ({x}, {y}), selecting {selecting}"
        );
    }
}

#[test]
fn scrollback_pill_activates_only_a_complete_left_click() {
    use ElementState::{Pressed, Released};
    let mut pressed = None;
    let current = Some(PresentationIdentity {
        generation: 1,
        revision: Some(4),
    });
    let replaced = Some(PresentationIdentity {
        generation: 2,
        revision: Some(5),
    });
    for (state, target, expected) in [
        (Pressed, None, None),
        (Released, current, None),
        (Pressed, current, Some(false)),
        (Released, None, Some(false)),
        (Pressed, current, Some(false)),
        (Released, replaced, Some(false)),
        (Pressed, current, Some(false)),
        (Released, current, Some(true)),
        (Released, current, None),
    ] {
        assert_eq!(
            scrollback_button(&mut pressed, state, MouseButton::Left, target),
            expected,
            "{state:?} {target:?}"
        );
    }
}

#[test]
fn heading_hide_sends_the_cli_actions() {
    let mut snapshot = quit_snapshot();
    snapshot.tabs = vec![
        Tab {
            inert: false,
            pending: false,
            selected_popup: None,
            popups: Vec::new(),
            id: "t1".into(),
            directory: b"/work".to_vec(),
            selected_pane: None,
            attention_rollup: None,
            columns: Vec::new(),
        },
        Tab {
            inert: false,
            pending: false,
            selected_popup: None,
            popups: Vec::new(),
            id: "t2".into(),
            directory: b"/work".to_vec(),
            selected_pane: None,
            attention_rollup: None,
            columns: Vec::new(),
        },
    ];
    // No popup shows, so its button has nothing to send.
    assert_eq!(heading_request(&snapshot, HeadingAction::HidePopup), None);
    // `eon popup hide u1` sends the dismissal of that instance in its owning tab.
    show_test_popup(&mut snapshot);
    assert_eq!(
        heading_request(&snapshot, HeadingAction::HidePopup),
        Some(WorkspaceAction::DismissPopup(
            eon_workspace_protocol::v53::PopupTarget {
                tab: "t1".into(),
                instance: "u1".into(),
            }
        ))
    );
    // A popup hidden in another tab is not the shown one.
    snapshot.active_tab = "t2".into();
    assert_eq!(heading_request(&snapshot, HeadingAction::HidePopup), None);

    // Hide only ever closes an open sidebar: it never toggles a closed one open.
    for (sidebar, request) in [
        (
            Sidebar::Open,
            Some(WorkspaceAction::SetSidebar { open: false }),
        ),
        (Sidebar::Closed, None),
        (Sidebar::Off, None),
    ] {
        snapshot.sidebar = sidebar;
        assert_eq!(
            heading_request(&snapshot, HeadingAction::HideSidebar),
            request
        );
    }
}

/// A one-tab snapshot whose columns hold the named panes, each column's first pane expanded.
pub(in crate::application) fn stack_snapshot(columns: &[&[&str]]) -> Snapshot {
    let mut snapshot = quit_snapshot();
    snapshot.tabs = vec![Tab {
        inert: false,
        pending: false,
        selected_popup: None,
        popups: Vec::new(),
        id: "t1".into(),
        directory: b"/work".to_vec(),
        selected_pane: Some(columns[0][0].into()),
        attention_rollup: None,
        columns: columns
            .iter()
            .map(|panes| eon_workspace_protocol::v53::Column {
                panes: panes
                    .iter()
                    .map(|id| Pane {
                        stopped_reason: None,
                        label: (*id).into(),
                        pinned_name: None,
                        tag: None,
                        id: (*id).into(),
                        session: format!("session-{id}"),
                        endpoint: format!("/tmp/{id}.sock").into_bytes(),
                        live: true,
                        attention: None,
                    })
                    .collect(),
                expanded: panes[0].into(),
            })
            .collect(),
    }];
    snapshot
}

#[test]
fn pane_actions_wait_for_selection_and_cancel_on_local_input() {
    use crate::application::rune_host::headings::HeadingTarget;
    use winit::keyboard::ModifiersState;

    let initial = stack_snapshot(&[&["p1", "p2"]]);
    let mut selected = initial.clone();
    selected.tabs[0].selected_pane = Some("p2".into());
    selected.tabs[0].columns[0].expanded = "p2".into();
    let args = crate::launch::launch_arguments(["orbit.sock".into()], None).unwrap();
    let mut app = Application::new(args, EventSink(Arc::new(|_| true)));
    super::install_noop_window(&mut app);
    let (workspace, queued) = WorkspaceTransport::capture();
    app.workspace_transport = Some(workspace);
    let apply = |app: &mut Application, snapshot: &Snapshot| {
        let _orbit = Transport::capture_next();
        app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(
            snapshot.clone(),
        )));
    };
    let press = |app: &mut Application, code| {
        let mut key = ShortcutKey {
            physical_key: PhysicalKey::Code(code),
            state: ElementState::Pressed,
            repeat: false,
        };
        let taken = app.handle_shortcut_key(&key);
        key.state = ElementState::Released;
        app.handle_shortcut_key(&key);
        taken
    };
    let button = HeadingTarget::PaneAction("p2".into(), PaneHeaderAction::Zoom);
    for interaction in ["focus", "viewer", "text", "IME", "none"] {
        app.set_shortcut_viewer(false);
        app.input.set_modifiers(ModifiersState::empty());
        app.set_workspace_focus(WorkspaceFocus::Terminal);
        apply(&mut app, &initial);
        app.prepare_workspace();
        app.presentation.publish(app.presentation.candidate(None));
        app.heading_accessibility(&button, true);
        let (action, ticket) = queued.try_recv().unwrap();
        assert_eq!(
            action,
            Outgoing::Action(WorkspaceAction::Workspace(CommonAction::FocusId(
                "p2".into()
            )))
        );
        let ticket = ticket.unwrap();
        assert_eq!(app.pending_pane.as_ref().unwrap().ticket, ticket);
        assert!(!app.zoomed());
        match interaction {
            "focus" => app.set_workspace_focus(WorkspaceFocus::Tabs),
            "viewer" => {
                app.input.set_modifiers(ModifiersState::ALT);
                assert!(press(&mut app, KeyCode::Slash));
                assert!(app.shortcut_viewer.open);
            }
            "text" => assert!(!press(&mut app, KeyCode::KeyA)),
            "IME" => app.handle_window_event(WindowEvent::Ime(Ime::Commit("x".into()))),
            _ => {}
        }
        let uninterrupted = interaction == "none";
        assert_eq!(app.pending_pane.is_some(), uninterrupted, "{interaction}");
        apply(&mut app, &selected);
        assert!(!app.zoomed(), "the snapshot alone does not accept FocusId");
        app.handle_workspace(WorkspaceEvent::Answered {
            ticket,
            accepted: true,
            popup: None,
        });
        assert_eq!(app.zoomed(), uninterrupted, "{interaction}");
        if interaction == "viewer" {
            assert!(app.shortcut_viewer.open);
        }
    }
    assert_eq!(app.workspace_focus, WorkspaceFocus::Terminal);
}

#[test]
fn activating_a_tab_returns_to_its_panes_only_when_it_is_already_shown() {
    let uncovered = stack_snapshot(&[&["p1", "p2"]]);
    let mut snapshot = uncovered.clone();
    show_test_popup(&mut snapshot);
    let mut other = stack_snapshot(&[&["p3"]]).tabs.remove(0);
    other.id = "t2".into();
    let focus = |id: &str| Some(CommonAction::FocusId(id.into()));
    assert_eq!(tab_activation(&snapshot, "t1"), focus("p1"));

    snapshot.tabs.push(other);
    for (active, target, expected) in [
        ("t1", "t2", focus("t2")),
        ("t2", "t1", focus("t1")),
        ("t2", "t2", focus("t2")),
        ("t1", "t1", focus("p1")),
    ] {
        snapshot.active_tab = active.into();
        assert_eq!(tab_activation(&snapshot, target), expected);
    }
    snapshot.tabs[0].columns.clear();
    snapshot.tabs[0].selected_pane = None;
    for pending in [false, true] {
        snapshot.tabs[0].pending = pending;
        assert_eq!(tab_activation(&snapshot, "t1"), None);
    }
    assert_eq!(tab_activation(&uncovered, "t1"), focus("t1"));
}

/// Runtime's answer to a column close naming `pane`: one idle pane terminal.
pub(in crate::application) fn close_scope(pane: &str) -> CloseScope {
    use eon_workspace_protocol::v53::{CloseTerminal, TargetId, TerminalTarget};
    CloseScope {
        generation: "g7".into(),
        pane: pane.into(),
        end: CloseEnd::Column,
        session: "s1".into(),
        terminals: vec![CloseTerminal {
            target: TerminalTarget {
                workspace: "s1".into(),
                tab: "t1".into(),
                id: TargetId::Pane(pane.into()),
                terminal: format!("terminal-{pane}"),
            },
            run: format!("run-{pane}"),
            name: format!("{pane}  shell"),
            busy: false,
        }],
        untracked: Vec::new(),
    }
}

#[test]
fn stack_close_first_asks_runtime_with_no_consent() {
    use HeadingAction::CloseStack;
    let ask = |pane: &str| WorkspaceAction::CloseColumn {
        pane: pane.into(),
        consent: None,
    };
    // Every Stack asks the same way: one with several panes names its expanded pane, and a
    // one-pane Stack sends a column close too, never a pane close.
    let mut snapshot = stack_snapshot(&[&["p1", "p2"], &["p3"]]);
    snapshot.tabs[0].columns[0].expanded = "p2".into();
    assert_eq!(heading_request(&snapshot, CloseStack(0)), Some(ask("p2")));
    assert_eq!(heading_request(&snapshot, CloseStack(1)), Some(ask("p3")));
    assert_eq!(heading_request(&snapshot, CloseStack(2)), None);
    // So does the only Stack of the only tab, whose close would be final.
    let only = stack_snapshot(&[&["p1"]]);
    assert_eq!(heading_request(&only, CloseStack(0)), Some(ask("p1")));

    let replacement = stack_snapshot(&[&["p3"]]);
    for focus in [
        WorkspaceFocus::Panes,
        WorkspaceFocus::PaneAction(PaneHeaderAction::Zoom),
        WorkspaceFocus::HeadingAction(CloseStack(0)),
    ] {
        assert!(
            !workspace_focus_lost(focus, &snapshot, &snapshot),
            "{focus:?}"
        );
        assert!(
            workspace_focus_lost(focus, &snapshot, &replacement),
            "{focus:?}"
        );
    }

    // A held press closes nothing once that column's expanded pane changed.
    let pressed = ask("p2");
    assert_eq!(
        held_heading_request(&snapshot, CloseStack(0), &pressed),
        Some(ask("p2"))
    );
    let mut moved = snapshot.clone();
    moved.tabs[0].columns[0].expanded = "p1".into();
    assert_eq!(held_heading_request(&moved, CloseStack(0), &pressed), None);

    // No Stack tab shows under a popup, so its button sends nothing there.
    show_test_popup(&mut snapshot);
    assert_eq!(heading_request(&snapshot, CloseStack(0)), None);
}

#[test]
fn tab_focus_tracks_traversal_and_removal() {
    let one = stack_snapshot(&[&["p1"]]);
    let mut two = one.clone();
    let mut other = stack_snapshot(&[&["p2"]]).tabs.remove(0);
    other.id = "t2".into();
    two.tabs.push(other);

    let mut traversal = two.clone();
    traversal.active_tab = "t2".into();
    let mut remaining = traversal.clone();
    remaining.tabs.remove(0);

    let focus = WorkspaceFocus::Tabs;
    assert!(!workspace_focus_lost(focus, &two, &traversal));
    assert!(!workspace_focus_lost(focus, &two, &one));
    assert!(workspace_focus_lost(focus, &two, &remaining));
    assert!(workspace_focus_lost(
        WorkspaceFocus::Panes,
        &two,
        &traversal
    ));
}

#[test]
fn workspace_switch_retires_item_focus_even_when_ids_match() {
    use WorkspaceFocus::*;
    let mut before = stack_snapshot(&[&["p1"]]);
    show_test_popup(&mut before);
    let mut after = before.clone();
    after.workspace = "s2".into();
    for focus in [
        Tabs,
        Panes,
        PaneAction(PaneHeaderAction::Close),
        Sidebar,
        HeadingAction(crate::HeadingAction::CloseStack(0)),
        HeadingAction(crate::HeadingAction::HidePopup),
    ] {
        assert!(workspace_focus_lost(focus, &before, &after), "{focus:?}");
    }
    for focus in [
        Terminal,
        Header(WorkspaceHeaderControl::Shortcuts),
        HeadingAction(crate::HeadingAction::HideSidebar),
    ] {
        assert!(!workspace_focus_lost(focus, &before, &after), "{focus:?}");
    }
}

#[test]
fn held_popup_hide_never_dismisses_a_popup_shown_in_its_place() {
    let mut snapshot = quit_snapshot();
    snapshot.tabs = vec![Tab {
        inert: false,
        pending: false,
        selected_popup: None,
        popups: Vec::new(),
        id: "t1".into(),
        directory: b"/work".to_vec(),
        selected_pane: None,
        attention_rollup: None,
        columns: Vec::new(),
    }];
    show_test_popup(&mut snapshot);
    let hide = HeadingAction::HidePopup;
    // Press Hide on Files (`u1`), and hold.
    let pressed = heading_request(&snapshot, hide).unwrap();
    assert_eq!(
        held_heading_request(&snapshot, hide, &pressed),
        Some(pressed.clone())
    );

    // A shortcut shows another popup while the button is held: the release sends nothing, so
    // the replacement, which a dismissal could stop, stays.
    let original = snapshot.clone();
    let mut replacement = snapshot.tabs[0].popups[0].clone();
    replacement.id = "u2".into();
    snapshot.tabs[0].popups.push(replacement);
    snapshot.tabs[0].selected_popup = Some("u2".into());
    let focus = WorkspaceFocus::HeadingAction(hide);
    assert!(workspace_focus_lost(focus, &original, &snapshot));
    assert_eq!(held_heading_request(&snapshot, hide, &pressed), None);
    // Nor does it once no popup shows.
    snapshot.tabs[0].selected_popup = None;
    assert_eq!(held_heading_request(&snapshot, hide, &pressed), None);
    // Back on the pressed popup, the release hides it.
    snapshot.tabs[0].selected_popup = Some("u1".into());
    assert_eq!(
        held_heading_request(&snapshot, hide, &pressed),
        Some(pressed)
    );

    // A sidebar closed under a held Hide is not toggled open by the release.
    let hide = HeadingAction::HideSidebar;
    snapshot.sidebar = Sidebar::Open;
    let pressed = heading_request(&snapshot, hide).unwrap();
    snapshot.sidebar = Sidebar::Closed;
    assert_eq!(held_heading_request(&snapshot, hide, &pressed), None);
}

#[test]
fn sidebar_rows_take_f6_focus_step_by_arrow_and_follow_their_jump() {
    // F6 visits the sidebar between the terminal and the tabs, only while it has rows.
    assert_eq!(
        cycle_focus(WorkspaceFocus::Terminal, true, true),
        WorkspaceFocus::Sidebar
    );
    assert_eq!(
        cycle_focus(WorkspaceFocus::Sidebar, true, true),
        WorkspaceFocus::Tabs
    );
    // The sidebar's Hide button is a stop inside the sidebar, so F6 leaves it as it leaves the rows.
    assert_eq!(
        cycle_focus(
            WorkspaceFocus::HeadingAction(HeadingAction::HideSidebar),
            true,
            true
        ),
        WorkspaceFocus::Tabs
    );
    assert_eq!(
        cycle_focus(WorkspaceFocus::Terminal, false, true),
        WorkspaceFocus::Tabs
    );
    assert_eq!(
        cycle_focus(WorkspaceFocus::Tabs, true, true),
        WorkspaceFocus::Panes
    );
    assert_eq!(
        cycle_focus(WorkspaceFocus::Tabs, true, false),
        WorkspaceFocus::Terminal
    );
    assert_eq!(
        cycle_focus(WorkspaceFocus::Panes, true, true),
        WorkspaceFocus::Terminal
    );

    let mut rig = JumpRig::new();
    let scene = rig.app.workspace_scene().unwrap();
    let mut snapshot = rig.app.workspace_model.snapshot().unwrap().clone();
    // Arrows step through the rows in order and stop at either end.
    let rows = scene.sidebar_rows();
    assert_eq!(step_sidebar_row(rows, Some("p2"), true), Some("p3"));
    assert_eq!(step_sidebar_row(rows, Some("p3"), false), Some("p2"));
    assert_eq!(step_sidebar_row(rows, Some("p3"), true), None);
    assert_eq!(step_sidebar_row(rows, Some("p2"), false), None);
    assert_eq!(step_sidebar_row(rows, None, true), None);

    let point = |rect: SceneRect| {
        PhysicalPosition::new(rect.left + rect.width / 2.0, rect.top + rect.height / 2.0)
            .cast::<f64>()
    };
    let neutral = point(scene.terminal);
    let hit = scene.hit_test(neutral.x as f32, neutral.y as f32);
    assert_eq!(hit, Some(WorkspaceHit::Terminal));
    let (a, b) = (point(rows[0].rect), point(rows[1].rect));
    let app = &mut rig.app;
    app.cursor = neutral;
    app.native_requests.redraw = false;
    {
        let window = &app.window.as_ref().unwrap().native;
        window.drawn.set(1 << rune_host::layout::OVERLAY);
    }
    let within_a = PhysicalPosition::new(a.x + 1.0, a.y);
    let device_id = winit::event::DeviceId::dummy();
    let moved = |position| WindowEvent::CursorMoved {
        device_id,
        position,
    };
    let mut mismatches = Vec::new();
    for (case, event, expected) in [
        ("enter over terminal", moved(neutral), false),
        ("enter row A", moved(a), true),
        ("move within A", moved(within_a), false),
        ("move A to B", moved(b), true),
        ("leave B", moved(neutral), true),
        ("enter row B", moved(b), true),
        ("leave window", WindowEvent::CursorLeft { device_id }, true),
        ("re-enter window on B", moved(b), true),
    ] {
        app.handle_window_event(event);
        let direct = app.window.as_ref().unwrap().native.redraw.replace(false);
        if (std::mem::take(&mut app.native_requests.redraw) || direct) != expected {
            mismatches.push(case);
        }
    }
    assert_eq!(mismatches, Vec::<&str>::new());

    // A jump focuses the terminal on any snapshot that focuses its exact target; only its
    // own answer gives focus to the visible terminal when it selected just the target's tab.
    let jump = AttentionJump {
        tab: "t2".into(),
        target: "p3".into(),
        ticket: 7,
        inbox: false,
    };
    assert_eq!(focused_terminal(&snapshot), Some("p1"));
    for answer in [false, true] {
        assert!(!attention_jump_reached(&jump, &snapshot, answer));
    }
    snapshot.active_tab = "t2".into();
    for answer in [false, true] {
        assert!(attention_jump_reached(&jump, &snapshot, answer));
    }
    show_test_popup(&mut snapshot);
    snapshot.tabs[1].popups.push(Popup {
        stopped_reason: None,
        catalog_missing: false,
        launch_directory: None,
        saved_label: None,
        id: "u1".into(),
        entry: "files".into(),
        session: "session-u1".into(),
        endpoint: b"/run/u1.sock".to_vec(),
        attention: None,
    });
    snapshot.tabs[1].selected_popup = Some("u1".into());
    assert_eq!(focused_terminal(&snapshot), Some("u1"));
    assert!(!attention_jump_reached(&jump, &snapshot, false));
    assert!(attention_jump_reached(&jump, &snapshot, true));

    // Inbox activation waits for the jump result before moving terminal focus (VEN-C32).
    let ticket = rig.activate(false);
    rig.reply(ticket + 99, true);
    rig.app.handle_workspace(WorkspaceEvent::Unavailable {
        notice: "down".into(),
        detail: None,
    });
    rig.assert_pending();
    rig.reply(ticket, false);
    assert!(JumpRig::saw(&rig.old));
    assert!(rig.app.terminal_ime_allowed());
    rig.assert_keys(KeyCode::KeyX, false);
    let ticket = rig.activate(false);
    let target = JumpRig::attach_to(&mut rig.app, snapshot);
    rig.assert_pending();
    assert!(!JumpRig::saw(&target));
    rig.reply(ticket, true);
    rig.assert_settled(&target);
    let _ = rig.activate(false);
    rig.app.focus_sidebar_row("p3".into());
    let cancel = JumpRig::attach_to(&mut rig.app, rig.reached.clone());
    assert!(!JumpRig::saw(&cancel));
    assert_eq!(rig.app.workspace_focus, WorkspaceFocus::Sidebar);
}

type MsgRx = std::sync::mpsc::Receiver<ClientMessage>;

pub(super) struct JumpRig {
    app: Application,
    queued: std::sync::mpsc::Receiver<(Outgoing, Option<u64>)>,
    old: MsgRx,
    reached: Snapshot,
}

impl JumpRig {
    fn new() -> Self {
        use eon_workspace_protocol::v53::{Attention, AttentionState::Unavailable};
        let mut base = stack_snapshot(&[&["p1", "p2"]]);
        let mut t2 = stack_snapshot(&[&["p3"]]).tabs.remove(0);
        t2.id = "t2".into();
        base.tabs.push(t2);
        for tab in &mut base.tabs {
            tab.attention_rollup = Some(Unavailable);
            tab.columns[0].panes.last_mut().unwrap().attention = Some(Attention {
                state: Unavailable,
                record: None,
            });
        }
        let mut reached = base.clone();
        reached.active_tab = "t2".into();
        let args = crate::launch::launch_arguments(["orbit.sock".into()], None).unwrap();
        let mut app = Application::new(args, EventSink(Arc::new(|_| true)));
        super::install_noop_window(&mut app);
        let (ws, queued) = WorkspaceTransport::capture();
        app.window_focused = true;
        app.workspace_transport = Some(ws);
        let size = PhysicalSize::new(1400, 800);
        app.window.as_mut().unwrap().renderer.resize(size, 1.0);
        let old = Self::attach_to(&mut app, base);
        Self {
            app,
            queued,
            old,
            reached,
        }
    }

    pub(super) fn attach_to(app: &mut Application, snap: Snapshot) -> MsgRx {
        let rx = Transport::capture_next();
        app.handle_workspace(WorkspaceEvent::Response(Response::Snapshot(snap)));
        app.handle_transport(TransportEvent::Server(ServerMessage::Attached));
        rx
    }

    fn activate(&mut self, sidebar: bool) -> u64 {
        if sidebar {
            self.app.focus_sidebar_row("p3".into());
        } else {
            self.app.set_attention_inbox(true);
        }
        let cand = self.app.presentation.candidate(None);
        self.app.presentation.publish(cand);
        self.old.try_iter().for_each(drop);
        if sidebar {
            self.app.activate_sidebar_row("p3");
        } else {
            self.app.activate_inbox_row("t2".into(), "p3".into());
        }
        let (act, ticket) = self.queued.try_recv().unwrap();
        let want = Outgoing::Action(WorkspaceAction::FocusAttention {
            tab: "t2".into(),
            target: "p3".into(),
        });
        assert_eq!(act, want);
        ticket.unwrap()
    }

    fn saw(rx: &MsgRx) -> bool {
        rx.try_iter()
            .any(|m| m == ClientMessage::Focus(session::FocusEvent::Gained))
    }

    fn assert_keys(&mut self, code: KeyCode, captured: bool) {
        for state in [ElementState::Pressed, ElementState::Released] {
            let key = ShortcutKey {
                physical_key: PhysicalKey::Code(code),
                state,
                repeat: false,
            };
            assert_eq!(self.app.handle_shortcut_key(&key), captured);
        }
    }

    fn reply(&mut self, ticket: u64, accepted: bool) {
        self.app.handle_workspace(WorkspaceEvent::Answered {
            ticket,
            accepted,
            popup: None,
        });
    }

    fn resize(&mut self, width: u32, sidebar: bool) {
        let ev = WindowEvent::Resized(PhysicalSize::new(width, 800));
        self.app.handle_window_event(ev);
        let shown = self.app.workspace_scene().unwrap().sidebar().is_some();
        assert_eq!(shown, sidebar);
    }

    fn focus_chrome(&mut self, start: WorkspaceFocus) {
        if start == WorkspaceFocus::Sidebar {
            self.app.focus_sidebar_row("p3".into());
        } else {
            self.app.set_workspace_focus(start);
        }
    }

    fn assert_pending(&mut self) {
        assert!(!self.app.attention_inbox.open);
        assert!(self.app.attention_jump.is_some());
        assert!(!Self::saw(&self.old));
        assert!(!self.app.terminal_ime_allowed());
        self.assert_keys(KeyCode::KeyX, true);
    }

    fn assert_settled(&mut self, target: &MsgRx) {
        assert!(self.app.attention_jump.is_none());
        assert_eq!(self.app.workspace_focus, WorkspaceFocus::Terminal);
        assert!(!Self::saw(&self.old));
        assert!(Self::saw(target));
        self.assert_keys(KeyCode::KeyX, false);
    }

    fn row_focused(&self) -> bool {
        let scene = self.app.workspace_scene().unwrap();
        scene.sidebar_row("p3").unwrap().focused
    }
}

#[test]
fn attention_jump_survives_fallback_and_dialog() {
    for snapshot_loss in [false, true] {
        let mut rig = JumpRig::new();
        let _ = rig.activate(true);
        if snapshot_loss {
            let mut switched = rig.app.workspace_model.snapshot().unwrap().clone();
            switched.workspace = "s2".into();
            rig.app
                .handle_workspace(WorkspaceEvent::Response(Response::Snapshot(switched)));
        } else {
            rig.resize(500, false);
        }
        assert_eq!(rig.app.workspace_focus, WorkspaceFocus::Terminal);
        rig.assert_pending();
        let target = JumpRig::attach_to(&mut rig.app, rig.reached.clone());
        rig.assert_settled(&target);
    }
    let mut rig = JumpRig::new();
    let _ = rig.activate(false);
    rig.app.set_shortcut_viewer(true);
    rig.app.set_shortcut_viewer(false);
    rig.assert_pending();
    rig.app.set_shortcut_viewer(true);
    let target = JumpRig::attach_to(&mut rig.app, rig.reached.clone());
    assert!(!JumpRig::saw(&target));
    rig.app.set_shortcut_viewer(false);
    rig.assert_settled(&target);
}

#[test]
fn queue_overflow_that_drops_a_jump_reply_releases_terminal_input() {
    use WorkspaceEvent::{Answered, PopupCloseInspected, Response as Ev};
    use eon_workspace_protocol::v53::{Failure, WorkspaceAction as Ws};
    let flood = |rig: &mut JumpRig, reply: &[WorkspaceEvent]| {
        let old = rig.app.workspace_model.snapshot().unwrap().clone();
        let ws = rig.app.workspace_transport.as_ref().unwrap();
        reply.iter().cloned().for_each(|e| ws.queue(e));
        (0..300).for_each(|n| ws.queue(PopupCloseInspected(n)));
        ws.queue(Ev(Response::Snapshot(old)));
        let events = rig.app.drain_workspace_events();
        rig.app.apply_workspace_events(events);
    };
    let ans = |ticket, accepted| Answered {
        ticket,
        accepted,
        popup: None,
    };
    for sidebar in [false, true] {
        let mut rig = JumpRig::new();
        let ws = rig.app.workspace_transport.as_ref().unwrap();
        let earlier = ws.send(WorkspaceAction::Workspace(Ws::Inspect)).unwrap();
        let _ = rig.queued.try_recv();
        let ticket = rig.activate(sidebar);
        if sidebar {
            rig.resize(500, false);
        }
        // Empty overflow and earlier-ticket overflow both leave an in-flight jump pending.
        flood(&mut rig, &[]);
        assert_eq!(rig.app.workspace_model.snapshot().unwrap().active_tab, "t1");
        rig.assert_pending();
        flood(&mut rig, &[ans(earlier, true)]);
        rig.assert_pending();
        let fail = Failure {
            checkpoint: None,
            code: "x".into(),
            detail: "g".into(),
        };
        if sidebar {
            flood(&mut rig, &[ans(ticket, true)]);
        } else {
            flood(&mut rig, &[Ev(Response::Failure(fail)), ans(ticket, false)]);
        }
        assert!(rig.app.attention_jump.is_none());
        assert_eq!(rig.app.workspace_focus, WorkspaceFocus::Terminal);
        assert!(JumpRig::saw(&rig.old));
        assert!(rig.app.terminal_ime_allowed());
        rig.assert_keys(KeyCode::KeyX, false);
    }
}

#[test]
fn attention_inbox_jump_projects_focus_and_preserves_chrome_on_rejection() {
    for start in [WorkspaceFocus::Tabs, WorkspaceFocus::Sidebar] {
        let mut rig = JumpRig::new();
        rig.focus_chrome(start);
        assert_eq!(rig.app.projected_focus(), Some(start));
        let ticket = rig.activate(false);
        rig.assert_pending();
        rig.assert_keys(KeyCode::Enter, true);
        assert!(rig.queued.try_recv().is_err());
        assert!(!rig.row_focused());
        assert_eq!(rig.app.projected_focus(), None);
        rig.app.render_notice = Some("pending error".into());
        rig.app.refresh_client_view();
        assert_eq!(rig.app.projected_focus(), None);
        rig.app.render_notice = None;
        if start == WorkspaceFocus::Sidebar {
            rig.resize(500, false);
            rig.resize(1400, true);
            assert!(!rig.row_focused());
        }
        let fail = eon_workspace_protocol::v53::Failure {
            checkpoint: None,
            code: "x".into(),
            detail: "g".into(),
        };
        rig.app
            .handle_workspace(WorkspaceEvent::Response(Response::Failure(fail)));
        rig.reply(ticket, false);
        assert_eq!(rig.app.workspace_model.notice(), Some("Eon x: g"));
        assert_eq!(rig.app.workspace_focus, start);
        assert!(!JumpRig::saw(&rig.old));
        assert_eq!(rig.row_focused(), start == WorkspaceFocus::Sidebar);
        assert_eq!(rig.app.projected_focus(), Some(start));
        let _ = rig.activate(false);
        rig.focus_chrome(start);
        assert_eq!(rig.app.projected_focus(), Some(start));
        if start == WorkspaceFocus::Sidebar {
            let last = rig.app.workspace_scene().unwrap();
            assert_eq!(last.sidebar_rows().last().unwrap().target, "p3");
            let _ = rig.activate(false);
            rig.resize(500, false);
            rig.resize(1400, true);
            let repeat = ShortcutKey {
                physical_key: PhysicalKey::Code(KeyCode::ArrowDown),
                state: ElementState::Pressed,
                repeat: true,
            };
            assert!(rig.app.handle_shortcut_key(&repeat));
            assert!(rig.app.attention_jump.is_some());
            assert!(!rig.row_focused());
            let target = JumpRig::attach_to(&mut rig.app, rig.reached.clone());
            rig.assert_settled(&target);
        }
    }
}

#[test]
fn eon_bar_controls_reuse_existing_actions_and_local_viewer() {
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
        workspaces: Vec::new(),
        active_tab: "t1".into(),
        geometry: eon_workspace_protocol::v53::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: Vec::new(),
        tabs: vec![Tab {
            inert: false,
            id: "t1".into(),
            directory: b"/tmp".to_vec(),
            pending: false,
            selected_pane: None,
            selected_popup: None,
            columns: Vec::new(),
            popups: Vec::new(),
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
        sidebar: eon_workspace_protocol::v53::Sidebar::Off,
        attention_queue: Vec::new(),
    };
    assert_eq!(workspace_picker_tooltip(&snapshot.entries, false), None);
    snapshot.entries.push(PopupEntry {
        id: WORKSPACES_ENTRY.into(),
        label: "Sessions".into(),
        shortcut: PopupKey::Bound(Shortcut {
            modifiers: eon_workspace_protocol::v53::ALT | eon_workspace_protocol::v53::SHIFT,
            key: "KeyS".into(),
        }),
    });
    assert_eq!(
        workspace_picker_tooltip(&snapshot.entries, false).as_deref(),
        Some(match NATIVE_PLATFORM {
            NativePlatform::Linux => "Sessions — Alt+Shift+S",
            NativePlatform::Macos => "Sessions — Option+Shift+S",
        })
    );
    let key = popup_shortcut(KeyCode::KeyS, ALT_SHIFT, &snapshot, true);
    assert_eq!(
        key,
        Some(WorkspaceAction::InvokePopup {
            tab: "t1".into(),
            entry: WORKSPACES_ENTRY.into(),
            expected_instance: None,
            intent: InvokeIntent::Toggle,
        })
    );
    assert_eq!(
        workspace_picker_tooltip(&snapshot.entries, true).as_deref(),
        Some("Sessions")
    );
    if let PopupKey::Bound(shortcut) = &mut snapshot.entries[0].shortcut {
        shortcut.key = "KeyB".into();
    }
    assert_eq!(
        workspace_picker_tooltip(&snapshot.entries, false).as_deref(),
        Some(match NATIVE_PLATFORM {
            NativePlatform::Linux => "Sessions — Alt+Shift+B",
            NativePlatform::Macos => "Sessions — Option+Shift+B",
        })
    );
    snapshot.entries.last_mut().unwrap().shortcut = PopupKey::Unbound;
    assert_eq!(
        workspace_picker_tooltip(&snapshot.entries, false).as_deref(),
        Some("Sessions")
    );
    assert_eq!(
        workspace_header_action(WorkspaceHeaderControl::NewTab, "t7"),
        WorkspaceHeaderAction::Workspace(CommonAction::CreateTab)
    );
    assert_eq!(
        workspace_header_action(WorkspaceHeaderControl::Shortcuts, "t7"),
        WorkspaceHeaderAction::ToggleShortcuts
    );
    assert_eq!(
        workspace_header_action(WorkspaceHeaderControl::CloseTab, "t7"),
        WorkspaceHeaderAction::Workspace(CommonAction::CloseTab { tab: "t7".into() })
    );
    assert_eq!(
        cycle_header_focus(WorkspaceFocus::Tabs, false, true, false),
        Some(WorkspaceFocus::Header(WorkspaceHeaderControl::NewTab))
    );
    assert_eq!(
        cycle_header_focus(
            WorkspaceFocus::Header(WorkspaceHeaderControl::NewTab),
            true,
            true,
            false
        ),
        Some(WorkspaceFocus::Tabs)
    );
    assert_eq!(
        cycle_header_focus(WorkspaceFocus::Panes, false, true, false),
        None
    );
    assert_eq!(
        cycle_header_focus(
            WorkspaceFocus::Header(WorkspaceHeaderControl::NewTab),
            false,
            false,
            false
        ),
        Some(WorkspaceFocus::Header(WorkspaceHeaderControl::CloseTab))
    );
    assert_eq!(
        cycle_header_focus(
            WorkspaceFocus::Header(WorkspaceHeaderControl::CloseTab),
            true,
            false,
            false
        ),
        Some(WorkspaceFocus::Header(WorkspaceHeaderControl::NewTab))
    );
}

/// A running window, generation G7, with three live terminals and none busy.
pub(super) fn quit_snapshot() -> Snapshot {
    use eon_workspace_protocol::v53::{BusyTerminals, RunningWindows, WindowEntry, WindowState};

    Snapshot {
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
        workspaces: vec![],
        active_tab: "t1".into(),
        geometry: eon_workspace_protocol::v53::PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: vec![],
        tabs: vec![],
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
            terminals: vec![],
            omitted: 0,
        }),
        sidebar: eon_workspace_protocol::v53::Sidebar::Open,
        attention_queue: Vec::new(),
    }
}

#[test]
fn window_menu_navigation_keeps_peer_identity_and_rejects_ended_targets() {
    let control = WorkspaceHeaderControl::WindowMenu;
    assert_eq!(
        workspace_header_action(control, "t1"),
        WorkspaceHeaderAction::ToggleWindowMenu
    );
    let focus = WorkspaceFocus::Header(control);
    assert_eq!(
        cycle_header_focus(WorkspaceFocus::Tabs, false, true, true),
        Some(focus)
    );
    assert_eq!(
        cycle_header_focus(focus, true, true, true),
        Some(WorkspaceFocus::Tabs)
    );
    let mut snapshot = quit_snapshot();
    let mut peer = snapshot.running.as_ref().unwrap().this.clone();
    peer.window = Some("w-12345678".into());
    peer.generation = "g1-11111111111111111111111111111111".into();
    let action = WindowMenuAction::peer(&peer);
    snapshot.running.as_mut().unwrap().others = Some(vec![peer]);
    rune_host::tests::peer_quit_after_first_present(action.clone());
    let mut prompt = ClosePrompt::new(PromptTarget::QuitOtherWindow(action.clone()));
    let now = Instant::now();
    assert!(!prompt.accepts_enter(now, 0));
    let scene = DialogKind::QuitOtherWindow {
        name: "peer".into(),
    };
    prompt.presented(Some(&scene), now, 0);
    assert!(prompt.accepts_enter(now, 0));
    assert!(prompt.names_live_target(&snapshot));
    let actions = [
        WindowMenuAction::Detach,
        WindowMenuAction::Quit,
        action.clone(),
    ];
    assert_eq!(
        next_window_action(&actions, Some(&WindowMenuAction::Detach), true),
        Some(action.clone())
    );
    assert_eq!(
        next_window_action(&actions, Some(&action), false),
        Some(WindowMenuAction::Detach)
    );
    // A replacement under the same window ID is not the prompt's generation.
    snapshot.running.as_mut().unwrap().others.as_mut().unwrap()[0]
        .generation
        .push('2');
    assert!(!prompt.names_live_target(&snapshot));
    assert!(peer_window(&snapshot, &action).is_none());
    assert_eq!(next_window_action(&[], None, false), None);
}

/// p1 runs a command.
pub(super) fn busy_p1() -> eon_workspace_protocol::v53::BusyTerminals {
    use eon_workspace_protocol::v53::{BusyTerminal, BusyTerminals, TargetId, TerminalTarget};

    BusyTerminals {
        terminals: vec![BusyTerminal {
            target: TerminalTarget {
                workspace: "s1".into(),
                tab: "t1".into(),
                id: TargetId::Pane("p1".into()),
                terminal: "session-p1".into(),
            },
            name: "p1".into(),
        }],
        omitted: 0,
    }
}

fn stop_g7() -> Outgoing {
    Outgoing::Stop {
        generation: GENERATION_G7.into(),
    }
}

#[test]
fn quit_asks_only_while_busy() {
    let mut snapshot = quit_snapshot();
    let stop = Some(stop_g7());
    // An all-idle window quits without asking, as `eon quit` does.
    assert_eq!(quit_action(&snapshot), stop);
    assert!(!quit_asks(&snapshot));
    snapshot.busy.as_mut().unwrap().omitted = 1;
    assert!(quit_asks(&snapshot));
    snapshot.busy = Some(busy_p1());
    assert!(quit_asks(&snapshot));
    assert_eq!(quit_action(&snapshot), stop);
    // An absent busy list reads as every terminal busy.
    let busy = snapshot.busy.take();
    assert!(quit_asks(&snapshot));

    // An open prompt is worded again when only the busy list or the terminal count changes.
    let mut next = snapshot.clone();
    assert!(!quit_prompt_changed(&snapshot, &next));
    next.busy.clone_from(&busy);
    assert!(quit_prompt_changed(&snapshot, &next));
    snapshot.busy = busy;
    assert!(!quit_prompt_changed(&snapshot, &next));
    next.busy.as_mut().unwrap().terminals.clear();
    assert!(quit_prompt_changed(&snapshot, &next));
    next.busy.clone_from(&snapshot.busy);
    next.running.as_mut().unwrap().this.live_terminals = Some(2);
    assert!(quit_prompt_changed(&snapshot, &next));
    next.running.clone_from(&snapshot.running);
    next.active_tab = "t2".into();
    assert!(!quit_prompt_changed(&snapshot, &next));

    let prompt = ClosePrompt::new(PromptTarget::QuitWindow);
    assert!(prompt.names_live_target(&snapshot));
    // eonbase has no running-windows summary, so nothing quits and an open prompt closes.
    snapshot.running = None;
    assert_eq!(quit_action(&snapshot), None);
    assert!(!prompt.names_live_target(&snapshot));
}

#[test]
fn a_link_result_stays_newer_than_a_notice_shown_again_after_the_slow_notice() {
    use eon_workspace_protocol::v53::Response;

    let snapshot = quit_snapshot();
    let (t0, hold) = (Instant::now(), crate::model::SLOW_NOTICE_HOLD);
    let clear = |m: &mut WorkspaceModel, s: &Snapshot| {
        let _ = [Duration::ZERO, hold].map(|d| m.apply_at(Response::Snapshot(s.clone()), t0 + d));
    };
    let mut model = WorkspaceModel::default();
    model.apply(Response::Snapshot(snapshot.clone()));
    model.reject_action("refused");
    let mut links = LinkInteraction::default();
    let result = |links: &mut LinkInteraction, model: &WorkspaceModel| {
        links.show_notice(
            "Cannot open link.",
            false,
            Instant::now(),
            model.notice_serial(),
        );
    };
    let link_first = |links: &LinkInteraction, model: &WorkspaceModel| {
        links
            .notice
            .as_ref()
            .unwrap()
            .outranks(model.notice_serial())
    };

    result(&mut links, &model);
    assert!(
        link_first(&links, &model),
        "the result is newer than the refusal"
    );
    assert!(model.mark_slow());
    assert!(!link_first(&links, &model), "the slow notice is newer");
    clear(&mut model, &snapshot);
    assert_eq!(model.notice(), Some("refused"));
    assert!(
        link_first(&links, &model),
        "the result is still newer than the refusal shown again"
    );

    assert!(model.mark_slow());
    result(&mut links, &model);
    clear(&mut model, &snapshot);
    assert!(
        link_first(&links, &model),
        "so is a result that came while the slow notice showed"
    );
    model.reject_action("later");
    assert!(!link_first(&links, &model), "a later notice outranks it");
    let mut reg = crate::model::tests::quota_snapshot();
    reg.workspaces[0].registration_error = crate::model::tests::reg_error("bad");
    model.apply(Response::Snapshot(reg.clone()));
    result(&mut links, &model);
    reg.active_tab = "t2".into();
    model.apply(Response::Snapshot(reg.clone()));
    assert!(model.notice() == Some("Eon reg: bad") && !link_first(&links, &model));
    result(&mut links, &model);
    model.reject_action("refused");
    assert!(model.mark_slow());
    reg.active_tab = "t1".into();
    clear(&mut model, &reg);
    assert!(model.notice() == Some("Eon reg: bad") && link_first(&links, &model));
}

#[test]
fn quit_progress_follows_workspace_events() {
    use eon_workspace_protocol::v53::{Failure, Response};

    let idle = quit_snapshot();
    let mut busy = idle.clone();
    busy.busy = Some(busy_p1());
    let snapshot =
        |snapshot: &Snapshot| WorkspaceEvent::Response(Response::Snapshot(snapshot.clone()));
    let failure = || {
        WorkspaceEvent::Response(Response::Failure(Failure {
            checkpoint: None,
            code: "stop-incomplete".into(),
            detail: "window cleanup is incomplete; retry `eon window stop 00000007`".into(),
        }))
    };
    let mut quit = QuitProgress::Idle;

    // A busy window asks at once.
    assert_eq!(quit.begin(Some(&busy)), Some(QuitStep::Ask));
    assert_eq!(quit, QuitProgress::Idle);
    // An idle one waits, and the next snapshot decides: a command started since asks.
    assert_eq!(quit.begin(Some(&idle)), None);
    assert_eq!(quit, QuitProgress::Pending);
    assert_eq!(quit.begin(Some(&idle)), None);
    assert_eq!(
        quit.on_workspace(Some(&idle), &snapshot(&busy)),
        Some(QuitStep::Ask)
    );
    assert_eq!(quit, QuitProgress::Idle);
    // Still idle: Stop for this generation.
    quit.begin(Some(&idle));
    assert_eq!(
        quit.on_workspace(Some(&idle), &snapshot(&idle)),
        Some(QuitStep::Stop(stop_g7()))
    );

    // While that Stop is in flight, quitting does nothing and Enter is held.
    quit = QuitProgress::Stopping(5);
    assert!(!quit.may_stop());
    assert_eq!(quit.begin(Some(&idle)), None);
    assert!(quit.holds_key(KeyCode::Enter, session::Modifiers::empty()));
    assert!(!quit.holds_key(KeyCode::Escape, session::Modifiers::empty()));
    assert_eq!(quit.on_workspace(Some(&idle), &failure()), None);
    let answered = |ticket| WorkspaceEvent::Answered {
        ticket,
        accepted: false,
        popup: None,
    };
    assert_eq!(quit.on_workspace(Some(&idle), &answered(4)), None);
    assert_eq!(quit, QuitProgress::Stopping(5));
    // Its failure answer allows a retry, though every refresh now fails: the pending quit
    // decides on the snapshot Venus keeps and sends another Stop.
    quit.on_workspace(Some(&idle), &answered(5));
    assert_eq!(quit, QuitProgress::Idle);
    let lost = WorkspaceEvent::AnswersLostThrough;
    quit = QuitProgress::Stopping(5);
    assert_eq!(quit.on_workspace(Some(&idle), &lost(4)), None);
    assert_eq!(quit, QuitProgress::Stopping(5));
    assert_eq!(quit.on_workspace(Some(&idle), &lost(5)), None);
    assert_eq!(quit, QuitProgress::Idle);
    assert!(quit.may_stop());
    assert!(!quit.holds_key(KeyCode::Enter, session::Modifiers::empty()));
    assert_eq!(quit.begin(Some(&idle)), None);
    assert_eq!(
        quit.on_workspace(Some(&idle), &failure()),
        Some(QuitStep::Stop(stop_g7()))
    );

    // Any other failure, such as an attention jump's no-attention answer, says nothing about
    // what runs: the quit waits for a snapshot, and a command started since still asks.
    assert_eq!(quit.begin(Some(&idle)), None);
    let no_attention = WorkspaceEvent::Response(Response::Failure(Failure {
        checkpoint: None,
        code: "no-attention".into(),
        detail: "no agent needs attention".into(),
    }));
    assert_eq!(quit.on_workspace(Some(&idle), &no_attention), None);
    assert_eq!(quit, QuitProgress::Pending);
    assert_eq!(
        quit.on_workspace(Some(&idle), &snapshot(&busy)),
        Some(QuitStep::Ask)
    );

    // Losing the workspace drops a pending quit; a later snapshot decides nothing.
    quit.begin(Some(&idle));
    assert_eq!(
        quit.on_workspace(
            Some(&idle),
            &WorkspaceEvent::Unavailable {
                notice: "Eon is not answering.".into(),
                detail: None,
            }
        ),
        None
    );
    assert_eq!(quit, QuitProgress::Idle);
    assert_eq!(quit.on_workspace(Some(&idle), &snapshot(&idle)), None);
    // eonbase has no running window to quit.
    let mut eonbase = idle.clone();
    eonbase.running = None;
    assert_eq!(quit.begin(Some(&eonbase)), None);
    assert_eq!(quit, QuitProgress::Idle);
}

#[test]
fn a_stack_close_answer_is_the_confirm_before_its_ticket() {
    use eon_workspace_protocol::v53::{Failure, Response};

    let confirm = |pane: &str| WorkspaceEvent::Response(Response::Confirm(close_scope(pane)));
    let answered = |ticket| WorkspaceEvent::Answered {
        ticket,
        accepted: false,
        popup: None,
    };
    let pending = |consented| {
        Some(PendingClose {
            pane: "p3".into(),
            ticket: 7,
            consented,
            answer: None,
        })
    };
    // Feeds the events in order and returns what the last one asks, with the slot left.
    let run = |mut slot: Option<PendingClose>, events: &[WorkspaceEvent]| {
        let mut ask = None;
        for event in events {
            ask = PendingClose::on_workspace(&mut slot, event);
        }
        (ask, slot)
    };

    // The `Confirm` delivered just before the request's ticket is its answer; a consented
    // request's answer means the Stack changed.
    for consented in [false, true] {
        assert_eq!(
            run(pending(consented), &[confirm("p3"), answered(7)]),
            (Some((close_scope("p3"), consented)), None)
        );
    }
    // The `Confirm` itself asks nothing: the ticket does.
    assert_eq!(run(pending(false), &[confirm("p3")]).0, None);
    // A slow notice between the request and its answer changes nothing.
    assert_eq!(
        run(
            pending(false),
            &[WorkspaceEvent::Slow, confirm("p3"), answered(7)]
        ),
        (Some((close_scope("p3"), false)), None)
    );

    // A `Confirm` naming another pane is not this request's.
    assert_eq!(
        run(pending(false), &[confirm("p4"), answered(7)]),
        (None, None)
    );
    // Nor is one that answered an older request, whose own ticket follows it: taken as the
    // answer to a consented request it would announce a change that never happened.
    let (ask, slot) = run(pending(true), &[confirm("p3"), answered(6)]);
    assert_eq!((ask, &slot), (None, &pending(true)));
    assert_eq!(run(slot, &[answered(7)]), (None, None));
    // Nor one with a snapshot between it and the ticket.
    let snapshot = WorkspaceEvent::Response(Response::Snapshot(quit_snapshot()));
    assert_eq!(
        run(
            pending(false),
            &[confirm("p3"), snapshot.clone(), answered(7)]
        ),
        (None, None)
    );

    // A request answered by a snapshot or a failure asks nothing and is over.
    let failure = WorkspaceEvent::Response(Response::Failure(Failure {
        checkpoint: None,
        code: "close-changed".into(),
        detail: "the column changed".into(),
    }));
    for answer in [snapshot, failure] {
        assert_eq!(
            run(
                pending(true),
                &[
                    answer,
                    WorkspaceEvent::Answered {
                        ticket: 7,
                        accepted: true,
                        popup: None,
                    }
                ]
            ),
            (None, None)
        );
    }
    // Losing the workspace ends the request, and a request forgotten after local input
    // leaves no slot: either way a late answer opens nothing.
    let unavailable = WorkspaceEvent::Unavailable {
        notice: "Eon workspace unavailable".into(),
        detail: None,
    };
    assert_eq!(
        run(pending(false), &[unavailable, confirm("p3"), answered(7)]),
        (None, None)
    );
    assert_eq!(run(None, &[confirm("p3"), answered(7)]), (None, None));
}

#[test]
fn a_window_focus_change_forgets_a_pending_stack_close() {
    use eon_workspace_protocol::v53::Response;
    use winit::event::{DeviceId, TouchPhase};

    let device_id = DeviceId::dummy();
    let mouse = |state| WindowEvent::MouseInput {
        device_id,
        state,
        button: MouseButton::Left,
    };
    let commit = || WindowEvent::Ime(Ime::Commit("é".into()));
    let wheel = || WindowEvent::MouseWheel {
        device_id,
        delta: MouseScrollDelta::LineDelta(0.0, 1.0),
        phase: TouchPhase::Moved,
    };
    let moved = || WindowEvent::CursorMoved {
        device_id,
        position: PhysicalPosition::new(1.0, 1.0),
    };
    let resized = || WindowEvent::Resized(PhysicalSize::new(800, 600));
    // What a pending Stack close asks once its answer arrives after `event`.
    let after = |event: &WindowEvent| {
        let mut slot = Some(PendingClose {
            pane: "p3".into(),
            ticket: 7,
            consented: false,
            answer: None,
        });
        PendingClose::on_window(&mut slot, event);
        let forgotten = slot.is_none();
        PendingClose::on_workspace(
            &mut slot,
            &WorkspaceEvent::Response(Response::Confirm(close_scope("p3"))),
        );
        let ask = PendingClose::on_workspace(
            &mut slot,
            &WorkspaceEvent::Answered {
                ticket: 7,
                accepted: false,
                popup: None,
            },
        );
        (forgotten, ask)
    };

    // Local input, and the window gaining or losing focus, forget the request: its answer
    // then opens no prompt, in a window the person may have left.
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Focused(true),
        commit(),
        mouse(ElementState::Pressed),
        wheel(),
    ] {
        assert_eq!(after(&event), (true, None), "{event:?}");
    }
    // The pointer release is what sent the request, and movement and resizing are not input
    // to it: the answer still asks.
    for event in [mouse(ElementState::Released), moved(), resized()] {
        assert_eq!(
            after(&event),
            (false, Some((close_scope("p3"), false))),
            "{event:?}"
        );
    }

    // A pending pane action keeps its own rule: exactly the three input events, no focus change.
    for event in [commit(), mouse(ElementState::Pressed), wheel()] {
        assert!(local_input(&event), "{event:?}");
    }
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Focused(true),
        mouse(ElementState::Released),
        moved(),
        resized(),
    ] {
        assert!(!local_input(&event), "{event:?}");
    }
}

#[test]
fn enter_approves_only_after_the_delay_and_a_full_turn() {
    let at = Instant::now();
    let shown = Some(Shown { at, turn: 10 });
    let ms = Duration::from_millis;
    // Nothing presented yet: no wait is long enough.
    assert!(!enter_approves(at + ms(5_000), None, 100));
    // Inside the delay, however many turns passed.
    assert!(!enter_approves(at + ms(399), shown, 100));
    // After the delay, but the turn that presented the list is the only one finished since:
    // a loop stalled across the presentation ages a queued key past the delay.
    assert!(!enter_approves(at + ms(400), shown, 11));
    // After the delay and one full turn that began after the presentation.
    assert!(enter_approves(at + ms(400), shown, 12));
    // The turn counter wraps.
    let wrapped = Some(Shown { at, turn: u64::MAX });
    assert!(!enter_approves(at + ms(400), wrapped, 0));
    assert!(enter_approves(at + ms(400), wrapped, 1));

    let arguments = crate::launch::launch_arguments(["orbit.sock".into()], None).unwrap();
    let mut app = Application::new(arguments, EventSink(Arc::new(|_| true)));
    let mut prompt = ClosePrompt::new(PromptTarget::CloseColumn {
        scope: close_scope("p3"),
        changed: false,
    });
    prompt.shown = shown;
    app.close_prompt = Some(prompt);
    for (turn, deadline) in [
        (10, Some(at + ms(400))),
        (11, Some(at + ms(400))),
        (12, None),
    ] {
        app.turns = turn;
        assert_eq!(app.advance_deadlines(at + ms(399)), deadline);
        assert!(!app.native_requests.redraw);
    }
}

#[test]
fn a_consented_stack_close_survives_resize_before_repaint() {
    let mut presentation = PresentationState::default();
    presentation.publish(presentation.candidate(Some(7)));
    assert!(stack_close_admitted(&presentation, None));

    let at = Instant::now();
    let scope = close_scope("p3");
    let mut prompt = ClosePrompt::new(PromptTarget::CloseColumn {
        scope: scope.clone(),
        changed: false,
    });
    prompt.shown = Some(Shown { at, turn: 5 });
    // Resize invalidates targets, then Enter arrives before a replacement frame.
    presentation.invalidate();
    assert!(!stack_close_admitted(&presentation, None));
    assert!(prompt.accepts_enter(at + CONFIRM_DELAY, 7));
    assert!(
        stack_close_admitted(&presentation, Some(&consent_of(&scope))),
        "an accepted Stack close must survive resize before repaint"
    );
}

#[test]
fn a_stack_close_prompt_waits_for_its_own_frame_and_discards_early_enters() {
    let ms = Duration::from_millis;
    let stack = |changed| PromptTarget::CloseColumn {
        scope: close_scope("p3"),
        changed,
    };
    let kinds = [
        DialogKind::CloseStack {
            stack: Some(1),
            terminals: 1,
            running: 0,
            end: CloseEnd::Column,
            session: "s1".into(),
            detach: None,
            changed: false,
        },
        DialogKind::CloseLastTab {
            terminals: 1,
            detach: None,
            workspace: None,
        },
        DialogKind::QuitWindow {
            terminals: Some(1),
            running: 0,
            detach: None,
        },
        DialogKind::QuitOtherWindow {
            name: "peer".into(),
        },
        DialogKind::CloseLastPane {
            detach: None,
            workspace: None,
        },
        DialogKind::WindowMenu,
    ];
    let tab = "t1".to_string();
    let close = PromptTarget::CloseTab {
        tab: tab.clone(),
        action: WorkspaceAction::Workspace(CommonAction::CloseTab { tab }),
    };
    let t0 = Instant::now();
    let peer = quit_snapshot().running.unwrap().this;
    let targets = [
        stack(false),
        close,
        PromptTarget::QuitWindow,
        PromptTarget::QuitOtherWindow(WindowMenuAction::peer(&peer)),
    ];
    for (expected, target) in targets.into_iter().enumerate() {
        let mut prompt = ClosePrompt::new(target);
        assert!(!prompt.accepts_enter(t0 + ms(5_000), 100));
        prompt.presented(None, t0, 5);
        let matching = &kinds[expected];
        for kind in kinds.iter().filter(|kind| *kind != matching) {
            prompt.presented(Some(kind), t0, 5);
            assert_eq!(prompt.shown, None, "prompt {expected}, frame {kind:?}");
        }
        prompt.presented(Some(matching), t0, 5);
        prompt.presented(Some(matching), t0 + ms(300), 9);
        assert_eq!(prompt.shown, Some(Shown { at: t0, turn: 5 }));
        assert_eq!(prompt.accepts_enter(t0, 5), expected != 0);
        assert!(prompt.accepts_enter(t0 + CONFIRM_DELAY, 7));
        if expected == 3 {
            prompt.withdraw_draw();
            assert!(!prompt.accepts_enter(t0 + ms(5_000), 100));
            prompt.presented(Some(matching), t0, 5);
            assert!(prompt.accepts_enter(t0, 6));
        }
    }
    let mut pane = ClosePrompt::new(PromptTarget::CloseTab {
        tab: "t1".into(),
        action: WorkspaceAction::ClosePane { pane: "p3".into() },
    });
    assert!(!pane.accepts_enter(t0, 5));
    pane.presented(Some(&kinds[4]), t0, 5);
    assert!(pane.accepts_enter(t0, 5));
    let mut second = ClosePrompt::new(stack(true));
    assert!(!second.accepts_enter(t0 + ms(5_000), 100));
    second.presented(Some(&kinds[0]), t0 + ms(500), 20);
    assert!(!second.accepts_enter(t0 + ms(899), 30));
    assert!(second.accepts_enter(t0 + ms(900), 22));
}

#[test]
fn a_stack_close_consent_repeats_exactly_what_was_listed() {
    use eon_workspace_protocol::v53::{CloseTerminal, TargetId, TerminalTarget, UntrackedRun};

    let mut scope = close_scope("p3");
    scope.end = CloseEnd::Window;
    scope.terminals.push(CloseTerminal {
        target: TerminalTarget {
            workspace: "s1".into(),
            tab: "t1".into(),
            id: TargetId::Popup("u1".into()),
            terminal: "terminal-4".into(),
        },
        run: "run-b".into(),
        name: "Files".into(),
        busy: true,
    });
    scope.untracked.push(UntrackedRun {
        terminal: "terminal-9".into(),
        run: "run-c".into(),
    });
    // The generation, the end, and every run in the answer's order: terminals, then the runs
    // no tab tracks. Run IDs only: a terminal number can be reused, a run ID cannot.
    assert_eq!(
        consent_of(&scope),
        CloseConsent {
            generation: "g7".into(),
            runs: vec!["run-p3".into(), "run-b".into(), "run-c".into()],
            end: CloseEnd::Window,
        }
    );

    // The prompt lives while the answer's pane is a pane of any tab, the active one or not.
    let prompt = ClosePrompt::new(PromptTarget::CloseColumn {
        scope,
        changed: false,
    });
    let mut snapshot = stack_snapshot(&[&["p1"], &["p2", "p3"]]);
    assert!(prompt.names_live_target(&snapshot));
    snapshot.active_tab = "t9".into();
    assert!(prompt.names_live_target(&snapshot));
    snapshot.tabs[0].columns.pop();
    assert!(!prompt.names_live_target(&snapshot));
}

#[test]
fn a_second_enter_reaches_nothing_while_a_stop_is_in_flight() {
    let enter = PhysicalKey::Code(KeyCode::Enter);
    let held = |quit: QuitProgress| quit.holds_key(KeyCode::Enter, session::Modifiers::empty());
    let mut input = InputState::default();
    // While a Stop is in flight, Enter's press and its release are consumed, so neither reaches
    // the terminal, and no second Stop may be sent.
    let mut quit = QuitProgress::Stopping(5);
    assert!(input.consumes_shortcut(enter, ElementState::Pressed, false, held(quit)));
    assert!(!quit.may_stop());
    // The Stop's answer may come between the press and its release; the release is still
    // consumed.
    quit = QuitProgress::Idle;
    assert!(input.consumes_shortcut(enter, ElementState::Released, false, held(quit)));
    // Without a Stop in flight, Enter reaches the terminal.
    assert!(!input.consumes_shortcut(enter, ElementState::Pressed, false, held(quit)));
    assert!(!input.consumes_shortcut(enter, ElementState::Released, false, held(quit)));
}

#[test]
fn a_close_request_quits_where_alt_shift_q_does() {
    let snapshot = quit_snapshot();
    assert_eq!(close_request(Some(&snapshot), false), CloseRequest::Quit);
    // An unavailable workspace cannot answer a Stop, so the close detaches.
    assert_eq!(close_request(Some(&snapshot), true), CloseRequest::Detach);
    // eonbase has no Quit, and a window without a snapshot cannot quit: both detach.
    let mut eonbase = snapshot;
    eonbase.running = None;
    assert_eq!(close_request(Some(&eonbase), false), CloseRequest::Detach);
    assert_eq!(close_request(None, false), CloseRequest::Detach);
}

/// Startup admission gives the window Eon's snapshot before its worker starts. When the worker
/// cannot start, the notice says how to get back, an action the person then tries keeps it,
/// and closing detaches (the supervisor keeps the terminals) instead of asking a Stop that
/// nothing would answer.
#[test]
fn a_window_whose_worker_did_not_start_keeps_its_way_back_and_detaches_on_close() {
    let mut model = WorkspaceModel::default();
    model.apply(eon_workspace_protocol::v53::Response::Snapshot(
        quit_snapshot(),
    ));
    assert_eq!(
        close_request(model.snapshot(), model.unavailable()),
        CloseRequest::Quit
    );
    let notice = no_worker_notice(model.snapshot());
    assert!(model.mark_unavailable(notice.clone(), false));
    // A tab click or key reaches the closed action channel.
    assert!(!refuse_queued(&mut model, SendError::Closed));
    assert_eq!(model.notice(), Some(notice.as_str()));
    assert_eq!(
        close_request(model.snapshot(), model.unavailable()),
        CloseRequest::Detach
    );
    // A full queue still says so, and a closed channel says so while Eon is reachable.
    assert!(refuse_queued(&mut model, SendError::Full));
    let mut reachable = WorkspaceModel::default();
    assert!(refuse_queued(&mut reachable, SendError::Closed));
    assert_eq!(
        reachable.notice(),
        Some("Cannot queue Eon workspace action: Venus input channel is closed")
    );
}

#[test]
fn a_worker_failure_notice_names_how_to_reopen_this_window() {
    let failed = "Venus could not start its link to Eon.";
    let reopen = |command: &str| {
        format!(
            "{failed} Your terminals are safe: close this window, then run `{command}` to \
             reopen it."
        )
    };
    let default = quit_snapshot();
    let lifetime = format!("eon window attach w-{GENERATION_G7}");
    assert_eq!(no_worker_notice(Some(&default)), reopen(&lifetime));
    let mut named = default.clone();
    named.running.as_mut().unwrap().this.window = Some("w-0000002a".into());
    assert_eq!(
        no_worker_notice(Some(&named)),
        reopen("eon window attach w-0000002a")
    );
    // eonbase has no running-windows summary and its own namespace.
    let mut eonbase = default;
    eonbase.running = None;
    assert_eq!(no_worker_notice(Some(&eonbase)), reopen("eonbase attach"));
    // Without a snapshot Venus exits before any window opens, so there is nothing to close.
    assert_eq!(no_worker_notice(None), failed);
}

#[test]
fn a_degraded_report_reaches_the_diagnostics_and_nothing_else() {
    let mut written = Vec::new();
    let degraded = WorkspaceEvent::Degraded {
        detail: "Cannot start the Eon event subscription".into(),
    };
    assert_eq!(
        diagnose(degraded, |detail| written.push(detail.to_owned())),
        None
    );
    assert_eq!(written, ["Cannot start the Eon event subscription"]);
    for event in [
        WorkspaceEvent::Slow,
        WorkspaceEvent::Answered {
            ticket: 1,
            accepted: true,
            popup: None,
        },
        WorkspaceEvent::Unavailable {
            notice: "Cannot reach Eon.".into(),
            detail: Some("os text".into()),
        },
        WorkspaceEvent::NoWorker {
            detail: "os text".into(),
        },
        WorkspaceEvent::Response(eon_workspace_protocol::v53::Response::Snapshot(
            quit_snapshot(),
        )),
    ] {
        assert_eq!(
            diagnose(event.clone(), |_| panic!(
                "only a degraded report is written"
            )),
            Some(event)
        );
    }
}

#[test]
fn window_menu_pointer_waits_for_matching_release_and_hover_never_scrolls() {
    let mut menu = WindowMenuState {
        open: true,
        scroll: 75.0,
        ..WindowMenuState::default()
    };
    assert_eq!(
        menu.button(
            MouseButton::Left,
            ElementState::Pressed,
            Some(WindowMenuAction::Quit)
        ),
        None
    );
    menu.hover(WindowMenuAction::Detach);
    assert_eq!(menu.scroll, 75.0);
    assert_eq!(menu.highlighted, Some(WindowMenuAction::Detach));
    assert_eq!(
        menu.button(
            MouseButton::Left,
            ElementState::Released,
            Some(WindowMenuAction::Detach)
        ),
        None
    );
    menu.button(
        MouseButton::Left,
        ElementState::Pressed,
        Some(WindowMenuAction::Quit),
    );
    assert_eq!(
        menu.button(MouseButton::Left, ElementState::Released, None),
        None
    );
    menu.button(
        MouseButton::Left,
        ElementState::Pressed,
        Some(WindowMenuAction::Quit),
    );
    assert_eq!(
        menu.button(
            MouseButton::Left,
            ElementState::Released,
            Some(WindowMenuAction::Quit)
        ),
        Some(WindowMenuAction::Quit)
    );
    assert_eq!(
        menu.button(
            MouseButton::Left,
            ElementState::Released,
            Some(WindowMenuAction::Quit)
        ),
        None
    );
}

#[test]
fn pane_button_focus_wraps_and_skips_disabled_zoom() {
    use PaneHeaderAction::{Close, Zoom};
    use WorkspaceFocus::{PaneAction, Panes};
    // Without a Stack Close the order is the pane's own: title, Zoom while enabled, Close.
    let cycle = |focus, backwards, zoom| cycle_pane_focus(focus, backwards, true, zoom, None);
    assert_eq!(cycle(Panes, false, true), PaneAction(Zoom));
    assert_eq!(cycle(PaneAction(Zoom), false, true), PaneAction(Close));
    assert_eq!(cycle(PaneAction(Close), false, true), Panes);
    assert_eq!(cycle(Panes, true, true), PaneAction(Close));
    assert_eq!(cycle(PaneAction(Close), true, true), PaneAction(Zoom));
    assert_eq!(cycle(Panes, false, false), PaneAction(Close));
    assert_eq!(cycle(PaneAction(Close), true, false), Panes);

    // The selected Stack's Close comes after the pane's Close and before the title again.
    let stack = |index| WorkspaceFocus::HeadingAction(HeadingAction::CloseStack(index));
    let cycle = |focus, backwards| cycle_pane_focus(focus, backwards, true, true, Some(2));
    assert_eq!(cycle(PaneAction(Close), false), stack(2));
    assert_eq!(cycle(stack(2), false), Panes);
    assert_eq!(cycle(Panes, true), stack(2));
    assert_eq!(cycle(stack(2), true), PaneAction(Close));
    // Where the pane's own buttons do not fit, the title and the Stack's Close remain.
    let cycle = |focus, backwards| cycle_pane_focus(focus, backwards, false, true, Some(2));
    assert_eq!(cycle(Panes, false), stack(2));
    assert_eq!(cycle(stack(2), false), Panes);
    assert_eq!(cycle(Panes, true), stack(2));
    // With neither, Tab rests on the title.
    assert_eq!(cycle_pane_focus(Panes, false, false, true, None), Panes);
    // An unselected Stack's Close, where a screen reader can put focus, is not stranded: Tab
    // and Shift+Tab step from it as from the title.
    let cycle = |focus, backwards| cycle_pane_focus(focus, backwards, true, true, Some(2));
    assert_eq!(cycle(stack(0), false), PaneAction(Zoom));
    assert_eq!(cycle(stack(0), true), stack(2));
}

#[test]
fn google_quota_events_keep_navigation() {
    use eon_workspace_protocol::v53::{
        GoogleQuota, GoogleQuotaState, QuotaFailure, QuotaFailureReason, QuotaWindow,
    };
    let base = quit_snapshot();
    let quota = GoogleQuota {
        state: GoogleQuotaState::Fresh,
        observed_at: 1_000_000,
        windows: vec![QuotaWindow {
            duration_minutes: 300,
            remaining_percent: 50,
            resets_at: None,
            scope: Some("Group".into()),
        }],
    };
    let failure = QuotaFailure {
        at: 1_000_001,
        reason: QuotaFailureReason::Deadline,
    };
    assert_eq!(quota_change(&base, &base), (false, false));
    for (fact, failure) in [
        (Some(quota.clone()), None),
        (None, Some(failure)),
        (Some(quota), Some(failure)),
    ] {
        let mut next = base.clone();
        next.google_quota = fact;
        next.google_quota_failure = failure;
        assert_eq!(
            quota_change(&base, &next),
            (true, true),
            "Google fact/failure metadata keeps navigation"
        );
        assert_eq!(
            quota_change(&next, &base),
            (true, true),
            "removing metadata also keeps navigation"
        );
        assert_eq!(quota_change(&next, &next), (false, false));
        next.geometry.side_margin += 1.0;
        assert_eq!(
            quota_change(&base, &next),
            (true, false),
            "a structural change is not hidden by quota metadata"
        );
    }
}

#[test]
fn google_quota_expiry_depends_on_facts() {
    use eon_workspace_protocol::v53::{
        GoogleQuota, GoogleQuotaState, QuotaFailure, QuotaFailureReason, QuotaWindow,
    };
    let mut snapshot = quit_snapshot();
    assert!(!has_quota(&snapshot));
    snapshot.google_quota_failure = Some(QuotaFailure {
        at: 1_000_000,
        reason: QuotaFailureReason::Start,
    });
    assert!(
        !has_quota(&snapshot),
        "failure alone has no displayed quota to retire"
    );
    snapshot.google_quota = Some(GoogleQuota {
        state: GoogleQuotaState::Fresh,
        observed_at: 1_000_000,
        windows: vec![QuotaWindow {
            duration_minutes: 300,
            remaining_percent: 50,
            resets_at: None,
            scope: Some("Group".into()),
        }],
    });
    assert!(
        has_quota(&snapshot),
        "Google-only presentation must expire in both application loss paths"
    );
}
