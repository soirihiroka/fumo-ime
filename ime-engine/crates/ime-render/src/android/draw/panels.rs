mod clipboard;
mod emoji;
mod languages;
mod media;
mod popup;

use super::*;
use crate::ui::{ControlId, ScrollLayer, UiShape, UiTransform};
fn mask(r: Rect) -> UiShape {
    UiShape::Rect(Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}
fn round_mask(r: Rect, radius: f32) -> UiShape {
    UiShape::RRect {
        bounds: Bounds {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        },
        radius_x: radius,
        radius_y: radius,
    }
}

impl Painter {
    fn candidate_width(&mut self, text: &str, correction: bool, style: &SurfaceStyle) -> f32 {
        let role = if correction {
            TextRole::Correction
        } else {
            TextRole::Typing
        };
        self.paragraph_for_role(
            text,
            18. * style.density * style.font_scale,
            style.colors.foreground,
            8192.,
            1,
            false,
            role,
        )
        .max_intrinsic_width()
        .ceil()
    }

    fn candidate_label(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        text: &str,
        rect: Rect,
        correction: bool,
    ) {
        let style = &scene.config.style;
        let role = if correction {
            TextRole::Correction
        } else {
            TextRole::Typing
        };
        // Reserve the full bold width from frame one. Only the glyphs
        // animate, so adjacent targets never slide under a moving finger.
        let reveal = correction && scene.correction_reveal < 1.;
        if reveal {
            let scale = 0.94 + 0.06 * scene.correction_reveal;
            canvas.save();
            canvas.translate(rect.center());
            canvas.scale((scale, scale));
            canvas.translate((-rect.center_x(), -rect.center_y()));
        }
        self.label_for_role(
            canvas,
            text,
            rect,
            18. * style.density * style.font_scale,
            style.colors.foreground,
            1,
            role,
        );
        if reveal {
            canvas.restore();
        }
    }

    pub(super) fn one_handed_controls(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        for (id, area, side, label) in
            crate::scene::one_handed_controls(scene.frame, s.one_handed, s.density)
        {
            let r = bounds(area);
            canvas.draw_round_rect(
                r,
                r.width() / 2.,
                r.width() / 2.,
                &paint(s.colors.functional),
            );
            self.control(
                canvas,
                s,
                r,
                id,
                s.text(label),
                Some(if side == OneHanded::Off {
                    "crop_free"
                } else if side == OneHanded::Left {
                    "arrow_left"
                } else {
                    "arrow_right"
                }),
                UiCommand::OneHanded { side },
                true,
                nodes,
            );
            self.register_last(
                nodes,
                round_mask(r, r.width() / 2.),
                None,
                s.colors.functional_foreground,
            );
        }
    }
    fn register_last(
        &mut self,
        nodes: &[(SemanticNode, UiCommand)],
        shape: UiShape,
        key: Option<ControlId>,
        color: u32,
    ) {
        if self.ui_controls.is_reused() {
            return;
        }
        if let Some((node, command)) = nodes.last() {
            let id = key.unwrap_or_else(|| ControlId::command(node.id, command));
            self.ui_controls
                .register_keyed(node.id, id, shape, node.enabled);
            self.ui_controls.set_ink(id, color);
        }
    }
    fn override_last(
        &mut self,
        nodes: &[(SemanticNode, UiCommand)],
        shape: UiShape,
        hit: UiShape,
        color: u32,
    ) {
        if self.ui_controls.is_reused() {
            return;
        }
        if let Some((node, command)) = nodes.last() {
            let id = ControlId::command(node.id, command);
            self.ui_controls
                .register_with_hit(node.id, id, shape, hit, node.enabled);
            self.ui_controls.set_ink(id, color);
        }
    }
    fn control(
        &mut self,
        canvas: &Canvas,
        s: &SurfaceStyle,
        r: Rect,
        id: u32,
        label: &str,
        icon: Option<&str>,
        command: UiCommand,
        enabled: bool,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        self.control_for_role(
            canvas,
            s,
            r,
            id,
            label,
            icon,
            command,
            enabled,
            nodes,
            TextRole::Ui,
        );
    }
    fn control_for_role(
        &mut self,
        canvas: &Canvas,
        s: &SurfaceStyle,
        r: Rect,
        id: u32,
        label: &str,
        icon: Option<&str>,
        command: UiCommand,
        enabled: bool,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
        role: TextRole,
    ) {
        let foreground = if enabled {
            s.colors.foreground
        } else {
            alpha(s.colors.foreground, 0.38)
        };
        if let Some(icon) = icon {
            let side = 24. * s.density;
            self.icon(
                canvas,
                icon,
                Rect::from_xywh(
                    r.center_x() - side / 2.,
                    r.center_y() - side / 2.,
                    side,
                    side,
                ),
                foreground,
            );
        } else {
            self.label_for_role(
                canvas,
                label,
                r,
                16. * s.density * s.font_scale,
                foreground,
                1,
                role,
            );
        }
        nodes.push((
            SemanticNode {
                id,
                label: label.into(),
                text: if icon.is_none() {
                    label.into()
                } else {
                    String::new()
                },
                state: String::new(),
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
                selected: false,
                enabled,
                scrollable: false,
                has_long_click: false,
                alternatives: Vec::new(),
            },
            command,
        ));
        self.register_last(nodes, mask(r), None, foreground);
    }
    pub(super) fn toolbar(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        if scene.frame.toolbar_height <= 0.
            || matches!(
                scene.content.panel,
                Panel::Clipboard | Panel::Media | Panel::Emoji
            )
        {
            return;
        }
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let h = f.toolbar_height;
        let cells = self.flow(
            Bounds {
                left: 0.,
                top: f.toolbar_top,
                right: f.width,
                bottom: f.toolbar_top + h,
            },
            &[(h, h), ((f.width - 2. * h).max(0.), h), (h, h)],
            false,
            0.,
            0.,
        );
        let rtl = ime_core::is_rtl_language(scene.layout.locale.id.language.as_str());
        let mirror = |r: Rect| {
            if rtl {
                Rect::new(f.width - r.right, r.top, f.width - r.left, r.bottom)
            } else {
                r
            }
        };
        let menu = mirror(bounds(cells[0]));
        let full_middle = bounds(cells[1]);
        let mic = mirror(bounds(cells[2]));
        let middle = full_middle;
        self.control(
            canvas,
            s,
            menu,
            1000,
            if scene.content.panel == Panel::Tools {
                s.text("Close tools")
            } else {
                s.text("Keyboard tools")
            },
            Some(if scene.content.panel == Panel::Tools {
                "close"
            } else {
                "grid_view"
            }),
            UiCommand::Tools,
            true,
            nodes,
        );
        if scene.content.recording
            || scene.content.transcribing
            || !scene.content.recording_message.is_empty()
        {
            self.label(
                canvas,
                if scene.content.recording {
                    s.text("Speak now")
                } else if scene.content.transcribing {
                    s.text("Finishing…")
                } else {
                    &scene.content.recording_message
                },
                middle,
                18. * d * s.font_scale,
                s.colors.foreground,
                1,
            );
        } else if scene.engine.candidates.is_empty() || scene.content.panel == Panel::Tools {
            let width = middle.width() / 3.;
            let actions = [
                (
                    "assignment",
                    s.text("Clipboard history"),
                    UiCommand::Clipboard,
                    true,
                ),
                (
                    "sticker",
                    s.text("Stickers"),
                    UiCommand::Media,
                    scene.content.images_supported,
                ),
                (
                    "bitwarden",
                    s.text("Open Bitwarden"),
                    UiCommand::Bitwarden,
                    true,
                ),
            ];
            let positions = self.flow(
                Bounds {
                    left: middle.left,
                    top: middle.top,
                    right: middle.right,
                    bottom: middle.bottom,
                },
                &[(width, h); 3],
                false,
                0.,
                0.,
            );
            for (index, (icon, label, command, enabled)) in actions.into_iter().enumerate() {
                self.control(
                    canvas,
                    s,
                    mirror(bounds(positions[index])),
                    1010 + index as u32,
                    label,
                    Some(icon),
                    command,
                    enabled,
                    nodes,
                );
            }
        } else {
            let suggestions = &scene.engine.candidates;
            let balanced = s.language == "LATIN"
                && !scene.engine.composition.text.starts_with(':')
                && suggestions[0].annotation.is_empty();
            let mut sizes: Vec<_> = suggestions
                .iter()
                .map(|candidate| {
                    let text = if !balanced && candidate.text == scene.engine.composition.text {
                        format!("\"{}\"", candidate.text)
                    } else {
                        candidate.text.clone()
                    };
                    (
                        (self.candidate_width(&text, candidate.is_correction, s) + 12. * d)
                            .clamp(48. * d, 200. * d),
                        h,
                    )
                })
                .collect();
            let center =
                balanced && crate::scene::center_prediction(&scene.engine, &sizes, middle.width());
            if center {
                sizes.swap(0, 1);
            }
            if balanced {
                let pair = suggestions
                    .get(2..4)
                    .is_some_and(|c| c.iter().all(|v| ime_emoji::is_emoji(&v.text)));
                crate::scene::balance_suggestions(&mut sizes, middle.width(), pair);
            }
            let cells = self.flow(
                Bounds {
                    left: middle.left,
                    top: middle.top,
                    right: middle.right,
                    bottom: middle.bottom,
                },
                &sizes,
                false,
                0.,
                0.,
            );
            self.candidate_limit = cells
                .last()
                .map_or(0., |r| (r.right - middle.right).max(0.));
            canvas.save();
            canvas.clip_rect(middle, None, true);
            self.ui_controls.push_clip(mask(middle));
            self.ui_controls.push_layer(if rtl {
                ScrollLayer::CandidatesRtl
            } else {
                ScrollLayer::Candidates
            });
            for (slot, cell) in cells.iter().copied().enumerate() {
                let index = if center && slot < 2 { 1 - slot } else { slot };
                let candidate = &suggestions[index];
                let r = mirror(bounds(cell).with_offset((-scene.candidate_scroll, 0.)));
                if r.right <= middle.left + 0.01 || r.left >= middle.right - 0.01 {
                    continue;
                }
                if slot > 0 {
                    let mut border = paint(s.colors.outline);
                    border.set_stroke_width(d);
                    let edge = if rtl { r.right } else { r.left };
                    canvas.draw_line(
                        (edge, r.center_y() - 12. * d),
                        (edge, r.center_y() + 12. * d),
                        &border,
                    );
                }
                let text = if candidate.text == scene.engine.composition.text {
                    format!("\"{}\"", candidate.text)
                } else {
                    candidate.text.clone()
                };
                // Speech keeps the literal distinct from letter keys. Only
                // the painted label drops quotation marks on the Latin strip.
                let display = if balanced { &candidate.text } else { &text };
                let reveal = scene.inline_emoji_reveal.get(index).copied().unwrap_or(1.);
                let animate = reveal != 1. && ime_emoji::is_emoji(display);
                if animate {
                    let scale = 0.80 + 0.20 * reveal;
                    canvas.save();
                    canvas.translate((r.center_x(), r.center_y() + 3. * d * (1. - reveal)));
                    canvas.scale((scale, scale));
                    canvas.translate((-r.center_x(), -r.center_y()));
                }
                self.candidate_label(canvas, scene, display, r, candidate.is_correction);
                if animate {
                    canvas.restore();
                }
                let mut clipped = r;
                clipped.intersect(middle);
                nodes.push((
                    SemanticNode {
                        id: 2000 + slot as u32,
                        label: text.clone(),
                        text,
                        state: if candidate.is_correction {
                            s.text("Auto-correction").into()
                        } else {
                            String::new()
                        },
                        left: clipped.left,
                        top: clipped.top,
                        right: clipped.right,
                        bottom: clipped.bottom,
                        selected: false,
                        enabled: true,
                        scrollable: true,
                        has_long_click: !scene.content.private_mode,
                        alternatives: if scene.content.private_mode {
                            Vec::new()
                        } else {
                            vec![s.text("Suggestion options").into()]
                        },
                    },
                    UiCommand::SelectCandidate {
                        id: candidate.id.clone(),
                    },
                ));
                self.register_last(
                    nodes,
                    mask(r),
                    Some(ControlId::named("candidate-strip", &candidate.id)),
                    s.colors.foreground,
                );
            }
            self.ui_controls.pop_layer();
            self.ui_controls.pop_clip();
            canvas.restore();
        }
        if scene.content.recording {
            canvas.draw_circle(
                mic.center(),
                (18. + 6. * scene.content.recording_level) * d,
                &paint(alpha(s.colors.primary, 0.2)),
            );
        }
        canvas.draw_circle(mic.center(), 17. * d, &paint(s.colors.cap));
        let unfold = if scene.content.panel == Panel::Keys {
            (scene.expanded * 2.).clamp(0., 1.)
        } else {
            0.
        };
        let open = unfold > 0.;
        // Keep one stable hit region and expose only the current action.
        // Crossfade the glyphs independently so interrupted transitions reverse.
        let can_undo = scene.content.panel == Panel::Keys
            && !scene.content.recording
            && !scene.content.transcribing
            && scene.content.recording_message.is_empty();
        let undo = scene
            .engine
            .undo_correction_id
            .as_ref()
            .filter(|_| can_undo);
        let reveal = if can_undo { scene.undo_reveal } else { 0. };
        canvas.save_layer_alpha_f(mic, (1. - unfold) * (1. - reveal));
        self.control(
            canvas,
            s,
            mic,
            1001,
            if open {
                s.text("Collapse suggestions")
            } else if undo.is_some() {
                s.text("Undo correction")
            } else if scene.content.recording {
                s.text("Stop recording")
            } else if scene.content.transcribing {
                s.text("Cancel transcription")
            } else {
                s.text("Voice typing")
            },
            Some("mic"),
            if open {
                UiCommand::CollapseCandidates
            } else if let Some(id) = undo {
                UiCommand::SelectCandidate { id: id.clone() }
            } else {
                UiCommand::Voice
            },
            open || undo.is_some() || !scene.content.private_mode,
            nodes,
        );
        canvas.restore();
        if reveal > 0. && unfold < 1. {
            let side = (18. + 6. * reveal) * d;
            self.icon(
                canvas,
                "undo",
                Rect::from_xywh(
                    mic.center_x() - side / 2.,
                    mic.center_y() - side / 2.,
                    side,
                    side,
                ),
                alpha(s.colors.foreground, reveal * (1. - unfold)),
            );
        }
        if unfold > 0. {
            let side = 24. * d;
            self.icon(
                canvas,
                "expand_less",
                Rect::from_xywh(
                    mic.center_x() - side / 2.,
                    mic.center_y() - side / 2.,
                    side,
                    side,
                ),
                alpha(s.colors.foreground, unfold),
            );
        }
        self.override_last(
            nodes,
            UiShape::Circle {
                center: (mic.center_x(), mic.center_y()),
                radius: 17. * d,
            },
            mask(mic),
            s.colors.foreground,
        );
    }
    pub(super) fn panels(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        _now: u64,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let f = scene.frame;
        let d = s.density;
        let body = Rect::new(
            0.,
            f.grid_top - f.quick_height,
            f.width,
            f.grid_top + f.grid_height,
        );
        match scene.content.panel {
            Panel::Keys => {}
            Panel::Tools => {
                canvas.draw_rect(body, &paint(s.colors.background));
                let width = (f.width - 56. * d) / 2.;
                let sizes = vec![(width, 52. * d); if s.language == "JAPANESE" { 8 } else { 7 }];
                let cells = self.flow(
                    Bounds {
                        left: 0.,
                        top: body.top,
                        right: f.width,
                        bottom: body.bottom,
                    },
                    &sizes,
                    true,
                    8. * d,
                    24. * d,
                );
                let mut buttons = vec![
                    (
                        s.text("Clipboard"),
                        "assignment",
                        UiCommand::Clipboard,
                        true,
                    ),
                    (s.text("Settings"), "settings", UiCommand::Settings, true),
                    (
                        s.text("Emoji"),
                        "sentiment_satisfied",
                        UiCommand::Emoji,
                        true,
                    ),
                    ("Bitwarden", "bitwarden", UiCommand::Bitwarden, true),
                    (s.text("Resize"), "crop_free", UiCommand::BeginResize, true),
                    (
                        s.text("Stickers"),
                        "sticker",
                        UiCommand::Media,
                        scene.content.images_supported,
                    ),
                    (
                        s.text("One-handed keyboard"),
                        "arrow_right",
                        UiCommand::OneHanded {
                            side: OneHanded::Right,
                        },
                        true,
                    ),
                ];
                if s.language == "JAPANESE" {
                    buttons.push((
                        s.text("Japanese script"),
                        "translate",
                        UiCommand::JapaneseModes,
                        true,
                    ));
                }
                self.panel_limit = cells
                    .last()
                    .map_or(0., |r| (r.bottom + 24. * d - body.bottom).max(0.));
                canvas.save();
                canvas.clip_rect(body, None, true);
                self.ui_controls.push_clip(mask(body));
                self.ui_controls.push_layer(ScrollLayer::Panel);
                for (index, (label, icon, command, enabled)) in buttons.into_iter().enumerate() {
                    let r = bounds(cells[index]).with_offset((0., -scene.panel_scroll));
                    if !r.intersects(body) {
                        continue;
                    }
                    canvas.draw_round_rect(
                        r,
                        r.height() / 2.,
                        r.height() / 2.,
                        &paint(s.colors.cap),
                    );
                    self.icon(
                        canvas,
                        icon,
                        Rect::from_xywh(r.left + 16. * d, r.center_y() - 12. * d, 24. * d, 24. * d),
                        s.colors.foreground,
                    );
                    self.control(
                        canvas,
                        s,
                        Rect::new(r.left + 44. * d, r.top, r.right - 8. * d, r.bottom),
                        3000 + index as u32,
                        label,
                        None,
                        command,
                        enabled,
                        nodes,
                    );
                    self.register_last(
                        nodes,
                        round_mask(r, r.height() / 2.),
                        None,
                        s.colors.foreground,
                    );
                    if let Some((node, _)) = nodes.last_mut() {
                        node.left = r.left;
                        node.top = r.top.max(body.top);
                        node.right = r.right;
                        node.bottom = r.bottom.min(body.bottom);
                        node.scrollable = true;
                    }
                }
                self.ui_controls.pop_layer();
                self.ui_controls.pop_clip();
                canvas.restore();
            }
            Panel::Clipboard => self.clipboard(canvas, scene, nodes),
            Panel::Emoji => self.emoji(canvas, scene, nodes),
            Panel::Media => self.media(canvas, scene, _now, nodes),
            Panel::Resize => {
                canvas.draw_round_rect(
                    body,
                    28. * d,
                    28. * d,
                    &paint(alpha(s.colors.background, 0.82)),
                );
                let width = 120. * d;
                let gap = 16. * d;
                let top = body.center_y() - 24. * d;
                let cells = self.flow(
                    Bounds {
                        left: body.center_x() - width - gap / 2.,
                        top,
                        right: body.center_x() + width + gap / 2.,
                        bottom: top + 48. * d,
                    },
                    &[(width, 48. * d); 2],
                    false,
                    gap,
                    0.,
                );
                for (index, (label, command)) in [
                    (s.text("Reset"), UiCommand::ResizeReset),
                    (s.text("Done"), UiCommand::ResizeDone),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = bounds(cells[index]);
                    canvas.draw_round_rect(r, 24. * d, 24. * d, &paint(s.colors.functional));
                    self.control(
                        canvas,
                        s,
                        r,
                        3300 + index as u32,
                        label,
                        None,
                        command,
                        true,
                        nodes,
                    );
                    self.register_last(nodes, round_mask(r, 24. * d), None, s.colors.foreground);
                }
                for (top, id, label) in [
                    (true, 3302, s.text("Resize keyboard from top")),
                    (false, 3303, s.text("Resize keyboard from bottom")),
                ] {
                    let y = if top {
                        body.top + 18. * d
                    } else {
                        body.bottom - 18. * d
                    };
                    canvas.draw_round_rect(
                        Rect::from_xywh(body.center_x() - 20. * d, y - 2. * d, 40. * d, 4. * d),
                        2. * d,
                        2. * d,
                        &paint(s.colors.muted),
                    );
                    self.control(
                        canvas,
                        s,
                        Rect::new(body.left, y - 18. * d, body.right, y + 18. * d),
                        id,
                        label,
                        Some("crop_free"),
                        UiCommand::BeginResize,
                        true,
                        nodes,
                    );
                    self.override_last(
                        nodes,
                        round_mask(
                            Rect::from_xywh(body.center_x() - 20. * d, y - 2. * d, 40. * d, 4. * d),
                            2. * d,
                        ),
                        mask(Rect::new(body.left, y - 18. * d, body.right, y + 18. * d)),
                        s.colors.muted,
                    );
                }
            }
        }
        if scene.expanded > 0. && scene.content.panel == Panel::Keys {
            self.expanded(canvas, scene, nodes);
        }
        if scene.language_picker
            || scene.quick_language
            || scene.japanese_modes
            || scene.candidate_menu.is_some()
            || scene.emoji_variants.is_some()
        {
            nodes.clear();
            self.ui_controls.clear();
            canvas.draw_rect(
                Rect::new(
                    0.,
                    if scene.language_picker { 0. } else { f.margin },
                    f.width,
                    f.grid_top + f.grid_height,
                ),
                &paint(if scene.quick_language || scene.emoji_variants.is_some() {
                    0x22000000
                } else {
                    alpha(0x99000000, 1. - scene.back_progress * 0.5)
                }),
            );
        }
        let back_layer = !scene.quick_language
            && (scene.language_picker
                || scene.japanese_modes
                || scene.candidate_menu.is_some()
                || scene.emoji_variants.is_some());
        if back_layer {
            canvas.save_layer_alpha_f(
                Rect::from_wh(f.width, f.height),
                1. - 0.2 * scene.back_progress,
            );
            let center = (f.width / 2., f.height / 2.);
            canvas.translate(center);
            let scale = 1. - 0.06 * scene.back_progress;
            canvas.scale((scale, scale));
            canvas.translate((-center.0, -center.1));
            self.ui_controls.push_transform(UiTransform {
                translate_x: center.0 * (1. - scale),
                translate_y: center.1 * (1. - scale),
                scale_x: scale,
                scale_y: scale,
            });
        }
        if scene.language_picker {
            self.languages(canvas, scene, nodes);
        }
        if scene.quick_language {
            self.quick_languages(canvas, scene, nodes);
        }
        if scene.japanese_modes {
            self.japanese_modes(canvas, scene, nodes);
        }
        self.context_popup(canvas, scene, nodes);
        if back_layer {
            self.ui_controls.pop_transform();
            canvas.restore();
        }
    }
    fn header(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        title: &str,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) -> Rect {
        let f = scene.frame;
        let s = &scene.config.style;
        let d = s.density;
        let r = Rect::from_xywh(0., f.toolbar_top, f.width, f.toolbar_height);
        canvas.draw_rect(
            Rect::new(0., f.toolbar_top, f.width, f.grid_top + f.grid_height),
            &paint(s.colors.background),
        );
        self.control(
            canvas,
            s,
            Rect::from_xywh(0., r.top, 48. * d, r.height()),
            4000,
            s.text("Back to keyboard"),
            Some("arrow_back"),
            UiCommand::ShowKeys,
            true,
            nodes,
        );
        self.label(
            canvas,
            title,
            Rect::new(48. * d, r.top, r.right - 96. * d, r.bottom),
            22. * d * s.font_scale,
            s.colors.foreground,
            1,
        );
        r
    }
    fn expanded(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let body = Rect::new(
            0.,
            f.grid_top - f.quick_height,
            f.width,
            f.grid_top + f.grid_height,
        );
        let clip = Rect::new(
            body.left,
            body.top,
            body.right,
            body.top + body.height() * scene.expanded.clamp(0., 1.),
        );
        canvas.save();
        canvas.clip_rect(clip, None, true);
        self.ui_controls.push_clip(mask(clip));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        canvas.draw_rect(body, &paint(s.colors.background));
        let travel = (1. - scene.expanded.clamp(0., 1.)) * 12. * d;
        canvas.translate((0., travel));
        self.ui_controls.push_transform(UiTransform {
            translate_y: travel,
            ..Default::default()
        });
        let sizes: Vec<_> = scene
            .engine
            .candidates
            .iter()
            .map(|candidate| {
                (
                    (self.candidate_width(&candidate.text, candidate.is_correction, s) + 24. * d)
                        .max(48. * d)
                        .min(f.width - 16. * d),
                    if candidate.reading.is_empty() {
                        48. * d
                    } else {
                        64. * d
                    },
                )
            })
            .collect();
        let cells = self.flow(
            Bounds {
                left: body.left,
                top: body.top,
                right: body.right,
                bottom: body.bottom,
            },
            &sizes,
            true,
            4. * d,
            8. * d,
        );
        self.panel_limit = cells
            .last()
            .map_or(0., |r| (r.bottom - body.bottom).max(0.));
        for (index, (candidate, cell)) in scene
            .engine
            .candidates
            .iter()
            .zip(cells.iter().copied())
            .enumerate()
        {
            let r = bounds(cell).with_offset((0., -scene.panel_scroll));
            if !r.intersects(clip) {
                continue;
            }
            canvas.draw_round_rect(r, 12. * d, 12. * d, &paint(s.colors.cap));
            self.candidate_label(
                canvas,
                scene,
                &candidate.text,
                Rect::new(
                    r.left,
                    r.top,
                    r.right,
                    r.bottom
                        - if candidate.reading.is_empty() {
                            0.
                        } else {
                            18. * d
                        },
                ),
                candidate.is_correction,
            );
            if !candidate.reading.is_empty() {
                self.typing_label(
                    canvas,
                    &candidate.reading,
                    Rect::new(r.left, r.bottom - 22. * d, r.right, r.bottom),
                    11. * d * s.font_scale,
                    s.colors.muted,
                    1,
                );
            }
            nodes.push((
                SemanticNode {
                    id: 2200 + index as u32,
                    label: candidate.text.clone(),
                    text: candidate.text.clone(),
                    state: if candidate.is_correction {
                        s.text("Auto-correction").into()
                    } else {
                        String::new()
                    },
                    left: r.left,
                    top: r.top.max(clip.top),
                    right: r.right,
                    bottom: r.bottom.min(clip.bottom),
                    selected: false,
                    enabled: true,
                    scrollable: true,
                    has_long_click: !scene.content.private_mode,
                    alternatives: vec![s.text("Suggestion options").into()],
                },
                UiCommand::SelectCandidate {
                    id: candidate.id.clone(),
                },
            ));
            self.register_last(
                nodes,
                round_mask(r, 12. * d),
                Some(ControlId::named("candidate-grid", &candidate.id)),
                s.colors.foreground,
            );
        }
        self.ui_controls.pop_transform();
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }
    pub(super) fn clauses(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let f = scene.frame;
        if f.clause_height <= 0. {
            return;
        }
        let s = &scene.config.style;
        let d = s.density;
        let composition = &scene.engine.composition;
        let row = Rect::from_xywh(0., f.clause_top, f.width, f.clause_height);
        canvas.draw_rect(row, &paint(s.colors.background));
        let mut labels = Vec::new();
        let mut sizes = Vec::new();
        for clause in &composition.clauses {
            let text = composition.text.get(clause.start..clause.end).unwrap_or("");
            labels.push(text);
            sizes.push((
                (self.typing_text_width(text, 16. * d * s.font_scale, s.colors.foreground)
                    + 20. * d)
                    .max(40. * d),
                row.height(),
            ));
        }
        let cells = self.flow(
            Bounds {
                left: 0.,
                top: row.top,
                right: f.width,
                bottom: row.bottom,
            },
            &sizes,
            false,
            2. * d,
            0.,
        );
        canvas.save();
        canvas.clip_rect(row, None, true);
        self.ui_controls.push_clip(mask(row));
        self.ui_controls.push_layer(ScrollLayer::Fixed);
        for (index, (text, cell)) in labels.iter().zip(cells.iter()).enumerate() {
            let mut r = bounds(*cell);
            if !r.intersects(row) {
                continue;
            }
            r.intersect(row);
            if index as i32 == composition.selected_clause {
                canvas.draw_round_rect(r, 8. * d, 8. * d, &paint(s.colors.primary_container));
            }
            self.control_for_role(
                canvas,
                s,
                r,
                2400 + index as u32,
                text,
                None,
                UiCommand::NativeAction {
                    action: Action::ChangeClause {
                        delta: index as i32 - composition.selected_clause.max(0),
                    },
                },
                true,
                nodes,
                TextRole::Typing,
            );
            if let Some((node, _)) = nodes.last_mut() {
                node.selected = index as i32 == composition.selected_clause;
            }
            self.register_last(
                nodes,
                if index as i32 == composition.selected_clause {
                    round_mask(r, 8. * d)
                } else {
                    mask(r)
                },
                None,
                s.colors.foreground,
            );
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }
}
