use rune::{El, el};

use crate::{
    DialogKind, DialogScene, Palette, PaletteMode, SceneRect, scene::shortcuts_description,
};

use super::dialog::{Paint, at, ink, style};

pub(super) fn view(paint: &Paint, scene: &DialogScene) -> El {
    let scale = paint.metrics.scale;
    let content = scene.content;
    let hidden = SceneRect {
        width: 0.0,
        height: 0.0,
        ..content
    };
    let clip = |rect: SceneRect| rect.intersection(content).unwrap_or(hidden);
    let mut body = Vec::new();
    if paint.family.is_some() {
        let palette = Palette::builtin(PaletteMode::Dark);
        let small = style(paint.family, paint.metrics, true);
        let normal = style(paint.family, paint.metrics, false);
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
            visual = visual.child(
                ink(title, rect, content, scale, small, palette.secondary_text).clip_rounded(0.0),
            );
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
            visual = visual
                .child(
                    ink(
                        &row.shortcut,
                        key,
                        content,
                        scale,
                        normal,
                        palette.shortcut_key_text,
                    )
                    .clip_rounded(0.0),
                )
                .child(
                    ink(
                        &row.action,
                        action,
                        content,
                        scale,
                        normal,
                        palette.shortcut_action_text,
                    )
                    .wrap_anywhere()
                    .clip_rounded(0.0),
                );
        }
        body.push(visual);
    }
    for (index, group) in scene.groups.iter().enumerate() {
        let heading = clip(group.heading);
        let element = at(el(), heading, scene.bounds, scale)
            .key(format!("group-{index}"))
            .role("group")
            .label(group.title.clone());
        body.push(
            element.children(group.rows.iter().enumerate().map(|(index, row)| {
                at(el(), clip(row.rect), heading, scale)
                    .key(format!("binding-{index}"))
                    .role("label")
                    .a11y_value(format!("{} — {}", row.shortcut, row.action))
            })),
        );
    }
    let locked = matches!(scene.kind(), DialogKind::Shortcuts { locked: true });
    paint.shell(scene, "Eon shortcuts", shortcuts_description(locked), body)
}
