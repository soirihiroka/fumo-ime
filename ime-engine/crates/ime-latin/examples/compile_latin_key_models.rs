//! Compile exact bundled decoder samples before shipping, not on first Start.
use ime_core::{Locale, Session};
use ime_latin::LatinEngine;
use ime_prediction::CharNGramModel;
use ime_session::{Decoder, Engine};
use std::{path::PathBuf, time::Instant};
fn main() {
    let output = PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&output).unwrap();
    for (id, tag) in [
        ("en", "en-US"),
        ("he", "he-IL"),
        ("ar", "ar-SA"),
        ("hi", "hi-IN"),
        ("de", "de-DE"),
        ("es", "es-ES"),
        ("fr", "fr-FR"),
        ("it", "it-IT"),
        ("pt-br", "pt-BR"),
        ("ru", "ru-RU"),
        ("cs", "cs-CZ"),
        ("da", "da-DK"),
        ("el", "el-GR"),
        ("fi", "fi-FI"),
        ("hr", "hr-HR"),
        ("lt", "lt-LT"),
        ("lv", "lv-LV"),
        ("nb", "nb-NO"),
        ("nl", "nl-NL"),
        ("pl", "pl-PL"),
        ("pt-pt", "pt-PT"),
        ("ro", "ro-RO"),
        ("sl", "sl-SI"),
        ("sr", "sr-RS"),
        ("sv", "sv-SE"),
        ("tr", "tr-TR"),
    ] {
        let start = Instant::now();
        let locale: Locale = tag.parse().unwrap();
        let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
        engine.start(Session {
            locale,
            ..Default::default()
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
