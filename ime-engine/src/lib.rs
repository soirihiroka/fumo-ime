//! Portable input-method processing, independent of any UI or operating system.
//!
//! Hosts own editor access and rendering. Engine decisions and dictionaries
//! belong here. Strings are UTF-8 and text positions are UTF-8 byte offsets.

pub use ime_core as types;
pub use ime_dictionary as user_dictionary;
pub use ime_japanese as japanese;
pub use ime_key as keys;
pub use ime_latin as latin;
pub use ime_pinyin as pinyin;
pub use ime_session::{Decoder, Engine};

mod basic_taps;
#[cfg(feature = "context-prediction")]
pub mod context;
mod engine;
#[cfg(feature = "c-api")]
pub mod ffi;
mod prediction;
pub use engine::{Error, ImeEngine, Request, Response};
pub use ime_core::EngineSettings;

#[cfg(feature = "bindings")]
mod shared;
#[cfg(feature = "bindings")]
pub use shared::{EngineObserver, SharedEngineError, SharedInputEngine};

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();
#[cfg(feature = "bindings")]
use ime_core::{Locale, Size};
#[cfg(feature = "bindings")]
uniffi::use_remote_type!(ime_core::Locale);
#[cfg(feature = "bindings")]
uniffi::use_remote_type!(ime_core::Size);
