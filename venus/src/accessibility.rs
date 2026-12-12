use crate::{
    CellMetrics, DialogKind, DialogScene, HeadingAction, Hyperlink, MAX_LINK_BYTES,
    PaneHeaderAction, Scene, SceneRect, WindowMenuAction, WorkspaceFocus, WorkspaceHeaderControl,
    WorkspaceScene,
    scene::{
        AccessiblePosition, AccessibleRow, AccessibleSelection, AccessibleText,
        QuotaWindowIdentity, SIDEBAR_EMPTY, WorkspaceQuota,
    },
};
use accesskit::{
    Action, Node, NodeId, Orientation, Rect, Role, TextDirection, TextPosition, TextSelection,
    TreeId, TreeInfo, TreeUpdate,
};
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};
use winit::dpi::PhysicalSize;
#[cfg(test)]
use {
    accesskit::{ActivationHandler, Live},
    accesskit_consumer::{NodeRef, TreeChangeHandler},
    std::sync::{Arc, Mutex, MutexGuard},
};

use rune::El;

const WINDOW: NodeId = NodeId(0);
const CONTENT: NodeId = NodeId(1);
const STATUS: NodeId = NodeId(2);
const TAB_LIST: NodeId = NodeId(3);
const PANE_PANEL: NodeId = NodeId(4);
const DIALOG: NodeId = NodeId(5);
const NEW_TAB: NodeId = NodeId(6);
const SHORTCUTS: NodeId = NodeId(7);
const CLOSE_TAB: NodeId = NodeId(8);
const QUOTA: NodeId = NodeId(9);
const SCROLLBACK: NodeId = NodeId(10);
const HINTS: NodeId = NodeId(11);
const VERSION: NodeId = NodeId(12);
const CLAUDE_FIVE_HOUR_QUOTA: NodeId = NodeId(13);
const CLOCK: NodeId = NodeId(14);
const CPU: NodeId = NodeId(15);
const RAM: NodeId = NodeId(16);
const CLAUDE_SEVEN_DAY_QUOTA: NodeId = NodeId(17);
const SIDEBAR: NodeId = NodeId(18);
const SIDEBAR_EMPTY_STATE: NodeId = NodeId(19);
const WORKSPACE_LABEL: NodeId = NodeId(20);
const DISK: NodeId = NodeId(21);
const GPU: NodeId = NodeId(71);
const INPUT_LOCK: NodeId = NodeId(72);
const HINT_PIECES: NodeId = NodeId(22);
const WINDOW_MENU: NodeId = NodeId(64);
const POPUP_HIDE: NodeId = NodeId(65);
const SIDEBAR_HIDE: NodeId = NodeId(66);
/// One Close button per Stack tab, by its column's position: 67 to 70 for EONW's four columns.
/// Hint groups count up from 23 and stay below the window menu's 64.
const STACK_CLOSE_START: u64 = 67;
/// One label per shortcut hints keycap; at most one group per set of modifiers.
const HINT_GROUP_START: u64 = 23;
// Scene rows are u16, so this range cannot collide with fixed or text-run nodes.
const WORKSPACE_NODE_START: u64 = 1 << 32;
// Two IDs per u32 duration fit below links; workspace allocation stops before this range.
const CODEX_QUOTA_NODE_START: u64 = 1 << 40;
// Past every Codex ID and below links.
const CLAUDE_SCOPED_QUOTA_NODE_START: u64 = CODEX_QUOTA_NODE_START + (1 << 34);
// Six positional Google windows, past Claude and below links.
const GOOGLE_QUOTA_NODE_START: u64 = CLAUDE_SCOPED_QUOTA_NODE_START + (1 << 8);
const LINK_NODE_START: u64 = 1 << 48;
const DIALOG_NODE_START: u64 = 1 << 56;
const DIALOG_GROUP_STRIDE: u64 = 1 << 8;

#[derive(Clone, Debug)]
struct AccessibleLink {
    open: NodeId,
    copy: NodeId,
    link: Hyperlink<'static>,
    bounds: SceneRect,
}

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    title: String,
    content: AccessibleText,
    status: String,
    scrollback_label: Option<String>,
    scrollback_rect: Option<SceneRect>,
    size: PhysicalSize<u32>,
    metrics: CellMetrics,
    columns: Option<u16>,
    workspace: Option<WorkspaceScene>,
    dialog: Option<DialogScene>,
    workspace_focus: Option<WorkspaceFocus>,
    tab_ids: HashMap<String, NodeId>,
    pane_ids: HashMap<String, NodeId>,
    pane_action_ids: [HashMap<String, NodeId>; 2],
    /// Agent sidebar headings by tab id and rows by target; EONW identities never collide.
    sidebar_ids: HashMap<String, NodeId>,
    inbox_ids: HashMap<(String, String), NodeId>,
    menu_ids: HashMap<WindowMenuAction, NodeId>,
    next_workspace_id: u64,
    links: Vec<AccessibleLink>,
    link_epoch: Option<u64>,
    next_link_id: u64,
    /// Whether bare loopback hosts and ports are links (VEN-C5).
    detect_local_hosts: bool,
    rune: bool,
    rune_terminal: Option<(SceneRect, SceneRect)>,
}

impl Snapshot {
    fn new(size: PhysicalSize<u32>) -> Self {
        Self {
            title: "Venus".into(),
            content: AccessibleText::default(),
            status: "Connecting to Orbit".into(),
            scrollback_label: None,
            scrollback_rect: None,
            size,
            metrics: CellMetrics::for_scale(1.0),
            columns: None,
            workspace: None,
            dialog: None,
            workspace_focus: Some(WorkspaceFocus::Terminal),
            tab_ids: HashMap::new(),
            pane_ids: HashMap::new(),
            pane_action_ids: Default::default(),
            sidebar_ids: HashMap::new(),
            inbox_ids: HashMap::new(),
            menu_ids: HashMap::new(),
            next_workspace_id: WORKSPACE_NODE_START,
            links: Vec::new(),
            link_epoch: None,
            next_link_id: LINK_NODE_START,
            detect_local_hosts: true,
            rune: false,
            rune_terminal: None,
        }
    }

    fn set_dialog(&mut self, dialog: Option<&DialogScene>) {
        let rows = dialog.into_iter().flat_map(|view| &view.attention_rows);
        sync_ids(
            &mut self.inbox_ids,
            &mut self.next_workspace_id,
            rows.map(|row| (row.tab.clone(), row.target.clone())),
        );
        let menu = dialog.into_iter().flat_map(DialogScene::menu_rows);
        sync_ids(
            &mut self.menu_ids,
            &mut self.next_workspace_id,
            menu.filter_map(|row| row.menu_action.clone()),
        );
        self.dialog = dialog.cloned();
    }

    fn set_workspace(&mut self, workspace: Option<&WorkspaceScene>) {
        let next = &mut self.next_workspace_id;
        let sidebar = workspace.into_iter().flat_map(|scene| {
            scene
                .sidebar_rows()
                .iter()
                .map(|row| row.target.clone())
                .chain(
                    scene
                        .sidebar_headings
                        .iter()
                        .map(|heading| heading.tab.clone()),
                )
        });
        sync_ids(&mut self.sidebar_ids, next, sidebar);
        let tabs = workspace.into_iter().flat_map(|scene| &scene.tabs);
        sync_ids(&mut self.tab_ids, next, tabs.map(|tab| tab.id.clone()));
        if !self.rune {
            let panes = || {
                workspace
                    .into_iter()
                    .flat_map(WorkspaceScene::column_panes)
                    .flat_map(|(panes, _)| panes)
            };
            sync_ids(
                &mut self.pane_ids,
                next,
                panes().map(|pane| pane.id.clone()),
            );
            for action in PaneHeaderAction::ALL {
                let actions = panes().filter(|pane| {
                    workspace.is_some_and(|scene| scene.pane_action(&pane.id, action).is_some())
                });
                sync_ids(
                    &mut self.pane_action_ids[action.index()],
                    next,
                    actions.map(|pane| pane.id.clone()),
                );
            }
        }
        self.workspace = workspace.cloned();
    }

    fn set_links(&mut self, scene: Option<&Scene>, epoch: Option<u64>) {
        let epoch = scene.and(epoch);
        let mut kept = std::mem::take(&mut self.links);
        if self.link_epoch != epoch {
            kept.clear();
            self.link_epoch = epoch;
        }
        let Some(scene) = scene.filter(|_| epoch.is_some()) else {
            return;
        };
        let (terminal, visible) = if let Some((viewport, clip)) = self.rune_terminal {
            (viewport, Some(clip))
        } else {
            self.workspace.as_ref().map_or_else(
                || (window_rect(self.size), Some(window_rect(self.size))),
                |workspace| (workspace.terminal, workspace.visible_terminal()),
            )
        };
        // Both lists run in row order; a link over the same cells with the same URI keeps its
        // nodes across output revisions, and every other link retires (VEN-C5).
        let mut kept = kept.into_iter().peekable();
        self.links = visible.map_or_else(Vec::new, |visible| {
            scene
                .hyperlinks(self.detect_local_hosts)
                .filter_map(|link| {
                    let bounds = link.rect(terminal, self.metrics).intersection(visible)?;
                    let start = (link.row, link.column);
                    while kept
                        .next_if(|old| (old.link.row, old.link.column) < start)
                        .is_some()
                    {}
                    let (open, copy) = match kept.next_if(|old| old.link == link) {
                        Some(old) => (old.open, old.copy),
                        None => {
                            let open = NodeId(self.next_link_id);
                            self.next_link_id = self
                                .next_link_id
                                .checked_add(2)
                                .expect("AccessKit link node IDs exhausted");
                            (open, NodeId(open.0 + 1))
                        }
                    };
                    let link = Hyperlink {
                        row: link.row,
                        column: link.column,
                        columns: link.columns,
                        uri: link.uri.into_owned().into(),
                    };
                    Some(AccessibleLink {
                        open,
                        copy,
                        link,
                        bounds,
                    })
                })
                .collect()
        });
    }

    fn tree(&self) -> TreeUpdate {
        let terminal = self.columns.is_some();
        let scrollback = self
            .scrollback_label
            .as_deref()
            .zip(self.scrollback_rect)
            .filter(|_| terminal);
        let mut root = Node::new(Role::Window);
        root.set_label(self.title.as_str());
        root.set_bounds(Rect::new(
            0.0,
            0.0,
            self.size.width.into(),
            self.size.height.into(),
        ));
        if let Some(viewer) = &self.dialog {
            root.set_children(vec![DIALOG]);
            let metadata = viewer.accessibility();
            let mut dialog = Node::new(if metadata.alert {
                Role::AlertDialog
            } else {
                Role::Dialog
            });
            dialog.set_label(metadata.label);
            dialog.set_description(metadata.description);
            dialog.set_bounds(rect(viewer.bounds));
            dialog.set_modal();
            dialog.set_clips_children();
            let mut nodes = vec![(WINDOW, root)];
            let mut group_ids = Vec::with_capacity(viewer.groups.len());
            let mut focus = DIALOG;
            for (index, chip) in viewer.filters.iter().enumerate() {
                let id = NodeId(DIALOG_NODE_START + index as u64);
                let mut node = Node::new(Role::Button);
                node.set_label(format!("{}, {}", chip.filter.label(), chip.count));
                node.set_selected(chip.selected);
                self.control_bounds(&mut node, chip.rect, viewer.bounds);
                if chip.selected {
                    focus = id;
                }
                group_ids.push(id);
                nodes.push((id, node));
            }
            for row in &viewer.attention_rows {
                let id = self.inbox_ids[&(row.tab.clone(), row.target.clone())];
                let mut node = Node::new(Role::Button);
                node.set_label(row.accessible_label.as_str());
                self.row_bounds(&mut node, row.rect, viewer.content);
                if row.focused {
                    focus = id;
                }
                group_ids.push(id);
                nodes.push((id, node));
            }
            if let Some(empty) = viewer.empty {
                let id = NodeId(DIALOG_NODE_START + 4);
                let mut node = bounded(Role::Label, viewer.content);
                node.set_value(empty);
                group_ids.push(id);
                nodes.push((id, node));
            }
            for (group_index, group) in viewer.groups.iter().enumerate() {
                let group_id = NodeId(DIALOG_NODE_START + group_index as u64 * DIALOG_GROUP_STRIDE);
                let row_ids = group
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(index, row)| {
                        row.menu_action.as_ref().map_or_else(
                            || NodeId(group_id.0 + index as u64 + 1),
                            |action| self.menu_ids[action],
                        )
                    })
                    .collect::<Vec<_>>();
                // An untitled group's rows belong to the dialog itself.
                if group.title.is_empty() {
                    group_ids.extend(row_ids.iter().copied());
                } else {
                    group_ids.push(group_id);
                    let mut group_node = Node::new(Role::Group);
                    group_node.set_label(group.title.as_str());
                    if let Some(bounds) = group.heading.intersection(viewer.content) {
                        group_node.set_bounds(rect(bounds));
                    }
                    group_node.set_children(row_ids.clone());
                    nodes.push((group_id, group_node));
                }
                for (row, id) in group.rows.iter().zip(row_ids) {
                    let mut node = Node::new(if row.menu_action.is_some() {
                        Role::Button
                    } else {
                        Role::Label
                    });
                    let label = viewer.row_accessible_value(row);
                    if row.menu_action.is_some() {
                        node.set_label(label.as_str());
                        node.add_action(Action::Click);
                        node.add_action(Action::Focus);
                        if row.focused {
                            focus = id;
                        }
                    }
                    node.set_value(label);
                    if let Some(bounds) = row.rect.intersection(viewer.content) {
                        node.set_bounds(rect(bounds));
                    }
                    nodes.push((id, node));
                }
            }
            dialog.set_children(group_ids);
            nodes.push((DIALOG, dialog));
            return TreeUpdate {
                nodes,
                tree: Some(TreeInfo::new(WINDOW)),
                tree_id: TreeId::ROOT,
                focus,
            };
        }
        // Rune omits CONTENT without a terminal, so its status stays a separate alert.
        let status_alert = (terminal || self.rune) && !self.status.is_empty();
        let bar = self
            .workspace
            .as_ref()
            .map_or_else(Vec::new, |scene| self.bar_nodes(scene));
        let mut root_children = if let Some(workspace) = &self.workspace {
            let mut children = workspace
                .workspace_label
                .as_ref()
                .map(|_| WORKSPACE_LABEL)
                .into_iter()
                .chain([TAB_LIST, NEW_TAB])
                .collect::<Vec<_>>();
            if workspace.window_menu.is_some() {
                children.insert(0, WINDOW_MENU);
            }
            children.extend(bar.iter().map(|(id, _)| *id));
            children.push(CLOSE_TAB);
            if workspace.sidebar().is_some() {
                children.push(SIDEBAR);
            }
            if !self.rune || terminal {
                children.push(if self.rune { CONTENT } else { PANE_PANEL });
            }
            // The clock sits at the hints' left end.
            if workspace.clock.is_some() {
                children.push(CLOCK);
            }
            if workspace
                .hints
                .as_ref()
                .is_some_and(|hints| !hints.groups.is_empty() || !hints.pieces.is_empty())
            {
                children.push(HINTS);
            }
            // The version label sits at the hints' right end.
            if workspace.version.is_some() {
                children.push(VERSION);
            }
            if status_alert {
                children.push(STATUS);
            }
            children
        } else {
            let content = (!self.rune || terminal).then_some(CONTENT);
            content
                .into_iter()
                .chain(status_alert.then_some(STATUS))
                .collect()
        };
        if scrollback.is_some() {
            root_children.push(SCROLLBACK);
        }
        root.set_children(root_children);

        let mut content = Node::new(if terminal {
            Role::Terminal
        } else if self.status.is_empty() {
            Role::GenericContainer
        } else {
            Role::Alert
        });
        content.set_label(if terminal {
            self.title.as_str()
        } else if self.status.is_empty() {
            "Tab content"
        } else {
            "Venus status"
        });
        if terminal {
            content.set_read_only();
            if let Some(label) = &self.scrollback_label {
                content.set_description(format!(
                    "Scrollback: {label} above live output (committed display rows)"
                ));
            }
            content.set_children(
                (0..self.content.rows.len())
                    .map(text_run_id)
                    .chain(self.links.iter().flat_map(|link| [link.open, link.copy]))
                    .collect::<Vec<_>>(),
            );
            if let Some(selection) = self.content.selection {
                content.set_text_selection(text_selection(selection));
            }
        } else {
            content.set_value(self.status.as_str());
        }
        let terminal_layout = self
            .workspace
            .as_ref()
            .map_or_else(|| window_rect(self.size), |workspace| workspace.terminal);
        let visible_terminal = if self.rune {
            self.rune_terminal.map(|(_, clip)| clip)
        } else {
            self.workspace
                .as_ref()
                .map_or(Some(terminal_layout), WorkspaceScene::visible_terminal)
        };
        if terminal {
            content.set_clips_children();
        }
        if let Some(bounds) = visible_terminal {
            content.set_bounds(rect(bounds));
        }

