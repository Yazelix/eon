use super::*;

#[test]
fn frame_background_changes_keep_opacity_in_the_grid_and_padding() {
    use orbit_protocol::{
        Capabilities, Cell, CellStyle, Colors, Cursor, CursorShape, Dimensions, Frame, Rgb, Row,
        StyleColor, Underline,
    };

    let style = CellStyle {
        foreground: StyleColor::None,
        background: StyleColor::None,
        underline_color: StyleColor::None,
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
        underline: Underline::None,
    };
    let explicit = Rgb {
        r: 34,
        g: 180,
        b: 220,
    };
    let fg = Rgb {
        r: 213,
        g: 171,
        b: 195,
    };
    let mut frame = Frame {
        revision: 1,
        dimensions: Dimensions { cols: 2, rows: 1 },
        screen: Screen::Primary,
        title: String::new(),
        working_directory: String::new(),
        capabilities: Capabilities { hyperlinks: true },
        colors: Colors {
            background: Rgb::BLACK,
            foreground: fg,
            cursor: None,
            palette: [Rgb::BLACK; 256],
        },
        cursor: Cursor {
            visible: false,
            blinking: false,
            password_input: false,
            shape: CursorShape::Block,
            viewport: None,
        },
        scroll_position: Default::default(),
        rows: vec![Row {
            wrapped: false,
            wrap_continuation: false,
            cells: [StyleColor::None, StyleColor::Rgb(explicit)]
                .map(|background| Cell {
                    width: CellWidth::Narrow,
                    style: CellStyle {
                        background,
                        ..style
                    },
                    text: " ".into(),
                    hyperlink: String::new(),
                })
                .into(),
        }],
        graphics: None,
    };
    let metrics = CellMetrics::for_scale(1.0);
    let viewport = SceneRect {
        left: 0.0,
        top: 0.0,
        width: 100.0,
        height: 100.0,
    };
    let card = CardFill {
        bounds: viewport,
        radius: 0.0,
    };
    let launch = Rgb {
        r: 23,
        g: 43,
        b: 63,
    };
    let update = Rgb {
        r: 128,
        g: 128,
        b: 128,
    };
    for background in [launch, update, launch] {
        frame.colors.background = background;
        let scene = Scene::from_frame(&frame, 1);
        assert_eq!(scene.content[0].cells[0].style.foreground, fg.into());
        assert_eq!(
            scene.content[0].cells[0].style.background,
            background.into()
        );

        let mut backdrop = RectangleBatch::new(100, 100);
        push_card_backdrop(
            &mut backdrop,
            viewport,
            &[(Some(card), scene.background)],
            0.8,
        );
        let mut expected = RectangleBatch::new(100, 100);
        expected.push(0.0, 0.0, 100.0, 100.0, background.into(), 0.8);
        assert_eq!(backdrop.bytes, expected.bytes);

        let mut padding = RectangleBatch::new(100, 100);
        build_padding_rectangles(
            &mut padding,
            &scene,
            metrics,
            viewport,
            viewport,
            PaddingColor::Extend,
            (None, 0.0),
        );
        let grid = scene_grid(&scene, viewport, metrics);
        let y = grid.top + metrics.height / 2.0;
        assert_eq!(padding_pixel(&padding, grid.left / 2.0, y), None);
        assert_eq!(
            padding_pixel(&padding, (grid.right() + viewport.right()) / 2.0, y),
            Some(explicit.into())
        );
        frame.revision += 1;
    }
}

