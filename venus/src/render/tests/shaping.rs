use super::*;

#[test]
fn shaped_preedit_follows_emitted_glyphs_without_charging_combining_marks() {
    let mut fonts = FontSetup::new(&FontSettings {
        family: Some("DejaVu Sans Mono".into()),
        size: 20.0,
        line_height: 1.5,
        ..Default::default()
    })
    .unwrap();
    let metrics = fonts.metrics(1.25);
    let cell_font = fitted_cell_font(&mut fonts.font_system, metrics, fonts.family, true);
    let mut font_system = fonts.font_system;
    let mut text_width = |text: &str| {
        let mut buffer = Buffer::new(
            &mut font_system,
            Metrics::new(cell_font.size, metrics.height),
        );
        buffer.set_size(Some(100.0), Some(metrics.height));
        buffer.set_wrap(Wrap::None);
        buffer.set_monospace_width(Some(metrics.width));
        buffer.set_text(text, &cell_font.attrs(), shaping(text), None);
        buffer.shape_until_scroll(&mut font_system, false);
        let glyphs = buffer
            .layout_runs()
            .next()
            .expect("the preedit should shape")
            .glyphs;
        let (left, right) = glyphs.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(left, right), glyph| (left.min(glyph.x), right.max(glyph.x + glyph.w)),
        );
        let (left_offset, width) = shaped_preedit_placement(&buffer);
        (width, right - left, left + left_offset)
    };

    let widths = ["e", "eee", "e\u{301}", "אבג"].map(|text| {
        let (width, emitted_width, left) = text_width(text);
        assert!(
            (width - emitted_width).abs() < 0.01,
            "{text:?} measured {width} but emitted {emitted_width}"
        );
        assert!(left.abs() < 0.01, "{text:?} starts at {left}");
        width
    });
    assert!((widths[0] - widths[2]).abs() < 0.01);
}

#[test]
fn ascii_uses_basic_shaping_without_weakening_unicode() {
    assert_eq!(shaping("plain ASCII"), Shaping::Basic);
    assert_eq!(shaping("e\u{301}"), Shaping::Advanced);
}

#[test]
fn wide_emoji_clusters_use_the_platform_colour_face() {
    use super::super::cells::NERD_FONT_FAMILY;

    let emoji_family = if cfg!(target_os = "macos") {
        "Apple Color Emoji"
    } else {
        "Noto Color Emoji"
    };
    let mut cache = glyphon::SwashCache::new();
    let mut observations = Vec::new();
    let mut all_match = true;
    for settings in [
        FontSettings {
            fallbacks: vec![NERD_FONT_FAMILY.into(), "Accelerando Terminal".into()],
            ..Default::default()
        },
        FontSettings::default(),
    ] {
        let mut fonts = FontSetup::new(&settings).unwrap();
        let configured = !settings.fallbacks.is_empty();
        assert_eq!(fonts.family.is_some(), configured);
        let metrics = fonts.metrics(1.0);
        let cell_font = fitted_cell_font(
            &mut fonts.font_system,
            metrics,
            fonts.family,
            fonts.configured,
        );
        for (text, wide, bold, emoji) in [
            ("🇯🇵", true, false, true),
            ("👨\u{200d}👩\u{200d}👧", true, false, true),
            ("❤\u{fe0f}", true, false, true),
            ("❤\u{fe0f}", true, true, true),
            ("中", true, false, false),
            ("❤\u{fe0e}", true, false, false),
            ("❤\u{fe0f}", false, false, false),
            ("A", false, false, false),
        ] {
            let style = (bold, false);
            let attrs = cell_text_attrs(cell_font, text, wide, style);
            let mut buffer = Buffer::new_empty(Metrics::new(cell_font.size, metrics.height));
            buffer.set_size(
                Some(metrics.width * if wide { 2.0 } else { 1.0 }),
                Some(metrics.height),
            );
            buffer.set_wrap(Wrap::None);
            buffer.set_monospace_width(Some(metrics.width));
            set_cell_layer(
                &mut buffer,
                text,
                &cell_text_segments(text),
                &attrs,
                &attrs,
                &attrs,
                false,
            );
            shape_cell_text(
                &mut buffer,
                &mut fonts.font_system,
                cell_font,
                text,
                style,
                &attrs,
            );
            let glyphs: Vec<_> = buffer
                .layout_runs()
                .flat_map(|run| run.glyphs)
                .map(|glyph| {
                    // harfrust hides unmapped ignorables as blank spaces; Venus's letter spacing can still add trailing advance.
                    let hidden = glyph.glyph_id != 0
                        && fonts
                            .font_system
                            .get_font(glyph.font_id, Weight::NORMAL)
                            .is_some_and(|font| {
                                glyph.glyph_id == font.as_swash().charmap().map(' ')
                            })
                        && cache
                            .get_image(
                                &mut fonts.font_system,
                                glyph.physical((0.0, 0.0), 1.0).cache_key,
                            )
                            .as_ref()
                            .is_none_or(|image| {
                                image.placement.width == 0 || image.placement.height == 0
                            });
                    (
                        glyph.glyph_id,
                        glyph.w,
                        hidden,
                        fonts
                            .font_system
                            .db()
                            .face(glyph.font_id)
                            .unwrap()
                            .families
                            .clone(),
                    )
                })
                .collect();
            let matches = if emoji {
                glyphs.iter().filter(|(_, _, hidden, _)| !hidden).count() == 1
                    && glyphs.iter().all(|(id, _, _, families)| {
                        *id != 0 && families.iter().any(|(family, _)| family == emoji_family)
                    })
            } else {
                attrs.family != Family::Name(emoji_family)
            };
            all_match &= matches;
            observations.push(format!(
                "configured={configured} {text:?} wide={wide} bold={bold}: {} glyphs (id, width, hidden, families) {glyphs:?}, matches={matches}",
                glyphs.len()
            ));
        }
    }
    assert!(
        all_match,
        "expected one visible nonzero glyph from {emoji_family} for each wide emoji and ordinary routing for controls:\n{}",
        observations.join("\n")
    );
}

