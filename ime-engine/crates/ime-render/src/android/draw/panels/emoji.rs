use super::*;

impl Painter {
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
        let layout = crate::emoji::EmojiLayout::new(f, d, s.font_scale);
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
        let back_cap = Rect::from_xywh(
            back.center_x() - 17. * d,
            back.center_y() - 17. * d,
            34. * d,
            34. * d,
        );
        canvas.draw_round_rect(back_cap, 17. * d, 17. * d, &paint(s.colors.cap));
        self.override_last(
            nodes,
            round_mask(back_cap, 17. * d),
            mask(back),
            s.colors.foreground,
        );
        // Paint the icon after its circular container.
        self.icon(
            canvas,
            "arrow_back",
            Rect::from_xywh(
                back.center_x() - 12. * d,
                back.center_y() - 12. * d,
                24. * d,
                24. * d,
            ),
            s.colors.foreground,
        );
        canvas.draw_round_rect(
            search,
            search.height() / 2.,
            search.height() / 2.,
            &paint(s.colors.cap),
        );
        let icon = Rect::from_xywh(
            search.left + 12. * d,
            search.center_y() - 10. * d,
            20. * d,
            20. * d,
        );
        self.icon(canvas, "search", icon, s.colors.muted);
        let search_end = if full_search {
            bounds(layout.clear).left
        } else {
            search.right
        };
        let text_rect = Rect::new(
            search.left + 40. * d,
            search.top,
            search_end - 8. * d,
            search.bottom,
        );
        let role = if picker.query.is_empty() {
            TextRole::Ui
        } else {
            TextRole::Typing
        };
        let label = if picker.query.is_empty() {
            s.text(if picker.searching {
                "Search emoji"
            } else {
                "Search"
            })
        } else {
            &picker.query
        };
        let size = 16. * d * s.font_scale.min(1.3);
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
            let paragraph = self.paragraph_for_role(
                label,
                size,
                s.colors.foreground,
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
                id: 6000,
                label: s.text("Search emoji").into(),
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
            UiCommand::SearchEmoji,
        ));
        if !self.ui_controls.is_reused() {
            let id = ControlId::command(6000, &UiCommand::SearchEmoji);
            self.ui_controls.register_with_hit(
                6000,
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
            let strip = Rect::from_xywh(0., f.search_top, f.width, f.search_height);
            canvas.draw_rect(strip, &paint(s.colors.background));
            // Latin composition is ordinary search text, not a conversion menu.
            let converting = matches!(s.language.as_str(), "JAPANESE" | "CHINESE" | "KOREAN")
                && !scene.engine.composition.text.is_empty()
                && !scene.engine.candidates.is_empty();
            let count = if converting {
                scene.engine.candidates.len()
            } else {
                picker.items.len()
            };
            let sizes = if converting {
                scene
                    .engine
                    .candidates
                    .iter()
                    .map(|c| {
                        (
                            (self.typing_text_width(
                                &c.text,
                                18. * d * s.font_scale,
                                s.colors.foreground,
                            ) + 20. * d)
                                .max(48. * d),
                            strip.height(),
                        )
                    })
                    .collect::<Vec<_>>()
            } else {
                vec![(layout.cell_width, strip.height()); count]
            };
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
            canvas.save();
            canvas.clip_rect(strip, None, true);
            self.ui_controls.push_clip(mask(strip));
            self.ui_controls.push_layer(ScrollLayer::Candidates);
            for (index, cell) in cells.iter().enumerate() {
                let r = bounds(*cell).with_offset((-scene.candidate_scroll, 0.));
                if !r.intersects(strip) {
                    continue;
                }
                let (label, text, command) = if converting {
                    let c = &scene.engine.candidates[index];
                    (
                        c.text.as_str(),
                        c.text.as_str(),
                        UiCommand::NativeAction {
                            action: Action::SelectCandidate { id: c.id.clone() },
                        },
                    )
                } else {
                    let e = &picker.items[index];
                    (
                        e.name.as_str(),
                        e.text.as_str(),
                        UiCommand::SelectEmoji {
                            text: e.text.clone(),
                        },
                    )
                };
                self.typing_label(
                    canvas,
                    text,
                    r,
                    if converting {
                        18. * d * s.font_scale.min(1.3)
                    } else {
                        layout.glyph_size
                    },
                    s.colors.foreground,
                    1,
                );
                let mut clipped = r;
                clipped.intersect(strip);
                let variants = if converting {
                    Vec::new()
                } else {
                    picker.items[index].variants.clone()
                };
                nodes.push((
                    SemanticNode {
                        id: 70_000 + index as u32,
                        label: label.into(),
                        text: text.into(),
                        state: String::new(),
                        left: clipped.left,
                        top: clipped.top,
                        right: clipped.right,
                        bottom: clipped.bottom,
                        selected: false,
                        enabled: true,
                        scrollable: true,
                        has_long_click: variants.len() > 1,
                        alternatives: variants,
                    },
                    command,
                ));
                let key = if converting {
                    ControlId::named("query-candidate", &scene.engine.candidates[index].id)
                } else {
                    ControlId::named("query-emoji", text)
                };
                self.register_last(nodes, mask(r), Some(key), s.colors.foreground);
            }
            if count == 0 {
                self.label(
                    canvas,
                    s.text(if picker.error.is_some() {
                        "Emoji search unavailable"
                    } else {
                        "No matching emoji"
                    }),
                    strip,
                    14. * d * s.font_scale.min(1.3),
                    s.colors.muted,
                    1,
                );
            }
            self.ui_controls.pop_layer();
            self.ui_controls.pop_clip();
            canvas.restore();
            return;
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
                let title = if section.category == "RESULTS" {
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
            let cells = self.flow(
                section.cells,
                &vec![(layout.cell_width, layout.cell_height); section.end - section.start],
                true,
                0.,
                0.,
            );
            for (index, (emoji, cell)) in picker.items[section.start..section.end]
                .iter()
                .zip(cells.iter().copied())
                .enumerate()
            {
                let index = section.start + index;
                let r = bounds(cell).with_offset((0., -scene.panel_scroll));
                if !r.intersects(body) {
                    continue;
                }
                self.label(
                    canvas,
                    &emoji.text,
                    r,
                    layout.glyph_size,
                    s.colors.foreground,
                    1,
                );
                if emoji.variants.len() > 1 {
                    let x = r.right - 5. * d;
                    let y = r.bottom - 5. * d;
                    let mut marker = skia_safe::PathBuilder::new();
                    marker.move_to((x - 4. * d, y));
                    marker.line_to((x, y - 4. * d));
                    marker.line_to((x, y));
                    marker.close();
                    canvas.draw_path(&marker.detach(), &paint(s.colors.muted));
                }
                nodes.push((
                    SemanticNode {
                        id: 60_000 + index as u32,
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
                    UiCommand::SelectEmoji {
                        text: emoji.text.clone(),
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
        if picker.query.is_empty() {
            let categories = crate::emoji::CATEGORIES;
            let category_clip = bounds(layout.categories);
            let positions = self.flow(
                layout.categories,
                &vec![(36. * d, header.height()); categories.len()],
                false,
                0.,
                0.,
            );
            self.candidate_limit = positions
                .last()
                .map_or(0., |r| (r.right - category_clip.right).max(0.));
            canvas.save();
            canvas.clip_rect(category_clip, None, true);
            self.ui_controls.push_clip(mask(category_clip));
            self.ui_controls.push_layer(ScrollLayer::Candidates);
            for (index, (name, label, icon)) in categories.into_iter().enumerate() {
                let r = bounds(positions[index]).with_offset((-scene.candidate_scroll, 0.));
                if !r.intersects(category_clip) {
                    continue;
                }
                let selected = picker.query.is_empty() && picker.category == name;
                let pill = Rect::from_xywh(
                    r.center_x() - 17. * d,
                    r.center_y() - 17. * d,
                    34. * d,
                    34. * d,
                );
                if selected {
                    canvas.draw_round_rect(
                        pill,
                        17. * d,
                        17. * d,
                        &paint(s.colors.primary_container),
                    );
                }
                self.control(
                    canvas,
                    s,
                    r,
                    6200 + index as u32,
                    s.text(label),
                    Some(icon),
                    UiCommand::EmojiCategory { name: name.into() },
                    true,
                    nodes,
                );
                if let Some((node, _)) = nodes.last_mut() {
                    node.selected = selected;
                    node.scrollable = true;
                    node.left = r.left.max(category_clip.left);
                    node.right = r.right.min(category_clip.right);
                }
                if !self.ui_controls.is_reused() {
                    let id = ControlId::named("emoji-category", name);
                    self.ui_controls.register_with_hit(
                        6200 + index as u32,
                        id,
                        round_mask(pill, 17. * d),
                        mask(r),
                        true,
                    );
                    self.ui_controls.set_ink(id, s.colors.foreground);
                }
            }
            self.ui_controls.pop_layer();
            self.ui_controls.pop_clip();
            canvas.restore();
        }
        let footer = bounds(layout.footer);
        let button = Rect::from_xywh(68. * d, footer.top + 3. * d, 60. * d, 38. * d);
        self.control(
            canvas,
            s,
            Rect::from_xywh(0., footer.top, 64. * d, footer.height()),
            6300,
            "ABC",
            None,
            UiCommand::ShowKeys,
            true,
            nodes,
        );
        self.override_last(
            nodes,
            round_mask(
                Rect::from_xywh(4. * d, footer.top + 3. * d, 56. * d, 38. * d),
                19. * d,
            ),
            mask(Rect::from_xywh(0., footer.top, 64. * d, footer.height())),
            s.colors.foreground,
        );
        canvas.draw_round_rect(button, 19. * d, 19. * d, &paint(s.colors.primary_container));
        self.control(
            canvas,
            s,
            button,
            6302,
            s.text("Emoji"),
            Some("sentiment_satisfied"),
            UiCommand::BrowseEmoji,
            true,
            nodes,
        );
        if let Some((node, _)) = nodes.last_mut() {
            node.selected = true;
        }
        self.register_last(
            nodes,
            round_mask(button, 19. * d),
            None,
            s.colors.foreground,
        );
        let sticker = Rect::from_xywh(136. * d, footer.top + 3. * d, 60. * d, 38. * d);
        canvas.draw_round_rect(sticker, 12. * d, 12. * d, &paint(s.colors.cap));
        self.control(
            canvas,
            s,
            sticker,
            6303,
            s.text("Stickers"),
            Some("sticker"),
            UiCommand::Media,
            scene.content.images_supported,
            nodes,
        );
        self.register_last(
            nodes,
            round_mask(sticker, 12. * d),
            None,
            s.colors.foreground,
        );
        let delete = Rect::from_xywh(f.width - 64. * d, footer.top, 64. * d, footer.height());
        self.control(
            canvas,
            s,
            delete,
            6301,
            s.text("Delete"),
            Some("backspace"),
            UiCommand::Delete,
            true,
            nodes,
        );
        self.override_last(
            nodes,
            round_mask(
                Rect::from_xywh(
                    delete.center_x() - 22. * d,
                    delete.top + 3. * d,
                    44. * d,
                    38. * d,
                ),
                12. * d,
            ),
            mask(delete),
            s.colors.foreground,
        );
    }
}