#[test]
fn padding_color_follows_scrolled_rows_and_orbit_preview_edges() {
    let metrics = CellMetrics::for_scale(1.0);
    let viewport = SceneRect {
        left: 10.0,
        top: 10.0,
        width: 100.0,
        height: 100.0,
    };
    let scene = padding_scene();
    let grid = scene_grid(&scene, viewport, metrics);
    for (direction, offset) in [
        (VerticalDirection::Up, metrics.height / 2.0),
        (VerticalDirection::Down, -metrics.height / 2.0),
    ] {
        let mut row = scene.content[0].clone();
        for cell in &mut row.cells {
            cell.style.background = SceneColor {
                r: 200,
                g: 100,
                b: 50,
            };
        }
        let preview = ScenePreview::Viewport {
            frame_revision: 1,
            direction,
            edge_reached: false,
            rows: vec![row.clone()],
        };
        let mut batch = RectangleBatch::new(200, 200);
        build_padding_rectangles(
            &mut batch,
            &scene,
            metrics,
            viewport,
            viewport,
            PaddingColor::Extend,
            (Some(&preview), offset),
        );
        let (side_y, padding_y) = match direction {
            VerticalDirection::Up => (grid.top + 1.0, viewport.top + 1.0),
            VerticalDirection::Down => (grid.bottom() - 1.0, viewport.bottom() - 1.0),
        };
        assert_eq!(
            padding_pixel(&batch, viewport.left + 1.0, side_y),
            Some(row.cells[0].style.background)
        );
        assert_eq!(
            padding_pixel(&batch, grid.left + metrics.width + 1.0, padding_y),
            Some(row.cells[1].style.background)
        );
        let mut settled = RectangleBatch::new(200, 200);
        build_padding_rectangles(
            &mut settled,
            &scene,
            metrics,
            viewport,
            viewport,
            PaddingColor::Extend,
            (Some(&preview), 0.0),
        );
        let canonical = match direction {
            VerticalDirection::Up => 0,
            VerticalDirection::Down => 1,
        };
        assert_eq!(
            padding_pixel(&settled, grid.left + metrics.width + 1.0, padding_y),
            Some(scene.content[canonical].cells[1].style.background),
            "a settled preview stays outside the grid"
        );
    }
}

#[test]
fn padding_color_whole_scroll_uses_visible_row_color_and_exceptions() {
    let metrics = CellMetrics::for_scale(1.0);
    let viewport = SceneRect {
        left: 10.0,
        top: 10.0,
        width: 100.0,
        height: 100.0,
    };
    for (departed, visible) in [
        ("", ""),
        ("default", ""),
        ("\u{e0b0}", ""),
        ("", "default"),
        ("", "\u{e0b0}"),
    ] {
        let mut scene = padding_scene();
        for (index, reason) in [(0, departed), (1, visible)] {
            let cell = &mut scene.content[index].cells[0];
            if reason == "default" {
                cell.style = plain_style();
            } else {
                cell.text = reason.into();
            }
        }
        let preview = ScenePreview::Viewport {
            frame_revision: 1,
            direction: VerticalDirection::Down,
            edge_reached: false,
            rows: vec![scene.content[1].clone()],
        };
        let grid = scene_grid(&scene, viewport, metrics);
        let mut batch = RectangleBatch::new(200, 200);
        build_padding_rectangles(
            &mut batch,
            &scene,
            metrics,
            viewport,
            viewport,
            PaddingColor::Extend,
            (Some(&preview), -metrics.height),
        );
        assert_eq!(
            padding_pixel(&batch, grid.left + metrics.width + 1.0, viewport.top + 1.0),
            visible
                .is_empty()
                .then_some(scene.content[1].cells[1].style.background),
            "departed={departed:?}, visible={visible:?}"
        );
    }
}

