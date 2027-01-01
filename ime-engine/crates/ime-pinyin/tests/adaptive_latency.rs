//! Explicit native audit executable; also runnable with cargo-ndk on Android.
use ime_core::Session;
use ime_pinyin::{ChineseInputMethod, PinyinEngine, bundled_key_prediction_model};
use ime_prediction::CharNGramModel;
use ime_session::{Decoder, Engine};
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "Explicit device/host latency audit; not an Android frame benchmark"]
fn native_adaptive_model_latency_audit() {
    for (method, locale, contexts) in [
        (
            ChineseInputMethod::Pinyin9,
            "zh-CN",
            ["6", "64", "644", "6442"],
        ),
        (
            ChineseInputMethod::Zhuyin,
            "zh-TW",
            ["ㄋ", "ㄋㄧ", "ㄏ", "ㄏㄠ"],
        ),
        (ChineseInputMethod::Cangjie, "zh-TW", ["o", "on", "n", "of"]),
    ] {
        let mut engine = PinyinEngine::default();
        engine.set_input_method(method).unwrap();
        engine.start(Session {
            locale: locale.parse().unwrap(),
            ..Session::default()
        });
        let begin = Instant::now();
        let prepared = bundled_key_prediction_model(method, &engine.session().locale).unwrap();
        let prepared_us = begin.elapsed().as_micros();
        let begin = Instant::now();
        let samples = engine.key_training_samples();
        let sample_count = samples.len();
        let dictionary_us = begin.elapsed().as_micros();
        let begin = Instant::now();
        let model = CharNGramModel::train_weighted(3, samples);
        let training_us = begin.elapsed().as_micros();
        assert_eq!(
            *prepared, model,
            "Compiled model must equal actual decoder training on this platform"
        );
        let model = prepared;
        let mut durations = Vec::new();
        for _ in 0..250 {
            for context in contexts {
                let begin = Instant::now();
                let probabilities = model.probabilities(black_box(context));
                durations.push(begin.elapsed().as_nanos());
                let sum: f32 = probabilities.iter().map(|p| p.probability).sum();
                assert!((sum - 1.).abs() < 0.001);
                black_box(probabilities);
            }
        }
        assert_ne!(
            model.probabilities(contexts[0]),
            model.probabilities(contexts[3])
        );
        durations.sort();
        let p95 = durations[durations.len() * 95 / 100];
        println!(
            "ADAPTIVE_LATENCY method={method:?} training_samples={sample_count} prepared_model_us={prepared_us} dictionary_us={dictionary_us} training_us={training_us} samples={} p50_us={} p95_us={} max_us={}",
            durations.len(),
            durations[durations.len() / 2] / 1000,
            p95 / 1000,
            durations.last().unwrap() / 1000
        );
        assert!(
            p95 < 16_700_000,
            "Context probabilities exceeded a 60Hz frame budget"
        );
    }
}
