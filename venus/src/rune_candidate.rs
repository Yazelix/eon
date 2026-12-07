//! Shared Rune slot composition and its deterministic rendering fixtures.

pub(crate) mod dialog;
#[cfg(test)]
pub(crate) mod fixtures;

#[cfg(test)]
pub(crate) use fixtures::messages as fixture_messages;

#[cfg(test)]
use crate::{ImageKey, ModelEffect, Scene, SessionModel, render::HOSTED_LOOK};
use crate::{
    Renderer,
    render::{FontSetup, HostedLook},
};
#[cfg(test)]
use orbit_protocol::session::{decode_server_message, encode_server_message};
#[cfg(test)]
use std::collections::HashSet;
use std::{
    error::Error,
    sync::{Arc, Mutex},
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Steps per cycle.
#[cfg(test)]
pub(crate) const STEP_COUNT: usize = fixtures::STEPS.len();

/// The Rune effect slot's tag and key.
#[cfg(test)]
const GRID_MARK: u32 = 1;
#[cfg(test)]
const GRID_KEY: &str = "grid";
/// Rune's frame clear, outside the slot. The slot paints its own backdrop.
#[cfg(test)]
const RUNE_CLEAR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[test]
fn canonical_fixtures_apply_for_repeated_cycles() {
    let mut entry = Entry::new().unwrap();
    for _ in 1..STEP_COUNT * 2 {
        entry.try_advance().unwrap();
    }
}

/// The entry's state machine over the fixture steps, used by the differential tests.
#[cfg(test)]
pub(crate) struct Entry {
    cycle: u64,
    step: usize,
    model: SessionModel,
    /// Increments with every applied step: Venus rebuilds prepared content on a new one.
    pub(crate) generation: u64,
    /// Image effects in message order, for the renderer to apply before the next draw.
    pending: Vec<ModelEffect>,
}

#[cfg(test)]
impl Entry {
    pub(crate) fn new() -> Result<Self> {
        let mut entry = Self {
            cycle: 0,
            step: 0,
            model: SessionModel::new(),
            generation: 0,
            pending: Vec::new(),
        };
        entry.apply_step()?;
        Ok(entry)
    }

    /// The next step; after the last, the first again as a fresh attachment.
    pub(crate) fn advance(&mut self) {
        self.try_advance()
            .expect("the fixtures were validated before the window opened");
    }

    fn try_advance(&mut self) -> Result {
        self.step += 1;
        if self.step == STEP_COUNT {
            self.step = 0;
            self.cycle += 1;
            self.model = SessionModel::new();
        }
        self.apply_step()
    }

    fn apply_step(&mut self) -> Result {
        for message in fixtures::messages(self.step) {
            let message = decode_server_message(&encode_server_message(&message)?)?;
            if let Some(effect) = self.model.apply(message)? {
                self.pending.push(effect);
            }
        }
        self.generation += 1;
        Ok(())
    }

    pub(crate) fn scene(&self) -> &Scene {
        self.model
            .scene()
            .expect("every fixture step ends with a frame")
    }

    /// (cycle, step, name) of the current step.
    #[cfg(test)]
    pub(crate) fn position(&self) -> (u64, usize, &'static str) {
        (self.cycle, self.step, fixtures::STEPS[self.step])
    }

    /// Applies the pending image effects, then frees what the current attachment and frame
    /// no longer keep, as the application does before a redraw (VEN-C31). An upload the
    /// renderer refuses leaves its marker and the renderer working.
    pub(crate) fn sync_images(&mut self, renderer: &mut Renderer) {
        for effect in std::mem::take(&mut self.pending) {
            let referenced = self.sweep(renderer);
            match effect {
                ModelEffect::Resource(resource) => {
                    if let Err(error) = renderer.upload_image(resource, &referenced) {
                        eprintln!("Rune slot fixture: image not shown: {error}");
                    }
                }
                ModelEffect::Retired(key) => renderer.retire_image(key),
                ModelEffect::Clipboard(_) => {}
            }
        }
        self.sweep(renderer);
    }

    fn sweep(&self, renderer: &mut Renderer) -> HashSet<ImageKey> {
        let attachment = self.model.image_attachment();
        let referenced: HashSet<ImageKey> = attachment
            .into_iter()
            .flat_map(|attachment| {
                self.scene()
                    .graphics
                    .placements
                    .iter()
                    .filter(move |_| self.scene().graphics.attachment == attachment)
                    .map(move |placement| ImageKey {
                        attachment,
                        resource: placement.resource,
                    })
            })
            .collect();
        renderer.sweep_images(
            attachment.into_iter().collect(),
            HashSet::new(),
            &referenced,
        );
        referenced
    }
}

/// A slot's device-pixel rectangle and scale, compared after rounding: Rune snaps slot rects
/// to the pixel grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SlotGeometry {
    pub(crate) rect: [i64; 4],
    pub(crate) scale_bits: u32,
}

