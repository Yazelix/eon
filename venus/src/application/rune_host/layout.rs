use super::*;

pub(crate) const BACKDROP: u32 = 0;
pub(crate) const SELECTED: u32 = 1;
pub(crate) const FIRST_PEER: u32 = 2;
pub(crate) const OVERLAY: u32 = 5;
pub(crate) const PARTS: usize = OVERLAY as usize + 1;
const _: () =
    assert!(FIRST_PEER as usize + eon_workspace_protocol::v51::MAX_COLUMNS - 1 == OVERLAY as usize);
pub(super) const EFFECT_BASE: u32 = 0x100;

/// The snapped physical grid and its visible portion, shared by resize, paint and input.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::application) struct Slot {
    pub mark: u32,
    pub pane: String,
    pub column: Option<usize>,
    pub viewport: SceneRect,
    pub clip: Option<SceneRect>,
    pub card: Option<crate::contour::CardFill>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::application) struct Layout {
    pub size: PhysicalSize<u32>,
    pub scale: f32,
    pub slots: Vec<Slot>,
}

impl Layout {
    pub fn project(
        renderer: &Renderer,
        scale: f32,
        workspace: Option<&mut WorkspaceScene>,
        standalone: bool,
        popup: Option<&str>,
    ) -> Self {
        let size = renderer.size();
        let target = SceneRect {
            width: size.width as f32,
            height: size.height as f32,
            ..SceneRect::default()
        };
        let mut slots = Vec::new();
        if let Some(scene) = workspace {
            scene.terminal = snap(scene.terminal);
            scene.header_viewport = snap(scene.header_viewport);
            for column in &mut scene.other_columns {
                column.terminal = snap(column.terminal);
            }
            let mut push = |mark, pane: &str, column, viewport, allocated| {
                let paint = renderer.workspace_terminal_clip(scene, allocated, viewport);
                let clip = paint
                    .map(|(rect, _)| from_edges(edges(rect).map(pixel_edge)))
                    .and_then(|clip| clip.intersection(target));
                slots.push(Slot {
                    mark,
                    pane: pane.into(),
                    column,
                    viewport,
                    clip,
                    card: paint.and_then(|(_, card)| card),
                });
            };
            for (offset, column) in scene.other_columns.iter().enumerate() {
                let Some(pane) = column.panes.iter().find(|pane| pane.selected) else {
                    continue;
                };
                push(
                    FIRST_PEER + offset as u32,
                    &pane.id,
                    Some(column.index),
                    column.terminal,
                    column.chrome,
                );
            }
            if let Some(pane) = popup.or_else(|| {
                scene
                    .panes
                    .iter()
                    .find(|pane| pane.selected)
                    .map(|pane| pane.id.as_str())
            }) {
                push(SELECTED, pane, None, scene.terminal, scene.chrome);
            }
        } else if standalone {
            slots.push(Slot {
                mark: SELECTED,
                pane: String::new(),
                column: None,
                viewport: target,
                clip: Some(target),
                card: None,
            });
        }
        Self { size, scale, slots }
    }

    pub fn selected(&self) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.mark == SELECTED)
    }

    pub fn peer(&self, index: usize) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.column == Some(index))
    }

    pub fn view(&self, mut attachment: impl FnMut(&Slot) -> u64) -> rune::El {
        let held = |mark, key| {
            let effect = rune::effect(EFFECT_BASE + mark).key(key);
            if self.scale > 0.0 {
                effect.absolute(0.0, 0.0).size(
                    self.size.width as f32 / self.scale,
                    self.size.height as f32 / self.scale,
                )
            } else {
                effect.w_full().h_full()
            }
        };
        rune::el()
            .w_full()
            .h_full()
            .instant_changes()
            .child(held(BACKDROP, "venus-bg"))
            .children(
                self.slots
                    .iter()
                    .filter_map(|slot| Some(slot.view(slot.clip?, self.scale, attachment(slot)))),
            )
            .child(held(OVERLAY, "venus-overlay"))
    }
}

impl Slot {
    fn view(&self, clip: SceneRect, scale: f32, attachment: u64) -> rune::El {
        rune::el()
            .key(format!("clip:{}", self.pane))
            .absolute(clip.left / scale, clip.top / scale)
            .size(clip.width / scale, clip.height / scale)
            .clip_soft(0.0)
            .child(
                rune::effect(EFFECT_BASE + self.mark)
                    .key(format!("terminal:{}", self.pane))
                    .effect_data(encode(attachment))
                    .absolute(
                        (self.viewport.left - clip.left) / scale,
                        (self.viewport.top - clip.top) / scale,
                    )
                    .size(self.viewport.width / scale, self.viewport.height / scale),
            )
    }

