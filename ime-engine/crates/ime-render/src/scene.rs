use crate::{
    motion::{Fling, Spring},
    *,
};
use ime_core::{Action, SwipeStroke};
use ime_layout::{
    Arrangement, Bounds, FormFactor, InteractionUpdate, KeyGeometry, KeyStyle, KeyboardInteraction,
    Layout, LayoutAction, PointerEvent, resolve_layout_for_form,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
mod animation;
mod commands;
mod geometry;
mod picker_motion;
mod pointer;
use picker_motion::PickerMotion;
mod semantics;

pub use geometry::*;
use geometry::{
    allows_glide, emoji_browse_frame, expand_language_frame, native_interaction, native_layout,
    presentation_configuration,
};

// Kana12 is a physical row group: all five directions share one hit area.
// Keep every kana in the engine's geometry filter, then sum their priors here.
fn prediction_characters(key: &ime_layout::LayoutKey, locale: &str) -> Vec<char> {
    match &key.action {
        LayoutAction::Input(Action::KanaKey { kana }) => {
            let mut characters: Vec<_> = ime_layout::japanese::japanese_flick_choices(key)
                .into_iter()
                .flatten()
                .flat_map(|choice| choice.label.chars().collect::<Vec<_>>())
                .collect();
            if characters.is_empty() {
                characters.extend(kana.chars());
            }
            characters.sort_unstable();
            characters.dedup();
            characters
        }
        LayoutAction::Input(Action::Text { text, .. }) => text
            .chars()
            .next()
            .and_then(|c| {
                if locale == "tr" && c == 'I' {
                    Some('ı')
                } else {
                    c.to_lowercase().next()
                }
            })
            .into_iter()
            .collect(),
        LayoutAction::Input(Action::Space) => vec![' '],
        _ => Vec::new(),
    }
}
static NEXT_INPUT: AtomicU64 = AtomicU64::new(1);
struct NativeRequest {
    generation: i64,
    request: ime_engine::Request,
}
static NEXT_INPUT_OWNER: AtomicU64 = AtomicU64::new(1);
#[derive(Default)]
struct InputRegistry {
    requests: HashMap<u64, NativeRequest>,
    token_owners: HashMap<u64, u64>,
    owner_tokens: HashMap<u64, HashSet<u64>>,
}
impl InputRegistry {
    fn insert_owned(&mut self, token: u64, owner: u64, request: NativeRequest) {
        self.remove(&token);
        self.requests.insert(token, request);
        self.token_owners.insert(token, owner);
        self.owner_tokens.entry(owner).or_default().insert(token);
    }
    fn remove(&mut self, token: &u64) -> Option<NativeRequest> {
        let request = self.requests.remove(token)?;
        if let Some(owner) = self.token_owners.remove(token)
            && let Some(tokens) = self.owner_tokens.get_mut(&owner)
        {
            tokens.remove(token);
            if tokens.is_empty() {
                self.owner_tokens.remove(&owner);
            }
        }
        Some(request)
    }
    fn retire_owner(&mut self, owner: u64) {
        if let Some(tokens) = self.owner_tokens.remove(&owner) {
            for token in tokens {
                self.requests.remove(&token);
                self.token_owners.remove(&token);
            }
        }
    }
    #[cfg(test)]
    fn insert(&mut self, token: u64, request: NativeRequest) {
        self.insert_owned(token, 0, request);
    }
    #[cfg(test)]
    fn get(&self, token: &u64) -> Option<&NativeRequest> {
        self.requests.get(token)
    }
    #[cfg(test)]
    fn contains_key(&self, token: &u64) -> bool {
        self.requests.contains_key(token)
    }
}
static INPUTS: OnceLock<Mutex<InputRegistry>> = OnceLock::new();
fn inputs() -> &'static Mutex<InputRegistry> {
    INPUTS.get_or_init(Mutex::default)
}

/// Retire superseded pending UI work without touching either decoder namespace.
#[uniffi::export]
pub fn discard_native_input(token: u64) {
    inputs().lock().unwrap().remove(&token);
}

#[cfg(test)]
mod discarded_input_tests {
    use super::*;
    #[test]
    fn discarding_a_pending_token_is_idempotent_and_cannot_consume_its_neighbor() {
        let first = NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
        let next = NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
        for token in [first, next] {
            inputs().lock().unwrap().insert(
                token,
                NativeRequest {
                    generation: -41,
                    request: ime_engine::Request::Input {
                        action: Action::text("private query"),
                    },
                },
            );
        }
        discard_native_input(first);
        discard_native_input(first);
        let mut pending = inputs().lock().unwrap();
        assert!(!pending.contains_key(&first));
        assert_eq!(pending.remove(&next).unwrap().generation, -41);
    }
}

#[uniffi::export]
pub fn apply_native_configuration(
    token: u64,
    engine: Arc<ime_engine::SharedInputEngine>,
    generation: i64,
) -> Result<(), SurfaceError> {
    let request = inputs()
        .lock()
        .unwrap()
        .remove(&token)
        .ok_or(SurfaceError::StaleInput)?;
    if request.generation != generation {
        return Ok(());
    }
    engine
        .request(request.request)
        .map(|_| ())
        .map_err(|error| SurfaceError::Rendering {
            reason: error.to_string(),
        })
}