#[test]
fn padding_color_stays_in_pane_and_popup_shapes_in_both_frame_modes() {
    use eon_workspace_protocol::v52::{
        ALT, Column, Pane, Popup, PopupEntry, PopupGeometry, PopupKey, Shortcut, Sidebar, Snapshot,
        Tab,
    };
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
        tabs: vec![Tab {
            inert: false,
            id: "t1".into(),
            directory: b"/tmp".to_vec(),
            pending: false,
            selected_pane: Some("p0-0".into()),
            selected_popup: None,
            columns: (0..2)
                .map(|col| Column {
                    panes: (0..2)
                        .map(|row| Pane {
                            stopped_reason: None,
                            label: format!("p{col}-{row}"),
                            pinned_name: None,
                            tag: None,
                            id: format!("p{col}-{row}"),
                            session: format!("s{col}-{row}"),
                            endpoint: format!("/tmp/{col}-{row}.sock").into_bytes(),
                            live: true,
                            attention: None,
                        })
                        .collect(),
                    expanded: format!("p{col}-0"),
                })
                .collect(),
            popups: vec![Popup {
                stopped_reason: None,
                catalog_missing: false,
                launch_directory: None,
                saved_label: None,
                id: "u1".into(),
                entry: "files".into(),
                session: "files".into(),
                endpoint: b"/tmp/files.sock".to_vec(),
                attention: None,
            }],
            attention_rollup: None,
        }],
        geometry: PopupGeometry {
            side_margin: 8.0,
            vertical_margin: 4.0,
        },
        entries: vec![PopupEntry {
            id: "files".into(),
            label: "Files".into(),
            shortcut: PopupKey::Bound(Shortcut {
                modifiers: ALT,
                key: "KeyF".into(),
            }),
        }],
        codex_quota: None,
        claude_quota: None,
        google_quota: None,
        google_quota_failure: None,
        codex_quota_failure: None,
        claude_quota_failure: None,
        running: None,
        busy: None,
        sidebar: Sidebar::Closed,
        attention_queue: Vec::new(),
    };
    for scale in [1.0, 1.3] {
        let metrics = CellMetrics::for_scale(scale);
        let stroke = physical_outline_width(3, metrics.scale);
        for popup in [false, true] {
            snapshot.tabs[0].selected_popup = popup.then(|| "u1".into());
            for frames in [false, true] {
                let scene = padding_scene();
                let peer = Scene {
                    background: SceneColor {
                        r: 70,
                        g: 80,
                        b: 90,
                    },
                    ..padding_scene()
                };
                let workspace = WorkspaceScene::from_snapshot(
                    &snapshot,
                    PhysicalSize::new(400, 300),
                    metrics,
                    0.0,
                    0.0,
                    |_, text| (text.into(), text.len() as f32 * metrics.width),
                );
                let columns = if popup { vec![] } else { vec![Some(&peer)] };
                let workspace = workspace_paint(&workspace, Some(&scene), &columns, metrics);
                let mut batch = RectangleBatch::new(400, 300);
                build_workspace_padding(
                    &mut batch,
                    &workspace,
                    Some(&scene),
                    &columns,
                    metrics,
                    PaddingColor::Extend,
                    frames,
                    stroke,
                    (None, 0.0),
                );
                let grid = scene_grid(&scene, workspace.terminal, metrics);
                let title_top = if popup {
                    workspace
                        .card_fill(workspace.chrome, metrics, stroke)
                        .bounds
                        .top
                } else {
                    workspace
                        .panes
                        .iter()
                        .find(|pane| pane.selected)
                        .unwrap()
                        .frame(workspace.terminal)
                        .top
                };
                let band_y = (title_top + workspace.terminal.top) / 2.0;
                let band_x = grid.left + metrics.width + 1.0;
                assert!(band_y > title_top + stroke && band_y < workspace.terminal.top);
                assert_eq!(
                    padding_pixel(&batch, band_x, band_y),
                    None,
                    "header band: popup={popup}, frames={frames}, scale={scale}"
                );
                assert_eq!(
                    padding_pixel(&batch, grid.left - 1.0, grid.top + 1.0),
                    Some(scene.content[0].cells[0].style.background)
                );
                assert_eq!(
                    padding_pixel(&batch, grid.left + metrics.width + 1.0, grid.bottom() + 1.0),
                    Some(scene.content[1].cells[1].style.background),
                    "displayed grid determines the bottom edge"
                );
                if frames || popup {
                    let outer = workspace.card_fill(workspace.chrome, metrics, stroke);
                    let pane = crate::contour::pane_outlines(
                        &workspace,
                        &workspace.panes,
                        workspace.terminal,
                        outer,
                        stroke,
                        metrics,
                        stroke,
                    )
                    .into_iter()
                    .find(|outline| outline.expanded)
                    .map_or(outer, |outline| CardFill {
                        bounds: outline.bounds,
                        radius: outline.radius,
                    });
                    for vertex in vertex_chunks(&batch.bytes) {
                        let x = (f32::from_ne_bytes(vertex[..4].try_into().unwrap()) + 1.0) * 200.0;
                        let y =
                            (1.0 - f32::from_ne_bytes(vertex[4..8].try_into().unwrap())) * 150.0;
                        // Peer columns have their own card; inspect selected-card vertices here.
                        if !popup && x > workspace.chrome.right() + 0.001 {
                            continue;
                        }
                        for shape in [outer, pane] {
                            assert!(
                                shape.bands().any(|band| x >= band.left - 0.001
                                    && x <= band.right() + 0.001
                                    && y >= band.top - 0.001
                                    && y <= band.bottom() + 0.001),
                                "paint outside rounded shape: {x},{y}, popup={popup}, frames={frames}"
                            );
                        }
                    }
                    assert_eq!(
                        padding_pixel(&batch, outer.bounds.left + 0.1, outer.bounds.bottom() - 0.1),
                        None
                    );
                } else {
                    assert!(
                        padding_pixel(&batch, 0.5, grid.top + 1.0).is_some(),
                        "frameless padding reaches the window edge"
                    );
                    assert!(
                        padding_pixel(&batch, 399.5, grid.top + 1.0).is_some(),
                        "peer padding reaches the other window edge"
                    );
                }
                let mut disabled = RectangleBatch::new(400, 300);
                build_workspace_padding(
                    &mut disabled,
                    &workspace,
                    Some(&scene),
                    &columns,
                    metrics,
                    PaddingColor::Background,
                    frames,
                    stroke,
                    (None, 0.0),
                );
                assert!(disabled.bytes.is_empty());
                if frames && !popup {
                    for pane in workspace.panes.iter().filter(|pane| !pane.selected) {
                        assert_eq!(
                            padding_pixel(&batch, band_x, pane.rect.top + pane.rect.height * 0.75),
                            None,
                            "collapsed headers have no terminal padding"
                        );
                    }
                    for (screen, mode, reason, extends) in [
                        (Screen::Primary, PaddingColor::Extend, "default", false),
                        (Screen::Primary, PaddingColor::Extend, "\u{e0b0}", false),
                        (Screen::Primary, PaddingColor::ExtendAlways, "default", true),
                        (Screen::Alternate, PaddingColor::Extend, "default", true),
                    ] {
                        let mut edge = scene.clone();
                        edge.screen = screen;
                        if reason == "default" {
                            edge.content[0].cells[0].style = plain_style();
                        } else {
                            edge.content[0].cells[0].text = reason.into();
                        }
                        let mut changed = RectangleBatch::new(400, 300);
                        build_workspace_padding(
                            &mut changed,
                            &workspace,
                            Some(&edge),
                            &columns,
                            metrics,
                            mode,
                            true,
                            stroke,
                            (None, 0.0),
                        );
                        let expected = extends.then_some(edge.content[0].cells[1].style.background);
                        assert_eq!(
                            padding_pixel(&changed, band_x, band_y),
                            None,
                            "{screen:?}, {mode:?}, {reason}"
                        );
                        assert_eq!(
                            padding_pixel(&changed, band_x, workspace.terminal.top + 1.0),
                            expected
                        );
                    }
                    let fill = workspace.card_fill(workspace.chrome, metrics, stroke);
                    let label_gap = SceneRect {
                        left: grid.left,
                        top: title_top,
                        width: metrics.width * 3.0,
                        height: stroke,
                    };
                    let rules = crate::contour::pane_outlines(
                        &workspace,
                        &workspace.panes,
                        workspace.terminal,
                        fill,
                        stroke,
                        metrics,
                        stroke,
                    )
                    .into_iter()
                    .map(|outline| (outline, [label_gap, SceneRect::default()]))
                    .collect::<Vec<_>>();
                    let mut chrome = RectangleBatch::new(400, 300);
                    chrome.push_pane_outlines(
                        fill,
                        workspace.pane_viewport,
                        &rules,
                        &[],
                        None,
                        Some(palette::DARK.card_outline),
                        stroke,
                        stroke,
                    );
                    let padding_end = batch.bytes.len();
                    batch.push_pane_outlines(
                        fill,
                        workspace.pane_viewport,
                        &rules,
                        &[],
                        None,
                        Some(palette::DARK.card_outline),
                        stroke,
                        stroke,
                    );
                    assert_eq!(
                        &batch.bytes[padding_end..],
                        chrome.bytes.as_slice(),
                        "padding preserves title cutouts and selected outlines"
                    );
                    assert_eq!(
                        padding_pixel(&chrome, band_x, title_top + 0.5),
                        None,
                        "label cutout stays clear of the title stroke"
                    );
                    assert_eq!(
                        padding_pixel(
                            &chrome,
                            workspace.terminal.right() - metrics.padding,
                            title_top + 0.5
                        ),
                        Some(palette::DARK.card_outline)
                    );
                    let zoomed = WorkspaceScene::from_snapshot_with_zoom(
                        &snapshot,
                        crate::EonBar::default(),
                        PhysicalSize::new(400, 300),
                        metrics,
                        0.0,
                        0.0,
                        |_, text| (text.into(), text.len() as f32 * metrics.width),
                        None,
                        true,
                        crate::SidebarView::default(),
                    );
                    let mut zoomed_batch = RectangleBatch::new(400, 300);
                    build_workspace_padding(
                        &mut zoomed_batch,
                        &zoomed,
                        Some(&scene),
                        &[],
                        metrics,
                        PaddingColor::Extend,
                        true,
                        stroke,
                        (None, 0.0),
                    );
                    let zoom_title = zoomed.panes[0].frame(zoomed.terminal).top;
                    assert_eq!(
                        padding_pixel(
                            &zoomed_batch,
                            zoomed.terminal.left + metrics.padding + metrics.width + 1.0,
                            (zoom_title + zoomed.terminal.top) / 2.0
                        ),
                        None,
                        "zoom header paint stays unchanged"
                    );
                }
            }
        }
    }
}