impl SlotGeometry {
    pub(crate) fn new(rect: [f32; 4], scale: f32) -> Self {
        Self {
            rect: rect.map(|value| value.round() as i64),
            scale_bits: scale.to_bits(),
        }
    }

    pub(crate) fn size(self) -> (u32, u32) {
        (self.rect[2].max(1) as u32, self.rect[3].max(1) as u32)
    }

    pub(crate) fn scale(self) -> f32 {
        f32::from_bits(self.scale_bits)
    }

    /// Use the prepared viewport only if the fixture still occupies that exact slot.
    #[cfg(test)]
    pub(crate) fn viewport(
        self,
        at: SlotGeometry,
        origin: [f32; 2],
        target: [u32; 2],
    ) -> Option<[f32; 4]> {
        let (width, height) = self.size();
        let (width, height) = (width as f32, height as f32);
        let left = at.rect[0] as f32 - origin[0];
        let top = at.rect[1] as f32 - origin[1];
        (at == self
            && left >= 0.0
            && top >= 0.0
            && left + width <= target[0] as f32
            && top + height <= target[1] as f32)
            .then_some([left, top, width, height])
    }

    /// The refusal a slot that keeps drawing away from where it was prepared ends with.
    #[cfg(test)]
    pub(crate) fn moved_from(self, prepared: SlotGeometry) -> String {
        format!("the slot drew at {self:?} but was prepared at {prepared:?}")
    }
}

/// The first failure, carried out of the event loop to the exit status.
#[derive(Clone, Default)]
pub(crate) struct Failure(Arc<Mutex<Option<String>>>);

impl Failure {
    pub(crate) fn set(&self, message: impl Into<String>) {
        let mut slot = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if slot.is_none() {
            *slot = Some(message.into());
        }
    }

    pub(crate) fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(crate) fn into_result(self) -> Result {
        match self.get() {
            Some(message) => Err(message.into()),
            None => Ok(()),
        }
    }
}

pub(crate) mod rune_host {
    use super::*;
    #[cfg(test)]
    use rune::{AppHandle, Compositor, Cx, El, effect, el, render::EffectSite};
    use rune::{Frame, compose::DeviceKey, wgpu};

    pub(crate) type FrameTarget = (DeviceKey, wgpu::TextureFormat);

    /// Rune's app state: the entry, and the step the compositor last drew.
    #[cfg(test)]
    pub(crate) struct State {
        pub(crate) entry: Entry,
        pub(crate) drawn: Option<(u64, usize)>,
        renderer: Option<Renderer>,
    }

