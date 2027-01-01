//! Fresh-process startup/first-reading audit; also runnable as a native Android executable.
use ime_core::{Action, Session};
use ime_japanese::JapaneseEngine;
use ime_session::Engine;
use std::time::Instant;
pub fn main() {
    // ImeEngine::new performs this shared expression initialization before
    // processing any key. Report it separately instead of attributing common
    // emoji-index loading to Japanese dictionary lookup.
    let began = Instant::now();
    let _ = ime_emoji::expression_suggestions("warmup", 1);
    let common = began.elapsed();
    let began = Instant::now();
    let mut engine = JapaneseEngine::memory();
    let construct = began.elapsed();
    engine.set_input_scheme("gojuon");
    let began = Instant::now();
    engine.start(Session {
        locale: "ja-JP".parse().unwrap(),
        ..Default::default()
    });
    let start = began.elapsed();
    let began = Instant::now();
    let update = engine.process(Action::text("に"));
    let first = began.elapsed();
    assert!(!update.candidates.is_empty());
    let began = Instant::now();
    let update = engine.process(Action::text("ほん"));
    let full = began.elapsed();
    assert!(update.candidates.iter().any(|c| c.text == "日本"));
    let began = Instant::now();
    let converted = engine.process(Action::Convert);
    let convert = began.elapsed();
    assert_eq!(converted.composition.text, "日本");
    println!(
        "Japanese cold: common_warmup_us={} construct_us={} start_us={} first_kana_us={} remaining_reading_us={} convert_us={}",
        common.as_micros(),
        construct.as_micros(),
        start.as_micros(),
        first.as_micros(),
        full.as_micros(),
        convert.as_micros()
    );
}
