use super::*;

impl Painter {
    pub(super) fn media(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        now: u64,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let library = s.mode == SurfaceMode::MediaLibrary;
        let header = self.header(
            canvas,
            scene,
            if library {
                s.text("Sticker library")
            } else {
                s.text("Stickers")
            },
            nodes,
        );
        if library {
            if let Some((back, _)) = nodes.last_mut() {
                back.label = s.text("Back").into();
            }
        }
        self.control(
            canvas,
            s,
            Rect::from_xywh(f.width - 48. * d, header.top, 48. * d, header.height()),
            7000,
            if library {
                s.text("Import stickers")
            } else {
                s.text("Manage stickers")
            },
            Some(if library { "add" } else { "settings" }),
            UiCommand::ImportImages,
            true,
            nodes,
        );
        let grid = crate::media::media_grid(f, d, library, !scene.content.media_message.is_empty());
        let body = bounds(grid.area);
        if library {
            self.label(
                canvas,
                s.text("sticker_count"),
                Rect::new(
                    grid.area.left,
                    f.grid_top,
                    grid.area.right,
                    f.grid_top + 36. * d,
                ),
                14. * d * s.font_scale,
                s.colors.muted,
                1,
            );
        }
        if !scene.content.media_message.is_empty() {
            let top = f.grid_top + if library { 36. * d } else { 0. };
            self.label(
                canvas,
                &scene.content.media_message,
                Rect::new(16. * d, top, f.width - 16. * d, top + 48. * d),
                14. * d * s.font_scale,
                s.colors.foreground,
                2,
            );
        }
        let cells = self.flow(
            grid.area,
            &vec![(grid.card_width, grid.card_height); scene.content.images.len()],
            true,
            grid.gap,
            0.,
        );
        self.panel_limit = cells
            .last()
            .map_or(0., |r| (r.bottom - body.bottom).max(0.));
        canvas.save();
        canvas.clip_rect(body, None, true);
        self.ui_controls.push_clip(mask(body));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        for (index, (image, cell)) in scene
            .content
            .images
            .iter()
            .zip(cells.iter().copied())
            .enumerate()
        {
            let r = bounds(cell).with_offset((0., -scene.panel_scroll));
            if !r.intersects(body) {
                continue;
            }
            canvas.draw_round_rect(r, 12. * d, 12. * d, &paint(s.colors.cap));
            let preview = Rect::new(r.left, r.top, r.right, r.bottom - grid.footer);
            let (thumbnail, animated) = self.assets.image(
                &image.path,
                preview.width().ceil().clamp(1., 512.) as u32,
                now,
            );
            self.media_animating |= animated;
            if let Some(thumbnail) = thumbnail {
                let target = crate::media::fit_media_image(
                    Bounds {
                        left: preview.left,
                        top: preview.top,
                        right: preview.right,
                        bottom: preview.bottom,
                    },
                    thumbnail.width() as u32,
                    thumbnail.height() as u32,
                    8. * d,
                );
                canvas.draw_image_rect(&thumbnail, None, bounds(target), &paint(0xffffffff));
            } else {
                self.icon(
                    canvas,
                    "sticker",
                    Rect::from_xywh(
                        preview.center_x() - 12. * d,
                        preview.center_y() - 12. * d,
                        24. * d,
                        24. * d,
                    ),
                    s.colors.muted,
                );
            }
            if library {
                let footer = Rect::new(r.left, preview.bottom, r.right, r.bottom);
                self.label(
                    canvas,
                    &format!("#{}", index + 1),
                    Rect::new(
                        footer.left,
                        footer.top,
                        footer.right - 48. * d,
                        footer.bottom,
                    ),
                    14. * d * s.font_scale,
                    s.colors.muted,
                    1,
                );
                let remove = Rect::from_xywh(footer.right - 48. * d, footer.top, 48. * d, 48. * d);
                if remove.intersects(body) {
                    self.control(
                        canvas,
                        s,
                        remove,
                        200000 + index as u32,
                        &s.format_text("Remove sticker %1$s", &(index + 1).to_string()),
                        Some("delete"),
                        UiCommand::RemoveImage {
                            id: image.id.clone(),
                        },
                        true,
                        nodes,
                    );
                    if let Some((node, _)) = nodes.last_mut() {
                        node.top = node.top.max(body.top);
                        node.bottom = node.bottom.min(body.bottom);
                        node.scrollable = true;
                    }
                }
            } else {
                nodes.push((
                    SemanticNode {
                        id: 7100 + index as u32,
                        label: s.format_text("Sticker %1$s", &(index + 1).to_string()),
                        text: String::new(),
                        state: s.text("Long press to remove").into(),
                        left: r.left,
                        top: r.top.max(body.top),
                        right: r.right,
                        bottom: r.bottom.min(body.bottom),
                        selected: false,
                        enabled: scene.content.images_supported,
                        scrollable: true,
                        has_long_click: true,
                        alternatives: vec![s.text("Remove sticker").into()],
                    },
                    UiCommand::SendImage {
                        id: image.id.clone(),
                    },
                ));
                self.register_last(
                    nodes,
                    round_mask(r, 12. * d),
                    Some(ControlId::named("image-send", &image.id)),
                    s.colors.foreground,
                );
            }
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
        if scene.content.images.is_empty() {
            self.label(
                canvas,
                s.text("Add your stickers"),
                Rect::new(
                    16. * d,
                    body.center_y() - 56. * d,
                    f.width - 16. * d,
                    body.center_y() - 16. * d,
                ),
                22. * d * s.font_scale,
                s.colors.foreground,
                1,
            );
            self.label(
                canvas,
                s.text("Import images from your device"),
                Rect::new(
                    24. * d,
                    body.center_y() - 12. * d,
                    f.width - 24. * d,
                    body.center_y() + 28. * d,
                ),
                16. * d * s.font_scale,
                s.colors.muted,
                2,
            );
            let width = (184. * d).min(f.width - 32. * d);
            let top = (body.center_y() + 40. * d).min(body.bottom - 56. * d);
            let button = Rect::from_xywh((f.width - width) / 2., top, width, 48. * d);
            canvas.draw_round_rect(button, 24. * d, 24. * d, &paint(s.colors.primary_container));
            self.control(
                canvas,
                s,
                button,
                7001,
                s.text("Import images"),
                None,
                UiCommand::ImportImages,
                true,
                nodes,
            );
            self.register_last(
                nodes,
                round_mask(button, 24. * d),
                None,
                s.colors.on_primary_container,
            );
        }
    }
}
