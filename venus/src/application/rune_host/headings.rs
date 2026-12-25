//! Heading controls on Rune (eon-yp6vg.12): pane titles, their Zoom and Close, the scrollback
//! pill, popup and Agents Hide, Stack labels and Stack Close.
//!
//! Venus's hosted build captures each control as it would paint it ([`HeadingFrame`]): its
//! target, snapped device rect, text, and the colours of each visual state. Rune draws the
//! controls from the bound frame and carries their accessibility. The frame Venus captured is
//! bound once per change, and input reaches a control only after a frame drew exactly the
//! bound controls ([`HEADINGS`]). Hover, press and keyboard rings come from Venus's current
//! interaction; a title's hover and a button's press redraw without a Venus rebuild, while a
//! button's hover and a ring change rebuild Venus too.

use super::layout::{EFFECT_BASE, OVERLAY, PARTS};
pub(crate) use crate::render::headings::*;
use crate::{Color as SceneColor, SceneRect, WorkspaceFocus};
use rune::render::Kind;

/// Rune instance marks of the controls, one per control index.
pub(crate) const HEADING_MARK_BASE: u32 = 0x1_0000;
/// The receipt bit certifying the bound heading frame.
pub(crate) const HEADINGS: u32 = 6;
const _: () = assert!(HEADINGS as usize >= PARTS && HEADINGS < u8::BITS);
const _: () = assert!(HEADING_MARK_BASE > EFFECT_BASE + OVERLAY);

/// The bound frame with the witnesses its view reports drawn rects into.
#[derive(Default)]
pub(crate) struct Bound {
    pub(crate) frame: std::sync::Arc<HeadingFrame>,
    drawn: Vec<Drawn>,
}

/// A bound control's witness, and the generation naming its subtree in the view's memos: Rune
/// builds a control's subtree again only when its generation, visual or ring changes.
#[derive(Clone)]
struct Drawn {
    witness: rune::Live<[f32; 4]>,
    generation: u64,
}

impl Drawn {
    fn new() -> Self {
        Self::keeping(rune::Live::new([f32::NAN; 4]))
    }

    fn keeping(witness: rune::Live<[f32; 4]>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            witness,
            generation,
        }
    }
}

impl Bound {
    /// `frame` bound after this binding. A control equal to this binding's at the same index
    /// keeps its witness and subtree, so a rebind builds only the controls it changed.
    pub(crate) fn rebind(&self, frame: &std::sync::Arc<HeadingFrame>) -> Self {
        let drawn = frame
            .controls
            .iter()
            .enumerate()
            .map(|(index, control)| match self.frame.controls.get(index) {
                Some(old) if old == control && frame.scale == self.frame.scale => {
                    self.drawn[index].clone()
                }
                _ => Drawn::new(),
            })
            .collect();
        Self {
            frame: std::sync::Arc::clone(frame),
            drawn,
        }
    }

    /// This binding narrowed to `frame`, when `frame` keeps some of its controls, in order and
    /// drawn as they are, and drops the rest (a pill a tooltip took). Each kept control keeps
    /// its witness: what Rune drew of it still stands. It keeps its subtree too where it is
    /// unchanged and at the same index.
    pub(crate) fn narrow(&self, frame: &std::sync::Arc<HeadingFrame>) -> Option<Self> {
        if frame.scale != self.frame.scale || frame.face_problem != self.frame.face_problem {
            return None;
        }
        let mut old = self.frame.controls.iter().zip(&self.drawn).enumerate();
        let drawn = frame
            .controls
            .iter()
            .enumerate()
            .map(|(index, control)| {
                let (at, (kept, drawn)) = old.find(|(_, (kept, _))| kept.draws_as(control))?;
                Some(if at == index && kept == control {
                    drawn.clone()
                } else {
                    Drawn::keeping(drawn.witness.clone())
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            frame: std::sync::Arc::clone(frame),
            drawn,
        })
    }
}

/// What binding a new capture did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    /// The capture is the bound one.
    Same,
    /// The capture only dropped controls or input: the attestation stands.
    Narrowed,
    /// A new capture, which a frame must draw and attest before it takes input.
    Rebound,
}

#[cfg(test)]
impl Bound {
    pub(crate) fn new(frame: std::sync::Arc<HeadingFrame>) -> Self {
        Self::default().rebind(&frame)
    }

