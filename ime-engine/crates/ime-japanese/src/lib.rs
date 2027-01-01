//! Portable pure-Rust Japanese input and OpenWnn dictionary conversion.
mod converter;
mod engine;
mod lexicon;
mod text;
pub use engine::JapaneseEngine;
pub use lexicon::{JapaneseLexicon, JapaneseWord};
pub use text::{RomajiResult, convert_godan, convert_romaji, to_hiragana, transform_japanese};

mod key_model;
pub use key_model::bundled_key_prediction_model_data;
