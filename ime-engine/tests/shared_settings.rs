use ime_dictionary::UserWord;
use ime_engine::types::{Action, Language, Session, Update};
use ime_engine::{EngineSettings, ImeEngine, Request, Response};

fn update(engine: &mut ImeEngine, request: Request) -> Update {
    match engine.request(request).unwrap() {
        Response::Update(update) => update,
        other => panic!("expected update, received {other:?}"),
    }
}

fn input(engine: &mut ImeEngine, action: Action) -> Update {
    update(engine, Request::Input { action })
}

#[test]
fn one_flat_configuration_controls_every_decoder_without_resetting_input() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, reading, word) in [
        (Language::Latin, "en-US", "keyboa", "keyboard"),
        (Language::Japanese, "ja-JP", "nihon", "日本"),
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
        let before = input(&mut engine, Action::text(reading)).composition;
        for (settings, limit) in [
            (
                EngineSettings {
                    candidate_count: 1,
                    ..EngineSettings::default()
                },
                1,
            ),
            (
                EngineSettings {
                    candidate_count: 0,
                    ..EngineSettings::default()
                },
                0,
            ),
            (
                EngineSettings {
                    suggestions: false,
                    ..EngineSettings::default()
                },
                0,
            ),
        ] {
            let result = update(&mut engine, Request::Configure { settings });
            assert_eq!(result.composition, before, "{language:?}");
            assert_eq!(result.candidates.len(), limit, "{language:?}");
        }
        engine
            .request(Request::Configure {
                settings: EngineSettings {
                    next_word_predictions: false,
                    ..EngineSettings::default()
                },
            })
            .unwrap();
        let result = input(&mut engine, Action::text(""));
        let selected = result
            .candidates
            .iter()
            .find(|candidate| candidate.text == word)
            .unwrap()
            .id
            .clone();
        let result = input(&mut engine, Action::SelectCandidate { id: selected });
        assert!(result.composition.text.is_empty(), "{language:?}");
        assert!(
            result.candidates.is_empty(),
            "next-word toggle ignored by {language:?}"
        );
    }
}

#[test]
fn disabling_next_word_predictions_keeps_recorrection_available() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                next_word_predictions: false,
                ..EngineSettings::default()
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
    let result = update(
        &mut engine,
        Request::SelectionChanged {
            before: "a keyb".into(),
            after: "oard test".into(),
        },
    );
    assert!(
        result
            .candidates
            .iter()
            .any(|candidate| candidate.text == "keyboard")
    );
}

#[test]
fn empty_editors_do_not_publish_unprompted_next_word_candidates() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale) in [
        (Language::Latin, "en-US"),
        (Language::Japanese, "ja-JP"),
        (Language::Chinese, "zh-CN"),
    ] {
        let result = update(
            &mut engine,
            Request::Start {
                language,
                session: Session {
                    locale: locale.parse().unwrap(),
                    ..Session::default()
                },
            },
        );
        assert!(result.candidates.is_empty(), "{language:?}");
    }
    let result = update(
        &mut engine,
        Request::Start {
            language: Language::Latin,
            session: Session {
                surrounding_before: "hello ".into(),
                ..Session::default()
            },
        },
    );
    assert!(!result.candidates.is_empty());
}

#[test]
fn messagepack_accepts_shared_fields_and_rejects_the_removed_latin_wrapper() {
    let settings = EngineSettings {
        suggestions: false,
        personalized_suggestions: false,
        candidate_count: 3,
        ..EngineSettings::default()
    };
    let bytes = rmp_serde::to_vec_named(&settings).unwrap();
    assert_eq!(
        rmp_serde::from_slice::<EngineSettings>(&bytes).unwrap(),
        settings
    );
    let obsolete = std::collections::BTreeMap::from([("latin", settings)]);
    let bytes = rmp_serde::to_vec_named(&obsolete).unwrap();
    assert!(rmp_serde::from_slice::<EngineSettings>(&bytes).is_err());
}

#[test]
fn host_vocabulary_refreshes_without_persisting_or_leaking_into_private_input() {
    let mut engine = ImeEngine::new(None).unwrap();
    let locale = "en-US".parse::<ime_engine::types::Locale>().unwrap();
    engine
        .request(Request::ExternalVocabulary {
            language: Language::Latin,
            locale: locale.clone(),
            words: vec![UserWord {
                word: "fumovocabulary".into(),
                frequency: 200,
                shortcut: Some("fvx".into()),
            }],
        })
        .unwrap();
    for private_mode in [false, true] {
        update(
            &mut engine,
            Request::Start {
                language: Language::Latin,
                session: Session {
                    locale: locale.clone(),
                    private_mode,
                    ..Session::default()
                },
            },
        );
        let result = input(&mut engine, Action::text("fvx"));
        assert_eq!(
            result
                .candidates
                .iter()
                .any(|candidate| candidate.text == "fumovocabulary"),
            !private_mode
        );
    }
    match engine
        .request(Request::LatinWords {
            locale: locale.clone(),
        })
        .unwrap()
    {
        Response::LatinWords(words) => assert!(words.is_empty()),
        other => panic!("expected saved words, got {other:?}"),
    }
    engine
        .request(Request::ExternalVocabulary {
            language: Language::Latin,
            locale: locale.clone(),
            words: vec![],
        })
        .unwrap();
    update(
        &mut engine,
        Request::Start {
            language: Language::Latin,
            session: Session {
                locale,
                ..Session::default()
            },
        },
    );
    assert!(
        !input(&mut engine, Action::text("fvx"))
            .candidates
            .iter()
            .any(|candidate| candidate.text == "fumovocabulary")
    );
}
