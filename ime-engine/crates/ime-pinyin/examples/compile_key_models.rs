//! Regenerate bundled character n-grams from the actual decoder training samples.
//! Source tables and licenses remain authoritative; this only compiles counts.
use ime_core::Session;
use ime_pinyin::{ChineseInputMethod, PinyinEngine};
use ime_prediction::CharNGramModel;
use ime_session::{Decoder, Engine};
use std::{path::PathBuf, time::Instant};
fn main() {
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .expect("output directory");
    std::fs::create_dir_all(&output).unwrap();
    for (id, method, locale) in [
        ("pinyin-hans", ChineseInputMethod::Pinyin, "zh-CN"),
        ("pinyin-hant", ChineseInputMethod::Pinyin, "zh-TW"),
        ("pinyin9-hans", ChineseInputMethod::Pinyin9, "zh-CN"),
        ("pinyin9-hant", ChineseInputMethod::Pinyin9, "zh-TW"),
        ("shuangpin-hans", ChineseInputMethod::Shuangpin, "zh-CN"),
        ("shuangpin-hant", ChineseInputMethod::Shuangpin, "zh-TW"),
        ("zhuyin", ChineseInputMethod::Zhuyin, "zh-TW"),
        ("zhuyin9", ChineseInputMethod::Zhuyin9, "zh-TW"),
        ("cangjie", ChineseInputMethod::Cangjie, "zh-TW"),
        ("quick", ChineseInputMethod::Quick, "zh-TW"),
        ("wubi", ChineseInputMethod::Wubi, "zh-CN"),
        ("stroke", ChineseInputMethod::Stroke, "zh-CN"),
    ] {
        let start = Instant::now();
        let mut engine = PinyinEngine::default();
        engine.set_input_method(method).unwrap();
        engine.start(Session {
            locale: locale.parse().unwrap(),
            ..Session::default()
        });
        let samples = engine.key_training_samples();
        let count = samples.len();
        let model = CharNGramModel::train_weighted(3, samples);
        let bytes = rmp_serde::to_vec_named(&model).unwrap();
        std::fs::write(output.join(format!("{id}.msgpack")), &bytes).unwrap();
        println!(
            "{id}\t{count}\t{}\t{}",
            bytes.len(),
            start.elapsed().as_micros()
        );
    }
}
