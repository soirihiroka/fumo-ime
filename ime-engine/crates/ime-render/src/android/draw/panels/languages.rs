use super::*;

impl Painter {
    pub(super) fn languages(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let dialog = crate::languages::LanguageDialog::new(
            scene.frame.width,
            scene.frame.height,
            d,
            scene.frame.bottom,
            scene.config.languages.len(),
        );
        let r = bounds(dialog.bounds);
        canvas.draw_round_rect(r, 28. * d, 28. * d, &paint(s.colors.cap));
        self.label(
            canvas,
            s.text("Change keyboard"),
            bounds(dialog.header),
            24. * d * s.font_scale,
            s.colors.foreground,
            1,
        );
        let body = bounds(dialog.body);
        self.panel_limit = dialog.scroll_limit;
        let selected = crate::languages::selected(&scene.config);
        canvas.save();
        canvas.clip_rect(body, None, true);
        self.ui_controls.push_clip(mask(body));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        for (index, (choice, row)) in scene.config.languages.iter().zip(&dialog.rows).enumerate() {
            let cell = bounds(*row).with_offset((0., -scene.panel_scroll));
            if !cell.intersects(body) {
                continue;
            }
            if let LayoutAction::SelectLanguage { id } = &choice.action {
                let active = selected == Some(index);
                if active {
                    canvas.draw_round_rect(
                        cell,
                        24. * d,
                        24. * d,
                        &paint(s.colors.primary_container),
                    );
                }
                let foreground = if active {
                    s.colors.on_primary_container
                } else {
                    s.colors.foreground
                };
                if active {
                    self.icon(
                        canvas,
                        "check",
                        Rect::from_xywh(
                            cell.left + 18. * d,
                            cell.center_y() - 12. * d,
                            24. * d,
                            24. * d,
                        ),
                        foreground,
                    );
                }
                let mut lines = choice.label.splitn(2, '\n');
                let title = lines.next().unwrap_or("");
                let detail = lines.next().unwrap_or("");
                let left = cell.left + 56. * d;
                let width = cell.right - left - 16. * d;
                if detail.is_empty() {
                    let p =
                        self.paragraph(title, 18. * d * s.font_scale, foreground, width, 1, false);
                    p.paint(canvas, (left, cell.center_y() - p.height() / 2.));
                } else {
                    let p =
                        self.paragraph(title, 18. * d * s.font_scale, foreground, width, 1, false);
                    p.paint(canvas, (left, cell.center_y() - 24. * d));
                    let p = self.paragraph(
                        detail,
                        14. * d * s.font_scale,
                        if active {
                            alpha(foreground, 0.8)
                        } else {
                            s.colors.muted
                        },
                        width,
                        1,
                        false,
                    );
                    p.paint(canvas, (left, cell.center_y() + 2. * d));
                }
                nodes.push((
                    SemanticNode {
                        id: 5000 + index as u32,
                        label: choice.label.replace('\n', " "),
                        text: choice.label.clone(),
                        state: if active {
                            s.text("Selected").into()
                        } else {
                            String::new()
                        },
                        left: cell.left,
                        top: cell.top.max(body.top),
                        right: cell.right,
                        bottom: cell.bottom.min(body.bottom),
                        selected: active,
                        enabled: true,
                        scrollable: true,
                        has_long_click: false,
                        alternatives: Vec::new(),
                    },
                    UiCommand::SelectLanguage { id: id.clone() },
                ));
                self.register_last(
                    nodes,
                    round_mask(cell, 24. * d),
                    Some(ControlId::named("language-picker", id)),
                    foreground,
                );
            }
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
        let footer = bounds(dialog.footer);
        canvas.draw_rect(
            Rect::from_xywh(r.left + 16. * d, footer.top, r.width() - 32. * d, 1. * d),
            &paint(alpha(s.colors.outline, 0.25)),
        );
        let text = s.text("Language settings");
        let right = r.right - 24. * d;
        let p = self.paragraph(
            text,
            16. * d * s.font_scale,
            s.colors.primary,
            (footer.width() - 48. * d).max(1.),
            1,
            false,
        );
        p.paint(
            canvas,
            (
                right - p.max_intrinsic_width(),
                footer.center_y() - p.height() / 2.,
            ),
        );
        nodes.push((
            SemanticNode {
                id: 5999,
                label: text.into(),
                text: text.into(),
                state: String::new(),
                left: footer.left,
                top: footer.top,
                right: footer.right,
                bottom: footer.bottom,
                selected: false,
                enabled: true,
                scrollable: false,
                has_long_click: false,
                alternatives: Vec::new(),
            },
            UiCommand::Settings,
        ));
        self.register_last(nodes, mask(footer), None, s.colors.primary);
    }
    pub(super) fn quick_languages(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let dialog =
            crate::languages::LanguageDialog::quick(scene.frame, d, scene.config.languages.len());
        let body = bounds(dialog.body);
        canvas.draw_round_rect(
            bounds(dialog.bounds),
            20. * d,
            20. * d,
            &paint(s.colors.cap),
        );
        self.panel_limit = dialog.scroll_limit;
        canvas.save();
        canvas.clip_rect(body, None, true);
        self.ui_controls.push_clip(mask(body));
        self.ui_controls.push_layer(ScrollLayer::Panel);
        for (index, (choice, row)) in scene.config.languages.iter().zip(&dialog.rows).enumerate() {
            let cell = bounds(*row).with_offset((0., -scene.panel_scroll));
            if !cell.intersects(body) {
                continue;
            }
            if let LayoutAction::SelectLanguage { id } = &choice.action {
                let active = scene.language_hover == Some(index);
                canvas.draw_round_rect(
                    cell,
                    14. * d,
                    14. * d,
                    &paint(if active {
                        s.colors.primary_container
                    } else {
                        s.colors.functional
                    }),
                );
                self.label(
                    canvas,
                    &choice.label,
                    cell,
                    14. * d * s.font_scale,
                    if active {
                        s.colors.on_primary_container
                    } else {
                        s.colors.foreground
                    },
                    2,
                );
                nodes.push((
                    SemanticNode {
                        id: 5000 + index as u32,
                        label: choice.label.replace('\n', " "),
                        text: choice.label.clone(),
                        state: String::new(),
                        left: cell.left,
                        top: cell.top.max(body.top),
                        right: cell.right,
                        bottom: cell.bottom.min(body.bottom),
                        selected: active,
                        enabled: true,
                        scrollable: true,
                        has_long_click: false,
                        alternatives: Vec::new(),
                    },
                    UiCommand::SelectLanguage { id: id.clone() },
                ));
                self.register_last(
                    nodes,
                    round_mask(cell, 14. * d),
                    Some(ControlId::named("quick-language", id)),
                    if active {
                        s.colors.on_primary_container
                    } else {
                        s.colors.foreground
                    },
                );
            }
        }
        self.ui_controls.pop_layer();
        self.ui_controls.pop_clip();
        canvas.restore();
    }
    pub(super) fn japanese_modes(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        let modes = ime_layout::japanese::japanese_modes();
        let r = Rect::new(
            16. * d,
            f.toolbar_top,
            f.width - 16. * d,
            f.grid_top + f.grid_height - 8. * d,
        );
        canvas.draw_round_rect(r, 20. * d, 20. * d, &paint(s.colors.cap));
        self.label(
            canvas,
            s.text("Japanese input mode"),
            Rect::new(r.left, r.top, r.right, r.top + 48. * d),
            20. * d * s.font_scale,
            s.colors.foreground,
            1,
        );
        self.control(
            canvas,
            s,
            Rect::from_xywh(r.right - 48. * d, r.top, 48. * d, 48. * d),
            5299,
            s.text("Close script modes"),
            Some("close"),
            UiCommand::ClosePopup,
            true,
            nodes,
        );
        let width = (r.width() - 24. * d) / 2.;
        let cells = self.flow(
            Bounds {
                left: r.left,
                top: r.top + 48. * d,
                right: r.right,
                bottom: r.bottom,
            },
            &vec![(width, 48. * d); modes.len()],
            true,
            8. * d,
            8. * d,
        );
        for (index, (choice, cell)) in modes.iter().zip(cells.iter()).enumerate() {
            if let LayoutAction::Input(action) = &choice.action {
                self.control(
                    canvas,
                    s,
                    bounds(*cell),
                    5200 + index as u32,
                    &choice.label,
                    None,
                    UiCommand::NativeAction {
                        action: action.clone(),
                    },
                    true,
                    nodes,
                );
            }
        }
    }
}
