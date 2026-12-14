use super::*;
use crate::accessibility::Snapshot;
use accesskit::{Action, NodeId, TreeUpdate};

#[derive(Clone, PartialEq, Eq, Hash)]
struct Stamp {
    painted: u64,
    epoch: u64,
    unpublished: u64,
    dialog: bool,
    heading_fallback: bool,
    terminal: Option<String>,
    links: Option<u64>,
    /// The committed scrollback distance, and the bits of the pill Venus paints for it.
    scrollback: Option<String>,
    pill: Option<[u32; 4]>,
}

pub(super) struct Bridge {
    painted: u64,
    tree: Option<(Stamp, TreeUpdate)>,
    status: String,
    snapshot: Snapshot,
}

fn same<T>(lhs: &Option<Rc<T>>, rhs: &Option<Rc<T>>) -> bool {
    lhs.as_ref().map(Rc::as_ptr) == rhs.as_ref().map(Rc::as_ptr)
}

impl Bridge {
    pub(super) fn painted(&mut self, old: Option<&PaintedView>, new: &PaintedView) {
        if old.is_none_or(|old| {
            !same(&old.workspace, &new.workspace)
                || !same(&old.dialog, &new.dialog)
                || old.focus != new.focus
                || old.status != new.status
        }) {
            self.painted += 1;
        }
    }

    fn stamp(&self, host: &Host, retained: Option<&Stamp>) -> Option<Stamp> {
        let app = &host.app;
        let window = app.window.as_ref()?;
        let paint = host.frames.painted.borrow();
        let painted = paint.as_ref()?;
        if host.raw.is_some() || app.window_occluded || app.rune_dialog_open() {
            return None;
        }
        app.presentation
            .presented
            .filter(|receipt| {
                receipt.generation == app.presentation.generation
                    && app.dialog_open() == painted.dialog.is_some()
                    && same(&painted.workspace, &app.workspace)
                    && same(&painted.dialog, &app.dialog)
                    && painted.focus == app.projected_focus()
            })
            .map(|receipt| {
                let scrollback = app.scrollback_label();
                // A hosted heading publishes its own return action.
                let pill = (scrollback.is_some() && window.renderer.hosted_headings().is_none())
                    .then(|| app.scrollback_rect(painted.workspace.as_deref()))
                    .flatten();
                Stamp {
                    painted: self.painted,
                    epoch: app.presentation.epoch,
                    unpublished: app.presentation.unpublished,
                    dialog: painted.dialog.is_some(),
                    heading_fallback: painted.dialog.is_none()
                        && app
                            .focused_heading()
                            .is_some_and(|target| !host.heading_attested(&target)),
                    terminal: (receipt.revision.is_some() && painted.dialog.is_none())
                        .then(|| app.terminal.model.current_scene())
                        .flatten()
                        .map(|scene| scene.title.clone()),
                    links: app.link_scene(receipt).map(|scene| scene.revision),
                    scrollback,
                    pill: pill.map(|pill| pill.edges().map(f32::to_bits)),
                }
            })
            .or_else(|| {
                retained
                    .filter(|s| s.unpublished == app.presentation.unpublished)
                    .cloned()
            })
    }

    pub(super) fn changed(&self, host: &Host) -> bool {
        let retained = self.tree.as_ref().map(|(stamp, _)| stamp);
        self.stamp(host, retained).as_ref() != retained
    }

    fn action(&self, host: &Host, key: &str, action: Action) -> Option<AccessibilityTarget> {
        let (stamp, tree) = self.tree.as_ref()?;
        // A retained tree waits for a current receipt before accepting actions.
        (self.stamp(host, None).as_ref() == Some(stamp)).then_some(())?;
        let id = NodeId(key.split_once(':')?.0.parse().ok()?);
        let (_, node) = tree.nodes.iter().find(|(candidate, _)| id == *candidate)?;
        if self.snapshot.rune_key(id) != key || !node.supports_action(action) {
            return None;
        }
        self.snapshot.action_target(id, action)
    }
}

/// Whether the built tree and the next tree show a painted dialog.
pub(super) fn modal(host: &Host) -> (bool, bool) {
    let bridge = host.frames.a11y.borrow();
    let retained = bridge.as_ref().and_then(|b| Some(&b.tree.as_ref()?.0));
    let shown = bridge.as_ref().and_then(|b| b.stamp(host, retained));
    let next = shown.map_or(host.app.dialog_open(), |s| s.dialog);
    (retained.map_or(next, |s| s.dialog), next)
}

pub(super) fn view(host: &Host, active: bool, layout: &Layout, scale: f32) -> Vec<rune::El> {
    let mut state = host.frames.a11y.borrow_mut();
    if !active {
        state.take();
        return Vec::new();
    }
    let bridge = state.get_or_insert_with(|| Bridge {
        painted: 0,
        tree: None,
        status: String::new(),
        snapshot: Snapshot::rune(host.app.detect_local_hosts),
    });
    let retained = bridge.tree.as_ref().map(|(stamp, _)| stamp);
    let stamp = bridge.stamp(host, retained);
    if stamp.as_ref() != retained {
        bridge.tree = stamp.map(|stamp| {
            let paint = host.frames.painted.borrow();
            let painted = paint.as_ref().expect("admitted frame");
            let app = &host.app;
            let window = app.window.as_ref().expect("admitted window");
            bridge.status.clone_from(&painted.status);
            let terminal = layout
                .selected()
                .filter(|_| stamp.terminal.is_some())
                .and_then(|slot| {
                    Some((
                        app.terminal.model.current_scene()?,
                        slot.viewport,
                        slot.clip?,
                    ))
                });
            let tree = bridge.snapshot.rune_update(
                painted.workspace.as_deref(),
                painted.dialog.as_deref(),
                terminal,
                stamp.links.map(|_| stamp.epoch),
                stamp
                    .heading_fallback
                    .then_some(WorkspaceFocus::Terminal)
                    .or(painted.focus),
                stamp.scrollback.as_deref().map(|label| {
                    let pill = stamp.pill.map(|edges| edges.map(f32::from_bits));
                    (label, pill.map(SceneRect::from_edges))
                }),
                layout.size,
                window.renderer.metrics(),
            );
            (stamp, tree)
        });
    }
    if host.app.window.is_none() || host.app.window_occluded {
        bridge.status.clear();
    }
    let tree = bridge.tree.as_ref().map(|(stamp, tree)| {
        // A changing key would give every node new IDs; the stamp's epoch rebuilds it instead.
        rune::memo("venus-a11y", stamp, || {
            bridge
                .snapshot
                .rune_view(tree, scale)
                .on_a11y_action(dispatch)
        })
    });
    let status = (!bridge.status.is_empty()).then(|| {
        rune::el()
            .absolute(0.0, 0.0)
            .key("venus-a11y-status")
            .role("alert")
            .a11y_omit_bounds()
            .label(bridge.status.clone())
    });
    [status, tree].into_iter().flatten().collect()
}

fn dispatch(host: &mut Host, key: &str, action: Action, tx: &mut Tx) -> bool {
    if !host.begin() {
        return false;
    }
    let target = host
        .frames
        .a11y
        .borrow()
        .as_ref()
        .and_then(|bridge| bridge.action(host, key, action));
    let Some(target) = target else { return false };
    host.app
        .dispatch(|app| app.accessibility_action(target, action == Action::Click));
    host.finish_live(tx);
    true
}