#[test]
fn padding_color_extends_each_edge_and_corner() {
    let metrics = CellMetrics::for_scale(1.0);
    let scene = padding_scene();
    let viewport = SceneRect {
        left: 10.0,
        top: 10.0,
        width: 100.0,
        height: 100.0,
    };
    let grid = scene_grid(&scene, viewport, metrics);
    let mut batch = RectangleBatch::new(200, 200);
    build_padding_rectangles(
        &mut batch,
        &scene,
        metrics,
        viewport,
        viewport,
        PaddingColor::Extend,
        (None, 0.0),
    );
    for (row, y) in [
        (0, viewport.top + 1.0),
        (0, grid.top + 1.0),
        (1, grid.bottom() - 1.0),
        (1, viewport.bottom() - 1.0),
    ] {
        for (col, x) in [
            (0, viewport.left + 1.0),
            (0, grid.left + 1.0),
            (1, grid.left + metrics.width + 1.0),
            (2, grid.right() - 1.0),
            (2, viewport.right() - 1.0),
        ] {
            if grid.contains(x, y) {
                continue;
            }
            assert_eq!(
                padding_pixel(&batch, x, y),
                Some(scene.content[row].cells[col].style.background),
                "padding at {x},{y}"
            );
        }
    }
    assert_eq!(padding_pixel(&batch, grid.left + 1.0, grid.top + 1.0), None);
    assert_eq!(padding_pixel(&batch, viewport.left - 1.0, grid.top), None);
    assert_eq!(
        padding_pixel(&batch, viewport.right() + 1.0, grid.top),
        None
    );
}

