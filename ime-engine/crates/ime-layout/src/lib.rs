//! Portable keyboard definitions, geometry and pointer/hold behavior.
//! The native scene resolves these records once and shares its geometry with
//! Skia, hit testing, popups and accessibility.
pub mod chinese;
mod definitions;
mod interaction;
pub mod japanese;
pub mod korean;
mod latin;
mod native_tables;
mod scripts;
mod swipe;

pub use definitions::{FormFactor, resolve_layout, resolve_layout_for_form};
use ime_core::{Action, EditorKind, Locale};
pub use interaction::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Arrangement {
    Qwerty,
    Dvorak,
    Gojuon,
    Kana12,
    Godan,
    KanaJis,
    Pinyin9,
    Zhuyin,
    Zhuyin9,
    Shuangpin,
    Cangjie,
    Quick,
    Stroke,
    Q9,
    Wubi,
    Azerty,
    Qwertz,
    Cyrillic,
    Dubeolsik,
}
impl Arrangement {
    pub fn input_scheme(self) -> &'static str {
        match self {
            Self::Qwerty => "qwerty",
            Self::Dvorak => "dvorak",
            Self::Gojuon => "gojuon",
            Self::Kana12 => "kana12",
            Self::Godan => "godan",
            Self::KanaJis => "kanajis",
            Self::Pinyin9 => "pinyin9",
            Self::Zhuyin => "zhuyin",
            Self::Zhuyin9 => "zhuyin9",
            Self::Shuangpin => "shuangpin",
            Self::Cangjie => "cangjie",
            Self::Quick => "quick",
            Self::Stroke => "stroke",
            Self::Q9 => "q9",
            Self::Wubi => "wubi",
            Self::Azerty => "azerty",
            Self::Qwertz => "qwertz",
            Self::Cyrillic => "cyrillic",
            Self::Dubeolsik => "dubeolsik",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Page {
    Letters,
    Symbols,
    MoreSymbols,
    NumberPad,
    Numeric,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum LayoutAction {
    Input(Action),
    Shift,
    CapsLock,
    Tab,
    Page(Page),
    Emoji,
    Language,
    LanguagePicker,
    SelectLanguage {
        id: String,
    },
    Settings,
    /// Drag distance in selection steps; the host chooses characters or words.
    PreviewSwipeDeletion {
        units: u32,
    },
    CommitSwipeDeletion,
    CancelSwipeDeletion,
    MoveTextCursor {
        delta: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyStyle {
    Character,
    Function,
    Accent,
    Spacer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Alternative {
    pub label: String,
    pub action: LayoutAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutKey {
    pub label: String,
    pub action: LayoutAction,
    pub width: f32,
    pub row_span: u32,
    pub capsule: bool,
    pub style: KeyStyle,
    pub hint: String,
    pub description: String,
    pub alternatives: Vec<Alternative>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct LayoutRequest {
    pub locale: Locale,
    pub arrangement: Arrangement,
    pub page: Page,
    pub uppercase: bool,
    pub editor: EditorKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub id: String,
    pub locale: Locale,
    pub rows: Vec<Vec<LayoutKey>>,
}

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

#[cfg(feature = "bindings")]
uniffi::use_remote_type!(ime_core::Locale);
