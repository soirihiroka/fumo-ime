use super::*;

impl Scene {
    /// InputDispatcher pilfers a stream for Back/scroll with ACTION_CANCEL.
    /// Cancel ink and owned contacts, preserving an independent latched popup.
    pub fn cancel_pointers(&mut self, now: u64) -> Vec<Notification> {
        self.ui_ripples.clear();
        self.scroll_fling = None;
        self.held_ui = None;
        self.picker_motion.drag = None;
        self.picker_motion.hover = None;
        self.document_gesture = None;
        self.resize_drag = None;
        if let Some(drag) = self.prediction_drag.take() {
            self.expanded.target = drag.origin;
            self.expanded.velocity = 0.;
        }
        self.space_language = None;
        self.drag_started = false;
        self.language_hover = None;
        if self.quick_language {
            self.quick_language = false;
            self.ui_nodes.clear();
            self.semantics_epoch += 1;
        }
        let update = self.interaction.cancel_all();
        let mut notices = self.apply(update, now);
        notices.push(Notification::Dirty);
        notices
    }
    pub fn cancel(&mut self, now: u64) -> Vec<Notification> {
        self.scroll_fling = None;
        self.ui_ripples.clear();
        self.back_progress = Spring::spatial(0.);
        self.prediction_drag = None;
        self.resize_drag = None;
        self.held_ui = None;
        self.picker_motion.drag = None;
        self.picker_motion.hover = None;
        self.document_gesture = None;
        self.drag_started = false;
        self.space_language = None;
        self.language_hover = None;
        if self.language_picker || self.quick_language {
            self.language_picker = false;
            self.quick_language = false;
            self.refresh_frame();
            self.semantics_epoch += 1;
        }
        let update = self.interaction.cancel_all();
        self.apply(update, now)
    }
    pub fn timers(&mut self, now: u64) -> Vec<Notification> {
        if let Some(document) = &self.document {
            if let Some(g) = self
                .document_gesture
                .as_mut()
                .filter(|g| !g.moved && !g.selecting && now >= g.at + 400)
            {
                let selection = document.select_word(g.anchor);
                g.anchor = selection.selection_start;
                g.selecting = true;
                self.semantics_epoch += 1;
                return vec![Notification::Popup, Notification::Dirty];
            }
            if now >= self.document_blink {
                self.document_blink = (now / 500 + 1) * 500;
                return vec![Notification::Dirty];
            }
        }
        let long = self
            .held_ui
            .as_ref()
            .filter(|g| !g.moved && !g.long_fired && now >= g.time + 400)
            .and_then(|g| g.control)
            .and_then(|id| self.controls.get(id))
            .filter(|g| g.enabled)
            .map(|g| g.node_id)
            .filter(|id| {
                self.ui_nodes
                    .iter()
                    .any(|(n, _)| n.id == *id && n.has_long_click)
            });
        if let Some(node) = long {
            if let Some(g) = self.held_ui.as_mut() {
                g.long_fired = true;
            }
            return self.activate(node, true);
        }
        if self.touch.wake_at.is_some_and(|time| time <= now) {
            let update = self.interaction.advance(now);
            self.apply(update, now)
        } else {
            Vec::new()
        }
    }
    pub(super) fn apply(&mut self, update: InteractionUpdate, now: u64) -> Vec<Notification> {
        let mut notifications = Vec::new();
        if self.touch.popup != update.popup {
            self.semantics_epoch += 1;
            // A hold deadline can create a popup without an editor action.
            // Wake the painter/AX publisher even after all effects have settled.
            notifications.push(Notification::Dirty);
        }
        let keys: Vec<_> = self.layout.rows.iter().flatten().collect();
        let deleting = |pressed: &[u32]| {
            pressed
                .iter()
                .any(|i| keys[*i as usize].action == LayoutAction::Input(Action::Delete))
        };
        let was_deleting = deleting(&self.touch.pressed);
        let is_deleting = deleting(&update.pressed);
        if !self.emoji_searching() && is_deleting != was_deleting {
            notifications.push(Notification::Delete(is_deleting));
        }
        let swiping = update.trails.iter().any(|s| s.sliding) || update.actions.iter().any(|action|
            matches!(action, LayoutAction::Input(Action::Swipe { strokes }) if strokes.iter().any(|s| s.sliding)));
        if swiping {
            self.bursts.clear();
        }
        if swiping && !self.swiping {
            self.swipe_generation += 1;
        }
        self.swiping = (self.swiping || swiping) && !update.pressed.is_empty();
        if !swiping {
            for key in update
                .pressed
                .iter()
                .filter(|key| !self.touch.pressed.contains(key))
            {
                let preview = update
                    .previews
                    .iter()
                    .find(|p| p.key_index == *key)
                    .cloned();
                if self.config.style.effect != Effect::None || preview.is_some() {
                    if self.bursts.len() >= 24 {
                        self.bursts.pop_front();
                    }
                    self.bursts.push_back(Burst {
                        id: self.next_burst,
                        key: *key as usize,
                        bounds: self.geometry[*key as usize].bounds,
                        preview,
                        started: now,
                        released: None,
                        duration: match self.config.style.effect {
                            Effect::None | Effect::Highlight => 180,
                            Effect::Bounce => 460,
                            Effect::Ripple => 825,
                            _ => 650,
                        },
                    });
                    self.next_burst += 1;
                }
            }
        }
        if let (Some(old), Some(new)) = (&self.touch.popup, &update.popup)
            && old.key_index == new.key_index
            && old.selected != new.selected
        {
            notifications.push(Notification::Popup);
        }
        for stroke in &update.trails {
            self.trail(stroke.clone(), None, now);
        }
        for action in &update.actions {
            if let LayoutAction::Input(Action::Swipe { strokes }) = action {
                for stroke in strokes.iter().filter(|s| s.finished && s.sliding) {
                    self.trail(stroke.clone(), Some(now), now);
                }
            }
        }
        let quick_request = update.quick_language;
        for key in self
            .touch
            .pressed
            .iter()
            .filter(|key| !update.pressed.contains(key))
        {
            for burst in self
                .bursts
                .iter_mut()
                .filter(|burst| burst.key == *key as usize && burst.released.is_none())
            {
                burst.released = Some(now);
            }
        }
        self.touch = update;
        for action in std::mem::take(&mut self.touch.actions) {
            if self.query_layout(&action) {
                notifications.push(Notification::Dirty);
                continue;
            }
            match action {
                LayoutAction::Input(Action::Space) if self.japanese_space_control() => {
                    notifications.push(self.native_request(ime_engine::Request::JapaneseSpace))
                }
                LayoutAction::Input(Action::Swipe { strokes }) => {
                    let summary = strokes
                        .iter()
                        .map(|s| SwipeSummary {
                            id: s.id,
                            text: s.text.clone(),
                            sliding: s.sliding,
                            finished: s.finished,
                        })
                        .collect();
                    let token = self.issue_input(ime_engine::Request::Input {
                        action: Action::Swipe { strokes },
                    });
                    notifications.push(Notification::Swipe(token, summary));
                }
                LayoutAction::Input(
                    action @ (Action::KanaKey { .. }
                    | Action::ReverseCycle
                    | Action::SetJapaneseMode { .. }),
                ) => {
                    let token = self.issue_input(ime_engine::Request::Input { action });
                    notifications.push(Notification::Swipe(token, Vec::new()));
                }
                LayoutAction::LanguagePicker => {
                    let contact = self.space_language.take();
                    if quick_request {
                        self.quick_language = true;
                        self.language_picker = false;
                        self.language_hover = None;
                        self.panel_scroll = 0.;
                        self.ui_nodes.clear();
                        let cancelled = self.interaction.cancel_all();
                        notifications.extend(self.apply(cancelled, now));
                        self.semantics_epoch += 1;
                        notifications.push(Notification::Dirty);
                    } else {
                        notifications.extend(self.command(UiCommand::Languages));
                    }
                    self.space_language = contact.map(|mut contact| {
                        contact.opened = true;
                        contact.moved |= (contact.last.0 - contact.start.0)
                            .hypot(contact.last.1 - contact.start.1)
                            > 8. * self.config.style.density;
                        contact
                    });
                    if self.quick_language
                        && let Some(point) = self
                            .space_language
                            .as_ref()
                            .map(|g| (g.last.0, self.frame.height - g.last.1))
                    {
                        self.language_hover =
                            self.language_dialog()
                                .hit(point.0, point.1, self.panel_scroll);
                    }
                }
                action => notifications.push(self.layout_notification(action)),
            }
        }
        notifications
    }
    pub(super) fn trail(&mut self, stroke: SwipeStroke, ended: Option<u64>, now: u64) {
        if let Some(existing) = self.trails.iter_mut().find(|t| t.stroke.id == stroke.id) {
            let previous = existing.stroke.points.last();
            let next = stroke.points.last();
            if previous
                .zip(next)
                .is_some_and(|(a, b)| a.x != b.x || a.y != b.y)
            {
                existing.moved_at = now;
            }
            existing.stroke = stroke;
            existing.ended = ended;
        } else {
            self.trails.push(VisualTrail {
                stroke,
                ended,
                moved_at: now,
            });
        }
        if self.trails.len() > 6 {
            self.trails.remove(0);
        }
    }
    pub fn animate(&mut self, now: u64) -> bool {
        let dt = if self.last_frame == 0 {
            0.
        } else {
            (now.saturating_sub(self.last_frame)) as f64 / 1000.
        };
        self.last_frame = now;
        let scale = self.config.style.animator_scale.max(0.);
        self.bursts.retain(|burst| {
            if self.config.style.effect == Effect::Ripple {
                burst.ripple_sample(now, scale).is_some()
            } else {
                scale > 0.
                    && now.saturating_sub(burst.started) < (burst.duration as f32 * scale) as u64
            }
        });
        self.trails
            .retain(|trail| now.saturating_sub(trail.moved_at) < 220);
        let ripple_active = self.ui_ripples.advance(now, scale);
        let back_active = self.back_progress.advance(dt, scale);
        let burst_active = if self.config.style.effect == Effect::Ripple {
            self.bursts.iter().any(|burst| {
                burst
                    .ripple_sample(now, scale)
                    .is_some_and(|sample| sample.animating)
            })
        } else {
            !self.bursts.is_empty()
        };
        let mut active = back_active || ripple_active || burst_active || !self.trails.is_empty();
        if let Some(contact) = self
            .space_language
            .as_ref()
            .filter(|g| g.opened && g.moved && self.quick_language)
        {
            let dialog = self.language_dialog();
            let (x, y) = (contact.last.0, self.frame.height - contact.last.1);
            if x >= dialog.body.left && x < dialog.body.right {
                let edge = 28. * self.config.style.density;
                let speed = if y >= dialog.body.top - edge && y < dialog.body.top + edge {
                    -1.
                } else if y > dialog.body.bottom - edge && y <= dialog.body.bottom + edge {
                    1.
                } else {
                    0.
                };
                let next = (self.panel_scroll
                    + speed * 420. * self.config.style.density * dt as f32)
                    .clamp(0., dialog.scroll_limit);
                if next != self.panel_scroll {
                    self.panel_scroll = next;
                    self.language_hover = dialog.hit(x, y, next);
                    self.semantics_epoch += 1;
                    active = true;
                }
            }
        }
        if self.held_ui.is_none()
            && let Some(fling) = self.scroll_fling
        {
            let (next, running) = fling.position(now);
            let (position, limit) = if self.scroll_horizontal {
                (&mut self.candidate_scroll, self.candidate_limit)
            } else {
                (&mut self.panel_scroll, self.panel_limit)
            };
            *position = next.clamp(0., limit);
            let running = running && next >= 0. && next <= limit;
            if !running {
                self.scroll_fling = None;
            }
            self.semantics_epoch += 1;
            active |= running;
        }
        for (index, color) in self.colors.iter_mut().enumerate() {
            let flash = self
                .bursts
                .iter()
                .any(|b| b.key == index && now.saturating_sub(b.started) < (90. * scale) as u64);
            color.target = if self.config.style.effect != Effect::None
                && (self.touch.pressed.contains(&(index as u32)) || flash)
            {
                1.
            } else {
                0.
            };
            active |= color.advance(dt, scale);
        }
        let was_visible = self.expanded.value < 0.01;
        active |= self.expanded.advance(dt, scale);
        // A resting surface has no frame callbacks. Its idle time predates
        // the new transition and must not consume the entire crossfade.
        let reveal_dt = if self.undo_reveal.velocity == 0. {
            dt.min(1. / 60.)
        } else {
            dt
        };
        active |= self.undo_reveal.advance(reveal_dt, scale);
        let emphasis_dt = if self.correction_reveal.velocity == 0. {
            dt.min(1. / 60.)
        } else {
            dt
        };
        active |= self.correction_reveal.advance(emphasis_dt, scale);
        for spring in &mut self.inline_emoji_reveal {
            let step = if spring.velocity == 0. {
                dt.min(1. / 60.)
            } else {
                dt
            };
            active |= spring.advance(step, scale);
        }
        if was_visible != (self.expanded.value < 0.01) {
            self.semantics_epoch += 1;
        }
        active |= self.animate_picker(dt, scale);
        active
    }
}
