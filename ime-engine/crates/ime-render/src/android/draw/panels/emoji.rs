use super::*;

fn tone_marker(canvas: &Canvas, r: Rect, d: f32, color: u32) {
    let x = r.right - 5. * d;
    let y = r.bottom - 5. * d;
    let mut marker = skia_safe::PathBuilder::new();
    marker.move_to((x - 4. * d, y));
    marker.line_to((x, y - 4. * d));
    marker.line_to((x, y));
    marker.close();
    canvas.draw_path(&marker.detach(), &paint(color));
}

impl Painter {
    pub(in crate::android::draw) fn quick_emoji(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let f = scene.frame;
        if f.quick_height <= 0. || scene.content.panel != Panel::Keys {
            return;
        }
        let s = &scene.config.style;
        let layout = crate::emoji::EmojiLayout::new(f, s);
        let count = layout.columns().min(scene.quick_emoji.len());
        let width = f.width / count.max(1) as f32;
        let t = scene.picker_motion.quick.value.clamp(0., 1.);
        let size = layout
            .glyph_size
            .min(f.quick_height * 0.86)
            .min(width * 0.86);
        for (index, entry) in scene.quick_emoji.iter().take(count).enumerate() {
            let r = Rect::from_xywh(
                index as f32 * width,
                f.grid_top - f.quick_height,
                width,
                f.quick_height,
            );
            self.typing_label(
                canvas,
                &entry.text,
                r,
                size * (0.82 + 0.18 * t),
                alpha(s.colors.foreground, t),
                1,
            );
            if entry.variants.len() > 1 {
                tone_marker(canvas, r, s.density, alpha(s.colors.muted, t));
            }
            nodes.push((
                SemanticNode {
                    id: 75_000 + index as u32,
                    label: entry.name.clone(),
                    text: entry.text.clone(),
                    state: if entry.variants.len() > 1 {
                        s.text("Skin tone variants available").into()
                    } else {
                        String::new()
                    },
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                    selected: false,
                    enabled: true,
                    scrollable: false,
                    has_long_click: entry.variants.len() > 1,
                    alternatives: entry.variants.clone(),
                },
                UiCommand::SelectEmoji {
                    text: entry.text.clone(),
                },
            ));
            self.register_last(
                nodes,
                mask(r),
                Some(ControlId::named("quick-emoji", &entry.text)),
                s.colors.foreground,
            );
        }
    }

