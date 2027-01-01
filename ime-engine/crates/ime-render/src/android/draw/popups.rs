use super::*;
use crate::motion::Spring;
use ime_layout::{KeyPreview, Popup};
use skia_safe::RRect;

pub(super) struct PopupVisual {
    rect: [Spring; 4],
    scale: Spring,
    last_seen: u64,
    last_frame: u64,
    label: String,
    menu: Option<Popup>,
    choices: Spring,
    selections: Vec<Spring>,
}
impl PopupVisual {
    fn new(rect: Bounds, now: u64) -> Self {
        Self {
            rect: [rect.left, rect.top, rect.right, rect.bottom]
                .map(|value| Spring::new(value, 0.68, 650.)),
            scale: Spring::effects(0.88),
            last_seen: now,
            last_frame: now,
            label: String::new(),
            menu: None,
            choices: Spring::effects(0.),
            selections: Vec::new(),
        }
    }
}
impl Painter {
    pub(super) fn popups(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) -> bool {
        if scene.swiping || self.popup_generation != scene.swipe_generation {
            self.popups.clear();
            self.popup_generation = scene.swipe_generation;
            if scene.swiping {
                return false;
            }
        }
        let mut visible: HashMap<u32, (Option<KeyPreview>, Option<Popup>)> = HashMap::new();
        if scene.config.style.previews {
            for preview in &scene.touch.previews {
                visible.entry(preview.key_index).or_default().0 = Some(preview.clone());
            }
            for burst in &scene.bursts {
                if now.saturating_sub(burst.started)
                    < (90. * scene.config.style.animator_scale) as u64
                {
                    if let Some(preview) = &burst.preview {
                        visible.entry(preview.key_index).or_default().0 = Some(preview.clone());
                    }
                }
            }
        }
        if let Some(menu) = &scene.touch.popup {
            visible.entry(menu.key_index).or_default().1 = Some(menu.clone());
        }
        for (key, (preview, menu)) in &visible {
            let desired = menu
                .as_ref()
                .map(|p| p.bounds)
                .or_else(|| preview.as_ref().map(|p| p.bounds))
                .unwrap();
            let visual = self.popups.entry(*key).or_insert_with(|| {
                PopupVisual::new(preview.as_ref().map_or(desired, |p| p.bounds), now)
            });
            visual.last_seen = now;
            for (spring, target) in visual.rect.iter_mut().zip([
                desired.left,
                desired.top,
                desired.right,
                desired.bottom,
            ]) {
                spring.target = target;
            }
            visual.scale.target = 1.;
            visual.choices.target = if menu.is_some() { 1. } else { 0. };
            if let Some(preview) = preview {
                visual.label = preview.label.clone();
            }
            if let Some(menu) = menu {
                if visual.selections.len() != menu.items.len() {
                    visual.selections = menu
                        .items
                        .iter()
                        .map(|_| Spring::new(0., 0.6, 800.))
                        .collect();
                }
                for (index, spring) in visual.selections.iter_mut().enumerate() {
                    spring.target = if index == menu.selected as usize {
                        1.
                    } else {
                        0.
                    };
                }
                visual.menu = Some(menu.clone());
            }
        }
        let s = &scene.config.style;
        let d = s.density;
        let mut animating = false;
        let keys: Vec<_> = self.popups.keys().copied().collect();
        for key in keys {
            // Move the state out temporarily so paragraph/icon caches can be used
            // while painting. There is no platform state or per-frame JNI here.
            let mut visual = self.popups.remove(&key).unwrap();
            let elapsed = now.saturating_sub(visual.last_seen) as f32 / s.animator_scale.max(0.001);
            let shown = visible.contains_key(&key);
            let opacity = if shown || elapsed < 90. {
                1.
            } else {
                (1. - (elapsed - 90.) / 45.).clamp(0., 1.)
            };
            if opacity <= 0. {
                continue;
            }
            let dt = now.saturating_sub(visual.last_frame) as f64 / 1000.;
            visual.last_frame = now;
            if !shown {
                visual.scale.target = 0.88;
            }
            let mut active = visual.scale.advance(dt, s.animator_scale)
                | visual.choices.advance(dt, s.animator_scale);
            for spring in &mut visual.rect {
                active |= spring.advance(dt, s.animator_scale);
            }
            for spring in &mut visual.selections {
                active |= spring.advance(dt, s.animator_scale);
            }
            animating |= active || !shown;
            let r = Rect::new(
                visual.rect[0].value + scene.frame.grid_left,
                visual.rect[1].value + scene.frame.grid_top,
                visual.rect[2].value + scene.frame.grid_left,
                visual.rect[3].value + scene.frame.grid_top,
            );
            canvas.save();
            canvas.translate((r.center_x(), r.center_y()));
            canvas.scale((visual.scale.value, visual.scale.value));
            canvas.translate((-r.center_x(), -r.center_y()));
            canvas.save_layer_alpha_f(r, opacity);
            let radius = (r.height() / 2.).min(30. * d);
            canvas.clip_rrect(RRect::new_rect_xy(r, radius, radius), None, true);
            canvas.draw_round_rect(r, radius, radius, &paint(s.colors.primary_container));
            let choices = visual.choices.value.clamp(0., 1.);
            if choices < 1. {
                canvas.save_layer_alpha_f(r, 1. - choices);
                self.typing_label(
                    canvas,
                    &visual.label,
                    r,
                    32. * d * s.font_scale,
                    s.colors.on_primary_container,
                    1,
                );
                canvas.restore();
            }
            if choices > 0. {
                canvas.save_layer_alpha_f(r, choices);
                if let Some(menu) = &visual.menu {
                    for (index, item) in menu.items.iter().enumerate() {
                        if item.choice.label.is_empty() {
                            continue;
                        }
                        let cell = bounds(item.bounds)
                            .with_offset((scene.frame.grid_left, scene.frame.grid_top));
                        let selected = visual
                            .selections
                            .get(index)
                            .map_or(0., |spring| spring.value.max(0.));
                        if selected > 0. {
                            canvas.draw_circle(
                                cell.center(),
                                cell.width().min(cell.height()) / 2. * selected,
                                &paint(s.colors.primary),
                            );
                        }
                        let fg = if index == menu.selected as usize {
                            s.colors.on_primary
                        } else {
                            s.colors.on_primary_container
                        };
                        let side = 24. * d;
                        let icon = Rect::from_xywh(
                            cell.center_x() - side / 2.,
                            cell.center_y() - side / 2.,
                            side,
                            side,
                        );
                        match &item.choice.action {
                            LayoutAction::Settings => self.icon(canvas, "settings", icon, fg),
                            LayoutAction::Emoji => {
                                self.icon(canvas, "sentiment_satisfied", icon, fg)
                            }
                            LayoutAction::SelectLanguage { .. } => self.label(
                                canvas,
                                &item.choice.label,
                                cell,
                                14. * d * s.font_scale,
                                fg,
                                2,
                            ),
                            _ => self.typing_label(
                                canvas,
                                &item.choice.label,
                                cell,
                                32. * d * s.font_scale,
                                fg,
                                1,
                            ),
                        }
                    }
                }
                canvas.restore();
            }
            canvas.restore();
            canvas.restore();
            self.popups.insert(key, visual);
        }
        animating
    }
}
