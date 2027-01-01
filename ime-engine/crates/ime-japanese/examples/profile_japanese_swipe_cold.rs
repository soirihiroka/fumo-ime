//! Fresh-process first-glide audit using the same decoder/geometry as the host.
use ime_core::{Action, Session, SwipePoint, SwipeStroke};
use ime_japanese::JapaneseEngine;
use ime_session::Engine;
use std::time::Instant;
pub fn main() {
    let _ = ime_emoji::expression_suggestions("warmup", 1);
    let geometry = ime_latin::KeyboardGeometry::qwerty();
    let mut engine = JapaneseEngine::memory();
    engine.update_geometry(geometry.clone());
    engine.start(Session {
        locale: "ja-JP".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    let points = "nihon"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let k = geometry
                .keys
                .iter()
                .find(|k| k.key.to_char() == Some(c))
                .unwrap();
            SwipePoint {
                x: k.x + k.width / 2.,
                y: k.y + k.height / 2.,
                time: 100 + i as u64 * 90,
            }
        })
        .collect();
    let began = Instant::now();
    let update = engine.process(Action::Swipe {
        strokes: vec![SwipeStroke {
            id: 1,
            text: "n".into(),
            sliding: true,
            finished: true,
            points,
        }],
    });
    let elapsed = began.elapsed();
    assert!(
        update.candidates.iter().any(|c| c.text == "日本"),
        "{:?}",
        update.candidates
    );
    println!(
        "Japanese cold first-swipe us={} composition={} candidates={}",
        elapsed.as_micros(),
        update.composition.text,
        update.candidates.len()
    );
}