    fn emoji_search_header(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        layout: &crate::emoji::EmojiLayout,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let picker = &scene.emoji;
        let header = bounds(layout.header);
        let full_search = picker.searching || !picker.query.is_empty();
        let search = if full_search {
            Rect::new(
                layout.search.left,
                layout.search.top,
                f.width - 8. * d,
                layout.search.bottom,
            )
        } else {
            bounds(layout.search)
        };
        canvas.draw_rect(header, &paint(s.colors.background));
        let collapse = !full_search && scene.picker_motion.categories.target > 0.;
        let action = if collapse {
            UiCommand::SetEmojiCategories { expanded: false }
        } else {
            UiCommand::SearchEmoji
        };
        let search_id = if collapse { 6004 } else { 6000 };
        let mut field = search;
        if full_search {
            field.left = 8. * d;
        }
        canvas.draw_round_rect(
            field,
            field.height() / 2.,
            field.height() / 2.,
            &paint(s.colors.cap),
        );
        if full_search {
            self.control(
                canvas,
                s,
                bounds(layout.back),
                if picker.searching { 6002 } else { 4000 },
                s.text(if picker.searching {
                    "Back to emoji"
                } else {
                    "Back to keyboard"
                }),
                Some("arrow_back"),
                if picker.searching {
                    UiCommand::BrowseEmoji
                } else {
                    UiCommand::ShowKeys
                },
                true,
                nodes,
            );
            let back = bounds(layout.back);
            self.override_last(
                nodes,
                UiShape::Circle {
                    center: (back.center_x(), back.center_y()),
                    radius: 16. * d,
                },
                mask(back),
                s.colors.foreground,
            );
        } else {
            let icon = Rect::from_xywh(
                search.left + search.height() / 2. - 10. * d,
                search.center_y() - 10. * d,
                20. * d,
                20. * d,
            );
            self.icon(canvas, "search", icon, s.colors.muted);
        }
        let search_end = if full_search {
            bounds(layout.clear).left
        } else {
            search.right
        };
        let text_left = if full_search {
            search.left
        } else {
            search.left + 40. * d
        };
        let text_rect = Rect::new(
            text_left,
            search.top,
            (search_end - 8. * d).max(text_left + 1.),
            search.bottom,
        );
        let role = if picker.query.is_empty() {
            TextRole::Ui
        } else {
            TextRole::Typing
        };
        let label = if picker.query.is_empty() {
            s.text("Search emoji")
        } else {
            &picker.query
        };
        let size = if full_search { 16. } else { 14. } * d * s.font_scale.min(1.3);
        canvas.save();
        canvas.clip_rect(text_rect, None, true);
        if picker.searching && !picker.query.is_empty() {
            // Shape the complete private query and keep the native caret in view.
            // A trailing zero-width space supplies a real glyph position at End.
            let text = format!("{}\u{200b}", picker.query);
            let width = self
                .paragraph_for_role(&text, size, s.colors.foreground, 8192., 1, false, role)
                .max_intrinsic_width()
                .max(text_rect.width())
                + 2. * d;
            let paragraph =
                self.paragraph_for_role(&text, size, s.colors.foreground, width, 1, false, role);
            let glyph = paragraph.get_glyph_info_at_utf16_offset(picker.query_cursor as usize);
            let x = glyph.as_ref().map_or(0., |g| {
                if g.text_direction == skia_safe::textlayout::TextDirection::RTL {
                    g.grapheme_layout_bounds.right
                } else {
                    g.grapheme_layout_bounds.left
                }
            });
            let offset = (x - text_rect.width() + 2. * d).max(0.);
            let y = text_rect.center_y() - paragraph.height() / 2.;
            paragraph.paint(canvas, (text_rect.left - offset, y));
            canvas.draw_rect(
                Rect::from_xywh(text_rect.left + x - offset, y, 1.5 * d, paragraph.height()),
                &paint(s.colors.primary),
            );
        } else {
            let opacity = if full_search {
                1.
            } else {
                (1. - scene.picker_motion.categories.value * 2.).max(0.)
            };
            let paragraph = self.paragraph_for_role(
                label,
                size,
                alpha(
                    if full_search {
                        s.colors.foreground
                    } else {
                        s.colors.muted
                    },
                    opacity,
                ),
                text_rect.width(),
                1,
                false,
                role,
            );
            let y = text_rect.center_y() - paragraph.height() / 2.;
            paragraph.paint(canvas, (text_rect.left, y));
            if picker.searching {
                canvas.draw_rect(
                    Rect::from_xywh(text_rect.left, y, 1.5 * d, paragraph.height()),
                    &paint(s.colors.primary),
                );
            }
        }
        canvas.restore();
        // Search is idempotent: tapping an active query never dismisses it.
        nodes.push((
            SemanticNode {
                id: search_id,
                label: s
                    .text(if collapse {
                        "Collapse categories"
                    } else {
                        "Search emoji"
                    })
                    .into(),
                text: picker.query.clone(),
                state: String::new(),
                left: search.left,
                top: header.top,
                right: search_end,
                bottom: header.bottom,
                selected: picker.searching,
                enabled: true,
                scrollable: false,
                has_long_click: false,
                alternatives: Vec::new(),
            },
            action.clone(),
        ));
        if !self.ui_controls.is_reused() {
            let id = ControlId::command(search_id, &action);
            self.ui_controls.register_with_hit(
                search_id,
                id,
                round_mask(search, search.height() / 2.),
                mask(Rect::new(
                    search.left,
                    header.top,
                    search_end,
                    header.bottom,
                )),
                true,
            );
            self.ui_controls.set_ink(id, s.colors.foreground);
        }
        if !picker.query.is_empty() {
            let clear = bounds(layout.clear);
            self.control(
                canvas,
                s,
                clear,
                6001,
                s.text("Clear emoji search"),
                Some("close"),
                UiCommand::ClearEmojiSearch,
                true,
                nodes,
            );
            self.override_last(
                nodes,
                UiShape::Circle {
                    center: (clear.center_x(), clear.center_y()),
                    radius: 16. * d,
                },
                mask(clear),
                s.colors.foreground,
            );
        }
        if picker.searching {
            let grid = crate::emoji::SearchGrid::new(f, d, layout.cell_width);
            let converting = matches!(s.language.as_str(), "JAPANESE" | "CHINESE" | "KOREAN")
                && !scene.engine.composition.text.is_empty()
                && !scene.engine.candidates.is_empty();
            if grid.rows == 2 || !converting {
                self.search_results(canvas, scene, nodes, &grid, layout.glyph_size);
            }
            if grid.rows == 2 || converting {
                self.query_words(canvas, scene, nodes, converting);
            }
        }
    }