#[test]
fn padding_color_declines_only_primary_vertical_edges() {
    let metrics = CellMetrics::for_scale(1.0);
    let viewport = SceneRect {
        left: 10.0,
        top: 10.0,
        width: 100.0,
        height: 100.0,
    };
    for reason in [
        "default", "matching", "\u{e0b0}", "\u{e0c8}", "\u{e0ca}", "\u{e0cc}", "\u{e0d2}",
        "\u{e0d4}", "\u{e0c9}", "\u{e0cb}", "\u{e0d3}", "█",
    ] {
        for screen in [Screen::Primary, Screen::Alternate] {
            for mode in [
                PaddingColor::Extend,
                PaddingColor::ExtendAlways,
                PaddingColor::Background,
            ] {
                let mut scene = padding_scene();
                scene.screen = screen;
                let cell = &mut scene.content[0].cells[1];
                match reason {
                    "default" => {
                        cell.style.background = scene.background;
                        cell.style.background_is_default = true;
                    }
                    "matching" => cell.style.background = scene.background,
                    text => cell.text = text.into(),
                }
                let mut batch = RectangleBatch::new(200, 200);
                build_padding_rectangles(
                    &mut batch,
                    &scene,
                    metrics,
                    viewport,
                    viewport,
                    mode,
                    (None, 0.0),
                );
                let declined = mode == PaddingColor::Extend
                    && screen == Screen::Primary
                    && !matches!(reason, "\u{e0c9}" | "\u{e0cb}" | "\u{e0d3}" | "█");
                let painted = mode != PaddingColor::Background;
                assert_eq!(
                    padding_pixel(&batch, 11.0, 11.0).is_some(),
                    painted && !declined,
                    "{reason}, {screen:?}, {mode:?}"
                );
                assert_eq!(
                    padding_pixel(&batch, 11.0, 109.0).is_some(),
                    painted,
                    "bottom is independent"
                );
                assert_eq!(
                    padding_pixel(&batch, 11.0, 30.0).is_some(),
                    painted,
                    "sides always extend"
                );
            }
        }
    }
    let mut scene = padding_scene();
    for cell in scene.content.iter_mut().flat_map(|row| &mut row.cells) {
        cell.style = plain_style();
    }
    for mode in [
        PaddingColor::Extend,
        PaddingColor::ExtendAlways,
        PaddingColor::Background,
    ] {
        let mut batch = RectangleBatch::new(200, 200);
        build_padding_rectangles(
            &mut batch,
            &scene,
            metrics,
            viewport,
            viewport,
            mode,
            (None, 0.0),
        );
        assert!(
            batch.bytes.is_empty(),
            "default background retains the backdrop's opacity"
        );
    }
}

