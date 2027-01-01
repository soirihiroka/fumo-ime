//! Runtime integration: no user's storage, no resetting learned data. Run with
//! `--features neural --test neural_learning -- --ignored` and a CPU ORT library.
#![cfg(feature = "neural")]
use ime_core::{Action, EngineSettings, Operation, Session, SwipePoint, SwipeStroke};
use ime_latin::{KeyboardGeometry, LatinEngine};
use ime_session::Engine;

fn stroke(id: u64, text: &str, below: f32, dwell: u64) -> SwipeStroke {
    let geometry = KeyboardGeometry::qwerty();
    let mut points: Vec<_> = text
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
                time: 100 + i as u64 * 100,
            }
        })
        .collect();
    let final_point = points.last_mut().unwrap();
    final_point.y += below;
    let final_point = *final_point;
    if dwell > 0 {
        points.push(SwipePoint {
            time: final_point.time + dwell,
            ..final_point
        });
    }
    // Three-letter HIS still has four observations, without manufacturing an
    // initial T or deriving any keycode from the expected candidate.
    if points.len() == 3 {
        let a = points[0];
        let b = points[1];
        points.insert(
            1,
            SwipePoint {
                x: (a.x + b.x) / 2.,
                y: (a.y + b.y) / 2.,
                time: (a.time + b.time) / 2,
            },
        );
    }
    SwipeStroke {
        id,
        text: text.chars().next().unwrap().to_string(),
        points,
        finished: true,
        sliding: true,
    }
}
fn make_engine(path: &std::path::Path) -> LatinEngine {
    let mut engine = LatinEngine::bundled(Some(path.into())).unwrap();
    engine.update_geometry(KeyboardGeometry::qwerty());
    engine.configure(EngineSettings {
        candidate_count: 10,
        block_potentially_offensive: false,
        personalized_suggestions: true,
        ..Default::default()
    });
    engine
}
#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn persisted_corrections_are_priors_not_independent_recognizers() {
    let directory = tempfile::tempdir().unwrap();
    let mut engine = make_engine(directory.path());
    // Explicitly choosing HIS for an ambiguous old trajectory is legitimate
    // history. It may bias ambiguous evidence, never replace all future scores.
    for id in 1..=4 {
        engine.start(Session::default());
        let result = engine.process(Action::Swipe {
            strokes: vec![stroke(id, "this", 0.35, 60)],
        });
        let his = result
            .candidates
            .iter()
            .find(|c| c.text == "his")
            .expect("HIS alternative")
            .id
            .clone();
        let commit = engine.process(Action::SelectCandidate { id: his });
        assert!(commit.operations.contains(&Operation::Commit {
            text: "his ".into()
        }));
    }
    engine.flush().unwrap();
    drop(engine);
    let mut engine = make_engine(directory.path());
    engine.start(Session::default()); // session start refreshes lazily loaded stores
    assert!(
        engine
            .user_dictionary()
            .entries(&Session::default().locale, true)
            .any(|entry| entry.learned && entry.text == "his" && entry.use_count >= 4),
        "history survived reopening"
    );
    let mut id = 10;
    for below in [0., 0.15, 0.35, 0.55, 0.75] {
        for dwell in [0, 60, 120] {
            engine.start(Session::default());
            let result = engine.process(Action::Swipe {
                strokes: vec![stroke(id, "this", below, dwell)],
            });
            id += 1;
            assert_eq!(
                result.composition.text, "this",
                "below={below} dwell={dwell}: {:?}",
                result.candidates
            );
            assert!(
                result.candidates.iter().any(|c| c.text == "his"),
                "learned alternative remains available"
            );
            engine.start(Session::default());
            let result = engine.process(Action::Swipe {
                strokes: vec![stroke(id, "his", below, dwell)],
            });
            id += 1;
            assert_eq!(
                result.composition.text, "his",
                "actual HIS below={below} dwell={dwell}: {:?}",
                result.candidates
            );
        }
    }
}
#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn persisted_custom_word_remains_swipeable_on_its_own_path() {
    let directory = tempfile::tempdir().unwrap();
    let mut engine = make_engine(directory.path());
    engine
        .user_dictionary()
        .add_word(&Session::default().locale, "fumokey".into(), 250, None);
    engine.flush().unwrap();
    drop(engine);
    let mut engine = make_engine(directory.path());
    engine.start(Session::default());
    let result = engine.process(Action::Swipe {
        strokes: vec![stroke(1, "fumokey", 0., 0)],
    });
    assert_eq!(
        result.composition.text, "fumokey",
        "{:?}",
        result.candidates
    );
    engine.start(Session::default());
    let result = engine.process(Action::Swipe {
        strokes: vec![stroke(2, "this", 0.35, 80)],
    });
    assert_eq!(result.composition.text, "this", "{:?}", result.candidates);
}

