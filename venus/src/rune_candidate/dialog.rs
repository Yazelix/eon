use std::{cell::RefCell, sync::Arc};

use rune::{
    El, Family, TextStyle, effect, el,
    render::Instance,
    text::{self, RichLayoutOptions, TextSystem},
};

use crate::{
    CellMetrics, DialogScene, DialogText, Palette, PaletteMode, PanelHeading, SceneRect,
    contour::{
        CardFill, FrameTitle, FrameTitleTab, chrome_title_metrics, fit_clusters,
        physical_outline_width, rounded_outline_rects, rounded_radius, title_tab_bands,
        title_tab_outline_rects,
    },
    render::scroll_thumb,
    scene::tokens::{dialog_padding, dialog_radius},
};

pub(crate) const FRAME: u32 = 4;
pub(crate) const PAINT: u32 = 5;

#[cfg(test)]
thread_local! {
    static MEASURE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) struct Paint {
    pub(crate) key: String,
    pub(crate) size: (u32, u32),
    pub(crate) metrics: CellMetrics,
    pub(crate) family: Option<&'static str>,
    tab: Option<(CardFill, FrameTitleTab)>,
    compact_title: String,
    stroke: f32,
}

impl Paint {
    pub(crate) fn view(&self, scene: &DialogScene) -> El {
        super::shortcuts_viewer::view(self, scene)
    }

    pub(crate) fn new(
        key: String,
        size: (u32, u32),
        scene: &DialogScene,
        metrics: CellMetrics,
        font: Option<&Font>,
        heading: PanelHeading,
        border: u8,
    ) -> Self {
        let stroke = physical_outline_width(border, metrics.scale);
        let tab = font
            .and_then(|font| {
                FrameTitleTab::dialog_with_fit(metrics, scene, stroke, |label, width| {
                    let (label, width) = font.measure(metrics).fit(label, width);
                    FrameTitle { label, width }
                })
            })
            .map(|(card, tab)| (card, tab.with_heading(heading)));
        let compact_title = font.filter(|_| tab.is_none()).map_or_else(
            || scene.kind.title().into_owned(),
            |font| {
                font.measure(metrics)
                    .fit(&scene.kind.title(), scene.title.width)
                    .0
            },
        );
        Self {
            key,
            size,
            metrics,
            family: font.map(|font| font.family),
            tab,
            compact_title,
            stroke,
        }
    }

    pub(crate) fn append_frame(&self, out: &mut Vec<Instance>, clip: [f32; 4]) {
        let Some((card, tab)) = &self.tab else { return };
        let palette = Palette::builtin(PaletteMode::Dark);
        let push = super::header_pilot::push_band;
        for rect in title_tab_bands(*card, tab, 0.0) {
            push(out, rect, palette.dialog_background, 1.0, clip);
        }
        let cut = card.bounds.top + rounded_radius(card.bounds, card.radius);
        let mut below = clip;
        below[1] = below[1].max(cut);
        for (rect, alpha) in rounded_outline_rects(card.bounds, card.radius, self.stroke) {
            push(out, rect, palette.card_outline, alpha, below);
        }
        for (rect, alpha) in title_tab_outline_rects(*card, tab, self.stroke) {
            push(out, rect, palette.card_outline, alpha, clip);
        }
    }