#[test]
fn emoji_fallback_preserves_ordinary_cell_routing() {
    use super::super::cells::NERD_FONT_FAMILY;
    use glyphon::{FontSystem, fontdb};

    let emoji_family = if cfg!(target_os = "macos") {
        "Apple Color Emoji"
    } else {
        "Noto Color Emoji"
    };
    let mut original = FontSystem::new();
    let emoji_id = original
        .db()
        .query(&fontdb::Query {
            families: &[Family::Name(emoji_family)],
            ..Default::default()
        })
        .expect("the accepted font environment supplies the emoji face");
    assert_eq!(
        original
            .get_font(emoji_id, Weight::NORMAL)
            .unwrap()
            .as_swash()
            .charmap()
            .map('\u{2329}'),
        0,
        "the partial-coverage case must be absent from the emoji face"
    );
    let mut failures = Vec::new();
    for with_emoji in [false, true] {
        let mut db = fontdb::Database::new();
        for face in original.db().faces().filter(|face| {
            face.families.iter().any(|(family, _)| {
                ["DejaVu Sans Mono", "DejaVu Sans", NERD_FONT_FAMILY].contains(&family.as_str())
            }) || (with_emoji && face.id == emoji_id)
        }) {
            db.push_face_info(face.clone());
        }
        let mut fonts = FontSetup::resolve(
            &FontSettings {
                family: Some("DejaVu Sans Mono".into()),
                fallbacks: vec![NERD_FONT_FAMILY.into()],
                ..Default::default()
            },
            FontSystem::new_with_locale_and_db("en-US".into(), db),
            None,
        )
        .unwrap();
        let metrics = fonts.metrics(1.0);
        let cell_font = fitted_cell_font(&mut fonts.font_system, metrics, fonts.family, true);
        let cases: &[(&str, bool)] = if with_emoji {
            &[("\u{2329}", false)]
        } else {
            &[("❤\u{fe0f}", false), ("🇯🇵", false), ("❤\u{fe0f}", true)]
        };
        for &(text, italic) in cases {
            let style = (true, italic);
            let mut shape = |wide| {
                let attrs = cell_text_attrs(cell_font, text, wide, style);
                let mut buffer = Buffer::new_empty(Metrics::new(cell_font.size, metrics.height));
                buffer.set_size(Some(metrics.width * 2.0), Some(metrics.height));
                buffer.set_wrap(Wrap::None);
                buffer.set_monospace_width(Some(metrics.width));
                set_cell_layer(
                    &mut buffer,
                    text,
                    &cell_text_segments(text),
                    &attrs,
                    &attrs,
                    &attrs,
                    false,
                );
                shape_cell_text(
                    &mut buffer,
                    &mut fonts.font_system,
                    cell_font,
                    text,
                    style,
                    &attrs,
                );
                buffer
                    .layout_runs()
                    .flat_map(|run| run.glyphs)
                    .map(|glyph| {
                        (
                            glyph.glyph_id,
                            glyph.font_id,
                            fonts
                                .font_system
                                .db()
                                .face(glyph.font_id)
                                .unwrap()
                                .post_script_name
                                .clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let actual = shape(true);
            let ordinary = shape(false);
            if actual != ordinary {
                failures.push(format!(
                    "with_emoji={with_emoji} {text:?} bold=true italic={italic}: routed={actual:?}, ordinary={ordinary:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn row_text_context(fonts: &mut FontSetup, columns: u16) -> RowTextContext {
    let metrics = fonts.metrics(1.25);
    RowTextContext {
        metrics,
        cell_font: fitted_cell_font(
            &mut fonts.font_system,
            metrics,
            fonts.family,
            fonts.configured,
        ),
        family: fonts.family,
        columns,
    }
}

fn owner(attachment: u64) -> RowOwner {
    RowOwner {
        attachment,
        preview: false,
    }
}

#[expect(clippy::too_many_arguments, reason = "mirrors RowTextCache::place")]
fn place_row(
    cache: &mut RowTextCache,
    fonts: &mut FontSystem,
    owner: RowOwner,
    row: &DrawRow,
    context: RowTextContext,
    blink: bool,
    origin: SceneRect,
    top: f32,
    clip: SceneRect,
) -> Vec<PlacedText> {
    let mut text = Vec::new();
    cache.place(
        owner, row, context, fonts, blink, origin, top, clip, &mut text,
    );
    text
}

#[test]
fn row_text_cache_reuses_equal_rows_after_placement_changes() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 3);
    let mut row = padding_scene().content.remove(0);
    row.cells[0].text = "A".into();
    let origin = SceneRect {
        left: 0.25,
        top: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let mut cache = RowTextCache::default();
    // Blink, clip, position, cursor and hover are placement state, never shape state.
    let mut first = None;
    for (blink, top) in [(true, 10.25), (false, 15.75)] {
        let text = place_row(
            &mut cache,
            &mut fonts.font_system,
            owner(0),
            &row,
            context,
            blink,
            origin,
            top,
            origin,
        );
        let shaped = Arc::clone(&cache.entry(&row, context).unwrap().shaped);
        let first = first.get_or_insert_with(|| Arc::clone(&shaped));
        assert!(Arc::ptr_eq(first, &shaped));
        assert_eq!(text[0].top, top - context.cell_font.top_offset);
    }
    cache.begin();
    cache.finish(&HashSet::new());
    assert_eq!(cache.entry_count(), 0, "a missing scene cannot retain rows");
    assert!(
        cache.cell_shapes[ascii_shape_index(b'A', false, false)].is_some(),
        "an unchanged context keeps shaped ASCII cells across rebuilds"
    );
}

fn row_text_snapshot(text: &[PlacedText]) -> Vec<String> {
    text.iter()
        .map(|text| {
            let glyphs = text
                .buffer
                .layout_runs()
                .map(|run| {
                    format!(
                        "{:?}/{:?}/{:?}/{:?}",
                        run.line_w, run.line_y, run.line_height, run.glyphs
                    )
                })
                .collect::<Vec<_>>();
            format!(
                "{:?}/{:?}/{:?}/{:?}/{glyphs:?}",
                text.left.to_bits(),
                text.top.to_bits(),
                (text.bound_left, text.bound_top, text.right, text.bottom),
                text.color
            )
        })
        .collect()
}

// Original uncached cell-placement loop: one font database for both sides of the oracle.
fn uncached_row_text(
    row: &DrawRow,
    context: RowTextContext,
    fonts: &mut FontSystem,
    blink: bool,
    origin: SceneRect,
    top: f32,
    clip: SceneRect,
) -> Vec<PlacedText> {
    let mut runs = Vec::new();
    row.append_glyph_runs(0, &mut runs);
    runs.retain(|run| run.style.foreground_visible(blink));
    let mut text = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        if block_span(&run.text, run.columns == 1).is_some() {
            continue;
        }
        let left =
            origin.left + context.metrics.padding + f32::from(run.column) * context.metrics.width;
        let width = f32::from(run.columns) * context.metrics.width;
        let ink_width = f32::from(
            cell_ink_span(
                run.column,
                run.columns,
                &run.text,
                runs.get(index + 1).map(|next| next.column),
                context.columns,
            ) - run.column,
        ) * context.metrics.width;
        let Some(bounds) = (SceneRect {
            left,
            top,
            width: ink_width.max(1.0),
            height: context.metrics.height.max(1.0),
        })
        .intersection(clip) else {
            continue;
        };
        let bounds = text_clip_bounds(bounds);
        for (buffer, box_drawing) in shape_cell_layers(
            fonts,
            context.metrics,
            context.cell_font,
            context.family,
            &run.text,
            width,
            context.metrics.height,
            (run.style.bold, run.style.italic),
            run.columns == 2,
        )
        .into_iter()
        .zip([false, true])
        {
            let Some(buffer) = buffer else {
                continue;
            };
            text.push(PlacedText {
                buffer: buffer.into(),
                custom_glyph: None,
                left,
                top: top
                    - if box_drawing {
                        0.0
                    } else {
                        context.cell_font.top_offset
                    },
                bound_left: bounds.left,
                bound_top: bounds.top,
                right: bounds.right,
                bottom: bounds.bottom,
                color: Color::rgba(
                    run.style.foreground.r,
                    run.style.foreground.g,
                    run.style.foreground.b,
                    run.style.foreground_alpha(),
                ),
            });
        }
    }
    text
}

#[test]
fn row_text_cache_exactly_matches_uncached_placement_after_clip_and_blink_changes() {
    let mut fonts = clipping_test_fonts();
    let mut row = DrawRow {
        wrapped: false,
        wrap_continuation: false,
        cells: Vec::new(),
    };
    for (index, text) in [
        "A",
        "e\u{301}",
        "中",
        "",
        "👨\u{200d}👩\u{200d}👧",
        "",
        "⠿",
        "─",
        "█",
        "\u{f013}",
        " ",
        "j",
        "B",
        "A",
        "A",
        "A",
    ]
    .into_iter()
    .enumerate()
    {
        row.cells.push(DrawCell {
            width: match index {
                2 | 4 => CellWidth::Wide,
                3 | 5 => CellWidth::SpacerTail,
                _ => CellWidth::Narrow,
            },
            text: text.into(),
            hyperlink: String::new(),
            style: DrawStyle {
                blink: index == 11,
                faint: matches!(index, 6 | 13),
                bold: index == 14,
                italic: matches!(index, 1 | 15),
                ..plain_style()
            },
        });
    }
    let context = row_text_context(&mut fonts, row.cells.len() as u16);
    let origin = SceneRect {
        left: 0.25,
        top: 0.0,
        width: 400.0,
        height: 200.0,
    };
    let mut cache = RowTextCache::default();
    for blink in [true, false, true] {
        for offset in [
            0.0,
            0.25,
            -0.25,
            context.metrics.height - 0.25,
            -context.metrics.height + 0.25,
        ] {
            for width in [25.5, 400.0] {
                let clip = SceneRect {
                    left: 0.5,
                    top: 20.5,
                    width,
                    height: 30.25,
                };
                let top = 20.25 + offset;
                cache.begin();
                let mut cached = place_row(
                    &mut cache,
                    &mut fonts.font_system,
                    owner(0),
                    &row,
                    context,
                    blink,
                    origin,
                    top,
                    clip,
                );
                let entry = cache.entry(&row, context).unwrap();
                let shaped = &entry.shaped;
                let faint_index = entry.runs.iter().position(|run| run.column == 13).unwrap();
                let faint = &shaped[faint_index];
                assert!(
                    Arc::ptr_eq(shaped[0][0].as_ref().unwrap(), faint[0].as_ref().unwrap(),),
                    "faint A must reuse the earlier plain A's shape"
                );
                let uncached = uncached_row_text(
                    &row,
                    context,
                    &mut fonts.font_system,
                    blink,
                    origin,
                    top,
                    clip,
                );
                assert_eq!(
                    row_text_snapshot(&cached),
                    row_text_snapshot(&uncached),
                    "blink={blink}, offset={offset}, width={width}"
                );
                // A frame overlay may alter placements; it cannot poison the cached bounds.
                for text in &mut cached {
                    text.bottom = 0;
                }
            }
        }
    }
}

#[test]
fn row_text_cache_keeps_only_visible_entries_and_shares_equal_content() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 3);
    let mut row = padding_scene().content.remove(0);
    row.cells[0].text = "A".into();
    let clip = SceneRect {
        left: 0.0,
        top: 0.0,
        width: 200.0,
        height: context.metrics.height * 2.5,
    };
    let place = |cache: &mut RowTextCache, fonts: &mut FontSystem, owner, row: &DrawRow, top| {
        place_row(cache, fonts, owner, row, context, true, clip, top, clip)
    };
    let mut cache = RowTextCache::default();
    for offset in 0..40 {
        cache.begin();
        for attachment in 0..2 {
            for index in 0..60 {
                let top = (index as f32 - offset as f32) * context.metrics.height - 0.25;
                place(
                    &mut cache,
                    &mut fonts.font_system,
                    owner(attachment),
                    &row,
                    top,
                );
            }
        }
        place(
            &mut cache,
            &mut fonts.font_system,
            RowOwner {
                attachment: 0,
                preview: true,
            },
            &row,
            0.0,
        );
        cache.finish(&HashSet::new());
        assert_eq!(cache.entry_count(), 1, "equal rows share one entry");
        assert_eq!(cache.reshapes, 1, "equal rows shape once");
        let visible_rows = (0..60)
            .filter(|index| {
                let top = (*index as f32 - offset as f32) * context.metrics.height - 0.25;
                top < clip.bottom() && top + context.metrics.height > clip.top
            })
            .count();
        assert!(
            visible_rows > 0 && visible_rows < 60,
            "only rows intersecting the clip are placed"
        );
        let entry = cache.entry(&row, context).unwrap();
        let count = |owner: RowOwner| {
            entry
                .owners
                .iter()
                .filter(|(existing, _)| *existing == owner)
                .count()
        };
        let (first, second) = (count(owner(0)), count(owner(1)));
        let preview = count(RowOwner {
            attachment: 0,
            preview: true,
        });
        assert_eq!((first, second, preview), (visible_rows, visible_rows, 1));
        assert_eq!(entry.owners.len(), first + second + preview);
    }
}

#[test]
fn fully_dirty_rows_replace_shapes_and_equal_rows_reuse_them() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 3);
    let mut row = padding_scene().content.remove(0);
    let clip = SceneRect {
        left: 0.0,
        top: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let mut cache = RowTextCache::default();
    let mut previous: Option<std::sync::Weak<ShapedRow>> = None;
    for (value, text_changed, restyle) in [
        ("a", true, true),
        ("a", false, true),
        ("b", true, true),
        ("c", true, true),
        ("c", false, false),
    ] {
        if text_changed {
            for cell in &mut row.cells {
                cell.text = value.into();
            }
        }
        if restyle {
            for (index, cell) in row.cells.iter_mut().enumerate() {
                cell.style.selected = !cell.style.selected;
                cell.style.foreground.r = cell.style.foreground.r.wrapping_add(37);
                cell.hyperlink = format!("urn:{value}:{index}");
            }
            row.wrapped = !row.wrapped;
            row.wrap_continuation = !row.wrap_continuation;
        }
        cache.begin();
        let text = place_row(
            &mut cache,
            &mut fonts.font_system,
            owner(0),
            &row,
            context,
            true,
            clip,
            0.0,
            clip,
        );
        cache.finish(&HashSet::new());
        assert_eq!(text.len(), 3);
        assert!(
            text.windows(2)
                .all(|pair| std::ptr::eq(&*pair[0].buffer, &*pair[1].buffer))
        );
        let current = Arc::clone(&cache.entry(&row, context).unwrap().shaped);
        if let Some(previous) = previous.replace(Arc::downgrade(&current)) {
            if text_changed {
                assert!(
                    previous.upgrade().is_none(),
                    "text change must drop the old shape"
                );
            } else {
                let previous = previous.upgrade().unwrap();
                assert!(
                    Arc::ptr_eq(&previous, &current),
                    "non-shaping change and equal rows reuse the shape"
                );
            }
        }
        let uncached =
            uncached_row_text(&row, context, &mut fonts.font_system, true, clip, 0.0, clip);
        assert_eq!(row_text_snapshot(&text), row_text_snapshot(&uncached));
    }
}

fn assert_row_cache_transition(
    change: impl FnOnce(&mut DrawRow, &mut RowTextContext),
    shaping: bool,
) {
    let mut fonts = clipping_test_fonts();
    let mut row = DrawRow {
        wrapped: false,
        wrap_continuation: false,
        cells: [
            ("e", CellWidth::Narrow),
            ("❤\u{fe0f}", CellWidth::Wide),
            ("", CellWidth::SpacerTail),
            ("─", CellWidth::Narrow),
            ("⠿", CellWidth::Narrow),
            ("R", CellWidth::Narrow),
        ]
        .into_iter()
        .map(|(text, width)| DrawCell {
            text: text.into(),
            width,
            hyperlink: String::new(),
            style: plain_style(),
        })
        .collect(),
    };
    let mut context = row_text_context(&mut fonts, 6);
    let original_row = row.clone();
    let original_context = context;
    let clip = SceneRect {
        left: 0.25,
        top: 0.0,
        width: 400.0,
        height: 200.0,
    };
    let place = |cache: &mut RowTextCache,
                 fonts: &mut FontSystem,
                 row: &DrawRow,
                 context: RowTextContext| {
        place_row(
            cache,
            fonts,
            owner(0),
            row,
            context,
            true,
            clip,
            10.25,
            clip,
        )
    };
    let mut cache = RowTextCache::default();
    cache.begin();
    place(&mut cache, &mut fonts.font_system, &row, context);
    cache.finish(&HashSet::new());
    let before = Arc::clone(&cache.entry(&row, context).expect("original row").shaped);
    let before_weak = Arc::downgrade(&before);
    change(&mut row, &mut context);
    assert!(
        row != original_row || context != original_context,
        "transition must change an input"
    );
    cache.begin();
    let text = place(&mut cache, &mut fonts.font_system, &row, context);
    let refreshed = Arc::clone(&cache.entry(&row, context).expect("changed row").shaped);
    if shaping {
        assert!(
            !Arc::ptr_eq(&before, &refreshed),
            "changed shaping input must invalidate the row"
        );
        if context.metrics != original_context.metrics
            || context.cell_font != original_context.cell_font
            || context.family != original_context.family
        {
            assert!(
                !Arc::ptr_eq(
                    before[0][0].as_ref().unwrap(),
                    refreshed[0][0].as_ref().unwrap()
                ),
                "changed cell context must invalidate shared layers within a rebuild"
            );
        }
        drop(before);
        cache.finish(&HashSet::new());
        assert!(
            before_weak.upgrade().is_none(),
            "changed shaping input drops the old shape"
        );
    } else {
        assert!(
            Arc::ptr_eq(&before, &refreshed),
            "placement-only change must reuse the shape"
        );
        cache.finish(&HashSet::new());
    }
    let uncached = uncached_row_text(
        &row,
        context,
        &mut fonts.font_system,
        true,
        clip,
        10.25,
        clip,
    );
    assert_eq!(row_text_snapshot(&text), row_text_snapshot(&uncached));
    cache.begin();
    place(&mut cache, &mut fonts.font_system, &row, context);
    assert!(
        Arc::ptr_eq(
            &refreshed,
            &cache.entry(&row, context).expect("refreshed row").shaped
        ),
        "updated key must reuse the next equal row"
    );
}

macro_rules! shaping_transition {
    ($name:ident, $change:expr) => {
        #[test]
        fn $name() {
            assert_row_cache_transition($change, true);
        }
    };
}

macro_rules! placement_transition {
    ($name:ident, $change:expr) => {
        #[test]
        fn $name() {
            assert_row_cache_transition($change, false);
        }
    };
}

shaping_transition!(row_cache_transition_text, |row, _| {
    row.cells[0].text = "g".into()
});
shaping_transition!(row_cache_transition_combining, |row, _| {
    row.cells[0].text = "e\u{301}".into()
});
shaping_transition!(row_cache_transition_wide_glyph, |row, _| {
    row.cells[1].text = "🇯🇵".into()
});
shaping_transition!(row_cache_transition_widths, |row, _| {
    row.cells[1].width = CellWidth::Narrow;
    row.cells[2].width = CellWidth::Narrow;
});
placement_transition!(row_cache_transition_hyperlink, |row, _| {
    row.cells[0].hyperlink = "https://example.invalid".into()
});
placement_transition!(row_cache_transition_wrapped, |row, _| {
    row.wrapped = true
});
placement_transition!(row_cache_transition_wrap_continuation, |row, _| {
    row.wrap_continuation = true
});
placement_transition!(row_cache_transition_foreground, |row, _| {
    row.cells[0].style.foreground.r ^= 32
});
placement_transition!(row_cache_transition_background, |row, _| {
    row.cells[0].style.background.r ^= 32
});
placement_transition!(row_cache_transition_underline_color, |row, _| {
    row.cells[0].style.underline_color.r ^= 32
});
shaping_transition!(row_cache_transition_bold, |row, _| {
    row.cells[0].style.bold = true
});
shaping_transition!(row_cache_transition_italic, |row, _| {
    row.cells[0].style.italic = true
});
placement_transition!(row_cache_transition_faint, |row, _| {
    row.cells[0].style.faint = true
});
placement_transition!(row_cache_transition_blink, |row, _| {
    row.cells[0].style.blink = true
});
shaping_transition!(row_cache_transition_invisible, |row, _| {
    row.cells[0].style.invisible = true
});
placement_transition!(row_cache_transition_selected, |row, _| {
    row.cells[0].style.selected = true
});
placement_transition!(row_cache_transition_strikethrough, |row, _| {
    row.cells[0].style.strikethrough = true
});
placement_transition!(row_cache_transition_overline, |row, _| {
    row.cells[0].style.overline = true
});
placement_transition!(row_cache_transition_protected, |row, _| {
    row.cells[0].style.protected = true
});
placement_transition!(row_cache_transition_background_default, |row, _| {
    row.cells[0].style.background_is_default = !row.cells[0].style.background_is_default
});
placement_transition!(row_cache_transition_underline, |row, _| {
    row.cells[0].style.underline = orbit_protocol::Underline::Single
});
shaping_transition!(row_cache_transition_scale, |_, context| {
    context.metrics.scale += 0.25
});
shaping_transition!(row_cache_transition_metric_width, |_, context| {
    context.metrics.width += 0.5
});
shaping_transition!(row_cache_transition_metric_height, |_, context| {
    context.metrics.height += 0.5
});
shaping_transition!(row_cache_transition_metric_font_size, |_, context| {
    context.metrics.font_size += 0.5
});
shaping_transition!(row_cache_transition_padding, |_, context| {
    context.metrics.padding += 0.5
});
shaping_transition!(row_cache_transition_font_size, |_, context| {
    context.cell_font.size += 0.5
});
shaping_transition!(row_cache_transition_font_top, |_, context| {
    context.cell_font.top_offset += 0.5
});
shaping_transition!(row_cache_transition_box_size, |_, context| {
    context.cell_font.box_size += 0.5
});
shaping_transition!(row_cache_transition_box_spacing, |_, context| {
    context.cell_font.box_letter_spacing += 0.5
});
shaping_transition!(row_cache_transition_family, |_, context| {
    context.family = None
});
shaping_transition!(row_cache_transition_columns, |_, context| {
    context.columns += 1
});

#[test]
fn row_text_cache_persists_ascii_shapes_across_rebuilds_until_context_changes() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 8);
    let mut row = padding_scene().content.remove(0);
    row.cells[0].text = "A".into();
    let origin = SceneRect::from_edges([0.0, 0.0, 200.0, 100.0]);
    let mut cache = RowTextCache::default();
    let place = |cache: &mut RowTextCache, fonts: &mut FontSystem, ctx| {
        place_row(cache, fonts, owner(1), &row, ctx, true, origin, 0.0, origin);
        Arc::clone(
            cache.entry(&row, ctx).unwrap().shaped[0][0]
                .as_ref()
                .unwrap(),
        )
    };
    let first = place(&mut cache, &mut fonts.font_system, context);
    cache.begin();
    cache.finish(&HashSet::new());
    assert!(Arc::ptr_eq(
        &first,
        &place(&mut cache, &mut fonts.font_system, context)
    ));
    let mut resized = context;
    resized.metrics = fonts.metrics(2.0);
    resized.cell_font = fitted_cell_font(
        &mut fonts.font_system,
        resized.metrics,
        fonts.family,
        fonts.configured,
    );
    cache.begin();
    assert!(!Arc::ptr_eq(
        &first,
        &place(&mut cache, &mut fonts.font_system, resized)
    ));
    assert_eq!(cache.cell_shapes.len(), ASCII_SLOTS);
}

#[test]
fn wide_row_clip_break_matches_unclipped_text_and_foregrounds() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 182);
    let mut row = DrawRow {
        wrapped: false,
        wrap_continuation: false,
        cells: vec![padding_scene().content[0].cells[0].clone(); 182],
    };
    row.cells[0].text = "A".into();
    row.cells[1].text = "█".into();
    row.cells[41].text = "\u{e0b0}".into();
    row.cells[41].style.underline = orbit_protocol::Underline::Single;
    row.cells[42].text = "界".into();
    row.cells[42].width = CellWidth::Wide;
    row.cells[42].style.underline = orbit_protocol::Underline::Curly;
    row.cells[43].width = CellWidth::SpacerTail;
    row.cells[44].text = "█".into();
    row.cells[44].style.underline = orbit_protocol::Underline::Single;
    row.cells[45].text = "Z".into();
    row.cells[45].style.invisible = true;
    row.cells[180].text = "X".into();
    row.cells[180].style.underline = orbit_protocol::Underline::Curly;
    let origin = SceneRect::from_edges([0.0, 0.0, 2400.0, 40.0]);
    let clip = SceneRect::from_edges([
        0.0,
        0.0,
        context.metrics.padding + 43.0 * context.metrics.width,
        40.0,
    ]);
    let mut cache = RowTextCache::default();
    let actual = place_row(
        &mut cache,
        &mut fonts.font_system,
        owner(1),
        &row,
        context,
        true,
        origin,
        0.0,
        clip,
    );
    let expected = uncached_row_text(
        &row,
        context,
        &mut fonts.font_system,
        true,
        origin,
        0.0,
        clip,
    );
    assert_eq!(row_text_snapshot(&actual), row_text_snapshot(&expected));
    let mut scene = padding_scene();
    scene.columns = 182;
    scene.rows = 1;
    scene.content = vec![row];
    let rects = |scene: &Scene, clip| {
        let mut batch = RectangleBatch::new(2400, 40);
        batch.clip = clip;
        build_scene_rectangles(&mut batch, scene, &[], None, true, context.metrics, origin);
        batch.bytes
    };
    let (clipped, full) = (rects(&scene, Some(clip)), rects(&scene, None));
    scene.columns = 43;
    scene.content[0].cells.truncate(43);
    assert_eq!(clipped, rects(&scene, None));
    assert!(clipped.len() < full.len());
}

