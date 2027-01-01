use ime_core::{Action, Session, SwipePoint, SwipeStroke};
use ime_japanese::JapaneseEngine;
use ime_latin::KeyboardGeometry;
use ime_session::Engine;

fn stroke(id: u64, word: &str, finished: bool) -> SwipeStroke {
    let geometry = KeyboardGeometry::qwerty();
    SwipeStroke {
        id,
        text: word.chars().next().unwrap().to_string(),
        sliding: true,
        finished,
        points: word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let key = geometry
                    .keys
                    .iter()
                    .find(|key| key.key.to_char() == Some(c))
                    .unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: 100 + i as u64 * 90,
                }
            })
            .collect(),
    }
}

#[test]
fn cancelling_final_japanese_sliding_contact_restores_and_recovers() {
    let mut engine = JapaneseEngine::memory();
    engine.update_geometry(KeyboardGeometry::qwerty());
    engine.start(Session {
        locale: "ja-JP".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    let live = engine.process(Action::Swipe {
        strokes: vec![stroke(1, "nihon", false)],
    });
    assert!(!live.composition.text.is_empty());
    let cancelled = engine.process(Action::CancelSwipe { id: 1 });
    assert!(cancelled.composition.text.is_empty());
    assert!(
        engine
            .process(Action::CancelSwipe { id: 1 })
            .composition
            .text
            .is_empty()
    );
    assert!(
        engine
            .process(Action::Swipe {
                strokes: vec![stroke(1, "nihon", true)]
            })
            .composition
            .text
            .is_empty(),
        "Late cancelled contact must not return"
    );
    let recovered = engine.process(Action::Swipe {
        strokes: vec![stroke(2, "nihon", true)],
    });
    assert_eq!(recovered.composition.reading, "にほん");
    assert!(
        recovered
            .candidates
            .iter()
            .any(|candidate| candidate.text == "日本")
    );
}

#[test]
fn stray_cancel_empty_and_malformed_frames_preserve_existing_kana_caret() {
    let mut engine = JapaneseEngine::memory();
    engine.start(Session {
        private_mode: true,
        ..Default::default()
    });
    engine.process(Action::text("かな"));
    let before = engine.process(Action::MoveCursor { delta: -1 }).composition;
    let mut empty = stroke(7, "nihon", false);
    empty.points.clear();
    let mut nan = stroke(8, "nihon", false);
    nan.points[0].x = f32::NAN;
    let mut reversed = stroke(9, "nihon", false);
    reversed.points[1].time = 0;
    for action in [
        Action::CancelSwipe { id: 99 },
        Action::Swipe { strokes: vec![] },
        Action::Swipe {
            strokes: vec![empty],
        },
        Action::Swipe { strokes: vec![nan] },
        Action::Swipe {
            strokes: vec![reversed],
        },
        Action::CancelSwipe { id: 8 },
    ] {
        let update = engine.process(action);
        assert_eq!(update.composition, before);
        assert!(
            !update
                .operations
                .iter()
                .any(|op| matches!(op, ime_core::Operation::Commit { .. }))
        );
    }
    engine.process(Action::Swipe {
        strokes: vec![stroke(10, "nihon", false)],
    });
    let cancelled = engine.process(Action::CancelSwipe { id: 10 });
    assert_eq!(cancelled.composition, before);
}

#[test]
fn cancelling_real_contact_restores_converted_clauses_but_stray_cancel_does_not_undo_typing() {
    let mut engine = JapaneseEngine::memory();
    engine.start(Session {
        private_mode: true,
        ..Default::default()
    });
    engine.process(Action::text("nihon"));
    let before = engine.process(Action::Convert).composition;
    assert_eq!(before.text, "日本");
    engine.process(Action::Swipe {
        strokes: vec![stroke(20, "nihon", false)],
    });
    let cancelled = engine.process(Action::CancelSwipe { id: 20 });
    assert_eq!(cancelled.composition, before);
    let typed = engine.process(Action::text("あ")).composition;
    assert_eq!(
        engine.process(Action::CancelSwipe { id: 20 }).composition,
        typed
    );
    assert_eq!(
        engine.process(Action::CancelSwipe { id: 999 }).composition,
        typed
    );
}

#[test]
fn repeated_contact_cancellation_and_recovery_do_not_accumulate_composition() {
    let mut engine = JapaneseEngine::memory();
    engine.update_geometry(KeyboardGeometry::qwerty());
    engine.start(Session {
        locale: "ja-JP".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    let empty = engine
        .process(Action::CancelSwipe { id: u64::MAX })
        .composition;
    for cycle in 0..200u64 {
        let cancelled_id = cycle * 2 + 1;
        let recovered_id = cancelled_id + 1;
        assert!(
            !engine
                .process(Action::Swipe {
                    strokes: vec![stroke(cancelled_id, "nihon", false)]
                })
                .composition
                .text
                .is_empty()
        );
        for action in [
            Action::CancelSwipe { id: cancelled_id },
            Action::CancelSwipe { id: cancelled_id },
            Action::Swipe {
                strokes: vec![stroke(cancelled_id, "nihon", true)],
            },
        ] {
            let update = engine.process(action);
            assert_eq!(
                update.composition, empty,
                "cancelled contact returned at cycle {cycle}"
            );
            assert!(
                !update
                    .operations
                    .iter()
                    .any(|op| matches!(op, ime_core::Operation::Commit { .. })),
                "unexpected commit at cycle {cycle}"
            );
        }
        let recovered = engine.process(Action::Swipe {
            strokes: vec![stroke(recovered_id, "nihon", true)],
        });
        assert_eq!(
            recovered.composition.reading, "にほん",
            "fresh recovery failed at cycle {cycle}"
        );
        assert!(
            recovered
                .candidates
                .iter()
                .any(|candidate| candidate.text == "日本")
        );
        assert_eq!(
            engine
                .process(Action::CancelSwipe { id: recovered_id })
                .composition,
            empty
        );
    }
}

#[test]
fn completed_nihon_swipe_then_native_stationary_tap_appends_confirmed_kana() {
    let mut engine = JapaneseEngine::memory();
    let geometry = KeyboardGeometry::qwerty();
    engine.update_geometry(geometry.clone());
    engine.start(Session {
        locale: "ja-JP".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![stroke(1, "nihon", true)]
            })
            .composition
            .reading,
        "にほん"
    );
    let key = geometry
        .keys
        .iter()
        .find(|key| key.key.to_char() == Some('a'))
        .unwrap();
    let point = SwipePoint {
        x: key.x + key.width / 2.,
        y: key.y + key.height / 2.,
        time: 1000,
    };
    let update = engine.process(Action::Swipe {
        strokes: vec![SwipeStroke {
            id: 2,
            text: "a".into(),
            sliding: false,
            finished: true,
            points: vec![point],
        }],
    });
    assert_eq!(update.composition.text, "にほんあ", "{:?}", update);
}