#[uniffi::export]
pub fn process_native_editor_input(
    token: u64,
    engine: Arc<ime_engine::SharedInputEngine>,
    generation: i64,
) -> Result<ime_core::EditorUpdate, SurfaceError> {
    let Some(request) = inputs().lock().unwrap().remove(&token) else {
        return Ok(ime_core::EditorUpdate {
            generation,
            ..Default::default()
        });
    };
    if request.generation != generation {
        return Ok(ime_core::EditorUpdate {
            generation,
            ..Default::default()
        });
    }
    engine
        .editor_request(request.request)
        .map_err(|error| SurfaceError::Rendering {
            reason: error.to_string(),
        })
}

#[derive(Clone, Debug)]
pub struct Burst {
    pub id: u64,
    pub key: usize,
    pub bounds: Bounds,
    pub preview: Option<ime_layout::KeyPreview>,
    pub started: u64,
    pub duration: u64,
    pub released: Option<u64>,
}
impl Burst {
    pub fn ripple_sample(&self, now: u64, scale: f32) -> Option<crate::ripple::Sample> {
        crate::ripple::Ripple {
            control: self.key as u32,
            geometry_id: crate::ui::ControlId(self.id),
            pointer: 0,
            hotspot: (0.5, 0.5),
            started: self.started,
            released: self.released,
        }
        .sample(now, scale)
    }
}

#[derive(Clone, Debug)]
pub struct VisualTrail {
    pub stroke: SwipeStroke,
    pub ended: Option<u64>,
    pub moved_at: u64,
}
#[derive(Clone, Debug)]
pub struct UiGesture {
    pub pointer: i64,
    pub node: Option<u32>,
    pub control: Option<crate::ui::ControlId>,
    pub prediction: bool,
    pub start: (f32, f32),
    pub last: (f32, f32),
    pub time: u64,
    pub last_time: u64,
    pub horizontal: bool,
    pub uses_candidates: bool,
    pub scrollable: bool,
    pub moved: bool,
    pub long_fired: bool,
    pub velocity: f32,
}

#[derive(Clone, Debug)]
pub struct DocumentGesture {
    pointer: i64,
    start: (f32, f32),
    last: (f32, f32),
    at: u64,
    anchor: u32,
    moved: bool,
    selecting: bool,
}

pub enum Notification {
    Layout(LayoutAction),
    Swipe(u64, Vec<SwipeSummary>),
    Ui(UiCommand),
    Delete(bool),
    Popup,
    Semantics,
    Dirty,
    EngineConfiguration(u64),
}