    pub(crate) fn shell(
        &self,
        scene: &DialogScene,
        name: &str,
        description: String,
        body: Vec<El>,
    ) -> El {
        let bounds = scene.bounds;
        let scale = self.metrics.scale;
        let palette = Palette::builtin(PaletteMode::Dark);
        let radius = dialog_radius(dialog_padding(self.metrics, bounds.width)) / scale;
        let mut shell = at(el(), bounds, SceneRect::default(), scale)
            .key("eon-dialog")
            .instant_changes()
            .clip_rounded(0.0)
            .modal_trap()
            .role("dialog")
            .label(name)
            .description(description)
            .focusable(true)
            .no_focus_ring()
            .child(
                effect(FRAME)
                    .key(self.key.clone())
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full(),
            );
        if self.tab.is_none() {
            shell = shell.child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .mark(PAINT)
                    .radius(radius)
                    .fill(linear(palette.dialog_background))
                    .border(self.stroke / scale, linear(palette.card_outline)),
            );
        }
        let (label, rect) =
            self.tab
                .as_ref()
                .map_or((self.compact_title.as_str(), scene.title), |(_, tab)| {
                    let height = chrome_title_metrics(self.metrics).text_height;
                    (
                        tab.title.label.as_str(),
                        SceneRect {
                            left: tab.row.left + self.metrics.padding,
                            top: tab.row.top + (tab.row.height - height) / 2.0,
                            width: tab.title.ink_width(self.metrics, self.stroke),
                            height,
                        },
                    )
                });
        let title = style(self.family, self.metrics, false);
        let small = style(self.family, self.metrics, true);
        shell = shell
            .child(ink(label, rect, bounds, scale, title, palette.primary_text).clip_rounded(0.0))
            .child(ink(
                &scene.kind.subtitle(),
                scene.subtitle,
                bounds,
                scale,
                small,
                palette.secondary_text,
            ))
            .children(scene.footer().into_iter().enumerate().map(|(i, line)| {
                let rect = SceneRect {
                    top: scene.content.bottom() + self.metrics.height * (0.35 + i as f32),
                    height: self.metrics.height,
                    ..scene.content
                };
                ink(&line, rect, bounds, scale, small, palette.secondary_text)
            }))
            .children(body);
        if scene.max_scroll > 0.0 {
            let track = SceneRect {
                left: scene.content.right() - 3.0 * scale,
                width: 2.0 * scale,
                ..scene.content
            };
            let thumb = scroll_thumb(track, scene.content.height, scene.scroll, scene.max_scroll);
            shell = shell.children(
                [
                    (track, palette.scrollbar_track),
                    (thumb, palette.dialog_scroll_thumb),
                ]
                .map(|(rect, color)| {
                    at(el(), rect, bounds, scale)
                        .mark(PAINT)
                        .radius(1.0)
                        .fill(linear(color))
                }),
            );
        }
        shell
    }
}

pub(super) fn at(element: El, rect: SceneRect, origin: SceneRect, scale: f32) -> El {
    element
        .absolute(
            (rect.left - origin.left) / scale,
            (rect.top - origin.top) / scale,
        )
        .size(rect.width.max(0.0) / scale, rect.height.max(0.0) / scale)
}

pub(super) fn ink(
    label: &str,
    rect: SceneRect,
    origin: SceneRect,
    scale: f32,
    style: TextStyle,
    color: crate::Color,
) -> El {
    at(
        rune::text(label)
            .font(style)
            .color(linear(color))
            .mark(PAINT)
            .a11y_hidden()
            .align(rune::Align::Start)
            .align_y(rune::Align::Start)
            .nowrap(),
        rect,
        origin,
        scale,
    )
}

use super::header_pilot::linear;

/// The admitted face stays fixed for the life of the preview window.
pub(crate) struct Font {
    family: &'static str,
    bytes: Arc<[u8]>,
    index: u32,
    pub(crate) epoch: Option<(u64, bool)>,
    text: RefCell<TextSystem>,
}

impl Font {
    pub(crate) fn new(family: String, bytes: Arc<[u8]>, index: u32) -> Result<Self, String> {
        if bytes.is_empty()
            || bytes.len() > 64 * 1024 * 1024
            || !text::add_font(Arc::clone(&bytes)).contains(&family)
        {
            return Err(format!("Rune could not register dialog font {family}"));
        }
        let family: &'static str = Box::leak(family.into_boxed_str());
        let mut font = Self {
            family,
            bytes,
            index,
            epoch: None,
            text: RefCell::new(TextSystem::new(&[], (family, "monospace"))),
        };
        font.validate()
            .then_some(font)
            .ok_or_else(|| format!("Rune selected a different dialog face for {family}"))
    }

    pub(crate) fn validate(&mut self) -> bool {
        let epoch = text::font_epoch();
        if let Some((checked, valid)) = self.epoch
            && checked == epoch
        {
            return valid;
        }
        let style = TextStyle::new(16.0, 400.0).family(Family::Named(self.family));
        let mut text = self.text.borrow_mut();
        let layout = text.layout_rich("Shortcuts", &[], style, 1.0, None);
        let mut runs = layout.lines().flat_map(|line| line.runs()).peekable();
        let valid = runs.peek().is_some()
            && runs.all(|run| {
                let face = run.font();
                face.index == self.index && face.data.as_ref() == self.bytes.as_ref()
            });
        self.epoch = Some((epoch, valid));
        valid
    }