    fn search_results(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        grid: &crate::emoji::SearchGrid,
        glyph_size: f32,
    ) {
        let picker = &scene.emoji;
        let s = &scene.config.style;
        let d = s.density;
        let area = bounds(grid.area);
        let limit = grid.limit(picker.items.len());
        let (layer, offset) = if grid.rows == 2 {
            self.panel_limit = limit;
            (ScrollLayer::PanelHorizontal, scene.panel_scroll)
        } else {
            self.candidate_limit = limit;
            (ScrollLayer::Candidates, scene.candidate_scroll)
        };
        let radius = if grid.rows == 2 { 24. * d } else { 0. };
        canvas.save();
        canvas.clip_rrect(
            skia_safe::RRect::new_rect_xy(area, radius, radius),
            None,
            true,
        );
        canvas.draw_rect(
            area,
            &paint(if grid.rows == 2 {
                s.colors.cap
            } else {
                s.colors.background
            }),
        );
        self.ui_controls.push_clip(round_mask(area, radius));
        self.ui_controls.push_layer(layer);
        let first = (offset / grid.width).floor() as usize * grid.rows;
        let visible = ((area.width() / grid.width).ceil() as usize + 1) * grid.rows;
        let reveal = scene.picker_motion.results.value;
        for (index, e) in picker.items.iter().enumerate().skip(first).take(visible) {
            let r = bounds(grid.cell(index, offset));
            if !r.intersects(area) {
                continue;
            }
            let size = glyph_size.min(r.height() * 0.86);
            // Scale cached glyphs inside fixed hit bounds instead of shaping
            // a different font size on every animation frame.
            if reveal < 1. {
                canvas.save();
                canvas.translate((r.center_x(), r.center_y()));
                let scale = 0.90 + 0.10 * reveal;
                canvas.scale((scale, scale));
                canvas.translate((-r.center_x(), -r.center_y()));
            }
            self.typing_label(
                canvas,
                &e.text,
                r,
                size,
                alpha(s.colors.foreground, 0.7 + 0.3 * reveal),
                1,
            );
            if reveal < 1. {
                canvas.restore();
            }
            if e.variants.len() > 1 {
                tone_marker(canvas, r, d, s.colors.muted);
            }
            nodes.push((
                SemanticNode {
                    id: 70_000 + index as u32,
                    label: e.name.clone(),
                    text: e.text.clone(),
                    state: String::new(),
                    left: r.left.max(area.left),
                    right: r.right.min(area.right),
                    top: r.top,
                    bottom: r.bottom,
                    selected: false,
                    enabled: true,
                    scrollable: limit > 0.,
                    has_long_click: e.variants.len() > 1,
                    alternatives: e.variants.clone(),
                },
                UiCommand::SelectEmoji {
                    text: e.text.clone(),
                },
            ));
            self.register_last(
                nodes,
                mask(r),
                Some(ControlId::named("query-emoji", &e.text)),
                s.colors.foreground,
            );
        }
        if picker.items.is_empty() {
            self.label(
                canvas,
                s.text(if picker.error.is_some() {
                    "Emoji search unavailable"
                } else {
                    "No matching emoji"
                }),
                area,
                14. * d * s.font_scale.min(1.3),
                s.colors.muted,
                1,
            );
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }

    fn query_words(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        converting: bool,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let strip = Rect::new(
            0.,
            f.grid_top - f.toolbar_height.min(f.search_height),
            f.width,
            f.grid_top,
        );
        canvas.draw_rect(strip, &paint(s.colors.background));
        let words: Vec<_> = scene
            .engine
            .candidates
            .iter()
            .filter(|c| converting || !ime_emoji::is_emoji(&c.text))
            .collect();
        if words.is_empty() {
            for (i, (label, icon, action)) in [
                ("ABC", None, UiCommand::ShowKeys),
                ("Keyboard tools", Some("grid_view"), UiCommand::Tools),
                ("Settings", Some("settings"), UiCommand::Settings),
            ]
            .into_iter()
            .enumerate()
            {
                let w = strip.width() / 3.;
                let r = Rect::from_xywh(i as f32 * w, strip.top, w, strip.height());
                self.control(
                    canvas,
                    s,
                    r,
                    6100 + i as u32,
                    s.text(label),
                    icon,
                    action,
                    true,
                    nodes,
                );
            }
            return;
        }
        let size = 18. * d * s.font_scale.min(1.3);
        let mut sizes = words
            .iter()
            .map(|c| {
                (
                    (self.typing_text_width(&c.text, size, s.colors.foreground) + 20. * d)
                        .clamp(48. * d, strip.width().max(48. * d)),
                    strip.height(),
                )
            })
            .collect::<Vec<_>>();
        if !converting {
            crate::scene::balance_suggestions(&mut sizes, strip.width(), false);
        }
        let cells = self.flow(
            Bounds {
                left: 0.,
                top: strip.top,
                right: f.width,
                bottom: strip.bottom,
            },
            &sizes,
            false,
            0.,
            0.,
        );
        self.candidate_limit = cells.last().map_or(0., |r| (r.right - strip.right).max(0.));
        let rtl = ime_core::is_rtl_language(scene.layout.locale.id.language.as_str());
        canvas.save();
        canvas.clip_rect(strip, None, true);
        self.ui_controls.push_clip(mask(strip));
        self.ui_controls.push_layer(if rtl {
            ScrollLayer::CandidatesRtl
        } else {
            ScrollLayer::Candidates
        });
        for (i, (cell, c)) in cells.iter().copied().zip(words).enumerate() {
            let mut r = bounds(cell).with_offset((-scene.candidate_scroll, 0.));
            if rtl {
                r = Rect::new(f.width - r.right, r.top, f.width - r.left, r.bottom);
            }
            if !r.intersects(strip) {
                continue;
            }
            if i > 0 {
                let x = if rtl { r.right } else { r.left };
                canvas.draw_rect(
                    Rect::from_xywh(
                        x,
                        strip.top + strip.height() * 0.25,
                        d,
                        strip.height() * 0.5,
                    ),
                    &paint(alpha(s.colors.muted, 0.25)),
                );
            }
            self.typing_label(canvas, &c.text, r, size, s.colors.foreground, 1);
            nodes.push((
                SemanticNode {
                    id: 80_000 + i as u32,
                    label: c.text.clone(),
                    text: c.text.clone(),
                    state: String::new(),
                    left: r.left.max(strip.left),
                    right: r.right.min(strip.right),
                    top: r.top,
                    bottom: r.bottom,
                    selected: false,
                    enabled: true,
                    scrollable: self.candidate_limit > 0.,
                    has_long_click: false,
                    alternatives: Vec::new(),
                },
                UiCommand::SelectEmojiQueryCandidate { id: c.id.clone() },
            ));
            self.register_last(
                nodes,
                mask(r),
                Some(ControlId::named("query-candidate", &c.id)),
                s.colors.foreground,
            );
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }

    pub(super) fn emoji(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let picker = &scene.emoji;
        let mut layout = crate::emoji::EmojiLayout::for_picker(f, s, picker);
        let tab_width = if picker.faces || picker.searching || !picker.query.is_empty() {
            0.
        } else {
            layout.browse_header(scene.picker_motion.categories.value, d)
        };
        if picker.faces {
            self.face_header(canvas, scene, nodes, &layout);
        } else {
            self.emoji_search_header(canvas, scene, nodes, &layout);
            if picker.searching {
                return;
            }
        }
        // This panel owns its background; no keyboard artwork can bleed through.
        canvas.draw_rect(
            Rect::new(0., f.grid_top, f.width, f.grid_top + f.grid_height),
            &paint(s.colors.background),
        );
        let body = bounds(layout.grid);
        let sections = layout.sections(picker, d);
        self.panel_limit = sections.last().map_or(0., |section| {
            (section.cells.bottom + 8. * d - body.bottom).max(0.)
        });
        canvas.save();
        canvas.clip_rect(body, None, true);
        self.ui_controls.push_clip(mask(body));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        for section in &sections {
            let heading = bounds(section.heading).with_offset((0., -scene.panel_scroll));
            if heading.intersects(body) {
                let title = if picker.faces {
                    section.category.as_str()
                } else if section.category == "RECENT" && section.start == section.end {
                    "No recent emoji yet"
                } else if section.category == "RESULTS" {
                    "Search results"
                } else {
                    crate::emoji::CATEGORIES
                        .iter()
                        .find(|(name, _, _)| *name == section.category)
                        .map_or("Emoji", |(_, label, _)| *label)
                };
                let paragraph = self.paragraph(
                    s.text(title),
                    12. * d * s.font_scale.min(1.3),
                    s.colors.muted,
                    heading.width(),
                    1,
                    false,
                );
                paragraph.paint(
                    canvas,
                    (heading.left, heading.center_y() - paragraph.height() / 2.),
                );
            }
            let area = bounds(section.cells).with_offset((0., -scene.panel_scroll));
            if !area.intersects(body) {
                continue;
            }
            // Lay out only visible rows. Building an entire category's
            // flex tree on every fling frame stalls the largest sections.
            let columns = section.columns;
            let cell_width = area.width() / columns as f32;
            let first =
                ((body.top - area.top) / layout.cell_height).floor().max(0.) as usize * columns;
            let end = ((body.bottom - area.top) / layout.cell_height)
                .ceil()
                .max(0.) as usize
                * columns;
            for i in first..end.min(section.end - section.start) {
                let index = section.start + i;
                let emoji = &picker.items[index];
                let r = Rect::from_xywh(
                    area.left + (i % columns) as f32 * cell_width,
                    area.top + (i / columns) as f32 * layout.cell_height,
                    cell_width,
                    layout.cell_height,
                );
                if picker.faces {
                    self.key_label(
                        canvas,
                        &emoji.text,
                        r,
                        layout.glyph_size,
                        s.colors.foreground,
                        d,
                        1,
                        ime_layout::chinese::KeyTypography::Standard,
                    );
                } else {
                    self.label(
                        canvas,
                        &emoji.text,
                        r,
                        layout.glyph_size,
                        s.colors.foreground,
                        1,
                    );
                }
                if emoji.variants.len() > 1 {
                    tone_marker(canvas, r, d, s.colors.muted);
                }
                nodes.push((
                    SemanticNode {
                        id: (if picker.faces { 65_000 } else { 60_000 }) + index as u32,
                        label: emoji.name.clone(),
                        text: emoji.text.clone(),
                        state: if emoji.variants.len() > 1 {
                            s.text("Skin tone variants available").into()
                        } else {
                            String::new()
                        },
                        left: r.left,
                        top: r.top.max(body.top),
                        right: r.right,
                        bottom: r.bottom.min(body.bottom),
                        selected: false,
                        enabled: true,
                        scrollable: true,
                        has_long_click: emoji.variants.len() > 1,
                        alternatives: emoji.variants.clone(),
                    },
                    if picker.faces {
                        UiCommand::SelectKaomoji {
                            text: emoji.text.clone(),
                        }
                    } else {
                        UiCommand::SelectEmoji {
                            text: emoji.text.clone(),
                        }
                    },
                ));
                self.register_last(
                    nodes,
                    mask(r),
                    Some(ControlId::named(
                        "emoji-grid",
                        &format!("{}:{}", section.category, emoji.text),
                    )),
                    s.colors.foreground,
                );
            }
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
        if self.panel_limit > 0. && scene.picker_motion.scrollbar.value > 0. {
            let height = (body.height().powi(2) / (body.height() + self.panel_limit))
                .max(12. * d)
                .min(body.height());
            let amount = (scene.panel_scroll / self.panel_limit).clamp(0., 1.);
            let thumb = Rect::from_xywh(
                body.right - 3. * d,
                body.top + (body.height() - height) * amount,
                3. * d,
                height,
            );
            canvas.draw_round_rect(
                thumb,
                1.5 * d,
                1.5 * d,
                &paint(alpha(
                    s.colors.muted,
                    scene.picker_motion.scrollbar.value * 0.65,
                )),
            );
        }
        if picker.items.is_empty() {
            self.label(
                canvas,
                s.text(if picker.error.is_some() {
                    "Emoji search unavailable"
                } else if picker.category == "RECENT" && picker.query.is_empty() {
                    "No recent emoji yet"
                } else {
                    "No matching emoji"
                }),
                body,
                14. * d * s.font_scale.min(1.3),
                s.colors.muted,
                2,
            );
        }
        if !picker.faces && picker.query.is_empty() {
            self.emoji_categories(canvas, scene, nodes, &layout, tab_width);
        }
        let footer = bounds(layout.footer);
        self.expression_footer(canvas, scene, nodes, footer);
    }

    fn emoji_categories(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        layout: &crate::emoji::EmojiLayout,
        tab_width: f32,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let categories = crate::emoji::CATEGORIES;
        let selected_index = categories
            .iter()
            .position(|(name, _, _)| *name == scene.emoji.category)
            .unwrap_or(0);
        let progress = scene.picker_motion.categories.value;
        let category_clip = bounds(layout.categories);
        let cap = Rect::new(
            category_clip.left,
            layout.search.top,
            category_clip.right,
            layout.search.bottom,
        );
        let half = cap.height() / 2.;
        canvas.draw_round_rect(cap, half, half, &paint(s.colors.cap));
        let folded = progress == 0.;
        let mut expanded = *layout;
        expanded.browse_header(1., d);
        let available = expanded.categories.right - expanded.categories.left;
        self.candidate_limit = if folded {
            0.
        } else {
            (tab_width * categories.len() as f32 - available).max(0.)
        };
        // Slide the current category with its highlight. Other icons are
        // revealed inside the pill and become interactive once stationary.
        let first = expanded.categories.left - scene.candidate_scroll;
        let selected_center = first + (selected_index as f32 + 0.5) * tab_width;
        let left = first + (category_clip.right - half - selected_center) * (1. - progress);
        canvas.save();
        canvas.clip_rrect(skia_safe::RRect::new_rect_xy(cap, half, half), None, true);
        if !folded {
            self.ui_controls.push_clip(mask(category_clip));
            self.ui_controls.push_layer(ScrollLayer::Candidates);
        }
        let radius = (tab_width / 2. - 2. * d).min(half - 3. * d);
        let center = left + (scene.picker_motion.indicator.value + 0.5) * tab_width;
        let highlight = Rect::from_xywh(
            center - radius,
            cap.center_y() - radius,
            2. * radius,
            2. * radius,
        );
        canvas.draw_circle(
            (center, category_clip.center_y()),
            radius,
            &paint(alpha(s.colors.primary, progress)),
        );
        for (index, (name, label, icon)) in categories.into_iter().enumerate() {
            let selected = index == selected_index;
            if folded && !selected {
                continue;
            }
            let r = if folded {
                category_clip
            } else {
                Rect::from_xywh(
                    left + index as f32 * tab_width,
                    category_clip.top,
                    tab_width,
                    category_clip.height(),
                )
            };
            if !r.intersects(category_clip) {
                continue;
            }
            let side = 18. * d;
            let glyph = Rect::from_xywh(
                r.center_x() - side / 2.,
                r.center_y() - side / 2.,
                side,
                side,
            );
            let opacity = if selected { 1. } else { progress };
            self.icon(canvas, icon, glyph, alpha(s.colors.muted, opacity));
            // Follow the moving highlight so even a partially covered icon
            // keeps its contrast when skipping across several categories.
            if !folded && glyph.intersects(highlight) {
                canvas.save();
                canvas.clip_rrect(skia_safe::RRect::new_oval(highlight), None, true);
                self.icon(
                    canvas,
                    icon,
                    glyph,
                    alpha(s.colors.on_primary, progress * opacity),
                );
                canvas.restore();
            }
            if !folded && progress < 0.99 {
                continue;
            }
            let (id, title, state, action) = if folded {
                (
                    6003,
                    "Emoji categories",
                    s.text(label),
                    UiCommand::SetEmojiCategories { expanded: true },
                )
            } else {
                (
                    6200 + index as u32,
                    label,
                    "",
                    UiCommand::EmojiCategory { name: name.into() },
                )
            };
            nodes.push((
                SemanticNode {
                    id,
                    label: s.text(title).into(),
                    text: String::new(),
                    state: state.into(),
                    left: r.left.max(category_clip.left),
                    right: r.right.min(category_clip.right),
                    top: r.top,
                    bottom: r.bottom,
                    selected: !folded && selected,
                    scrollable: !folded,
                    enabled: true,
                    has_long_click: false,
                    alternatives: Vec::new(),
                },
                action,
            ));
            let shape = if folded {
                round_mask(cap, half)
            } else {
                UiShape::Circle {
                    center: (r.center_x(), r.center_y()),
                    radius,
                }
            };
            self.override_last(nodes, shape, mask(r), s.colors.foreground);
        }
        if !folded {
            self.ui_controls.pop_layer();
            self.ui_controls.pop_clip();
        }
        canvas.restore();
    }
    fn face_header(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        layout: &crate::emoji::EmojiLayout,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let tabs = layout.face_tabs(s);
        let area = bounds(layout.categories);
        let track = Rect::from_xywh(
            area.left - 3. * d,
            area.center_y() - 18. * d,
            area.width() + 6. * d,
            36. * d,
        );
        canvas.draw_round_rect(track, 18. * d, 18. * d, &paint(s.colors.cap));
        self.candidate_limit = (tabs.last().unwrap().right - area.right).max(0.);
        let x = scene.candidate_scroll;
        canvas.save();
        canvas.clip_rect(area, None, true);
        self.ui_controls.push_clip(mask(area));
        self.ui_controls.push_layer(ScrollLayer::Candidates);
        let index = scene
            .picker_motion
            .indicator
            .value
            .clamp(0., (tabs.len() - 1) as f32);
        let a = tabs[index.floor() as usize];
        let b = tabs[index.ceil() as usize];
        let blend = |from: f32, to: f32| from + (to - from) * index.fract() - x;
        let pill = |left: f32, right: f32| {
            Rect::new(
                left,
                area.center_y() - 15. * d,
                right,
                area.center_y() + 15. * d,
            )
        };
        canvas.draw_round_rect(
            pill(blend(a.left, b.left), blend(a.right, b.right)),
            15. * d,
            15. * d,
            &paint(s.colors.primary_container),
        );
        for (i, tab) in tabs.into_iter().enumerate() {
            let r = bounds(tab).with_offset((-x, 0.));
            if !r.intersects(area) {
                continue;
            }
            let title = ime_emoji::faces::groups()[i].title;
            let label = s.text(title);
            let selected = scene.emoji.category == title;
            let color = if selected {
                s.colors.foreground
            } else {
                s.colors.muted
            };
            let size = 16. * d * s.font_scale.clamp(0.9, 1.4);
            let text_width = self
                .paragraph(label, size, color, 8192., 1, false)
                .max_intrinsic_width();
            let fit = ((r.width() - 8. * d).max(1.) / text_width.max(1.)).min(1.);
            self.label(canvas, label, r, size * fit, color, 1);
            nodes.push((
                SemanticNode {
                    id: 6400 + i as u32,
                    label: label.into(),
                    text: label.into(),
                    state: String::new(),
                    left: r.left.max(area.left),
                    right: r.right.min(area.right),
                    top: r.top,
                    bottom: r.bottom,
                    selected,
                    enabled: true,
                    scrollable: true,
                    has_long_click: false,
                    alternatives: Vec::new(),
                },
                UiCommand::EmojiCategory { name: title.into() },
            ));
            self.override_last(
                nodes,
                round_mask(pill(r.left, r.right), 15. * d),
                mask(r),
                s.colors.foreground,
            );
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }

    fn expression_footer(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        footer: Rect,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let edge = (64. * d).min(footer.width() / 5.);
        let step = ((footer.width() - 2. * edge) / 3.).min(68. * d);
        let slot = |i: f32| {
            Rect::from_xywh(
                footer.center_x() + (i - 1.5) * step,
                footer.top,
                step,
                footer.height(),
            )
        };
        let cap = |i: f32| {
            Rect::from_xywh(
                slot(i).left + 3. * d,
                footer.top + 3. * d,
                (step - 6. * d).max(1.),
                38. * d,
            )
        };
        let selected = scene.picker_motion.tab.value.clamp(0., 1.) * 2.;
        for i in [0., 1., 2.] {
            let radius = (19. - 5. * (selected - i).abs().min(1.)) * d;
            canvas.draw_round_rect(cap(i), radius, radius, &paint(s.colors.cap));
        }
        canvas.draw_round_rect(
            cap(selected),
            19. * d,
            19. * d,
            &paint(s.colors.primary_container),
        );
        for (i, label, icon, command, enabled) in [
            (
                0,
                "Emoji",
                Some("sentiment_satisfied"),
                UiCommand::BrowseEmoji,
                true,
            ),
            (
                1,
                "Stickers",
                Some("sticker"),
                UiCommand::Media,
                scene.content.images_supported,
            ),
            (2, ":-)", None, UiCommand::BrowseKaomoji, true),
        ] {
            let r = slot(i as f32);
            self.control(
                canvas,
                s,
                r,
                6302 + i,
                s.text(label),
                icon,
                command,
                enabled,
                nodes,
            );
            let (node, _) = nodes.last_mut().unwrap();
            if i == 2 {
                node.label = s.text("Kaomoji").into();
                node.text.clear();
            }
            node.selected = if scene.emoji.faces { i == 2 } else { i == 0 };
            self.override_last(
                nodes,
                round_mask(cap(i as f32), 19. * d),
                mask(r),
                s.colors.foreground,
            );
        }
        for (id, left, label, icon, command) in [
            (6300, 0., "ABC", None, UiCommand::ShowKeys),
            (
                6301,
                footer.right - edge,
                "Delete",
                Some("backspace"),
                UiCommand::Delete,
            ),
        ] {
            let r = Rect::from_xywh(left, footer.top, edge, footer.height());
            self.control(canvas, s, r, id, s.text(label), icon, command, true, nodes);
            if id == 6300 && !scene.emoji.faces && scene.emoji.query.is_empty() {
                nodes.last_mut().unwrap().0.label = s.text("Back to keyboard").into();
            }
            self.override_last(nodes, round_mask(r, 19. * d), mask(r), s.colors.foreground);
        }
    }
}
