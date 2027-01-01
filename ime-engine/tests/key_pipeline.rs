use ime_engine::keys::{ControlKey, Key};
use ime_engine::types::{EditorKind, Language, Operation, Session, Update};
use ime_engine::{EngineSettings, ImeEngine, Request, Response};
use ime_prediction::{KeyGeometry, KeyboardGeometry};

fn update(engine: &mut ImeEngine, request: Request) -> Update {
    match engine.request(request).unwrap() {
        Response::Update(value) => value,
        value => panic!("expected update, got {value:?}"),
    }
}

fn press(engine: &mut ImeEngine, character: char) -> Update {
    update(
        engine,
        Request::Press {
            key: Key::from_char(character),
            uppercase: character.is_uppercase(),
            x: -1,
            y: -1,
        },
    )
}

#[test]
fn typed_keys_update_candidates_and_probabilities_in_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, spelling, candidate) in [
        (Language::Latin, "en-US", "keyboa", "keyboard"),
        (Language::Japanese, "ja-JP", "nihon", "日本"),
        (Language::Japanese, "ja-JP", "にほん", "日本"),
        (Language::Chinese, "zh-CN", "nihao", "你好"),
    ] {
        update(
            &mut engine,
            Request::Start {
                language,
                session: Session {
                    locale: locale.parse().unwrap(),
                    ..Session::default()
                },
            },
        );
        let mut previous = Update::default();
        for character in spelling.chars() {
            let current = press(&mut engine, character);
            assert_ne!(
                current.composition, previous.composition,
                "{language:?}: {character}"
            );
            let total: f32 = current
                .next_keys
                .iter()
                .map(|value| value.probability)
                .sum();
            assert!((total - 1.0).abs() < 0.0001, "{language:?}: {total}");
            let unique: std::collections::BTreeSet<_> =
                current.next_keys.iter().map(|value| value.key).collect();
            assert_eq!(unique.len(), current.next_keys.len());
            previous = current;
        }
        assert!(
            previous
                .candidates
                .iter()
                .any(|value| value.text == candidate),
            "{language:?}"
        );
        let deleted = update(
            &mut engine,
            Request::Press {
                key: Key::Control(ControlKey::Backspace),
                uppercase: false,
                x: -1,
                y: -1,
            },
        );
        assert_ne!(previous.composition, deleted.composition);
    }
}

#[test]
fn password_keys_preserve_text_and_never_publish_predictions() {
    let mut engine = ImeEngine::new(None).unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        update(
            &mut engine,
            Request::Start {
                language,
                session: Session {
                    kind: EditorKind::Password,
                    ..Session::default()
                },
            },
        );
        for character in ['A', 'あ', '中', '😀', '\0'] {
            let result = press(&mut engine, character);
            assert!(result.next_keys.is_empty());
            assert!(result.candidates.is_empty());
            assert!(result.operations.iter().any(|value| matches!(value, Operation::Commit { text } if text == &character.to_string())), "{language:?} {character:?}: {:?}", result.operations);
        }
    }
}

#[test]
fn geometry_filters_probabilities_and_preserves_center_case_and_unknown_touches() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Geometry {
            geometry: KeyboardGeometry {
                keys: vec![
                    KeyGeometry {
                        key: Key::from_char('a'),
                        x: 0.0,
                        y: 0.0,
                        width: 100.0,
                        height: 100.0,
                    },
                    KeyGeometry {
                        key: Key::from_char('b'),
                        x: 100.0,
                        y: 0.0,
                        width: 100.0,
                        height: 100.0,
                    },
                ],
            },
        })
        .unwrap();
    update(
        &mut engine,
        Request::Start {
            language: Language::Latin,
            session: Session::default(),
        },
    );
    let first = update(
        &mut engine,
        Request::Press {
            key: Key::from_char('b'),
            uppercase: true,
            x: 150,
            y: 50,
        },
    );
    assert_eq!(first.composition.text, "B");
    assert_eq!(first.next_keys.len(), 2);
    assert!(
        (first
            .next_keys
            .iter()
            .map(|value| value.probability)
            .sum::<f32>()
            - 1.0)
            .abs()
            < 0.0001
    );
    assert_eq!(press(&mut engine, 'x').composition.text, "Bx");
    let far = update(
        &mut engine,
        Request::Press {
            key: Key::from_char('y'),
            uppercase: false,
            x: 9999,
            y: 9999,
        },
    );
    assert_eq!(far.composition.text, "Bxy");
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                adaptive_keys: false,
                ..EngineSettings::default()
            },
        })
        .unwrap();
    assert!(press(&mut engine, 'z').next_keys.is_empty());
}

#[test]
fn layout_selected_letter_is_not_reinterpreted_from_rounded_touch_coordinates() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Geometry {
            geometry: KeyboardGeometry {
                keys: vec![
                    KeyGeometry {
                        key: Key::from_char('a'),
                        x: 0.,
                        y: 0.,
                        width: 100.5,
                        height: 60.,
                    },
                    KeyGeometry {
                        key: Key::from_char('b'),
                        x: 100.5,
                        y: 0.,
                        width: 60.,
                        height: 60.,
                    },
                ],
            },
        })
        .unwrap();
    update(
        &mut engine,
        Request::Start {
            language: Language::Latin,
            session: Session::default(),
        },
    );
    // Layout selected B at x=100.6; the engine receives integer coordinates.
    let result = update(
        &mut engine,
        Request::Press {
            key: Key::from_char('b'),
            uppercase: true,
            x: 100,
            y: 30,
        },
    );
    assert_eq!(result.composition.text, "B");
    assert!(!result.next_keys.is_empty());
}