#[test]
fn hidden_live_rows_survive_within_the_retention_bound_and_otherwise_go_as_a_batch() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 34);
    let blank = padding_scene().content.remove(0).cells.remove(0);
    let origin = SceneRect::from_edges([0.0, 0.0, 4_000.0, 4_000.0]);
    let live = HashSet::from([0, 1, 2, 3]);
    let content = |row: usize, cells: usize| {
        let mut content = DrawRow {
            wrapped: false,
            wrap_continuation: false,
            cells: vec![blank.clone(); cells],
        };
        content.cells[row % cells].text = char::from(b'!' + (row % 94) as u8).to_string();
        content
    };
    let place =
        |cache: &mut RowTextCache, fonts: &mut FontSystem, owner, row: usize, cells: usize| {
            place_row(
                cache,
                fonts,
                owner,
                &content(row, cells),
                context,
                true,
                origin,
                0.0,
                origin,
            );
        };
    // Hidden rows of three live peers, one glyph each among counted blanks: (rows, rows of 34
    // cells with the rest of 33, kept). The bound holds at 256 rows and 8,600 cells.
    // Row 0 of the peers deliberately collides with the drawn attachment 0 row 0 below (`!` at
    // column 0, 34 cells), so its hidden owner must survive sharing the drawn entry.
    for (rows, wide, kept) in [(256, 152, true), (257, 119, false), (256, 153, false)] {
        let peer = |row: usize| (1 + row as u64 % 3, row, 33 + usize::from(row < wide));
        let mut cache = RowTextCache::default();
        cache.begin();
        for (attachment, row, cells) in (0..rows).map(peer) {
            place(
                &mut cache,
                &mut fonts.font_system,
                owner(attachment),
                row,
                cells,
            );
        }
        // A drawn terminal's clipped row, a peer's preview and a detached terminal never count.
        for (attachment, preview, row) in [(0, false, 0), (0, false, 1), (1, true, 0)] {
            place(
                &mut cache,
                &mut fonts.font_system,
                RowOwner {
                    attachment,
                    preview,
                },
                row,
                34,
            );
        }
        place(&mut cache, &mut fonts.font_system, owner(9), 0, 34);
        cache.finish(&live);
        let shown = (0..rows)
            .map(|row| {
                let (_, _, cells) = peer(row);
                Arc::clone(
                    &cache
                        .entry(&content(row, cells), context)
                        .expect("peer row")
                        .shaped,
                )
            })
            .collect::<Vec<_>>();
        // Zoom: only terminal 0's first row is drawn.
        cache.begin();
        place(&mut cache, &mut fonts.font_system, owner(0), 0, 34);
        cache.finish(&live);
        let hidden_cells = (0..rows)
            .map(|row| 33 + usize::from(row < wide))
            .sum::<usize>();
        assert_eq!(
            cache.hidden_tally(&live, &cache.drawn_attachments()),
            if kept { (rows, hidden_cells) } else { (0, 0) },
            "{rows} rows, {wide} wide"
        );
        let mut left = cache
            .entries()
            .flat_map(|entry| entry.owners.iter().map(|(owner, _)| owner.attachment))
            .collect::<Vec<_>>();
        left.sort_unstable();
        let mut expected = vec![0];
        if kept {
            expected.extend((0..rows).map(|row| 1 + row as u64 % 3));
        }
        expected.sort_unstable();
        assert_eq!(left, expected, "{rows} rows, {wide} wide");
        if kept {
            // Returning peers reuse every shape.
            cache.begin();
            for (attachment, row, cells) in (0..rows).map(peer) {
                place(
                    &mut cache,
                    &mut fonts.font_system,
                    owner(attachment),
                    row,
                    cells,
                );
            }
            for (row, shape) in shown.iter().enumerate() {
                let (_, _, cells) = peer(row);
                let current = &cache
                    .entry(&content(row, cells), context)
                    .expect("returned peer")
                    .shaped;
                assert!(Arc::ptr_eq(shape, current));
            }
        }
    }
}

