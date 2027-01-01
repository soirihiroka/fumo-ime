//! Configuration crosses the platform boundary only on semantic changes.
//! Pointer samples and animation/draw state never leave the native surface.
use ime_layout::{Alternative, LayoutAction, LayoutRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Effect {
    None,
    Highlight,
    Bounce,
    Ripple,
    Glow,
    Sparkle,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Panel {
    Keys,
    Tools,
    Clipboard,
    Media,
    Resize,
    Emoji,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SurfaceMode {
    Keyboard,
    LayoutPreview,
    EffectPreview,
    TrailPreview,
    MediaLibrary,
    ClipboardEditor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum TabletLayout {
    Auto,
    Split,
    Desktop,
    FullWidth,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum OneHanded {
    Off,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Hash, uniffi::Record)]
pub struct Palette {
    pub background: u32,
    pub cap: u32,
    pub functional: u32,
    pub foreground: u32,
    pub functional_foreground: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary: u32,
    pub outline: u32,
    pub muted: u32,
    pub error: u32,
}
impl Default for Palette {
    fn default() -> Self {
        Self {
            background: 0xff202024,
            cap: 0xff303036,
            functional: 0xff45445c,
            foreground: 0xffeeeeef,
            functional_foreground: 0xffeeeeff,
            primary: 0xffc3c0ff,
            on_primary: 0xff272243,
            primary_container: 0xff484166,
            on_primary_container: 0xffe8ddff,
            secondary: 0xffffd980,
            outline: 0xff89858f,
            muted: 0xffc2bec8,
            error: 0xffffb4ab,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UtilityKey {
    Emoji,
    Language,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct KeyOptions {
    pub number_row: bool,
    pub password_number_row: bool,
    pub utility: UtilityKey,
    pub comma: bool,
    pub period: bool,
    pub emoji_row: bool,
    pub symbols_emoji_row: bool,
    pub emoji_scale: f32,
    pub personalized_emoji: bool,
}

impl Default for KeyOptions {
    fn default() -> Self {
        Self {
            number_row: false,
            password_number_row: true,
            utility: UtilityKey::Emoji,
            comma: true,
            period: true,
            emoji_row: false,
            symbols_emoji_row: false,
            emoji_scale: 1.,
            personalized_emoji: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceStyle {
    pub colors: Palette,
    pub density: f32,
    pub font_scale: f32,
    pub screen_width_dp: u32,
    pub screen_height_dp: u32,
    pub smallest_width_dp: u32,
    pub viewport_height: f32,
    pub viewport_top: f32,
    pub status_top: f32,
    pub diagonal_inches: f32,
    pub navigation_bottom: f32,
    pub inline_height: f32,
    pub height_scale: f32,
    pub height_revision: u64,
    pub animator_scale: f32,
    pub mode: SurfaceMode,
    pub effect: Effect,
    pub previews: bool,
    pub swipe: bool,
    pub split: bool,
    pub tablet_layout: TabletLayout,
    pub one_handed: OneHanded,
    pub hit_borders: bool,
    pub shift: u32,
    pub enter_kind: String,
    pub enter_label: String,
    pub language_label: String,
    pub language: String,
    pub trail_color: u32,
    pub trail_color_second: u32,
    pub trail_thickness: f32,
    pub trail_taper: f32,
    pub trail_head: bool,
    pub trail_glow: bool,
    /// App UI locale and Android-resolved strings, independent of the typing locale.
    pub ui_locale: String,
    pub key_options: KeyOptions,
    pub ui_strings: std::collections::HashMap<String, String>,
}
impl SurfaceStyle {
    pub fn text<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.ui_strings
            .get(fallback)
            .map(String::as_str)
            .unwrap_or(fallback)
    }
    pub fn format_text(&self, fallback: &str, value: &str) -> String {
        self.text(fallback).replace("%1$s", value)
    }
    pub fn key_description(&self, description: &str) -> String {
        if let Some(translated) = self.ui_strings.get(description) {
            return translated.clone();
        }
        for prefix in ["Kana ", "Godan ", "注音 "] {
            if let Some(value) = description.strip_prefix(prefix) {
                return self.format_text(&format!("{prefix}%1$s"), value);
            }
        }
        self.text(description).to_owned()
    }
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceConfiguration {
    pub session: u64,
    pub editor_generation: i64,
    pub active_language_id: String,
    pub request: LayoutRequest,
    pub languages: Vec<Alternative>,
    pub style: SurfaceStyle,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceClipboard {
    pub id: String,
    pub text: String,
    pub created_at: u64,
    pub pinned: bool,
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceImage {
    pub id: String,
    pub path: String,
    pub mime_type: String,
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceEmoji {
    pub text: String,
    pub name: String,
    pub variants: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct KeyLikelihood {
    pub text: String,
    pub probability: f32,
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SurfaceContent {
    pub panel: Panel,
    pub private_mode: bool,
    pub recording: bool,
    pub transcribing: bool,
    pub recording_level: f32,
    pub recording_message: String,
    pub clipboard: Vec<SurfaceClipboard>,
    pub clipboard_enabled: bool,
    pub images: Vec<SurfaceImage>,
    pub images_supported: bool,
    pub media_message: String,
}
impl Default for SurfaceContent {
    fn default() -> Self {
        Self {
            panel: Panel::Keys,
            private_mode: false,
            recording: false,
            transcribing: false,
            recording_level: 0.,
            recording_message: String::new(),
            clipboard: Vec::new(),
            clipboard_enabled: false,
            images: Vec::new(),
            images_supported: false,
            media_message: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum UiCommand {
    Tools,
    Clipboard,
    Media,
    Emoji,
    Delete,
    Settings,
    Bitwarden,
    Voice,
    ImportImages,
    ShowKeys,
    ExpandCandidates,
    CollapseCandidates,
    Languages,
    SelectLanguage { id: String },
    BeginResize,
    ResizeReset,
    ResizeDone,
    ClosePopup,
    JapaneseModes,
    NativeAction { action: ime_core::Action },
    ClearClipboardSelection,
    EditClipboard { id: Option<String> },
    ToggleClipboardSelection { id: String },
    SelectCandidate { id: String },
    ResetCandidate { id: String },
    SelectEmoji { text: String },
    SearchEmoji,
    BrowseEmoji,
    BrowseKaomoji,
    SelectKaomoji { text: String },
    ClearEmojiSearch,
    EmojiCategory { name: String },
    ToggleClipboard,
    ClearClipboard,
    PinClipboard { ids: Vec<String>, pinned: bool },
    RemoveClipboard { ids: Vec<String> },
    SaveClipboard { id: Option<String>, text: String },
    PasteClipboard { text: String },
    SendImage { id: String },
    RemoveImage { id: String },
    KeyboardHeight { scale: f32, revision: u64 },
    OneHanded { side: OneHanded },
    DocumentSave,
    DocumentCancel,
    DocumentFocus,
    DocumentSelectAll,
    DocumentCopy,
    DocumentCut,
    DocumentPaste,
    SetEmojiCategories { expanded: bool },
    SelectEmojiQueryCandidate { id: String },
}
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SwipeSummary {
    pub id: u64,
    pub text: String,
    pub sliding: bool,
    pub finished: bool,
}

#[uniffi::export(callback_interface)]
pub trait SurfaceListener: Send + Sync {
    fn layout_action(&self, action: LayoutAction);
    fn native_swipe(&self, token: u64, strokes: Vec<SwipeSummary>);
    fn engine_configuration(&self, token: u64);
    fn ui_command(&self, command: UiCommand);
    fn delete_held(&self, held: bool);
    fn popup_selection(&self);
    fn semantics_changed(&self);
    fn surface_error(&self, reason: String);
    fn frame_ready(&self, generation: u64);
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SemanticNode {
    pub id: u32,
    pub label: String,
    pub text: String,
    pub state: String,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub selected: bool,
    pub enabled: bool,
    pub scrollable: bool,
    pub has_long_click: bool,
    pub alternatives: Vec<String>,
}

/// Accessibility geometry and its logical viewport must be observed atomically.
#[derive(Clone, Debug, uniffi::Record)]
pub struct SemanticSnapshot {
    pub nodes: Vec<SemanticNode>,
    pub height: u32,
    pub version: u64,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SurfaceError {
    #[error("{reason}")]
    Rendering { reason: String },
    #[error("The native input belongs to a retired surface session")]
    StaleInput,
}