#[test]
fn lone_pane_header_keeps_the_shared_fill_through_its_raised_cap() {
    let metrics = CellMetrics::for_scale(1.0);
    let (workspace, _) = retained_frame_text_clip(PhysicalSize::new(1280, 800));
    let scene = padding_scene();
    let fill = workspace.card_fill(workspace.chrome, metrics, 2.0);
    let outline = &crate::contour::pane_outlines(
        &workspace,
        &workspace.panes,
        workspace.terminal,
        fill,
        1.0,
        metrics,
        2.0,
    )[0];
    let row = workspace.panes[0].rect;
    let top = row.top - crate::contour::title_tab_rise(metrics);
    let notch = PaneTitleTab {
        card: CardFill {
            bounds: outline.bounds,
            radius: outline.radius,
        },
        tab: FrameTitleTab {
            heading: PanelHeading::Notch,
            top,
            start: row.left + metrics.width * 8.0,
            left_radius: outline.bounds.top - top,
            row,
            return_run: (outline.bounds.top - top) * 1.5,
            action: None,
            title: FrameTitle {
                label: "p1".into(),
                width: metrics.width * 2.0,
            },
        },
    };
    let cap = notch
        .bands(0.0)
        .into_iter()
        .find(|band| band.top == top + 3.0)
        .unwrap();
    let mut backdrop = RectangleBatch::new(1280, 800);
    push_card_backdrop(
        &mut backdrop,
        SceneRect {
            left: 0.0,
            top: 0.0,
            width: 1280.0,
            height: 800.0,
        },
        &[(Some(fill), scene.background)],
        1.0,
    );
    let mut padding = RectangleBatch::new(1280, 800);
    build_workspace_padding(
        &mut padding,
        &workspace,
        Some(&scene),
        &[],
        metrics,
        PaddingColor::Extend,
        true,
        2.0,
        (None, 0.0),
    );
    for (x, y) in [
        (cap.left + cap.width / 2.0, cap.top + 0.5),
        (row.left + row.width / 2.0, row.top + row.height / 2.0),
        (row.right() - metrics.padding, row.top + row.height / 2.0),
    ] {
        assert!(y < workspace.terminal.top);
        assert_eq!(padding_pixel(&padding, x, y), None);
        assert_eq!(padding_pixel(&backdrop, x, y), Some(scene.background));
    }
    let grid = scene_grid(&scene, workspace.terminal, metrics);
    let x = grid.left + metrics.width + 1.0;
    assert_eq!(
        padding_pixel(&padding, x, workspace.terminal.top - 0.5),
        None,
    );
    assert_eq!(
        padding_pixel(&padding, x, workspace.terminal.top + 0.5),
        Some(scene.content[0].cells[1].style.background),
        "top terminal padding still extends immediately below the header",
    );
}
