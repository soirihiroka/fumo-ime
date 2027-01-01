//! Rust-owned keyboard surface. Android supplies surfaces and raw pointer events;
//! gesture state, hit regions, artwork, animation and frame scheduling stay here.
uniffi::setup_scaffolding!();

mod emoji;
mod motion;
mod protocol;
mod ripple;
mod scene;
#[cfg(any(target_os = "android", test))]
mod trail;
pub mod ui;
pub use emoji::EmojiPicker;
mod document;
mod languages;
#[cfg(any(target_os = "android", test))]
mod media;
#[cfg(any(target_os = "android", test))]
mod text_locale;
pub use document::*;
pub use protocol::*;
pub use scene::*;

#[cfg(target_os = "android")]
mod android;