    pub fn attests(&self, site: &rune::render::EffectSite<'_>, attachment: u64) -> bool {
        let [x, y, w, h] = site.instance.rect;
        let viewport = [x, y, x + w, y + h];
        let [left, top, right, bottom] = site.instance.clip;
        let clip = [left.max(x), top.max(y), right.min(x + w), bottom.min(y + h)].map(pixel_edge);
        site.mark == EFFECT_BASE + self.mark
            && site.instance.fade == [0; 4]
            && site.instance.clip.into_iter().all(f32::is_finite)
            && viewport == edges(self.viewport)
            && self.clip.map(edges) == Some(clip)
            && matches_stamp(site.data, attachment)
    }
}

fn edges(rect: SceneRect) -> [f32; 4] {
    [rect.left, rect.top, rect.right(), rect.bottom()]
}

fn from_edges([left, top, right, bottom]: [f32; 4]) -> SceneRect {
    SceneRect {
        left,
        top,
        width: right - left,
        height: bottom - top,
    }
}

fn snap(rect: SceneRect) -> SceneRect {
    from_edges(edges(rect).map(f32::round))
}

fn pixel_edge(edge: f32) -> f32 {
    (edge - 0.5).ceil()
}

fn encode(stamp: u64) -> [f32; 4] {
    std::array::from_fn(|lane| f32::from((stamp >> (lane * 16)) as u16))
}

fn matches_stamp(lanes: [f32; 4], stamp: u64) -> bool {
    // Bit equality rejects negative zero as well as non-integral lanes.
    lanes.map(f32::to_bits) == encode(stamp).map(f32::to_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{EffectSite, Instance};

    #[test]
    fn attachment_lanes_reject_every_noncanonical_float() {
        let synthetic = 0x7FC0_0001_7FA0_0001;
        assert_eq!(encode(synthetic), [1.0, 32672.0, 1.0, 32704.0]);
        for stamp in [0, u64::MAX, synthetic] {
            let lanes = encode(stamp);
            assert!(matches_stamp(lanes, stamp));
            for bit in [0, 16, 32, 48] {
                assert!(!matches_stamp(lanes, stamp ^ (1 << bit)));
            }
            for invalid in [
                -0.0,
                -1.0,
                0.5,
                65_536.0,
                f32::NAN,
                f32::INFINITY,
                f32::from_bits(1),
            ] {
                let mut bad = lanes;
                bad[1] = invalid;
                assert!(!matches_stamp(bad, stamp), "lane {invalid:?}");
            }
        }
    }

    #[test]
    fn attestation_distinguishes_a_clipped_pixel_from_a_moved_grid() {
        let viewport = from_edges([13.0, 1.0, 1000.0, 602.0]);
        let clip = from_edges([14.0, 2.0, 999.0, 601.0]);
        let slot = Slot {
            mark: SELECTED,
            pane: "p1".into(),
            column: None,
            viewport,
            clip: Some(clip),
            card: None,
        };
        let instance = Instance {
            rect: [13.0, 1.0, 987.0, 601.0],
            radii: [0.0; 4],
            fill: [0.0, 0.0, 0.0, 1.0],
            border: [0.0; 4],
            params: [0.0, rune::render::KIND_EFFECT, 0.0, 1.25],
            uv: [0.0; 4],
            clip: [13.51, 1.51, 999.49, 601.49],
            fade: [0; 4],
        };
        let stamp = 19;
        let site = EffectSite {
            index: 0,
            instance: &instance,
            mark: EFFECT_BASE + SELECTED,
            data: encode(stamp),
            scale: 1.25,
            opacity: 1.0,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            origin: [0.0; 2],
            size: [1001, 603],
            in_layer: false,
            srgb_blend: false,
            backdrop: None,
            fade_stops: [0.0; 2],
        };
        assert!(slot.attests(&site, stamp));
        assert!(!slot.attests(&site, stamp + 1));
        assert!(!slot.attests(
            &EffectSite {
                mark: EFFECT_BASE + FIRST_PEER,
                ..site
            },
            stamp
        ));
        for changed in [
            Instance {
                rect: [14.0, 1.0, 987.0, 601.0],
                ..instance
            },
            Instance {
                clip: [14.51, 1.51, 999.49, 601.49],
                ..instance
            },
            Instance {
                fade: [1, 0, 0, 0],
                ..instance
            },
        ] {
            assert!(!slot.attests(
                &EffectSite {
                    instance: &changed,
                    ..site
                },
                stamp
            ));
        }
    }
}