#[test]
fn hidden_peer_keeps_its_owner_when_a_drawn_row_shares_its_content() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 4);
    let origin = SceneRect::from_edges([0.0, 0.0, 400.0, 200.0]);
    let live = HashSet::from([0, 1]);
    let mut row = padding_scene().content.remove(0);
    row.cells[0].text = "A".into();
    let mut other = row.clone();
    other.cells[0].text = "B".into();
    let mut cache = RowTextCache::default();
    let place =
        |cache: &mut RowTextCache, fonts: &mut FontSystem, attachment, content: &DrawRow| {
            place_row(
                cache,
                fonts,
                owner(attachment),
                content,
                context,
                true,
                origin,
                0.0,
                origin,
            );
        };
    cache.begin();
    place(&mut cache, &mut fonts.font_system, 0, &row);
    place(&mut cache, &mut fonts.font_system, 1, &row);
    cache.finish(&live);
    let shape = Arc::clone(&cache.entry(&row, context).unwrap().shaped);
    cache.begin();
    place(&mut cache, &mut fonts.font_system, 0, &row);
    cache.finish(&live);
    assert_eq!(
        cache.hidden_tally(&live, &cache.drawn_attachments()),
        (1, row.cells.len())
    );
    assert_eq!(cache.entry(&row, context).unwrap().owners.len(), 2);
    cache.begin();
    place(&mut cache, &mut fonts.font_system, 0, &other);
    cache.finish(&live);
    let entry = cache
        .entry(&row, context)
        .expect("hidden peer keeps the row");
    assert!(Arc::ptr_eq(&entry.shaped, &shape));
    assert_eq!(entry.owners, vec![(owner(1), false)]);
    assert_eq!(
        cache.hidden_tally(&live, &cache.drawn_attachments()),
        (1, row.cells.len())
    );
    assert_eq!(cache.reshapes, 2, "only the new drawn row shaped");
    cache.begin();
    place(&mut cache, &mut fonts.font_system, 1, &row);
    assert!(Arc::ptr_eq(
        &cache.entry(&row, context).unwrap().shaped,
        &shape
    ));
    assert_eq!(cache.reshapes, 2);
}

