use ime_core::{Action, EditorKind, EngineSettings, Operation, Session};
use ime_korean::KoreanEngine;
use ime_session::Engine;
fn session(private: bool) -> Session {
    Session {
        locale: "ko-KR".parse().unwrap(),
        private_mode: private,
        ..Default::default()
    }
}
fn type_codes(engine: &mut KoreanEngine, codes: &str) -> ime_core::Update {
    let mut update = engine.start(session(true));
    for c in codes.chars() {
        update = engine.process(Action::text(c.to_string()));
    }
    update
}
#[test]
fn native_jamo_and_hardware_codes_share_real_syllable_composition() {
    let mut e = KoreanEngine::default();
    let update = type_codes(&mut e, "gksrmf");
    assert_eq!(update.composition.text, "한글");
    assert_eq!(update.composition.reading, "ㅎㅏㄴㄱㅡㄹ");
    let delete = e.process(Action::Delete);
    assert_eq!(delete.composition.text, "한그");
    e.start(session(true));
    for c in "ㄲㅏㄲㅏ".chars() {
        e.process(Action::text(c.to_string()));
    }
    assert_eq!(e.process(Action::Delete).composition.text, "깎");
}
#[test]
fn boundaries_commit_in_order_and_enter_reaches_editor() {
    let mut e = KoreanEngine::default();
    type_codes(&mut e, "rkqt");
    let update = e.process(Action::Space);
    assert!(update.composition.text.is_empty());
    assert_eq!(
        update.operations,
        vec![
            Operation::Commit { text: "값".into() },
            Operation::FinishComposition,
            Operation::Commit { text: " ".into() }
        ]
    );
    type_codes(&mut e, "gksrmf");
    let update = e.process(Action::text("!"));
    assert_eq!(
        update.operations,
        vec![
            Operation::Commit {
                text: "한글".into()
            },
            Operation::FinishComposition,
            Operation::Commit { text: "!".into() }
        ]
    );
    type_codes(&mut e, "rhk");
    let update = e.process(Action::Enter);
    assert!(
        update
            .operations
            .contains(&Operation::Commit { text: "과".into() })
    );
    assert_eq!(update.operations.last(), Some(&Operation::PerformEnter));
}
#[test]
fn dictionary_completes_partial_jamo_without_replacing_literal_input() {
    for allow_auto_space in [true, false] {
        let mut e = KoreanEngine::default();
        e.start(Session {
            allow_auto_space,
            ..session(true)
        });
        let mut update = ime_core::Update::default();
        for c in "gksrnr".chars() {
            update = e.process(Action::text(c.to_string()));
        }
        assert_eq!(update.composition.text, "한국");
        assert_eq!(update.candidates[0].text, "한국");
        assert!(
            update
                .candidates
                .iter()
                .any(|c| c.text.starts_with("한국") && c.text != "한국")
        );
        let candidate = update.candidates.iter().find(|c| c.text != "한국").unwrap();
        let selected = e.process(Action::SelectCandidate {
            id: candidate.id.clone(),
        });
        assert!(
            selected
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text}if text.starts_with("한국")))
        );
        assert_eq!(
            selected
                .operations
                .contains(&Operation::Commit { text: " ".into() }),
            allow_auto_space
        );
        assert!(selected.composition.text.is_empty());
        assert!(
            e.process(Action::Space)
                .operations
                .contains(&Operation::Commit { text: " ".into() })
        );
    }
}
#[test]
fn private_and_disabled_learning_do_not_persist_typed_words() {
    let mut e = KoreanEngine::default();
    type_codes(&mut e, "gksrmf");
    e.process(Action::Space);
    let locale = "ko-KR".parse().unwrap();
    assert_eq!(e.user_dictionary().entries(&locale, true).count(), 0);
    e.configure(EngineSettings {
        personalized_suggestions: false,
        ..Default::default()
    });
    e.start(session(false));
    for c in "gksrmf".chars() {
        e.process(Action::text(c.to_string()));
    }
    e.process(Action::Space);
    assert_eq!(e.user_dictionary().entries(&locale, true).count(), 0);
    e.configure(EngineSettings::default());
    e.start(session(false));
    for c in "gksrmf".chars() {
        e.process(Action::text(c.to_string()));
    }
    e.process(Action::Space);
    assert!(
        e.user_dictionary()
            .entries(&locale, true)
            .any(|w| w.text == "한글")
    );
}
#[test]
fn url_password_and_selection_boundaries_do_not_recompose_ascii() {
    let mut e = KoreanEngine::default();
    for kind in [EditorKind::Url, EditorKind::Password, EditorKind::Email] {
        e.start(Session {
            kind,
            ..session(true)
        });
        let update = e.process(Action::text("https://a.co"));
        let committed = update
            .operations
            .iter()
            .filter_map(|op| {
                if let Operation::Commit { text } = op {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect::<String>();
        assert_eq!(committed, "https://a.co");
        assert!(update.composition.text.is_empty());
    }
    type_codes(&mut e, "rksk");
    e.selection_changed("outside", "");
    assert_eq!(e.process(Action::text("ㄷ")).composition.text, "ㄷ");
}
#[test]
fn stale_candidate_and_cancel_cannot_commit_another_word() {
    let mut e = KoreanEngine::default();
    let old = type_codes(&mut e, "gks");
    let id = old.candidates.last().unwrap().id.clone();
    e.process(Action::text("ㄱ"));
    let before = e.process(Action::SelectCandidate { id });
    assert!(before.operations.is_empty());
    let cancel = e.process(Action::Cancel);
    assert!(cancel.composition.text.is_empty());
    assert!(
        !cancel
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
}
#[test]
fn jamo_swipes_use_korean_code_vocabulary_and_cancel_restores_the_prior_composition() {
    let mut e = KoreanEngine::default();
    let mut geometry = ime_latin::KeyboardGeometry::qwerty();
    for key in &mut geometry.keys {
        if let Some(c) = key.key.to_char()
            && let Some(jamo) = ime_korean::physical_jamo(c, false)
        {
            key.key = ime_key::Key::from_char(jamo);
        }
    }
    e.update_geometry(geometry.clone());
    e.start(session(true));
    let points = "ㅎㅏㄴㄱㅡㄹ"
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let key = geometry
                .keys
                .iter()
                .find(|k| k.key.to_char() == Some(c))
                .unwrap();
            ime_core::SwipePoint {
                x: key.x + key.width / 2.,
                y: key.y + key.height / 2.,
                time: i as u64 * 80,
            }
        })
        .collect();
    let update = e.process(Action::Swipe {
        strokes: vec![ime_core::SwipeStroke {
            id: 50,
            text: "ㅎ".into(),
            points,
            sliding: true,
            finished: true,
        }],
    });
    assert_eq!(update.composition.text, "한글");
    assert!(update.candidates.iter().any(|c| c.text == "한글"));
    let x = e.process(Action::Text {
        text: "ㄱ".into(),
        x: 0,
        y: 0,
    });
    assert_eq!(x.composition.text, "한긁");
    assert_eq!(e.process(Action::text("ㅏ")).composition.text, "한글가");
    e.start(session(true));
    e.process(Action::text("ㄱㅏ"));
    let key = &geometry.keys[0];
    let point = ime_core::SwipePoint {
        x: key.x + key.width / 2.,
        y: key.y + key.height / 2.,
        time: 1000,
    };
    e.process(Action::Swipe {
        strokes: vec![ime_core::SwipeStroke {
            id: 51,
            text: key.key.to_char().unwrap().to_string(),
            points: vec![
                point,
                ime_core::SwipePoint {
                    x: point.x + 1.,
                    time: 1100,
                    ..point
                },
            ],
            sliding: true,
            finished: false,
        }],
    });
    let cancelled = e.process(Action::CancelSwipe { id: 51 });
    assert_eq!(cancelled.composition.text, "가");
    assert!(
        !cancelled
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
    let stray = e.process(Action::CancelSwipe { id: 99999 });
    assert_eq!(stray.composition.text, "가");
    assert!(stray.operations.is_empty());
}
