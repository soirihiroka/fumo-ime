use super::*;

impl Painter {
    pub(super) fn context_popup(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        if let Some(id) = &scene.candidate_menu {
            let r = Rect::from_xywh(24. * d, f.grid_top, f.width - 48. * d, 56. * d);
            canvas.draw_round_rect(r, 12. * d, 12. * d, &paint(s.colors.cap));
            self.ui_controls.push_clip(round_mask(r, 12. * d));
            self.control(
                canvas,
                s,
                Rect::new(r.left, r.top, r.right - 48. * d, r.bottom),
                8000,
                s.text("Reset learned suggestion"),
                None,
                UiCommand::ResetCandidate { id: id.clone() },
                true,
                nodes,
            );
            self.control(
                canvas,
                s,
                Rect::from_xywh(r.right - 48. * d, r.top, 48. * d, r.height()),
                8001,
                s.text("Close suggestion options"),
                Some("close"),
                UiCommand::ClosePopup,
                true,
                nodes,
            );
            self.ui_controls.pop_clip();
        }
        if let Some(emoji) = &scene.emoji_variants {
            let viewport = Bounds {
                left: 0.,
                top: f.toolbar_top,
                right: f.width,
                bottom: f.grid_top + f.grid_height,
            };
            let anchor = scene.emoji_variant_anchor.unwrap_or(Bounds {
                left: 0.,
                top: f.grid_top,
                right: 44. * d,
                bottom: f.grid_top + 48. * d,
            });
            let layout = crate::emoji::ToneLayout::new(viewport, anchor, emoji.variants.len(), d);
            let r = bounds(layout.body);
            // Expand from the held cell. Use the same transform for input.
            let t = scene.picker_motion.tones.value;
            let scale = 0.84 + 0.16 * t;
            let pivot = (
                (anchor.left + anchor.right) * 0.5,
                (anchor.top + anchor.bottom) * 0.5,
            );
            let offset = (pivot.0 * (1. - scale), pivot.1 * (1. - scale));
            canvas.save();
            canvas.translate(offset);
            canvas.scale((scale, scale));
            self.ui_controls.push_transform(UiTransform {
                translate_x: offset.0,
                translate_y: offset.1,
                scale_x: scale,
                scale_y: scale,
            });
            canvas.draw_round_rect(r, 24. * d, 24. * d, &paint(s.colors.cap));
            self.ui_controls.push_clip(round_mask(r, 24. * d));
            let close = bounds(layout.close);
            self.control(
                canvas,
                s,
                close,
                8199,
                s.text("Close emoji variants"),
                Some("close"),
                UiCommand::ClosePopup,
                true,
                nodes,
            );
            self.override_last(
                nodes,
                UiShape::Circle {
                    center: (close.center_x(), close.center_y()),
                    radius: 16. * d,
                },
                mask(close),
                s.colors.foreground,
            );
            for (index, (variant, cell)) in emoji
                .variants
                .iter()
                .zip(layout.cells.iter().copied())
                .enumerate()
            {
                let r = bounds(cell);
                let hovered = scene.picker_motion.hover == Some(index);
                if hovered {
                    canvas.draw_round_rect(r, 14. * d, 14. * d, &paint(s.colors.primary_container));
                }
                self.label(
                    canvas,
                    variant,
                    r,
                    if hovered { 32. } else { 28. } * d,
                    s.colors.foreground,
                    1,
                );
                nodes.push((
                    SemanticNode {
                        id: 8100 + index as u32,
                        label: variant.clone(),
                        text: variant.clone(),
                        state: String::new(),
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom,
                        selected: false,
                        enabled: true,
                        scrollable: false,
                        has_long_click: false,
                        alternatives: Vec::new(),
                    },
                    UiCommand::SelectEmoji {
                        text: variant.clone(),
                    },
                ));
                self.register_last(
                    nodes,
                    mask(r),
                    Some(ControlId::named("emoji-variant", variant)),
                    s.colors.foreground,
                );
            }
            self.ui_controls.pop_transform();
            canvas.restore();
            self.ui_controls.pop_clip();
        }
    }
}
