//! All Japanese layouts share the existing romaji+kana weighted input corpus.
use ime_japanese::JapaneseEngine;
use ime_prediction::CharNGramModel;
use ime_session::Decoder;
use std::{path::PathBuf, time::Instant};
fn main() {
    let output = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&output).unwrap();
    let start = Instant::now();
    let samples = JapaneseEngine::memory().key_training_samples();
    let count = samples.len();
    let model = CharNGramModel::train_weighted(3, samples);
    let bytes = rmp_serde::to_vec_named(&model).unwrap();
    std::fs::write(output.join("japanese.msgpack"), &bytes).unwrap();
    println!(
        "japanese\t{count}\t{}\t{}",
        bytes.len(),
        start.elapsed().as_micros()
    );
}
