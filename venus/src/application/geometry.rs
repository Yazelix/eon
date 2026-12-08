//! Native window and terminal grid sizing: the initial window, each terminal's Orbit
//! surface, and whether another workspace column fits.

use crate::Result;
use crate::{
    CellMetrics, EonBar, SceneRect, ShortcutHintsScene, WorkspaceScene, workspace_column_width,
};
use eon_workspace_protocol::v53::MAX_COLUMNS;
use orbit_protocol::{MAX_CELLS, session::SurfaceSize};
use winit::dpi::PhysicalSize;

/// Narrowest terminal grid a new workspace column may leave.
pub(super) const MIN_COLUMN_CELLS: u16 = 40;

pub(super) fn terminal_screen(
    workspace: Option<&WorkspaceScene>,
    fallback: PhysicalSize<u32>,
) -> PhysicalSize<u32> {
    workspace.map_or(fallback, |workspace| rect_screen(workspace.terminal))
}

pub(super) fn rect_screen(rect: SceneRect) -> PhysicalSize<u32> {
    rect.screen_size()
}

pub(super) fn initial_window_size(
    columns: Option<u16>,
    rows: Option<u16>,
    metrics: CellMetrics,
    scale: f64,
    snapshot: Option<&eon_workspace_protocol::v53::Snapshot>,
) -> Result<PhysicalSize<u32>> {
    let (horizontal, vertical) = snapshot.map_or((0.0, 0.0), |snapshot| {
        WorkspaceScene::initial_overhead(snapshot, metrics)
    });
    let mut size = PhysicalSize::new(
        columns.map_or((960.0 * scale).round() as u32, |columns| {
            (f32::from(columns) * metrics.width + metrics.padding * 2.0 + horizontal).ceil() as u32
        }),
        rows.map_or((600.0 * scale).round() as u32, |rows| {
            (f32::from(rows) * metrics.height + metrics.padding * 2.0 + vertical).ceil() as u32
        }),
    );
    let limit = rune::wgpu::Limits::default().max_texture_dimension_2d;
    // Wayland sizes content in whole logical points. A fractional round trip can
    // cross a column remainder or sidebar boundary even when it grows by one pixel.
    let reachable = |width: u32| {
        let logical = (f64::from(width) / scale) as f32;
        (f64::from(logical.round()) * scale).round() as u32 == width
    };
    let split_width = columns.zip(snapshot).and_then(|(columns, snapshot)| {
        let split = WorkspaceScene::startup_split(snapshot)?;
        let cell = metrics.width.round() as u32;
        let padding = (metrics.padding.round() as u32).saturating_mul(2);
        let start = u32::from(columns)
            .saturating_mul(cell)
            .saturating_add(padding);
        let mut first = None;
        let exact = (start..=limit).find(|&width| {
            let terminal = WorkspaceScene::startup_column_width(
                width as f32,
                snapshot.sidebar,
                split,
                metrics,
            );
            if terminal.saturating_sub(padding) / cell != u32::from(columns) {
                return false;
            }
            first.get_or_insert(width);
            reachable(width)
        });
        let exact = exact.or(first);
        let widest = (1..=limit)
            .rev()
            .find(|&width| reachable(width))
            .unwrap_or(limit);
        // A split past the surface opens at its widest reachable width while one pane beside the
        // same sidebar, which hides on narrow windows, holds the request at any reachable width.
        let fits = |width: u32| {
            let one = WorkspaceScene::startup_column_width(
                width as f32,
                snapshot.sidebar,
                (1, 0),
                metrics,
            );
            reachable(width) && one.saturating_sub(padding) / cell >= u32::from(columns)
        };
        let clamped = exact.is_none() && (start..=limit).any(fits);
        Some((exact.unwrap_or(widest), clamped))
    });
    let clamped = split_width.is_some_and(|(_, clamped)| clamped);
    size.width = split_width.map_or(size.width, |(width, _)| width);
    // Grid admission depends on header heights, not tab text fitting.
    let measure = |size: PhysicalSize<u32>| {
        let workspace = snapshot.map(|snapshot| {
            WorkspaceScene::from_snapshot_with_bar(
                snapshot,
                EonBar::default(),
                size,
                metrics,
                0.0,
                0.0,
                |_, _| (String::new(), 0.0),
                Some(ShortcutHintsScene::new(
                    Vec::new(),
                    size,
                    metrics,
                    None,
                    None,
                    |_| 0.0,
                )),
            )
        });
        workspace
            .as_ref()
            .filter(|workspace| workspace.panes.is_empty() && workspace.popup_label().is_none())
            .map_or_else(
                || terminal_screen(workspace.as_ref(), size),
                |workspace| {
                    // Admit space for later work without creating or attaching a placeholder.
                    PhysicalSize::new(
                        workspace.pane_viewport.width as u32,
                        workspace.pane_viewport.height as u32,
                    )
                },
            )
    };
    let mut terminal = measure(size);
    // Card gaps yield on tiny windows, so the overhead estimate can miss a tiny requested grid;
    // the window then grows or shrinks by each axis's shortfall until the layout gives the grid.
    for _ in 0..8 {
        let actual = surface_size(terminal, metrics);
        let shortfall = |cells: Option<u16>, actual: Option<u16>, cell: f32, pixels: u32| {
            cells
                .filter(|cells| Some(*cells) != actual)
                .map_or(0, |cells| {
                    (f32::from(cells) * cell + metrics.padding * 2.0).ceil() as i64
                        - i64::from(pixels)
                })
        };
        let width = shortfall(
            columns.filter(|_| split_width.is_none()),
            actual.map(|actual| actual.cols),
            metrics.width,
            terminal.width,
        );
        let height = shortfall(
            rows,
            actual.map(|actual| actual.rows),
            metrics.height,
            terminal.height,
        );
        if width == 0 && height == 0 {
            break;
        }
        size = PhysicalSize::new(
            (i64::from(size.width) + width).max(1) as u32,
            (i64::from(size.height) + height).max(1) as u32,
        );
        terminal = measure(size);
    }
    let admitted = surface_size(terminal, metrics);
    if size.width > limit
        || size.height > limit
        || admitted.is_none_or(|actual| {
            columns.is_some_and(|columns| {
                columns != actual.cols && !(clamped && actual.cols < columns)
            }) || rows.is_some_and(|rows| rows != actual.rows)
                || ((terminal.width as f32 - metrics.padding * 2.0) / metrics.width)
                    .floor()
                    .max(columns.map_or(0.0, f32::from))
                    * ((terminal.height as f32 - metrics.padding * 2.0) / metrics.height).floor()
                    > MAX_CELLS as f32
        })
    {
        return Err(
            "initial terminal dimensions exceed the native surface or Orbit grid limits".into(),
        );
    }
    Ok(size)
}