    /// Another binding's witnesses, as if this binding's view had drawn there.
    pub(crate) fn copy_witness(&mut self, other: &Bound) {
        for (mine, theirs) in self.drawn.iter().zip(&other.drawn) {
            mine.witness.set(theirs.witness.get());
        }
    }
}

/// The heading layer under the terminals and the floating pills over them, in Venus's pointer
/// state and keyboard focus.
pub(crate) fn view(
    bound: &Bound,
    family: &'static str,
    renderer: &crate::render::Renderer,
    focus: WorkspaceFocus,
) -> [rune::El; 2] {
    let frame = &bound.frame;
    let mut layers = [Vec::new(), Vec::new()];
    for (index, (control, drawn)) in frame.controls.iter().zip(&bound.drawn).enumerate() {
        let visual =
            renderer.heading_visual(&control.target, control.state == ControlState::Interactive);
        let ringed = control
            .surface
            .as_ref()
            .and_then(|surface| surface.ring)
            .is_some_and(|ring| ring == focus);
        let version = (drawn.generation, visual, ringed, family);
        let look = (visual, ringed);
        layers[usize::from(control.floating)].push(rune::memo(
            control.target.key(),
            version,
            || control_view(control, index, &drawn.witness, family, frame.scale, look),
        ));
    }
    let [under, over] = layers;
    [("heading-layer", under), ("heading-floating", over)].map(|(key, children)| {
        rune::el()
            .key(key)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .instant_changes()
            .motion(rune::Spring::NONE)
            .children(children)
    })
}

/// One control's subtree in its visual state, with or without the keyboard ring.
fn control_view(
    control: &Control,
    index: usize,
    witness: &rune::Live<[f32; 4]>,
    family: &'static str,
    scale: f32,
    (visual, ringed): (Visual, bool),
) -> rune::El {
    let rect = control.rect;
    let local = |inner: SceneRect| {
        rune::el()
            .absolute(
                (inner.left - rect.left) / scale,
                (inner.top - rect.top) / scale,
            )
            .size(inner.width / scale, inner.height / scale)
    };
    let mut el = rune::el()
        .key(control.target.key())
        .absolute(rect.left / scale, rect.top / scale)
        .size(rect.width / scale, rect.height / scale)
        .clip_soft(0.0)
        .mark(HEADING_MARK_BASE + index as u32)
        .drawn_rect_into(witness);
    if !matches!(control.state, ControlState::Inert)
        && !matches!(control.target, HeadingTarget::Title(_))
    {
        el = el.role("button").label(control.label.clone());
        if let Some(description) = &control.description {
            el = el.description(description.clone());
        }
        if matches!(control.state, ControlState::Disabled | ControlState::Hidden) {
            el = el.disabled(true);
        } else {
            let target = control.target.clone();
            el = el.on_press_tx(move |host: &mut super::Host, tx| {
                super::heading_act(host, &target, true, tx);
            });
            // Return to live takes no keyboard focus in Venus: Click only, as on Winit.
            if control.target != HeadingTarget::ReturnToLive {
                let focused = control.target.clone();
                el = el.focusable(true).no_focus_ring().on_focus_change(
                    move |host: &mut super::Host, focus, tx| {
                        if focus {
                            super::heading_act(host, &focused, false, tx);
                        }
                    },
                );
            }
        }
    }
    if matches!(control.state, ControlState::Reserved | ControlState::Hidden) {
        return el;
    }
    if let Some(surface) = &control.surface {
        let radius = surface.radius / scale;
        if let Some(fill) = surface.fill[visual] {
            el = el.child(local(surface.rect).radius(radius).fill(linear(fill)));
        }
        if ringed {
            el = el.child(
                local(surface.rect)
                    .radius(radius)
                    .border(1.0 / scale, linear(ring())),
            );
        }
    }
    if let Some(run) = &control.text {
        let text = text_view(run, visual, family, scale).absolute(
            (run.origin[0] - run.bounds.left) / scale,
            (run.origin[1] - run.bounds.top) / scale,
        );
        let text = if matches!(control.target, HeadingTarget::Title(_)) && !control.label.is_empty()
        {
            text.role("heading").level(2).label(control.label.clone())
        } else {
            text
        };
        el = el.child(local(run.bounds).clip_soft(0.0).child(text));
    }
    el
}

fn text_view(run: &Run, visual: Visual, family: &'static str, scale: f32) -> rune::El {
    let mut start = 0;
    let spans = run.ink[visual]
        .iter()
        .map(|&(end, color)| {
            let span = rune::text::Span::new(start, end).color(linear(color));
            start = end;
            span
        })
        .collect();
    rune::rich(run.label.clone(), spans)
        .nowrap()
        .w(f32::max(run.bounds.right() - run.origin[0], 0.0) / scale)
        .h(run.line_height / scale)
        .align(rune::Align::Start)
        .align_y(rune::Align::Start)
        .font(
            rune::TextStyle::new(run.size / scale, run.weight)
                .lh(run.line_height / scale)
                .family(rune::Family::Named(run.family.unwrap_or(family))),
        )
}

pub(crate) fn linear(color: SceneColor) -> rune::Color {
    crate::rune_candidate::dialog::linear(color)
}

/// The device-pixel edges a drawn rect in window points has at `scale`, as Venus snaps them.
fn device(rect: [f32; 4], scale: f32) -> [f32; 4] {
    let [x, y, w, h] = rect.map(|value| value * scale);
    [x, y, x + w, y + h].map(f32::round)
}

/// Checks a frame's instances against the bound frame: every control drew at its rect, each
/// drawn instance unfaded, outside any layer and clipped exactly as its kind expects, reserved
/// controls drew nothing. A problem
/// description on failure.
pub(crate) fn attest(
    bound: &Bound,
    instances: &[rune::render::Instance],
    marks: &[u32],
) -> Result<(), String> {
    let frame = &bound.frame;
    let count = frame.controls.len();
    for (control, drawn) in frame.controls.iter().zip(&bound.drawn) {
        let drawn = drawn.witness.get();
        if !drawn.iter().all(|value| value.is_finite())
            || device(drawn, frame.scale) != control.rect.edges()
        {
            return Err(format!(
                "heading {:?} drew at {drawn:?}, expected {:?} at {}",
                control.target, control.rect, frame.scale
            ));
        }
    }
    if marks.len() != instances.len() {
        return Err("heading instances are missing marks".into());
    }
    let mut seen = vec![false; count];
    let mut layers = 0_usize;
    for (instance, &mark) in instances.iter().zip(marks) {
        let kind = instance.kind();
        match kind {
            Some(Kind::Layer) => layers += 1,
            Some(Kind::LayerEnd) => layers = layers.saturating_sub(1),
            _ => {}
        }
        let Some(index) = mark.checked_sub(HEADING_MARK_BASE) else {
            continue;
        };
        let Some(control) = frame.controls.get(index as usize) else {
            return Err(format!("unknown heading mark {mark:#x}"));
        };
        // Glyphs clip to their run's box, everything else to the control's own rect.
        let expected = match (kind, &control.text) {
            (Some(Kind::Glyph), Some(run)) => run.bounds.intersection(control.rect),
            _ => Some(control.rect),
        };
        if instance.fade != [0; 4]
            || layers != 0
            || matches!(kind, Some(Kind::Layer | Kind::LayerEnd))
            || expected.map(SceneRect::edges) != Some(instance.clip.map(crate::scene::pixel_edge))
        {
            return Err(format!(
                "heading {:?} drew {kind:?} off {expected:?}: clip {:?}, fade {:?}, in {layers} \
                 layers",
                control.target, instance.clip, instance.fade
            ));
        }
        seen[index as usize] = true;
    }
    for (control, seen) in frame.controls.iter().zip(seen) {
        let reserved = matches!(control.state, ControlState::Reserved | ControlState::Hidden);
        if seen == reserved && (reserved || control.text.is_some()) {
            return Err(format!(
                "heading {:?} ({:?}) drew {}",
                control.target,
                control.state,
                if seen { "instances" } else { "nothing" }
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A captured control and its surface take the pixels whose centres the Venus painter's
    /// rects cover: a half-pixel edge takes that pixel, and a surface on its control's rect
    /// stays inside it.
    #[test]
    fn a_capture_snaps_its_surface_to_the_pixels_the_painter_covers() {
        let mut frame = HeadingFrame {
            scale: 1.25,
            controls: Vec::new(),
            face_problem: None,
        };
        let rect = SceneRect::from_edges([10.5, 2.4, 20.5, 12.6]);
        frame.push(Control {
            surface: Some(Surface {
                rect,
                radius: 0.0,
                fill: [None; 3],
                ring: None,
            }),
            ..Control::new(
                HeadingTarget::Pane("p1".into()),
                ControlState::Interactive,
                rect,
                "p1",
            )
        });
        let control = &frame.controls[0];
        assert_eq!(control.rect.edges(), [10.0, 2.0, 20.0, 13.0]);
        assert_eq!(control.surface.as_ref().unwrap().rect, control.rect);
    }

    #[test]
    fn a_rebind_keeps_the_witness_and_subtree_of_unchanged_controls_only() {
        let pane = |id: &str, left| {
            let rect = SceneRect {
                left,
                top: 0.0,
                width: 10.0,
                height: 10.0,
            };
            Control::new(
                HeadingTarget::Pane(id.into()),
                ControlState::Interactive,
                rect,
                id,
            )
        };
        let frame = |scale, controls| {
            Arc::new(HeadingFrame {
                scale,
                controls,
                face_problem: None,
            })
        };
        let old = Bound::new(frame(1.0, vec![pane("p1", 0.0), pane("p2", 20.0)]));
        let new = old.rebind(&frame(1.0, vec![pane("p1", 0.0), pane("p2", 30.0)]));
        // The unchanged title shares its witness and memo; the moved one starts afresh.
        assert_eq!(new.drawn[0].generation, old.drawn[0].generation);
        assert_ne!(new.drawn[1].generation, old.drawn[1].generation);
        for drawn in &old.drawn {
            drawn.witness.set([1.0; 4]);
        }
        assert_eq!(new.drawn[0].witness.get(), [1.0; 4]);
        assert_ne!(new.drawn[1].witness.get(), [1.0; 4]);
        // Another scale draws every control anew.
        let scaled = old.rebind(&frame(2.0, old.frame.controls.clone()));
        assert!(
            scaled
                .drawn
                .iter()
                .zip(&old.drawn)
                .all(|(new, old)| new.generation != old.generation)
        );
        // A narrowing shares every kept control's witness but rebuilds a control that went
        // inert (its subtree is a button) or moved (its subtree carries its index's mark).
        let three = Bound::new(frame(
            1.0,
            vec![pane("p1", 0.0), pane("p2", 20.0), pane("p3", 40.0)],
        ));
        let mut inert = pane("p1", 0.0);
        inert.state = ControlState::Inert;
        let narrowed = three
            .narrow(&frame(1.0, vec![inert.clone(), pane("p3", 40.0)]))
            .unwrap();
        // A control that takes input again is a new capture to attest.
        let covered = Bound::new(frame(1.0, vec![inert]));
        assert!(covered.narrow(&frame(1.0, vec![pane("p1", 0.0)])).is_none());
        for (new, old) in narrowed
            .drawn
            .iter()
            .zip([&three.drawn[0], &three.drawn[2]])
        {
            assert_ne!(new.generation, old.generation);
            old.witness.set([2.0; 4]);
            assert_eq!(new.witness.get(), [2.0; 4]);
        }
    }
}