    #[cfg(test)]
    impl State {
        pub(crate) fn new(entry: Entry) -> Self {
            Self {
                entry,
                drawn: None,
                renderer: None,
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn view(_: &State, _: &mut Cx<State>) -> El {
        grid_view()
    }

    /// Draws the hosted Venus renderer at the grid slot, inside Rune's frame pass.
    #[cfg(test)]
    pub(crate) struct GridCompositor {
        fonts: Option<FontSetup>,
        target: Option<FrameTarget>,
        prepared: Option<SlotGeometry>,
        failure: Failure,
        quit: Option<AppHandle<State>>,
        /// Effect-slot hook calls in the last frame, for the proofs.
        pub(crate) hook_calls: u32,
        /// Whether the last frame's hook drew the grid.
        pub(crate) drew: bool,
    }

    #[cfg(test)]
    impl GridCompositor {
        pub(crate) fn new(
            fonts: FontSetup,
            failure: Failure,
            quit: Option<AppHandle<State>>,
        ) -> Self {
            Self {
                fonts: Some(fonts),
                target: None,
                prepared: None,
                failure,
                quit,
                hook_calls: 0,
                drew: false,
            }
        }

        fn fail(&mut self, message: String) {
            self.failure.set(message);
            if let Some(quit) = &self.quit {
                quit.quit();
            }
        }

        /// Admits the frame's device and format, and prepares the scene at the slot's
        /// geometry before any pass is open.
        fn prepare(&mut self, f: &mut Frame<'_, State>) -> Option<SlotGeometry> {
            let (geometry, target) = match preflight(f, self.target) {
                Ok(preflight) => preflight,
                Err(message) => {
                    self.fail(message);
                    return None;
                }
            };
            if f.rt.state.renderer.is_none() {
                let size_scale = (geometry.size(), f64::from(geometry.scale()));
                match hosted_renderer(f, size_scale, self.fonts.take()?, HOSTED_LOOK) {
                    Ok(renderer) => {
                        f.rt.state.renderer = Some(renderer);
                        self.target = Some(target);
                    }
                    Err(message) => {
                        self.fail(message);
                        return None;
                    }
                }
            }
            let state = &mut f.rt.state;
            let renderer = state.renderer.as_mut()?;
            if self.prepared != Some(geometry) {
                resize_to(renderer, geometry);
            }
            let entry = &mut state.entry;
            entry.sync_images(renderer);
            if let Err(error) = renderer.prepare_hosted(
                entry.scene(),
                (None, 0.0),
                (true, f.dt as f32),
                entry.generation,
                "",
                "",
            ) {
                self.fail(error.to_string());
                return None;
            }
            self.prepared = Some(geometry);
            Some(geometry)
        }
    }

    #[cfg(test)]
    impl Compositor<State> for GridCompositor {
        fn render(&mut self, f: &mut Frame<'_, State>) {
            f.rt.state.drawn = None;
            let prepared = self.prepare(f);
            let mut renderer = f.rt.state.renderer.take();
            let drawn = draw_slot(f, renderer.as_ref().zip(prepared));
            self.hook_calls = drawn.hook_calls;
            self.drew = drawn.slot.is_some();
            // The fixtures' window never resizes, so a moved slot stays a refusal here.
            if let Some(refusal) = drawn.refusal.or_else(|| {
                prepared
                    .zip(drawn.moved)
                    .map(|(prepared, at)| at.moved_from(prepared))
            }) {
                self.fail(refusal);
            }
            if let Some(renderer) = renderer.as_mut() {
                renderer.end_frame_hosted();
            }
            f.rt.state.renderer = renderer;
            if self.drew {
                let entry = &f.rt.state.entry;
                f.rt.state.drawn = Some((entry.cycle, entry.step));
            }
        }
    }

    /// The fixed fixture grid slot fills the window.
    #[cfg(test)]
    pub(crate) fn grid_view() -> El {
        // The grid follows the drawable immediately, including in animated commits.
        el().w_full()
            .h_full()
            .instant_changes()
            .child(effect(GRID_MARK).key(GRID_KEY).w_full().h_full())
    }

    /// Check the frame before making or preparing GPU resources.
    #[cfg(test)]
    pub(crate) fn preflight<S: 'static>(
        f: &Frame<'_, S>,
        admitted: Option<FrameTarget>,
    ) -> std::result::Result<(SlotGeometry, FrameTarget), String> {
        let target = frame_target(f, admitted)?;
        let Some((rect, _)) = f.rt.presented(GRID_KEY) else {
            return Err("the grid slot is not in the frame".into());
        };
        let scale = f.rt.env.scale;
        let geometry = SlotGeometry::new(rect.map(|value| value * scale), scale);
        Ok((geometry, target))
    }

    pub(crate) fn frame_target<S: 'static>(
        f: &Frame<'_, S>,
        admitted: Option<FrameTarget>,
    ) -> std::result::Result<FrameTarget, String> {
        let target = (f.device_key(), f.format);
        if admitted.is_some_and(|admitted| admitted != target) {
            return Err(format!(
                "the frame moved to another GPU device or target format ({:?})",
                f.format
            ));
        }
        if f.srgb_blend() || f.rt.srgb_blend() {
            return Err("the Venus grid requires a linear-blended frame".into());
        }
        Ok(target)
    }

    /// A hosted renderer on the frame's device and format, at Venus's applied geometry.
    pub(crate) fn hosted_renderer<S: 'static>(
        f: &Frame<'_, S>,
        (size, scale): ((u32, u32), f64),
        fonts: FontSetup,
        look: HostedLook,
    ) -> std::result::Result<Renderer, String> {
        Renderer::hosted_with_look(
            f.device.clone(),
            f.queue.clone(),
            f.format,
            size,
            scale,
            fonts,
            look,
        )
        .map_err(|error| error.to_string())
    }

    #[cfg(test)]
    pub(crate) fn resize_to(renderer: &mut Renderer, geometry: SlotGeometry) {
        let (width, height) = geometry.size();
        renderer.resize(
            winit::dpi::PhysicalSize::new(width, height),
            f64::from(geometry.scale()),
        );
    }