#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn learned_neural_merge_preserves_case_and_typed_suffix() {
    let directory = tempfile::tempdir().unwrap();
    let mut engine = make_engine(directory.path());
    engine
        .user_dictionary()
        .add_word(&Session::default().locale, "his".into(), 250, None);
    engine.start(Session::default());
    let mut upper = stroke(1, "this", 0.55, 80);
    upper.text = "T".into();
    let result = engine.process(Action::Swipe {
        strokes: vec![upper],
    });
    assert_eq!(result.composition.text, "This", "{:?}", result.candidates);
    let suffix = engine.process(Action::text("z"));
    assert_eq!(suffix.composition.text, "Thisz");
    let commit = engine.process(Action::Space);
    assert!(commit.operations.contains(&Operation::Commit {
        text: "Thisz".into()
    }));
}

#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn model_capacity_fallback_preserves_long_custom_words_without_hijacking_common_words() {
    for word in [
        "thiskeyboarditerationcustomwordss",
        "thiskeyboarditerationcustomvocabulariesmorewords",
    ] {
        assert!((33..=48).contains(&word.len()));
        let directory = tempfile::tempdir().unwrap();
        let mut engine = make_engine(directory.path());
        engine
            .user_dictionary()
            .add_word(&Session::default().locale, word.into(), 250, None);
        engine.flush().unwrap();
        drop(engine);
        let mut engine = make_engine(directory.path());
        engine.start(Session::default());
        let result = engine.process(Action::Swipe {
            strokes: vec![stroke(1, word, 0., 0)],
        });
        assert_eq!(result.composition.text, word, "{:?}", result.candidates);
        for (id, short) in [(2, "this"), (3, "his")] {
            engine.start(Session::default());
            let result = engine.process(Action::Swipe {
                strokes: vec![stroke(id, short, 0.35, 80)],
            });
            assert_eq!(
                result.composition.text, short,
                "long custom={word}: {:?}",
                result.candidates
            );
        }
    }
}

#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn manual_full_rewrite_handles_native_taps_cancel_restore_and_candidate_exclusion() {
    for select_candidate in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let mut engine = make_engine(directory.path());
        engine.start(Session::default());
        assert_eq!(
            engine
                .process(Action::Swipe {
                    strokes: vec![stroke(1, "help", 0., 0)]
                })
                .composition
                .text,
            "help"
        );
        for _ in 0..4 {
            engine.process(Action::Delete);
        }
        // An abandoned native tap must restore the erased-word provenance.
        let mut cancelled = stroke(2, "w", 0., 0);
        cancelled.sliding = false;
        cancelled.finished = false;
        engine.process(Action::Swipe {
            strokes: vec![cancelled],
        });
        assert!(
            engine
                .process(Action::CancelSwipe { id: 2 })
                .composition
                .text
                .is_empty()
        );
        for (i, c) in "world".chars().enumerate() {
            let mut tap = stroke(10 + i as u64, &c.to_string(), 0., 0);
            tap.sliding = false;
            tap.points[0].time = 500 + i as u64 * 100;
            engine.process(Action::Swipe { strokes: vec![tap] });
        }
        if select_candidate {
            let result = engine.process(Action::text(""));
            let id = result
                .candidates
                .iter()
                .find(|c| c.text == "world")
                .unwrap()
                .id
                .clone();
            engine.process(Action::SelectCandidate { id });
        } else {
            engine.process(Action::Space);
        }
        engine.flush().unwrap();
        drop(engine);
        let mut engine = make_engine(directory.path());
        engine.start(Session::default());
        let result = engine.process(Action::Swipe {
            strokes: vec![stroke(50, "help", 0., 0)],
        });
        assert_eq!(
            result.composition.text,
            if select_candidate { "help" } else { "world" },
            "selection={select_candidate}: {:?}",
            result.candidates
        );
        engine.reset_swipe_learning(&Session::default().locale, None);
        engine.start(Session::default());
        assert_eq!(
            engine
                .process(Action::Swipe {
                    strokes: vec![stroke(51, "help", 0., 0)]
                })
                .composition
                .text,
            "help"
        );
    }
}

#[test]
#[ignore = "requires the pinned CPU ONNX Runtime; exercises actual neural inference"]
fn empty_word_boundaries_do_not_leak_explicit_remap_provenance() {
    for boundary in [
        Action::Space,
        Action::Enter,
        Action::text(","),
        Action::MoveCursor { delta: 0 },
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut engine = make_engine(directory.path());
        engine.start(Session::default());
        assert_eq!(
            engine
                .process(Action::Swipe {
                    strokes: vec![stroke(1, "help", 0., 0)]
                })
                .composition
                .text,
            "help"
        );
        for _ in 0..4 {
            engine.process(Action::Delete);
        }
        engine.process(boundary.clone());
        engine.process(Action::text("world"));
        engine.process(Action::Space);
        engine.flush().unwrap();
        drop(engine);
        let mut engine = make_engine(directory.path());
        engine.start(Session::default());
        let result = engine.process(Action::Swipe {
            strokes: vec![stroke(2, "help", 0., 0)],
        });
        assert_eq!(
            result.composition.text, "help",
            "boundary={boundary:?}: {:?}",
            result.candidates
        );
    }
}