#[test]
fn row_text_cache_hits_scrolled_rows_by_content_without_reshaping() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 80);
    let origin = SceneRect::from_edges([0.0, 0.0, 1_600.0, 900.0]);
    let blank = padding_scene().content.remove(0).cells.remove(0);
    let row = |index: usize| {
        let mut row = DrawRow {
            wrapped: index.is_multiple_of(2),
            wrap_continuation: index.is_multiple_of(3),
            cells: vec![blank.clone(); 80],
        };
        row.cells[0].text = char::from(b'A' + index as u8).to_string();
        row.cells[0].style.bold = index.is_multiple_of(2);
        row.cells[0].style.italic = index.is_multiple_of(3);
        row.cells[0].style.foreground.r = (index * 7) as u8;
        row.cells[4].text = ["é", "e\u{301}", "⠿", "─", "\u{f013}"][index % 5].into();
        row.cells[4].style.faint = index.is_multiple_of(4);
        row.cells[7].text = format!("r{index}");
        if index % 6 == 5 {
            row.cells[4].text = "中".into();
            row.cells[4].width = CellWidth::Wide;
            row.cells[5].width = CellWidth::SpacerTail;
        }
        row
    };
    let top =
        |index: usize| origin.top + context.metrics.padding + index as f32 * context.metrics.height;
    let place = |cache: &mut RowTextCache, fonts: &mut FontSystem, row: &DrawRow, top: f32| {
        place_row(
            cache,
            fonts,
            owner(0),
            row,
            context,
            true,
            origin,
            top,
            origin,
        )
    };
    let place_frame = |cache: &mut RowTextCache, fonts: &mut FontSystem, rows: &[DrawRow]| {
        cache.begin();
        let mut text = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            text.extend(place(cache, fonts, row, top(index)));
        }
        cache.finish(&HashSet::from([0]));
        let shapes = rows
            .iter()
            .map(|row| Arc::clone(&cache.entry(row, context).expect("visible row").shaped))
            .collect::<Vec<_>>();
        (shapes, text)
    };
    let oracle = |rows: &[DrawRow], fonts: &mut FontSystem| {
        let mut snapshot = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let top = top(index);
            snapshot.extend(row_text_snapshot(&uncached_row_text(
                row, context, fonts, true, origin, top, origin,
            )));
        }
        snapshot
    };
    let rows = (0..25).map(row).collect::<Vec<_>>();
    let mut cache = RowTextCache::default();
    let (cold_shapes, cold_text) = place_frame(&mut cache, &mut fonts.font_system, &rows[..24]);
    assert_eq!(cache.reshapes, 24);
    assert_eq!(
        row_text_snapshot(&cold_text),
        oracle(&rows[..24], &mut fonts.font_system)
    );
    let (warm_shapes, warm_text) = place_frame(&mut cache, &mut fonts.font_system, &rows[1..25]);
    assert_eq!(cache.reshapes, 25, "only the new bottom row reshapes");
    for (index, shape) in warm_shapes[..23].iter().enumerate() {
        assert!(
            Arc::ptr_eq(shape, &cold_shapes[index + 1]),
            "shifted row {index} reuses its shape"
        );
    }
    let mut fresh = RowTextCache::default();
    let (_, fresh_text) = place_frame(&mut fresh, &mut fonts.font_system, &rows[1..25]);
    assert_eq!(fresh.reshapes, 24);
    assert_eq!(
        row_text_snapshot(&warm_text),
        row_text_snapshot(&fresh_text)
    );
    assert_eq!(
        row_text_snapshot(&warm_text),
        oracle(&rows[1..25], &mut fonts.font_system)
    );
}

