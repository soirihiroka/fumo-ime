use super::*;

impl Scene {
    pub fn scroll_control(&mut self, id: u32, forward: bool) -> bool {
        if !self
            .ui_nodes
            .iter()
            .any(|(node, _)| node.id == id && node.scrollable && node.enabled)
        {
            return false;
        }
        let Some(geometry) = self.controls.by_node(id) else {
            return false;
        };
        let direction = if forward { 1. } else { -1. };
        self.scroll_fling = None;
        self.picker_motion.stop_jump();
        match geometry.layer {
            crate::ui::ScrollLayer::Candidates | crate::ui::ScrollLayer::CandidatesRtl => {
                self.candidate_scroll = (self.candidate_scroll + self.frame.width * 0.8 * direction)
                    .clamp(0., self.candidate_limit)
            }
            crate::ui::ScrollLayer::PanelHorizontal => {
                self.panel_scroll = (self.panel_scroll + self.frame.width * 0.8 * direction)
                    .clamp(0., self.panel_limit)
            }
            crate::ui::ScrollLayer::Panel => {
                self.panel_scroll = (self.panel_scroll + self.frame.grid_height * 0.8 * direction)
                    .clamp(0., self.panel_limit)
            }
            crate::ui::ScrollLayer::Fixed => return false,
        }
        self.semantics_epoch += 1;
        true
    }
    pub fn install_controls(
        &mut self,
        controls: Arc<crate::ui::ControlFrame>,
        nodes: Vec<(SemanticNode, UiCommand)>,
    ) {
        if self.held_ui.as_ref().is_some_and(|held| {
            held.control
                .is_some_and(|id| controls.get(id).is_none_or(|g| !g.enabled))
        }) {
            if let Some(held) = self.held_ui.take() {
                self.ui_ripples.release(held.pointer, self.last_frame);
            }
            if let Some(drag) = self.prediction_drag.take() {
                self.expanded.target = drag.origin;
                self.expanded.velocity = 0.;
            }
        }
        if let Some(held) = self.held_ui.as_mut()
            && let Some(geometry) = held.control.and_then(|id| controls.get(id))
        {
            held.node = Some(geometry.node_id);
        }
        self.controls = controls;
        self.ui_nodes = nodes;
    }
    pub fn semantic_version(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.semantics_epoch.hash(&mut h);
        self.controls.version.hash(&mut h);
        self.frame.height.to_bits().hash(&mut h);
        self.panel_scroll.to_bits().hash(&mut h);
        self.candidate_scroll.to_bits().hash(&mut h);
        if let Some(document) = &self.document {
            document.selection().revision.hash(&mut h);
        }
        h.finish()
    }
    pub fn semantic_snapshot(&self) -> SemanticSnapshot {
        let mut nodes = self.key_nodes();
        if self.touch.popup.is_none() {
            nodes.extend(
                self.controls
                    .project(self.panel_scroll, self.candidate_scroll)
                    .semantic_nodes(&self.ui_nodes),
            );
        }
        for node in &mut nodes {
            node.left += self.frame.offset_x;
            node.right += self.frame.offset_x;
        }
        SemanticSnapshot {
            nodes,
            height: self.frame.height.ceil() as u32,
            version: self.semantic_version(),
        }
    }
    pub fn key_nodes(&self) -> Vec<SemanticNode> {
        if matches!(
            self.config.style.mode,
            SurfaceMode::ClipboardEditor | SurfaceMode::TrailPreview
        ) {
            return Vec::new();
        }
        if !self.keys_visible() {
            return Vec::new();
        }
        if let Some(popup) = &self.touch.popup {
            return popup
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| !item.choice.label.is_empty())
                .map(|(index, item)| {
                    let b = item.bounds;
                    SemanticNode {
                        id: 110000 + index as u32,
                        label: item.choice.label.clone(),
                        text: item.choice.label.clone(),
                        state: String::new(),
                        left: b.left + self.frame.grid_left,
                        top: b.top + self.frame.grid_top,
                        right: b.right + self.frame.grid_left,
                        bottom: b.bottom + self.frame.grid_top,
                        selected: index == popup.selected as usize,
                        enabled: true,
                        scrollable: false,
                        has_long_click: false,
                        alternatives: Vec::new(),
                    }
                })
                .collect();
        }
        let keys: Vec<_> = self.layout.rows.iter().flatten().collect();
        self.geometry
            .iter()
            .filter(|g| keys[g.index as usize].style != KeyStyle::Spacer)
            .map(|g| {
                let key = keys[g.index as usize];
                let b = g.bounds;
                let description = if key.action == LayoutAction::Input(Action::Enter) {
                    if self.emoji_searching() {
                        self.config.style.text("Search").into()
                    } else if !self.config.style.enter_label.is_empty() {
                        self.config.style.enter_label.clone()
                    } else {
                        self.config
                            .style
                            .text(match self.config.style.enter_kind.as_str() {
                                "SEARCH" => "Search",
                                "GO" => "Go",
                                "SEND" => "Send",
                                "NEXT" => "Next",
                                "PREVIOUS" => "Previous",
                                "DONE" => "Done",
                                _ => "Enter",
                            })
                            .into()
                    }
                } else {
                    self.config.style.key_description(&key.description)
                };
                SemanticNode {
                    id: g.index + 1,
                    label: description,
                    text: key.label.clone(),
                    state: if key.action == LayoutAction::Shift {
                        self.config
                            .style
                            .text(
                                match if self.emoji_searching() {
                                    self.emoji_picker.view().shift
                                } else {
                                    self.config.style.shift
                                } {
                                    1 => "Shift on",
                                    2 => "Caps lock",
                                    _ => "Shift off",
                                },
                            )
                            .into()
                    } else {
                        String::new()
                    },
                    left: b.left + self.frame.grid_left,
                    top: b.top + self.frame.grid_top,
                    right: b.right + self.frame.grid_left,
                    bottom: b.bottom + self.frame.grid_top,
                    selected: false,
                    enabled: true,
                    scrollable: false,
                    has_long_click: !key.alternatives.is_empty()
                        || key.action == LayoutAction::Input(Action::Space),
                    alternatives: key
                        .alternatives
                        .iter()
                        .filter(|a| !a.label.is_empty())
                        .map(|a| self.config.style.key_description(&a.label))
                        .collect(),
                }
            })
            .collect()
    }
}
