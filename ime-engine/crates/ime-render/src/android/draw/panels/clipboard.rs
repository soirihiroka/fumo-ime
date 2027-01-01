use super::*;

impl Painter {
    pub(super) fn clipboard(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let header = self.header(canvas, scene, s.text("Clipboard"), nodes);
        self.control(
            canvas,
            s,
            Rect::from_xywh(f.width - 96. * d, header.top, 48. * d, header.height()),
            4001,
            if scene.content.clipboard_enabled {
                s.text("Turn clipboard off")
            } else {
                s.text("Turn clipboard on")
            },
            Some("content_paste"),
            UiCommand::ToggleClipboard,
            !scene.content.private_mode,
            nodes,
        );
        self.control(
            canvas,
            s,
            Rect::from_xywh(f.width - 48. * d, header.top, 48. * d, header.height()),
            4002,
            s.text("Add clip"),
            Some("add"),
            UiCommand::EditClipboard { id: None },
            scene.content.clipboard_enabled && !scene.content.private_mode,
            nodes,
        );
        if !scene.selected_clipboard.is_empty() {
            nodes.clear();
            self.ui_controls.clear();
            canvas.draw_rect(header, &paint(s.colors.background));
            let ids = scene.selected_clipboard.clone();
            let all_pinned = scene
                .content
                .clipboard
                .iter()
                .filter(|c| ids.contains(&c.id))
                .all(|c| c.pinned);
            let cells = self.flow(
                Bounds {
                    left: 0.,
                    top: header.top,
                    right: f.width,
                    bottom: header.bottom,
                },
                &[(f.width / 5., header.height()); 5],
                false,
                0.,
                0.,
            );
            let commands = [
                (s.text("Cancel"), UiCommand::ClearClipboardSelection, true),
                (
                    if all_pinned {
                        s.text("Unpin")
                    } else {
                        s.text("Pin")
                    },
                    UiCommand::PinClipboard {
                        ids: ids.clone(),
                        pinned: !all_pinned,
                    },
                    true,
                ),
                (
                    s.text("Edit"),
                    UiCommand::EditClipboard {
                        id: ids.first().cloned(),
                    },
                    ids.len() == 1,
                ),
                (s.text("Delete"), UiCommand::RemoveClipboard { ids }, true),
                (s.text("Clear all"), UiCommand::ClearClipboard, true),
            ];
            for (index, (label, command, enabled)) in commands.into_iter().enumerate() {
                self.control(
                    canvas,
                    s,
                    bounds(cells[index]),
                    4050 + index as u32,
                    label,
                    None,
                    command,
                    enabled,
                    nodes,
                );
            }
        } else {
            self.control(
                canvas,
                s,
                Rect::from_xywh(f.width - 144. * d, header.top, 48. * d, header.height()),
                4003,
                s.text("Clear clipboard"),
                Some("delete"),
                UiCommand::ClearClipboard,
                !scene.content.clipboard.is_empty() && !scene.content.private_mode,
                nodes,
            );
        }
        let body = Rect::new(0., f.grid_top, f.width, f.grid_top + f.grid_height);
        if scene.content.private_mode || !scene.content.clipboard_enabled {
            self.label(
                canvas,
                if scene.content.private_mode {
                    s.text("Clipboard is unavailable in private fields")
                } else {
                    s.text("Clipboard is off")
                },
                body,
                20. * d * s.font_scale,
                s.colors.foreground,
                2,
            );
            return;
        }
        let width = (f.width - 20. * d) / 2.;
        let sizes = vec![(width, 116. * d); scene.content.clipboard.len()];
        let cells = self.flow(
            Bounds {
                left: 0.,
                top: body.top,
                right: body.right,
                bottom: body.bottom,
            },
            &sizes,
            true,
            8. * d,
            6. * d,
        );
        self.panel_limit = cells
            .last()
            .map_or(0., |r| (r.bottom - body.bottom).max(0.));
        canvas.save();
        canvas.clip_rect(body, None, true);
        self.ui_controls.push_clip(mask(body));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        for (index, (entry, cell)) in scene
            .content
            .clipboard
            .iter()
            .zip(cells.iter().copied())
            .enumerate()
        {
            let r = bounds(cell).with_offset((0., -scene.panel_scroll));
            if !r.intersects(body) {
                continue;
            }
            let selected = scene.selected_clipboard.contains(&entry.id);
            canvas.draw_round_rect(
                r,
                8. * d,
                8. * d,
                &paint(if selected {
                    s.colors.primary_container
                } else {
                    s.colors.cap
                }),
            );
            let text_area = Rect::new(
                r.left + 14. * d,
                r.top + 12. * d,
                r.right - 14. * d,
                r.bottom - 12. * d,
            );
            self.typing_label(
                canvas,
                &entry.text,
                text_area,
                16. * d * s.font_scale,
                if selected {
                    s.colors.on_primary_container
                } else {
                    s.colors.foreground
                },
                5,
            );
            let mut node = SemanticNode {
                id: 4100 + index as u32,
                label: s.format_text("Clipboard clip %1$s", &entry.text),
                text: entry.text.clone(),
                state: if entry.pinned {
                    s.text("Pinned").into()
                } else {
                    String::new()
                },
                left: r.left,
                top: r.top.max(body.top),
                right: r.right,
                bottom: r.bottom.min(body.bottom),
                selected,
                enabled: true,
                scrollable: true,
                has_long_click: true,
                alternatives: vec![s.text("Pin, edit or delete").into()],
            };
            if node.bottom < node.top {
                node.bottom = node.top;
            }
            nodes.push((
                node,
                UiCommand::PasteClipboard {
                    text: entry.text.clone(),
                },
            ));
            self.register_last(
                nodes,
                round_mask(r, 8. * d),
                Some(ControlId::named("clipboard-entry", &entry.id)),
                if selected {
                    s.colors.on_primary_container
                } else {
                    s.colors.foreground
                },
            );
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }
}
