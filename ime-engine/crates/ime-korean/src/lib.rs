//! Rust-owned Korean Dubeolsik composition and offline language adapter.
mod hangul;
pub use hangul::{
    HangulComposer, compose_codes, decompose_to_codes, decompose_to_jamo_keys, physical_jamo,
};

mod lexicon;
pub use lexicon::{KoreanLexicon, bundled_key_prediction_model_data};

mod engine;
pub use engine::KoreanEngine;