        let mut nodes = vec![(WINDOW, root)];
        if !self.rune || terminal {
            nodes.push((CONTENT, content));
        }
        nodes.extend(bar);
        if let Some((label, pill)) = scrollback {
            let mut button = bounded(Role::Button, pill);
            button.set_label("Return to live output");
            button.set_description(format!("{label} above live output"));
            button.add_action(Action::Click);
            nodes.push((SCROLLBACK, button));
        }
        if let Some(workspace) = &self.workspace {
            if let Some(label) = &workspace.workspace_label {
                let mut node = bounded(Role::Label, label.rect);
                node.set_value(label.accessible_label.as_str());
                if let Some(tooltip) = &label.tooltip {
                    node.set_description(tooltip.as_str());
                }
                nodes.push((WORKSPACE_LABEL, node));
            }
            let mut tab_list = bounded(Role::TabList, workspace.tab_viewport);
            tab_list.set_label("Eon session tabs");
            tab_list.set_orientation(Orientation::Horizontal);
            tab_list.set_clips_children();
            tab_list.set_children(
                workspace
                    .tabs
                    .iter()
                    .map(|tab| self.tab_ids[tab.id.as_str()])
                    .collect::<Vec<_>>(),
            );
            nodes.push((TAB_LIST, tab_list));
            for tab in &workspace.tabs {
                let mut node = Node::new(Role::Tab);
                node.set_label(tab.accessible_label());
                node.set_selected(tab.selected);
                self.row_bounds(&mut node, tab.rect, workspace.tab_viewport);
                nodes.push((self.tab_ids[tab.id.as_str()], node));
            }
            for (id, label) in [(CLOCK, &workspace.clock), (VERSION, &workspace.version)] {
                if let Some(label) = label {
                    let mut node = bounded(Role::Label, label.rect);
                    if id == VERSION {
                        node.set_label(label.tooltip.as_str());
                    } else {
                        node.set_value(label.description.as_str());
                    }
                    nodes.push((id, node));
                }
            }
            for control in workspace.header_controls() {
                if control.rect.width <= 0.0 || control.kind == WorkspaceHeaderControl::Shortcuts {
                    continue;
                }
                let mut node = Node::new(Role::Button);
                node.set_label(control.label.as_str());
                if control.kind == WorkspaceHeaderControl::CloseTab
                    && let Some(tab) = workspace.tabs.iter().find(|tab| tab.selected)
                {
                    node.set_description(format!("Active tab {}", tab.id));
                }
                self.control_bounds(&mut node, control.rect, window_rect(self.size));
                nodes.push((control_node_id(control.kind), node));
            }
            if let Some(hints) = &workspace.hints
                && (!hints.groups.is_empty() || !hints.pieces.is_empty())
            {
                // Each keycap reads its group's chords whatever legend it shows.
                let mut children = Vec::new();
                for (index, group) in hints.groups.iter().enumerate() {
                    let id = NodeId(HINT_GROUP_START + index as u64);
                    let mut node = bounded(Role::Label, group.rect);
                    node.set_label(format!("{} shortcuts", group.name));
                    node.set_value(group.accessible_label.as_str());
                    nodes.push((id, node));
                    children.push(id);
                }
                if let (Some(first), Some(last)) = (hints.pieces.first(), hints.pieces.last()) {
                    let mut node = Node::new(Role::Label);
                    node.set_label("Other shortcuts");
                    node.set_value(
                        hints
                            .pieces
                            .iter()
                            .map(|hint| hint.accessible_label.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    node.set_bounds(rect(SceneRect {
                        width: last.rect.right() - first.rect.left,
                        ..first.rect
                    }));
                    nodes.push((HINT_PIECES, node));
                    children.push(HINT_PIECES);
                }
                let mut node = bounded(Role::Group, hints.rect);
                node.set_label("Eon shortcut hints");
                node.set_children(children);
                nodes.push((HINTS, node));
            }

            if let Some(bounds) = workspace.sidebar() {
                let mut sidebar = bounded(Role::Complementary, bounds);
                sidebar.set_label("Agent sidebar");
                sidebar.set_clips_children();
                sidebar.set_scroll_y(f64::from(workspace.sidebar_scroll()));
                sidebar.set_scroll_y_min(0.0);
                sidebar.set_scroll_y_max(f64::from(workspace.sidebar_max_scroll()));
                // The Hide button, then each tab's heading and its rows, in visual order.
                let mut children = Vec::new();
                if !self.rune
                    && let Some(node) = heading_button(workspace, HeadingAction::HideSidebar)
                {
                    children.push(SIDEBAR_HIDE);
                    nodes.push((SIDEBAR_HIDE, node));
                }
                if workspace.sidebar_empty() {
                    children.push(SIDEBAR_EMPTY_STATE);
                    let mut empty = bounded(Role::Label, bounds);
                    empty.set_value(SIDEBAR_EMPTY);
                    nodes.push((SIDEBAR_EMPTY_STATE, empty));
                }
                for heading in &workspace.sidebar_headings {
                    let id = self.sidebar_ids[heading.tab.as_str()];
                    let mut node = Node::new(Role::Heading);
                    node.set_label(heading.label.as_str());
                    node.set_bounds(rect(
                        heading
                            .rect
                            .intersection(workspace.sidebar_list)
                            .unwrap_or_default(),
                    ));
                    children.push(id);
                    nodes.push((id, node));
                    for row in workspace
                        .sidebar_rows()
                        .iter()
                        .filter(|row| row.tab == heading.tab)
                    {
                        let id = self.sidebar_ids[row.target.as_str()];
                        let mut node = Node::new(Role::Button);
                        node.set_label(row.accessible_label.as_str());
                        let visible = row.rect.intersection(workspace.sidebar_list);
                        if !self.rune && visible.is_none() {
                            node.set_bounds(rect(SceneRect::default()));
                        }
                        self.row_actions(&mut node, visible, workspace.sidebar_list);
                        children.push(id);
                        nodes.push((id, node));
                    }
                }
                if !children.is_empty() {
                    sidebar.set_children(children);
                }
                nodes.push((SIDEBAR, sidebar));
            }

            if !self.rune {
                let mut panel = bounded(Role::TabPanel, workspace.pane_viewport);
                let zoomed = workspace
                    .zoomed_pane()
                    .map(|pane| format!("Zoomed pane {}", pane.label()));
                panel.set_label(
                    workspace
                        .popup_label()
                        .or(zoomed.as_deref())
                        .unwrap_or("Active tab panes"),
                );
                panel.set_orientation(Orientation::Vertical);
                panel.set_clips_children();
                let mut children = Vec::with_capacity(
                    workspace
                        .column_panes()
                        .map(|(panes, _)| panes.len())
                        .sum::<usize>()
                        + 2,
                );
                if let Some(node) = heading_button(workspace, HeadingAction::HidePopup) {
                    children.push(POPUP_HIDE);
                    nodes.push((POPUP_HIDE, node));
                }
                if workspace.panes.is_empty()
                    && (terminal || visible_terminal.is_some() || !self.status.is_empty())
                {
                    children.push(CONTENT);
                }
                // Columns come left to right here, so a position is the column's index whenever a
                // Stack's button shows: it shows only while every column is laid out.
                for (index, (panes, selected_column)) in workspace.column_panes().enumerate() {
                    let close = HeadingAction::CloseStack(index);
                    if let Some(node) = heading_button(workspace, close) {
                        children.push(heading_node_id(close));
                        nodes.push((heading_node_id(close), node));
                    }
                    for pane in panes {
                        children.push(self.pane_ids[pane.id.as_str()]);
                        for action in PaneHeaderAction::ALL {
                            if let Some(id) = self.pane_action_ids[action.index()].get(&pane.id) {
                                children.push(*id);
                            }
                        }
                        if pane.selected && selected_column {
                            children.push(CONTENT);
                        }
                    }
                }
                if !children.contains(&CONTENT) {
                    // AccessKit needs a parent for CONTENT even during popup attachment.
                    nodes.retain(|(id, _)| *id != CONTENT);
                }
                panel.set_children(children);
                for (pane, selected_column) in workspace
                    .column_panes()
                    .flat_map(|(panes, selected)| panes.iter().map(move |pane| (pane, selected)))
                {
                    let mut node = Node::new(Role::Button);
                    node.set_label(pane.label());
                    node.set_selected(pane.selected && selected_column);
                    node.set_expanded(pane.selected);
                    if let Some(bounds) = pane.rect.intersection(workspace.header_viewport) {
                        node.set_bounds(rect(bounds));
                    }
                    node.add_action(Action::Click);
                    node.add_action(Action::Focus);
                    nodes.push((self.pane_ids[pane.id.as_str()], node));
                    for action in PaneHeaderAction::ALL {
                        if let Some((bounds, enabled)) = workspace.pane_action(&pane.id, action) {
                            let mut button = Node::new(Role::Button);
                            button.set_label(
                                action.label(pane.label(), workspace.zoomed_pane().is_some()),
                            );
                            button.set_bounds(rect(bounds));
                            if enabled {
                                button.add_action(Action::Click);
                                button.add_action(Action::Focus);
                            } else {
                                button.set_disabled();
                            }
                            nodes.push((self.pane_action_ids[action.index()][&pane.id], button));
                        }
                    }
                }
                nodes.push((PANE_PANEL, panel));
            }
        }
        if let Some(columns) = self.columns {
            for (index, row) in self.content.rows.iter().enumerate() {
                let row_bounds = SceneRect {
                    left: terminal_layout.left + self.metrics.padding,
                    top: terminal_layout.top
                        + self.metrics.padding
                        + index as f32 * self.metrics.height,
                    width: f32::from(columns) * self.metrics.width,
                    height: self.metrics.height,
                };
                nodes.push((
                    text_run_id(index),
                    text_run(row, row_bounds, visible_terminal, self.metrics.width),
                ));
            }
        }
        for link in &self.links {
            let label = accessible_link_label(&link.link.uri);
            let mut open = bounded(Role::Link, link.bounds);
            open.set_label(label.as_str());
            open.add_action(Action::Click);
            nodes.push((link.open, open));

            // The locked AT-SPI adapter exposes Click but not CustomAction.
            let mut copy = Node::new(Role::Button);
            copy.set_label(format!("Copy {label}"));
            copy.add_action(Action::Click);
            nodes.push((link.copy, copy));
        }
        if status_alert {
            let mut status = Node::new(Role::Alert);
            status.set_label(self.status.as_str());
            status.set_live(accesskit::Live::Assertive);
            nodes.push((STATUS, status));
        }

        let focus = if let Some((focus, workspace)) =
            self.workspace_focus.zip(self.workspace.as_ref())
        {
            let selected_tab = workspace
                .tabs
                .iter()
                .find(|tab| tab.selected)
                .and_then(|tab| self.tab_ids.get(&tab.id).copied())
                .unwrap_or(CONTENT);
            let content = visible_terminal.map_or(selected_tab, |_| CONTENT);
            let heading_fallback = if self.rune { WINDOW } else { content };
            let selected_pane = || workspace.panes.iter().find(|pane| pane.selected);
            match focus {
                WorkspaceFocus::Terminal => content,
                WorkspaceFocus::PaneAction(action) => selected_pane()
                    .and_then(|pane| self.pane_action_ids[action.index()].get(&pane.id).copied())
                    .unwrap_or(heading_fallback),
                WorkspaceFocus::Panes => selected_pane()
                    .and_then(|pane| self.pane_ids.get(&pane.id).copied())
                    .unwrap_or(heading_fallback),
                WorkspaceFocus::Tabs => selected_tab,
                WorkspaceFocus::Header(control) => control_node_id(control),
                WorkspaceFocus::HeadingAction(action) => workspace
                    .heading_action(action)
                    .map_or(heading_fallback, |_| heading_node_id(action)),
                WorkspaceFocus::Sidebar => workspace
                    .sidebar_rows()
                    .iter()
                    .find(|row| row.focused)
                    .and_then(|row| self.sidebar_ids.get(&row.target).copied())
                    .unwrap_or(content),
            }
        } else {
            self.workspace_focus.map_or(WINDOW, |_| CONTENT)
        };
        TreeUpdate {
            focus: if self.rune && nodes.iter().all(|(id, _)| *id != focus) {
                WINDOW
            } else {
                focus
            },
            nodes,
            tree: Some(TreeInfo::new(WINDOW)),
            tree_id: TreeId::ROOT,
        }
    }

    fn bar_nodes(&self, workspace: &WorkspaceScene) -> Vec<(NodeId, Node)> {
        let mut nodes = Vec::new();
        for quota in &workspace.quotas {
            let mut node = bounded(Role::Label, quota.rect);
            node.set_value(quota.accessible_label.as_str());
            node.set_description(quota.description.as_str());
            nodes.push((quota.rect.left, quota_id(quota), node));
        }
        for (id, label) in [
            (CPU, &workspace.cpu),
            (RAM, &workspace.ram),
            (DISK, &workspace.disk),
            (GPU, &workspace.gpu),
        ] {
            if let Some(label) = label {
                let mut node = bounded(Role::Label, label.rect);
                node.set_value(label.description.as_str());
                nodes.push((label.rect.left, id, node));
            }
        }
        if let Some((bounds, chord)) = &workspace.input_lock {
            let mut node = bounded(Role::Label, *bounds);
            node.set_label("Input locked");
            node.set_description(format!("Press {chord} to unlock."));
            nodes.push((bounds.left, INPUT_LOCK, node));
        }
        if workspace.has_control(WorkspaceHeaderControl::Shortcuts) {
            let control = &workspace.controls[1];
            let mut node = Node::new(Role::Button);
            node.set_label(control.label.as_str());
            self.control_bounds(&mut node, control.rect, window_rect(self.size));
            nodes.push((control.rect.left, SHORTCUTS, node));
        }
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        nodes.into_iter().map(|(_, id, node)| (id, node)).collect()
    }

    fn set_scene_title(&mut self, scene: Option<&Scene>) {
        self.columns = scene.map(|scene| scene.columns);
        let title = scene.map_or("", |scene| &scene.title);
        self.title = if title.is_empty() { "Venus" } else { title }.into();
    }

    pub(crate) fn rune(detect_local_hosts: bool) -> Self {
        Self {
            rune: true,
            detect_local_hosts,
            ..Self::new(PhysicalSize::new(0, 0))
        }
    }

    #[expect(clippy::too_many_arguments, reason = "publish scene layers together")]
    pub(crate) fn rune_update(
        &mut self,
        workspace: Option<&WorkspaceScene>,
        dialog: Option<&DialogScene>,
        terminal: Option<(&Scene, SceneRect, SceneRect)>,
        link_epoch: Option<u64>,
        focus: Option<WorkspaceFocus>,
        scrollback: Option<(&str, Option<SceneRect>)>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
    ) -> TreeUpdate {
        self.size = size;
        self.metrics = metrics;
        self.workspace_focus = focus;
        // Rune publishes its status as a separate alert.
        self.status.clear();
        self.scrollback_label = scrollback.map(|(label, _)| label.into());
        self.scrollback_rect = scrollback.and_then(|(_, pill)| pill);
        self.set_workspace(workspace.filter(|_| dialog.is_none()));
        self.set_dialog(dialog);
        self.rune_terminal = terminal.map(|(_, viewport, clip)| (viewport, clip));
        let scene = terminal.map(|(scene, _, _)| scene);
        self.set_scene_title(scene);
        self.set_links(scene, link_epoch);
        self.tree()
    }

    pub(crate) fn rune_view(&self, tree: &TreeUpdate, scale: f32) -> El {
        let projection = Projection {
            nodes: tree.nodes.iter().map(|(id, node)| (*id, node)).collect(),
            snapshot: self,
            focus: tree.focus,
            scale,
        };
        rune::el()
            .w_full()
            .h_full()
            .absolute(0.0, 0.0)
            // Kept nodes take their new bounds at once; nothing here is drawn to animate.
            .instant_changes()
            .children(projection.children(projection.nodes[&WINDOW], [0.0; 2]))
    }

    pub(crate) fn rune_key(&self, id: NodeId) -> String {
        let selection = self
            .workspace
            .as_ref()
            .filter(|_| id == CLOSE_TAB)
            .and_then(|workspace| workspace.tabs.iter().find(|tab| tab.selected))
            .and_then(|tab| self.tab_ids.get(&tab.id));
        format!("{}:{}", id.0, selection.map_or(0, |id| id.0))
    }

    fn control_bounds(&self, node: &mut Node, bounds: SceneRect, clip: SceneRect) {
        if let Some(visible) = if self.rune {
            bounds.intersection(clip)
        } else {
            Some(bounds)
        } {
            self.row_actions(node, Some(visible), bounds);
        }
    }

    fn row_bounds(&self, node: &mut Node, bounds: SceneRect, viewport: SceneRect) {
        self.row_actions(node, bounds.intersection(viewport), viewport);
    }

    fn row_actions(&self, node: &mut Node, visible: Option<SceneRect>, viewport: SceneRect) {
        if let Some(bounds) = visible {
            node.set_bounds(rect(bounds));
        }
        if !self.rune || visible.is_some() {
            node.add_action(Action::Click);
        }
        if !self.rune || viewport.width > 0.0 && viewport.height > 0.0 {
            node.add_action(Action::Focus);
            if self.rune && visible.is_none() {
                // AT-SPI needs raw bounds for Component/GrabFocus.
                let [x, y] = [viewport.left, viewport.top].map(f64::from);
                node.set_bounds(Rect::new(x, y, x, y));
            }
        }
    }

    pub(crate) fn action_target(
        &self,
        target: NodeId,
        action: Action,
    ) -> Option<AccessibilityTarget> {
        if let Some(dialog) = &self.dialog {
            if matches!(action, Action::Click | Action::Focus)
                && let Some((target, _)) = self.menu_ids.iter().find(|(_, id)| **id == target)
            {
                return Some(AccessibilityTarget::WindowMenu {
                    action: target.clone(),
                    activate: action == Action::Click,
                });
            }
            if dialog.kind == DialogKind::AttentionInbox
                && matches!(action, Action::Click | Action::Focus)
            {
                if let Some(chip) = target
                    .0
                    .checked_sub(DIALOG_NODE_START)
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|index| dialog.filters.get(index))
                {
                    return Some(AccessibilityTarget::InboxFilter(chip.filter));
                }
                if let Some((key, _)) = self.inbox_ids.iter().find(|(_, id)| **id == target) {
                    return Some(AccessibilityTarget::InboxRow {
                        tab: key.0.clone(),
                        target: key.1.clone(),
                        activate: action == Action::Click,
                    });
                }
            }
            return None;
        }
        if target == SCROLLBACK && action == Action::Click {
            return self
                .scrollback_label
                .as_ref()
                .zip(self.scrollback_rect)
                .map(|_| AccessibilityTarget::ReturnToLive);
        }
        if let Some(link) = self
            .links
            .iter()
            .find(|link| link.open == target || link.copy == target)
        {
            if action != Action::Click {
                return None;
            }
            return Some(AccessibilityTarget::Link {
                row: link.link.row,
                column: link.link.column,
                copy: link.copy == target,
            });
        }
        if !matches!(action, Action::Click | Action::Focus) {
            return None;
        }
        let workspace = self.workspace.as_ref()?;
        if let Some(control) = header_control_for_node(target) {
            return workspace
                .has_control(control)
                .then_some(AccessibilityTarget::HeaderControl {
                    control,
                    activate: action == Action::Click,
                });
        }
        if target == CONTENT {
            return workspace
                .visible_terminal()
                .map(|_| AccessibilityTarget::Terminal);
        }
        if let Some((id, _)) = self.tab_ids.iter().find(|(_, node)| **node == target) {
            return Some(AccessibilityTarget::Tab(id.clone()));
        }
        if let Some(row) = self
            .sidebar_ids
            .iter()
            .find(|(_, node)| **node == target)
            .and_then(|(id, _)| workspace.sidebar_row(id))
        {
            return Some(AccessibilityTarget::SidebarRow {
                target: row.target.clone(),
                activate: action == Action::Click,
            });
        }
        for heading in workspace.heading_actions() {
            if target == heading_node_id(heading) {
                return workspace.heading_action(heading).map(|_| {
                    AccessibilityTarget::HeadingAction {
                        action: heading,
                        activate: action == Action::Click,
                    }
                });
            }
        }
        for header_action in PaneHeaderAction::ALL {
            if let Some((pane, _)) = self.pane_action_ids[header_action.index()]
                .iter()
                .find(|(_, node)| **node == target)
            {
                return workspace
                    .pane_action(pane, header_action)
                    .filter(|(_, enabled)| *enabled)
                    .map(|_| AccessibilityTarget::PaneAction {
                        pane: pane.clone(),
                        action: header_action,
                        activate: action == Action::Click,
                    });
            }
        }
        self.pane_ids
            .iter()
            .find(|(_, node)| **node == target)
            .map(|(id, _)| AccessibilityTarget::Pane(id.clone()))
    }
}

/// Direct activation callback that always returns the latest derived scene input.
#[cfg(test)]
pub struct Activation {
    snapshot: Arc<Mutex<Snapshot>>,
}

#[cfg(test)]
impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(lock(&self.snapshot).tree())
    }
}

/// Latest accessibility input derived from the accepted scene, shared only for activation.
#[cfg(test)]
pub struct Accessibility {
    snapshot: Arc<Mutex<Snapshot>>,
}

#[cfg(test)]
impl Accessibility {
    #[must_use]
    pub fn new(size: PhysicalSize<u32>, detect_local_hosts: bool) -> Self {
        Self {
            snapshot: Arc::new(Mutex::new(Snapshot {
                detect_local_hosts,
                ..Snapshot::new(size)
            })),
        }
    }

    /// The dialog the tree last described.
    #[must_use]
    pub fn activation(&self) -> Activation {
        Activation {
            snapshot: Arc::clone(&self.snapshot),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "publish one complete snapshot")]
    /// Update the snapshot for synchronous activation and publish to an active adapter.
    pub fn update(
        &self,
        scene: Option<&Scene>,
        workspace: Option<&WorkspaceScene>,
        dialog: Option<&DialogScene>,
        workspace_focus: Option<WorkspaceFocus>,
        status: &str,
        scrollback_label: Option<&str>,
        scrollback_rect: Option<SceneRect>,
        size: PhysicalSize<u32>,
        metrics: CellMetrics,
        link_generation: Option<u64>,
    ) {
        {
            let mut snapshot = lock(&self.snapshot);
            snapshot.size = size;
            snapshot.metrics = metrics;
            snapshot.status = status.to_owned();
            snapshot.scrollback_label = scrollback_label.map(str::to_owned);
            snapshot.scrollback_rect = scrollback_rect;
            snapshot.set_workspace(workspace);
            snapshot.set_dialog(dialog);
            snapshot.workspace_focus = workspace_focus;
            snapshot.set_scene_title(scene);
            snapshot.content =
                scene.map_or_else(AccessibleText::default, Scene::accessible_content);
            snapshot.set_links(scene, link_generation);
        }
    }

    #[must_use]
    pub fn action_target(&self, target: NodeId, action: Action) -> Option<AccessibilityTarget> {
        lock(&self.snapshot).action_target(target, action)
    }
}

fn accessible_link_label(uri: &str) -> String {
    if uri.len() > MAX_LINK_BYTES {
        format!("Link target exceeds {MAX_LINK_BYTES} bytes")
    } else {
        uri.escape_debug().to_string()
    }
}

fn heading_node_id(action: HeadingAction) -> NodeId {
    match action {
        HeadingAction::HidePopup => POPUP_HIDE,
        HeadingAction::HideSidebar => SIDEBAR_HIDE,
        HeadingAction::CloseStack(index) => NodeId(STACK_CLOSE_START + index as u64),
    }
}

/// The button node of a heading's action, while the scene shows it.
fn heading_button(workspace: &WorkspaceScene, action: HeadingAction) -> Option<Node> {
    let target = workspace.heading_action(action)?;
    let mut node = Node::new(Role::Button);
    node.set_label(workspace.heading_action_label(action));
    node.set_bounds(rect(target));
    node.add_action(Action::Click);
    node.add_action(Action::Focus);
    Some(node)
}

/// Accessible action routed back through Venus and Eon semantics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessibilityTarget {
    WindowMenu {
        action: WindowMenuAction,
        activate: bool,
    },
    InboxFilter(crate::AttentionFilter),
    InboxRow {
        tab: String,
        target: String,
        activate: bool,
    },
    Terminal,
    ReturnToLive,
    Tab(String),
    Pane(String),
    PaneAction {
        pane: String,
        action: PaneHeaderAction,
        activate: bool,
    },
    /// A popup or Agents heading's button; `activate` presses it, otherwise it takes focus.
    HeadingAction {
        action: HeadingAction,
        activate: bool,
    },
    /// An agent sidebar row by its target; `activate` jumps to it, otherwise it takes focus.
    SidebarRow {
        target: String,
        activate: bool,
    },
    HeaderControl {
        control: WorkspaceHeaderControl,
        activate: bool,
    },
    Link {
        row: u16,
        column: u16,
        copy: bool,
    },
}

fn control_node_id(control: WorkspaceHeaderControl) -> NodeId {
    match control {
        WorkspaceHeaderControl::WindowMenu => WINDOW_MENU,
        WorkspaceHeaderControl::NewTab => NEW_TAB,
        WorkspaceHeaderControl::Shortcuts => SHORTCUTS,
        WorkspaceHeaderControl::CloseTab => CLOSE_TAB,
    }
}

fn header_control_for_node(node: NodeId) -> Option<WorkspaceHeaderControl> {
    match node {
        WINDOW_MENU => Some(WorkspaceHeaderControl::WindowMenu),
        NEW_TAB => Some(WorkspaceHeaderControl::NewTab),
        SHORTCUTS => Some(WorkspaceHeaderControl::Shortcuts),
        CLOSE_TAB => Some(WorkspaceHeaderControl::CloseTab),
        _ => None,
    }
}

fn bounded(role: Role, bounds: SceneRect) -> Node {
    let mut node = Node::new(role);
    node.set_bounds(rect(bounds));
    node
}

fn window_rect(size: PhysicalSize<u32>) -> SceneRect {
    SceneRect {
        width: size.width as f32,
        height: size.height as f32,
        ..SceneRect::default()
    }
}

fn rect(rect: SceneRect) -> Rect {
    let [left, top, right, bottom] =
        [rect.left, rect.top, rect.right(), rect.bottom()].map(f64::from);
    Rect::new(left, top, right, bottom)
}

fn sync_ids<K: Eq + Hash>(
    ids: &mut HashMap<K, NodeId>,
    next: &mut u64,
    keys: impl Iterator<Item = K>,
) {
    let keys: Vec<_> = keys.collect();
    let present: HashSet<_> = keys.iter().collect();
    ids.retain(|key, _| present.contains(key));
    for key in keys {
        ids.entry(key).or_insert_with(|| next_workspace_id(next));
    }
}

fn next_workspace_id(next: &mut u64) -> NodeId {
    assert!(*next < CODEX_QUOTA_NODE_START, "node IDs exhausted");
    *next += 1;
    NodeId(*next - 1)
}

fn quota_id(quota: &WorkspaceQuota) -> NodeId {
    match quota.window {
        Some(QuotaWindowIdentity::Codex {
            duration,
            occurrence,
        }) => NodeId(CODEX_QUOTA_NODE_START + 2 * u64::from(duration) + u64::from(occurrence)),
        Some(QuotaWindowIdentity::Claude(10080)) => CLAUDE_SEVEN_DAY_QUOTA,
        Some(QuotaWindowIdentity::Claude(_)) => CLAUDE_FIVE_HOUR_QUOTA,
        Some(QuotaWindowIdentity::ClaudeScoped(index)) => {
            NodeId(CLAUDE_SCOPED_QUOTA_NODE_START + u64::from(index))
        }
        Some(QuotaWindowIdentity::Google(index)) => {
            NodeId(GOOGLE_QUOTA_NODE_START + u64::from(index))
        }
        None => QUOTA,
    }
}

fn text_run_id(index: usize) -> NodeId {
    NodeId(10_000 + index as u64)
}

fn text_position(position: AccessiblePosition) -> TextPosition {
    TextPosition {
        node: text_run_id(position.row),
        character_index: position.character_index,
    }
}

fn text_selection(selection: AccessibleSelection) -> TextSelection {
    TextSelection {
        anchor: text_position(selection.anchor),
        focus: text_position(selection.focus),
    }
}

fn text_run(
    row: &AccessibleRow,
    row_bounds: SceneRect,
    visible_terminal: Option<SceneRect>,
    cell_width: f32,
) -> Node {
    let mut node = Node::new(Role::TextRun);
    node.set_value(row.value.as_str());
    node.set_character_lengths(row.character_lengths.clone());
    node.set_text_direction(TextDirection::LeftToRight);
    if let Some(bounds) = visible_terminal.and_then(|visible| row_bounds.intersection(visible)) {
        node.set_bounds(rect(bounds));
        let (positions, widths): (Vec<_>, Vec<_>) = row
            .column_spans
            .iter()
            .map(|span| {
                let start = (row_bounds.left + span.start as f32 * cell_width)
                    .clamp(bounds.left, bounds.right());
                let end = (row_bounds.left + span.end as f32 * cell_width)
                    .clamp(bounds.left, bounds.right());
                (start - bounds.left, end - start)
            })
            .unzip();
        node.set_character_positions(positions);
        node.set_character_widths(widths);
    }
    node
}

#[cfg(test)]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Projection<'a> {
    nodes: HashMap<NodeId, &'a Node>,
    snapshot: &'a Snapshot,
    focus: NodeId,
    scale: f32,
}

fn property<T>(element: El, value: Option<T>, set: impl FnOnce(El, T) -> El) -> El {
    match value {
        Some(value) => set(element, value),
        None => element,
    }
}