    pub(crate) fn measure(&self, metrics: CellMetrics) -> Measure<'_> {
        Measure {
            font: self,
            metrics,
        }
    }

    #[cfg(test)]
    pub(crate) fn reject_face_for_test(&mut self) {
        self.index ^= 1;
        self.epoch = None;
    }
}

pub(crate) struct Measure<'a> {
    font: &'a Font,
    metrics: CellMetrics,
}

impl Measure<'_> {
    pub(crate) fn fit(&self, label: &str, width: f32) -> (String, f32) {
        let layout = self.font.text.borrow_mut().layout_rich(
            label,
            &[],
            style(Some(self.font.family), self.metrics, false),
            self.metrics.scale,
            None,
        );
        if layout.full_width() <= width {
            return (label.into(), layout.full_width());
        }
        let boundaries = layout
            .lines()
            .flat_map(|line| line.runs())
            .flat_map(|run| run.clusters())
            .flat_map(|cluster| {
                let range = cluster.text_range();
                [range.start, range.end]
            });
        fit_clusters(label, 0, width, boundaries, |text| self.width(text))
    }
}

pub(super) fn style(family: Option<&'static str>, metrics: CellMetrics, small: bool) -> TextStyle {
    let title = chrome_title_metrics(metrics);
    let (size, height) = if small {
        (11.0, 12.0)
    } else {
        (
            title.font_size / metrics.scale,
            title.line_height / metrics.scale,
        )
    };
    TextStyle::new(size, 400.0)
        .lh(height)
        .family(family.map_or(Family::Sans, Family::Named))
}

impl DialogText for Measure<'_> {
    fn width(&self, text: &str) -> f32 {
        #[cfg(test)]
        MEASURE_CALLS.set(MEASURE_CALLS.get() + 1);
        // Keep the same shape key for natural widths and wrapped row measurements.
        self.font
            .text
            .borrow_mut()
            .layout_rich_with(
                text,
                &[],
                style(Some(self.font.family), self.metrics, false),
                self.metrics.scale,
                None,
                RichLayoutOptions::new().wrap_anywhere(),
            )
            .full_width()
    }

    fn lines(&self, text: &str, width: f32) -> usize {
        #[cfg(test)]
        MEASURE_CALLS.set(MEASURE_CALLS.get() + 1);
        self.font
            .text
            .borrow_mut()
            .layout_rich_with(
                text,
                &[],
                style(Some(self.font.family), self.metrics, false),
                self.metrics.scale,
                Some(width.max(1.0)),
                RichLayoutOptions::new().wrap_anywhere(),
            )
            .len()
    }
}