#[test]
fn native_taps_update_priors_like_typed_keys_without_replaying_finished_contacts() {
    use ime_core::{Action, SwipePoint, SwipeStroke};
    let mut native = ImeEngine::new(None).unwrap();
    let mut typed = ImeEngine::new(None).unwrap();
    for engine in [&mut native, &mut typed] {
        update(
            engine,
            Request::Start {
                language: Language::Latin,
                session: Session::default(),
            },
        );
    }
    let mut previous = Vec::new();
    for (index, character) in "keyboard".chars().enumerate() {
        let stroke = SwipeStroke {
            id: index as u64 + 1,
            text: character.to_string(),
            points: vec![SwipePoint {
                x: 10.,
                y: 20.,
                time: index as u64 * 100,
            }],
            sliding: false,
            finished: true,
        };
        let actual = update(
            &mut native,
            Request::Input {
                action: Action::Swipe {
                    strokes: vec![stroke.clone()],
                },
            },
        );
        let expected = press(&mut typed, character);
        assert_eq!(actual.composition, expected.composition);
        assert_eq!(
            actual.next_keys, expected.next_keys,
            "native tap {index}: {character}"
        );
        assert_ne!(
            actual.next_keys, previous,
            "context must change on each ordinary tap"
        );
        previous = actual.next_keys.clone();
        let replay = update(
            &mut native,
            Request::Input {
                action: Action::Swipe {
                    strokes: vec![stroke],
                },
            },
        );
        assert_eq!(replay.composition, actual.composition);
        assert_eq!(
            replay.next_keys, actual.next_keys,
            "replayed frames cannot append context twice"
        );
    }
}

#[test]
fn native_phonetic_taps_update_the_current_language_model() {
    use ime_core::{Action, SwipePoint, SwipeStroke};
    for (language, locale, spelling) in [
        (Language::Japanese, "ja-JP", "nihon"),
        (Language::Chinese, "zh-CN", "nihao"),
        (Language::Korean, "ko-KR", "ㅎㅏㄴ"),
    ] {
        let mut native = ImeEngine::new(None).unwrap();
        let mut typed = ImeEngine::new(None).unwrap();
        for engine in [&mut native, &mut typed] {
            update(
                engine,
                Request::Start {
                    language,
                    session: Session {
                        locale: locale.parse().unwrap(),
                        ..Session::default()
                    },
                },
            );
        }
        for (index, character) in spelling.chars().enumerate() {
            let actual = update(
                &mut native,
                Request::Input {
                    action: Action::Swipe {
                        strokes: vec![SwipeStroke {
                            id: index as u64 + 1,
                            text: character.to_string(),
                            points: vec![SwipePoint {
                                x: 10.,
                                y: 20.,
                                time: index as u64 * 100,
                            }],
                            sliding: false,
                            finished: true,
                        }],
                    },
                },
            );
            let expected = press(&mut typed, character);
            assert_eq!(
                actual.composition, expected.composition,
                "{language:?}/{character}"
            );
            assert_eq!(
                actual.next_keys, expected.next_keys,
                "{language:?}/{character}"
            );
        }
    }
}

#[test]
fn native_contact_cancellation_and_caret_moves_restore_prediction_context() {
    use ime_core::{Action, SwipePoint, SwipeStroke};
    let mut engine = ImeEngine::new(None).unwrap();
    update(
        &mut engine,
        Request::Start {
            language: Language::Latin,
            session: Session::default(),
        },
    );
    let original = press(&mut engine, 'a');
    let stroke = SwipeStroke {
        id: 70,
        text: "b".into(),
        points: vec![SwipePoint {
            x: 1.,
            y: 2.,
            time: 100,
        }],
        sliding: false,
        finished: false,
    };
    let tentative = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![stroke],
            },
        },
    );
    assert_ne!(tentative.next_keys, original.next_keys);
    let cancelled = update(
        &mut engine,
        Request::Input {
            action: Action::CancelSwipe { id: 70 },
        },
    );
    assert_eq!(cancelled.composition, original.composition);
    assert_eq!(cancelled.next_keys, original.next_keys);
    let selected = update(
        &mut engine,
        Request::SelectionChanged {
            before: "we type th".into(),
            after: "at".into(),
        },
    );
    let mut reference = ImeEngine::new(None).unwrap();
    let expected = update(
        &mut reference,
        Request::Start {
            language: Language::Latin,
            session: Session {
                surrounding_before: "we type th".into(),
                surrounding_after: "at".into(),
                ..Session::default()
            },
        },
    );
    assert_eq!(
        selected.next_keys, expected.next_keys,
        "editor selection must predict from the real caret"
    );
}
