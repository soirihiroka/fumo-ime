//! Trusted static phonetic vocabularies for the existing Qwerty glide path.
use ime_latin::LatinDictionary;
use std::sync::{Arc, OnceLock};

fn asset(hant: bool) -> &'static [u8] {
    if hant {
        ime_data::bytes!("pinyin-swipe/hant.bin")
    } else {
        ime_data::bytes!("pinyin-swipe/hans.bin")
    }
}
pub(crate) fn dictionary(hant: bool) -> Arc<LatinDictionary> {
    static SIMPLIFIED: OnceLock<Arc<LatinDictionary>> = OnceLock::new();
    static TRADITIONAL: OnceLock<Arc<LatinDictionary>> = OnceLock::new();
    let cache = if hant { &TRADITIONAL } else { &SIMPLIFIED };
    cache
        .get_or_init(|| Arc::new(LatinDictionary::from_static_compiled(asset(hant))))
        .clone()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::PinyinEngine;
    use ime_core::{Action, Session, SwipePoint, SwipeStroke};
    use ime_session::{Decoder, Engine};
    fn engine(hant: bool) -> PinyinEngine {
        let mut engine = PinyinEngine::default();
        engine.start(Session {
            locale: if hant { "zh-TW" } else { "zh-CN" }.parse().unwrap(),
            ..Session::default()
        });
        engine
    }
    fn stroke(word: &str, id: u64) -> Action {
        let geometry = ime_latin::KeyboardGeometry::qwerty();
        Action::Swipe {
            strokes: vec![SwipeStroke {
                id,
                text: word.chars().next().unwrap().to_string(),
                sliding: true,
                finished: true,
                points: word
                    .chars()
                    .enumerate()
                    .map(|(i, letter)| {
                        let key = geometry
                            .keys
                            .iter()
                            .find(|key| key.key.to_char() == Some(letter))
                            .unwrap();
                        SwipePoint {
                            x: key.x + key.width / 2.,
                            y: key.y + key.height / 2.,
                            time: 100 + i as u64 * 90,
                        }
                    })
                    .collect(),
            }],
        }
    }
    #[test]
    fn compiled_phonetic_entries_and_glide_readings_equal_original_from_words() {
        for hant in [false, true] {
            let engine = engine(hant);
            let original = Arc::new(LatinDictionary::from_words(engine.key_training_samples()));
            let packed = Arc::new(LatinDictionary::from_static_compiled(asset(hant)));
            assert_eq!(original.entries(), packed.entries(), "hant={hant}");
            let mut a = ime_latin::PhoneticSwipe::new(
                original,
                engine.session(),
                ime_latin::KeyboardGeometry::qwerty(),
                None,
            );
            let mut b = ime_latin::PhoneticSwipe::new(
                packed,
                engine.session(),
                ime_latin::KeyboardGeometry::qwerty(),
                None,
            );
            for (id, word) in ["nihao", "zhongguo", "shijie", "xiexie"]
                .into_iter()
                .enumerate()
            {
                let action = stroke(word, id as u64 + 1);
                assert_eq!(
                    a.process(action.clone(), engine.settings()),
                    b.process(action, engine.settings()),
                    "{word} hant={hant}"
                );
                a.sync("");
                b.sync("");
            }
        }
    }
    #[cfg(feature = "compile-swipe")]
    #[test]
    fn complete_phonetic_packs_equal_original_compiler_bytes() {
        for hant in [false, true] {
            let engine = engine(hant);
            let original = LatinDictionary::from_words(engine.key_training_samples());
            assert_eq!(
                ime_latin::compile_dictionary(&original),
                asset(hant),
                "hant={hant}"
            );
        }
    }
    #[test]
    #[ignore = "Explicit fresh-engine first-swipe latency audit, no warmup"]
    fn native_first_swipe_latency_audit() {
        for hant in [false, true] {
            let mut engine = engine(hant);
            engine.update_geometry(ime_latin::KeyboardGeometry::qwerty());
            assert!(engine.dictionary.get().is_none());
            assert!(engine.swipe_vocabulary.is_none());
            let begin = std::time::Instant::now();
            let update = engine.process(stroke("nihao", 1));
            let cold = begin.elapsed().as_micros();
            assert!(
                update
                    .candidates
                    .iter()
                    .any(|candidate| candidate.text == "你好"),
                "{update:?}"
            );
            println!(
                "PINYIN_SWIPE_COLD hant={hant} total_us={cold} candidates={} reading={:?}",
                update.candidates.len(),
                update.composition.reading
            );
            assert!(cold < 20_000, "First swipe exceeded20ms: {cold}us");
            let mut samples = Vec::new();
            for id in 2..42 {
                engine.process(Action::Cancel);
                let begin = std::time::Instant::now();
                engine.process(stroke("nihao", id));
                samples.push(begin.elapsed().as_nanos());
            }
            samples.sort();
            println!(
                "PINYIN_SWIPE_WARM hant={hant} samples={} p50_us={} p95_us={} max_us={}",
                samples.len(),
                samples[samples.len() / 2] / 1000,
                samples[samples.len() * 95 / 100] / 1000,
                samples.last().unwrap() / 1000
            );
        }
    }
}
