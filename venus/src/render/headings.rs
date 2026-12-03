//! The heading controls a hosted build hands to Rune (eon-yp6vg.12): what each control
//! targets, where it is, and how it looks in each visual state. Venus captures them where it
//! would paint them; the Rune host draws, attests and routes them.

use crate::{Color as SceneColor, HeadingAction, PaneHeaderAction, SceneRect, WorkspaceFocus};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum HeadingTarget {
    Pane(String),
    PaneAction(String, PaneHeaderAction),
    Heading(HeadingAction),
    ReturnToLive,
    /// Text only: a popup's title or a Stack's label, by its key.
    Title(String),
}

#[cfg(feature = "candidate-rune")]
impl HeadingTarget {
    /// Venus's hover region and target id for this control.
    pub(crate) fn hover(&self) -> Option<(WorkspaceFocus, &str)> {
        match self {
            Self::Pane(id) => Some((WorkspaceFocus::Panes, id)),
            Self::PaneAction(id, action) => Some((WorkspaceFocus::PaneAction(*action), id)),
            Self::Heading(action) => Some((WorkspaceFocus::HeadingAction(*action), "")),
            Self::ReturnToLive | Self::Title(_) => None,
        }
    }

    pub(crate) fn key(&self) -> String {
        match self {
            Self::Pane(id) => format!("heading:pane:{id}"),
            Self::PaneAction(id, PaneHeaderAction::Zoom) => format!("heading:zoom:{id}"),
            Self::PaneAction(id, PaneHeaderAction::Close) => format!("heading:close:{id}"),
            Self::Heading(HeadingAction::HidePopup) => "heading:hide-popup".into(),
            Self::Heading(HeadingAction::HideSidebar) => "heading:hide-sidebar".into(),
            Self::Heading(HeadingAction::CloseStack(index)) => format!("heading:stack:{index}"),
            Self::ReturnToLive => "heading:scrollback".into(),
            Self::Title(key) => format!("heading:title:{key}"),
        }
    }

