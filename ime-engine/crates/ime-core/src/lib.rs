pub use icu_locale_core::Locale;
use icu_locale_core::locale;
pub use ime_prediction::NextKeyProbability;
use serde::{Deserialize, Serialize};

/// One configuration contract for every decoder and host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct EngineSettings {
    pub suggestions: bool,
    pub next_word_predictions: bool,
    pub emoji_suggestions: bool,
    pub auto_correction: bool,
    pub auto_capitalization: bool,
    pub auto_correction_threshold: f32,
    pub block_potentially_offensive: bool,
    pub personalized_suggestions: bool,
    pub double_space_period: bool,
    pub auto_space_after_candidate: bool,
    pub auto_space_between_swipes: bool,
    pub candidate_count: usize,
    pub lowercase_suggestions: bool,
    pub adaptive_keys: bool,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            suggestions: true,
            next_word_predictions: true,
            emoji_suggestions: true,
            auto_correction: true,
            auto_capitalization: true,
            auto_correction_threshold: 0.185,
            block_potentially_offensive: true,
            personalized_suggestions: true,
            double_space_period: true,
            auto_space_after_candidate: true,
            auto_space_between_swipes: true,
            candidate_count: 8,
            lowercase_suggestions: false,
            adaptive_keys: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Language {
    Latin,
    Japanese,
    Chinese,
    Korean,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum EditorKind {
    #[default]
    Text,
    /// Legacy TYPE_NULL editors receive hardware-style key events from the host.
    Raw,
    Password,
    Number,
    Phone,
    DateTime,
    Url,
    Email,
}

impl EditorKind {
    pub fn is_direct(self) -> bool {
        matches!(
            self,
            Self::Raw | Self::Password | Self::Number | Self::Phone | Self::DateTime
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Session {
    pub generation: i64,
    pub kind: EditorKind,
    pub allow_suggestions: bool,
    pub auto_capitalize: bool,
    pub locale: Locale,
    pub private_mode: bool,
    pub surrounding_before: String,
    pub surrounding_after: String,
    /// Android editors opt into correction independently of showing suggestions.
    #[serde(default = "allow_correction_by_default")]
    pub allow_auto_correction: bool,
    #[serde(default = "allow_correction_by_default")]
    pub allow_auto_space: bool,
}

fn allow_correction_by_default() -> bool {
    true
}

impl Default for Session {
    fn default() -> Self {
        Self {
            generation: 0,
            kind: EditorKind::Text,
            allow_suggestions: true,
            auto_capitalize: false,
            locale: locale!("en-US"),
            private_mode: false,
            surrounding_before: String::new(),
            surrounding_after: String::new(),
            allow_auto_correction: true,
            allow_auto_space: true,
        }
    }
}

impl Session {
    /// The same privacy policy applies to every language's history and contacts.
    pub fn allows_personalization(&self, enabled: bool) -> bool {
        enabled && !self.private_mode && !self.kind.is_direct()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum JapaneseMode {
    #[default]
    Hiragana,
    Katakana,
    HalfKatakana,
    Latin,
    FullLatin,
    Number,
    FullNumber,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Action {
    /// Changed strokes of one composing word. Lifting a pointer is not a word boundary.
    Swipe {
        strokes: Vec<SwipeStroke>,
    },
    CancelSwipe {
        id: u64,
    },
    Text {
        text: String,
        #[serde(default = "unknown_coordinate")]
        x: i32,
        #[serde(default = "unknown_coordinate")]
        y: i32,
    },
    Delete,
    Space,
    Enter,
    Convert,
    Cancel,
    ReverseCycle,
    ToggleKana,
    SelectCandidate {
        id: String,
    },
    MoveCursor {
        delta: i32,
    },
    ChangeClause {
        delta: i32,
    },
    SetJapaneseMode {
        mode: JapaneseMode,
    },
    KanaKey {
        kana: String,
    },
}

/// Monotonic milliseconds and keyboard-local pixels; no Android types cross the API.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct SwipePoint {
    pub x: f32,
    pub y: f32,
    pub time: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct SwipeStroke {
    /// Unique per contact, even when the OS reuses a pointer ID.
    pub id: u64,
    pub points: Vec<SwipePoint>,
    pub text: String,
    pub sliding: bool,
    pub finished: bool,
}

fn unknown_coordinate() -> i32 {
    -1
}

impl Action {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            x: -1,
            y: -1,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Candidate {
    pub id: String,
    pub text: String,
    pub reading: String,
    pub is_correction: bool,
    pub annotation: String,
}

/// End is exclusive. Offsets are UTF-8 byte positions at character boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct ClauseRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Composition {
    pub text: String,
    /// UTF-8 byte position in `text`.
    pub cursor: usize,
    pub reading: String,
    pub clauses: Vec<ClauseRange>,
    pub selected_clause: i32,
}

impl Default for Composition {
    fn default() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            reading: String::new(),
            clauses: Vec::new(),
            selected_clause: -1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Operation {
    Commit {
        text: String,
    },
    Compose {
        text: String,
        cursor: usize,
    },
    FinishComposition,
    /// Counts Unicode scalar characters, not encoded bytes.
    DeleteSurrounding {
        before: usize,
        after: usize,
    },
    /// Moves by Unicode scalar characters.
    MoveCursor {
        delta: i32,
    },
    PerformEnter,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Update {
    pub generation: i64,
    pub composition: Composition,
    pub candidates: Vec<Candidate>,
    /// Distinguish next words from alternatives for an existing editor token.
    #[serde(default)]
    pub predicting: bool,
    /// One-use selection token for reverting the most recent correction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_correction_id: Option<String>,
    pub operations: Vec<Operation>,
    /// Probabilities for physical input keys, in one format for every language.
    #[serde(default)]
    pub next_keys: Vec<NextKeyProbability>,
}

/// The Android editor only needs edits and composing text. Candidate/layout
/// state is delivered directly to native surface observers, never via Kotlin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct EditorUpdate {
    pub generation: i64,
    pub composition: Composition,
    pub operations: Vec<Operation>,
}

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

/// Platform-sized counts cross the FFI as checked, fixed-width integers.
#[cfg(feature = "bindings")]
pub type Size = usize;
#[cfg(feature = "bindings")]
uniffi::custom_type!(Size, u64, {
    remote,
    lower: |value| value as u64,
    try_lift: |value| Ok(usize::try_from(value)?),
});
#[cfg(feature = "bindings")]
uniffi::custom_type!(Locale, String, {
    remote,
    lower: |value| value.to_string(),
    try_lift: |value| Ok(value.parse()?),
});
/// Letters, dependent vowel signs, virama/niqqud/harakat and explicit joiners
/// belong to the same lexical token. This is shared by typing and tap transport.
pub fn is_lexical_character(character: char) -> bool {
    character.is_alphabetic()
        || unicode_normalization::char::is_combining_mark(character)
        || matches!(character, '\u{200c}' | '\u{200d}')
}

pub fn is_rtl_language(locale: &str) -> bool {
    matches!(
        locale.split(['-', '_']).next(),
        Some("he" | "iw" | "ar" | "fa" | "ur")
    )
}

#[cfg(test)]
mod script_tests {
    #[test]
    fn dependent_signs_and_joiners_are_word_input_but_punctuation_is_not() {
        for text in ["שָׁלוֹם", "مَرْحَبًا", "नमस्ते", "क्\u{200d}ष", "क्\u{200c}ष"]
        {
            assert!(text.chars().all(super::is_lexical_character), "{text}");
        }
        for c in [' ', '،', '؛', '؟', '।', '॥', '😀'] {
            assert!(!super::is_lexical_character(c));
        }
    }
}
