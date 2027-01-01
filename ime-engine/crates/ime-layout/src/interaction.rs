use crate::*;
use std::{collections::BTreeMap, sync::Mutex};

const HOLD_MS: u64 = 400;
const REPEAT_MS: u64 = 50;
const KANA_CYCLE_TIMEOUT_MS: u64 = 700;

/// Default compact keycap padding, shared with the native painter. Adaptive
/// borders may redistribute this padding, but must never cross the painted cap.
pub const COMPACT_KEYCAP_HORIZONTAL_INSET_DP: f32 = 2.65;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
impl Bounds {
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyGeometry {
    pub index: u32,
    pub bounds: Bounds,
}

pub fn geometry(layout: Layout, width: f32, row_height: f32, split: bool) -> Vec<KeyGeometry> {
    geometry_with_gap(
        layout,
        width,
        row_height,
        if split { width * 0.12 } else { 0. },
    )
}

pub fn geometry_with_gap(
    layout: Layout,
    width: f32,
    row_height: f32,
    split_gap: f32,
) -> Vec<KeyGeometry> {
    if !row_height.is_finite() || row_height <= 0. {
        return vec![];
    }
    let heights = vec![row_height; layout.rows.len()];
    geometry_with_row_heights(layout, width, &heights, split_gap)
}

/// Explicit native row heights for layouts with a taller control row. The same
/// Taffy cells drive painting, hit tests, accessibility and decoder geometry.
/// Existing equal-height callers retain their exact geometry.
pub fn geometry_with_row_heights(
    layout: Layout,
    width: f32,
    row_heights: &[f32],
    split_gap: f32,
) -> Vec<KeyGeometry> {
    geometry_with_row_sizing(layout, width, row_heights, split_gap, false)
}

/// Tablet split rows retain their key-width budget. A spanning Space absorbs
/// the otherwise empty center gutter rather than stretching every footer key.
pub fn geometry_with_spanning_space(
    layout: Layout,
    width: f32,
    row_height: f32,
    split_gap: f32,
) -> Vec<KeyGeometry> {
    let heights = vec![row_height; layout.rows.len()];
    geometry_with_row_sizing(layout, width, &heights, split_gap, true)
}

fn geometry_with_row_sizing(
    layout: Layout,
    width: f32,
    row_heights: &[f32],
    split_gap: f32,
    extend_space: bool,
) -> Vec<KeyGeometry> {
    if !width.is_finite()
        || width <= 0.
        || row_heights.len() != layout.rows.len()
        || row_heights.iter().any(|h| !h.is_finite() || *h <= 0.)
    {
        return vec![];
    }
    let mut edges = Vec::with_capacity(row_heights.len() + 1);
    edges.push(0.);
    let uniform = row_heights
        .first()
        .is_some_and(|first| row_heights.iter().all(|height| height == first));
    for (i, height) in row_heights.iter().enumerate() {
        edges.push(if uniform {
            (i + 1) as f32 * height
        } else {
            edges.last().unwrap() + height
        });
    }
    let edge = |index: usize| {
        edges[index.min(row_heights.len())]
            + index.saturating_sub(row_heights.len()) as f32
                * row_heights.last().copied().unwrap_or(0.)
    };
    let total_height = *edges.last().unwrap();
    use taffy::prelude::*;
    let mut tree: TaffyTree<()> = TaffyTree::new();
    tree.disable_rounding();
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for (row_index, row) in layout.rows.iter().enumerate() {
        let row_height = row_heights[row_index];
        // Space is continuous across the bottom of a split keyboard. Numeric
        // pads and spanning kana controls keep their own topology.
        let wide_space = row
            .iter()
            .any(|k| k.width >= 4. && k.action == LayoutAction::Input(Action::Space));
        let center_gap = split_gap.clamp(0., width * 0.85);
        let space_extension = if wide_space && extend_space {
            center_gap
        } else {
            0.
        };
        let gap = if wide_space { 0. } else { center_gap };
        let total = row
            .iter()
            .map(|key| key.width.max(0.))
            .sum::<f32>()
            .max(0.01);
        let mut units = 0.;
        let mut children = Vec::new();
        let mut inserted = false;
        let mut row_cells = Vec::new();
        for key in row {
            if !inserted && gap > 0. && units >= total / 2. {
                children.push(
                    tree.new_leaf(Style {
                        size: Size {
                            width: Dimension::from_length(gap),
                            height: Dimension::from_length(row_height),
                        },
                        flex_shrink: 0.,
                        ..Default::default()
                    })
                    .unwrap(),
                );
                inserted = true;
            }
            let node = tree
                .new_leaf(Style {
                    size: Size {
                        width: Dimension::from_length(
                            key.width.max(0.) / total * (width - gap - space_extension)
                                + if space_extension > 0.
                                    && key.action == LayoutAction::Input(Action::Space)
                                {
                                    space_extension
                                } else {
                                    0.
                                },
                        ),
                        height: Dimension::from_length(
                            edge(row_index + key.row_span.max(1) as usize) - edge(row_index),
                        ),
                    },
                    flex_shrink: 0.,
                    ..Default::default()
                })
                .unwrap();
            children.push(node);
            row_cells.push((node, cells.len() + row_cells.len(), key.row_span.max(1)));
            units += key.width.max(0.);
        }
        let parent = tree
            .new_with_children(
                Style {
                    size: Size {
                        width: Dimension::from_length(width),
                        height: Dimension::from_length(row_height),
                    },
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::START,
                    flex_shrink: 0.,
                    ..Default::default()
                },
                &children,
            )
            .unwrap();
        rows.push(parent);
        for (node, index, span) in row_cells {
            cells.push((node, index, row_index, span));
        }
    }
    let root = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::from_length(width),
                    height: Dimension::from_length(total_height),
                },
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            &rows,
        )
        .unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(total_height),
        },
    )
    .unwrap();
    // Evaluate each shared edge once; f32 addition of independently rounded widths
    // can otherwise make microscopic gaps that incorrectly disable adaptation.
    let mut out: Vec<KeyGeometry> = Vec::with_capacity(cells.len());
    for (node, index, row_index, span) in cells {
        let computed = tree.layout(node).unwrap();
        let left = computed.location.x;
        if let Some(previous) = out.last_mut()
            && previous.bounds.top == edge(row_index)
            && (previous.bounds.right - left).abs() < 0.01
        {
            previous.bounds.right = left;
        }
        out.push(KeyGeometry {
            index: index as u32,
            bounds: Bounds {
                left,
                right: (left + computed.size.width).min(width),
                top: edge(row_index),
                bottom: edge(row_index + span as usize),
            },
        });
    }
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PopupItem {
    pub choice: Alternative,
    pub bounds: Bounds,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Popup {
    pub key_index: u32,
    pub bounds: Bounds,
    pub items: Vec<PopupItem>,
    pub selected: u32,
}
impl Popup {
    fn select_nearest(&mut self, x: f32, y: f32) {
        let distance = |item: &PopupItem| {
            let bounds = item.bounds;
            (x - (bounds.left + bounds.right) / 2.).powi(2)
                + (y - (bounds.top + bounds.bottom) / 2.).powi(2)
        };
        let mut closest = distance(&self.items[self.selected as usize]);
        for (index, item) in self.items.iter().enumerate() {
            let candidate = distance(item);
            if candidate < closest {
                closest = candidate;
                self.selected = index as u32;
            }
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyPreview {
    pub key_index: u32,
    pub label: String,
    pub bounds: Bounds,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractionUpdate {
    pub pressed: Vec<u32>,
    pub previews: Vec<KeyPreview>,
    pub popup: Option<Popup>,
    pub quick_language: bool,
    pub actions: Vec<LayoutAction>,
    pub wake_at: Option<u64>,
    pub trails: Vec<ime_core::SwipeStroke>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum PointerEvent {
    Down { id: i64, x: f32, y: f32, time: u64 },
    Move { id: i64, x: f32, y: f32, time: u64 },
    Up { id: i64, x: f32, y: f32, time: u64 },
    Cancel { id: i64 },
}
struct Press {
    key: usize,
    deadline: Option<u64>,
    consumed: bool,
    started: u64,
    start_x: f32,
    start_y: f32,
    deletion: Option<u32>,
    cursor_steps: Option<i32>,
    held_stroke: Option<ime_core::SwipeStroke>,
    // A directional key owns its original contact until lift/cancel. The
    // selection is relative to the physical DOWN, never a neighboring key.
    flick: Option<usize>,
    last_event: u64,
}
struct AdaptiveBorder {
    left_index: usize,
    edge: f32,
    max_shift: f32,
}
struct Interaction {
    swipe: crate::swipe::SwipeTracker,
    keys: Vec<LayoutKey>,
    flicks: Vec<Option<[Alternative; 5]>>,
    geometry: Vec<KeyGeometry>,
    base_geometry: Vec<KeyGeometry>,
    adaptive_borders: Vec<AdaptiveBorder>,
    pending_probabilities: Option<Vec<f32>>,
    width: f32,
    density: f32,
    popup_top: f32,
    presses: BTreeMap<i64, Press>,
    popup: Option<(i64, Popup)>,
    quick_language_request: bool,
    last_kana_tap: Option<(String, u64)>,
}
impl Interaction {
    fn deletion_units(distance: f32, density: f32) -> u32 {
        if distance < 18. * density {
            0
        } else {
            (distance / (24. * density)).ceil() as u32
        }
    }
    fn with_gap(layout: Layout, width: f32, row_height: f32, gap: f32, density: f32) -> Self {
        let base_geometry = geometry_with_gap(layout.clone(), width, row_height, gap);
        Self::with_geometry(layout, width, base_geometry, density)
    }
    fn with_geometry(
        layout: Layout,
        width: f32,
        base_geometry: Vec<KeyGeometry>,
        density: f32,
    ) -> Self {
        let keys: Vec<_> = layout.rows.into_iter().flatten().collect();
        let flicks = keys
            .iter()
            .map(crate::japanese::japanese_flick_choices)
            .collect();
        let density = if density.is_finite() {
            density.max(0.1)
        } else {
            1.
        };
        let eligible = |key: &LayoutKey| {
            key.style == KeyStyle::Character
                && key.row_span == 1
                && match &key.action {
                    LayoutAction::Input(Action::KanaKey { kana }) => {
                        kana.chars().all(ime_core::is_lexical_character)
                    }
                    LayoutAction::Input(Action::Text { text, .. }) => {
                        text.chars().count() == 1
                            && (text.chars().all(ime_core::is_lexical_character)
                                || (text.chars().all(|c| c.is_ascii_digit()) && key.label != *text))
                    }
                    _ => false,
                }
        };
        // Only the padding between adjacent painted caps is ambiguous.
        // Cache row-neighbor pairs once; the entire visible cap belongs to its key.
        // Function keys, split gaps, spacers and row-spanning keys are untouched.
        let adaptive_borders = base_geometry
            .windows(2)
            .enumerate()
            .filter_map(|(i, pair)| {
                let left = pair[0].bounds;
                let right = pair[1].bounds;
                if !eligible(&keys[i])
                    || !eligible(&keys[i + 1])
                    || left.top != right.top
                    || left.bottom != right.bottom
                    || left.right != right.left
                {
                    return None;
                }
                Some(AdaptiveBorder {
                    left_index: i,
                    edge: left.right,
                    max_shift: (COMPACT_KEYCAP_HORIZONTAL_INSET_DP * density)
                        .min((left.right - left.left).min(right.right - right.left) / 2.),
                })
            })
            .collect();
        Self {
            swipe: Default::default(),
            geometry: base_geometry.clone(),
            base_geometry,
            adaptive_borders,
            pending_probabilities: None,
            keys,
            flicks,
            width,
            density,
            popup_top: -64. * density,
            presses: BTreeMap::new(),
            popup: None,
            quick_language_request: false,
            last_kana_tap: None,
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.geometry
            .iter()
            .find(|g| {
                self.keys[g.index as usize].style != KeyStyle::Spacer && g.bounds.contains(x, y)
            })
            .map(|g| g.index as usize)
    }
    fn begin(&mut self, id: i64, x: f32, y: f32, time: u64) {
        if let Some(key) = self.hit(x, y) {
            let flick = self.flicks[key].is_some();
            if !flick
                && self.swipe.enabled
                && let LayoutAction::Input(Action::Text { text, .. }) = &self.keys[key].action
                && text.chars().count() == 1
                && text
                    .chars()
                    .all(|c| ime_core::is_lexical_character(c) || c == '\'')
            {
                self.swipe
                    .begin(id, ime_core::SwipePoint { x, y, time }, text.clone());
            }
            self.presses.insert(
                id,
                Press {
                    key,
                    // A second letter contact joins an already active swipe.
                    // It must not become an accent popup while the first lifts.
                    deadline: if flick
                        || (self.swipe.strokes.contains_key(&id) && self.swipe.moving())
                    {
                        None
                    } else {
                        Some(time.saturating_add(HOLD_MS))
                    },
                    consumed: false,
                    started: time,
                    start_x: x,
                    start_y: y,
                    deletion: None,
                    cursor_steps: None,
                    held_stroke: None,
                    flick: flick.then_some(0),
                    last_event: time,
                },
            );
            if flick && self.popup.is_none() {
                self.popup = Some((id, self.flick_popup(key, 0)));
            }
        }
    }
    fn flick_popup(&self, key: usize, selected: usize) -> Popup {
        let choices = self.flicks[key].as_ref().expect("directional key");
        let bounds = self.base_geometry[key].bounds;
        let cell = (44. * self.density).min(self.width / 3.);
        let center_x = ((bounds.left + bounds.right) / 2.)
            .clamp(1.5 * cell, (self.width - 1.5 * cell).max(1.5 * cell));
        let center_y = (bounds.top + bounds.bottom) / 2.;
        let positions = [(0., 0.), (-1., 0.), (0., -1.), (1., 0.), (0., 1.)];
        Popup {
            key_index: key as u32,
            selected: selected as u32,
            bounds: Bounds {
                left: center_x - 1.5 * cell,
                right: center_x + 1.5 * cell,
                top: center_y - 1.5 * cell,
                bottom: center_y + 1.5 * cell,
            },
            items: choices
                .iter()
                .zip(positions)
                .map(|(choice, (x, y))| PopupItem {
                    choice: choice.clone(),
                    bounds: Bounds {
                        left: center_x + (x - 0.5) * cell,
                        right: center_x + (x + 0.5) * cell,
                        top: center_y + (y - 0.5) * cell,
                        bottom: center_y + (y + 0.5) * cell,
                    },
                })
                .collect(),
        }
    }
    fn move_flick(&mut self, id: i64, x: f32, y: f32, time: u64) {
        let Some(press) = self.presses.get_mut(&id) else {
            return;
        };
        if time < press.last_event {
            return;
        }
        press.last_event = time;
        let bounds = self.base_geometry[press.key].bounds;
        let threshold = (20. * self.density)
            .min((bounds.right - bounds.left).min(bounds.bottom - bounds.top) * 0.4);
        let dx = x - press.start_x;
        let dy = y - press.start_y;
        let selected = if dx.hypot(dy) < threshold {
            0
        } else if dx.abs() > dy.abs() {
            if dx < 0. { 1 } else { 3 }
        } else if dy < 0. {
            2
        } else {
            4
        };
        let selected = if self.flicks[press.key].as_ref().unwrap()[selected]
            .label
            .is_empty()
        {
            0
        } else {
            selected
        };
        press.flick = Some(selected);
        if let Some((owner, popup)) = &mut self.popup
            && *owner == id
        {
            popup.selected = selected as u32;
        }
    }
    fn cancel(&mut self, id: i64) {
        self.presses.remove(&id);
        if self.popup.as_ref().is_some_and(|(owner, _)| *owner == id) {
            self.popup = None;
            // Only one expanded menu is painted at once. Other simultaneous
            // flicks retain independent selections/previews and take ownership
            // of the cross when its previous owner leaves.
            if let Some((owner, press)) =
                self.presses.iter().find(|(_, press)| press.flick.is_some())
            {
                self.popup = Some((*owner, self.flick_popup(press.key, press.flick.unwrap())));
            }
        }
    }
    fn resolve_queued_popup(&mut self, id: i64, time: u64) {
        // Timer callbacks may overtake already queued pointer samples. Restore
        // both taps and the original swipe history if the event predates HOLD.
        // Space's drag-opened menu does not depend on the hold deadline.
        if self.popup.as_ref().is_some_and(|(owner, _)| *owner == id)
            && self.presses.get(&id).is_some_and(|press| {
                press.flick.is_none()
                    && time.saturating_sub(press.started) < HOLD_MS
                    && self.keys[press.key].action != LayoutAction::Input(Action::Space)
            })
        {
            self.popup = None;
            let press = self.presses.get_mut(&id).unwrap();
            press.consumed = false;
            press.deadline = Some(press.started.saturating_add(HOLD_MS));
            if let Some(stroke) = press.held_stroke.take() {
                self.swipe.strokes.insert(id, stroke);
            }
        }
    }
    fn move_space(&mut self, id: i64, x: f32, y: f32) -> Vec<LayoutAction> {
        let Some(press) = self.presses.get_mut(&id) else {
            return vec![];
        };
        if press.consumed && press.cursor_steps.is_none() {
            return vec![];
        }
        let horizontal = x - press.start_x;
        let upward = press.start_y - y;
        if press.cursor_steps.is_none() && upward >= 24. * self.density && upward > horizontal.abs()
        {
            press.consumed = true;
            press.deadline = None;
            // The native scene owns the broad dialog and this contact after
            // activation; do not synthesize a narrow alternative-key popup.
            self.quick_language_request = true;
            return vec![LayoutAction::LanguagePicker];
        }
        // Once cursor scrubbing starts it owns the contact until up/cancel.
        // The departure threshold only rejects gestures that have not activated.
        if press.cursor_steps.is_none() && (y - press.start_y).abs() > 96. * self.density {
            press.consumed = true;
            press.deadline = None;
            return vec![];
        }
        let distance = x - press.start_x;
        if press.cursor_steps.is_none() && distance.abs() < 18. * self.density {
            return vec![];
        }
        // Taffy legitimately produces fractional origins. Adding an exact drag
        // step to one can round a few ulps below the integer after subtraction.
        let normalized = distance / (12. * self.density);
        let steps = (normalized + normalized.signum() * 0.00001).trunc() as i32;
        let delta = steps - press.cursor_steps.unwrap_or(0);
        press.cursor_steps = Some(steps);
        press.consumed = true;
        press.deadline = None;
        if delta == 0 {
            vec![]
        } else {
            vec![LayoutAction::MoveTextCursor { delta }]
        }
    }
    fn snapshot(&mut self, mut actions: Vec<LayoutAction>) -> InteractionUpdate {
        if actions.iter().any(|action| {
            !matches!(
                action,
                LayoutAction::Input(Action::KanaKey { .. } | Action::MoveCursor { delta: 0 })
            )
        }) {
            self.last_kana_tap = None;
        }

        // Predictions arriving while fingers are down are queued, not discarded.
        // Apply the latest one only AFTER resolving the lift against frozen areas.
        if self.presses.is_empty()
            && self.popup.is_none()
            && let Some(probabilities) = self.pending_probabilities.take()
        {
            adapt_geometry(self, &probabilities);
        }
        // All command paths (including timers and space scrubbing) retire held
        // contacts after the command. Their later moves/lifts cannot start a word.
        if actions.iter().any(|a| {
            matches!(a, LayoutAction::Input(_))
                && !matches!(
                    a,
                    LayoutAction::Input(Action::Swipe { .. } | Action::CancelSwipe { .. })
                )
        }) {
            let ids: Vec<_> = self.swipe.strokes.keys().copied().collect();
            for id in ids {
                if let Some(press) = self.presses.get_mut(&id) {
                    press.consumed = true;
                    press.deadline = None;
                }
                actions.extend(self.swipe.cancel(id).map(LayoutAction::Input));
            }
        }
        InteractionUpdate {
            pressed: self.presses.values().map(|p| p.key as u32).collect(),
            previews: self.presses.values().filter(|p| !p.consumed && (p.flick.is_some()
                || matches!(&self.keys[p.key].action,LayoutAction::Input(Action::Text {text,..}) if !text.is_empty()))).map(|p| {
                let key=&self.keys[p.key];let bounds=self.base_geometry[p.key].bounds;
                let width=(60.*self.density).min(self.width);
                let left=((bounds.left+bounds.right-width)/2.).clamp(0.,(self.width-width).max(0.));
                let label=p.flick.and_then(|selected|self.flicks[p.key].as_ref().map(|choices|choices[selected].label.clone()))
                    .filter(|label|!label.is_empty()).unwrap_or_else(||key.label.clone());
                KeyPreview {key_index:p.key as u32,label,bounds:Bounds {left,right:left+width,top:bounds.top-64.*self.density,bottom:bounds.top-4.*self.density}}
            }).collect(),
            popup: self.popup.as_ref().map(|(_, p)| p.clone()),
            quick_language:std::mem::take(&mut self.quick_language_request),
            actions,
            wake_at: self.presses.values().filter_map(|p| p.deadline).min(),
            trails: self.swipe.strokes.values().filter(|s| s.sliding).cloned().collect(),
        }
    }
    fn popup(&self, key: usize) -> Popup {
        let choices = &self.keys[key].alternatives;
        let bounds = self.base_geometry[key].bounds;
        // Keep short menus as the same preview pill. Longer menus wrap before
        // their targets become smaller than 40 dp; never squeeze an entire
        // script's vowel signs into one unreadable row.
        let preview_height = 60. * self.density;
        let max_columns =
            (((self.width - preview_height) / (40. * self.density)).floor() as usize + 1).max(1);
        let columns = choices.len().min(max_columns).max(1);
        let rows = choices.len().div_ceil(columns);
        let cell = if columns > 1 {
            (44. * self.density).min((self.width - preview_height).max(1.) / (columns - 1) as f32)
        } else {
            44. * self.density
        };
        let padding = (preview_height - cell) / 2.;
        let height = rows as f32 * cell + 2. * padding;
        let width = columns as f32 * cell + 2. * padding;
        let center = (
            (bounds.left + bounds.right) / 2.,
            (bounds.top + bounds.bottom) / 2.,
        );
        let left = (center.0 - padding - cell / 2.).clamp(0., (self.width - width).max(0.));
        // The host supplies its usable top edge in grid coordinates. Keep
        // interactive choices inside that edge; decorative key previews can
        // extend farther into the transparent preview margin.
        let top = (bounds.top - height - 4. * self.density).max(self.popup_top);
        let cells: Vec<_> = (0..choices.len())
            .map(|i| {
                let x = left + padding + (i % columns) as f32 * cell;
                let y = top + padding + (rows - 1 - i / columns) as f32 * cell;
                Bounds {
                    left: x,
                    right: x + cell,
                    top: y,
                    bottom: y + cell,
                }
            })
            .collect();
        let selected = cells
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let distance = |r: &Bounds| {
                    (center.0 - (r.left + r.right) / 2.).powi(2)
                        + (center.1 - (r.top + r.bottom) / 2.).powi(2)
                };
                distance(a).total_cmp(&distance(b))
            })
            .map_or(0, |(i, _)| i);
        let mut ordered = choices.clone();
        ordered.swap(0, selected);
        Popup {
            key_index: key as u32,
            bounds: Bounds {
                left,
                right: left + width,
                top,
                bottom: top + height,
            },
            selected: selected as u32,
            items: ordered
                .into_iter()
                .zip(cells)
                .map(|(choice, bounds)| PopupItem { choice, bounds })
                .collect(),
        }
    }
    fn advance(&mut self, time: u64) -> Vec<LayoutAction> {
        let ready = self
            .presses
            .iter()
            .filter(|(_, p)| p.deadline.is_some_and(|d| d <= time))
            .map(|(id, p)| (*id, p.key))
            .collect::<Vec<_>>();
        let mut actions = vec![];
        for (id, key) in ready {
            let action = &self.keys[key].action;
            let repeat = matches!(
                action,
                LayoutAction::Input(Action::Delete | Action::MoveCursor { .. })
                    | LayoutAction::MoveTextCursor { .. }
            );
            let mut consumed = true;
            if repeat {
                actions.push(action.clone());
            } else if matches!(
                action,
                LayoutAction::Input(Action::Space) | LayoutAction::Language
            ) {
                actions.push(LayoutAction::LanguagePicker);
            } else if !self.keys[key].alternatives.is_empty() {
                if self.popup.is_none() {
                    self.popup = Some((id, self.popup(key)));
                } else {
                    consumed = false;
                }
            } else if matches!(action, LayoutAction::Page(Page::Symbols)) {
                actions.push(LayoutAction::Emoji);
            } else {
                consumed = false;
            }
            if consumed {
                if self.popup.as_ref().is_some_and(|(owner, _)| *owner == id) {
                    // A stationary, unpublished stroke is cheap to retain until
                    // UP confirms whether this was physically a hold or a tap.
                    self.presses.get_mut(&id).unwrap().held_stroke =
                        self.swipe.strokes.get(&id).cloned();
                }
                actions.extend(self.swipe.cancel(id).map(LayoutAction::Input));
            }
            let press = self.presses.get_mut(&id).unwrap();
            press.consumed = consumed;
            let interval = if time.saturating_sub(press.started) >= 3000 {
                25
            } else if time.saturating_sub(press.started) >= 1500 {
                35
            } else {
                REPEAT_MS
            };
            press.deadline = repeat.then(|| time.saturating_add(interval));
        }
        actions
    }
    fn pointer(&mut self, event: PointerEvent) -> InteractionUpdate {
        if let PointerEvent::Down { id, x, y, .. }
        | PointerEvent::Move { id, x, y, .. }
        | PointerEvent::Up { id, x, y, .. } = event
            && (!x.is_finite() || !y.is_finite())
        {
            return self.pointer(PointerEvent::Cancel { id });
        }
        let time = match event {
            PointerEvent::Down { time, .. }
            | PointerEvent::Move { time, .. }
            | PointerEvent::Up { time, .. } => Some(time),
            PointerEvent::Cancel { .. } => None,
        };
        // Release/cancellation and a slide take precedence over a repeat deadline.
        // Otherwise a delayed move event can erase a character before selecting text.
        let mut actions = vec![];
        if let PointerEvent::Move { id, time, .. } | PointerEvent::Up { id, time, .. } = event {
            self.resolve_queued_popup(id, time);
        }
        match event {
            PointerEvent::Down { id, x, y, time } => {
                actions.extend(self.swipe.cancel(id).map(LayoutAction::Input));
                self.cancel(id);
                self.begin(id, x, y, time);
            }
            PointerEvent::Move { id, x, y, time } => {
                if self
                    .presses
                    .get(&id)
                    .is_some_and(|press| press.flick.is_some())
                {
                    self.move_flick(id, x, y, time);
                    actions.extend(self.advance(time));
                    return self.snapshot(actions);
                }
                if self.swipe.strokes.contains_key(&id) {
                    let press = &self.presses[&id];
                    let bounds = self.base_geometry[press.key].bounds;
                    self.swipe.record(
                        id,
                        ime_core::SwipePoint { x, y, time },
                        (bounds.right - bounds.left) * 0.55,
                    );
                    if self.swipe.moving() {
                        for (pointer, press) in &mut self.presses {
                            if self.swipe.strokes.contains_key(pointer) {
                                press.deadline = None;
                            }
                        }
                        if let Some(key) = self.hit(x, y)
                            && matches!(&self.keys[key].action, LayoutAction::Input(Action::Text { text, .. })
                                if text.chars().all(ime_core::is_lexical_character))
                        {
                            self.presses.get_mut(&id).unwrap().key = key;
                        }
                        actions
                            .extend(self.swipe.frame(None, time, false).map(LayoutAction::Input));
                    }
                    actions.extend(self.advance(time));
                    return self.snapshot(actions);
                }
                if self.presses.get(&id).is_some_and(|p| {
                    p.consumed
                        && matches!(
                            self.keys[p.key].action,
                            LayoutAction::Input(Action::Text { .. })
                        )
                }) && self.popup.as_ref().is_none_or(|(owner, _)| *owner != id)
                {
                    return self.snapshot(actions);
                }
                if self.presses.get(&id).is_some_and(|press| {
                    self.keys[press.key].action == LayoutAction::Input(Action::Space)
                }) {
                    actions.extend(self.move_space(id, x, y));
                    actions.extend(self.advance(time));
                    return self.snapshot(actions);
                }
                if let Some(press) = self.presses.get_mut(&id)
                    && self.keys[press.key].action == LayoutAction::Input(Action::Delete)
                {
                    if (y - press.start_y).abs() > 96. * self.density {
                        if press.deletion.is_some() {
                            actions.push(LayoutAction::CancelSwipeDeletion);
                        }
                        self.cancel(id);
                    } else {
                        let distance = press.start_x - x;
                        if press.deletion.is_some() || distance >= 18. * self.density {
                            let units = Self::deletion_units(distance, self.density);
                            if press.deletion != Some(units) {
                                actions.push(LayoutAction::PreviewSwipeDeletion { units });
                            }
                            press.deletion = Some(units);
                            press.consumed = true;
                            press.deadline = None;
                        }
                    }
                    actions.extend(self.advance(time));
                    return self.snapshot(actions);
                }
                if let Some((owner, popup)) = &mut self.popup
                    && *owner == id
                {
                    popup.select_nearest(x, y);
                } else if self.presses.get(&id).map(|p| p.key) != self.hit(x, y) {
                    self.cancel(id);
                    self.begin(id, x, y, time);
                }
            }
            PointerEvent::Up { id, x, y, time } => {
                if let Some(press) = self.presses.get(&id).filter(|press| press.flick.is_some()) {
                    let valid =
                        time >= press.started && time >= press.last_event && !press.consumed;
                    self.move_flick(id, x, y, time);
                    if valid {
                        let press = &self.presses[&id];
                        let mut action = self.flicks[press.key].as_ref().unwrap()
                            [press.flick.unwrap()]
                        .action
                        .clone();
                        if let LayoutAction::Input(Action::Text {
                            x: at_x, y: at_y, ..
                        }) = &mut action
                        {
                            *at_x = x as i32;
                            *at_y = y as i32;
                        }
                        if let LayoutAction::Input(Action::KanaKey { kana }) = &action {
                            if self.last_kana_tap.as_ref().is_some_and(|(previous, at)| {
                                previous == kana
                                    && time.saturating_sub(*at) >= KANA_CYCLE_TIMEOUT_MS
                            }) {
                                // Confirm the previous toggle chunk without
                                // moving the document or composition cursor.
                                actions.push(LayoutAction::Input(Action::MoveCursor { delta: 0 }));
                            }
                            self.last_kana_tap = Some((kana.clone(), time));
                        }
                        actions.push(action);
                    }
                    self.cancel(id);
                    actions.extend(self.advance(time));
                    return self.snapshot(actions);
                }
                if self.swipe.strokes.contains_key(&id) {
                    let bounds = self.base_geometry[self.presses[&id].key].bounds;
                    self.swipe.record(
                        id,
                        ime_core::SwipePoint { x, y, time },
                        (bounds.right - bounds.left) * 0.55,
                    );
                    let mut stroke = self.swipe.strokes.remove(&id).unwrap();
                    stroke.finished = true;
                    if time < stroke.points.last().unwrap().time
                        || (!stroke.sliding && self.hit(x, y).is_none())
                    {
                        self.swipe.strokes.insert(id, stroke);
                        actions.extend(self.swipe.cancel(id).map(LayoutAction::Input));
                        self.cancel(id);
                        return self.snapshot(actions);
                    }
                    if !stroke.sliding
                        && let Some(key) = self.hit(x, y)
                        && let LayoutAction::Input(Action::Text { text, .. }) =
                            &self.keys[key].action
                        && text.chars().all(ime_core::is_lexical_character)
                    {
                        stroke.text = text.clone();
                    }
                    // A stationary lift still needs its end timestamp (dwell evidence).
                    stroke.points.push(ime_core::SwipePoint { x, y, time });
                    self.cancel(id);
                    actions.extend(
                        self.swipe
                            .frame(Some(stroke), time, true)
                            .map(LayoutAction::Input),
                    );
                    return self.snapshot(actions);
                }
                if self.presses.get(&id).is_some_and(|press| {
                    self.keys[press.key].action == LayoutAction::Input(Action::Space)
                }) {
                    actions.extend(self.move_space(id, x, y));
                }
                if let Some(press) = self.presses.remove(&id) {
                    if self.keys[press.key].action == LayoutAction::Input(Action::Delete) {
                        let units = Self::deletion_units(press.start_x - x, self.density);
                        let cancelled =
                            (y - press.start_y).abs() > 96. * self.density || units == 0;
                        if press.deletion.is_some() || units > 0 {
                            if !cancelled && press.deletion != Some(units) {
                                actions.push(LayoutAction::PreviewSwipeDeletion { units });
                            }
                            actions.push(if !cancelled {
                                LayoutAction::CommitSwipeDeletion
                            } else {
                                LayoutAction::CancelSwipeDeletion
                            });
                        } else if !press.consumed && self.geometry[press.key].bounds.contains(x, y)
                        {
                            actions.push(LayoutAction::Input(Action::Delete));
                        }
                    } else if self.popup.as_ref().is_some_and(|(owner, _)| *owner == id) {
                        let (_, mut popup) = self.popup.take().unwrap();
                        popup.select_nearest(x, y);
                        let active_area = Bounds {
                            left: -24. * self.density,
                            right: self.width + 24. * self.density,
                            top: popup.bounds.top - 24. * self.density,
                            bottom: self.geometry[press.key]
                                .bounds
                                .bottom
                                .max(popup.bounds.bottom)
                                + 24. * self.density,
                        };
                        if active_area.contains(x, y) {
                            actions
                                .push(popup.items[popup.selected as usize].choice.action.clone());
                        }
                    } else if !press.consumed
                        && let Some(key) = self.hit(x, y)
                    {
                        let mut action = self.keys[key].action.clone();
                        if let LayoutAction::Input(Action::Text {
                            x: at_x, y: at_y, ..
                        }) = &mut action
                        {
                            *at_x = x as i32;
                            *at_y = y as i32;
                        }
                        actions.push(action);
                    }
                }
            }
            PointerEvent::Cancel { id } => {
                actions.extend(self.swipe.cancel(id).map(LayoutAction::Input));
                if self.presses.get(&id).is_some_and(|p| p.deletion.is_some()) {
                    actions.push(LayoutAction::CancelSwipeDeletion);
                }
                self.cancel(id);
            }
        }
        if let Some(time) = time {
            actions.extend(self.advance(time));
        }
        self.snapshot(actions)
    }
}

/// Separate from decoder state: layout interaction never blocks on dictionary or speech work.
pub struct KeyboardInteraction {
    inner: Mutex<Interaction>,
}
impl KeyboardInteraction {
    /// Upper edge of the host's interactive viewport, in grid coordinates.
    pub fn with_popup_top(mut self, top: f32) -> Self {
        if top.is_finite() {
            self.inner.get_mut().unwrap().popup_top = top;
        }
        self
    }
    /// Configure the painter's horizontal cap inset before using this keyboard.
    /// Tablets and specialized layouts paint different padding from compact keys.
    pub fn with_keycap_inset(mut self, horizontal_inset: f32) -> Self {
        let inner = self.inner.get_mut().unwrap();
        let inset = if horizontal_inset.is_finite() {
            horizontal_inset.max(0.)
        } else {
            0.
        };
        for border in &mut inner.adaptive_borders {
            let left = inner.base_geometry[border.left_index].bounds;
            let right = inner.base_geometry[border.left_index + 1].bounds;
            border.max_shift =
                inset.min((left.right - left.left).min(right.right - right.left) / 2.);
        }
        self
    }
    pub fn new(layout: Layout, width: f32, row_height: f32, split: bool, density: f32) -> Self {
        Self::with_gap(
            layout,
            width,
            row_height,
            if split { width * 0.12 } else { 0. },
            density,
        )
    }
    pub fn with_gap(layout: Layout, width: f32, row_height: f32, gap: f32, density: f32) -> Self {
        Self {
            inner: Mutex::new(Interaction::with_gap(
                layout, width, row_height, gap, density,
            )),
        }
    }
    pub fn with_row_heights(
        layout: Layout,
        width: f32,
        row_heights: &[f32],
        gap: f32,
        density: f32,
    ) -> Self {
        let geometry = geometry_with_row_heights(layout.clone(), width, row_heights, gap);
        Self {
            inner: Mutex::new(Interaction::with_geometry(layout, width, geometry, density)),
        }
    }
    pub fn with_spanning_space(
        layout: Layout,
        width: f32,
        row_height: f32,
        gap: f32,
        density: f32,
    ) -> Self {
        let geometry = geometry_with_spanning_space(layout.clone(), width, row_height, gap);
        Self {
            inner: Mutex::new(Interaction::with_geometry(layout, width, geometry, density)),
        }
    }
    pub fn geometry(&self) -> Vec<KeyGeometry> {
        self.inner.lock().unwrap().geometry.clone()
    }
    /// Case changes update native labels/actions without rebuilding Taffy or
    /// cancelling other fingers. A real topology/control change is rejected.
    pub fn update_case(&self, layout: Layout) -> bool {
        let turkish = layout.locale.id.language.as_str() == "tr";
        let fold = |text: &str| {
            if turkish {
                text.chars()
                    .flat_map(|c| match c {
                        'I' => vec!['ı'],
                        'İ' => vec!['i'],
                        _ => c.to_lowercase().collect(),
                    })
                    .collect::<String>()
            } else {
                text.to_lowercase()
            }
        };
        let keys: Vec<_> = layout.rows.into_iter().flatten().collect();
        let mut inner = self.inner.lock().unwrap();
        if keys.len() != inner.keys.len()
            || keys.iter().zip(&inner.keys).any(|(a, b)| {
                a.width != b.width
                    || a.row_span != b.row_span
                    || a.style != b.style
                    || match (&a.action, &b.action) {
                        (
                            LayoutAction::Input(Action::Text { text: a, .. }),
                            LayoutAction::Input(Action::Text { text: b, .. }),
                        ) => fold(a) != fold(b),
                        (a, b) => a != b,
                    }
            })
        {
            return false;
        }
        inner.flicks = keys
            .iter()
            .map(crate::japanese::japanese_flick_choices)
            .collect();
        inner.keys = keys;
        true
    }
    pub fn set_swipe_enabled(&self, enabled: bool) {
        self.inner.lock().unwrap().swipe.enabled = enabled;
    }
    /// Move shared edges within painted-cap padding, never across a visible key.
    /// Freeze during any active gesture so a prediction cannot move a key out
    /// from under a finger.
    pub fn set_probabilities(&self, probabilities: Vec<f32>) -> Vec<KeyGeometry> {
        let mut inner = self.inner.lock().unwrap();
        adapt_geometry(&mut inner, &probabilities);
        inner.geometry.clone()
    }
    /// Update native hit regions without serializing every key back to the UI.
    pub fn update_probabilities(&self, probabilities: Vec<f32>) {
        adapt_geometry(&mut self.inner.lock().unwrap(), &probabilities);
    }
    pub fn pointer(&self, event: PointerEvent) -> InteractionUpdate {
        self.inner.lock().unwrap().pointer(event)
    }
    pub fn advance(&self, time: u64) -> InteractionUpdate {
        let mut inner = self.inner.lock().unwrap();
        let actions = inner.advance(time);
        inner.snapshot(actions)
    }
    pub fn cancel_all(&self) -> InteractionUpdate {
        let mut inner = self.inner.lock().unwrap();
        let mut actions = if inner.presses.values().any(|p| p.deletion.is_some()) {
            vec![LayoutAction::CancelSwipeDeletion]
        } else {
            vec![]
        };
        let pointers: Vec<_> = inner.swipe.strokes.keys().copied().collect();
        for id in pointers {
            actions.extend(inner.swipe.cancel(id).map(LayoutAction::Input));
        }
        inner.presses.clear();
        inner.popup = None;
        inner.snapshot(actions)
    }
}

fn adapt_geometry(inner: &mut Interaction, probabilities: &[f32]) {
    if !inner.presses.is_empty() || inner.popup.is_some() {
        inner.pending_probabilities = Some(probabilities.to_vec());
        return;
    }
    inner.pending_probabilities = None;
    let probability = |index: usize| {
        probabilities
            .get(index)
            .copied()
            .filter(|p| p.is_finite())
            .unwrap_or(0.)
            .clamp(0., 1.)
    };
    let Interaction {
        geometry,
        base_geometry,
        adaptive_borders,
        ..
    } = inner;
    geometry.clone_from(base_geometry);
    for border in adaptive_borders {
        let i = border.left_index;
        let left = probability(i);
        let right = probability(i + 1);
        // A bounded likelihood-contrast model. The 2% neutral mass prevents tiny
        // low-confidence priors from taking over an edge. One multiply/divide per
        // border on prediction updates; no inference or allocation on hit tests.
        let shift = border.max_shift * (left - right) / (left + right + 0.02);
        let edge = border.edge + shift;
        geometry[i].bounds.right = edge;
        geometry[i + 1].bounds.left = edge;
    }
}