#[test]
fn row_text_cache_stays_bounded_under_scroll_churn() {
    let mut fonts = clipping_test_fonts();
    let context = row_text_context(&mut fonts, 8);
    let origin = SceneRect::from_edges([0.0, 0.0, 400.0, 200.0]);
    let template = padding_scene().content.remove(0);
    let row = |frame: usize| {
        let mut row = template.clone();
        row.cells[0].text = format!("r{frame}");
        row
    };
    let top =
        |index: usize| origin.top + context.metrics.padding + index as f32 * context.metrics.height;
    let place = |cache: &mut RowTextCache, fonts: &mut FontSystem, row: &DrawRow, top: f32| {
        place_row(
            cache,
            fonts,
            owner(0),
            row,
            context,
            true,
            origin,
            top,
            origin,
        )
    };
    let visible_rows = 5_usize;
    let mut queue = (0..visible_rows).map(row).collect::<VecDeque<_>>();
    let mut cache = RowTextCache::default();
    let live = HashSet::from([0]);
    let mut reshapes = 0;
    for frame in 0..300 {
        cache.begin();
        for (index, row) in queue.iter().enumerate() {
            place(&mut cache, &mut fonts.font_system, row, top(index));
        }
        cache.finish(&live);
        assert_eq!(cache.entry_count(), visible_rows, "frame {frame}");
        assert!(cache.rows.len() <= visible_rows, "frame {frame}");
        let delta = cache.reshapes - reshapes;
        reshapes = cache.reshapes;
        assert_eq!(
            delta,
            if frame == 0 { visible_rows } else { 1 },
            "frame {frame}"
        );
        queue.pop_front();
        queue.push_back(row(visible_rows + frame));
    }
}