/// Whether a column request beside `columns` existing columns may reach Eon. A
/// tab without columns gets a pane and a full tab gets Eon's capacity refusal;
/// otherwise one more column must leave each `MIN_COLUMN_CELLS` terminal
/// columns wide within the `content` area the cards share.
pub(super) fn admits_column(
    content: PhysicalSize<u32>,
    columns: usize,
    metrics: CellMetrics,
) -> bool {
    if columns == 0 || columns >= MAX_COLUMNS {
        return true;
    }
    let width = workspace_column_width(content.width as f32, columns + 1, metrics);
    surface_size(PhysicalSize::new(width as u32, content.height), metrics)
        .is_some_and(|size| size.cols >= MIN_COLUMN_CELLS)
}

pub(super) fn surface_size(screen: PhysicalSize<u32>, metrics: CellMetrics) -> Option<SurfaceSize> {
    metrics.surface_size(screen)
}

#[cfg(test)]
mod tests {
    use super::super::tests::show_test_popup;
    use super::super::*;
    use super::*;
    use eon_workspace_protocol::v53::{Column, Pane, Sidebar, Snapshot, Tab};

    fn startup_snapshot() -> Snapshot {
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
            entries: Vec::new(),
            tabs: vec![Tab {
                inert: false,
                pending: false,
                selected_popup: None,
                popups: Vec::new(),
                id: "t1".into(),
                directory: b"/tmp".to_vec(),
                selected_pane: Some("p1".into()),
                columns: vec![eon_workspace_protocol::v53::Column {
                    panes: (1..=3)
                        .map(|i| Pane {
                            stopped_reason: None,
                            label: format!("p{i}"),
                            pinned_name: None,
                            tag: None,
                            id: format!("p{i}"),
                            session: format!("s{i}"),
                            endpoint: format!("/tmp/{i}.sock").into_bytes(),
                            live: true,
                            attention: None,
                        })
                        .collect(),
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
            sidebar: eon_workspace_protocol::v53::Sidebar::Open,
            attention_queue: Vec::new(),
        }
    }

    fn startup_scene(
        snapshot: &Snapshot,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
    ) -> WorkspaceScene {
        WorkspaceScene::from_snapshot_with_bar(
            snapshot,
            EonBar::default(),
            size,
            metrics,
            0.0,
            0.0,
            |_, _| (String::new(), 0.0),
            Some(ShortcutHintsScene::new(
                Vec::new(),
                size,
                metrics,
                None,
                None,
                |_| 0.0,
            )),
        )
    }

    #[test]
    fn initial_split_grid_matches_the_selected_scene_column() {
        let mut failures = Vec::new();
        for (count, sidebar, scale, font, selected, target, cols, visible) in [
            (2, Sidebar::Closed, 1.0, 16.0, 0, 100, Some(100), false),
            (2, Sidebar::Open, 1.0, 16.0, 0, 100, Some(100), true),
            (3, Sidebar::Closed, 1.0, 16.0, 0, 100, Some(100), false),
            (3, Sidebar::Open, 1.0, 16.0, 0, 100, Some(100), true),
            (3, Sidebar::Open, 2.0, 16.0, 1, 100, Some(100), true),
            (3, Sidebar::Open, 1.25, 16.0, 2, 29, Some(29), false),
            (2, Sidebar::Closed, 1.75, 16.0, 0, 27, Some(27), false),
            (2, Sidebar::Closed, 1.0, 16.0, 0, 1, Some(1), false),
            (2, Sidebar::Closed, 1.0, 16.0, 0, 500, Some(406), false),
            (3, Sidebar::Closed, 1.25, 16.0, 0, 250, Some(206), false),
            (2, Sidebar::Closed, 1.0, 16.0, 0, 800, Some(406), false),
            (2, Sidebar::Open, 1.0, 16.0, 0, 800, None, true),
            (2, Sidebar::Open, 2.0, 60.0, 0, 90, Some(39), true),
            (2, Sidebar::Closed, 1.0, 16.0, 0, 900, None, false),
            (2, Sidebar::Closed, 1.0, 16.0, 0, u16::MAX, None, false),
        ] {
            let mut snapshot = startup_snapshot();
            snapshot.sidebar = sidebar;
            let tab = &mut snapshot.tabs[0];
            tab.columns = tab
                .columns
                .remove(0)
                .panes
                .into_iter()
                .take(count)
                .map(|pane| Column {
                    expanded: pane.id.clone(),
                    panes: vec![pane],
                })
                .collect();
            tab.selected_pane = Some(tab.columns[selected].expanded.clone());
            // A family-less terminal font scales the default cell with its size.
            let mut metrics = CellMetrics::for_scale(scale);
            (metrics.width, metrics.height) =
                (metrics.width * font / 16.0, metrics.height * font / 16.0);
            let actual =
                initial_window_size(Some(target), Some(30), metrics, scale, Some(&snapshot)).map(
                    |mut size| {
                        // 8192 px at 1.25 is 6553.6 logical points, which round to 8193 px.
                        let trip = (size.to_logical::<f64>(scale).width.round() * scale).round();
                        let clamp = target != 250 || (size.width, trip) == (8191, 8191.0);
                        assert!(trip <= 8192.0 && clamp, "{size:?} at {scale}");
                        size.width = size
                            .to_logical::<f32>(scale)
                            .cast::<u32>()
                            .to_physical::<u32>(scale)
                            .width;
                        let scene = startup_scene(&snapshot, size, metrics);
                        let grid = surface_size(terminal_screen(Some(&scene), size), metrics);
                        (
                            grid.map(|grid| (grid.cols, grid.rows)),
                            scene.sidebar().is_some(),
                        )
                    },
                );
            if cols != Some(target) {
                // Orbit's cell limit applies to the requested grid, however narrow the split.
                let cells =
                    initial_window_size(Some(450), Some(230), metrics, scale, Some(&snapshot));
                snapshot.tabs[0].columns.truncate(1);
                let one =
                    initial_window_size(Some(target), Some(30), metrics, scale, Some(&snapshot));
                // A split clamps exactly when one pane with its sidebar admits the request.
                assert!(cells.is_err() && one.is_ok() == cols.is_some(), "{target}");
            }
            if actual.as_ref().ok() != cols.map(|cols| (Some((cols, 30)), visible)).as_ref() {
                failures.push(format!(
                    "{count} x {target}, {sidebar:?}, scale {scale}, slot {selected}: {actual:?}"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn initial_grid_includes_workspace_chrome_at_each_scale() {
        let mut snapshot = startup_snapshot();
        for (popup, pane_count) in [(false, 1), (false, 3), (true, 3)] {
            let mut snapshot = snapshot.clone();
            snapshot.tabs[0].columns[0].panes.truncate(pane_count);
            if popup {
                show_test_popup(&mut snapshot);
            }
            for scale in [1.0, 1.25, 1.3, 1.5, 2.0] {
                let metrics = CellMetrics::for_scale(scale);
                for snapshot in [None, Some(&snapshot)] {
                    let size =
                        initial_window_size(Some(100), Some(30), metrics, scale, snapshot).unwrap();
                    let workspace = snapshot.map(|s| startup_scene(s, size, metrics));
                    let actual =
                        surface_size(terminal_screen(workspace.as_ref(), size), metrics).unwrap();
                    assert_eq!((actual.cols, actual.rows), (100, 30));
                    let size =
                        initial_window_size(None, Some(30), metrics, scale, snapshot).unwrap();
                    assert_eq!(size.width, (960.0 * scale).round() as u32);
                }
            }
        }
        // Card gaps yield on tiny windows; the window still gives a tiny requested grid, here for
        // a popup over two columns.
        show_test_popup(&mut snapshot);
        snapshot.tabs[0]
            .columns
            .push(eon_workspace_protocol::v53::Column {
                panes: vec![Pane {
                    stopped_reason: None,
                    label: "p4".into(),
                    pinned_name: None,
                    tag: None,
                    id: "p4".into(),
                    session: "s4".into(),
                    endpoint: b"/tmp/4.sock".to_vec(),
                    live: true,
                    attention: None,
                }],
                expanded: "p4".into(),
            });
        for (columns, rows) in [(1, 1), (1, 30), (100, 1)] {
            for scale in [1.0, 1.25, 2.0] {
                assert!(
                    initial_window_size(
                        Some(columns),
                        Some(rows),
                        CellMetrics::for_scale(scale),
                        scale,
                        Some(&snapshot)
                    )
                    .is_ok(),
                    "{columns}x{rows} at {scale}"
                );
            }
        }
        let metrics = CellMetrics::for_scale(1.0);
        snapshot.tabs[0].columns.clear();
        snapshot.tabs[0].selected_pane = None;
        snapshot.tabs[0].selected_popup = None;
        assert!(initial_window_size(Some(100), Some(30), metrics, 1.0, Some(&snapshot)).is_ok());
        assert!(initial_window_size(Some(u16::MAX), Some(30), metrics, 1.0, None).is_err());
        assert!(initial_window_size(Some(500), Some(300), metrics, 1.0, None).is_err());
    }

    #[test]
    fn surface_measurements_match_orbit_invariants() {
        let metrics = CellMetrics::for_scale(1.0);
        let size = surface_size(PhysicalSize::new(960, 600), metrics).unwrap();
        assert_eq!((size.cols, size.rows), (93, 32));
        assert!(
            orbit_protocol::session::encode_client_message(&ClientMessage::Resize(size)).is_ok()
        );
        for screen in [PhysicalSize::new(929, 976), PhysicalSize::new(4096, 4096)] {
            let size = surface_size(screen, metrics).unwrap();
            assert_eq!(
                size.padding_left + u32::from(size.cols) * size.cell_width + size.padding_right,
                screen.width
            );
            assert_eq!(
                size.padding_top + u32::from(size.rows) * size.cell_height + size.padding_bottom,
                screen.height
            );
        }
        assert!(surface_size(PhysicalSize::new(1, 1), metrics).is_none());
        assert!(surface_size(PhysicalSize::new(25, 600), metrics).is_none());
        assert!(surface_size(PhysicalSize::new(960, 25), metrics).is_none());
        assert!(surface_size(PhysicalSize::new(u32::from(u16::MAX) + 1, 600), metrics).is_none());
    }

    #[test]
    fn each_column_keeps_forty_terminal_columns() {
        let metrics = CellMetrics::for_scale(1.0);
        let column = u32::from(MIN_COLUMN_CELLS) * metrics.width.round() as u32
            + 2 * metrics.padding.round() as u32;
        // The card gap at default typography.
        let gap = 8;
        for existing in 1..MAX_COLUMNS {
            let count = existing as u32 + 1;
            // Cards keep one gap beside and between them.
            let window = column * count + gap * (count + 1);
            assert!(admits_column(
                PhysicalSize::new(window, 600),
                existing,
                metrics
            ));
            assert!(!admits_column(
                PhysicalSize::new(window - 1, 600),
                existing,
                metrics
            ));
        }
        // An empty tab gets a pane and a full tab gets Eon's capacity refusal.
        let narrow = PhysicalSize::new(column - 1, 600);
        assert!(admits_column(narrow, 0, metrics));
        assert!(admits_column(narrow, MAX_COLUMNS, metrics));
    }
}