impl Projection<'_> {
    fn children<'a>(&'a self, parent: &'a Node, origin: [f64; 2]) -> impl Iterator<Item = El> + 'a {
        parent
            .children()
            .iter()
            .filter_map(move |&id| self.element(id, origin))
    }

    fn element(&self, id: NodeId, origin: [f64; 2]) -> Option<El> {
        let node = self.nodes.get(&id)?;
        let role = match node.role() {
            Role::Alert => "alert",
            Role::Button => "button",
            Role::Complementary => "complementary",
            Role::Dialog => "dialog",
            Role::Heading => "heading",
            Role::Label => "label",
            Role::Link => "link",
            Role::Tab => "tab",
            Role::TabList => "tablist",
            Role::Terminal => "terminal",
            _ => "group",
        };
        let actions = [Action::Click, Action::Focus]
            .into_iter()
            .filter(|&action| node.supports_action(action))
            .collect::<Vec<_>>();
        let bounds = node
            .bounds()
            .filter(|r| !r.is_empty() || node.supports_action(Action::Focus));
        let [x, y, width, height] = bounds.map_or([0.0; 4], |r| {
            [r.x0 - origin[0], r.y0 - origin[1], r.width(), r.height()]
                .map(|value| value as f32 / self.scale)
        });
        let positioned = || rune::el().absolute(x, y).size(width, height);
        let mut el = positioned()
            .key(self.snapshot.rune_key(id))
            .role(role)
            .a11y_actions(&actions)
            .read_only(node.is_read_only());
        if bounds.is_none() {
            el = el.a11y_omit_bounds();
        }
        el = property(el, node.label(), El::label);
        el = property(el, node.value(), El::a11y_value);
        el = property(el, node.description(), El::description);
        el = property(el, node.is_selected(), El::a11y_selected);
        el = property(el, node.is_expanded(), El::a11y_expanded);
        if let Some(orientation) = node.orientation() {
            el = el.orientation(match orientation {
                accesskit::Orientation::Horizontal => rune::Orientation::Horizontal,
                accesskit::Orientation::Vertical => rune::Orientation::Vertical,
            });
        }
        if let (Some(y), Some(min), Some(max)) =
            (node.scroll_y(), node.scroll_y_min(), node.scroll_y_max())
        {
            el = el.a11y_scroll_y(y, min, max);
        }
        if node.is_modal() {
            el = el.a11y_modal();
        }
        if id == self.focus {
            el = el.a11y_focused();
        }
        let el = el.children(self.children(node, bounds.map_or(origin, |r| [r.x0, r.y0])));
        Some(if node.clips_children() {
            // AT-SPI can prune zero-area children of a clipping semantic parent.
            positioned()
                .key(format!("clip-{}", id.0))
                .role("group")
                .a11y_clip()
                .child(el.absolute(0.0, 0.0))
        } else {
            el
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn window_menu_accessibility_preserves_targets_through_peer_refresh() {
        use eon_workspace_protocol::v52::{RunningWindows, WindowEntry, WindowState};
        let size = PhysicalSize::new(1200, 720);
        let metrics = CellMetrics::for_scale(1.0);
        let peer = |id: &str| WindowEntry {
            created_build: Some("g1-00000000000000000000000000000001".into()),
            active_build: Some("g1-00000000000000000000000000000001".into()),
            window: Some(id.into()),
            generation: format!("g1-{id}"),
            name: Some(id.into()),
            started_at: Some(1),
            live_terminals: Some(1),
            state: WindowState::Live,
        };
        let a = peer("01234567");
        let b = peer("89abcdef");
        let mut running = RunningWindows {
            this: a.clone(),
            others: Some(vec![b.clone()]),
            omitted: 0,
        };
        let mut data = crate::scene::tests::bar::one_pane_snapshot();
        data.sidebar = eon_workspace_protocol::v52::Sidebar::Off;
        data.running = Some(running.clone());
        let scene = WorkspaceScene::from_snapshot_with_bar(
            &data,
            crate::EonBar {
                icon: true,
                items: &[],
                ..crate::EonBar::default()
            },
            size,
            metrics,
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * 10.0),
            None,
        );
        let mut snapshot = Snapshot::new(size);
        snapshot.set_workspace(Some(&scene));
        snapshot.workspace_focus = Some(WorkspaceFocus::Header(WorkspaceHeaderControl::WindowMenu));
        let update = snapshot.tree();
        assert_eq!(update.focus, WINDOW_MENU);
        assert_eq!(
            update
                .nodes
                .iter()
                .find(|(id, _)| *id == WINDOW)
                .unwrap()
                .1
                .children()[0],
            WINDOW_MENU
        );
        assert_eq!(
            snapshot.action_target(WINDOW_MENU, Action::Click),
            Some(AccessibilityTarget::HeaderControl {
                control: WorkspaceHeaderControl::WindowMenu,
                activate: true,
            })
        );
        let action = WindowMenuAction::peer(&b);
        let dialog = |running: &RunningWindows| {
            DialogScene::window_menu(
                running,
                &[],
                Some(&action),
                size,
                metrics,
                0.0,
                &crate::CellText(metrics),
            )
        };
        snapshot.set_dialog(Some(&dialog(&running)));
        let id = snapshot.menu_ids[&action];
        let tree = snapshot.tree();
        assert_eq!(tree.focus, id);
        assert_eq!(
            tree.nodes
                .iter()
                .find(|(node, _)| *node == id)
                .unwrap()
                .1
                .role(),
            Role::Button
        );
        assert_eq!(
            snapshot.action_target(id, Action::Click),
            Some(AccessibilityTarget::WindowMenu {
                action: action.clone(),
                activate: true
            })
        );
        // Inserting a peer before this one cannot redirect a stale accessible action.
        running.others.as_mut().unwrap().insert(0, a);
        snapshot.set_dialog(Some(&dialog(&running)));
        assert_eq!(snapshot.menu_ids[&action], id);
        running.others.as_mut().unwrap().pop();
        snapshot.set_dialog(Some(&dialog(&running)));
        assert_eq!(snapshot.action_target(id, Action::Click), None);
        snapshot.set_dialog(None);
        assert_eq!(snapshot.tree().focus, WINDOW_MENU);
        let entries = [PopupEntry {
            id: "commands".into(),
            label: "Commands".into(),
            shortcut: PopupKey::Unbound,
        }];
        snapshot.set_dialog(Some(&DialogScene::window_menu(
            &running,
            &entries,
            Some(&WindowMenuAction::Updates),
            size,
            metrics,
            0.0,
            &crate::CellText(metrics),
        )));
        let updates = snapshot.menu_ids[&WindowMenuAction::Updates];
        assert_eq!(snapshot.tree().focus, updates);
        assert_eq!(
            snapshot.action_target(updates, Action::Click),
            Some(AccessibilityTarget::WindowMenu {
                action: WindowMenuAction::Updates,
                activate: true,
            })
        );
        snapshot.set_dialog(Some(&dialog(&running)));
        assert_eq!(snapshot.action_target(updates, Action::Click), None);
    }

    use super::*;
    use crate::scene::QuotaProvider;
    use crate::{
        Color, DrawCell, DrawRow, DrawStyle, EonBar, SceneGraphics, ShortcutGroup, ShortcutRow,
    };
    use eon_workspace_protocol::v52::{
        ClaudeQuota, ClaudeQuotaState, CodexQuota, CodexQuotaState, CodexQuotaWindow, Pane, Popup,
        PopupEntry, PopupGeometry, PopupKey, Shortcut, Snapshot as WorkspaceSnapshot, Tab,
    };
    use orbit_protocol::{CellWidth, Screen, Underline};

    fn workspace_tab(id: &str, panes: &[&str], selected_pane: &str) -> Tab {
        Tab {
            pending: false,
            selected_popup: None,
            popups: Vec::new(),
            id: id.into(),
            directory: format!("/tmp/{id}").into_bytes(),
            selected_pane: Some(selected_pane.into()),
            columns: vec![eon_workspace_protocol::v52::Column {
                panes: panes
                    .iter()
                    .map(|id| Pane {
                        label: format!("{id}  unavailable"),
                        pinned_name: None,
                        tag: None,
                        id: (*id).into(),
                        session: format!("terminal-{id}"),
                        endpoint: format!("/run/eon/{id}.sock").into_bytes(),
                        live: true,
                        attention: None,
                    })
                    .collect(),
                expanded: selected_pane.into(),
            }],
            attention_rollup: None,
        }
    }

    #[test]
    fn pane_buttons_are_independent_accessible_targets_with_disabled_zoom() {
        let scene = workspace_scene("t1", vec![workspace_tab("t1", &["p1", "p2"], "p2")]);
        let mut snapshot = Snapshot::new(PhysicalSize::new(800, 600));
        snapshot.set_workspace(Some(&scene));
        snapshot.workspace_focus = Some(WorkspaceFocus::PaneAction(PaneHeaderAction::Close));
        let tree = snapshot.tree();
        let close = snapshot.pane_action_ids[1]["p2"];
        let zoom = snapshot.pane_action_ids[0]["p1"];
        assert_eq!(tree.focus, close);
        assert_eq!(
            node(&tree, close).label(),
            Some("Close pane p2  unavailable")
        );
        assert_eq!(node(&tree, zoom).label(), Some("Zoom pane p1  unavailable"));
        assert!(scene.panes[0].visible_actions().is_none());
        for action in PaneHeaderAction::ALL {
            let hidden = snapshot.pane_action_ids[action.index()]["p1"];
            assert!(node(&tree, hidden).supports_action(Action::Click));
            assert_eq!(
                snapshot.action_target(hidden, Action::Click),
                Some(AccessibilityTarget::PaneAction {
                    pane: "p1".into(),
                    action,
                    activate: true,
                })
            );
        }
        assert_eq!(
            snapshot.action_target(close, Action::Click),
            Some(AccessibilityTarget::PaneAction {
                pane: "p2".into(),
                action: PaneHeaderAction::Close,
                activate: true,
            })
        );
        assert_eq!(
            snapshot.action_target(zoom, Action::Focus),
            Some(AccessibilityTarget::PaneAction {
                pane: "p1".into(),
                action: PaneHeaderAction::Zoom,
                activate: false,
            })
        );
        let lone = workspace_scene("t1", vec![workspace_tab("t1", &["p1"], "p1")]);
        snapshot.set_workspace(Some(&lone));
        let tree = snapshot.tree();
        let zoom = snapshot.pane_action_ids[0]["p1"];
        assert!(node(&tree, zoom).is_disabled());
        assert!(!node(&tree, zoom).supports_action(Action::Click));
        assert_eq!(snapshot.action_target(zoom, Action::Click), None);
        assert!(!snapshot.pane_action_ids[1].contains_key("p2"));
        snapshot.set_workspace(None);
        assert!(snapshot.pane_action_ids.iter().all(HashMap::is_empty));
    }

    fn workspace_scene(active_tab: &str, tabs: Vec<Tab>) -> WorkspaceScene {
        WorkspaceScene::from_snapshot(
            &WorkspaceSnapshot {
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
                    persistent_id: Some(format!("ps-{:048x}", 1)),
                    registration_error: None,
                    name: None,
                    tab_count: tabs.len(),
                    attention: None,
                    recency: 0,
                }],
                active_tab: active_tab.into(),
                tabs,
                geometry: eon_workspace_protocol::v52::PopupGeometry {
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
                sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                attention_queue: Vec::new(),
            },
            PhysicalSize::new(800, 600),
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
        )
    }

    fn set_workspace(
        accessibility: &Accessibility,
        workspace: WorkspaceScene,
        focus: WorkspaceFocus,
    ) {
        let mut snapshot = lock(&accessibility.snapshot);
        snapshot.set_workspace(Some(&workspace));
        snapshot.workspace_focus = Some(focus);
    }

    fn tree_node_id(update: &TreeUpdate, label: &str) -> NodeId {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(id, _)| *id)
            .unwrap()
    }

    #[derive(Default)]
    pub(crate) struct StatusAlerts(pub(crate) [usize; 3]);

    impl TreeChangeHandler for StatusAlerts {
        fn node_added(&mut self, n: &NodeRef) {
            let ok = n.role() == Role::Alert && n.live() == Live::Assertive;
            self.0[0] += usize::from(ok && n.label().as_deref() == Some(crate::model::SLOW_NOTICE));
        }
        fn node_updated(&mut self, _: &NodeRef, n: &NodeRef) {
            self.0[1] += usize::from(n.role() == Role::Alert);
        }
        fn focus_moved(&mut self, _: Option<&NodeRef>, _: Option<&NodeRef>) {}
        fn node_removed(&mut self, n: &NodeRef) {
            self.0[2] += usize::from(n.role() == Role::Alert);
        }
    }

    fn node(update: &TreeUpdate, id: NodeId) -> &Node {
        &update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id)
            .unwrap()
            .1
    }

    #[test]
    fn version_label_and_accessible_name_spell_out_release_stage() {
        let snapshot = crate::scene::tests::bar::one_pane_snapshot();
        let metrics = CellMetrics::for_scale(1.0);
        let size = PhysicalSize::new(1280, 800);
        let measure = |text: &str| text.chars().count() as f32 * metrics.width;
        for (stage, symbol, word) in [
            (crate::ReleaseStage::Alpha, "α", " alpha"),
            (crate::ReleaseStage::Beta, "β", " beta"),
            (crate::ReleaseStage::Stable, "", ""),
        ] {
            let version = "9.8.7-alpha.2+proof";
            let label = format!("EON {symbol}{version}");
            let name = format!("Eon{word} {version}");
            let hints = crate::ShortcutHintsScene::new(
                Vec::new(),
                size,
                metrics,
                Some(measure(&label)),
                None,
                measure,
            );
            let scene = WorkspaceScene::from_snapshot_with_bar(
                &snapshot,
                EonBar {
                    version: Some(version),
                    release_stage: stage,
                    ..EonBar::default()
                },
                size,
                metrics,
                0.0,
                0.0,
                |_, text| (text.to_owned(), measure(text)),
                Some(hints),
            );
            let displayed = scene.version.as_ref().unwrap();
            assert_eq!(displayed.label, label, "{stage:?}");
            assert_eq!(displayed.tooltip, name);
            assert_eq!(displayed.rect.width, measure(&label));
            let mut accessible = Snapshot::new(size);
            accessible.set_workspace(Some(&scene));
            let tree = accessible.tree();
            let version = node(&tree, VERSION);
            assert_eq!(version.label(), Some(name.as_str()));
            assert!(!version.supports_action(Action::Click));
            assert!(!version.supports_action(Action::Focus));
        }
    }

    #[test]
    fn version_label_sits_after_the_hints_and_has_no_actions() {
        for scale in [1.0, 1.25, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            for logical_width in [100, 320, 1100, 3000] {
                for tab_count in [1, 10] {
                    for providers in 0..4 {
                        let snapshot = WorkspaceSnapshot {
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
                                persistent_id: Some(format!("ps-{:048x}", 1)),
                                registration_error: None,
                                name: None,
                                tab_count,
                                attention: None,
                                recency: 0,
                            }],
                            active_tab: "t1".into(),
                            geometry: PopupGeometry {
                                side_margin: 8.0,
                                vertical_margin: 4.0,
                            },
                            entries: Vec::new(),
                            tabs: (1..=tab_count)
                                .map(|n| workspace_tab(&format!("t{n}"), &["p1"], "p1"))
                                .collect(),
                            codex_quota: (providers & 1 != 0).then_some(CodexQuota {
                                state: CodexQuotaState::Fresh,
                                observed_at: 1,
                                windows: vec![CodexQuotaWindow {
                                    duration_minutes: 300,
                                    remaining_percent: 74,
                                    resets_at: None,
                                    scope: None,
                                }],
                            }),
                            claude_quota: (providers & 2 != 0).then_some(ClaudeQuota {
                                state: ClaudeQuotaState::Fresh,
                                observed_at: 1,
                                windows: vec![CodexQuotaWindow {
                                    duration_minutes: 300,
                                    remaining_percent: 74,
                                    resets_at: None,
                                    scope: None,
                                }],
                            }),
                            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                            attention_queue: Vec::new(),
                            google_quota: None,
                            google_quota_failure: None,
                            codex_quota_failure: None,
                            claude_quota_failure: None,
                            running: None,
                            busy: None,
                        };
                        let size =
                            PhysicalSize::new((logical_width as f32 * metrics.scale) as u32, 600);
                        for footer in [false, true] {
                            let project = |version: Option<&str>| {
                                let hints = footer.then(|| {
                                    crate::ShortcutHintsScene::new(
                                        vec![crate::ShortcutHint {
                                            modifiers: "A".into(),
                                            modifier_names: "Alt".into(),
                                            key: "/".into(),
                                            label: "keys".into(),
                                            short: "keys".into(),
                                            description: "Show or close shortcuts".into(),
                                            section: crate::HintSection::Actions,
                                            accessible_label: "Alt+/ — Show or close shortcuts"
                                                .into(),
                                            priority: 0,
                                        }],
                                        size,
                                        metrics,
                                        version.map(|version| {
                                            format!("EON {version}").len() as f32 * metrics.width
                                        }),
                                        None,
                                        |text| text.len() as f32 * metrics.width,
                                    )
                                });
                                WorkspaceScene::from_snapshot_with_bar(
                                    &snapshot,
                                    EonBar {
                                        version,
                                        ..EonBar::default()
                                    },
                                    size,
                                    metrics,
                                    0.0,
                                    0.0,
                                    |_, text| {
                                        (
                                            text.to_owned(),
                                            text.chars().count() as f32 * 10.0 * metrics.scale,
                                        )
                                    },
                                    hints,
                                )
                            };
                            let baseline = project(None);
                            let scene = project(Some("9.8.7-alpha.2+proof"));
                            // The version takes no header space: the header stays as it was.
                            assert_eq!(scene.tabs, baseline.tabs);
                            assert_eq!(scene.tab_viewport, baseline.tab_viewport);
                            assert_eq!(scene.controls, baseline.controls);
                            assert_eq!(scene.drag_region, baseline.drag_region);
                            assert_eq!(scene.terminal, baseline.terminal);
                            assert_eq!(scene.panes, baseline.panes);
                            assert_eq!(scene.quotas.len(), baseline.quotas.len());
                            assert_eq!(
                                scene.version.is_some(),
                                scene
                                    .hints
                                    .as_ref()
                                    .is_some_and(|hints| hints.version.is_some())
                            );
                            if footer && logical_width >= 320 {
                                assert!(scene.version.is_some());
                            }
                            let mut accessible = Snapshot::new(size);
                            accessible.set_workspace(Some(&scene));
                            let tree = accessible.tree();
                            assert_eq!(
                                tree.nodes.iter().any(|(id, _)| *id == VERSION),
                                scene.version.is_some()
                            );
                            if let Some(version) = &scene.version {
                                let hints = scene.hints.as_ref().unwrap();
                                assert_eq!(version.label, "EON 9.8.7-alpha.2+proof");
                                assert_eq!(version.tooltip, "Eon 9.8.7-alpha.2+proof");
                                assert_eq!(
                                    version.rect.width,
                                    version.label.len() as f32 * metrics.width
                                );
                                assert!(version.rect.top >= hints.rect.top);
                                let center = (
                                    version.rect.left + version.rect.width / 2.0,
                                    version.rect.top + version.rect.height / 2.0,
                                );
                                assert_eq!(
                                    scene.hit_test(center.0, center.1),
                                    Some(crate::WorkspaceHit::Version)
                                );
                                // Screen readers meet it after the hints, as it is drawn.
                                let children = node(&tree, WINDOW).children();
                                let version_index =
                                    children.iter().position(|id| *id == VERSION).unwrap();
                                assert_eq!(children[version_index - 1], HINTS);
                                let node = node(&tree, VERSION);
                                assert_eq!(node.role(), Role::Label);
                                assert_eq!(node.label(), Some("Eon 9.8.7-alpha.2+proof"));
                                assert_eq!(node.bounds(), Some(rect(version.rect)));
                                assert!(!node.supports_action(Action::Click));
                                assert!(!node.supports_action(Action::Focus));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn local_clock_names_minute_date_and_offset() {
        let at = |hour, minute, offset| {
            crate::LocalClock::new(
                &jiff::civil::date(2026, 10, 21)
                    .at(hour, minute, 59, 999_999_999)
                    .to_zoned(jiff::tz::TimeZone::fixed(offset))
                    .unwrap(),
            )
        };
        for (clock, label, tooltip, description) in [
            (
                at(14, 5, jiff::tz::offset(-3)),
                "14:05",
                "Wednesday 21 October 2026\nUTC\u{2212}03:00",
                "Local time 14:05, Wednesday 21 October 2026, UTC\u{2212}03:00",
            ),
            (
                at(0, 0, jiff::tz::Offset::UTC),
                "00:00",
                "Wednesday 21 October 2026\nUTC+00:00",
                "Local time 00:00, Wednesday 21 October 2026, UTC+00:00",
            ),
            (
                at(
                    23,
                    59,
                    jiff::tz::Offset::from_seconds(5 * 3600 + 45 * 60).unwrap(),
                ),
                "23:59",
                "Wednesday 21 October 2026\nUTC+05:45",
                "Local time 23:59, Wednesday 21 October 2026, UTC+05:45",
            ),
        ] {
            let workspace = WorkspaceScene::from_snapshot_with_bar(
                &WorkspaceSnapshot {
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
                        persistent_id: Some(format!("ps-{:048x}", 1)),
                        registration_error: None,
                        name: None,
                        tab_count: 1,
                        attention: None,
                        recency: 0,
                    }],
                    active_tab: "t1".into(),
                    geometry: PopupGeometry {
                        side_margin: 8.0,
                        vertical_margin: 4.0,
                    },
                    entries: Vec::new(),
                    tabs: vec![workspace_tab("t1", &["p1"], "p1")],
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
                },
                EonBar {
                    clock: Some(&clock),
                    ..EonBar::default()
                },
                PhysicalSize::new(1100, 600),
                CellMetrics::for_scale(1.0),
                0.0,
                0.0,
                |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
                // The clock shows in the shortcut hints, which give it room.
                Some(crate::ShortcutHintsScene::new(
                    Vec::new(),
                    PhysicalSize::new(1100, 600),
                    CellMetrics::for_scale(1.0),
                    None,
                    Some(74.0),
                    |_| 0.0,
                )),
            );
            let shown = workspace.clock.unwrap();
            assert_eq!(shown.label, label);
            assert_eq!(shown.tooltip, tooltip);
            assert_eq!(shown.description, description);
        }
    }

    #[test]
    fn local_clock_leads_the_bottom_bar_and_has_no_actions() {
        let clock = crate::LocalClock::new(
            &jiff::civil::date(2026, 10, 21)
                .at(14, 5, 0, 0)
                .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(-3)))
                .unwrap(),
        );
        for scale in [1.0, 1.25, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            for logical_width in [100, 320, 700, 1100, 3000] {
                for tab_count in [1, 10] {
                    for providers in 0..4 {
                        let window = || {
                            vec![CodexQuotaWindow {
                                duration_minutes: 300,
                                remaining_percent: 74,
                                resets_at: None,
                                scope: None,
                            }]
                        };
                        let snapshot = WorkspaceSnapshot {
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
                                persistent_id: Some(format!("ps-{:048x}", 1)),
                                registration_error: None,
                                name: None,
                                tab_count,
                                attention: None,
                                recency: 0,
                            }],
                            active_tab: "t1".into(),
                            geometry: PopupGeometry {
                                side_margin: 8.0,
                                vertical_margin: 4.0,
                            },
                            entries: Vec::new(),
                            tabs: (1..=tab_count)
                                .map(|n| workspace_tab(&format!("t{n}"), &["p1"], "p1"))
                                .collect(),
                            codex_quota: (providers & 1 != 0).then(|| CodexQuota {
                                state: CodexQuotaState::Fresh,
                                observed_at: 1,
                                windows: window(),
                            }),
                            claude_quota: (providers & 2 != 0).then(|| ClaudeQuota {
                                state: ClaudeQuotaState::Fresh,
                                observed_at: 1,
                                windows: window(),
                            }),
                            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                            attention_queue: Vec::new(),
                            google_quota: None,
                            google_quota_failure: None,
                            codex_quota_failure: None,
                            claude_quota_failure: None,
                            running: None,
                            busy: None,
                        };
                        let size =
                            PhysicalSize::new((logical_width as f32 * metrics.scale) as u32, 600);
                        let clock_width = 5.0 * metrics.width;
                        // One keycap; the clock's room while it is listed and the hints show.
                        let project = |clock: Option<&crate::LocalClock>, hints: bool| {
                            let footer = hints.then(|| {
                                crate::ShortcutHintsScene::new(
                                    vec![crate::ShortcutHint {
                                        modifiers: "AS".into(),
                                        modifier_names: "Alt+Shift".into(),
                                        key: "T".into(),
                                        label: "tab".into(),
                                        short: "tab".into(),
                                        description: "Create tab".into(),
                                        section: crate::HintSection::Actions,
                                        accessible_label: "Alt+Shift+T — Create tab".into(),
                                        priority: 0,
                                    }],
                                    size,
                                    metrics,
                                    None,
                                    clock.map(|_| clock_width),
                                    |text| text.chars().count() as f32 * 10.0 * metrics.scale,
                                )
                            });
                            WorkspaceScene::from_snapshot_with_bar(
                                &snapshot,
                                EonBar {
                                    clock,
                                    ..EonBar::default()
                                },
                                size,
                                metrics,
                                0.0,
                                0.0,
                                |_, text| {
                                    (
                                        text.to_owned(),
                                        text.chars().count() as f32 * 10.0 * metrics.scale,
                                    )
                                },
                                footer,
                            )
                        };
                        // The header lays out as it would without the clock, and the hidden
                        // hints take the clock with them.
                        let baseline = project(None, true);
                        let scene = project(Some(&clock), true);
                        assert_eq!(scene.tabs, baseline.tabs);
                        assert_eq!(scene.tab_viewport, baseline.tab_viewport);
                        assert_eq!(scene.controls, baseline.controls);
                        assert_eq!(scene.drag_region, baseline.drag_region);
                        assert_eq!(scene.quotas, baseline.quotas);
                        assert_eq!(scene.eon_icon, baseline.eon_icon);
                        assert_eq!(scene.terminal, baseline.terminal);
                        assert_eq!(scene.panes, baseline.panes);
                        assert!(project(Some(&clock), false).clock.is_none());
                        let footer = scene.hints.as_ref().unwrap();
                        let mut accessible = Snapshot::new(size);
                        accessible.set_workspace(Some(&scene));
                        let tree = accessible.tree();
                        assert_eq!(
                            tree.nodes.iter().any(|(id, _)| *id == CLOCK),
                            scene.clock.is_some()
                        );
                        assert_eq!(scene.clock.as_ref().map(|clock| clock.rect), footer.clock);
                        let Some(shown) = &scene.clock else {
                            assert!(logical_width < 700, "a wide bar shows the clock");
                            continue;
                        };
                        // At the bar's left end, inside it, keeping one padding before the
                        // keycap.
                        assert_eq!(shown.label, "14:05");
                        assert_eq!(shown.rect.width, clock_width);
                        assert_eq!(shown.rect.left, metrics.padding);
                        assert!(shown.rect.top >= footer.rect.top);
                        assert!(shown.rect.bottom() <= footer.rect.bottom());
                        assert!(
                            shown.rect.right() + metrics.padding
                                <= footer.groups[0].rect.left + 0.01
                        );
                        let middle = shown.rect.top + shown.rect.height / 2.0;
                        assert_eq!(
                            scene.hit_test(shown.rect.left + shown.rect.width / 2.0, middle),
                            Some(crate::WorkspaceHit::Clock)
                        );
                        // The pointer leaving it ends its hover.
                        for (x, y) in [
                            (shown.rect.right() + 0.5, middle),
                            (shown.rect.left + 1.0, shown.rect.top - 0.5),
                        ] {
                            assert_ne!(scene.hit_test(x, y), Some(crate::WorkspaceHit::Clock));
                        }
                        // Screen readers meet it after the panes, before the hints.
                        let children = node(&tree, WINDOW).children();
                        let index = children.iter().position(|id| *id == CLOCK).unwrap();
                        assert_eq!(children[index - 1], PANE_PANEL);
                        assert_eq!(children[index + 1], HINTS);
                        let node = node(&tree, CLOCK);
                        assert_eq!(node.role(), Role::Label);
                        assert_eq!(node.bounds(), Some(rect(shown.rect)));
                        assert_eq!(
                            node.value(),
                            Some("Local time 14:05, Wednesday 21 October 2026, UTC\u{2212}03:00")
                        );
                        assert!(!node.supports_action(Action::Click));
                        assert!(!node.supports_action(Action::Focus));
                    }
                }
            }
        }
    }

    #[test]
    fn readings_yield_gpu_first_and_have_no_actions() {
        let cpu = crate::CpuUse::between(
            &crate::CpuTimes::parse(
                "cpu 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0\ncpu1 0 0 0 0 0 0 0 0",
            )
            .unwrap(),
            &crate::CpuTimes::parse(
                "cpu 12 0 0 88 0 0 0 0\ncpu0 6 0 0 44 0 0 0 0\ncpu1 6 0 0 44 0 0 0 0",
            )
            .unwrap(),
        )
        .unwrap();
        let ram =
            crate::RamUse::parse("MemTotal: 32800000 kB\nMemAvailable: 18677760 kB\n").unwrap();
        let gib = 1 << 18;
        let disk = crate::DiskUse::of(1000 * gib, 200 * gib, 200 * gib, 4096, "/").unwrap();
        let gpu = crate::GpuUse::of(vec![
            crate::GpuDevice {
                pci_bus_id: "0000:01:00.0".into(),
                name: Some("NVIDIA RTX 3050".into()),
                percent: Some(37),
                status: crate::GpuStatus::Active,
            },
            crate::GpuDevice {
                pci_bus_id: "0000:02:00.0".into(),
                name: None,
                percent: None,
                status: crate::GpuStatus::Suspended,
            },
        ])
        .unwrap();
        let clock = crate::LocalClock::new(
            &jiff::civil::date(2026, 10, 21)
                .at(14, 5, 0, 0)
                .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(-3)))
                .unwrap(),
        );
        let metrics = CellMetrics::for_scale(1.25);
        let snapshot = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            tabs: vec![workspace_tab("t1", &["p1"], "p1")],
            codex_quota: Some(CodexQuota {
                state: CodexQuotaState::Fresh,
                observed_at: 1,
                windows: vec![CodexQuotaWindow {
                    duration_minutes: 300,
                    remaining_percent: 74,
                    resets_at: None,
                    scope: None,
                }],
            }),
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
        let mut items = crate::BarItem::DEFAULT.to_vec();
        items.insert(8, crate::BarItem::Gpu);
        let project =
            |logical_width: u32, version, cpu: Option<&crate::CpuUse>, ram, disk, clock| {
                WorkspaceScene::from_snapshot_with_bar(
                    &snapshot,
                    EonBar {
                        items: &items,
                        version,
                        cpu,
                        ram,
                        disk,
                        gpu: cpu.map(|_| &gpu),
                        clock,
                        ..EonBar::default()
                    },
                    PhysicalSize::new((logical_width as f32 * metrics.scale) as u32, 600),
                    metrics,
                    0.0,
                    0.0,
                    |_, text| {
                        (
                            text.to_owned(),
                            text.chars().count() as f32 * 10.0 * metrics.scale,
                        )
                    },
                    None,
                )
            };
        let full_quotas = project(3000, None, None, None, None, None).quotas;
        // Widths that show CPU use without RAM, RAM without disk, and every reading.
        let mut partial = [false; 4];
        for version in [None, Some("9.8.7")] {
            for logical_width in (100..=1600).step_by(5) {
                let baseline = project(logical_width, version, None, None, None, None);
                let scene = project(
                    logical_width,
                    version,
                    Some(&cpu),
                    Some(&ram),
                    Some(&disk),
                    Some(&clock),
                );
                assert_eq!(scene.tabs, baseline.tabs);
                assert_eq!(scene.controls, baseline.controls);
                assert_eq!(scene.terminal, baseline.terminal);
                assert_eq!(scene.version.is_some(), baseline.version.is_some());
                // The clock sits in the shortcut hints, never the header; disk yields first,
                // then RAM and CPU use, before the quotas.
                assert!(scene.clock.is_none());
                assert!(scene.disk.is_none() || scene.ram.is_some());
                assert!(scene.gpu.is_none() || scene.disk.is_some());
                assert!(scene.ram.is_none() || scene.cpu.is_some());
                let Some(shown_cpu) = &scene.cpu else {
                    assert!(logical_width < 1600, "a wide bar shows CPU use");
                    continue;
                };
                partial[0] |= scene.ram.is_none();
                partial[1] |= scene.ram.is_some() && scene.disk.is_none();
                partial[2] |= scene.disk.is_some() && scene.gpu.is_none();
                partial[3] |= scene.gpu.is_some();
                assert_eq!(scene.quotas.len(), full_quotas.len());
                assert_eq!(scene.quotas[0].label, full_quotas[0].label);
                // The version label sits in the shortcut hints, never the header.
                assert!(scene.version.is_none());
                assert_eq!(shown_cpu.label, "\u{f4bc} 12%");
                if let Some(shown_ram) = &scene.ram {
                    assert_eq!(shown_ram.label, "\u{efc5} 43%");
                }
                if let Some(shown_disk) = &scene.disk {
                    assert_eq!(shown_disk.label, "\u{f0a0} 80%");
                }
                // The readings follow the quota chips in order, up to Shortcuts.
                let labels = [
                    (CPU, Some(shown_cpu)),
                    (RAM, scene.ram.as_ref()),
                    (DISK, scene.disk.as_ref()),
                    (GPU, scene.gpu.as_ref()),
                ]
                .into_iter()
                .filter_map(|(id, label)| Some((id, label?)))
                .collect::<Vec<_>>();
                let mut left = scene.quotas[0].rect.right();
                for (_, label) in &labels {
                    assert_eq!(label.rect.left, left);
                    left = label.rect.right();
                    // Through 99%, readings reserve three characters plus the status dot.
                    assert_eq!(
                        label.rect.width,
                        metrics.font_size
                            + crate::scene::tokens::icon_gap(metrics)
                            + 30.0 * metrics.scale
                            + metrics.padding * 2.0
                            + crate::scene::tokens::chip_dot_reserve(metrics)
                    );
                }
                assert_eq!(left, scene.controls[1].rect.left);
                assert!(scene.drag_region.width >= metrics.font_size * 4.0);
                assert_eq!(scene.drag_region.right(), scene.quotas[0].rect.left);
                for (label, hit) in [
                    (Some(shown_cpu), crate::WorkspaceHit::Cpu),
                    (scene.ram.as_ref(), crate::WorkspaceHit::Ram),
                    (scene.disk.as_ref(), crate::WorkspaceHit::Disk),
                    (scene.gpu.as_ref(), crate::WorkspaceHit::Gpu),
                ] {
                    let Some(label) = label else { continue };
                    assert_eq!(
                        scene.hit_test(
                            label.rect.left + label.rect.width / 2.0,
                            label.rect.height / 2.0
                        ),
                        Some(hit)
                    );
                }
                let mut accessible = Snapshot::new(PhysicalSize::new(
                    (logical_width as f32 * metrics.scale) as u32,
                    600,
                ));
                accessible.set_workspace(Some(&scene));
                let tree = accessible.tree();
                let children = node(&tree, WINDOW).children();
                let index = children.iter().position(|id| *id == CPU).unwrap();
                assert_eq!(children[index - 1], quota_id(&scene.quotas[0]));
                assert_eq!(
                    children[index..index + labels.len()],
                    labels.iter().map(|(id, _)| *id).collect::<Vec<_>>()[..]
                );
                for (id, value) in [
                    (
                        CPU,
                        "CPU use 12% across 2 logical CPUs, over the last 2 seconds",
                    ),
                    (RAM, "RAM use 43%, 13.5 GiB of 31.3 GiB"),
                    (DISK, "Disk use 80% of 1000.0 GiB on /, 200.0 GiB free"),
                    (GPU, gpu.description.as_str()),
                ] {
                    if (id == RAM && scene.ram.is_none())
                        || (id == DISK && scene.disk.is_none())
                        || (id == GPU && scene.gpu.is_none())
                    {
                        continue;
                    }
                    let node = node(&tree, id);
                    assert_eq!(node.role(), Role::Label);
                    assert_eq!(node.value(), Some(value));
                    assert!(!node.supports_action(Action::Click));
                    assert!(!node.supports_action(Action::Focus));
                }
            }
        }
        assert_eq!(partial, [true; 4]);
    }

    #[test]
    fn eon_orders_and_omits_bar_items() {
        let cpu = crate::CpuUse::between(
            &crate::CpuTimes::parse(
                "cpu 0 0 0 0 0 0 0 0\ncpu0 0 0 0 0 0 0 0 0\ncpu1 0 0 0 0 0 0 0 0",
            )
            .unwrap(),
            &crate::CpuTimes::parse(
                "cpu 12 0 0 88 0 0 0 0\ncpu0 6 0 0 44 0 0 0 0\ncpu1 6 0 0 44 0 0 0 0",
            )
            .unwrap(),
        )
        .unwrap();
        let ram =
            crate::RamUse::parse("MemTotal: 32800000 kB\nMemAvailable: 18677760 kB\n").unwrap();
        let clock = crate::LocalClock::new(
            &jiff::civil::date(2026, 10, 21)
                .at(14, 5, 0, 0)
                .to_zoned(jiff::tz::TimeZone::fixed(jiff::tz::offset(-3)))
                .unwrap(),
        );
        let windows = || {
            vec![CodexQuotaWindow {
                duration_minutes: 300,
                remaining_percent: 74,
                resets_at: None,
                scope: None,
            }]
        };
        let snapshot = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: Vec::new(),
            tabs: vec![workspace_tab("t1", &["p1"], "p1")],
            codex_quota: Some(CodexQuota {
                state: CodexQuotaState::Fresh,
                observed_at: 1,
                windows: windows(),
            }),
            claude_quota: Some(ClaudeQuota {
                state: ClaudeQuotaState::Fresh,
                observed_at: 1,
                windows: windows(),
            }),
            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
            attention_queue: Vec::new(),
            google_quota: None,
            google_quota_failure: None,
            codex_quota_failure: None,
            claude_quota_failure: None,
            running: None,
            busy: None,
        };
        let metrics = CellMetrics::for_scale(1.0);
        let size = PhysicalSize::new(3000, 600);
        let project = |items: &[crate::BarItem]| {
            WorkspaceScene::from_snapshot_with_bar(
                &snapshot,
                EonBar {
                    items,
                    version: Some("9.8.7"),
                    icon: false,
                    cpu: Some(&cpu),
                    ram: Some(&ram),
                    disk: None,
                    gpu: None,
                    clock: Some(&clock),
                    workspace_picker: None,
                    ..EonBar::default()
                },
                size,
                metrics,
                0.0,
                0.0,
                |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
                None,
            )
        };
        let full = project(&crate::BarItem::DEFAULT);
        let scene = project(&[
            crate::BarItem::Clock,
            crate::BarItem::ClaudeQuota5h,
            crate::BarItem::Version,
            crate::BarItem::Cpu,
            crate::BarItem::CodexQuota5h,
        ]);
        assert_eq!(scene.tabs, full.tabs);
        assert_eq!(scene.controls, full.controls);
        assert_eq!(scene.terminal, full.terminal);
        // The left-out RAM label has no chip, hit target or accessible node.
        assert!(scene.ram.is_none());
        let [claude, codex] = &scene.quotas[..] else {
            panic!("both quota chips show");
        };
        assert_eq!(claude.provider.name(), "Claude");
        // The clock and the version label sit in the shortcut hints, whatever their places in
        // the list; without hints they do not show.
        assert!(scene.version.is_none() && scene.clock.is_none());
        let rects = [
            claude.rect,
            scene.cpu.as_ref().unwrap().rect,
            codex.rect,
            scene.controls[1].rect,
            scene.controls[2].rect,
        ];
        assert_eq!(scene.drag_region.right(), rects[0].left);
        for pair in rects.windows(2) {
            assert_eq!(pair[0].right(), pair[1].left);
        }
        assert_eq!(codex.logo.left, codex.rect.left + metrics.padding);
        let mut accessible = Snapshot::new(size);
        accessible.set_workspace(Some(&scene));
        let tree = accessible.tree();
        let children = node(&tree, WINDOW).children();
        let start = children.iter().position(|id| *id == NEW_TAB).unwrap() + 1;
        assert_eq!(
            children[start..start + 5],
            [quota_id(claude), CPU, quota_id(codex), SHORTCUTS, CLOSE_TAB]
        );
        assert!(tree.nodes.iter().all(|(id, _)| *id != RAM && *id != CLOCK));
        // With no items, the drag region reaches Shortcuts.
        let bare = project(&[]);
        assert!(bare.quotas.is_empty() && bare.cpu.is_none() && bare.version.is_none());
        assert_eq!(bare.drag_region.right(), bare.controls[1].rect.left);
    }

    #[test]
    #[should_panic(expected = "node IDs exhausted")]
    fn workspace_node_ids_cannot_enter_codex_quota_range() {
        let mut ids = HashMap::new();
        let mut next = CODEX_QUOTA_NODE_START - 1;
        sync_ids(&mut ids, &mut next, ["last"].into_iter());
        assert_eq!(ids["last"], NodeId(CODEX_QUOTA_NODE_START - 1));
        sync_ids(&mut ids, &mut next, ["overflow"].into_iter());
    }

    #[test]
    fn quota_chip_preserves_truth_layout_and_static_accessibility() {
        let windows = || {
            vec![
                CodexQuotaWindow {
                    duration_minutes: 5 * 60,
                    remaining_percent: 74,
                    resets_at: Some(1_789_752_461),
                    scope: None,
                },
                CodexQuotaWindow {
                    duration_minutes: 7 * 24 * 60,
                    remaining_percent: 42,
                    resets_at: Some(1_789_814_936),
                    scope: None,
                },
            ]
        };
        let quota = |state, windows| {
            Some(CodexQuota {
                state,
                observed_at: 1_789_745_261,
                windows,
            })
        };
        let five_hour = (
            "3h/5h 74%",
            "5h window: 74% remaining; observed 3h into 5h.",
            "7d",
        );
        let seven_day = (
            "6d4h/7d 42%",
            "7d window: 42% remaining; observed 6d4h into 7d.",
            "5h",
        );
        let mut reversed = windows();
        reversed.reverse();
        let cases = [
            (
                "fresh",
                quota(CodexQuotaState::Fresh, reversed),
                vec![five_hour, seven_day],
            ),
            (
                "stale",
                quota(CodexQuotaState::Stale, windows()),
                vec![
                    ("3h/5h 74% old", five_hour.1, five_hour.2),
                    ("6d4h/7d 42% old", seven_day.1, seven_day.2),
                ],
            ),
            (
                "one fresh window",
                quota(CodexQuotaState::Fresh, vec![windows()[0].clone()]),
                vec![five_hour],
            ),
            (
                "one stale window",
                quota(CodexQuotaState::Stale, vec![windows()[0].clone()]),
                vec![("3h/5h 74% old", five_hour.1, five_hour.2)],
            ),
            (
                "unselected duration",
                quota(
                    CodexQuotaState::Fresh,
                    vec![
                        windows()[0].clone(),
                        CodexQuotaWindow {
                            duration_minutes: 90,
                            remaining_percent: 50,
                            resets_at: Some(1_789_750_631),
                            scope: None,
                        },
                    ],
                ),
                vec![(five_hour.0, five_hour.1, "90m")],
            ),
            (
                "equal durations preserve order",
                quota(
                    CodexQuotaState::Fresh,
                    vec![
                        CodexQuotaWindow {
                            remaining_percent: 42,
                            ..windows()[0].clone()
                        },
                        windows()[0].clone(),
                    ],
                ),
                vec![
                    (
                        "3h/5h 42%",
                        "5h window: 42% remaining; observed 3h into 5h.",
                        "74%",
                    ),
                    (five_hour.0, five_hour.1, "42%"),
                ],
            ),
            (
                "reset unavailable",
                quota(
                    CodexQuotaState::Fresh,
                    vec![CodexQuotaWindow {
                        resets_at: None,
                        ..windows()[0].clone()
                    }],
                ),
                vec![("5h 74%", "reset time unavailable", "7d")],
            ),
            (
                "blocked",
                quota(CodexQuotaState::Blocked, Vec::new()),
                vec![("blocked", "permission: blocked", "window:")],
            ),
            (
                "unknown",
                quota(CodexQuotaState::Unknown, Vec::new()),
                vec![("unknown", "permission: unknown", "window:")],
            ),
            ("absent", None, vec![]),
        ];

        for (name, codex_quota, expected) in cases {
            let workspace_snapshot = WorkspaceSnapshot {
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
                    persistent_id: Some(format!("ps-{:048x}", 1)),
                    registration_error: None,
                    name: None,
                    tab_count: 1,
                    attention: None,
                    recency: 0,
                }],
                active_tab: "t1".into(),
                geometry: PopupGeometry {
                    side_margin: 8.0,
                    vertical_margin: 4.0,
                },
                entries: Vec::new(),
                tabs: vec![workspace_tab("t1", &["p1"], "p1")],
                codex_quota,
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
            let metrics = CellMetrics::for_scale(1.0);
            let project = |snapshot: &WorkspaceSnapshot, size| {
                WorkspaceScene::from_snapshot(snapshot, size, metrics, 0.0, 0.0, |_, text| {
                    (text.to_owned(), text.chars().count() as f32 * 10.0)
                })
            };
            let mut without_quota = workspace_snapshot.clone();
            without_quota.codex_quota = None;
            let mut sorted_windows = workspace_snapshot
                .codex_quota
                .as_ref()
                .map_or_else(Vec::new, |quota| quota.windows.clone());
            sorted_windows.sort_by_key(|window| window.duration_minutes);
            if expected.len() == 2
                && sorted_windows.len() == 2
                && sorted_windows[0].duration_minutes != sorted_windows[1].duration_minutes
            {
                let size = PhysicalSize::new(800, 600);
                let mut accessible = Snapshot::new(size);
                let mut snapshot = workspace_snapshot.clone();
                let observed = [
                    sorted_windows.clone(),
                    vec![sorted_windows[1].clone()],
                    sorted_windows,
                ]
                .map(|windows| {
                    snapshot.codex_quota.as_mut().unwrap().windows = windows;
                    let workspace = project(&snapshot, size);
                    accessible.set_workspace(Some(&workspace));
                    let update = accessible.tree();
                    [0, 1].map(|index| {
                        let label = format!("Codex {}", expected[index].0);
                        update.nodes.iter().find_map(|(id, node)| {
                            (node.value() == Some(label.as_str())).then_some(*id)
                        })
                    })
                });
                assert!(observed[0].iter().all(Option::is_some));
                assert_eq!(observed[1][0], None, "{name}: the shorter window expired");
                assert_eq!(
                    observed[0][1], observed[1][1],
                    "{name}: the longer window keeps its identity after expiry"
                );
                assert_eq!(
                    observed[0], observed[2],
                    "{name}: identities survive reappearance"
                );
            }
            let full = project(&workspace_snapshot, PhysicalSize::new(800, 600));
            let ids = full.quotas.iter().map(quota_id).collect::<Vec<_>>();
            assert!(
                ids.windows(2).all(|pair| pair[0] != pair[1]),
                "{name}: distinct chip IDs"
            );
            for (quota, id) in full.quotas.iter().zip(&ids) {
                if quota.window.is_some() {
                    assert!((CODEX_QUOTA_NODE_START..LINK_NODE_START).contains(&id.0));
                } else {
                    assert_eq!(*id, QUOTA);
                }
            }
            let mut seen = [false; 3];
            let mut previous = expected.len();
            let mut accessible = Snapshot::new(PhysicalSize::new(800, 600));
            for width in (100..=800).rev().step_by(10) {
                let size = PhysicalSize::new(width, 600);
                let workspace = project(&workspace_snapshot, size);
                let baseline = project(&without_quota, size);
                let count = workspace.quotas.len();
                if width == 800 {
                    assert_eq!(count, expected.len(), "{name}: both windows fit");
                }
                assert!(count <= previous, "{name}: narrowing cannot restore a chip");
                previous = count;
                seen[count] = true;
                // Only the suffix survives: the chip closest to the tabs falls first.
                let shown = &expected[expected.len() - count..];
                let shown_ids = &ids[expected.len() - count..expected.len()];
                assert_eq!(workspace.terminal, baseline.terminal, "{name}");
                accessible.set_workspace(Some(&workspace));
                let update = accessible.tree();
                let mut children = vec![TAB_LIST, NEW_TAB];
                children.extend_from_slice(shown_ids);
                children.extend([SHORTCUTS, CLOSE_TAB, PANE_PANEL]);
                assert_eq!(node(&update, WINDOW).children(), children, "{name}/{width}");
                for id in &ids {
                    assert_eq!(
                        update
                            .nodes
                            .iter()
                            .filter(|(node_id, _)| node_id == id)
                            .count(),
                        usize::from(shown_ids.contains(id)),
                        "{name}/{width}: each visible chip has its own stable node"
                    );
                }
                for (index, (quota, (label, detail, other))) in
                    workspace.quotas.iter().zip(shown).enumerate()
                {
                    assert_eq!(quota.label, *label, "{name}/{width}");
                    assert_eq!(quota.accessible_label, format!("Codex {label}"), "{name}");
                    assert!(quota.description.starts_with("Codex quota "), "{name}");
                    assert!(quota.description.contains(detail), "{name}");
                    assert!(!quota.description.contains(other), "{name}");
                    assert!(!quota.description.contains("Unix time"), "{name}");
                    if name.contains("stale") {
                        assert!(quota.description.contains("state: stale"));
                        assert!(quota.pace.is_none());
                    }
                    assert_eq!(quota.logo.width, metrics.font_size, "{name}");
                    assert_eq!(quota.logo.height, metrics.font_size, "{name}");
                    assert!(
                        quota.rect.contains(quota.logo.left, quota.logo.top),
                        "{name}"
                    );
                    assert!(
                        quota.logo.right() <= quota.rect.right()
                            && quota.logo.bottom() <= quota.rect.bottom(),
                        "{name}"
                    );
                    assert_eq!(
                        workspace.hit_test(
                            quota.rect.left + quota.rect.width / 2.0,
                            quota.rect.height / 2.0
                        ),
                        Some(crate::WorkspaceHit::Quota(index)),
                        "{name}"
                    );
                    let quota_node = node(&update, shown_ids[index]);
                    assert_eq!(quota_node.role(), Role::Label, "{name}");
                    assert_eq!(
                        quota_node.value(),
                        Some(quota.accessible_label.as_str()),
                        "{name}"
                    );
                    assert_eq!(
                        quota_node.description(),
                        Some(quota.description.as_str()),
                        "{name}"
                    );
                    assert_eq!(quota_node.bounds(), Some(rect(quota.rect)), "{name}");
                    assert!(!quota_node.supports_action(Action::Click), "{name}");
                    assert!(!quota_node.supports_action(Action::Focus), "{name}");
                }
                for pair in workspace.quotas.windows(2) {
                    assert_eq!(pair[0].rect.right(), pair[1].rect.left, "{name}");
                }
                if let Some(first) = workspace.quotas.first() {
                    assert_eq!(workspace.drag_region.right(), first.rect.left, "{name}");
                    assert!(
                        (workspace.quotas.last().unwrap().rect.right()
                            - workspace.controls[1].rect.left)
                            .abs()
                            < 0.01,
                        "{name}"
                    );
                } else {
                    assert_eq!(workspace.tab_viewport, baseline.tab_viewport, "{name}");
                    assert_eq!(workspace.drag_region, baseline.drag_region, "{name}");
                    assert_eq!(workspace.controls, baseline.controls, "{name}");
                }
            }
            assert!(
                seen[..=expected.len()].iter().all(|seen| *seen),
                "{name}: each chip falls separately"
            );
        }
    }

    #[test]
    fn two_provider_chips_share_layout_without_losing_identity_or_freshness() {
        use eon_workspace_protocol::v52::{ClaudeQuota, ClaudeQuotaState};
        let five_hour = CodexQuotaWindow {
            duration_minutes: 300,
            remaining_percent: 98,
            resets_at: Some(4000),
            scope: None,
        };
        let seven_day = CodexQuotaWindow {
            duration_minutes: 10080,
            remaining_percent: 100,
            resets_at: Some(100000),
            scope: None,
        };
        let fable = CodexQuotaWindow {
            remaining_percent: 60,
            scope: Some("Fable".into()),
            ..seven_day.clone()
        };
        let muse = CodexQuotaWindow {
            remaining_percent: 30,
            scope: Some("Muse".into()),
            ..seven_day.clone()
        };
        // EONW may carry Claude's windows in either order, or only one of them; a scoped
        // window follows the unscoped ones whatever its place.
        let claude_windows = [
            vec![seven_day.clone(), five_hour.clone()],
            vec![seven_day.clone()],
            vec![fable.clone(), five_hour.clone(), seven_day],
            // Several scopes keep their EONW order and distinct identities.
            vec![muse, five_hour, fable],
        ];
        for state in [ClaudeQuotaState::Fresh, ClaudeQuotaState::Stale] {
            // Only fresh windows are judged for pace.
            let (suffix, freshness, pace, last) = match state {
                ClaudeQuotaState::Fresh => (
                    "",
                    "fresh",
                    " At this pace it lasts until reset.",
                    "\nLasts until reset at this pace",
                ),
                ClaudeQuotaState::Stale => (" old", "stale", "", "\nData is stale"),
            };
            for windows in &claude_windows {
                for providers in 0..4 {
                    for scale in [1.0, 1.25, 2.0] {
                        let metrics = CellMetrics::for_scale(scale);
                        let snapshot = WorkspaceSnapshot {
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
                                persistent_id: Some(format!("ps-{:048x}", 1)),
                                registration_error: None,
                                name: None,
                                tab_count: 1,
                                attention: None,
                                recency: 0,
                            }],
                            active_tab: "t1".into(),
                            geometry: PopupGeometry {
                                side_margin: 8.0,
                                vertical_margin: 4.0,
                            },
                            entries: vec![],
                            tabs: vec![workspace_tab("t1", &["p1"], "p1")],
                            codex_quota: (providers & 1 != 0).then_some(CodexQuota {
                                state: CodexQuotaState::Fresh,
                                observed_at: 1000,
                                windows: vec![
                                    CodexQuotaWindow {
                                        duration_minutes: 300,
                                        remaining_percent: 74,
                                        resets_at: Some(2000),
                                        scope: None,
                                    },
                                    CodexQuotaWindow {
                                        duration_minutes: 10080,
                                        remaining_percent: 42,
                                        resets_at: Some(20000),
                                        scope: None,
                                    },
                                ],
                            }),
                            claude_quota: (providers & 2 != 0).then(|| ClaudeQuota {
                                state,
                                observed_at: 1000,
                                windows: windows.clone(),
                            }),
                            sidebar: eon_workspace_protocol::v52::Sidebar::Closed,
                            attention_queue: Vec::new(),
                            google_quota: None,
                            google_quota_failure: None,
                            codex_quota_failure: None,
                            claude_quota_failure: None,
                            running: None,
                            busy: None,
                        };
                        // Thursday 1 January 1970, 00:16:40 UTC, as the readings were observed.
                        let now = jiff::Timestamp::from_second(1000)
                            .unwrap()
                            .to_zoned(jiff::tz::TimeZone::UTC);
                        let project = |snapshot: &WorkspaceSnapshot, width| {
                            WorkspaceScene::from_snapshot_with_bar(
                                snapshot,
                                EonBar {
                                    now: Some(&now),
                                    ..EonBar::default()
                                },
                                PhysicalSize::new(width, 600),
                                metrics,
                                0.0,
                                0.0,
                                |_, text| {
                                    (
                                        text.to_owned(),
                                        text.chars().count() as f32 * 10.0 * scale as f32,
                                    )
                                },
                                None,
                            )
                        };
                        let identities = |workspace: &WorkspaceScene| {
                            workspace
                                .quotas
                                .iter()
                                .map(|quota| {
                                    (
                                        quota.provider,
                                        quota.window.map(|window| match window {
                                            QuotaWindowIdentity::Codex { duration, .. }
                                            | QuotaWindowIdentity::Claude(duration) => duration,
                                            QuotaWindowIdentity::Google(_) => {
                                                unreachable!("no Google selectors")
                                            }
                                            QuotaWindowIdentity::ClaudeScoped(index) => {
                                                u32::MAX - u32::from(index)
                                            }
                                        }),
                                    )
                                })
                                .collect::<Vec<_>>()
                        };
                        // Both providers have one chip per window, five-hour first.
                        let mut expected = Vec::new();
                        if providers & 1 != 0 {
                            expected.extend([
                                (QuotaProvider::Codex, Some(300)),
                                (QuotaProvider::Codex, Some(10080)),
                            ]);
                        }
                        if providers & 2 != 0 {
                            for minutes in [300, 10080] {
                                if windows.iter().any(|window| {
                                    window.scope.is_none() && window.duration_minutes == minutes
                                }) {
                                    expected.push((QuotaProvider::Claude, Some(minutes)));
                                }
                            }
                            let scoped = windows.iter().filter(|window| window.scope.is_some());
                            for (index, _) in scoped.enumerate() {
                                expected
                                    .push((QuotaProvider::Claude, Some(u32::MAX - index as u32)));
                            }
                        }
                        assert_eq!(identities(&project(&snapshot, 3600)), expected);
                        for width in [3600, 1800, 800, 700, 450, 180, 100] {
                            let size = PhysicalSize::new(width, 600);
                            let workspace = project(&snapshot, width);
                            let mut absent = snapshot.clone();
                            absent.codex_quota = None;
                            absent.claude_quota = None;
                            assert_eq!(
                                workspace.terminal,
                                project(&absent, width).terminal,
                                "quota does not resize the terminal"
                            );
                            // Chips fall one by one, the one closest to the tabs first.
                            let shown = identities(&workspace);
                            assert_eq!(shown, expected[expected.len() - shown.len()..]);
                            if width <= 180 || providers == 0 {
                                assert!(shown.is_empty());
                            }
                            let mut accessible = Snapshot::new(size);
                            accessible.set_workspace(Some(&workspace));
                            let update = accessible.tree();
                            let mut children = vec![TAB_LIST, NEW_TAB];
                            for (index, quota) in workspace.quotas.iter().enumerate() {
                                let id = quota_id(quota);
                                assert!(!children.contains(&id), "quota node IDs are distinct");
                                children.push(id);
                                let node = node(&update, id);
                                assert_eq!(node.value(), Some(quota.accessible_label.as_str()));
                                assert_eq!(node.bounds(), Some(rect(quota.rect)));
                                assert!(!node.supports_action(Action::Click));
                                assert!(!node.supports_action(Action::Focus));
                                assert_eq!(
                                    workspace.hit_test(
                                        quota.rect.left + quota.rect.width / 2.0,
                                        quota.rect.height / 2.0
                                    ),
                                    Some(crate::WorkspaceHit::Quota(index))
                                );
                                assert!(quota.rect.left >= workspace.drag_region.right());
                                assert!(
                                    quota.rect.right() <= workspace.controls[1].rect.left + 0.01
                                );
                                if let Some(next) = workspace.quotas.get(index + 1) {
                                    assert!(quota.rect.right() <= next.rect.left + 0.01);
                                }
                                if quota.provider != QuotaProvider::Claude {
                                    continue;
                                }
                                // A Claude chip shows and describes only its own window.
                                let (label, detail, other, reset) = match quota.window {
                                    Some(QuotaWindowIdentity::Claude(300)) => (
                                        "4h10m/5h 98%",
                                        "5h window: 98% remaining; observed 4h10m into 5h.",
                                        "7d",
                                        "at 01:06",
                                    ),
                                    Some(QuotaWindowIdentity::ClaudeScoped(index)) => match windows
                                        .iter()
                                        .filter_map(|window| window.scope.as_deref())
                                        .nth(usize::from(index))
                                    {
                                        Some("Fable") => (
                                            "Fable 5d20h/7d 60%",
                                            "Fable-only 7d window: 60% remaining; observed 5d20h into 7d.",
                                            "5h",
                                            "Fri 03:46",
                                        ),
                                        _ => (
                                            "Muse 5d20h/7d 30%",
                                            "Muse-only 7d window: 30% remaining; observed 5d20h into 7d.",
                                            "5h",
                                            "Fri 03:46",
                                        ),
                                    },
                                    _ => (
                                        "5d20h/7d 100%",
                                        "7d window: 100% remaining; observed 5d20h into 7d.",
                                        "5h",
                                        "Fri 03:46",
                                    ),
                                };
                                assert_eq!(quota.label, format!("{label}{suffix}"));
                                let (pace, last) = if state == ClaudeQuotaState::Fresh
                                    && matches!(
                                        quota.window,
                                        Some(QuotaWindowIdentity::Claude(300 | 10080))
                                    ) {
                                    ("", "")
                                } else {
                                    (pace, last)
                                };
                                assert_eq!(
                                    quota.accessible_label,
                                    format!("Claude {label}{suffix}")
                                );
                                assert_eq!(
                                    quota.description,
                                    format!("Claude quota state: {freshness}. {detail}{pace}")
                                );
                                assert!(!quota.description.contains(other));
                                // Hover lists the window, its reset in local time and its pace
                                // or staleness, without the share and time the chip shows.
                                let window = detail.split(':').next().unwrap();
                                assert_eq!(
                                    quota.tooltip,
                                    format!("Claude {window}\nResets {reset}{last}")
                                );
                            }
                            children.extend([SHORTCUTS, CLOSE_TAB, PANE_PANEL]);
                            assert_eq!(node(&update, WINDOW).children(), children);
                            assert!(workspace.tab_viewport.width > 0.0);
                            assert!(
                                workspace
                                    .controls
                                    .iter()
                                    .all(|control| control.rect.right() <= width as f32 + 0.01)
                            );
                            // Chips fall in order: Codex 5h, Codex 7d, Claude 5h, Claude 7d.
                            if providers == 3
                                && windows.len() == 2
                                && scale == 1.0
                                && state == ClaudeQuotaState::Fresh
                            {
                                let labels = workspace
                                    .quotas
                                    .iter()
                                    .map(|quota| quota.label.as_str())
                                    .collect::<Vec<_>>();
                                match width {
                                    1800 => assert_eq!(
                                        labels,
                                        [
                                            "4h43m/5h 74%",
                                            "6d18h/7d 42%",
                                            "4h10m/5h 98%",
                                            "5d20h/7d 100%"
                                        ]
                                    ),
                                    800 => assert_eq!(
                                        labels,
                                        ["6d18h/7d 42%", "4h10m/5h 98%", "5d20h/7d 100%"]
                                    ),
                                    700 => assert_eq!(labels, ["4h10m/5h 98%", "5d20h/7d 100%"]),
                                    450 => assert_eq!(labels, ["5d20h/7d 100%"]),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn linked_scene(revision: u64, uri: &str) -> Scene {
        Scene {
            revision,
            columns: 1,
            rows: 1,
            screen: Screen::Primary,
            title: "shell".into(),
            working_directory: String::new(),
            graphics: SceneGraphics::default(),
            background: Color::default(),
            foreground: Color::default(),
            cursor: None,
            content: vec![DrawRow {
                wrapped: false,
                wrap_continuation: false,
                cells: vec![DrawCell {
                    width: CellWidth::Narrow,
                    text: "x".into(),
                    hyperlink: uri.into(),
                    style: DrawStyle {
                        foreground: Color::default(),
                        background: Color::default(),
                        underline_color: Color::default(),
                        bold: false,
                        italic: false,
                        faint: false,
                        blink: false,
                        invisible: false,
                        strikethrough: false,
                        overline: false,
                        selected: false,
                        background_is_default: true,
                        protected: false,
                        underline: Underline::None,
                    },
                }],
            }],
        }
    }

    #[test]
    fn attention_inbox_names_filters_rows_and_highlight() {
        use crate::AttentionFilter;
        use eon_workspace_protocol::v52::{
            Attention, AttentionRecord, AttentionState, QueueEntry, Sidebar, WorkspaceInfo,
        };
        let size = PhysicalSize::new(1400, 700);
        let mut workspace = WorkspaceSnapshot {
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
            tabs: vec![
                workspace_tab("t3", &["p3"], "p3"),
                workspace_tab("t1", &["p1"], "p1"),
            ],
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
            sidebar: Sidebar::Open,
            attention_queue: vec![QueueEntry {
                workspace: "s2".into(),
                tab: "t2".into(),
                target: "p2".into(),
                attention: Attention {
                    state: AttentionState::NeedsInput,
                    record: Some(AttentionRecord {
                        kind: None,
                        progress: None,
                        app: "codex".into(),
                        name: String::new(),
                        title: "Check API".into(),
                        message: "Approve?".into(),
                        changed_at: 0,
                        stale: false,
                        others: 0,
                    }),
                },
            }],
        };
        for (tab, target, state) in [
            ("t1", "p1", AttentionState::Error),
            ("t3", "p3", AttentionState::Finished),
        ] {
            let mut entry = workspace.attention_queue[0].clone();
            entry.workspace = "s1".into();
            entry.tab = tab.into();
            entry.target = target.into();
            entry.attention.state = state;
            entry.attention.record.as_mut().unwrap().stale = true;
            let source = workspace
                .tabs
                .iter_mut()
                .find(|item| item.id == tab)
                .unwrap();
            source.columns[0].panes[0].attention = Some(entry.attention.clone());
            source.attention_rollup = Some(state);
            workspace.attention_queue.push(entry);
        }
        let viewer = DialogScene::attention_inbox(
            &workspace,
            AttentionFilter::All,
            Some(("t2", "p2")),
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0,
        );
        let mut snapshot = Snapshot::new(size);
        snapshot.set_dialog(Some(&viewer));
        let update = snapshot.tree();
        assert_eq!(node(&update, DIALOG).label(), Some("Attention inbox"));
        assert_eq!(node(&update, DIALOG).role(), Role::Dialog);
        for (index, name) in ["All, 3", "Needs input, 1", "Error, 1", "Finished, 1"]
            .iter()
            .enumerate()
        {
            let id = tree_node_id(&update, name);
            assert_eq!(node(&update, id).role(), Role::Button);
            assert_eq!(node(&update, id).is_selected(), Some(index == 0));
        }
        let row = &viewer.attention_rows[0];
        let id = tree_node_id(&update, &row.accessible_label);
        assert!(row.accessible_label.contains(", in session Review"));
        assert_eq!(update.focus, id);
        assert_eq!(snapshot.action_target(CONTENT, Action::Focus), None);
        assert_eq!(
            viewer
                .attention_rows
                .iter()
                .map(|row| row.target.as_str())
                .collect::<Vec<_>>(),
            ["p2", "p1", "p3"]
        );
        assert_eq!(row.detail, "now · Review");
        assert_eq!(row.message.as_deref(), Some("Approve?"));
        assert_eq!(row.accessible_label.matches("session Review").count(), 1);
        let sidebar = WorkspaceScene::from_snapshot(
            &workspace,
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.len() as f32 * 10.0),
        );
        let local = &viewer.attention_rows[1];
        assert!(local.detail.contains("2  t1 · p1"));
        assert!(local.glyph.dimmed);
        assert_eq!(local.message, None);
        assert_eq!(
            local.accessible_label,
            sidebar.sidebar_row("p1").unwrap().accessible_label
        );
        assert_eq!(
            snapshot.action_target(id, Action::Click),
            Some(AccessibilityTarget::InboxRow {
                tab: "t2".into(),
                target: "p2".into(),
                activate: true
            })
        );
        let filter = tree_node_id(&update, "Error, 1");
        assert_eq!(
            snapshot.action_target(filter, Action::Click),
            Some(AccessibilityTarget::InboxFilter(AttentionFilter::Error))
        );
        let empty = DialogScene::attention_inbox(
            &workspace,
            AttentionFilter::All,
            None,
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0,
        );
        snapshot.set_dialog(Some(&empty));
        assert_eq!(
            snapshot.tree().focus,
            tree_node_id(&snapshot.tree(), "All, 3")
        );
        let original = workspace.attention_queue[0].clone();
        workspace.attention_queue = (0..256)
            .map(|index| {
                let mut entry = original.clone();
                entry.target = format!("p{}", index + 4);
                entry
            })
            .collect();
        let short = PhysicalSize::new(1000, 200);
        let first = DialogScene::attention_inbox(
            &workspace,
            AttentionFilter::All,
            Some(("t2", "p4")),
            short,
            CellMetrics::for_scale(1.0),
            0.0,
            0,
        );
        assert!(first.attention_rows[0].rect.height > first.content.height);
        for scroll in [
            first.content.height,
            CellMetrics::for_scale(1.0).height * 3.0,
        ] {
            let paged = DialogScene::attention_inbox(
                &workspace,
                AttentionFilter::All,
                Some(("t2", "p4")),
                short,
                CellMetrics::for_scale(1.0),
                scroll,
                0,
            );
            assert_eq!(
                paged.attention_highlight_scroll(),
                scroll,
                "a partly visible oversized row must not reset wheel or page scrolling"
            );
        }
        for scale in [1.0, 1.3, 2.0] {
            for size in [PhysicalSize::new(1, 1), PhysicalSize::new(240, 160), size] {
                let metrics = CellMetrics::for_scale(scale);
                let dialog = DialogScene::attention_inbox(
                    &workspace,
                    AttentionFilter::All,
                    Some(("t2", "p259")),
                    size,
                    metrics,
                    0.0,
                    0,
                );
                if dialog.content.height > dialog.attention_rows[0].rect.height {
                    let target = dialog.attention_scrolled_target(dialog.scroll).unwrap();
                    assert_ne!(
                        target.1, "p259",
                        "paging keeps the highlight on visible rows"
                    );
                }
                let scroll = dialog.attention_highlight_scroll();
                let dialog = DialogScene::attention_inbox(
                    &workspace,
                    AttentionFilter::All,
                    Some(("t2", "p259")),
                    size,
                    metrics,
                    scroll,
                    0,
                );
                assert!(dialog.max_scroll.is_finite());
                assert!(
                    dialog.bounds.right() <= size.width as f32
                        && dialog.bounds.bottom() <= size.height as f32
                );
                assert!(
                    dialog.attention_rows.last().unwrap().rect.top >= dialog.content.top - 0.01
                );
                assert!(
                    dialog.attention_rows.last().unwrap().rect.bottom()
                        <= dialog.content.bottom() + 0.01
                        || dialog.content.height
                            < dialog.attention_rows.last().unwrap().rect.height
                );
            }
        }
        workspace.attention_queue.clear();
        for filter in AttentionFilter::ALL {
            let dialog = DialogScene::attention_inbox(
                &workspace,
                filter,
                None,
                size,
                CellMetrics::for_scale(1.0),
                0.0,
                0,
            );
            snapshot.set_dialog(Some(&dialog));
            let tree = snapshot.tree();
            let selected = tree_node_id(&tree, &format!("{}, 0", filter.label()));
            assert_eq!(tree.focus, selected);
            assert_eq!(node(&tree, selected).is_selected(), Some(true));
            assert_eq!(
                dialog.empty,
                Some(match filter {
                    AttentionFilter::All => "No agent needs attention",
                    AttentionFilter::NeedsInput => "No agent in needs input",
                    AttentionFilter::Error => "No agent in error",
                    AttentionFilter::Finished => "No agent in finished",
                })
            );
        }
    }

    #[test]
    fn shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog() {
        let size = PhysicalSize::new(320, 180);
        let viewer = DialogScene::new(
            DialogKind::Shortcuts { locked: false },
            vec![ShortcutGroup::new(
                "Host",
                vec![ShortcutRow::new("Alt+/", "Show or close shortcuts")],
            )],
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            &crate::CellText(CellMetrics::for_scale(1.0)),
        );
        let mut snapshot = Snapshot::new(size);
        snapshot.dialog = Some(viewer);
        let update = snapshot.tree();

        assert_eq!(node(&update, WINDOW).children(), &[DIALOG]);
        assert_eq!(node(&update, DIALOG).role(), Role::Dialog);
        assert!(node(&update, DIALOG).is_modal());
        let toggle = eon_workspace_protocol::shortcuts::shortcut(
            eon_workspace_protocol::shortcuts::Action::ToggleViewer,
        )
        .trigger
        .display_label_for(eon_workspace_protocol::shortcuts::Platform::CURRENT);
        assert!(
            node(&update, DIALOG)
                .description()
                .unwrap()
                .contains(&toggle)
        );

        assert_eq!(update.focus, DIALOG);
        tree_node_id(&update, "Host");
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| { node.value() == Some("Alt+/ — Show or close shortcuts") })
        );
        assert_eq!(snapshot.action_target(CONTENT, Action::Focus), None);

        // The final-close prompt is an alert whose rows name what stops.
        snapshot.dialog = Some(DialogScene::new(
            DialogKind::CloseLastTab {
                terminals: 2,
                detach: Some("Alt+Shift+D".into()),
                workspace: None,
            },
            vec![ShortcutGroup::new(
                "",
                vec![
                    ShortcutRow::new("Pane", "p1"),
                    ShortcutRow::new("Popup", "Agent"),
                ],
            )],
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            &crate::CellText(CellMetrics::for_scale(1.0)),
        ));
        let update = snapshot.tree();
        let prompt = node(&update, DIALOG);
        assert_eq!(prompt.role(), Role::AlertDialog);
        assert!(prompt.is_modal());
        assert_eq!(prompt.label(), Some("Close the last tab?"));
        assert_eq!(
            prompt.description(),
            Some(
                "This quits the window and stops 2 terminals. Press Enter to quit, \
                 Escape to cancel, or Alt+Shift+D to keep it running instead."
            )
        );
        assert_eq!(update.focus, DIALOG);
        let rows = prompt
            .children()
            .iter()
            .map(|id| node(&update, *id).value())
            .collect::<Vec<_>>();
        assert_eq!(rows, [Some("Pane p1"), Some("Popup Agent")]);
        // While other workspaces remain, Enter closes the shown one instead.
        snapshot.dialog = Some(DialogScene::new(
            DialogKind::CloseLastTab {
                terminals: 1,
                detach: None,
                workspace: Some("s2".into()),
            },
            vec![ShortcutGroup::new("", vec![ShortcutRow::new("Pane", "p1")])],
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            &crate::CellText(CellMetrics::for_scale(1.0)),
        ));
        assert_eq!(
            node(&snapshot.tree(), DIALOG).description(),
            Some(
                "This closes session s2 and stops 1 terminal. Press Enter to close it \
                 or Escape to cancel."
            )
        );
        // The quit prompt is the same alert, naming the busy terminals.
        snapshot.dialog = Some(DialogScene::new(
            DialogKind::QuitWindow {
                terminals: Some(2),
                running: 1,
                detach: Some("Alt+Shift+D".into()),
            },
            vec![ShortcutGroup::new("", vec![ShortcutRow::new("Pane", "p1")])],
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            &crate::CellText(CellMetrics::for_scale(1.0)),
        ));
        let update = snapshot.tree();
        let prompt = node(&update, DIALOG);
        assert_eq!(prompt.role(), Role::AlertDialog);
        assert_eq!(prompt.label(), Some("Quit this window?"));
        assert_eq!(
            prompt.description(),
            Some(
                "This stops 2 terminals; 1 still running. Press Enter to quit, \
                 Escape to cancel, or Alt+Shift+D to keep it running instead."
            )
        );
        assert_eq!(node(&update, prompt.children()[0]).value(), Some("Pane p1"));
    }

    #[test]
    fn visible_links_offer_only_open_and_copy_and_retire_with_the_scene() {
        let mut snapshot = Snapshot::new(PhysicalSize::new(800, 600));
        let first_scene = linked_scene(1, "https://example.com/one");
        snapshot.content = first_scene.accessible_content();
        snapshot.columns = Some(first_scene.columns);
        snapshot.status.clear();
        snapshot.set_links(Some(&first_scene), Some(7));

        let first = snapshot.tree();
        let first_link = tree_node_id(&first, "https://example.com/one");
        let first_copy = tree_node_id(&first, "Copy https://example.com/one");
        assert_eq!(node(&first, first_link).role(), Role::Link);
        assert!(node(&first, first_link).supports_action(Action::Click));
        assert!(!node(&first, first_link).supports_action(Action::CustomAction));
        assert!(!node(&first, first_link).supports_action(Action::Focus));
        assert_eq!(node(&first, first_copy).role(), Role::Button);
        assert!(node(&first, first_copy).supports_action(Action::Click));
        assert!(!node(&first, first_copy).supports_action(Action::CustomAction));
        assert!(!node(&first, first_copy).supports_action(Action::Focus));
        assert_eq!(
            snapshot.action_target(first_link, Action::Click),
            Some(AccessibilityTarget::Link {
                row: 0,
                column: 0,
                copy: false,
            })
        );
        assert_eq!(
            snapshot.action_target(first_copy, Action::Click),
            Some(AccessibilityTarget::Link {
                row: 0,
                column: 0,
                copy: true,
            })
        );
        assert_eq!(snapshot.action_target(first_copy, Action::Focus), None);

        snapshot.set_links(Some(&first_scene), None);
        assert_eq!(snapshot.action_target(first_link, Action::Click), None);
        assert_eq!(snapshot.action_target(first_copy, Action::Click), None);

        let second_scene = linked_scene(2, "https://example.com/two");
        snapshot.content = second_scene.accessible_content();
        snapshot.columns = Some(second_scene.columns);
        snapshot.set_links(Some(&second_scene), Some(8));
        let second = snapshot.tree();
        let second_link = tree_node_id(&second, "https://example.com/two");
        assert_ne!(first_link, second_link);
        assert_eq!(snapshot.action_target(first_link, Action::Click), None);

        {
            let mut scoped = Snapshot::rune(true);
            let metrics = CellMetrics::for_scale(1.0);
            let viewport = window_rect(snapshot.size);
            let clip = SceneRect {
                width: 80.0,
                ..viewport
            };
            let narrow = SceneRect {
                width: metrics.padding + metrics.width / 2.0,
                ..viewport
            };
            // Per link (the tail never changes): Some(true) keeps, Some(false) replaces, None goes.
            let (mut runtime, mut previous) = (None, [None; 2]);
            for (revision, uri, epoch, clip, kept) in [
                (1, "one", 7, clip, [Some(false); 2]),
                (2, "one", 7, clip, [Some(true); 2]),
                (3, "one", 7, narrow, [Some(true); 2]),
                (4, "one", 8, narrow, [Some(false); 2]),
                (5, "two", 8, narrow, [Some(false), Some(true)]),
                (6, "two", 8, SceneRect::default(), [None; 2]),
            ] {
                let mut scene = linked_scene(revision, &format!("https://example.com/{uri}"));
                let tail = linked_scene(revision, "https://example.com/tail");
                (scene.rows, scene.content) = (2, [scene.content, tail.content].concat());
                let specs = scoped.rune_update(
                    None,
                    None,
                    Some((&scene, viewport, clip)),
                    Some(epoch),
                    Some(WorkspaceFocus::Terminal),
                    None,
                    snapshot.size,
                    metrics,
                );
                let ids = [(uri, kept[0]), ("tail", kept[1])].map(|(uri, kept)| {
                    kept.map(|_| {
                        let link = format!("https://example.com/{uri}");
                        let open = tree_node_id(&specs, &link);
                        let copy = tree_node_id(&specs, &format!("Copy {link}"));
                        assert!(node(&specs, open).bounds().unwrap().x1 <= f64::from(clip.right()));
                        assert_eq!(node(&specs, copy).bounds(), None);
                        assert!(node(&specs, copy).supports_action(Action::Click));
                        [open, copy]
                    })
                });
                let links = specs.nodes.iter().filter(|(_, n)| n.role() == Role::Link);
                assert_eq!(links.count(), kept.iter().flatten().count());
                let tree = assert_rune_projection_in(&mut runtime, scoped.clone(), specs, 1.0);
                let nodes = tree
                    .nodes
                    .iter()
                    .map(|(id, n)| (n.author_id().unwrap_or(""), *id));
                let held = nodes.collect::<HashMap<_, _>>();
                for ((ids, kept), last) in ids.into_iter().zip(kept).zip(&mut previous) {
                    let now = ids.map(|ids| (ids, ids.map(|id| held[&*scoped.rune_key(id)])));
                    if let Some((old, reader)) = *last {
                        let same = now.map(|now| now.0) == Some(old);
                        assert_eq!(same, kept == Some(true), "step {revision}");
                        assert_eq!(now.map(|now| now.1) == Some(reader), same);
                        let live = old.map(|id| scoped.action_target(id, Action::Click).is_some());
                        assert_eq!(live, [same; 2], "step {revision}");
                    }
                    *last = now;
                }
            }
        }

        let oversized = "x".repeat(MAX_LINK_BYTES + 1);
        let oversized_scene = linked_scene(2, &oversized);
        snapshot.set_links(Some(&oversized_scene), Some(9));
        let oversized = snapshot.tree();
        let failure = format!("Link target exceeds {MAX_LINK_BYTES} bytes");
        tree_node_id(&oversized, &failure);
        tree_node_id(&oversized, &format!("Copy {failure}"));
    }

    #[test]
    fn scene_notice_preserves_terminal_content_and_adds_an_alert() {
        let update = Snapshot {
            title: "shell".into(),
            content: AccessibleText {
                rows: vec![AccessibleRow {
                    value: "terminal content".into(),
                    character_lengths: "terminal content"
                        .chars()
                        .map(|character| character.len_utf8() as u8)
                        .collect(),
                    column_spans: (0..16).map(|column| column..column + 1).collect(),
                }],
                selection: None,
            },
            status: "renderer failure".into(),
            columns: Some(16),
            ..Snapshot::new(PhysicalSize::new(800, 600))
        }
        .tree();
        assert_eq!(node(&update, CONTENT).role(), Role::Terminal);
        assert_eq!(
            node(&update, text_run_id(0)).value(),
            Some("terminal content")
        );
        assert_eq!(node(&update, STATUS).role(), Role::Alert);
        assert_eq!(node(&update, STATUS).label(), Some("renderer failure"));
        assert_eq!(
            node(&update, STATUS).live(),
            Some(accesskit::Live::Assertive)
        );
        assert_eq!(node(&update, WINDOW).children(), &[CONTENT, STATUS]);
    }

    #[test]
    fn rune_status_without_a_terminal_or_workspace_stays_an_assertive_alert() {
        let snapshot = Snapshot {
            status: "Orbit connection lost: drop".into(),
            size: PhysicalSize::new(800, 600),
            ..Snapshot::rune(false)
        };
        let update = snapshot.tree();
        assert_eq!(node(&update, WINDOW).children(), &[STATUS]);
        assert_eq!(
            node(&update, STATUS).live(),
            Some(accesskit::Live::Assertive)
        );
        assert_rune_projection(snapshot, update, 1.0);
    }

    #[test]
    fn authoritative_selection_uses_accesskit_text_positions() {
        let update = Snapshot {
            title: "shell".into(),
            content: AccessibleText {
                rows: vec![
                    AccessibleRow {
                        value: "one\n".into(),
                        character_lengths: vec![1, 1, 1, 1],
                        column_spans: vec![0..1, 1..2, 2..3, 3..3],
                    },
                    AccessibleRow {
                        value: "界".into(),
                        character_lengths: vec![3],
                        column_spans: std::iter::once(0..2).collect(),
                    },
                ],
                selection: Some(AccessibleSelection {
                    anchor: AccessiblePosition {
                        row: 0,
                        character_index: 1,
                    },
                    focus: AccessiblePosition {
                        row: 1,
                        character_index: 1,
                    },
                }),
            },
            status: String::new(),
            columns: Some(4),
            ..Snapshot::new(PhysicalSize::new(800, 600))
        }
        .tree();
        assert_eq!(
            node(&update, CONTENT).children(),
            &[text_run_id(0), text_run_id(1)]
        );
        assert_eq!(node(&update, text_run_id(0)).role(), Role::TextRun);
        assert_eq!(node(&update, text_run_id(0)).value(), Some("one\n"));
        assert_eq!(
            node(&update, CONTENT).text_selection(),
            Some(&TextSelection {
                anchor: TextPosition {
                    node: text_run_id(0),
                    character_index: 1,
                },
                focus: TextPosition {
                    node: text_run_id(1),
                    character_index: 1,
                },
            })
        );
    }

    #[test]
    fn text_geometry_preserves_atomic_cell_spans() {
        let mut scene = linked_scene(1, "");
        let cell = scene.content[0].cells[0].clone();
        let oversized = format!("e{}", "\u{301}".repeat(128));
        scene.columns = 7;
        scene.rows = 2;
        scene.content[0].cells = [
            ("A", CellWidth::Narrow, false),
            ("e\u{301}", CellWidth::Narrow, true),
            ("界", CellWidth::Wide, true),
            ("", CellWidth::SpacerTail, true),
            ("", CellWidth::Narrow, true),
            (oversized.as_str(), CellWidth::Wide, false),
            ("", CellWidth::SpacerTail, false),
        ]
        .into_iter()
        .map(|(text, width, selected)| {
            let mut cell = cell.clone();
            cell.text = text.into();
            cell.width = width;
            cell.style.selected = selected;
            cell
        })
        .collect();
        let mut blank = cell;
        blank.text.clear();
        scene.content.push(DrawRow {
            cells: vec![blank; 7],
            ..scene.content[0].clone()
        });
        let content = scene.accessible_content();

        for scale in [1.0, 1.25, 1.5, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            let update = Snapshot {
                content: content.clone(),
                columns: Some(scene.columns),
                metrics,
                ..Snapshot::new(PhysicalSize::new(800, 600))
            }
            .tree();
            let row = node(&update, text_run_id(0));
            assert_eq!(row.value(), Some("Ae\u{301}界 \u{fffd}\n"));
            assert_eq!(row.character_lengths(), [1, 3, 3, 1, 3, 1]);
            assert_eq!(
                row.character_positions(),
                Some(
                    [0.0, 1.0, 2.0, 4.0, 5.0, 7.0]
                        .map(|x| x * metrics.width)
                        .as_slice()
                ),
                "scale {scale}"
            );
            assert_eq!(
                row.character_widths(),
                Some(
                    [1.0, 1.0, 2.0, 1.0, 2.0, 0.0]
                        .map(|x| x * metrics.width)
                        .as_slice()
                ),
                "scale {scale}"
            );

            let row_bounds = SceneRect {
                left: metrics.padding,
                top: metrics.padding,
                width: 7.0 * metrics.width,
                height: metrics.height,
            };
            let clip = SceneRect {
                left: metrics.padding + 1.5 * metrics.width,
                top: metrics.padding + 0.25 * metrics.height,
                width: 4.5 * metrics.width,
                height: 0.5 * metrics.height,
            };
            let clipped = text_run(&content.rows[0], row_bounds, Some(clip), metrics.width);
            assert_eq!(clipped.bounds(), Some(rect(clip)));
            assert_eq!(
                clipped.character_positions(),
                Some(
                    [0.0, 0.0, 0.5, 2.5, 3.5, 4.5]
                        .map(|x| x * metrics.width)
                        .as_slice()
                )
            );
            assert_eq!(
                clipped.character_widths(),
                Some(
                    [0.0, 0.5, 2.0, 1.0, 1.0, 0.0]
                        .map(|x| x * metrics.width)
                        .as_slice()
                )
            );
            let hidden = text_run(&content.rows[0], row_bounds, None, metrics.width);
            assert_eq!(hidden.bounds(), None);
            assert_eq!(hidden.character_positions(), None);
            assert_eq!(hidden.value(), row.value());
            assert_eq!(hidden.character_lengths(), row.character_lengths());
        }
    }

    #[test]
    fn text_runs_follow_the_rendered_cell_grid() {
        let row = AccessibleRow {
            value: String::new(),
            character_lengths: Vec::new(),
            column_spans: Vec::new(),
        };
        let update = Snapshot {
            content: AccessibleText {
                rows: vec![row.clone(); 32],
                selection: None,
            },
            status: String::new(),
            columns: Some(93),
            ..Snapshot::new(PhysicalSize::new(960, 600))
        }
        .tree();
        assert!(node(&update, CONTENT).clips_children());
        assert_eq!(
            node(&update, text_run_id(0)).bounds(),
            Some(Rect {
                x0: 12.0,
                y0: 12.0,
                x1: 942.0,
                y1: 30.0,
            })
        );
        assert_eq!(
            node(&update, text_run_id(31)).bounds(),
            Some(Rect {
                x0: 12.0,
                y0: 570.0,
                x1: 942.0,
                y1: 588.0,
            })
        );

        let fonts = crate::FontSetup::new(&crate::FontSettings {
            family: Some("DejaVu Sans Mono".into()),
            size: 20.0,
            line_height: 1.5,
            ..Default::default()
        })
        .unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let metrics = fonts.metrics(scale);
            let update = Snapshot {
                content: AccessibleText {
                    rows: vec![row.clone(); 2],
                    selection: None,
                },
                status: String::new(),
                metrics,
                columns: Some(3),
                ..Snapshot::new(PhysicalSize::new(400, 300))
            }
            .tree();
            let second_row = node(&update, text_run_id(1)).bounds();

            assert_eq!(
                second_row,
                Some(rect(SceneRect {
                    left: metrics.padding,
                    top: metrics.padding + metrics.height,
                    width: metrics.width * 3.0,
                    height: metrics.height,
                })),
                "scale {scale}"
            );
        }
    }

    fn assert_rune_projection(snapshot: Snapshot, specs: TreeUpdate, scale: f32) {
        assert_rune_projection_in(&mut None, snapshot, specs, scale);
    }

    /// Projects into `runtime`, kept across calls as a window's, and returns the tree it holds.
    fn assert_rune_projection_in(
        runtime: &mut Option<rune::Runtime<(Snapshot, TreeUpdate, f32)>>,
        snapshot: Snapshot,
        mut specs: TreeUpdate,
        scale: f32,
    ) -> TreeUpdate {
        use accesskit_consumer::{FilterResult, common_filter};
        for (id, node) in &mut specs.nodes {
            node.set_author_id(snapshot.rune_key(*id));
        }
        let size = (
            snapshot.size.width as f32 / scale,
            snapshot.size.height as f32 / scale,
        );
        let expected = accesskit_consumer::Tree::new(specs.clone(), true);
        let state = (snapshot, specs, scale);
        let rt = runtime.get_or_insert_with(|| {
            rune::Runtime::new(
                state.clone(),
                |(snapshot, specs, scale), _| {
                    snapshot
                        .rune_view(specs, *scale)
                        .on_a11y_action(|_: &mut (Snapshot, TreeUpdate, f32), _, _, _| true)
                },
                size,
                rune::Env::new(true, scale),
            )
        });
        rt.update(|current, _| *current = state);
        rt.window_focus(true);
        rt.frame(0.0);
        let held = rt.accessibility_tree();
        let actual = accesskit_consumer::Tree::new(held.clone(), true);
        let mut parents = vec![(expected.state().root(), actual.state().root())];
        while let Some((expected, actual)) = parents.pop() {
            let actual = actual
                .children()
                .filter(|node| node.data().author_id().is_some())
                .collect::<Vec<_>>();
            assert_eq!(expected.children().len(), actual.len());
            for (want, got) in expected.children().zip(actual) {
                let clipped = got.data().clips_children();
                assert_eq!(want.data().clips_children(), clipped);
                let got = if clipped {
                    assert_eq!(got.children().len(), 1);
                    got.children().next().unwrap()
                } else {
                    got
                };
                let (lhs, rhs) = (want.data(), got.data());
                let id = lhs.author_id();
                macro_rules! compare {
                    ($($property:ident),+ $(,)?) => {
                        $(assert_eq!(lhs.$property(), rhs.$property(), "{id:?} {}", stringify!($property));)+
                    };
                }
                compare!(
                    author_id,
                    role,
                    label,
                    value,
                    description,
                    is_selected,
                    is_expanded,
                    is_modal,
                    is_read_only,
                    orientation,
                    scroll_y,
                    scroll_y_min,
                    scroll_y_max,
                    live,
                );
                for action in [
                    Action::Click,
                    Action::Focus,
                    Action::ScrollIntoView,
                    Action::ScrollDown,
                    Action::SetScrollOffset,
                    Action::Expand,
                    Action::Collapse,
                ] {
                    assert_eq!(lhs.supports_action(action), rhs.supports_action(action));
                }
                let bounds = lhs
                    .bounds()
                    .filter(|b| !b.is_empty() || lhs.supports_action(Action::Focus));
                match (bounds, rhs.bounds()) {
                    (Some(want), Some(got)) => {
                        assert_eq!(want.is_empty(), got.is_empty());
                        for (want, got) in [want.x0, want.y0, want.x1, want.y1]
                            .into_iter()
                            .zip([got.x0, got.y0, got.x1, got.y1])
                        {
                            // Rune snaps the drawn box, then rounds AX origin and extent separately.
                            assert!((want / f64::from(scale) - got).abs() <= 1.0 / 16.0);
                        }
                    }
                    (want, got) => assert_eq!(want, got, "{id:?}"),
                }
                assert_eq!(common_filter(&got), FilterResult::Include);
                assert_eq!(want.is_focused(), got.is_focused());
                parents.push((want, got));
            }
        }
        held
    }

    #[test]
    fn workspace_accessibility_uses_visible_intersections() {
        let columns = 4;
        let workspace_snapshot = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            tabs: vec![
                workspace_tab(
                    "t1",
                    &["pane-1", "pane-2", "pane-3", "pane-4", "pane-5", "pane-6"],
                    "pane-1",
                ),
                workspace_tab("t2", &["pane-7"], "pane-7"),
                workspace_tab("t3", &["pane-8"], "pane-8"),
            ],
            geometry: eon_workspace_protocol::v52::PopupGeometry {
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
            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let metrics = CellMetrics::for_scale(scale);
            let size = PhysicalSize::new(100, (140.0 * scale) as u32);
            let workspace = WorkspaceScene::from_snapshot(
                &workspace_snapshot,
                size,
                metrics,
                20.0,
                20.0,
                |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
            );
            let mut snapshot = Snapshot {
                content: AccessibleText {
                    rows: vec![
                        AccessibleRow {
                            value: "one\n".into(),
                            character_lengths: vec![1; 4],
                            column_spans: vec![0..1, 1..2, 2..3, 3..3],
                        },
                        AccessibleRow {
                            value: "two".into(),
                            character_lengths: vec![1; 3],
                            column_spans: vec![0..1, 1..2, 2..3],
                        },
                    ],
                    selection: None,
                },
                status: String::new(),
                metrics,
                columns: Some(columns),
                workspace_focus: Some(WorkspaceFocus::Panes),
                ..Snapshot::new(size)
            };
            snapshot.set_workspace(Some(&workspace));
            let tab = snapshot.tab_ids["t1"];
            let pane = snapshot.pane_ids["pane-1"];
            let update = snapshot.tree();
            assert!(node(&update, TAB_LIST).clips_children());
            assert!(node(&update, PANE_PANEL).clips_children());
            assert!(node(&update, CONTENT).clips_children());
            assert_eq!(
                node(&update, tab).bounds(),
                workspace.tabs[0]
                    .rect
                    .intersection(workspace.tab_viewport)
                    .map(rect)
            );
            assert_eq!(
                node(&update, pane).bounds(),
                workspace.panes[0]
                    .rect
                    .intersection(workspace.header_viewport)
                    .map(rect)
            );
            for pane in &workspace.panes {
                let button = node(&update, snapshot.pane_ids[&pane.id]);
                assert_eq!(
                    button.bounds(),
                    pane.rect.intersection(workspace.header_viewport).map(rect)
                );
                assert_eq!(button.role(), Role::Button);
                assert!(button.supports_action(Action::Click));
                assert!(button.supports_action(Action::Focus));
            }
            assert_eq!(
                node(&update, CONTENT).bounds(),
                workspace.visible_terminal().map(rect)
            );
            let second_row = SceneRect {
                left: workspace.terminal.left + metrics.padding,
                top: workspace.terminal.top + metrics.padding + metrics.height,
                width: f32::from(columns) * metrics.width,
                height: metrics.height,
            }
            .intersection(workspace.visible_terminal().unwrap())
            .unwrap();
            assert_eq!(
                node(&update, text_run_id(1)).bounds(),
                Some(rect(second_row))
            );

            let fully_clipped = WorkspaceScene::from_snapshot(
                &workspace_snapshot,
                size,
                metrics,
                workspace.tab_scroll_limit(),
                workspace.pane_scroll_limit(),
                |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
            );
            assert_eq!(fully_clipped.visible_terminal(), None);
            snapshot.set_workspace(Some(&fully_clipped));
            let update = snapshot.tree();
            assert_eq!(node(&update, tab).bounds(), None);
            assert_eq!(node(&update, pane).bounds(), None);
            assert_eq!(node(&update, CONTENT).bounds(), None);
            assert_eq!(node(&update, text_run_id(0)).bounds(), None);
            assert!(node(&update, tab).supports_action(Action::Click));
            assert!(node(&update, tab).supports_action(Action::Focus));
            assert!(node(&update, pane).supports_action(Action::Click));
            assert!(node(&update, pane).supports_action(Action::Focus));
            assert_eq!(node(&update, text_run_id(0)).value(), Some("one\n"));
            assert_eq!(node(&update, PANE_PANEL).children().first(), Some(&pane));
            assert_eq!(update.focus, pane);

            for (scene, clicked) in [(&workspace, true), (&fully_clipped, false)] {
                let mut scoped = Snapshot::rune(true);
                let specs = scoped.rune_update(
                    Some(scene),
                    None,
                    None,
                    None,
                    Some(WorkspaceFocus::Tabs),
                    None,
                    size,
                    metrics,
                );
                let tab = node(&specs, scoped.tab_ids["t1"]);
                assert_eq!(tab.supports_action(Action::Click), clicked);
                assert!(tab.supports_action(Action::Focus));
                assert_eq!(
                    tab.bounds().filter(|b| b.is_empty()).map(|b| b.origin()),
                    (!clicked).then_some(rect(scene.tab_viewport).origin())
                );
                assert_rune_projection(scoped, specs, scale as f32);
            }
        }
    }

    #[test]
    fn stack_close_buttons_are_accessible_targets() {
        use eon_workspace_protocol::v52::CloseEnd;

        // Three one-pane Stacks with the middle one selected, so a column's position is never
        // its place in the scene's selected-first list.
        let mut tab = workspace_tab("t1", &["p1"], "p1");
        for id in ["p2", "p3"] {
            tab.columns.extend(workspace_tab("t1", &[id], id).columns);
        }
        tab.selected_pane = Some("p2".into());
        let scene = workspace_scene("t1", vec![tab]);
        assert_eq!(scene.selected_column, 1);
        let size = PhysicalSize::new(800, 600);
        let mut snapshot = Snapshot::new(size);
        snapshot.set_workspace(Some(&scene));
        let update = snapshot.tree();
        let children = node(&update, PANE_PANEL).children();
        let place = |id: NodeId| children.iter().position(|child| *child == id).unwrap();
        for index in 0..3 {
            let action = HeadingAction::CloseStack(index);
            let id = NodeId(67 + index as u64);
            // A button on the scene's target, named by its Stack, listed before that
            // column's panes.
            let button = node(&update, id);
            assert_eq!(button.role(), Role::Button);
            assert_eq!(
                button.label(),
                Some(format!("Close Stack {}", index + 1).as_str())
            );
            assert_eq!(
                button.bounds(),
                Some(rect(scene.heading_action(action).unwrap()))
            );
            let pane = snapshot.pane_ids[format!("p{}", index + 1).as_str()];
            assert_eq!(place(id) + 1, place(pane));
            // Click closes that Stack and Focus rests on its button, selected column or not.
            for (request, activate) in [(Action::Click, true), (Action::Focus, false)] {
                assert!(button.supports_action(request));
                assert_eq!(
                    snapshot.action_target(id, request),
                    Some(AccessibilityTarget::HeadingAction { action, activate })
                );
            }
            snapshot.workspace_focus = Some(WorkspaceFocus::HeadingAction(action));
            assert_eq!(snapshot.tree().focus, id);
        }
        // A fourth column's ID names nothing while the tab has three.
        assert_eq!(snapshot.action_target(NodeId(70), Action::Click), None);

        // The Stack close prompt is an alert dialog labelled by its title, described as the
        // final-close prompt is.
        let prompt = |end, detach: Option<&str>| {
            let mut snapshot = Snapshot::new(size);
            snapshot.dialog = Some(DialogScene::new(
                DialogKind::CloseStack {
                    stack: Some(2),
                    terminals: 2,
                    running: 1,
                    end,
                    session: "work".into(),
                    detach: detach.map(Into::into),
                    changed: false,
                },
                vec![ShortcutGroup::new(
                    "",
                    vec![
                        ShortcutRow::new("Pane", "p2"),
                        ShortcutRow::new("Pane", "p3 · running"),
                    ],
                )],
                size,
                CellMetrics::for_scale(1.0),
                0.0,
                &crate::CellText(CellMetrics::for_scale(1.0)),
            ));
            let update = snapshot.tree();
            let dialog = node(&update, DIALOG);
            assert_eq!(dialog.role(), Role::AlertDialog);
            assert!(dialog.is_modal());
            assert_eq!(update.focus, DIALOG);
            let rows = dialog
                .children()
                .iter()
                .map(|id| node(&update, *id).value().map(str::to_owned))
                .collect::<Vec<_>>();
            assert_eq!(
                rows,
                [
                    Some("Pane p2".to_owned()),
                    Some("Pane p3 · running".to_owned())
                ]
            );
            (
                dialog.label().map(str::to_owned),
                dialog.description().map(str::to_owned),
            )
        };
        assert_eq!(
            prompt(CloseEnd::Column, None),
            (
                Some("Close Stack 2?".to_owned()),
                Some(
                    "This stops 2 terminals; 1 still running. Press Enter to close it or \
                     Escape to cancel."
                        .to_owned()
                )
            )
        );
        assert_eq!(
            prompt(CloseEnd::Session, Some("Alt+Shift+D")).1.as_deref(),
            Some(
                "This closes session work and stops 2 terminals; 1 still running. Press Enter \
                 to close it, Escape to cancel, or Alt+Shift+D to keep it running instead."
            )
        );
        assert_eq!(
            prompt(CloseEnd::Window, Some("Alt+Shift+D")).1.as_deref(),
            Some(
                "This quits the window and stops 2 terminals; 1 still running. Press Enter to \
                 quit, Escape to cancel, or Alt+Shift+D to keep it running instead."
            )
        );
    }

    #[test]
    fn agent_sidebar_region_follows_the_header_and_names_its_empty_state() {
        use eon_workspace_protocol::v52::{AttentionState, Sidebar};

        let mut workspace = WorkspaceSnapshot {
            workspaces: vec![eon_workspace_protocol::v52::WorkspaceInfo {
                id: "s1".into(),
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            tabs: vec![workspace_tab("t1", &["p1"], "p1")],
            ..crate::scene::tests::bar::one_pane_snapshot()
        };
        let size = PhysicalSize::new(1400, 600);
        let tree = |workspace: &WorkspaceSnapshot, size| {
            let scene = WorkspaceScene::from_snapshot(
                workspace,
                size,
                CellMetrics::for_scale(1.0),
                0.0,
                0.0,
                |_, text| (text.to_owned(), text.len() as f32 * 10.0),
            );
            let mut snapshot = Snapshot::new(size);
            snapshot.set_workspace(Some(&scene));
            (scene, snapshot.tree())
        };

        let (scene, update) = tree(&workspace, size);
        assert_eq!(
            node(&update, WINDOW).children(),
            [TAB_LIST, NEW_TAB, SHORTCUTS, CLOSE_TAB, SIDEBAR, PANE_PANEL]
        );
        let sidebar = node(&update, SIDEBAR);
        assert_eq!(sidebar.role(), Role::Complementary);
        assert_eq!(sidebar.label(), Some("Agent sidebar"));
        assert_eq!(sidebar.bounds(), Some(rect(scene.sidebar().unwrap())));
        assert_eq!(sidebar.scroll_y(), Some(0.0));
        assert_eq!(sidebar.scroll_y_max(), Some(0.0));
        assert_eq!(sidebar.children(), [SIDEBAR_HIDE, SIDEBAR_EMPTY_STATE]);
        // The Agents heading's Hide button is a button on its drawn target.
        let hide = node(&update, SIDEBAR_HIDE);
        assert_eq!(hide.role(), Role::Button);
        assert_eq!(hide.label(), Some("Hide agent sidebar"));
        assert_eq!(
            hide.bounds(),
            Some(rect(
                scene.heading_action(HeadingAction::HideSidebar).unwrap()
            ))
        );
        let mut focused = Snapshot::new(size);
        focused.set_workspace(Some(&scene));
        for (action, activate) in [(Action::Click, true), (Action::Focus, false)] {
            assert!(hide.supports_action(action));
            assert_eq!(
                focused.action_target(SIDEBAR_HIDE, action),
                Some(AccessibilityTarget::HeadingAction {
                    action: HeadingAction::HideSidebar,
                    activate,
                })
            );
        }
        focused.workspace_focus = Some(WorkspaceFocus::HeadingAction(HeadingAction::HideSidebar));
        assert_eq!(focused.tree().focus, SIDEBAR_HIDE);
        assert_eq!(
            node(&update, SIDEBAR_EMPTY_STATE).value(),
            Some(SIDEBAR_EMPTY)
        );
        assert!(!sidebar.supports_action(Action::Click) && !sidebar.supports_action(Action::Focus));

        // Attention replaces the empty state with each tab's heading and its rows, which are
        // named buttons that take focus and jump.
        workspace.tabs[0].columns[0].panes[0].attention =
            Some(eon_workspace_protocol::v52::Attention {
                state: AttentionState::NeedsInput,
                record: Some(eon_workspace_protocol::v52::AttentionRecord {
                    kind: None,
                    progress: None,
                    app: "claude-code".into(),
                    name: String::new(),
                    title: "Review".into(),
                    message: "Allow edits?".into(),
                    changed_at: 0,
                    stale: false,
                    others: 0,
                }),
            });
        workspace.tabs[0].attention_rollup = Some(AttentionState::NeedsInput);
        let scene = WorkspaceScene::from_snapshot_with_zoom(
            &workspace,
            EonBar::default(),
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.len() as f32 * 10.0),
            None,
            false,
            crate::SidebarView {
                now: 0,
                focused: Some("p1"),
                scroll: 0.0,
            },
        );
        let mut snapshot = Snapshot::new(size);
        snapshot.set_workspace(Some(&scene));
        let update = snapshot.tree();
        let (heading, row) = (snapshot.sidebar_ids["t1"], snapshot.sidebar_ids["p1"]);
        assert_eq!(
            node(&update, SIDEBAR).children(),
            [SIDEBAR_HIDE, heading, row]
        );
        assert!(
            update
                .nodes
                .iter()
                .all(|(id, _)| *id != SIDEBAR_EMPTY_STATE)
        );
        assert_eq!(node(&update, heading).role(), Role::Heading);
        assert_eq!(node(&update, heading).label(), Some("1  t1"));
        let button = node(&update, row);
        assert_eq!(button.role(), Role::Button);
        assert_eq!(
            button.label(),
            Some(
                "Needs input: Claude in tab 1, t1, p1, current, Review, changed just now: \
                 Allow edits?"
            )
        );
        assert!(button.supports_action(Action::Click) && button.supports_action(Action::Focus));
        for (action, activate) in [(Action::Click, true), (Action::Focus, false)] {
            assert_eq!(
                snapshot.action_target(row, action),
                Some(AccessibilityTarget::SidebarRow {
                    target: "p1".into(),
                    activate,
                })
            );
        }
        assert_eq!(snapshot.action_target(heading, Action::Click), None);
        // The focused row is the tree's focus while the sidebar holds keyboard focus.
        assert_eq!(update.focus, CONTENT);
        snapshot.workspace_focus = Some(WorkspaceFocus::Sidebar);
        assert_eq!(snapshot.tree().focus, row);

        let pane = workspace.tabs[0].columns[0].panes[0].clone();
        workspace.tabs[0].columns[0].panes = (1..=20)
            .map(|index| {
                let mut pane = pane.clone();
                pane.id = format!("p{index}");
                pane
            })
            .collect();
        let scrolled = WorkspaceScene::from_snapshot_with_zoom(
            &workspace,
            crate::EonBar::default(),
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.len() as f32 * 10.0),
            None,
            false,
            crate::SidebarView {
                scroll: 180.5,
                ..crate::SidebarView::default()
            },
        );
        snapshot.set_workspace(Some(&scrolled));
        let update = snapshot.tree();
        assert_eq!(node(&update, SIDEBAR).scroll_y(), Some(180.5));
        assert_eq!(
            node(&update, SIDEBAR).scroll_y_max(),
            Some(f64::from(scrolled.sidebar_max_scroll()))
        );
        assert_eq!(
            node(&update, row).bounds(),
            Some(rect(SceneRect::default()))
        );
        assert_eq!(
            node(&update, SIDEBAR).children().len(),
            22,
            "hidden rows remain addressable"
        );
        {
            snapshot.rune = true;
            assert_rune_projection(snapshot.clone(), snapshot.tree(), 1.0);
            let mut scoped = Snapshot::rune(true);
            scoped.size = size;
            scoped.set_workspace(Some(&scrolled));
            assert!(scrolled.heading_action(HeadingAction::HidePopup).is_none());
            for focus in [
                WorkspaceFocus::Panes,
                WorkspaceFocus::PaneAction(PaneHeaderAction::Zoom),
                WorkspaceFocus::PaneAction(PaneHeaderAction::Close),
                WorkspaceFocus::HeadingAction(HeadingAction::HideSidebar),
                WorkspaceFocus::HeadingAction(HeadingAction::HidePopup),
            ] {
                scoped.workspace_focus = Some(focus);
                assert_eq!(scoped.tree().focus, WINDOW, "{focus:?}");
            }
        }

        // Closed or hidden for width, the region leaves the tree.
        for (sidebar, width) in [(Sidebar::Closed, 1400), (Sidebar::Open, 1000)] {
            workspace.sidebar = sidebar;
            let (_, update) = tree(&workspace, PhysicalSize::new(width, 600));
            assert!(!node(&update, WINDOW).children().contains(&SIDEBAR));
            assert!(update.nodes.iter().all(|(id, _)| *id != SIDEBAR));
        }
    }

    #[test]
    fn shortcut_hints_are_read_only_and_keep_the_shortcuts_button() {
        let size = PhysicalSize::new(800, 600);
        let metrics = CellMetrics::for_scale(1.0);
        let workspace = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            tabs: vec![workspace_tab("t1", &["p1"], "p1")],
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
            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let hint = |modifiers: &str, names: &str, key: &str, action: &str| crate::ShortcutHint {
            modifiers: modifiers.into(),
            modifier_names: names.into(),
            key: key.into(),
            label: action.to_lowercase(),
            short: action.to_lowercase(),
            description: action.into(),
            section: if action == "Git" {
                crate::HintSection::Popups
            } else {
                crate::HintSection::Actions
            },
            accessible_label: if names.is_empty() {
                format!("{key} — {action}")
            } else {
                format!("{names}+{key} — {action}")
            },
            priority: 0,
        };
        let footer = crate::ShortcutHintsScene::new(
            vec![
                hint("AS", "Alt+Shift", "T", "Create tab"),
                hint("A", "Alt", "M", "Create pane"),
                hint("AS", "Alt+Shift", "W", "Close active tab"),
                hint("AS", "Alt+Shift", "J", "Git"),
                hint("", "", "Escape", "Terminal"),
            ],
            size,
            metrics,
            None,
            None,
            |text| text.len() as f32 * 10.0,
        );
        let project = |footer| {
            WorkspaceScene::from_snapshot_with_bar(
                &workspace,
                EonBar::default(),
                size,
                metrics,
                0.0,
                0.0,
                |_, text| (text.to_owned(), text.len() as f32 * 10.0),
                footer,
            )
        };
        let mut snapshot = Snapshot::new(size);
        snapshot.set_workspace(Some(&project(Some(footer))));
        let update = snapshot.tree();
        let hints = node(&update, HINTS);
        assert_eq!(hints.role(), Role::Group);
        assert_eq!(hints.label(), Some("Eon shortcut hints"));
        // Each keycap names its modifiers in full and reads its chords by section; the expanded
        // hints follow in one label. None of them takes focus or a click.
        let children = hints.children().to_vec();
        assert_eq!(children.len(), 3);
        let read = |id| {
            let node = node(&update, id);
            assert_eq!(node.role(), Role::Label);
            assert!(!node.supports_action(Action::Focus));
            assert!(!node.supports_action(Action::Click));
            (
                node.label().map(str::to_owned),
                node.value().map(str::to_owned),
            )
        };
        assert_eq!(
            read(children[0]),
            (
                Some("Alt+Shift shortcuts".into()),
                Some(
                    "Actions: Alt+Shift+T — Create tab; Alt+Shift+W — Close active tab; \
                     Popups: Alt+Shift+J — Git"
                        .into()
                )
            )
        );
        assert_eq!(
            read(children[1]),
            (
                Some("Alt shortcuts".into()),
                Some("Actions: Alt+M — Create pane".into())
            )
        );
        assert_eq!(
            read(children[2]),
            (
                Some("Other shortcuts".into()),
                Some("Escape — Terminal".into())
            )
        );
        assert!(!hints.supports_action(Action::Focus));
        assert!(!hints.supports_action(Action::Click));
        assert!(node(&update, WINDOW).children().contains(&SHORTCUTS));
        assert!(snapshot.action_target(SHORTCUTS, Action::Click).is_some());
        snapshot.set_workspace(Some(&project(None)));
        let update = snapshot.tree();
        assert!(!update.nodes.iter().any(|(id, _)| *id == HINTS));
        assert!(node(&update, WINDOW).children().contains(&SHORTCUTS));
        assert!(snapshot.action_target(SHORTCUTS, Action::Focus).is_some());
    }

    #[test]
    fn eon_bar_buttons_share_scene_bounds_and_separate_focus_from_activation() {
        let workspace = workspace_scene(
            "t2",
            vec![
                workspace_tab("t1", &["pane-a"], "pane-a"),
                workspace_tab("t2", &["pane-b"], "pane-b"),
            ],
        );
        let mut snapshot = Snapshot::new(PhysicalSize::new(800, 600));
        snapshot.set_workspace(Some(&workspace));

        let (new_tab_label, shortcuts_label, close_tab_label) = if cfg!(target_os = "macos") {
            (
                "New tab — Option+Shift+T",
                "Keyboard shortcuts — Option+/",
                "Close tab — Option+Shift+W",
            )
        } else {
            (
                "New tab — Alt+Shift+T",
                "Keyboard shortcuts — Alt+/",
                "Close tab — Alt+Shift+W",
            )
        };

        for (id, control, label) in [
            (NEW_TAB, WorkspaceHeaderControl::NewTab, new_tab_label),
            (
                SHORTCUTS,
                WorkspaceHeaderControl::Shortcuts,
                shortcuts_label,
            ),
            (CLOSE_TAB, WorkspaceHeaderControl::CloseTab, close_tab_label),
        ] {
            let update = snapshot.tree();
            let control_node = node(&update, id);
            assert_eq!(control_node.role(), Role::Button);
            assert_eq!(control_node.label(), Some(label));
            assert_eq!(
                control_node.bounds(),
                Some(rect(
                    workspace
                        .controls
                        .iter()
                        .find(|candidate| candidate.kind == control)
                        .unwrap()
                        .rect,
                ))
            );
            assert!(control_node.supports_action(Action::Focus));
            assert!(control_node.supports_action(Action::Click));
            assert_eq!(
                snapshot.action_target(id, Action::Focus),
                Some(AccessibilityTarget::HeaderControl {
                    control,
                    activate: false,
                })
            );
            assert_eq!(
                snapshot.action_target(id, Action::Click),
                Some(AccessibilityTarget::HeaderControl {
                    control,
                    activate: true,
                })
            );
            snapshot.workspace_focus = Some(WorkspaceFocus::Header(control));
            assert_eq!(snapshot.tree().focus, id);
        }

        assert_eq!(
            node(&snapshot.tree(), CLOSE_TAB).description(),
            Some("Active tab t2")
        );

        // A configured popup on Alt+Shift+T takes New tab's key, so its name drops the chord.
        let taken = WorkspaceScene::from_snapshot(
            &WorkspaceSnapshot {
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
                    persistent_id: Some(format!("ps-{:048x}", 1)),
                    registration_error: None,
                    name: None,
                    tab_count: 1,
                    attention: None,
                    recency: 0,
                }],
                active_tab: "t1".into(),
                tabs: vec![workspace_tab("t1", &["pane-a"], "pane-a")],
                geometry: PopupGeometry {
                    side_margin: 8.0,
                    vertical_margin: 4.0,
                },
                entries: vec![PopupEntry {
                    id: "files".into(),
                    label: "Files".into(),
                    shortcut: PopupKey::Bound(Shortcut {
                        modifiers: eon_workspace_protocol::v52::ALT
                            | eon_workspace_protocol::v52::SHIFT,
                        key: "KeyT".into(),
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
                sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                attention_queue: Vec::new(),
            },
            PhysicalSize::new(800, 600),
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
        );
        snapshot.set_workspace(Some(&taken));
        let update = snapshot.tree();
        assert_eq!(node(&update, NEW_TAB).label(), Some("New tab"));
        assert_eq!(node(&update, CLOSE_TAB).label(), Some(close_tab_label));
    }

    #[test]
    fn workspace_label_leads_the_tabs_as_read_only_text() {
        use crate::{HeaderText, WorkspaceHit};

        let metrics = CellMetrics::for_scale(1.0);
        let tabs = (1..=6)
            .map(|n| {
                let pane = format!("p{n}");
                workspace_tab(&format!("t{n}"), &[&pane], &pane)
            })
            .collect::<Vec<_>>();
        let snapshot = |names: &[Option<&str>], shown: &str| WorkspaceSnapshot {
            focus: None,
            released_shortcuts: Default::default(),
            input_locked: false,
            input_lock: crate::fixture_input_lock(),
            generation: "g1-00000000000000000000000000000001".into(),
            created_build: "g1-00000000000000000000000000000001".into(),
            active_build: "g1-00000000000000000000000000000001".into(),
            workspace: shown.into(),
            active_workspace: "s1".into(),
            workspaces: names
                .iter()
                .enumerate()
                .map(|(index, name)| eon_workspace_protocol::v52::WorkspaceInfo {
                    id: format!("s{}", index + 1),
                    persistent_id: Some(format!("s{}", index + 1)),
                    registration_error: None,
                    name: name.map(Into::into),
                    tab_count: 1,
                    attention: None,
                    recency: 0,
                })
                .collect(),
            active_tab: "t1".into(),
            tabs: tabs.clone(),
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
            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let picker = "Sessions — Alt+Shift+S";
        let project = |snapshot: &WorkspaceSnapshot, width, picker, tab_scroll| {
            WorkspaceScene::from_snapshot_with_bar(
                snapshot,
                EonBar {
                    workspace_picker: picker,
                    ..EonBar::default()
                },
                PhysicalSize::new(width, 600),
                metrics,
                tab_scroll,
                0.0,
                // Ten pixels a character, fitted by whole characters.
                |kind, text| {
                    let kept = match kind {
                        HeaderText::Fit(width) => (width / 10.0) as usize,
                        _ => usize::MAX,
                    };
                    let text = text.chars().take(kept).collect::<String>();
                    let width = text.chars().count() as f32 * 10.0;
                    (text, width)
                },
                None,
            )
        };
        fn label_hit(scene: &WorkspaceScene) -> Option<WorkspaceHit<'_>> {
            let rect = scene.workspace_label.as_ref().unwrap().rect;
            scene.hit_test(rect.left + rect.width / 2.0, rect.top + rect.height / 2.0)
        }

        // One unnamed workspace leaves the bar as it is without the label.
        let plain = project(&snapshot(&[None], "s1"), 1200, Some(picker), 0.0);
        assert!(plain.workspace_label.is_none());
        assert_eq!(plain, project(&snapshot(&[None], "s1"), 1200, None, 0.0));
        assert_eq!(plain.tab_viewport.left, 0.0);
        let mut accessible = Snapshot::new(PhysicalSize::new(1200, 600));
        accessible.set_workspace(Some(&plain));
        let tree = accessible.tree();
        assert_eq!(node(&tree, WINDOW).children()[0], TAB_LIST);
        assert!(tree.nodes.iter().all(|(id, _)| *id != WORKSPACE_LABEL));

        // Two workspaces: the shown one's name and position lead the tabs.
        let two = snapshot(&[None, Some("notes")], "s2");
        let scene = project(&two, 1200, Some(picker), 0.0);
        let label = scene.workspace_label.as_ref().unwrap();
        assert_eq!(label.label, "notes 2/2");
        assert_eq!(label.rect.left, plain.tabs[0].rect.left);
        assert!(label.rect.right() < scene.tab_viewport.left);
        assert_eq!(scene.tabs[0].rect.left, scene.tab_viewport.left);
        assert_eq!(label_hit(&scene), Some(WorkspaceHit::WorkspaceLabel));
        accessible.set_workspace(Some(&scene));
        let tree = accessible.tree();
        assert_eq!(
            node(&tree, WINDOW).children()[..2],
            [WORKSPACE_LABEL, TAB_LIST]
        );
        let text = node(&tree, WORKSPACE_LABEL);
        assert_eq!(text.role(), Role::Label);
        assert_eq!(text.value(), Some("Session notes, 2 of 2"));
        assert_eq!(text.description(), Some(picker));
        assert_eq!(text.bounds(), Some(rect(label.rect)));
        for action in [Action::Focus, Action::Click] {
            assert!(!text.supports_action(action));
            assert_eq!(accessible.action_target(WORKSPACE_LABEL, action), None);
        }
        // Tabs scrolled to their end stay inside their viewport, after the label.
        let scrolled = project(&two, 500, Some(picker), f32::MAX);
        assert!(scrolled.tab_scroll() > 0.0);
        assert_eq!(label_hit(&scrolled), Some(WorkspaceHit::WorkspaceLabel));

        // Another workspace that needs input badges the label's corner, with the sidebar open,
        // and moves neither the label nor the tabs; the shown one's own attention badges nothing.
        let mut own = two.clone();
        own.workspaces[1].attention = Some(eon_workspace_protocol::v52::AttentionState::NeedsInput);
        assert_eq!(project(&own, 1200, Some(picker), 0.0), scene);
        let mut waiting = two.clone();
        waiting.workspaces[0].attention =
            Some(eon_workspace_protocol::v52::AttentionState::NeedsInput);
        let badged = project(&waiting, 1200, Some(picker), 0.0);
        assert!(badged.sidebar().is_some());
        let badged_label = badged.workspace_label.as_ref().unwrap();
        let badge = badged_label.badge.unwrap();
        assert_eq!(
            badge.state,
            eon_workspace_protocol::v52::AttentionState::NeedsInput
        );
        assert!(badge.rect.right() > badged_label.rect.right() - badge.rect.width);
        assert_eq!(badged_label.rect, label.rect);
        assert_eq!(badged.tabs, scene.tabs);
        accessible.set_workspace(Some(&badged));
        assert_eq!(
            node(&accessible.tree(), WORKSPACE_LABEL).value(),
            Some("Session notes, 2 of 2, another session needs input")
        );

        // A long name is clipped to a tab's widest text, and the position stays whole.
        let long = "x".repeat(200);
        let clipped = project(
            &snapshot(&[Some(&long), None], "s1"),
            1200,
            Some(picker),
            0.0,
        );
        let label = clipped.workspace_label.as_ref().unwrap();
        assert!(label.label.ends_with("x 1/2"));
        assert!(
            label.rect.width
                <= WorkspaceScene::tab_text_width(PhysicalSize::new(1200, 600), metrics)
                    + metrics.padding * 2.0
        );
        assert_eq!(label.accessible_label, format!("Session {long}, 1 of 2"));

        // One named workspace shows its name alone.
        let named = project(&snapshot(&[Some("notes")], "s1"), 1200, Some(picker), 0.0);
        let label = named.workspace_label.as_ref().unwrap();
        assert_eq!(
            (label.label.as_str(), label.accessible_label.as_str()),
            ("notes", "Session notes, 1 of 1")
        );

        // Without a tooltip the label has no hover target.
        let inert = project(&two, 1200, None, 0.0);
        assert_eq!(label_hit(&inert), None);
        accessible.set_workspace(Some(&inert));
        let tree = accessible.tree();
        let text = node(&tree, WORKSPACE_LABEL);
        assert_eq!(text.description(), None);

        // Under width pressure quota chips yield first and the label next, before it would
        // shrink the tabs below their minimum; nothing overlaps.
        let mut quota = two.clone();
        quota.codex_quota = Some(CodexQuota {
            state: CodexQuotaState::Fresh,
            observed_at: 1,
            windows: vec![CodexQuotaWindow {
                duration_minutes: 300,
                remaining_percent: 74,
                resets_at: None,
                scope: None,
            }],
        });
        let (mut dropped, mut kept_over_quota) = (false, false);
        for width in (40..=1600).step_by(8) {
            let scene = project(&quota, width, Some(picker), 0.0);
            assert!(scene.quotas.is_empty() || scene.workspace_label.is_some());
            match &scene.workspace_label {
                Some(label) => {
                    assert!(label.rect.right() < scene.tab_viewport.left, "{width}");
                    assert_eq!(label_hit(&scene), Some(WorkspaceHit::WorkspaceLabel));
                    kept_over_quota |= scene.quotas.is_empty();
                }
                None => {
                    assert_eq!(scene.tab_viewport.left, 0.0, "{width}");
                    dropped = true;
                }
            }
            assert!(scene.tab_viewport.right() <= scene.controls[0].rect.left + 0.01);
            assert!(scene.controls[0].rect.right() <= scene.drag_region.left + 0.01);
            assert!(scene.drag_region.right() <= scene.controls[1].rect.left + 0.01);
        }
        assert!(dropped && kept_over_quota);
    }

    #[test]
    fn workspace_accessibility_order_matches_tabs_then_one_expanded_pane() {
        let workspace = WorkspaceScene::from_snapshot_with_bar(
            &WorkspaceSnapshot {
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
                    persistent_id: Some(format!("ps-{:048x}", 1)),
                    registration_error: None,
                    name: None,
                    tab_count: 1,
                    attention: None,
                    recency: 0,
                }],
                active_tab: "t1".into(),
                tabs: vec![
                    Tab {
                        pending: false,
                        selected_popup: None,
                        popups: Vec::new(),
                        id: "t1".into(),
                        directory: b"/tmp/eon".to_vec(),
                        selected_pane: Some("p2".into()),
                        columns: vec![eon_workspace_protocol::v52::Column {
                            panes: vec![
                                Pane {
                                    label: "p1  offline".into(),
                                    pinned_name: None,
                                    tag: None,
                                    id: "p1".into(),
                                    session: "terminal-1".into(),
                                    endpoint: b"/run/eon/one.sock".to_vec(),
                                    live: false,
                                    attention: None,
                                },
                                Pane {
                                    label: "p2  Review · ../repo".into(),
                                    pinned_name: None,
                                    tag: None,
                                    id: "p2".into(),
                                    session: "terminal-2".into(),
                                    endpoint: b"/run/eon/two.sock".to_vec(),
                                    live: true,
                                    attention: None,
                                },
                            ],
                            expanded: "p2".into(),
                        }],
                        attention_rollup: None,
                    },
                    Tab {
                        pending: false,
                        selected_popup: None,
                        popups: Vec::new(),
                        id: "t2".into(),
                        directory: b"/tmp/nova".to_vec(),
                        selected_pane: Some("p3".into()),
                        columns: vec![eon_workspace_protocol::v52::Column {
                            panes: vec![Pane {
                                label: "p3".into(),
                                pinned_name: None,
                                tag: None,
                                id: "p3".into(),
                                session: "terminal-3".into(),
                                endpoint: b"/run/eon/three.sock".to_vec(),
                                live: false,
                                attention: Some(eon_workspace_protocol::v52::Attention {
                                    state: eon_workspace_protocol::v52::AttentionState::Finished,
                                    record: Some(eon_workspace_protocol::v52::AttentionRecord {
                                        kind: None,
                                        progress: None,
                                        app: "claude-code".into(),
                                        name: String::new(),
                                        title: String::new(),
                                        message: String::new(),
                                        changed_at: 1,
                                        stale: false,
                                        others: 0,
                                    }),
                                }),
                            }],
                            expanded: "p3".into(),
                        }],
                        attention_rollup: Some(
                            eon_workspace_protocol::v52::AttentionState::Finished,
                        ),
                    },
                ],
                geometry: eon_workspace_protocol::v52::PopupGeometry {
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
                sidebar: eon_workspace_protocol::v52::Sidebar::Open,
                attention_queue: Vec::new(),
            },
            EonBar::default(),
            PhysicalSize::new(800, 600),
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
            None,
        );
        let terminal_bounds = rect(workspace.visible_terminal().unwrap());
        let mut snapshot = Snapshot {
            title: "shell".into(),
            content: AccessibleText {
                rows: vec![AccessibleRow {
                    value: "terminal".into(),
                    character_lengths: vec![1; 8],
                    column_spans: (0..8).map(|column| column..column + 1).collect(),
                }],
                selection: None,
            },
            status: String::new(),
            columns: Some(8),
            workspace_focus: Some(WorkspaceFocus::Panes),
            ..Snapshot::new(PhysicalSize::new(800, 600))
        };
        snapshot.set_workspace(Some(&workspace));
        let tab_1 = snapshot.tab_ids["t1"];
        let tab_2 = snapshot.tab_ids["t2"];
        let pane_1 = snapshot.pane_ids["p1"];
        let pane_2 = snapshot.pane_ids["p2"];
        let update = snapshot.tree();
        assert_eq!(
            node(&update, WINDOW).children(),
            &[TAB_LIST, NEW_TAB, SHORTCUTS, CLOSE_TAB, PANE_PANEL]
        );
        assert_eq!(node(&update, TAB_LIST).children(), &[tab_1, tab_2]);
        assert_eq!(
            node(&update, PANE_PANEL).children(),
            &[
                NodeId(STACK_CLOSE_START),
                pane_1,
                snapshot.pane_action_ids[0]["p1"],
                snapshot.pane_action_ids[1]["p1"],
                pane_2,
                snapshot.pane_action_ids[0]["p2"],
                snapshot.pane_action_ids[1]["p2"],
                CONTENT
            ]
        );
        assert_eq!(node(&update, tab_1).role(), Role::Tab);
        assert_eq!(node(&update, tab_1).label(), Some("Tab 1 of 2  /tmp/eon"));
        assert_eq!(
            node(&update, tab_2).label(),
            Some("Tab 2 of 2  /tmp/nova, finished")
        );
        assert_eq!(node(&update, pane_1).label(), Some("p1  offline"));
        assert_eq!(workspace.panes[1].label(), "p2  Review · ../repo");
        assert_eq!(
            node(&update, pane_2).label(),
            Some(workspace.panes[1].label())
        );
        assert_eq!(node(&update, pane_2).role(), Role::Button);
        assert_eq!(node(&update, pane_2).is_expanded(), Some(true));
        assert_eq!(node(&update, CONTENT).bounds(), Some(terminal_bounds));
        assert_eq!(update.focus, pane_2);
    }

    #[test]
    fn zoomed_tab_names_the_zoom_and_lists_only_its_pane() {
        let tab = workspace_tab("t1", &["p1", "p2", "p3"], "p2");
        let state = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            tabs: vec![tab],
            geometry: eon_workspace_protocol::v52::PopupGeometry {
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
            sidebar: eon_workspace_protocol::v52::Sidebar::Open,
            attention_queue: Vec::new(),
        };
        let project = |zoom| {
            WorkspaceScene::from_snapshot_with_zoom(
                &state,
                EonBar::default(),
                PhysicalSize::new(800, 600),
                CellMetrics::for_scale(1.0),
                0.0,
                0.0,
                |_, text| (text.to_owned(), text.chars().count() as f32 * 10.0),
                None,
                zoom,
                crate::SidebarView::default(),
            )
        };
        let normal = project(false);
        let workspace = project(true);
        let mut snapshot = Snapshot::new(PhysicalSize::new(800, 600));
        snapshot.set_workspace(Some(&normal));
        assert_eq!(snapshot.pane_ids.len(), 3);
        snapshot.set_workspace(Some(&workspace));
        let update = snapshot.tree();
        let panel = node(&update, PANE_PANEL);
        assert_eq!(panel.label(), Some("Zoomed pane p2  unavailable"));
        assert!(workspace.tabs[0].label().ends_with(" ▣"));
        assert!(!workspace.tabs[0].label().contains(" · zoom"));
        assert_eq!(
            panel.children(),
            &[
                snapshot.pane_ids["p2"],
                snapshot.pane_action_ids[0]["p2"],
                snapshot.pane_action_ids[1]["p2"],
                CONTENT
            ]
        );
        assert!(!snapshot.pane_ids.contains_key("p1"));
        assert!(!snapshot.pane_ids.contains_key("p3"));
        assert_eq!(
            node(&update, snapshot.tab_ids["t1"]).label(),
            Some("Tab 1 of 1  /tmp/t1, zoomed")
        );
        snapshot.set_workspace(Some(&normal));
        assert_eq!(snapshot.pane_ids.len(), 3);
        assert_eq!(
            node(&snapshot.tree(), PANE_PANEL).label(),
            Some("Active tab panes")
        );
    }

    #[test]
    fn popup_and_pending_attachment_expose_only_visible_accessibility_targets() {
        let size = PhysicalSize::new(800, 600);
        let mut state = WorkspaceSnapshot {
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
                persistent_id: Some(format!("ps-{:048x}", 1)),
                registration_error: None,
                name: None,
                tab_count: 1,
                attention: None,
                recency: 0,
            }],
            active_tab: "t1".into(),
            geometry: PopupGeometry {
                side_margin: 8.0,
                vertical_margin: 4.0,
            },
            entries: vec![PopupEntry {
                id: "files".into(),
                label: "Files".into(),
                shortcut: PopupKey::Bound(Shortcut {
                    modifiers: eon_workspace_protocol::v52::ALT,
                    key: "KeyY".into(),
                }),
            }],
            tabs: vec![Tab {
                id: "t1".into(),
                directory: b"/tmp/t1".to_vec(),
                pending: true,
                selected_pane: None,
                columns: Vec::new(),
                selected_popup: Some("u1".into()),
                popups: vec![Popup {
                    id: "u1".into(),
                    entry: "files".into(),
                    session: "s1".into(),
                    endpoint: b"/run/popup.sock".to_vec(),
                    attention: None,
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
        };
        let workspace = WorkspaceScene::from_snapshot(
            &state,
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * 10.0),
        );
        let mut snapshot = Snapshot {
            content: AccessibleText {
                rows: vec![AccessibleRow {
                    value: "popup".into(),
                    character_lengths: vec![1; 5],
                    column_spans: (0..5).map(|column| column..column + 1).collect(),
                }],
                selection: None,
            },
            columns: Some(6),
            workspace_focus: Some(WorkspaceFocus::Panes),
            ..Snapshot::new(size)
        };
        snapshot.set_workspace(Some(&workspace));
        let tab = snapshot.tab_ids["t1"];
        let update = snapshot.tree();
        let mut reader = accesskit_consumer::Tree::new(update.clone(), true);
        // A popup card with no area still holds its terminal rows, so the panel keeps CONTENT.
        let tiny_size = PhysicalSize::new(800, 20);
        let mut tiny = Snapshot {
            size: tiny_size,
            status: String::new(),
            ..snapshot.clone()
        };
        tiny.set_workspace(Some(&WorkspaceScene::from_snapshot(
            &state,
            tiny_size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * 10.0),
        )));
        let tiny = tiny.tree();
        accesskit_consumer::Tree::new(tiny.clone(), true);
        assert_eq!(node(&tiny, CONTENT).bounds(), None);
        assert_eq!(node(&tiny, PANE_PANEL).children(), &[CONTENT]);

        assert_eq!(node(&update, PANE_PANEL).label(), Some("Files"));
        // The popup heading's Hide button comes before the popup's terminal; the tiny popup
        // above has no title row and so no button.
        assert_eq!(node(&update, PANE_PANEL).children(), &[POPUP_HIDE, CONTENT]);
        assert!(tiny.nodes.iter().all(|(id, _)| *id != POPUP_HIDE));
        let hide = node(&update, POPUP_HIDE);
        assert_eq!(hide.role(), Role::Button);
        assert_eq!(hide.label(), Some("Hide popup Files"));
        assert_eq!(
            hide.bounds(),
            Some(rect(
                workspace.heading_action(HeadingAction::HidePopup).unwrap()
            ))
        );
        assert_eq!(
            snapshot.action_target(POPUP_HIDE, Action::Click),
            Some(AccessibilityTarget::HeadingAction {
                action: HeadingAction::HidePopup,
                activate: true,
            })
        );
        assert_eq!(snapshot.action_target(SIDEBAR_HIDE, Action::Click), None);
        assert_eq!(update.focus, CONTENT);
        assert!(node(&update, tab).supports_action(Action::Click));
        assert!(node(&update, tab).supports_action(Action::Focus));
        assert_eq!(
            snapshot.action_target(tab, Action::Click),
            Some(AccessibilityTarget::Tab("t1".into()))
        );
        snapshot.workspace_focus = Some(WorkspaceFocus::Tabs);
        assert_eq!(snapshot.tree().focus, tab);
        state.tabs[0].pending = false;
        snapshot.size = tiny_size;
        snapshot.columns = None;
        snapshot.content = AccessibleText::default();
        snapshot.status.clear();
        snapshot.set_workspace(Some(&WorkspaceScene::from_snapshot(
            &state,
            tiny_size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * 10.0),
        )));
        snapshot.workspace_focus = Some(WorkspaceFocus::Terminal);
        let attaching = snapshot.tree();
        // AccessKit panics on a node that has no parent, both as the first tree and as an update.
        accesskit_consumer::Tree::new(attaching.clone(), true);
        reader.update_and_process_changes(attaching.clone(), &mut StatusAlerts::default());
        assert!(attaching.nodes.iter().all(|(id, _)| *id != CONTENT));
        assert!(node(&attaching, PANE_PANEL).children().is_empty());
        assert_eq!(node(&attaching, PANE_PANEL).label(), Some("Files"));
        assert_eq!(attaching.focus, tab);
        assert!(node(&attaching, tab).supports_action(Action::Click));
        snapshot.workspace_focus = Some(WorkspaceFocus::Panes);
        assert_eq!(snapshot.action_target(CONTENT, Action::Click), None);
        snapshot.status = "popup action rejected".into();
        let failed = snapshot.tree();
        reader.update_and_process_changes(failed.clone(), &mut StatusAlerts::default());
        assert_eq!(node(&failed, PANE_PANEL).children(), &[CONTENT]);
        assert_eq!(node(&failed, CONTENT).role(), Role::Alert);
        assert_eq!(
            node(&failed, CONTENT).value(),
            Some("popup action rejected")
        );
        assert_eq!(failed.focus, tab);
        snapshot.status.clear();

        state.tabs.push(workspace_tab("t2", &["p2"], "p2"));
        snapshot.size = size;
        state.workspaces[0].tab_count = state.tabs.len();
        state.active_tab = "t2".into();
        let inactive_popup = WorkspaceScene::from_snapshot(
            &state,
            size,
            CellMetrics::for_scale(1.0),
            0.0,
            0.0,
            |_, text| (text.into(), text.len() as f32 * 10.0),
        );
        snapshot.set_workspace(Some(&inactive_popup));
        let active_tab = snapshot.tab_ids["t2"];
        let pane = snapshot.pane_ids["p2"];
        let update = snapshot.tree();

        assert_eq!(node(&update, PANE_PANEL).label(), Some("Active tab panes"));
        assert_eq!(
            node(&update, PANE_PANEL).children(),
            &[
                NodeId(STACK_CLOSE_START),
                pane,
                snapshot.pane_action_ids[0]["p2"],
                snapshot.pane_action_ids[1]["p2"],
                CONTENT
            ]
        );
        assert_eq!(update.focus, pane);
        assert!(node(&update, active_tab).supports_action(Action::Focus));
        assert_eq!(
            snapshot.action_target(active_tab, Action::Click),
            Some(AccessibilityTarget::Tab("t2".into()))
        );
    }

    #[test]
    fn workspace_nodes_keep_identity_and_retire_removed_actions() {
        let accessibility = Accessibility::new(PhysicalSize::new(800, 600), true);
        let mut activation = accessibility.activation();
        set_workspace(
            &accessibility,
            workspace_scene(
                "t2",
                vec![
                    workspace_tab("t1", &["pane-x"], "pane-x"),
                    workspace_tab("t2", &["pane-a", "pane-b"], "pane-b"),
                ],
            ),
            WorkspaceFocus::Panes,
        );
        let first = activation.request_initial_tree().unwrap();
        let tab_a = tree_node_id(&first, "Tab 1 of 2  /tmp/t1");
        let tab_b = tree_node_id(&first, "Tab 2 of 2  /tmp/t2");
        let pane_a = tree_node_id(&first, "pane-a  unavailable");
        let pane_b = tree_node_id(&first, "pane-b  unavailable");
        assert_ne!(tab_a, pane_a);

        set_workspace(
            &accessibility,
            workspace_scene("t2", vec![workspace_tab("t2", &["pane-b"], "pane-b")]),
            WorkspaceFocus::Panes,
        );
        let second = activation.request_initial_tree().unwrap();

        assert_eq!(tree_node_id(&second, "Tab 1 of 1  /tmp/t2"), tab_b);
        assert_eq!(tree_node_id(&second, "pane-b  unavailable"), pane_b);
        assert_eq!(second.focus, pane_b);
        assert_eq!(
            accessibility.action_target(tab_b, Action::Click),
            Some(AccessibilityTarget::Tab("t2".into()))
        );
        assert_eq!(
            accessibility.action_target(pane_b, Action::Click),
            Some(AccessibilityTarget::Pane("pane-b".into()))
        );
        assert_eq!(accessibility.action_target(tab_a, Action::Click), None);
        assert_eq!(accessibility.action_target(pane_a, Action::Click), None);
        assert_eq!(
            accessibility.action_target(NodeId(u64::MAX), Action::Click),
            None
        );

        set_workspace(
            &accessibility,
            workspace_scene(
                "t2",
                vec![
                    workspace_tab("t3", &["pane-z"], "pane-z"),
                    workspace_tab("t2", &["pane-c", "pane-b"], "pane-b"),
                ],
            ),
            WorkspaceFocus::Panes,
        );
        let third = activation.request_initial_tree().unwrap();

        assert_eq!(tree_node_id(&third, "Tab 2 of 2  /tmp/t2"), tab_b);
        assert_eq!(tree_node_id(&third, "pane-b  unavailable"), pane_b);
        assert_ne!(tree_node_id(&third, "Tab 1 of 2  /tmp/t3"), tab_a);
        assert_ne!(tree_node_id(&third, "pane-c  unavailable"), pane_a);
        assert_eq!(third.focus, pane_b);
    }

    #[test]
    fn scrollback_is_a_terminal_description_without_live_alerts() {
        let mut snapshot = Snapshot::new(PhysicalSize::new(800, 600));
        snapshot.columns = Some(80);
        snapshot.status.clear();
        for label in [Some("↓ 240 rows"), Some("↓ 1 row"), None] {
            snapshot.scrollback_label = label.map(str::to_owned);
            snapshot.scrollback_rect = label.map(|_| SceneRect {
                left: 650.0,
                top: 8.0,
                width: 140.0,
                height: 24.0,
            });
            let update = snapshot.tree();
            assert_eq!(node(&update, CONTENT).role(), Role::Terminal);
            assert_eq!(
                snapshot.action_target(SCROLLBACK, Action::Click),
                label.map(|_| AccessibilityTarget::ReturnToLive)
            );
            if label.is_some() {
                let button = node(&update, SCROLLBACK);
                assert_eq!(button.role(), Role::Button);
                assert_eq!(button.label(), Some("Return to live output"));
                assert!(button.supports_action(Action::Click));
            } else {
                assert!(update.nodes.iter().all(|(id, _)| *id != SCROLLBACK));
            }
            assert_eq!(
                node(&update, CONTENT).description(),
                label
                    .map(|label| format!(
                        "Scrollback: {label} above live output (committed display rows)"
                    ))
                    .as_deref()
            );
            assert!(
                update
                    .nodes
                    .iter()
                    .all(|(_, node)| node.role() != Role::Alert)
            );
        }
    }
}

#[cfg(test)]
mod google_quota_tests {
    use super::*;
    use crate::{BarItem, EonBar, scene::tests::bar::google_snapshot};

    #[test]
    fn google_selection_keeps_source_ids_and_reserves_only_shown_windows() {
        let mut snapshot = google_snapshot();
        let quota = snapshot.google_quota.as_mut().unwrap();
        // Fill all six canonical slots; equal durations must not merge scopes.
        for scope in ["A,B:C", "Other"] {
            let mut window = quota.windows[0].clone();
            window.scope = Some(scope.into());
            quota.windows.push(window);
        }
        let items = quota
            .windows
            .iter()
            .map(|w| BarItem::GoogleQuota {
                scope: w.scope.clone().unwrap(),
                duration_minutes: w.duration_minutes,
            })
            .collect::<Vec<_>>();
        let project =
            |snapshot: &eon_workspace_protocol::v52::Snapshot, items: &[BarItem], width| {
                WorkspaceScene::from_snapshot_with_bar(
                    snapshot,
                    EonBar {
                        items,
                        icon: true,
                        ..EonBar::default()
                    },
                    PhysicalSize::new(width, 800),
                    CellMetrics::for_scale(1.0),
                    0.0,
                    0.0,
                    |_, text| (text.into(), text.chars().count() as f32 * 10.0),
                    None,
                )
            };
        let full = project(&snapshot, &items, 5000);
        assert_eq!(full.quotas.len(), 6);
        let ids = full.quotas.iter().map(quota_id).collect::<Vec<_>>();
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            6
        );
        let mut mixed = snapshot.clone();
        let mut window = mixed.google_quota.as_ref().unwrap().windows[0].clone();
        window.scope = None;
        mixed.codex_quota = Some(eon_workspace_protocol::v52::CodexQuota {
            state: eon_workspace_protocol::v52::CodexQuotaState::Fresh,
            observed_at: 1_000_000,
            windows: vec![window.clone()],
        });
        mixed.claude_quota = Some(eon_workspace_protocol::v52::ClaudeQuota {
            state: eon_workspace_protocol::v52::ClaudeQuotaState::Fresh,
            observed_at: 1_000_000,
            windows: vec![window],
        });
        let mut mixed_items = items.clone();
        mixed_items.extend([BarItem::CodexQuota5h, BarItem::ClaudeQuota5h]);
        let mixed = project(&mixed, &mixed_items, 5000);
        assert_eq!(mixed.quotas.len(), 8);
        assert_eq!(
            mixed
                .quotas
                .iter()
                .map(quota_id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            8
        );
        let selected = [items[5].clone(), items[1].clone(), items[0].clone()];
        let mut without_argon = snapshot.clone();
        without_argon
            .google_quota
            .as_mut()
            .unwrap()
            .windows
            .remove(3);
        let mut saw_hidden = false;
        for width in (300..=3000).step_by(50) {
            let scene = project(&snapshot, &selected, width);
            let without = project(&without_argon, &selected, width);
            assert_eq!(scene.tabs, without.tabs);
            assert_eq!(scene.controls, without.controls);
            assert_eq!(scene.eon_icon, without.eon_icon);
            assert_eq!(
                scene.quotas.iter().map(|q| q.rect).collect::<Vec<_>>(),
                without.quotas.iter().map(|q| q.rect).collect::<Vec<_>>()
            );
            let mut a11y = Snapshot::new(PhysicalSize::new(width, 800));
            a11y.set_workspace(Some(&scene));
            let tree = a11y.tree();
            for q in &scene.quotas {
                let original = full
                    .quotas
                    .iter()
                    .find(|other| other.label == q.label)
                    .unwrap();
                assert_eq!(quota_id(q), quota_id(original));
                let node = tree
                    .nodes
                    .iter()
                    .find(|(id, _)| *id == quota_id(q))
                    .unwrap()
                    .1
                    .clone();
                assert_eq!(node.role(), Role::Label);
                assert_eq!(node.value(), Some(q.accessible_label.as_str()));
                assert_eq!(node.description(), Some(q.description.as_str()));
                assert_eq!(node.bounds(), Some(rect(q.rect)));
                assert!(!node.supports_action(Action::Click));
                assert!(!node.supports_action(Action::Focus));
            }
            assert!(!tree.nodes.iter().any(|(id, _)| *id == ids[3]));
            saw_hidden |= !scene.quotas.is_empty() && scene.quotas.len() < selected.len();
        }
        assert!(saw_hidden);
        assert_eq!(snapshot.google_quota.as_ref().unwrap().windows.len(), 6);
    }
}
