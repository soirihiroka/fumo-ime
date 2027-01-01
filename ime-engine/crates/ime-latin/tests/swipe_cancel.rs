use ime_core::{Action, Operation, Session, SwipePoint, SwipeStroke};
use ime_latin::{KeyboardGeometry, LatinEngine};
use ime_session::Engine;

fn stroke(id: u64, word: &str, at: u64, finished: bool) -> SwipeStroke {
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
                    .find(|k| k.key.to_char() == Some(c))
                    .unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: at + i as u64 * 40,
                }
            })
            .collect(),
    }
}
fn engine() -> LatinEngine {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session {
        private_mode: true,
        ..Session::default()
    });
    engine
}

#[test]
fn cancelled_final_sliding_contact_does_not_panic_commit_or_poison_the_next_word() {
    let mut engine = engine();
    let active = engine.process(Action::Swipe {
        strokes: vec![stroke(11, "cat", 100, false)],
    });
    assert!(!active.composition.text.is_empty());
    let cancelled = engine.process(Action::CancelSwipe { id: 11 });
    assert!(cancelled.composition.text.is_empty());
    assert!(
        !cancelled
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
    for _ in 0..3 {
        assert!(
            engine
                .process(Action::CancelSwipe { id: 11 })
                .composition
                .text
                .is_empty()
        );
        assert!(
            engine
                .process(Action::Swipe {
                    strokes: vec![stroke(11, "cat", 100, true)]
                })
                .composition
                .text
                .is_empty()
        );
    }
    let next = engine.process(Action::Swipe {
        strokes: vec![stroke(12, "dog", 500, true)],
    });
    assert_eq!(next.composition.text, "dog");
    assert!(
        !next
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text}if text==" "))
    );
}

#[test]
fn cancelling_each_contact_restores_the_preswipe_composition() {
    let mut engine = engine();
    engine.process(Action::text("pre"));
    engine.process(Action::Swipe {
        strokes: vec![stroke(21, "cat", 100, false), stroke(22, "dog", 120, false)],
    });
    engine.process(Action::CancelSwipe { id: 21 });
    let cancelled = engine.process(Action::CancelSwipe { id: 22 });
    assert_eq!(cancelled.composition.text, "pre");
    assert!(
        !cancelled
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
    assert_eq!(engine.process(Action::text("x")).composition.text, "prex");
}

#[test]
fn cancelling_a_tap_keeps_an_existing_swipe_words_spacing_and_typed_suffix() {
    let mut engine = engine();
    let recognized = engine
        .process(Action::Swipe {
            strokes: vec![stroke(31, "cat", 100, true)],
        })
        .composition
        .text;
    assert!(!recognized.is_empty());
    let prefix = format!("{recognized}s");
    assert_eq!(engine.process(Action::text("s")).composition.text, prefix);
    let mut tap = stroke(32, "a", 400, false);
    tap.sliding = false;
    engine.process(Action::Swipe { strokes: vec![tap] });
    assert_eq!(
        engine
            .process(Action::CancelSwipe { id: 32 })
            .composition
            .text,
        prefix
    );
    let next = engine.process(Action::Swipe {
        strokes: vec![stroke(33, "dog", 700, true)],
    });
    assert_eq!(next.composition.text, "dog");
    assert!(
        next.operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text}if text==&prefix))
    );
    assert!(
        next.operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text}if text==" "))
    );
}

#[test]
fn native_stationary_tap_after_completed_single_swipe_is_literal_suffix() {
    for delay in [1, 500] {
        let mut engine = engine();
        let word = engine
            .process(Action::Swipe {
                strokes: vec![stroke(41, "cat", 100, true)],
            })
            .composition
            .text;
        assert!(!word.is_empty());
        let appended = format!("{word}s");
        let mut tap = stroke(42, "s", 180 + delay, true);
        tap.sliding = false;
        let suffix = engine.process(Action::Swipe {
            strokes: vec![tap.clone()],
        });
        assert_eq!(suffix.composition.text, appended);
        assert!(
            !suffix
                .operations
                .iter()
                .any(|op| matches!(op, Operation::Commit { .. }))
        );
        assert_eq!(
            engine
                .process(Action::CancelSwipe { id: 42 })
                .composition
                .text,
            appended
        );
        assert_eq!(
            engine
                .process(Action::Swipe { strokes: vec![tap] })
                .composition
                .text,
            appended
        );
        let next = engine.process(Action::Swipe {
            strokes: vec![stroke(43, "dog", 1000, true)],
        });
        assert_eq!(next.composition.text, "dog");
        assert!(
            next.operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text}if text==&appended))
        );
        assert!(
            next.operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text}if text==" "))
        );
    }
}
