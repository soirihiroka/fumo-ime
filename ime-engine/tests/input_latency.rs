//! Reproducible release-mode input latency probe; opt in because timing is host-specific.
use ime_core::{Action, Language, Session};
use ime_engine::{ImeEngine, Request, Response};
use std::time::Instant;

#[test]
#[ignore = "run with --release --ignored --nocapture to measure local performance"]
fn input_and_delete_latency() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, text) in [
        (Language::Latin, "en-US", "actuallykeyboard"),
        (Language::Japanese, "ja-JP", "nihongonyuuryoku"),
        (Language::Chinese, "zh-CN", "zhongwenshurufa"),
        (Language::Japanese, "ja-JP", "nihkn"),
        (Language::Chinese, "zh-CN", "cso"),
    ] {
        engine
            .request(Request::Start {
                language,
                session: Session {
                    locale: locale.parse().unwrap(),
                    ..Session::default()
                },
            })
            .unwrap();
        let mut samples = Vec::new();
        for _ in 0..3 {
            for action in text
                .chars()
                .map(|c| Action::text(c.to_string()))
                .chain(text.chars().map(|_| Action::Delete))
            {
                let begin = Instant::now();
                assert!(matches!(
                    engine.request(Request::Input { action }).unwrap(),
                    Response::Update(_)
                ));
                samples.push(begin.elapsed().as_secs_f64() * 1000.);
            }
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{language:?} {text}: n={} p50={:.2}ms p95={:.2}ms max={:.2}ms",
            samples.len(),
            samples[samples.len() / 2],
            samples[samples.len() * 95 / 100],
            samples.last().unwrap()
        );
    }
}
