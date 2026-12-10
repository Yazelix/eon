use super::*;
use crate::accessibility::Snapshot;
use accesskit::{Action, NodeId, TreeUpdate};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Stamp {
    painted: u64,
    epoch: u64,
    terminal: bool,
    links: Option<u64>,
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

    fn stamp(&self, host: &Host, retained: Option<Stamp>) -> Option<Stamp> {
        let app = &host.app;
        app.window.as_ref()?;
        let receipt = app.presentation.presented?;
        let paint = host.frames.painted.borrow();
        let painted = paint.as_ref()?;
        if host.raw.is_some()
            || app.window_occluded
            || app.rune_dialog_open()
            || app.dialog_open() != painted.dialog.is_some()
        {
            return None;
        }
        (receipt.generation == app.presentation.generation
            && same(&painted.workspace, &app.workspace)
            && same(&painted.dialog, &app.dialog)
            && painted.focus == app.projected_focus())
        .then(|| Stamp {
            painted: self.painted,
            epoch: app.presentation.epoch,
            terminal: receipt.revision.is_some() && painted.dialog.is_none(),
            links: app.link_scene(receipt).map(|scene| scene.revision),
        })
        .or_else(|| retained.filter(|stamp| stamp.epoch == app.presentation.epoch))
    }

    pub(super) fn changed(&self, host: &Host) -> bool {
        let retained = self.tree.as_ref().map(|(stamp, _)| *stamp);
        retained != self.stamp(host, retained)
    }

    fn action(&self, host: &Host, key: &str, action: Action) -> Option<AccessibilityTarget> {
        let (stamp, tree) = self.tree.as_ref()?;
        // A retained tree waits for a current receipt before accepting actions.
        (self.stamp(host, None) == Some(*stamp)).then_some(())?;
        let id = NodeId(key.split_once(':')?.0.parse().ok()?);
        let (_, node) = tree.nodes.iter().find(|(candidate, _)| id == *candidate)?;
        if self.snapshot.rune_key(id) != key || !node.supports_action(action) {
            return None;
        }
        self.snapshot.action_target(id, action)
    }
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
    let retained = bridge.tree.as_ref().map(|(stamp, _)| *stamp);
    let stamp = bridge.stamp(host, retained);
    if retained != stamp {
        bridge.tree = stamp.map(|stamp| {
            let paint = host.frames.painted.borrow();
            let painted = paint.as_ref().expect("admitted frame");
            let app = &host.app;
            let window = app.window.as_ref().expect("admitted window");
            bridge.status.clone_from(&painted.status);
            let terminal = layout
                .selected()
                .filter(|_| stamp.terminal)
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
                painted.focus,
                "",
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
        rune::memo(format!("venus-a11y-{}", stamp.epoch), stamp, || {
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
