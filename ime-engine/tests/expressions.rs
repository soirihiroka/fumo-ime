use ime_core::{Action, EngineSettings, Language, Operation, Session, Update};
use ime_engine::{ImeEngine, Request, Response};

fn input(engine: &mut ImeEngine, action: Action) -> Update {
    match engine.request(Request::Input { action }).unwrap() {
        Response::Update(update) => update,
        _ => panic!("expected update"),
    }
}
fn start(engine: &mut ImeEngine, language: Language) {
    engine
        .request(Request::Start {
            language,
            session: Session::default(),
        })
        .unwrap();
}

#[test]
fn shortcodes_replace_whole_tokens_in_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        for (token, expected) in [
            (":sob", "😭"),
            (":sob:", "😭"),
            (":green_apple", "🍏"),
            (":+1", "👍"),
            (":shrug", "¯\\_(ツ)_/¯"),
            (":wulian", "(つд⊂)"),
        ] {
            for incremental in [false, true] {
                start(&mut engine, language);
                let parts: Vec<String> = if incremental {
                    token.chars().map(|c| c.to_string()).collect()
                } else {
                    vec![token.into()]
                };
                let mut last = None;
                for part in parts {
                    let update = input(&mut engine, Action::text(part));
                    assert!(
                        update
                            .operations
                            .iter()
                            .all(|op| matches!(op, Operation::Compose { .. })),
                        "{language:?} {token}"
                    );
                    last = Some(update);
                }
                let update = last.unwrap();
                assert_eq!(update.composition.text, token);
                let candidate = update
                    .candidates
                    .iter()
                    .find(|c| c.text == expected)
                    .unwrap_or_else(|| panic!("{language:?} {token}: {:?}", update.candidates));
                let selected = input(
                    &mut engine,
                    Action::SelectCandidate {
                        id: candidate.id.clone(),
                    },
                );
                assert_eq!(
                    selected.operations,
                    [
                        Operation::Commit {
                            text: expected.into()
                        },
                        Operation::FinishComposition
                    ]
                );
                assert!(selected.composition.text.is_empty());
            }
        }
    }
}

#[test]
fn ordinary_readings_offer_multilingual_expressions_in_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        for (reading, expected) in [
            ("app", "🍎"),
            ("app", "🍏"),
            ("sob", "😭"),
            ("ringo", "🍎"),
            ("pingguo", "🍎"),
            ("kaomoji", "¢‿¢"),
            ("wulian", "(つд⊂)"),
        ] {
            start(&mut engine, language);
            let update = input(&mut engine, Action::text(reading));
            let candidate = update
                .candidates
                .iter()
                .find(|c| c.text == expected)
                .unwrap_or_else(|| panic!("{language:?} {reading}: {:?}", update.candidates));
            assert!(!candidate.is_correction);
            let selected = input(
                &mut engine,
                Action::SelectCandidate {
                    id: candidate.id.clone(),
                },
            );
            assert_eq!(
                selected.operations[0],
                Operation::Commit {
                    text: expected.into()
                }
            );
            assert!(selected.composition.text.is_empty());
        }
    }
}

#[test]
fn shortcode_editing_stale_ids_and_disabled_suggestions() {
    let mut engine = ImeEngine::new(None).unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        start(&mut engine, language);
        let original = input(&mut engine, Action::text(":sob"));
        let stale = original.candidates[0].id.clone();
        assert!(input(&mut engine, Action::text("x")).candidates.is_empty());
        assert!(
            input(&mut engine, Action::SelectCandidate { id: stale })
                .operations
                .is_empty()
        );
        let update = input(&mut engine, Action::Delete);
        assert_eq!(update.composition.text, ":sob");
        assert_eq!(update.candidates.len(), 1);
        assert_eq!(update.candidates[0].text, "😭");
        let update = input(&mut engine, Action::Space);
        assert!(update.operations.contains(&Operation::Commit {
            text: ":sob".into()
        }));
        start(&mut engine, language);
        input(&mut engine, Action::text(":unknown_emoji"));
        let Response::Update(update) = engine.request(Request::Finish).unwrap() else {
            panic!()
        };
        assert_eq!(
            update.operations[0],
            Operation::Commit {
                text: ":unknown_emoji".into()
            }
        );
    }
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                suggestions: false,
                ..EngineSettings::default()
            },
        })
        .unwrap();
    start(&mut engine, Language::Latin);
    assert!(
        input(&mut engine, Action::text(":sob"))
            .candidates
            .is_empty()
    );
}

#[test]
fn colon_candidates_survive_prediction_settings_and_reset_on_selection() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                next_word_predictions: false,
                ..EngineSettings::default()
            },
        })
        .unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        engine
            .request(Request::Start {
                language,
                session: Session {
                    surrounding_before: "Before ".into(),
                    surrounding_after: " after".into(),
                    private_mode: true,
                    ..Session::default()
                },
            })
            .unwrap();
        let update = input(&mut engine, Action::text(":sob"));
        assert_eq!(update.candidates[0].text, "😭");
        let id = update.candidates[0].id.clone();
        let Response::Update(update) = engine
            .request(Request::SelectionChanged {
                before: "Before :sob".into(),
                after: " after".into(),
            })
            .unwrap()
        else {
            panic!()
        };
        assert!(update.operations.contains(&Operation::FinishComposition));
        assert!(
            input(&mut engine, Action::SelectCandidate { id })
                .operations
                .is_empty()
        );
    }
    start(&mut engine, Language::Japanese);
    input(&mut engine, Action::text(":"));
    let update = input(
        &mut engine,
        Action::KanaKey {
            kana: "かおもじ".into(),
        },
    );
    assert_eq!(update.composition.text, ":かおもじ");
    assert!(!update.candidates.is_empty());
}
