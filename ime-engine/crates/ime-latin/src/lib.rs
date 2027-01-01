//! Pure-Rust alphabetic input engine and dictionary readers.
//!
//! Sources are Apache-2.0 AOSP LatinIME dictionaries and CC0-1.0 HPLT vocabulary.
//! They are decoded directly in Rust; no LatinIME native decoder is loaded.

mod dictionary;
mod engine;
mod gesture;
mod gesture_curve;
mod gesture_edit;
mod gesture_learning;
mod gesture_memory;
#[cfg(feature = "neural")]
mod neural;
mod spelling;

pub use dictionary::{DictionaryError, LatinDictionary, LexicalEntry};
pub use engine::{LatinEngine, SpellcheckResult};
pub use ime_prediction::{KeyGeometry, KeyboardGeometry};

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

mod phonetic_swipe;
pub use phonetic_swipe::PhoneticSwipe;

mod key_model;
pub use key_model::bundled_key_prediction_model_data;

#[cfg(feature = "source-data")]
mod packed_compile;
#[cfg(feature = "source-data")]
pub use packed_compile::compile_packed_dictionary;

mod packed;

mod bundled_bytes;

#[cfg(feature = "source-data")]
pub fn compile_dictionary(dictionary: &LatinDictionary) -> Vec<u8> {
    packed_compile::compile_dictionary(dictionary)
}

#[cfg(all(test, feature = "source-data"))]
mod packed_audit;

#[cfg(all(test, feature = "neural"))]
mod calibration_audit;