    /// Pointer precedence among overlapping controls, as `WorkspaceScene::chrome_hit` orders
    /// them: heading buttons, then a pane's buttons, then its title.
    fn precedence(&self) -> u8 {
        match self {
            Self::Heading(_) => 0,
            Self::PaneAction(..) => 1,
            Self::Pane(_) | Self::ReturnToLive | Self::Title(_) => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlState {
    /// Drawn, hit, focusable and accessible.
    Interactive,
    /// Drawn in dead text; hit only for its tooltip; accessible as disabled.
    Disabled,
    /// Not drawn and never hit; accessible: a hidden pane button's reserved bounds, or a pane
    /// title scrolled out of view.
    Reserved,
    /// A reserved button accessibility shows as disabled.
    Hidden,
    /// Drawn only: a scrollback pill an overlay covers.
    Inert,
}

/// A control's visual state: at rest, hovered, or pressed while hovered.
#[cfg(feature = "candidate-rune")]
pub(crate) type Visual = usize;
#[cfg(feature = "candidate-rune")]
pub(crate) const REST: Visual = 0;
#[cfg(feature = "candidate-rune")]
pub(crate) const HOVERED: Visual = 1;
#[cfg(feature = "candidate-rune")]
pub(crate) const PRESSED: Visual = 2;

/// Text as Venus fitted and placed it, in device pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    pub(crate) label: String,
    pub(crate) origin: [f32; 2],
    /// The whole-pixel bounds Venus clips the run to.
    pub(crate) bounds: SceneRect,
    pub(crate) size: f32,
    pub(crate) line_height: f32,
    pub(crate) weight: f32,
    /// The family of the face Venus's layout chose, registered with Rune, when it is not the
    /// heading face: a button glyph's fallback.
    pub(crate) family: Option<&'static str>,
    /// Per visual state, colour segments as (end byte, colour) in order.
    pub(crate) ink: [Vec<(usize, SceneColor)>; 3],
}

/// A control's pill: its fill per visual state and the focus that rings it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Surface {
    pub(crate) rect: SceneRect,
    pub(crate) radius: f32,
    pub(crate) fill: [Option<SceneColor>; 3],
    pub(crate) ring: Option<WorkspaceFocus>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Control {
    pub(crate) target: HeadingTarget,
    pub(crate) state: ControlState,
    /// The hit rect, already cut to what shows of it, and the control's clip.
    pub(crate) rect: SceneRect,
    pub(crate) surface: Option<Surface>,
    pub(crate) text: Option<Run>,
    pub(crate) label: String,
    pub(crate) description: Option<String>,
    /// Drawn over the terminals: the scrollback pill of a terminal without a header.
    pub(crate) floating: bool,
}

impl Control {
    /// A control without a pill, text or description, drawn under the terminals.
    pub(crate) fn new(
        target: HeadingTarget,
        state: ControlState,
        rect: SceneRect,
        label: impl Into<String>,
    ) -> Self {
        Self {
            target,
            state,
            rect,
            surface: None,
            text: None,
            label: label.into(),
            description: None,
            floating: false,
        }
    }
}

/// The ported heading controls of one Venus build, in paint order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HeadingFrame {
    pub(crate) scale: f32,
    pub(crate) controls: Vec<Control>,
    /// Why Rune cannot draw a captured glyph in the face Venus measured, if it cannot.
    pub(crate) face_problem: Option<String>,
}

impl HeadingFrame {
    /// Adds a control at its rect snapped to whole device pixels, by edges, as the host
    /// attests it.
    pub(crate) fn push(&mut self, mut control: Control) {
        // The pixels the Venus painter fills: a surface drawn from its control's rect stays
        // inside that rect's clip.
        control.rect = control.rect.covered();
        if let Some(surface) = &mut control.surface {
            surface.rect = surface.rect.covered();
        }
        if control.rect.width > 0.0 && control.rect.height > 0.0 {
            self.controls.push(control);
        }
    }
}

#[cfg(feature = "candidate-rune")]
impl Control {
    /// Whether Rune draws `other` as it draws this control, `other` taking no more input: equal,
    /// or this control gone inert, as when a tooltip leaves the pill drawn but inert.
    pub(crate) fn draws_as(&self, other: &Self) -> bool {
        let mut inert = self.clone();
        if inert.state == ControlState::Interactive {
            inert.state = ControlState::Inert;
        }
        self == other || inert == *other
    }
}

#[cfg(feature = "candidate-rune")]
impl HeadingFrame {
    /// The scrollback pill Return to live acts on, while no overlay covers it.
    pub(crate) fn scrollback(&self) -> Option<SceneRect> {
        self.controls
            .iter()
            .find(|control| {
                control.target == HeadingTarget::ReturnToLive
                    && control.state == ControlState::Interactive
            })
            .map(|control| control.rect)
    }

    /// The pointer's control: interactive or disabled, never Return to live (whose pill
    /// `scrollback_rect` owns).
    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<&HeadingTarget> {
        self.controls
            .iter()
            .filter(|control| {
                matches!(
                    control.state,
                    ControlState::Interactive | ControlState::Disabled
                ) && control.target != HeadingTarget::ReturnToLive
                    && control.rect.contains(x, y)
            })
            .min_by_key(|control| control.target.precedence())
            .map(|control| &control.target)
    }

    /// The state of `target`'s control, if this frame has one.
    pub(crate) fn state(&self, target: &HeadingTarget) -> Option<ControlState> {
        self.controls
            .iter()
            .find(|control| &control.target == target)
            .map(|control| control.state)
    }

    /// Whether `target` is in Rune's tree as a control that takes focus: drawn or reserved.
    pub(crate) fn focusable(&self, target: &HeadingTarget) -> bool {
        matches!(
            self.state(target),
            Some(ControlState::Interactive | ControlState::Reserved)
        )
    }

    /// Whether accessibility may act on `target`: drawn or reserved, never disabled or inert.
    pub(crate) fn admits(&self, target: &HeadingTarget) -> bool {
        self.focusable(target) && !matches!(target, HeadingTarget::Title(_))
    }
}

/// The keyboard ring's colour.
#[cfg(feature = "candidate-rune")]
pub(crate) fn ring() -> SceneColor {
    super::palette::DARK.accent
}

/// Ink of one colour over a whole label.
pub(crate) fn plain(label: &str, color: SceneColor) -> [Vec<(usize, SceneColor)>; 3] {
    std::array::from_fn(|_| vec![(label.len(), color)])
}
