use std::{rc::Rc, sync::Arc};

use rune::{
    El, Family, TextStyle,
    color::srgb_decode,
    effect, el,
    render::{Instance, KIND_TRIANGLE},
    text::{self, RichLayoutOptions},
};

use crate::{
    CellMetrics, DialogKind, DialogScene, DialogText, Palette, PaletteMode, PanelHeading,
    SceneRect, WindowMenuAction,
    application::rune_host::Host,
    contour::{
        CardFill, FrameTitle, FrameTitleTab, chrome_title_metrics, fit_clusters,
        physical_outline_width, rounded_outline_rects, rounded_radius, title_tab_bands,
        title_tab_outline_rects,
    },
    render::scroll_thumb,
    scene::tokens::{WRAPPED_LINE_ROWS, dialog_padding, dialog_radius, dialog_row_radius},
};

pub(crate) const FRAME: u32 = 4;
pub(crate) const PAINT: u32 = 5;

#[cfg(test)]
thread_local! {
    static MEASURE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static WRAP_MEASURE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static VIEW_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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
    pub(crate) fn view(&self, scene: &DialogScene, a11y_active: bool) -> El {
        #[cfg(test)]
        VIEW_BUILDS.set(VIEW_BUILDS.get() + 1);
        let scale = self.metrics.scale;
        let content = scene.content;
        let hidden = SceneRect {
            width: 0.0,
            height: 0.0,
            ..content
        };
        let clip = |rect: SceneRect| rect.intersection(content).unwrap_or(hidden);
        let mut body = Vec::new();
        if self.family.is_some() {
            let palette = Palette::builtin(PaletteMode::Dark);
            let small = style(self.family, self.metrics, true);
            let shortcuts = matches!(scene.kind(), DialogKind::Shortcuts { .. });
            let single_row = if shortcuts {
                chrome_title_metrics(self.metrics).text_height.ceil()
            } else {
                (self.metrics.height * 1.3).round()
            };
            let height = if shortcuts {
                self.metrics.height
            } else {
                self.metrics.height * WRAPPED_LINE_ROWS
            };
            let normal = style(self.family, self.metrics, false).lh(height / scale);
            let wrap = |e: El, on: bool| if on { e.wrap_anywhere() } else { e };
            let mut visual = at(el(), content, scene.bounds, scale)
                .clip_rounded(0.0)
                .a11y_hidden();
            let headings = scene
                .groups
                .iter()
                .map(|group| (&group.title, group.heading))
                .chain(
                    scene
                        .continued
                        .iter()
                        .map(|&(group, rect)| (&scene.groups[group].title, rect)),
                );
            for (title, rect) in headings
                .filter(|(title, rect)| !title.is_empty() && rect.intersection(content).is_some())
            {
                visual = visual.child(ink(
                    title,
                    rect,
                    content,
                    scale,
                    small,
                    palette.secondary_text,
                ));
            }
            for row in scene
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .filter(|row| row.rect.intersection(content).is_some())
            {
                let key = SceneRect {
                    width: row.label_width,
                    ..row.rect
                };
                let left = key.right() + scene.label_gap;
                let action = SceneRect {
                    left,
                    width: (row.rect.right() - left).max(1.0),
                    ..row.rect
                };
                if row.focused {
                    visual = visual.child(
                        at(el(), row.rect, content, scale)
                            .mark(PAINT)
                            .radius(dialog_row_radius(self.metrics) / scale)
                            .fill(linear(palette.control_hover)),
                    );
                }
                if !row.shortcut.is_empty() {
                    let chip = ink(
                        &row.shortcut,
                        key,
                        content,
                        scale,
                        normal,
                        palette.shortcut_key_text,
                    );
                    visual = visual.child(wrap(chip, scene.labels_squeezed));
                }
                let text = ink(
                    &row.action,
                    action,
                    content,
                    scale,
                    normal,
                    palette.shortcut_action_text,
                );
                visual = visual.child(wrap(text, row.rect.height > single_row + 0.5));
            }
            body.push(visual);
        }
        for (group_index, group) in scene.groups.iter().enumerate() {
            if !a11y_active && group.rows.iter().all(|row| row.menu_action.is_none()) {
                continue;
            }
            let heading = clip(group.heading);
            let titled = !group.title.is_empty();
            let origin = if titled { heading } else { scene.bounds };
            let rows = group
                .rows
                .iter()
                .enumerate()
                .filter_map(|(row_index, row)| {
                    if !a11y_active && row.menu_action.is_none() {
                        return None;
                    }
                    let node = at(el(), clip(row.rect), origin, scale);
                    let label = scene.row_accessible_value(row);
                    Some(if let Some(action) = &row.menu_action {
                        let pick = action.clone();
                        let focus = action.clone();
                        node.key(menu_action_key(action))
                            .role("button")
                            .label(label)
                            .focusable(true)
                            .no_focus_ring()
                            .on_press_tx(move |host: &mut Host, tx| host.menu_press(&pick, tx))
                            .on_focus_change(move |host: &mut Host, focused, tx| {
                                host.menu_focus(&focus, focused, tx)
                            })
                    } else {
                        node.key(format!("binding-{group_index}-{row_index}"))
                            .role("label")
                            .a11y_value(label)
                    })
                });
            if titled {
                body.push(
                    at(el(), heading, scene.bounds, scale)
                        .key(format!("group-{group_index}"))
                        .role("group")
                        .label(group.title.clone())
                        .children(rows),
                );
            } else {
                body.extend(rows);
            }
        }
        self.shell(scene, body)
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
        for rect in title_tab_bands(*card, tab, 0.0) {
            push_band(out, rect, palette.dialog_background, 1.0, clip);
        }
        let cut = card.bounds.top + rounded_radius(card.bounds, card.radius);
        let mut below = clip;
        below[1] = below[1].max(cut);
        for (rect, alpha) in rounded_outline_rects(card.bounds, card.radius, self.stroke) {
            push_band(out, rect, palette.card_outline, alpha, below);
        }
        for (rect, alpha) in title_tab_outline_rects(*card, tab, self.stroke) {
            push_band(out, rect, palette.card_outline, alpha, clip);
        }
    }

    fn shell(&self, scene: &DialogScene, body: Vec<El>) -> El {
        let metadata = scene.accessibility();
        let bounds = scene.bounds;
        let scale = self.metrics.scale;
        let palette = Palette::builtin(PaletteMode::Dark);
        let radius = dialog_radius(dialog_padding(self.metrics, bounds.width)) / scale;
        let mut shell = at(el(), bounds, SceneRect::default(), scale)
            .key("eon-dialog")
            .instant_changes()
            .clip_rounded(0.0)
            .modal_trap()
            .role(if metadata.alert {
                "alertdialog"
            } else {
                "dialog"
            })
            .label(metadata.label.into_owned())
            .description(metadata.description)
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
            .child(ink(label, rect, bounds, scale, title, palette.primary_text))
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

pub(crate) fn menu_action_key(action: &WindowMenuAction) -> String {
    match action {
        WindowMenuAction::Detach => "window-menu-detach".into(),
        WindowMenuAction::Quit => "window-menu-quit".into(),
        WindowMenuAction::Updates => "window-menu-updates".into(),
        WindowMenuAction::QuitOther { id, generation } => {
            format!("window-menu-peer-{generation}-{id}")
        }
    }
}

fn at(element: El, rect: SceneRect, origin: SceneRect, scale: f32) -> El {
    element
        .absolute(
            (rect.left - origin.left) / scale,
            (rect.top - origin.top) / scale,
        )
        .size(rect.width.max(0.0) / scale, rect.height.max(0.0) / scale)
}

fn ink(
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
            .nowrap()
            .clip_rounded(0.0),
        rect,
        origin,
        scale,
    )
}

fn push_band(
    out: &mut Vec<Instance>,
    rect: SceneRect,
    color: crate::Color,
    alpha: f32,
    clip: [f32; 4],
) {
    let (x, y, r, b) = (rect.left, rect.top, rect.right(), rect.bottom());
    let triangle = |radii, uv| Instance {
        rect: [x, y, rect.width, rect.height],
        radii,
        uv,
        fill: linear(color).premul(alpha),
        border: [0.0; 4],
        params: [0.0, KIND_TRIANGLE, 0.0, 1.0],
        clip,
        fade: [0; 4],
    };
    out.push(triangle([x, y, x, b], [r, b, 0.0, 0.0]));
    out.push(triangle([x, y, r, b], [r, y, 0.0, 0.0]));
}

/// The sRGB scene colour as Rune's linear colour.
pub(crate) fn linear(color: crate::Color) -> rune::Color {
    let [r, g, b] = [color.r, color.g, color.b].map(|byte| srgb_decode(f32::from(byte) / 255.0));
    rune::Color { r, g, b, a: 1.0 }
}

/// The admitted face stays fixed for the life of the preview window.
pub(crate) struct Font {
    family: &'static str,
    bytes: Arc<[u8]>,
    index: u32,
    /// The text Rune must shape in this face alone.
    sample: String,
    pub(crate) epoch: Option<(u64, bool)>,
}

impl Font {
    pub(crate) fn new(family: String, bytes: Arc<[u8]>, index: u32) -> Result<Self, String> {
        Self::shaping(family, bytes, index, "Shortcuts".into())
    }

    /// The face at `index` in `bytes`, admitted only if Rune shapes `sample` in it alone.
    pub(crate) fn shaping(
        family: String,
        bytes: Arc<[u8]>,
        index: u32,
        sample: String,
    ) -> Result<Self, String> {
        if bytes.is_empty()
            || bytes.len() > 64 * 1024 * 1024
            || !text::add_font(Arc::clone(&bytes)).contains(&family)
        {
            return Err(format!("Rune could not register font {family}"));
        }
        let family: &'static str = Box::leak(family.into_boxed_str());
        let mut font = Self {
            family,
            bytes,
            index,
            sample,
            epoch: None,
        };
        font.validate()
            .then_some(font)
            .ok_or_else(|| format!("Rune selected a different face for {family}"))
    }

    /// The Rune family name of the admitted face.
    pub(crate) fn family(&self) -> &'static str {
        self.family
    }

    pub(crate) fn validate(&mut self) -> bool {
        let epoch = text::font_epoch();
        if let Some((checked, valid)) = self.epoch
            && checked == epoch
        {
            return valid;
        }
        let style = TextStyle::new(16.0, 400.0).family(Family::Named(self.family));
        let layout = text::with_text(|ts| ts.layout_rich(&self.sample, &[], style, 1.0, None));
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
        let lh = chrome_title_metrics(metrics).line_height;
        Measure {
            font: self,
            metrics,
            line_height: lh,
        }
    }

    pub(crate) fn measure_dialog(&self, metrics: CellMetrics, shortcuts: bool) -> Measure<'_> {
        let lh = if shortcuts {
            metrics.height
        } else {
            metrics.height * WRAPPED_LINE_ROWS
        };
        Measure {
            font: self,
            metrics,
            line_height: lh,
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
    line_height: f32,
}

impl Measure<'_> {
    fn style(&self) -> TextStyle {
        style(Some(self.font.family), self.metrics, false).lh(self.line_height / self.metrics.scale)
    }

    fn layout(&self, text: &str, max_width: Option<f32>) -> Rc<text::parley::Layout<text::Ink>> {
        // Use the same shape key for fitted titles, natural widths, and wrapped rows.
        text::with_text(|ts| {
            ts.layout_rich_with(
                text,
                &[],
                self.style(),
                self.metrics.scale,
                max_width,
                RichLayoutOptions::new().wrap_anywhere(),
            )
        })
    }

    pub(crate) fn fit(&self, label: &str, width: f32) -> (String, f32) {
        let layout = self.layout(label, None);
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

fn style(family: Option<&'static str>, metrics: CellMetrics, small: bool) -> TextStyle {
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
        self.layout(text, None).full_width()
    }

    fn max_ascii_width(&self, text: &str) -> Option<f32> {
        let (style, scale) = (self.style(), self.metrics.scale);
        text::with_text(|ts| ts.ascii_line(style, scale, true)?.max_width(text))
    }

    fn lines(&self, text: &str, width: f32) -> usize {
        #[cfg(test)]
        MEASURE_CALLS.set(MEASURE_CALLS.get() + 1);
        if text.is_empty() {
            return 1;
        }
        let (width, style, scale) = (width.max(1.0), self.style(), self.metrics.scale);
        let opts = RichLayoutOptions::new().wrap_anywhere();
        let wrapped = text::with_text(|ts| {
            let single = ts
                .cached_layout_rich_with(text, &[], style, scale, None, opts)
                .is_some_and(|c| c.len() == 1 && c.full_width() <= width)
                || ts
                    .ascii_line(style, scale, true)
                    .and_then(|line| line.max_width(text))
                    .is_some_and(|ub| ub <= width);
            (!single).then(|| {
                ts.layout_rich_with(text, &[], style, scale, Some(width), opts)
                    .len()
            })
        });
        #[cfg(test)]
        if wrapped.is_some() {
            WRAP_MEASURE_CALLS.set(WRAP_MEASURE_CALLS.get() + 1);
        }
        wrapped.unwrap_or(1)
    }
}

#[cfg(test)]
pub(crate) fn test_font() -> (crate::FontSetup, Font) {
    let mut setup = crate::FontSetup::with_directories(
        &crate::FontSettings::default(),
        std::env::var_os("EON_VENUS_FONT_DIRS").as_deref(),
    )
    .unwrap();
    if let Some(path) = std::env::var_os("EON_VENUS_TEST_SANS_FONT") {
        setup
            .set_header_font_file(std::path::Path::new(&path))
            .unwrap();
    }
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
            let opts = RichLayoutOptions::new().wrap_anywhere();
            let layout = rt
                .text
                .layout_rich_with(label, &[], style, scale, Some(width), opts);
            let m = font.measure(metrics);
            for ascii in ["", "Short", "Ctrl+Alt+Shift+W", "Trail  "] {
                let (ub, w) = (m.max_ascii_width(ascii), m.width(ascii));
                assert!(ub.unwrap() >= w, "scale={scale} {ascii:?} ub={ub:?} w={w}");
            }
            for non_ascii in ["a\nb", "a\x07b", "e\u{301} ok", "日本語"] {
                assert!(m.max_ascii_width(non_ascii).is_none());
            }
            let non_sc = font.measure_dialog(metrics, false);
            let non_sc_style = style.lh(metrics.height * WRAPPED_LINE_ROWS / scale);
            let text = "Keep terminals running";
            let non_sc_w = rune::text::lend(&mut rt.text, || non_sc.width(text));
            let hit = rt
                .text
                .cached_layout_rich_with(text, &[], non_sc_style, scale, None, opts);
            assert_eq!(Some(non_sc_w), hit.map(|l| l.full_width()));
            WRAP_MEASURE_CALLS.set(0);
            assert_eq!(m.lines(label, width), layout.len());
            assert_eq!(WRAP_MEASURE_CALLS.get(), 1);
            for s in [
                "",
                "Short",
                "Trail  ",
                "a\nb",
                "e\u{301} ok",
                "日本語",
                label,
            ] {
                let w = m.width(s).max(1.0);
                for p in [w, (w - 0.5).max(1.0), w + 8.0] {
                    WRAP_MEASURE_CALLS.set(0);
                    let want = rt
                        .text
                        .layout_rich_with(s, &[], style, scale, Some(p), opts)
                        .len();
                    assert_eq!(m.lines(s, p), want, "{scale} {s:?} @ {p}");
                    if !s.is_empty() && !s.contains('\n') && p >= w {
                        assert_eq!(WRAP_MEASURE_CALLS.get(), 0);
                    }
                }
            }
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
        use super::super::rune_host::{compose_chrome_instances, grid_view, without_chrome};
        use crate::{DialogKind, ShortcutGroup, ShortcutRow, scene::DIALOG_PLACEMENTS};
        use accesskit::Role;
        use winit::dpi::PhysicalSize;

        let (setup, font) = test_font();
        let metrics = setup.metrics(1.0);
        let size = PhysicalSize::new(320, 180);
        let rows = (0..70)
            .map(|i| ShortcutRow::new("Alt+1", format!("Action {i}")))
            .collect();
        let reset = || {
            DIALOG_PLACEMENTS.set(0);
            MEASURE_CALLS.set(0);
            WRAP_MEASURE_CALLS.set(0);
        };
        let measure = font.measure(metrics);
        reset();
        let scene = DialogScene::new(
            DialogKind::Shortcuts { locked: false },
            vec![
                ShortcutGroup::new("Workspace", rows),
                ShortcutGroup::new("Tools", vec![ShortcutRow::new("Alt+2", "Other action")]),
            ],
            size,
            metrics,
            0.0,
            &measure,
        );
        assert!(scene.max_scroll > 0.0 && DIALOG_PLACEMENTS.get() <= 4);
        assert!(MEASURE_CALLS.get() <= 3 * 71 + 12 && WRAP_MEASURE_CALLS.get() == 0);
        let wide = (0..66)
            .map(|i| {
                let d = ["Long overflowing description for tiny wrap", "Short"]
                    [usize::from(i % 4 != 0)];
                ShortcutRow::new("Alt+Shift+Backspace", format!("{d} {i}"))
            })
            .collect();
        reset();
        let tiny_wide = DialogScene::new(
            DialogKind::Shortcuts { locked: false },
            vec![ShortcutGroup::new("Workspace", wide)],
            size,
            metrics,
            0.0,
            &measure,
        );
        assert!(tiny_wide.max_scroll > 0.0 && DIALOG_PLACEMENTS.get() <= 2);
        assert!(MEASURE_CALLS.get() <= 3 * 66 + 11 && (1..=17).contains(&WRAP_MEASURE_CALLS.get()));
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
            |(scene, paint), cx| grid_view().child(paint.view(scene, cx.a11y_active())),
            (320.0, 180.0),
            rune::Env::new(true, 1.0),
        );
        rt.track_marks = true;
        rt.window_focus(true);
        rt.frame(0.0);
        assert!(rt.presented("binding-0-0").is_none());
        assert!(rt.presented("group-0").is_none());
        let mut link = rune::AccessibilityLink::new();
        link.activate();
        link.service(&mut rt, "Venus");
        rt.frame(0.0);
        assert!(rt.presented("binding-0-0").is_some());
        assert!(rt.presented("binding-1-0").is_some());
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
        assert!(compose_chrome_instances(&rt, Some(&rt.state.1), &mut out));
        assert_eq!(out.iter().filter(|instance| marker(instance)).count(), 1);
        assert_eq!(
            out.iter().find(|instance| marker(instance)).unwrap().border[0],
            1.0
        );
        rt.marks.pop();
        assert!(!compose_chrome_instances(&rt, Some(&rt.state.1), &mut out));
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

    #[test]
    fn dialog_prepare_warms_rt_text_for_zero_frame_reshapes() {
        use super::super::rune_host::grid_view;
        use crate::{DialogKind, ShortcutGroup, ShortcutRow};
        use winit::dpi::PhysicalSize;

        let (setup, font) = test_font();
        let (metrics, size) = (setup.metrics(1.0), PhysicalSize::new(1280, 800));
        let rows = (0..36)
            .map(|i| ShortcutRow::new(format!("Alt+{i}"), format!("Workspace action {i}")))
            .collect();
        let groups = vec![ShortcutGroup::new("Workspace", rows)];
        let mut rt = rune::Runtime::new(
            Option::<(DialogScene, Paint)>::None,
            |d, cx| {
                d.as_ref().map_or_else(grid_view, |(s, p)| {
                    grid_view().child(p.view(s, cx.a11y_active()))
                })
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (scene, paint) = rune::text::lend(&mut rt.text, || {
            let k = DialogKind::Shortcuts { locked: false };
            let m = font.measure_dialog(metrics, true);
            let s = DialogScene::new(k, groups, size, metrics, 0.0, &m);
            let p = Paint::new(
                "f".into(),
                (1280, 800),
                &s,
                metrics,
                Some(&font),
                PanelHeading::Notch,
                1,
            );
            (s, p)
        });
        let (shaped, rebroken) = (rt.text.shaped, rt.text.rebroken);
        assert!(shaped > 0, "prepare must shape into rt.text");
        rt.state = Some((scene, paint));
        rt.invalidate();
        rt.frame(0.016);
        assert!(rt.text.shaped - shaped <= 4 && rt.text.rebroken == rebroken);
    }
}
