//! Compile exactly the old from_words phonetic corpora, including its weighting.
use ime_core::Session;
use ime_pinyin::PinyinEngine;
use ime_session::{Decoder, Engine};
fn main() {
    let output = std::env::args().nth(1).expect("output directory");
    let output = std::path::Path::new(&output);
    std::fs::create_dir_all(output).unwrap();
    for (id, locale) in [("hans", "zh-CN"), ("hant", "zh-TW")] {
        let mut engine = PinyinEngine::default();
        engine.start(Session {
            locale: locale.parse().unwrap(),
            ..Session::default()
        });
        let words = engine.key_training_samples();
        let input_words = words.len();
        let dictionary = ime_latin::LatinDictionary::from_words(words);
        let entries = dictionary.entries().len();
        let bytes = ime_latin::compile_dictionary(&dictionary);
        let path = output.join(format!("{id}.bin"));
        let temporary = path.with_extension("writing");
        std::fs::write(&temporary, &bytes).unwrap();
        std::fs::rename(temporary, path).unwrap();
        println!(
            "PINYIN_SWIPE\t{id}\t{locale}\t{input_words}\t{entries}\t{}",
            bytes.len()
        );
    }
}