#[derive(Clone)]
pub struct DrawScene {
    pub emoji: crate::emoji::PickerView,
    pub picker_motion: PickerMotion,
    pub quick_emoji: Arc<Vec<SurfaceEmoji>>,
    pub document: Option<DocumentSnapshot>,
    pub config: Arc<SurfaceConfiguration>,
    pub layout: Arc<Layout>,
    pub content: Arc<SurfaceContent>,
    pub engine: Arc<ime_core::Update>,
    pub geometry: Arc<Vec<KeyGeometry>>,
    pub hit_geometry: Option<Vec<KeyGeometry>>,
    pub frame: FrameLayout,
    pub controls: Arc<crate::ui::ControlFrame>,
    pub ui_ripples: VecDeque<crate::ripple::Ripple>,
    pub back_progress: f32,
    pub touch: InteractionUpdate,
    pub bursts: VecDeque<Burst>,
    pub trails: Vec<VisualTrail>,
    pub color_amounts: Vec<f32>,
    pub expanded: f32,
    pub undo_reveal: f32,
    pub correction_reveal: f32,
    pub inline_emoji_reveal: [f32; 4],
    pub candidate_scroll: f32,
    pub panel_scroll: f32,
    pub language_picker: bool,
    pub quick_language: bool,
    pub language_hover: Option<usize>,
    pub japanese_modes: bool,
    pub candidate_menu: Option<String>,
    pub clipboard_edit: Option<(Option<String>, String)>,
    pub selected_clipboard: Vec<String>,
    pub emoji_variants: Option<SurfaceEmoji>,
    pub emoji_variant_anchor: Option<Bounds>,
    pub resize_scale: f32,
    pub layout_instance: u64,
    pub epoch: u64,
    pub semantics_epoch: u64,
    pub swiping: bool,
    pub swipe_generation: u64,
}
impl Notification {
    pub fn deliver(self, listener: &dyn SurfaceListener) {
        match self {
            Self::Layout(action) => listener.layout_action(action),
            Self::Swipe(token, strokes) => listener.native_swipe(token, strokes),
            Self::Ui(command) => listener.ui_command(command),
            Self::Delete(held) => listener.delete_held(held),
            Self::Popup => listener.popup_selection(),
            Self::Semantics => listener.semantics_changed(),
            Self::EngineConfiguration(token) => listener.engine_configuration(token),
            Self::Dirty => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpaceLanguageContact {
    pointer: i64,
    start: (f32, f32),
    last: (f32, f32),
    opened: bool,
    moved: bool,
}

pub struct Scene {
    pub emoji_picker: Arc<EmojiPicker>,
    layout_request: ime_layout::LayoutRequest,
    emoji_browsing: bool,
    picker_motion: PickerMotion,
    quick_emoji: Arc<Vec<SurfaceEmoji>>,
    pub document: Option<Arc<Document>>,
    pub document_hit: DocumentHitMap,
    pub document_gesture: Option<DocumentGesture>,
    pub document_blink: u64,
    pub config: Arc<SurfaceConfiguration>,
    pub layout: Arc<Layout>,
    pub content: Arc<SurfaceContent>,
    pub engine: Arc<ime_core::Update>,
    pub frame: FrameLayout,
    pub geometry: Arc<Vec<KeyGeometry>>,
    pub interaction: KeyboardInteraction,
    pub controls: Arc<crate::ui::ControlFrame>,
    pub resize_drag: Option<crate::ui::ResizeDrag>,
    pub resize_commit: Option<(f32, u64)>,
    pub prediction_drag: Option<crate::ui::ProgressDrag>,
    pub ui_ripples: crate::ripple::Ripples,
    pub back_progress: Spring,
    pub touch: InteractionUpdate,
    pub bursts: VecDeque<Burst>,
    pub trails: Vec<VisualTrail>,
    pub colors: Vec<Spring>,
    pub layout_instance: u64,
    pub epoch: u64,
    pub semantics_epoch: u64,
    pub expanded: Spring,
    undo_reveal: Spring,
    correction_reveal: Spring,
    inline_emoji_reveal: [Spring; 4],
    pub candidate_scroll: f32,
    pub panel_scroll: f32,
    pub language_picker: bool,
    pub quick_language: bool,
    pub language_hover: Option<usize>,
    pub japanese_modes: bool,
    pub candidate_menu: Option<String>,
    pub clipboard_edit: Option<(Option<String>, String)>,
    pub selected_clipboard: Vec<String>,
    pub emoji_variants: Option<SurfaceEmoji>,
    pub emoji_variant_anchor: Option<Bounds>,
    pub resize_scale: f32,
    pub ui_nodes: Vec<(SemanticNode, UiCommand)>,
    pub last_frame: u64,
    pub engine_revision: u64,
    pub context_candidates: Vec<ime_core::Candidate>,
    pub base_engine: Arc<ime_core::Update>,
    pub held_ui: Option<UiGesture>,
    pub drag_started: bool,
    pub space_language: Option<SpaceLanguageContact>,
    pub keyboard_height: f32,
    pub candidate_limit: f32,
    pub panel_limit: f32,
    pub scroll_fling: Option<Fling>,
    pub scroll_candidates: bool,
    input_owner: u64,
    next_burst: u64,
    pub swiping: bool,
    pub swipe_generation: u64,
}
impl Scene {
    fn issue_input(&mut self, request: ime_engine::Request) -> u64 {
        let token = NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
        inputs().lock().unwrap().insert_owned(
            token,
            self.input_owner,
            NativeRequest {
                generation: self.config.editor_generation,
                request,
            },
        );
        token
    }
    pub fn geometry_request(&mut self) -> Notification {
        let keys: Vec<_> = self.layout.rows.iter().flatten().collect();
        let geometry = ime_prediction::KeyboardGeometry {
            keys: self
                .geometry
                .iter()
                .flat_map(|g| {
                    prediction_characters(
                        keys[g.index as usize],
                        self.layout.locale.id.language.as_str(),
                    )
                    .into_iter()
                    .map(move |character| ime_prediction::KeyGeometry {
                        key: ime_engine::keys::Key::from_char(character),
                        x: g.bounds.left,
                        y: g.bounds.top,
                        width: g.bounds.right - g.bounds.left,
                        height: g.bounds.bottom - g.bounds.top,
                    })
                })
                .collect(),
        };
        if self.emoji_searching() {
            self.emoji_picker
                .request(ime_engine::Request::Geometry { geometry });
            return Notification::Dirty;
        }
        let token = self.issue_input(ime_engine::Request::Geometry { geometry });
        Notification::EngineConfiguration(token)
    }
    pub fn snapshot(&self) -> DrawScene {
        let config = if self.emoji_searching() {
            Arc::new(self.picker_configuration(&self.config))
        } else {
            self.config.clone()
        };
        DrawScene {
            emoji: self.emoji_picker.view(),
            picker_motion: self.picker_motion,
            quick_emoji: self.quick_emoji.clone(),
            document: self.document.as_ref().map(|d| d.snapshot()),
            config,
            layout: self.layout.clone(),
            content: self.content.clone(),
            engine: if self.emoji_searching() {
                self.emoji_picker.view().update
            } else {
                self.engine.clone()
            },
            geometry: self.geometry.clone(),
            hit_geometry: if self.config.style.hit_borders {
                Some(self.interaction.geometry())
            } else {
                None
            },
            frame: self.frame,
            controls: self
                .controls
                .project(self.panel_scroll, self.candidate_scroll),
            ui_ripples: self.ui_ripples.snapshot(),
            back_progress: self.back_progress.value.clamp(0., 1.),
            touch: self.touch.clone(),
            bursts: self.bursts.clone(),
            trails: self.trails.clone(),
            color_amounts: self.colors.iter().map(|color| color.value).collect(),
            expanded: self.expanded.value,
            undo_reveal: self.undo_reveal.value.clamp(0., 1.),
            correction_reveal: self.correction_reveal.value.clamp(0., 1.),
            inline_emoji_reveal: self.inline_emoji_reveal.map(|spring| spring.value),
            candidate_scroll: self.candidate_scroll,
            panel_scroll: self.panel_scroll,
            language_picker: self.language_picker,
            quick_language: self.quick_language,
            language_hover: self.language_hover,
            japanese_modes: self.japanese_modes,
            candidate_menu: self.candidate_menu.clone(),
            clipboard_edit: self.clipboard_edit.clone(),
            selected_clipboard: self.selected_clipboard.clone(),
            emoji_variants: self.emoji_variants.clone(),
            emoji_variant_anchor: self.emoji_variant_anchor,
            resize_scale: self.resize_scale,
            layout_instance: self.layout_instance,
            epoch: self.epoch,
            semantics_epoch: self.semantics_epoch,
            swiping: self.swiping,
            swipe_generation: self.swipe_generation,
        }
    }
    pub fn new(config: SurfaceConfiguration, width: f32) -> Self {
        let config = presentation_configuration(config, width);
        let layout_request = config.request.clone();
        let layout = native_layout(&config, width);
        let frame = frame_layout(&config, &layout, width, false, false);
        let interaction = native_interaction(&config, layout.clone(), &frame);
        interaction.set_swipe_enabled(allows_glide(&config));
        let geometry = interaction.geometry();
        let colors = geometry.iter().map(|_| Spring::effects(0.)).collect();
        let touch = interaction.cancel_all();
        Self {
            layout_request,
            emoji_browsing: false,
            picker_motion: PickerMotion::default(),
            quick_emoji: if frame.quick_height > 0. {
                crate::emoji::quick_entries(Vec::new())
            } else {
                Arc::default()
            },
            emoji_picker: Arc::new(EmojiPicker::new()),
            document: None,
            document_hit: DocumentHitMap::default(),
            document_gesture: None,
            document_blink: 0,
            resize_scale: config.style.height_scale,
            config: Arc::new(config),
            layout: Arc::new(layout),
            content: Arc::new(SurfaceContent::default()),
            engine: Arc::new(ime_core::Update::default()),
            frame,
            geometry: Arc::new(geometry),
            interaction,
            touch,
            controls: Arc::new(crate::ui::ControlFrame::default()),
            resize_drag: None,
            resize_commit: None,
            prediction_drag: None,
            ui_ripples: crate::ripple::Ripples::default(),
            back_progress: Spring::spatial(0.),
            bursts: VecDeque::new(),
            trails: Vec::new(),
            colors,
            layout_instance: 1,
            epoch: 1,
            semantics_epoch: 1,
            expanded: Spring::spatial(0.),
            undo_reveal: Spring::new(0., 1., 1500.),
            correction_reveal: Spring::new(0., 1., 2200.),
            inline_emoji_reveal: [Spring::new(1., 0.78, 1350.); 4],
            candidate_scroll: 0.,
            panel_scroll: 0.,
            language_picker: false,
            quick_language: false,
            language_hover: None,
            japanese_modes: false,
            candidate_menu: None,
            clipboard_edit: None,
            selected_clipboard: Vec::new(),
            emoji_variants: None,
            emoji_variant_anchor: None,
            ui_nodes: Vec::new(),
            last_frame: 0,
            engine_revision: 0,
            held_ui: None,
            drag_started: false,
            space_language: None,
            keyboard_height: frame.height,
            input_owner: NEXT_INPUT_OWNER.fetch_add(1, Ordering::Relaxed),
            next_burst: 1,
            swiping: false,
            swipe_generation: 0,
            candidate_limit: 0.,
            panel_limit: 0.,
            scroll_fling: None,
            scroll_candidates: false,
            context_candidates: Vec::new(),
            base_engine: Arc::new(ime_core::Update::default()),
        }
    }
    pub fn configure(&mut self, config: SurfaceConfiguration, width: f32) -> Vec<Notification> {
        self.configure_inner(config, width, false)
    }
    fn configure_inner(
        &mut self,
        config: SurfaceConfiguration,
        width: f32,
        native_preview: bool,
    ) -> Vec<Notification> {
        let mut config = presentation_configuration(config, width);
        // Settings writes acknowledge the native preview asynchronously. Older
        // acknowledgements must not pull a live resize backwards under a finger.
        let same_profile =
            self.config.session == config.session && self.config.request == config.request;
        if !same_profile {
            self.resize_drag = None;
            self.resize_commit = None;
        }
        let acknowledged_revision = config.style.height_revision;
        if !native_preview && config.style.height_revision < self.config.style.height_revision {
            config.style.height_scale = self.config.style.height_scale;
            config.style.height_revision = self.config.style.height_revision;
        }
        if !native_preview {
            if let Some((_, revision)) = self.resize_commit
                && acknowledged_revision >= revision
            {
                self.resize_commit = None;
            }
            if self.resize_drag.is_some() {
                config.style.height_scale = self.resize_scale;
                config.style.height_revision = self
                    .resize_commit
                    .map(|(_, revision)| revision)
                    .unwrap_or(self.config.style.height_revision);
            } else if let Some((committed, revision)) = self.resize_commit {
                config.style.height_scale = committed;
                config.style.height_revision = revision;
            }
        }
        if self.resize_drag.is_none() && self.resize_commit.is_none() {
            self.resize_scale = config.style.height_scale;
        }
        if *self.config == config && self.frame.surface_width == width {
            return Vec::new();
        }
        if self.config.session != config.session {
            self.ui_ripples.clear();
            self.space_language = None;
            self.language_hover = None;
            self.language_picker = false;
            self.quick_language = false;
        }
        let privacy_changed = self.config.style.key_options.personalized_emoji
            != config.style.key_options.personalized_emoji;
        let generation_changed = self.config.editor_generation != config.editor_generation;
        if generation_changed {
            self.engine_revision = 0;
            self.undo_reveal = Spring::new(0., 1., 1500.);
            self.correction_reveal = Spring::new(0., 1., 2200.);
            self.inline_emoji_reveal = [Spring::new(1., 0.78, 1350.); 4];
            self.context_candidates.clear();
            self.base_engine = Arc::new(ime_core::Update::default());
            self.engine = self.base_engine.clone();
            if self.content.panel != Panel::Emoji || self.config.session != config.session {
                self.candidate_scroll = 0.;
            }
            self.expanded.target = 0.;
        }
        let presented = self.picker_configuration(&config);
        let next_layout = native_layout(&presented, width);
        let base_frame = frame_layout(
            &config,
            &next_layout,
            width,
            self.engine.composition.clauses.len() > 1,
            self.emoji_picker.searching() && self.content.panel == Panel::Emoji,
        );
        self.emoji_browsing = self.content.panel == Panel::Emoji && !self.emoji_searching();
        let presentation_frame = emoji_browse_frame(base_frame, &config, self.emoji_browsing);
        let next_frame = expand_language_frame(presentation_frame, &config, self.language_picker);
        self.keyboard_height = presentation_frame.height;
        // Internal cursor rebases advance the decoder generation while a
        // contact remains held. A session change owns gesture cancellation.
        let mut same_request = self.config.request.clone();
        same_request.uppercase = config.request.uppercase;
        let physical_change = self.config.session != config.session
            || self.config.style.density != config.style.density
            || self.config.style.split != config.style.split
            || self.frame.grid_width != next_frame.grid_width
            || self.frame.row_height != next_frame.row_height
            || self.frame.offset_x != next_frame.offset_x
            || self.frame.split_gap != next_frame.split_gap;
        let case_only = !physical_change
            && *self.layout != next_layout
            && same_request == config.request
            && form_factor(&self.config, self.frame.width) == form_factor(&config, width)
            && self.interaction.update_case(next_layout.clone());
        let rebuild = physical_change || (*self.layout != next_layout && !case_only);
        let mut notifications = Vec::new();
        self.layout_request = presented.request.clone();
        self.config = Arc::new(config);
        if rebuild {
            let cancelled = self.interaction.cancel_all();
            notifications.extend(self.apply(cancelled, self.last_frame));
            // A new physical layout is a new visual instance. No index-based
            // spring, retiring popup, stroke ribbon or ink crosses this boundary.
            if *self.layout != next_layout && !case_only
                || !same_profile
                || self.frame.grid_width != next_frame.grid_width
                || self.frame.split_gap != next_frame.split_gap
                || self.frame.offset_x != next_frame.offset_x
            {
                self.layout_instance = self.layout_instance.wrapping_add(1);
            }
            self.bursts.clear();
            self.trails.clear();
            self.swiping = false;
            self.swipe_generation = self.swipe_generation.wrapping_add(1);
            let resizing = self.content.panel == Panel::Resize
                && self.resize_drag.is_some()
                && self.frame.grid_width == next_frame.grid_width
                && self.frame.split_gap == next_frame.split_gap
                && self.frame.offset_x == next_frame.offset_x;
            if !resizing {
                self.ui_ripples.clear();
            }
            self.controls = Arc::new(crate::ui::ControlFrame::default());
            self.ui_nodes.clear();
            if !resizing {
                self.held_ui = None;
                self.resize_drag = None;
                self.prediction_drag = None;
                self.expanded = Spring::spatial(0.);
                self.scroll_fling = None;
                self.candidate_scroll = 0.;
                self.panel_scroll = 0.;
            }
            self.layout = Arc::new(next_layout.clone());
            self.interaction = native_interaction(&presented, (*self.layout).clone(), &base_frame);
            self.geometry = Arc::new(self.interaction.geometry());
            self.apply_key_probabilities(&self.base_engine);
            self.colors = self.geometry.iter().map(|_| Spring::effects(0.)).collect();
            notifications.push(self.geometry_request());
        }
        if case_only {
            self.layout = Arc::new(next_layout);
        }
        // Prior configuration tokens belong to the retired decoder generation.
        // Republish the same native geometry without rebuilding held contacts.
        if generation_changed && !rebuild {
            notifications.push(self.geometry_request());
        }
        let reload = privacy_changed
            || generation_changed
            || self.frame.quick_height != next_frame.quick_height;
        self.frame = next_frame;
        if reload {
            self.refresh_quick_emoji();
        }
        self.interaction.set_swipe_enabled(allows_glide(&presented));
        self.epoch += 1;
        self.semantics_epoch += 1;
        notifications
    }
    fn preview_height(&mut self, scale: f32) -> Vec<Notification> {
        self.resize_scale = scale.clamp(0.75, 1.4);
        // Acknowledgement is a request identity, not float equality. This also
        // permits a later settings-slider change to supersede a completed drag.
        static HEIGHT_REQUESTS: std::sync::OnceLock<AtomicU64> = std::sync::OnceLock::new();
        let sequence = HEIGHT_REQUESTS.get_or_init(|| AtomicU64::new(0));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        sequence.fetch_max(
            now.max(self.config.style.height_revision),
            Ordering::Relaxed,
        );
        let revision = sequence.fetch_add(1, Ordering::Relaxed) + 1;
        self.resize_commit = None;
        let mut config = (*self.config).clone();
        config.style.height_scale = self.resize_scale;
        config.style.height_revision = revision;
        let mut notices = self.configure_inner(config, self.frame.surface_width, true);
        self.resize_commit = Some((self.resize_scale, revision));
        notices.extend([
            Notification::Ui(UiCommand::KeyboardHeight {
                scale: self.resize_scale,
                revision,
            }),
            Notification::Dirty,
        ]);
        notices
    }
    fn refresh_frame(&mut self) {
        let native_rows = self.config.style.mode == SurfaceMode::Keyboard;
        let displayed = if self.emoji_searching() {
            self.emoji_picker.view().update
        } else {
            self.engine.clone()
        };
        let clauses = native_rows && displayed.composition.clauses.len() > 1;
        let search = native_rows && self.emoji_searching();
        let browsing = self.content.panel == Panel::Emoji && !search;
        if self.emoji_browsing == browsing
            && (self.frame.clause_height > 0.) == clauses
            && (self.frame.search_height > 0.) == search
            && (self.frame.height > self.keyboard_height) == self.language_picker
        {
            return;
        }
        let next = frame_layout(
            &self.config,
            &self.layout,
            self.frame.surface_width,
            displayed.composition.clauses.len() > 1,
            self.emoji_searching(),
        );
        self.emoji_browsing = browsing;
        let next = emoji_browse_frame(next, &self.config, browsing);
        self.keyboard_height = next.height;
        let expanded = expand_language_frame(next, &self.config, self.language_picker);
        if self.frame.height != expanded.height {
            self.ui_ripples.clear();
        }
        self.frame = expanded;
    }
    pub fn project_pointer_y(&self, local: f32, raw: f32) -> f32 {
        if self.config.style.mode == SurfaceMode::Keyboard && self.config.style.viewport_height > 0.
        {
            raw - (self.config.style.viewport_top + self.config.style.viewport_height
                - self.frame.height.ceil())
        } else {
            local
        }
    }
    /// Keep a single bottom-anchored buffer through keyboard, picker and
    /// search transitions. Window insets still use the actual visible frame.
    pub fn buffer_height(&self) -> u32 {
        self.frame.reserved_height.max(self.frame.height).ceil() as u32
    }
    pub fn overlay_inset(&self) -> f32 {
        (self.frame.height.ceil() - self.keyboard_height.ceil()).max(0.)
    }
    fn language_dialog(&self) -> crate::languages::LanguageDialog {
        if self.quick_language {
            crate::languages::LanguageDialog::quick(
                self.frame,
                self.config.style.density,
                self.config.languages.len(),
            )
        } else {
            crate::languages::LanguageDialog::new(
                self.frame.width,
                self.frame.height,
                self.config.style.density,
                self.frame.bottom,
                self.config.languages.len(),
            )
        }
    }
    fn keys_visible(&self) -> bool {
        (self.content.panel == Panel::Keys
            || (self.content.panel == Panel::Emoji && self.emoji_picker.searching()))
            && self.expanded.value < 0.01
            && !self.modal()
    }
    pub fn emoji_searching(&self) -> bool {
        self.content.panel == Panel::Emoji && self.emoji_picker.searching()
    }
    pub fn invalidate_controls(&mut self) {
        self.controls = Arc::new(crate::ui::ControlFrame::default());
        self.ui_nodes.clear();
        self.held_ui = None;
        self.ui_ripples.clear();
        self.scroll_fling = None;
    }
    pub fn matches_snapshot(&self, snapshot: &DrawScene) -> bool {
        self.layout_instance == snapshot.layout_instance
            && self.epoch == snapshot.epoch
            && self.semantics_epoch == snapshot.semantics_epoch
            && self.panel_scroll == snapshot.panel_scroll
            && self.candidate_scroll == snapshot.candidate_scroll
            && self.document.as_ref().map(|d| d.selection().revision)
                == snapshot.document.as_ref().map(|d| d.selection.revision)
    }
    fn picker_request(&self, request: &ime_layout::LayoutRequest) -> ime_layout::LayoutRequest {
        let mut request = request.clone();
        if self.emoji_searching() {
            let view = self.emoji_picker.view();
            request.editor = ime_core::EditorKind::Text;
            request.page = view.page.unwrap_or(ime_layout::Page::Letters);
            request.uppercase = view.shift > 0;
        }
        request
    }
    fn picker_configuration(&self, config: &SurfaceConfiguration) -> SurfaceConfiguration {
        let mut config = config.clone();
        if self.emoji_searching() {
            let view = self.emoji_picker.view();
            config.request = self.picker_request(&config.request);
            config.style.shift = view.shift;
            config.style.enter_kind = "SEARCH".into();
            config.style.enter_label.clear();
        }
        config
    }
    fn picker_changed(&mut self) {
        self.picker_motion.stop_jump();
        self.picker_motion.drag = None;
        self.picker_motion.hover = None;
        self.invalidate_controls();
        self.panel_scroll = 0.;
        self.candidate_scroll = 0.;
        self.emoji_variants = None;
        self.semantics_epoch += 1;
        let request = self.picker_request(&self.config.request);
        if request != self.layout_request {
            let config = self.picker_configuration(&self.config);
            let layout = native_layout(&config, self.frame.surface_width);
            self.layout_request = request;
            self.layout = Arc::new(layout);
            let interaction_frame = frame_layout(
                &config,
                &self.layout,
                self.frame.surface_width,
                false,
                self.emoji_searching(),
            );
            self.interaction =
                native_interaction(&config, (*self.layout).clone(), &interaction_frame);
            self.interaction.set_swipe_enabled(allows_glide(&config));
            self.geometry = Arc::new(self.interaction.geometry());
            self.colors = self.geometry.iter().map(|_| Spring::effects(0.)).collect();
            self.touch = self.interaction.cancel_all();
            self.bursts.clear();
            self.trails.clear();
            self.layout_instance += 1;
            self.epoch += 1;
            if self.emoji_searching() {
                self.geometry_request();
            }
        }
        self.refresh_frame();
        if self.emoji_searching() {
            self.apply_key_probabilities(&self.emoji_picker.view().update);
        } else {
            self.apply_key_probabilities(&self.base_engine);
        }
    }
    pub fn local_input(&mut self, action: Action) -> bool {
        self.query_layout(&LayoutAction::Input(action))
    }
    fn query_layout(&mut self, action: &LayoutAction) -> bool {
        if !self.emoji_searching() {
            return false;
        }
        let previous = self.emoji_picker.view().items;
        match action {
            LayoutAction::Input(Action::Space) if self.japanese_space_control() => self
                .emoji_picker
                .request(ime_engine::Request::JapaneseSpace),
            LayoutAction::Input(action) => self.emoji_picker.request(ime_engine::Request::Input {
                action: action.clone(),
            }),
            LayoutAction::MoveTextCursor { delta } => self.emoji_picker.move_cursor(
                if ime_core::is_rtl_language(self.config.request.locale.id.language.as_str()) {
                    -*delta
                } else {
                    *delta
                },
            ),
            LayoutAction::Page(_) | LayoutAction::Shift | LayoutAction::CapsLock => {
                self.emoji_picker.keyboard_control(action, self.last_frame)
            }
            LayoutAction::Tab => self.emoji_picker.request(ime_engine::Request::Input {
                action: Action::text("\t"),
            }),
            LayoutAction::PreviewSwipeDeletion { .. }
            | LayoutAction::CommitSwipeDeletion
            | LayoutAction::CancelSwipeDeletion => return true,
            _ => return false,
        }
        if !Arc::ptr_eq(&previous, &self.emoji_picker.view().items) {
            self.picker_motion.new_results();
        }
        self.picker_changed();
        true
    }
    /// Hold the ordering stable during typing and repeated emoji taps.
    /// Re-read recents at session and panel boundaries, outside the draw loop.
    fn refresh_quick_emoji(&mut self) {
        if self.frame.quick_height <= 0. {
            self.quick_emoji = Arc::default();
            return;
        }
        let personalized = self.engine_revision != 0
            && !self.content.private_mode
            && self.config.style.key_options.personalized_emoji;
        let next = self.emoji_picker.quick_access(personalized);
        if self.quick_emoji != next {
            self.quick_emoji = next;
            self.picker_motion.quick = Spring::new(0., 1., 1400.);
            self.picker_motion.quick.target = 1.;
        }
    }

    pub fn content(&mut self, content: SurfaceContent) {
        if *self.content == content {
            return;
        }
        let panel_changed = self.content.panel != content.panel;
        let privacy_changed = self.content.private_mode != content.private_mode;
        let picker_transition =
            panel_changed && (self.content.panel == Panel::Emoji || content.panel == Panel::Emoji);
        if panel_changed {
            self.invalidate_controls();
            self.panel_scroll = 0.;
            self.candidate_scroll = 0.;
            self.selected_clipboard.clear();
            self.clipboard_edit = None;
            if content.panel == Panel::Emoji {
                self.emoji_picker.open();
            } else if self.content.panel == Panel::Emoji {
                self.emoji_picker.close();
            }
        }
        self.content = Arc::new(content);
        if picker_transition {
            self.picker_motion = PickerMotion::default();
            self.picker_motion.enter();
            self.picker_changed();
        } else {
            self.refresh_frame();
        }
        if privacy_changed || (panel_changed && self.content.panel == Panel::Keys) {
            self.refresh_quick_emoji();
        }
        self.semantics_epoch += 1;
    }
    pub fn engine_update(&mut self, revision: u64, update: Arc<ime_core::Update>) -> bool {
        if update.generation != self.config.editor_generation || revision <= self.engine_revision {
            return false;
        }
        // In the picker this layer belongs to the category strip or query
        // results. Host suggestions can change after every insertion.
        if self.content.panel != Panel::Emoji && self.engine.candidates != update.candidates {
            self.candidate_scroll = 0.;
        }
        if !self.emoji_searching() {
            self.apply_key_probabilities(&update);
        }
        self.undo_reveal.target = if update.undo_correction_id.is_some() {
            1.
        } else {
            0.
        };
        // Candidate IDs change on every publication. Keep the emphasis
        // continuous while the proposed replacement stays the same.
        let correction = update.candidates.iter().find(|c| c.is_correction);
        let previous = self.base_engine.candidates.iter().find(|c| c.is_correction);
        if correction.map(|c| &c.text) != previous.map(|c| &c.text) {
            self.correction_reveal = Spring::new(0., 1., 2200.);
            if correction.is_some() {
                self.correction_reveal.target = 1.;
            }
        }
        // Bind animation to the visible glyph, not its per-query action ID.
        // Retain motion when a new suggestion moves between adjacent slots.
        let old = self.inline_emoji_reveal;
        for (index, spring) in self.inline_emoji_reveal.iter_mut().enumerate() {
            let Some(next) = update
                .candidates
                .get(index)
                .filter(|c| ime_emoji::is_emoji(&c.text))
            else {
                *spring = Spring::new(1., 0.78, 1350.);
                continue;
            };
            let previous = self
                .base_engine
                .candidates
                .iter()
                .take(old.len())
                .position(|c| c.text == next.text);
            *spring = previous.map_or_else(|| Spring::new(0., 0.78, 1350.), |i| old[i]);
            spring.target = 1.;
        }
        self.base_engine = update;
        self.merge_context();
        if self.content.panel == Panel::Emoji && !self.emoji_picker.view().faces {
            // A growing recent section must not push the user's current
            // section away from their finger after each insertion.
            let d = self.config.style.density;
            let layout = crate::emoji::EmojiLayout::new(self.frame, &self.config.style);
            let first_height = || {
                layout
                    .sections(&self.emoji_picker.view(), d)
                    .get(1)
                    .map(|s| s.heading.top - layout.grid.top - 4. * d)
            };
            let before = first_height();
            self.emoji_picker.refresh();
            if let (Some(old), Some(new)) = (before, first_height())
                && self.panel_scroll >= old
                && self.panel_scroll > 0.
            {
                self.panel_scroll += new - old;
            }
        }
        self.refresh_frame();
        let first = self.engine_revision == 0;
        self.engine_revision = revision;
        if first {
            self.refresh_quick_emoji();
        }
        self.semantics_epoch += 1;
        true
    }
    fn apply_key_probabilities(&self, update: &ime_core::Update) {
        let priors = self
            .layout
            .rows
            .iter()
            .flatten()
            .map(|key| {
                let characters =
                    prediction_characters(key, self.layout.locale.id.language.as_str());
                update
                    .next_keys
                    .iter()
                    .filter(|p| p.key.to_char().is_some_and(|c| characters.contains(&c)))
                    .map(|p| p.probability)
                    .sum()
            })
            .collect();
        self.interaction.update_probabilities(priors);
    }
    fn merge_context(&mut self) {
        if self.context_candidates.is_empty()
            || (!self.base_engine.composition.text.is_empty()
                && !self
                    .context_candidates
                    .iter()
                    .all(|candidate| candidate.annotation == "completion"))
        {
            self.engine = self.base_engine.clone();
            return;
        }
        let mut update = (*self.base_engine).clone();
        let mut candidates = self.context_candidates.clone();
        candidates.extend(
            update
                .candidates
                .into_iter()
                .filter(|c| !self.context_candidates.iter().any(|p| p.text == c.text)),
        );
        update.candidates = candidates;
        self.engine = Arc::new(update);
    }
    pub fn context_predictions(&mut self, generation: i64, candidates: Vec<ime_core::Candidate>) {
        if generation != self.config.editor_generation {
            return;
        }
        self.context_candidates = if self.content.private_mode {
            candidates
                .into_iter()
                .filter(|candidate| candidate.annotation == "completion")
                .collect()
        } else {
            candidates
        };
        self.merge_context();
        self.semantics_epoch += 1;
    }
    pub fn pointer(&mut self, event: PointerEvent, now: u64) -> Vec<Notification> {
        let update = self.interaction.pointer(event);
        self.apply(update, now)
    }
    pub fn next_wake(&self) -> Option<u64> {
        self.touch
            .wake_at
            .into_iter()
            .chain(
                self.held_ui
                    .as_ref()
                    .filter(|g| {
                        !g.moved
                            && !g.long_fired
                            && g.node.is_some_and(|id| {
                                self.ui_nodes
                                    .iter()
                                    .any(|(n, _)| n.id == id && n.has_long_click)
                            })
                    })
                    .map(|g| g.time + 400),
            )
            .chain(
                self.document_gesture
                    .as_ref()
                    .filter(|g| !g.moved && !g.selecting)
                    .map(|g| g.at + 400),
            )
            .chain(
                self.document
                    .as_ref()
                    .filter(|d| d.is_focused() && self.config.style.animator_scale > 0.)
                    .map(|_| self.document_blink.max(1)),
            )
            .min()
    }
    pub fn modal(&self) -> bool {
        self.language_picker
            || self.quick_language
            || self.japanese_modes
            || self.candidate_menu.is_some()
            || self.emoji_variants.is_some()
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        inputs().lock().unwrap().retire_owner(self.input_owner);
    }
}

#[cfg(test)]
mod parity_tests;
