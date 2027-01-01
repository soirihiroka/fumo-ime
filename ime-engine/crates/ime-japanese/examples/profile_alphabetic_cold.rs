//! One native audit executable shares the immutable corpus across all modes.
//! Run with a BCP47 Latin locale, ja-kana, or ja-glide in a fresh process.
#[path = "profile_japanese_cold.rs"]
mod japanese;
#[path = "profile_japanese_swipe_cold.rs"]
mod japanese_swipe;
#[path = "../../ime-latin/examples/profile_latin_cold.rs"]
mod latin;
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("ja-kana") => japanese::main(),
        Some("ja-glide") => japanese_swipe::main(),
        _ => latin::main(),
    }
}
