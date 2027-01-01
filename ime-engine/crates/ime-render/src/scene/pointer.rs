use super::*;

impl Scene {
    fn press_ui_ripple(&mut self, pointer: i64, id: u32, x: f32, y: f32, now: u64) {
        if id == 90000 {
            return;
        }
        let controls = self
            .controls
            .project(self.panel_scroll, self.candidate_scroll);
        let Some(geometry) = controls.by_node(id).filter(|g| g.enabled) else {
            return;
        };
        self.ui_ripples
            .press(pointer, id, geometry.id, geometry.normalize(x, y), now);
    }
    pub(super) fn ui_hit(&self, x: f32, y: f32) -> Option<u32> {
        self.controls
            .project(self.panel_scroll, self.candidate_scroll)
            .hit(x, y)
            .filter(|g| {
                self.ui_nodes
                    .iter()
                    .any(|(n, _)| n.id == g.node_id && n.enabled)
            })
            .map(|g| g.node_id)
    }
    /// Screen coordinates enter once. Native control geometry routes the event;
    /// only a grid contact is translated into the shared key coordinate space.
    pub fn screen_pointer(&mut self, event: PointerEvent, now: u64) -> Vec<Notification> {
        if self.config.style.mode == SurfaceMode::TrailPreview {
            return Vec::new();
        }
        let event = match event {
            PointerEvent::Down { id, x, y, time } => PointerEvent::Down {
                id,
                x: x - self.frame.offset_x,
                y,
                time,
            },
            PointerEvent::Move { id, x, y, time } => PointerEvent::Move {
                id,
                x: x - self.frame.offset_x,
                y,
                time,
            },
            PointerEvent::Up { id, x, y, time } => PointerEvent::Up {
                id,
                x: x - self.frame.offset_x,
                y,
                time,
            },
            cancel => cancel,
        };
        let (id, x, y, time, kind) = match event {
            PointerEvent::Down { id, x, y, time } => (id, x, y, time, 0),
            PointerEvent::Up { id, x, y, time } => (id, x, y, time, 1),
            PointerEvent::Move { id, x, y, time } => (id, x, y, time, 2),
            PointerEvent::Cancel { id } => {
                if self.picker_motion.drag == Some(id) {
                    self.picker_motion.drag = None;
                    self.picker_motion.hover = None;
                    return vec![Notification::Dirty];
                }
                if self
                    .space_language
                    .as_ref()
                    .is_some_and(|g| g.pointer == id)
                {
                    self.space_language = None;
                    if self.quick_language {
                        return self.command(UiCommand::ClosePopup);
                    }
                    return vec![Notification::Dirty];
                }
                if self
                    .document_gesture
                    .as_ref()
                    .is_some_and(|g| g.pointer == id)
                {
                    self.document_gesture = None;
                    return vec![Notification::Dirty];
                }
                if self.held_ui.as_ref().is_some_and(|g| g.pointer == id) {
                    self.ui_ripples.release(id, now);
                    self.held_ui = None;
                    if self.resize_drag.is_some_and(|drag| drag.pointer == id) {
                        self.resize_drag = None;
                    }
                    if let Some(drag) = self.prediction_drag.take() {
                        self.expanded.target = drag.origin;
                        self.expanded.velocity = 0.;
                    }
                    return vec![Notification::Dirty];
                }
                return self.pointer(PointerEvent::Cancel { id }, now);
            }
        };
        // The popup replaces the grid controls when published. Transfer the
        // original contact so sliding to a tone works across that frame.
        if let Some(owner) = self.picker_motion.drag {
            if owner != id {
                return Vec::new();
            }
            let hit = self.ui_hit(x, y);
            let choice = hit.filter(|node| (8100..8199).contains(node));
            self.picker_motion.hover = choice.map(|node| (node - 8100) as usize);
            if kind == 1 {
                self.picker_motion.drag = None;
                self.picker_motion.hover = None;
                if let Some(node) = choice {
                    return self.activate(node, false);
                }
                // Lifting on the source leaves the menu available for a tap.
            }
            return vec![Notification::Dirty];
        }
        // A held key palette owns its contact above the grid as well. A
        // second finger cannot activate the toolbar underneath its choices.
        if self.touch.popup.is_some() {
            if kind == 0 {
                return Vec::new();
            }
            let x = x - self.frame.grid_left;
            let y = y - self.frame.grid_top;
            return self.pointer(
                if kind == 1 {
                    PointerEvent::Up { id, x, y, time }
                } else {
                    PointerEvent::Move { id, x, y, time }
                },
                now,
            );
        }
        if self
            .space_language
            .as_ref()
            .is_some_and(|g| g.opened && g.pointer != id)
        {
            return Vec::new();
        }
        if self
            .space_language
            .as_ref()
            .is_some_and(|g| g.pointer == id && g.opened)
        {
            let mut contact = self.space_language.take().unwrap();
            if !self.quick_language {
                if kind != 1 {
                    self.space_language = Some(contact);
                }
                return vec![Notification::Dirty];
            }
            contact.last = (x, self.frame.height - y);
            contact.moved |= (contact.last.0 - contact.start.0)
                .hypot(contact.last.1 - contact.start.1)
                > 8. * self.config.style.density;
            self.language_hover = if contact.moved {
                self.language_dialog().hit(x, y, self.panel_scroll)
            } else {
                None
            };
            self.semantics_epoch += 1;
            if kind == 1 {
                if let Some(index) = self.language_hover
                    && let LayoutAction::SelectLanguage { id } =
                        &self.config.languages[index].action
                {
                    return self.command(UiCommand::SelectLanguage { id: id.clone() });
                }
                // The quick gesture never latches: an outside release cancels.
                return self.command(UiCommand::ClosePopup);
            }
            if kind == 2 {
                self.space_language = Some(contact);
            }
            return vec![Notification::Dirty];
        }
        if kind == 0 && self.keys_visible() {
            let gx = x - self.frame.grid_left;
            let gy = y - self.frame.grid_top;
            let keys: Vec<_> = self.layout.rows.iter().flatten().collect();
            if self.geometry.iter().any(|g| {
                g.bounds.contains(gx, gy)
                    && keys[g.index as usize].action == LayoutAction::Input(Action::Space)
            }) {
                self.space_language = Some(SpaceLanguageContact {
                    pointer: id,
                    start: (x, self.frame.height - y),
                    last: (x, self.frame.height - y),
                    opened: false,
                    moved: false,
                });
            }
        }
        if let Some(contact) = self.space_language.as_mut().filter(|g| g.pointer == id) {
            contact.last = (x, self.frame.height - y);
        }
        if self.document.is_some() && self.config.style.mode == SurfaceMode::ClipboardEditor {
            let field = self.document_hit.field;
            if self
                .document_gesture
                .as_ref()
                .is_some_and(|g| g.pointer == id)
                || (kind == 0
                    && x >= field.left
                    && x < field.right
                    && y >= field.top
                    && y < field.bottom)
            {
                return self.document_pointer(id, x, y, time, kind);
            }
        }
        if kind == 0 {
            let node = self.ui_hit(x, y);
            if node.is_none() && !self.modal() && (x < 0. || x >= self.frame.width) {
                return Vec::new();
            }
            let panel = !self.keys_visible() || self.expanded.target > 0.;
            let prediction = self.content.panel == Panel::Keys
                && !self.engine.candidates.is_empty()
                && !self.modal()
                && y >= self.frame.toolbar_top
                && y < self.frame.toolbar_top + self.frame.toolbar_height
                && x >= self.frame.toolbar_height
                && x < self.frame.width - self.frame.toolbar_height;
            if node.is_some()
                || prediction
                || self.modal()
                || (panel && y >= self.frame.toolbar_top)
            {
                if self.held_ui.is_some() {
                    return Vec::new();
                }
                self.scroll_fling = None;
                self.picker_motion.stop_jump();
                if let Some(node) = node {
                    self.press_ui_ripple(id, node, x, y, now);
                }
                let horizontal = y < self.frame.grid_top && !self.modal();
                let scrollable = node
                    .and_then(|id| self.ui_nodes.iter().find(|(n, _)| n.id == id))
                    .is_some_and(|(n, _)| n.scrollable)
                    || (panel && y >= self.frame.grid_top);
                let controls = self
                    .controls
                    .project(self.panel_scroll, self.candidate_scroll);
                let control = node.and_then(|node| controls.by_node(node).map(|g| g.id));
                if self.content.panel == Panel::Resize && matches!(node, Some(3302 | 3303)) {
                    self.resize_drag = Some(crate::ui::ResizeDrag::new(
                        id,
                        node == Some(3303),
                        self.frame.height - y,
                        self.resize_scale,
                        self.frame.grid_height,
                    ));
                }
                self.held_ui = Some(UiGesture {
                    pointer: id,
                    node,
                    control,
                    prediction,
                    start: (x, y),
                    last: (x, y),
                    time,
                    last_time: time,
                    horizontal,
                    uses_candidates: horizontal
                        && !node
                            .and_then(|id| controls.by_node(id))
                            .is_some_and(|g| g.layer == crate::ui::ScrollLayer::PanelHorizontal),
                    scrollable,
                    moved: false,
                    long_fired: false,
                    velocity: 0.,
                });
                return vec![Notification::Dirty];
            }
        }
        if self.held_ui.as_ref().is_some_and(|g| g.pointer == id) {
            let mut gesture = self.held_ui.take().unwrap();
            let distance = (x - gesture.start.0).hypot(y - gesture.start.1);
            gesture.moved |= distance > 8. * self.config.style.density;
            if gesture.moved {
                self.ui_ripples.release(id, now);
            }
            let vertical = y - gesture.start.1;
            let horizontal_distance = (x - gesture.start.0).abs();
            if kind == 2
                && gesture.prediction
                && self.prediction_drag.is_none()
                && vertical.abs() > 8. * self.config.style.density
                && vertical.abs() > horizontal_distance
            {
                self.prediction_drag = Some(crate::ui::ProgressDrag::new(
                    id,
                    gesture.start.1,
                    gesture.time,
                    self.expanded.value,
                ));
                self.bursts.clear();
                self.trails.clear();
                gesture.scrollable = false;
            }
            if let Some(drag) = self.prediction_drag.as_mut().filter(|d| d.pointer == id) {
                let value = drag.update(y, time, self.frame.grid_height);
                self.expanded.value = value;
                self.expanded.target = value;
                self.expanded.velocity = 0.;
                self.semantics_epoch += 1;
                gesture.last = (x, y);
                gesture.last_time = time;
                if kind == 1 {
                    let drag = self.prediction_drag.take().unwrap();
                    self.expanded.target = drag
                        .target(500. * self.config.style.density / self.frame.grid_height.max(1.));
                    self.expanded.velocity = drag.velocity;
                } else {
                    self.held_ui = Some(gesture);
                }
                return vec![Notification::Dirty];
            }
            let rtl = gesture
                .control
                .and_then(|id| self.controls.get(id))
                .is_some_and(|g| g.layer == crate::ui::ScrollLayer::CandidatesRtl);
            let delta = if gesture.horizontal {
                (gesture.last.0 - x) * if rtl { -1. } else { 1. }
            } else {
                gesture.last.1 - y
            };
            if kind == 2 && gesture.moved && gesture.scrollable {
                // A scroll belongs to the viewport once it crosses touch slop.
                // The original cell is culled as it leaves the visible grid.
                if self.content.panel == Panel::Emoji && !self.modal() {
                    gesture.control = None;
                    gesture.node = None;
                }
                if let Some(drag) = self.resize_drag.filter(|drag| drag.pointer == id) {
                    let scale = drag.update(self.frame.height - y);
                    gesture.last = (x, y);
                    gesture.last_time = time;
                    self.held_ui = Some(gesture);
                    return self.preview_height(scale);
                }
                let dt = time.saturating_sub(gesture.last_time).max(1) as f32 / 1000.;
                let maximum = 8000. * self.config.style.density;
                gesture.velocity =
                    (gesture.velocity * 0.4 + delta / dt * 0.6).clamp(-maximum, maximum);
                if gesture.uses_candidates {
                    self.candidate_scroll =
                        (self.candidate_scroll + delta).clamp(0., self.candidate_limit);
                } else {
                    self.panel_scroll = (self.panel_scroll + delta).clamp(0., self.panel_limit);
                }
                self.semantics_epoch += 1;
            }
            gesture.last = (x, y);
            gesture.last_time = time;
            if kind == 1 {
                if self.resize_drag.is_some_and(|drag| drag.pointer == id) {
                    self.resize_drag = None;
                    self.ui_ripples.release(id, now);
                    return vec![
                        Notification::Ui(UiCommand::KeyboardHeight {
                            scale: self.resize_scale,
                            revision: self.config.style.height_revision,
                        }),
                        Notification::Dirty,
                    ];
                }
                if gesture.moved {
                    if gesture.scrollable && self.content.panel != Panel::Resize {
                        self.scroll_candidates = gesture.uses_candidates;
                        let origin = if gesture.uses_candidates {
                            self.candidate_scroll
                        } else {
                            self.panel_scroll
                        };
                        self.scroll_fling =
                            Fling::new(gesture.velocity, self.config.style.density, origin, time);
                    }
                } else if !gesture.long_fired {
                    let controls = self
                        .controls
                        .project(self.panel_scroll, self.candidate_scroll);
                    if let Some(hit) = controls.hit(x, y).filter(|g| Some(g.id) == gesture.control)
                    {
                        let notices = self.activate(hit.node_id, false);
                        self.ui_ripples.release(id, now);
                        return notices;
                    }
                    if self.modal() {
                        self.ui_ripples.release(id, now);
                        return self.command(UiCommand::ClosePopup);
                    }
                }
                self.ui_ripples.release(id, now);
            } else {
                self.held_ui = Some(gesture);
            }
            return vec![Notification::Dirty];
        }
        let x = x - self.frame.grid_left;
        let y = y - self.frame.grid_top;
        let notices = self.pointer(
            match kind {
                0 => PointerEvent::Down { id, x, y, time },
                1 => PointerEvent::Up { id, x, y, time },
                _ => PointerEvent::Move { id, x, y, time },
            },
            now,
        );
        if kind == 1 {
            self.space_language = None;
        }
        notices
    }
    fn document_pointer(
        &mut self,
        id: i64,
        x: f32,
        y: f32,
        time: u64,
        kind: i32,
    ) -> Vec<Notification> {
        let Some(document) = self.document.clone() else {
            return Vec::new();
        };
        if kind == 0 {
            if self.document_gesture.is_some() {
                return Vec::new();
            }
            self.document_gesture = Some(DocumentGesture {
                pointer: id,
                start: (x, y),
                last: (x, y),
                at: time,
                anchor: self.document_hit.hit(x, y),
                moved: false,
                selecting: false,
            });
            self.scroll_fling = None;
            return vec![Notification::Dirty];
        }
        let Some(mut gesture) = self.document_gesture.take() else {
            return Vec::new();
        };
        let moved =
            (x - gesture.start.0).hypot(y - gesture.start.1) > 8. * self.config.style.density;
        if kind == 2 {
            if gesture.selecting {
                document.set_selection(gesture.anchor as i32, self.document_hit.hit(x, y) as i32);
            } else if moved {
                self.panel_scroll =
                    (self.panel_scroll + gesture.last.1 - y).clamp(0., self.panel_limit);
                gesture.moved = true;
            }
            gesture.last = (x, y);
            self.document_gesture = Some(gesture);
        } else if kind == 1 && !gesture.moved && !gesture.selecting {
            let at = self.document_hit.hit(x, y) as i32;
            document.finish_composition();
            document.set_selection(at, at);
            document.set_focused(true);
            self.semantics_epoch += 1;
            return vec![
                Notification::Dirty,
                Notification::Ui(UiCommand::DocumentFocus),
            ];
        }
        self.semantics_epoch += 1;
        vec![Notification::Dirty]
    }
    pub fn activate(&mut self, id: u32, long: bool) -> Vec<Notification> {
        if self.touch.popup.is_some() && !(110000..111000).contains(&id) {
            return Vec::new();
        }
        if !self.ui_ripples.held(id)
            && let Some(area) = self
                .controls
                .project(self.panel_scroll, self.candidate_scroll)
                .by_node(id)
                .and_then(|g| g.visible_bounds())
        {
            let hotspot = ((area.left + area.right) / 2., (area.top + area.bottom) / 2.);
            let pointer = -(id as i64) - 1;
            self.press_ui_ripple(pointer, id, hotspot.0, hotspot.1, self.last_frame);
            self.ui_ripples.release(pointer, self.last_frame);
        }
        if id == 90000
            && let Some(document) = &self.document
        {
            if long {
                document.select_all();
            } else {
                document.set_focused(true);
            }
            return vec![
                Notification::Dirty,
                Notification::Ui(UiCommand::DocumentFocus),
            ];
        }
        if (110000..111000).contains(&id) {
            let choice = self
                .touch
                .popup
                .as_ref()
                .and_then(|p| p.items.get((id - 110000) as usize))
                .map(|i| i.choice.clone());
            if let Some(choice) = choice.filter(|c| !c.label.is_empty()) {
                let update = self.interaction.cancel_all();
                let mut notices = self.apply(update, self.last_frame);
                if self.query_layout(&choice.action) {
                    notices.push(Notification::Dirty);
                    return notices;
                }
                notices.push(match choice.action {
                    LayoutAction::Input(
                        action @ (Action::KanaKey { .. }
                        | Action::ReverseCycle
                        | Action::SetJapaneseMode { .. }),
                    ) => self.native_action(action),
                    action => self.layout_notification(action),
                });
                self.semantics_epoch += 1;
                return notices;
            }
            return Vec::new();
        }
        if id > 0 && id <= self.geometry.len() as u32 {
            if !self.keys_visible() || self.touch.popup.is_some() {
                return Vec::new();
            }
            let key = self
                .layout
                .rows
                .iter()
                .flatten()
                .nth(id as usize - 1)
                .unwrap();
            if long && key.action == LayoutAction::Input(Action::Space) {
                return self.command(UiCommand::Languages);
            }
            if long && !key.alternatives.is_empty() {
                let b = self.geometry[id as usize - 1].bounds;
                let update = self.interaction.pointer(PointerEvent::Down {
                    id: -1,
                    x: (b.left + b.right) / 2.,
                    y: (b.top + b.bottom) / 2.,
                    time: self.last_frame,
                });
                let mut notices = self.apply(update, self.last_frame);
                let update = self.interaction.advance(self.last_frame + 400);
                notices.extend(self.apply(update, self.last_frame + 400));
                return notices;
            }
            let action = key.action.clone();
            if self.query_layout(&action) {
                return vec![Notification::Dirty];
            }
            return match action {
                LayoutAction::Input(Action::Space) if self.japanese_space_control() => {
                    vec![self.native_request(ime_engine::Request::JapaneseSpace)]
                }
                LayoutAction::Input(
                    action @ (Action::KanaKey { .. }
                    | Action::ReverseCycle
                    | Action::SetJapaneseMode { .. }),
                ) => vec![self.native_action(action)],
                other => vec![self.layout_notification(other)],
            };
        }
        let Some((node, command)) = self.ui_nodes.iter().find(|(n, _)| n.id == id).cloned() else {
            return Vec::new();
        };
        if !node.enabled {
            return Vec::new();
        }
        if long {
            match &command {
                UiCommand::SelectCandidate { id } if !self.content.private_mode => {
                    self.candidate_menu = Some(id.clone());
                }
                UiCommand::SelectEmoji { text } => {
                    let view = self.emoji_picker.view();
                    let entries = if self.content.panel == Panel::Emoji {
                        &view.items
                    } else {
                        &self.quick_emoji
                    };
                    self.emoji_variants = entries
                        .iter()
                        .find(|e| &e.text == text && e.variants.len() > 1)
                        .cloned();
                    if self.emoji_variants.is_some() {
                        self.picker_motion.tones = Spring::new(0., 0.85, 1300.);
                        self.picker_motion.tones.target = 1.;
                        if let Some(held) = self.held_ui.take() {
                            self.ui_ripples.release(held.pointer, self.last_frame);
                            self.picker_motion.drag = Some(held.pointer);
                        }
                    }
                    self.emoji_variant_anchor = Some(Bounds {
                        left: node.left,
                        top: node.top,
                        right: node.right,
                        bottom: node.bottom,
                    });
                }
                UiCommand::PasteClipboard { text } => {
                    if let Some(entry) = self.content.clipboard.iter().find(|c| &c.text == text) {
                        self.selected_clipboard = vec![entry.id.clone()];
                    }
                }
                UiCommand::SendImage { id } => {
                    return self.command(UiCommand::RemoveImage { id: id.clone() });
                }
                _ => return Vec::new(),
            }
            let mut notices = Vec::new();
            if self.modal() {
                self.ui_nodes.clear();
                let update = self.interaction.cancel_all();
                notices.extend(self.apply(update, self.last_frame));
            }
            self.semantics_epoch += 1;
            notices.extend([Notification::Popup, Notification::Dirty]);
            return notices;
        }
        if let UiCommand::PasteClipboard { text } = &command
            && !self.selected_clipboard.is_empty()
        {
            if let Some(entry) = self.content.clipboard.iter().find(|c| &c.text == text) {
                if let Some(i) = self
                    .selected_clipboard
                    .iter()
                    .position(|id| id == &entry.id)
                {
                    self.selected_clipboard.remove(i);
                } else {
                    self.selected_clipboard.push(entry.id.clone());
                }
            }
            self.semantics_epoch += 1;
            return vec![Notification::Dirty];
        }
        self.command(command)
    }
}
