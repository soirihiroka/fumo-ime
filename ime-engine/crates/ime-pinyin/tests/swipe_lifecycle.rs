use ime_core::{Action, EngineSettings, Operation, Session, SwipePoint, SwipeStroke};
use ime_latin::KeyboardGeometry;
use ime_pinyin::PinyinEngine;
use ime_session::{Decoder, Engine};

fn engine(hant: bool) -> PinyinEngine {
    let mut engine = PinyinEngine::default();
    engine.start(Session {
        locale: if hant { "zh-TW" } else { "zh-CN" }.parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    engine.update_geometry(KeyboardGeometry::qwerty());
    engine.configure(EngineSettings {
        candidate_count: 48,
        auto_space_between_swipes: true,
        ..engine.settings().clone()
    });
    engine
}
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
            .map(|(index, letter)| {
                let key = geometry
                    .keys
                    .iter()
                    .find(|key| key.key.to_char() == Some(letter))
                    .unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: at + index as u64 * 40,
                }
            })
            .collect(),
    }
}
fn no_commit(operations: &[Operation]) {
    assert!(
        !operations
            .iter()
            .any(|operation| matches!(operation, Operation::Commit { .. })),
        "{operations:?}"
    );
}

#[test]
fn stray_cancel_empty_and_malformed_frames_preserve_pinyin_text_and_caret() {
    for hant in [false, true] {
        let mut engine = engine(hant);
        engine.process(Action::text("nihao"));
        let before = engine.process(Action::MoveCursor { delta: -3 }).composition;
        let mut empty = stroke(1, "nihao", 100, false);
        empty.points.clear();
        let mut nan = stroke(2, "nihao", 100, false);
        nan.points[0].x = f32::NAN;
        let mut reversed = stroke(3, "nihao", 100, false);
        reversed.points[1].time = 0;
        for action in [
            Action::CancelSwipe { id: 999 },
            Action::Swipe { strokes: vec![] },
            Action::Swipe {
                strokes: vec![empty],
            },
            Action::Swipe { strokes: vec![nan] },
            Action::Swipe {
                strokes: vec![reversed],
            },
        ] {
            let update = engine.process(action);
            assert_eq!(update.composition, before, "hant={hant}");
            no_commit(&update.operations);
        }
        engine.process(Action::Swipe {
            strokes: vec![stroke(4, "nihao", 200, false)],
        });
        let cancelled = engine.process(Action::CancelSwipe { id: 4 });
        assert_eq!(cancelled.composition, before);
        no_commit(&cancelled.operations);
        assert_eq!(
            engine.process(Action::text("x")).composition.reading,
            "nixhao"
        );
    }
}

#[test]
fn cancelling_all_contacts_restores_fixed_han_prefix_and_editable_reading_caret() {
    for hant in [false, true] {
        let mut engine = engine(hant);
        let choices = engine.process(Action::text("zhongguoren")).candidates;
        let id = choices
            .iter()
            .find(|candidate| candidate.text == if hant { "中國" } else { "中国" })
            .unwrap_or_else(|| panic!("{hant}: {choices:?}"))
            .id
            .clone();
        engine.process(Action::SelectCandidate { id });
        let before = engine.process(Action::MoveCursor { delta: -1 }).composition;
        assert!(before.text.ends_with("ren"));
        assert!(before.cursor < before.text.len());
        engine.process(Action::Swipe {
            strokes: vec![stroke(10, "ni", 100, false), stroke(11, "hao", 120, false)],
        });
        engine.process(Action::CancelSwipe { id: 10 });
        let cancelled = engine.process(Action::CancelSwipe { id: 11 });
        assert_eq!(cancelled.composition, before);
        no_commit(&cancelled.operations);
        let typed = engine.process(Action::text("x")).composition;
        assert!(typed.text.ends_with("rexn"));
        assert_eq!(
            engine.process(Action::CancelSwipe { id: 11 }).composition,
            typed
        );
        assert_eq!(
            engine.process(Action::CancelSwipe { id: 999 }).composition,
            typed
        );
    }
}

#[test]
fn cancellation_retires_late_frames_and_next_chinese_word_starts_without_spacing_debris() {
    for hant in [false, true] {
        let mut engine = engine(hant);
        let empty = engine
            .process(Action::CancelSwipe { id: u64::MAX })
            .composition;
        for cycle in 0..40u64 {
            let id = cycle * 2 + 1;
            assert!(
                !engine
                    .process(Action::Swipe {
                        strokes: vec![stroke(id, "nihao", 100 + cycle * 1000, false)]
                    })
                    .composition
                    .text
                    .is_empty()
            );
            for action in [
                Action::CancelSwipe { id },
                Action::CancelSwipe { id },
                Action::Swipe {
                    strokes: vec![stroke(id, "nihao", 100 + cycle * 1000, true)],
                },
            ] {
                let update = engine.process(action);
                assert_eq!(update.composition, empty, "hant={hant} cycle={cycle}");
                no_commit(&update.operations);
            }
            let recovered = engine.process(Action::Swipe {
                strokes: vec![stroke(id + 1, "nihao", 500 + cycle * 1000, true)],
            });
            assert_eq!(recovered.composition.reading, "nihao");
            assert!(
                recovered
                    .candidates
                    .iter()
                    .any(|candidate| candidate.text == "你好")
            );
            no_commit(&recovered.operations);
            assert_eq!(
                engine
                    .process(Action::CancelSwipe { id: id + 1 })
                    .composition,
                empty
            );
        }
    }
}

#[test]
fn cancelling_new_word_does_not_resurrect_the_already_committed_chinese_phrase() {
    for hant in [false, true] {
        let mut engine = engine(hant);
        let first = engine.process(Action::Swipe {
            strokes: vec![stroke(1, "nihao", 100, true)],
        });
        assert!(
            first
                .candidates
                .iter()
                .any(|candidate| candidate.text == "你好")
        );
        let next = engine.process(Action::Swipe {
            strokes: vec![stroke(2, "shijie", 1000, false)],
        });
        assert!(
            next.operations
                .iter()
                .any(|operation| matches!(operation,Operation::Commit{text}if text=="你好")),
            "{next:?}"
        );
        let cancelled = engine.process(Action::CancelSwipe { id: 2 });
        assert!(cancelled.composition.text.is_empty());
        no_commit(&cancelled.operations);
        let recovered = engine.process(Action::Swipe {
            strokes: vec![stroke(3, "zhongguo", 2000, true)],
        });
        assert_eq!(recovered.composition.reading, "zhongguo");
        no_commit(&recovered.operations);
    }
}