    /// What one frame's slot pass did.
    #[cfg(test)]
    pub(crate) struct Drawn {
        /// Effect-slot hook calls in the frame, for the proofs.
        pub(crate) hook_calls: u32,
        /// Where the hook drew the grid, if it drew one.
        pub(crate) slot: Option<SlotGeometry>,
        /// Why the prepared grid could not draw.
        pub(crate) refusal: Option<String>,
        /// Where the slot moved after preparation, causing the grid to be skipped.
        pub(crate) moved: Option<SlotGeometry>,
        #[cfg(test)]
        pub(crate) clip: Option<[f32; 4]>,
    }

    /// Draws the renderer at its prepared slot, inside Rune's frame pass.
    #[cfg(test)]
    pub(crate) fn draw_slot<S: 'static>(
        f: &mut Frame<'_, S>,
        prepared: Option<(&Renderer, SlotGeometry)>,
    ) -> Drawn {
        f.ui.prepare(
            f.device,
            f.queue,
            &mut f.rt.text.atlas,
            &f.rt.instances,
            f.size,
        );
        let target_format = f.format;
        let mut refusal = None;
        let mut moved = None;
        let mut calls = 0;
        let mut slot = None;
        #[cfg(test)]
        let mut clip = None;
        f.ui.draw_with(f.encoder, f.target, RUNE_CLEAR, &mut |pass,
                                                              site: &EffectSite<
            '_,
        >| {
            calls += 1;
            let Some((renderer, prepared)) = prepared else {
                return;
            };
            if site.mark != GRID_MARK {
                return;
            }
            let at = SlotGeometry::new(site.instance.rect, site.scale);
            if site.format != target_format || site.in_layer || site.srgb_blend {
                refusal = Some(format!(
                    "incompatible Venus grid pass ({:?}, in a layer: {}, sRGB blend: {})",
                    site.format, site.in_layer, site.srgb_blend
                ));
                return;
            }
            let Some([left, top, width, height]) = prepared.viewport(at, site.origin, site.size)
            else {
                moved = Some(at);
                return;
            };
            pass.set_viewport(left, top, width, height, 0.0, 1.0);
            match renderer.draw_hosted(pass) {
                Ok(()) => slot = Some(at),
                Err(error) => refusal = Some(error.to_string()),
            }
            #[cfg(test)]
            if slot == Some(at) {
                clip = Some(site.instance.clip);
            }
        });
        Drawn {
            hook_calls: calls,
            slot,
            refusal,
            moved,
            #[cfg(test)]
            clip,
        }
    }

    pub(crate) fn compose_chrome_instances<S: 'static>(
        rt: &rune::Runtime<S>,
        dialog: Option<&dialog::Paint>,
        out: &mut Vec<rune::render::Instance>,
    ) -> bool {
        out.clear();
        if rt.marks.len() != rt.instances.len() {
            return false;
        }
        for (instance, &mark) in rt.instances.iter().zip(&rt.marks) {
            if chrome_effect(instance, dialog::FRAME) {
                if let Some(dialog) = dialog {
                    dialog.append_frame(out, instance.clip);
                }
            } else if mark != dialog::PAINT || dialog.is_some() {
                out.push(*instance);
            }
        }
        true
    }

    pub(crate) fn chrome_effect(instance: &rune::render::Instance, tag: u32) -> bool {
        instance.params[1] == rune::render::KIND_EFFECT && instance.border[..2] == [tag as f32, 0.0]
    }

    pub(crate) fn without_chrome(
        instances: &[rune::render::Instance],
    ) -> &[rune::render::Instance] {
        let end = instances
            .iter()
            .position(|instance| chrome_effect(instance, dialog::FRAME))
            .unwrap_or(instances.len());
        &instances[..end]
    }
}

/// Runs a compositor on a private target; only capture frames need a readback.
#[cfg(test)]
pub(crate) fn offscreen_frame<S: 'static>(
    (device, queue): (&rune::wgpu::Device, &rune::wgpu::Queue),
    ui: &mut rune::render::Renderer,
    rt: &mut rune::Runtime<S>,
    (size, target): ((u32, u32), &rune::render::Offscreen),
    (dt, readback): (f64, bool),
    render: impl FnOnce(&mut rune::Frame<'_, S>),
) -> Option<Vec<u8>> {
    let format = ui.format();
    let mut encoder = device.create_command_encoder(&Default::default());
    render(&mut rune::Frame {
        device,
        queue,
        encoder: &mut encoder,
        target: &target.view,
        format,
        size,
        dt,
        update_ms: 0.0,
        rt,
        ui,
    });
    if readback {
        target.copy(&mut encoder);
    }
    queue.submit([encoder.finish()]);
    readback.then(|| target.read(device))
}

#[cfg(test)]
mod tests;
