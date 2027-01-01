//! Motion is sampled by the render loop. Painted geometry, hit testing and
//! accessibility all use the same scroll offsets, including mid-transition.
use super::*;
use crate::emoji::{CATEGORIES, EmojiLayout};

#[derive(Clone, Copy)]
pub struct PickerMotion {
    pub reveal: Spring,
    pub results: Spring,
    pub categories: Spring,
    pub indicator: Spring,
    pub tones: Spring,
    pub quick: Spring,
    pub hover: Option<usize>,
    pub drag: Option<i64>,
    pub tab: Spring,
    pub scrollbar: Spring,
    previous_scroll: f32,
    follow: Option<Spring>,
    jump: Option<Spring>,
}

impl Default for PickerMotion {
    fn default() -> Self {
        Self {
            reveal: Spring::effects(1.),
            results: Spring::effects(1.),
            categories: Spring::new(0., 1., 1600.),
            indicator: Spring::new(0., 1., 1150.),
            tones: Spring::effects(1.),
            quick: Spring::effects(1.),
            hover: None,
            drag: None,
            tab: Spring::new(0., 1., 900.),
            scrollbar: Spring::new(0., 1., 440.),
            previous_scroll: 0.,
            follow: None,
            jump: None,
        }
    }
}

impl PickerMotion {
    pub fn new_results(&mut self) {
        self.results = Spring::new(0., 1., 2400.);
        self.results.target = 1.;
    }
    pub fn enter(&mut self) {
        self.results = Spring::effects(1.);
        self.categories = Spring::new(0., 1., 1600.);
        self.previous_scroll = 0.;
        self.scrollbar = Spring::new(0., 1., 440.);
        self.reveal = Spring::new(0., 1., 1200.);
        self.reveal.target = 1.;
    }
    pub fn change_tab(&mut self, faces: bool) {
        self.tab.target = if faces { 1. } else { 0. };
        self.indicator = Spring::new(0., 1., 1150.);
        self.enter();
    }
    pub fn stop_jump(&mut self) {
        self.follow = None;
        self.jump = None;
    }
}

impl Scene {
    pub(super) fn jump_to_category(&mut self, name: &str) {
        let d = self.config.style.density;
        let view = self.emoji_picker.view();
        let layout = EmojiLayout::for_picker(self.frame, &self.config.style, &view);
        let Some(section) = layout
            .sections(&view, d)
            .into_iter()
            .find(|s| s.category == name)
        else {
            return;
        };
        if !view.faces {
            self.picker_motion.categories.target = 1.;
        }
        self.scroll_fling = None;
        self.emoji_picker.visible_category(name);
        let target = (section.heading.top - layout.grid.top - 4. * d).clamp(0., self.panel_limit);
        // A long jump brings just the destination screen into view, instead
        // of flashing every intervening glyph past the reader.
        let travel = (layout.grid.bottom - layout.grid.top).max(0.);
        let mut jump = Spring::new(
            self.panel_scroll.clamp(target - travel, target + travel),
            1.,
            1150.,
        );
        jump.target = target;
        self.picker_motion.jump = Some(jump);
    }

    pub(super) fn animate_picker(&mut self, dt: f64, scale: f32) -> bool {
        // A new transition can follow an idle surface with no frame callbacks.
        let dt = dt.min(0.05);
        let m = &mut self.picker_motion;
        let mut active = m.reveal.advance(dt, scale);
        let old = m.tones.value;
        active |= m.tones.advance(dt, scale);
        if old != m.tones.value {
            self.semantics_epoch += 1;
        }
        let first = if m.results.value == 0. {
            dt.min(1. / 60.)
        } else {
            dt
        };
        active |= m.results.advance(first, scale);
        active |= m.quick.advance(dt, scale);
        active |= m.tab.advance(dt, scale);
        if self.content.panel != Panel::Emoji {
            return active;
        }
        let view = self.emoji_picker.view();
        if view.searching || !view.query.is_empty() {
            return active;
        }
        let d = self.config.style.density;
        let mut layout = EmojiLayout::for_picker(self.frame, &self.config.style, &view);
        let mut category = view.category.as_str();
        let sections = layout.sections(&view, d);
        if let Some(jump) = &mut m.jump {
            let running = jump.advance(dt, scale);
            self.panel_scroll = jump.value.clamp(0., self.panel_limit);
            if !running || (jump.value - jump.target).abs() < 0.5 {
                self.panel_scroll = jump.target.clamp(0., self.panel_limit);
                m.jump = None;
            } else {
                active = true;
            }
            self.semantics_epoch += 1;
        } else if let Some(section) = sections.iter().rev().find(|s| {
            s.heading.top <= layout.grid.top + self.panel_scroll + 8. * d
                || (self.panel_limit > 0.
                    && self.panel_scroll >= self.panel_limit
                    && s.heading.top <= layout.grid.bottom + self.panel_scroll)
        }) {
            category = &section.category;
            if self.emoji_picker.visible_category(category) {
                self.semantics_epoch += 1;
            }
        }
        // Follow the live scroll coordinate, including flings and category
        // jumps. The thumb fades only when movement has stopped.
        if scale > 0. && self.panel_scroll != m.previous_scroll {
            m.scrollbar.value = 1.;
            m.scrollbar.velocity = 0.;
            active = true;
        } else {
            active |= m.scrollbar.advance(dt, scale);
        }
        m.previous_scroll = self.panel_scroll;
        let index = view
            .sections
            .iter()
            .position(|s| s.category == category)
            .unwrap_or(0) as f32;
        let switched = m.indicator.target != index;
        m.indicator.target = index;
        active |= m.indicator.advance(dt, scale);
        if view.faces {
            if switched {
                let tabs = layout.face_tabs(&self.config.style);
                let tab = tabs[index as usize];
                let edge = layout.categories;
                let mut follow = Spring::new(self.candidate_scroll, 1., 950.);
                follow.target = self.candidate_scroll.clamp(
                    (tab.right - edge.right).min(tab.left - edge.left),
                    tab.left - edge.left,
                );
                m.follow = Some(follow);
            }
            if let Some(follow) = &mut m.follow {
                let running = follow.advance(dt, scale);
                self.candidate_scroll = follow.value.clamp(0., self.candidate_limit);
                self.semantics_epoch += 1;
                if !running {
                    m.follow = None;
                }
                active |= running;
            }
            return active;
        }
        let old = m.categories.value;
        // Time spent waiting for the first touch after an idle frame is
        // not part of the reveal. Keep the first step within one 60 Hz frame.
        let step = if old == 0. || old == 1. {
            dt.min(1. / 60.)
        } else {
            dt
        };
        active |= m.categories.advance(step, scale);
        let progress = m.categories.value;
        if old != progress {
            self.semantics_epoch += 1;
        }
        // Work in the final row's coordinates. The renderer translates the
        // selected tab to the single button as the row folds away.
        let width = layout.browse_header(1., d);
        let available = layout.categories.right - layout.categories.left;
        let limit = (width * CATEGORIES.len() as f32 - available).max(0.);
        if progress == 0. {
            self.candidate_scroll = 0.;
        } else if switched || old != progress {
            self.candidate_scroll = self.candidate_scroll.clamp(
                ((index + 1.) * width - available).min(index * width),
                index * width,
            );
        }
        self.candidate_scroll = self.candidate_scroll.clamp(0., limit);
        active
    }
}
