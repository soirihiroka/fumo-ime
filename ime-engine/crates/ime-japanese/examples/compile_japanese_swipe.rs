//! Compile the unchanged romaji phonetic vocabulary/gesture search once offline.
use ime_japanese::JapaneseEngine;
use ime_session::Decoder;
use std::path::PathBuf;
fn main() {
    let output = PathBuf::from(std::env::args().nth(1).expect("output file"));
    let samples = JapaneseEngine::memory().key_training_samples();
    let sample_count = samples.len();
    let dictionary = ime_latin::LatinDictionary::from_words(samples);
    let entries = dictionary.entries().len();
    let bytes = ime_latin::compile_dictionary(&dictionary);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&output, &bytes).unwrap();
    println!(
        "weighted_samples={sample_count} entries={entries} bytes={}",
        bytes.len()
    );
}