#[cfg(test)]
pub(crate) fn test_font() -> (crate::FontSetup, Font) {
    let mut setup = crate::FontSetup::with_directories(
        &crate::FontSettings::default(),
        std::env::var_os("EON_VENUS_FONT_DIRS").as_deref(),
    )
    .unwrap();
    let font = setup.rune_dialog_font().unwrap();
    (setup, font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_font_matches_mounted_first_frame() {
        let (fonts, font) = test_font();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let metrics = fonts.metrics(f64::from(scale));
            let label = "A long unbroken label e\u{301} abcdefghijklmnopqrstuvwxyz";
            let width = 103.0;
            let fitted = font.measure(metrics).fit(label, width);
            assert!(fitted.1 <= width && fitted.0.contains('…'));
            let style = style(Some(font.family), metrics, false);
            let mut rt = rune::Runtime::new(
                (label, style, width / scale),
                |&(label, style, width), _| {
                    rune::col().child(
                        rune::text(label)
                            .font(style)
                            .key("dialog-row")
                            .w(width)
                            .h_fit()
                            .wrap_anywhere(),
                    )
                },
                (320.0, 640.0),
                rune::Env::new(true, scale),
            );
            rt.frame(0.0);
            let natural = rt.text.layout_rich(label, &[], style, scale, None);
            assert_eq!(font.measure(metrics).width(label), natural.full_width());
            let layout = rt.text.layout_rich_with(
                label,
                &[],
                style,
                scale,
                Some(width),
                RichLayoutOptions::new().wrap_anywhere(),
            );
            assert_eq!(font.measure(metrics).lines(label, width), layout.len());
            assert!(layout.lines().flat_map(|line| line.runs()).all(|run| {
                let face = run.font();
                face.index == font.index && face.data.as_ref() == font.bytes.as_ref()
            }));
            let (rect, _) = rt.presented("dialog-row").unwrap();
            let expected = layout.height();
            assert!(
                (rect[3] * scale - expected).abs() <= 1.0,
                "{scale}: {rect:?}, {expected}"
            );
        }
        assert!(Font::new(font.family.into(), Arc::clone(&font.bytes), font.index ^ 1).is_err());
    }

    #[test]
    fn shortcut_overlay_keeps_offscreen_labels_and_refuses_only_chrome() {
        use super::super::{
            header_pilot::marker,
            rune_host::{compose_chrome_instances, grid_view, without_chrome},
        };
        use crate::{DialogKind, ShortcutGroup, ShortcutRow, scene::DIALOG_PLACEMENTS};
        use accesskit::Role;
        use winit::dpi::PhysicalSize;

        let (setup, font) = test_font();
        let metrics = setup.metrics(1.0);
        let size = PhysicalSize::new(320, 180);
        let rows = (0..71)
            .map(|i| ShortcutRow::new("Alt+1", format!("Action {i}")))
            .collect();
        DIALOG_PLACEMENTS.set(0);
        let scene = DialogScene::new(
            DialogKind::Shortcuts { locked: false },
            vec![ShortcutGroup::new("Workspace", rows)],
            size,
            metrics,
            0.0,
            &font.measure(metrics),
        );
        assert!(scene.max_scroll > 0.0);
        assert!((1..=8).contains(&DIALOG_PLACEMENTS.get()));
        let paint = Paint::new(
            "dialog-frame".into(),
            (size.width, size.height),
            &scene,
            metrics,
            Some(&font),
            PanelHeading::Notch,
            1,
        );
        MEASURE_CALLS.set(0);
        let mut rt = rune::Runtime::new(
            (scene, paint),
            |(scene, paint), _| grid_view().child(marker()).child(paint.view(scene)),
            (320.0, 180.0),
            rune::Env::new(true, 1.0),
        );
        rt.track_marks = true;
        rt.window_focus(true);
        rt.frame(0.0);
        let tree = rt.accessibility_tree();
        assert_eq!(
            tree.nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::Dialog)
                .count(),
            1
        );
        let root = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(root.1.label(), Some("Eon shortcuts"));
        let labels = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::Label)
            .collect::<Vec<_>>();
        assert_eq!(labels.len(), 71);
        assert!(labels.last().unwrap().1.bounds().unwrap().height() == 0.0);
        assert_eq!(MEASURE_CALLS.get(), 0);

        let mut out = Vec::new();
        let marker = |instance: &Instance| instance.params[1] == rune::render::KIND_EFFECT;
        let first_dialog = rt
            .instances
            .iter()
            .position(|instance| marker(instance) && instance.border[0] == FRAME as f32)
            .unwrap();
        assert!(!rt.marks[..first_dialog].contains(&PAINT));
        assert!(compose_chrome_instances(
            &rt,
            None,
            Some(&rt.state.1),
            &mut out
        ));
        assert_eq!(out.iter().filter(|instance| marker(instance)).count(), 1);
        assert_eq!(
            out.iter().find(|instance| marker(instance)).unwrap().border[0],
            1.0
        );
        rt.marks.pop();
        assert!(!compose_chrome_instances(
            &rt,
            None,
            Some(&rt.state.1),
            &mut out
        ));
        assert!(out.is_empty());
        let base = without_chrome(&rt.instances);
        assert!(base.len() < rt.instances.len());
        assert_eq!(base.iter().filter(|instance| marker(instance)).count(), 1);
        assert_eq!(
            base.iter()
                .find(|instance| marker(instance))
                .unwrap()
                .border[0],
            1.0
        );
    }
}
