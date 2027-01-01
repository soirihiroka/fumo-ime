use ime_engine::types::{Action, Language, Locale, Operation, Session, Update};
use ime_engine::user_dictionary::UserEntry;
use ime_engine::{EngineSettings, ImeEngine, Request, Response};

fn update(engine: &mut ImeEngine, request: Request) -> Update {
    match engine.request(request).unwrap() {
        Response::Update(update) => update,
        other => panic!("expected editor update, received {other:?}"),
    }
}
fn start(engine: &mut ImeEngine, language: Language, locale: &str) {
    update(
        engine,
        Request::Start {
            language,
            session: Session {
                generation: 42,
                locale: locale.parse().unwrap(),
                ..Session::default()
            },
        },
    );
}
fn input(engine: &mut ImeEngine, action: Action) -> Update {
    update(engine, Request::Input { action })
}

#[test]
fn cjk_typos_suggest_corrections_without_rewriting_composition() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, typed, expected) in [
        (Language::Chinese, "zh-CN", "cso", "草"),
        (Language::Chinese, "zh-CN", "nihso", "你好"),
        (Language::Japanese, "ja-JP", "nihkn", "日本"),
        (Language::Japanese, "ja-JP", "nihno", "日本"),
    ] {
        start(&mut engine, language, locale);
        let result = input(&mut engine, Action::text(typed));
        let candidate = result
            .candidates
            .iter()
            .find(|c| c.text == expected)
            .unwrap_or_else(|| panic!("{typed}: {:?}", result.candidates));
        assert!(candidate.is_correction, "{typed}");
        assert!(
            !result
                .operations
                .iter()
                .any(|op| matches!(op, Operation::Commit { .. }))
        );
        let result = input(
            &mut engine,
            Action::SelectCandidate {
                id: candidate.id.clone(),
            },
        );
        assert!(
            result
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit { text } if text==expected))
        );
    }
    for (language, locale, typed, expected) in [
        (Language::Chinese, "zh-CN", "nihao", "你好"),
        (Language::Japanese, "ja-JP", "nihon", "日本"),
    ] {
        start(&mut engine, language, locale);
        let result = input(&mut engine, Action::text(typed));
        let index = result
            .candidates
            .iter()
            .position(|c| c.text == expected)
            .unwrap();
        assert!(!result.candidates[index].is_correction);
        assert!(!result.candidates[..index].iter().any(|c| c.is_correction));
    }
}

#[test]
fn typo_readings_survive_script_modes_and_apostrophe_learning() {
    let mut engine = ImeEngine::new(None).unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    input(
        &mut engine,
        Action::SetJapaneseMode {
            mode: ime_engine::types::JapaneseMode::HalfKatakana,
        },
    );
    let typed = input(&mut engine, Action::text("nihkn"));
    assert!(
        typed
            .candidates
            .iter()
            .any(|c| c.text == "日本" && c.is_correction)
    );

    start(&mut engine, Language::Chinese, "zh-CN");
    let typed = input(&mut engine, Action::text("xi'an"));
    let id = typed
        .candidates
        .iter()
        .find(|c| c.text == "西安")
        .unwrap()
        .id
        .clone();
    input(&mut engine, Action::SelectCandidate { id });
    start(&mut engine, Language::Chinese, "zh-CN");
    let typed = input(&mut engine, Action::text("xi'an"));
    assert!(
        typed
            .candidates
            .iter()
            .any(|c| c.text == "西安" && c.annotation == "learned")
    );
    assert!(!typed.candidates.iter().any(|c| c.text == "先"));
}

#[test]
fn cjk_space_preserves_spelling_and_inserts_exactly_one_space() {
    // Composition is already in the editor. Finish must preserve it before
    // Commit inserts just the space at the existing caret.
    fn space_in_editor(engine: &mut ImeEngine, displayed: &str, cursor: usize) -> String {
        let result = input(engine, Action::Space);
        assert_eq!(
            result.operations,
            vec![
                Operation::FinishComposition,
                Operation::Commit { text: " ".into() }
            ]
        );
        assert!(result.composition.text.is_empty());
        let mut text = displayed.to_owned();
        text.insert(cursor, ' ');
        text
    }
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, spelling, expected) in [
        (Language::Chinese, "zh-CN", "nihao", "nihao "),
        (Language::Japanese, "ja-JP", "nihon", "にほn "),
        (Language::Japanese, "ja-JP", "n", "n "),
        (Language::Japanese, "ja-JP", "k", "k "),
    ] {
        start(&mut engine, language, locale);
        let typed = input(&mut engine, Action::text(spelling));
        assert_eq!(
            space_in_editor(
                &mut engine,
                &typed.composition.text,
                typed.composition.cursor
            ),
            expected
        );
        assert_eq!(
            space_in_editor(&mut engine, expected, expected.len()),
            format!("{expected} ")
        );
    }
    // A partially accepted Chinese phrase retains its converted prefix and raw suffix.
    start(&mut engine, Language::Chinese, "zh-CN");
    let typed = input(&mut engine, Action::text("zhongguoren"));
    let id = typed
        .candidates
        .iter()
        .find(|c| c.text == "中国")
        .unwrap()
        .id
        .clone();
    let partial = input(&mut engine, Action::SelectCandidate { id });
    assert_eq!(
        space_in_editor(
            &mut engine,
            &partial.composition.text,
            partial.composition.cursor
        ),
        "中国ren "
    );

    // Space accepts what is already displayed during explicit Japanese conversion.
    start(&mut engine, Language::Japanese, "ja-JP");
    input(&mut engine, Action::text("nihon"));
    let conversion = input(&mut engine, Action::Convert);
    assert_eq!(
        space_in_editor(
            &mut engine,
            &conversion.composition.text,
            conversion.composition.cursor
        ),
        format!("{} ", conversion.composition.text)
    );
}

#[test]
fn interior_space_is_an_edit_in_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale) in [
        (Language::Latin, "en-US"),
        (Language::Chinese, "zh-CN"),
        (Language::Japanese, "ja-JP"),
    ] {
        for (before, after) in [
            ("say", "this"),
            ("😀 say", "this"),
            ("意", "味不明"),
            ("你", "好"),
        ] {
            start(&mut engine, language, locale);
            let moved = update(
                &mut engine,
                Request::SelectionChanged {
                    before: before.into(),
                    after: after.into(),
                },
            );
            assert!(
                moved
                    .operations
                    .iter()
                    .all(|op| matches!(op, Operation::FinishComposition))
            );
            let spaced = input(&mut engine, Action::Space);
            assert_eq!(
                spaced.operations,
                vec![
                    Operation::FinishComposition,
                    Operation::Commit { text: " ".into() }
                ],
                "{locale}: {before}|{after}"
            );
            assert!(spaced.composition.text.is_empty());
        }
    }
    // A resumed Latin composition can include text on both sides of the caret.
    start(&mut engine, Language::Latin, "en-US");
    update(
        &mut engine,
        Request::SelectionChanged {
            before: "say".into(),
            after: "this".into(),
        },
    );
    let typed = input(&mut engine, Action::text("x"));
    assert_eq!(typed.composition.text, "sayxthis");
    assert_eq!(typed.composition.cursor, 4);
    let spaced = input(&mut engine, Action::Space);
    assert_eq!(
        spaced.operations,
        vec![
            Operation::FinishComposition,
            Operation::Commit { text: " ".into() }
        ]
    );
    assert!(spaced.composition.text.is_empty());
}

#[test]
fn suggestion_reset_restores_corpus_candidates_and_preserves_editor_across_languages() {
    for (language, locale, reading, word) in [
        (Language::Latin, "en-US", "keyboa", "keyboard"),
        (Language::Japanese, "ja-JP", "nihon", "日本"),
        (Language::Chinese, "zh-CN", "nihao", "你好"),
    ] {
        let storage = tempfile::tempdir().unwrap();
        let mut engine = ImeEngine::new(Some(storage.path().into())).unwrap();
        start(&mut engine, language, locale);
        let baseline = input(&mut engine, Action::text(reading));
        let words = |value: &Update| {
            value
                .candidates
                .iter()
                .map(|c| c.text.clone())
                .collect::<Vec<_>>()
        };
        for _ in 0..3 {
            start(&mut engine, language, locale);
            let typed = input(&mut engine, Action::text(reading));
            let id = typed
                .candidates
                .iter()
                .find(|c| c.text == word)
                .unwrap()
                .id
                .clone();
            input(&mut engine, Action::SelectCandidate { id });
        }
        start(&mut engine, language, locale);
        let typed = input(&mut engine, Action::text(reading));
        let id = typed
            .candidates
            .iter()
            .find(|c| c.text == word)
            .unwrap()
            .id
            .clone();
        let reset = update(&mut engine, Request::ResetSuggestion { id });
        assert!(reset.operations.is_empty());
        assert_eq!(reset.composition, typed.composition);
        assert_eq!(words(&reset), words(&baseline), "{locale}");
        drop(engine);
        let mut reopened = ImeEngine::new(Some(storage.path().into())).unwrap();
        start(&mut reopened, language, locale);
        assert_eq!(
            words(&input(&mut reopened, Action::text(reading))),
            words(&baseline)
        );
    }
}

#[test]
fn suggestion_reset_ignores_stale_ids_and_private_editors() {
    let mut engine = ImeEngine::new(None).unwrap();
    let locale: Locale = "ja-JP".parse().unwrap();
    let entry = UserEntry {
        locale: locale.clone(),
        reading: "にほん".into(),
        text: "日本".into(),
        previous: String::new(),
        left_pos: 0,
        right_pos: 0,
        learned: true,
        use_count: 20,
    };
    engine
        .request(Request::AddCjkWord {
            language: Language::Japanese,
            entry,
        })
        .unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    let typed = input(&mut engine, Action::text("nihon"));
    let stale_id = typed
        .candidates
        .iter()
        .find(|c| c.text == "日本")
        .unwrap()
        .id
        .clone();
    start(&mut engine, Language::Japanese, "ja-JP");
    let typed = input(&mut engine, Action::text("nihon"));
    let reset = update(&mut engine, Request::ResetSuggestion { id: stale_id });
    assert_eq!(reset.composition, typed.composition);
    assert!(reset.operations.is_empty());

    update(
        &mut engine,
        Request::Start {
            language: Language::Japanese,
            session: Session {
                locale: locale.clone(),
                private_mode: true,
                ..Session::default()
            },
        },
    );
    let typed = input(&mut engine, Action::text("nihon"));
    let id = typed
        .candidates
        .iter()
        .find(|c| c.text == "日本")
        .unwrap()
        .id
        .clone();
    let reset = update(&mut engine, Request::ResetSuggestion { id });
    assert_eq!(reset.composition, typed.composition);
    assert!(reset.operations.is_empty());
    let Response::CjkWords(entries) = engine
        .request(Request::CjkWords {
            language: Language::Japanese,
            locale,
        })
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].use_count, 20);
}

#[test]
fn reset_during_japanese_conversion_removes_learned_choice_without_rewriting_text() {
    let mut engine = ImeEngine::new(None).unwrap();
    let locale: Locale = "ja-JP".parse().unwrap();
    engine
        .request(Request::AddCjkWord {
            language: Language::Japanese,
            entry: UserEntry {
                locale: locale.clone(),
                reading: "にほん".into(),
                text: "架空候補".into(),
                previous: String::new(),
                left_pos: 0,
                right_pos: 0,
                learned: true,
                use_count: 100,
            },
        })
        .unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    input(&mut engine, Action::text("nihon"));
    let conversion = input(&mut engine, Action::Convert);
    let id = conversion
        .candidates
        .iter()
        .find(|c| c.text == "架空候補")
        .unwrap()
        .id
        .clone();
    let reset = update(&mut engine, Request::ResetSuggestion { id });
    assert!(reset.operations.is_empty());
    assert_eq!(reset.composition, conversion.composition);
    assert!(!reset.candidates.iter().any(|c| c.text == "架空候補"));
    let id = reset
        .candidates
        .iter()
        .find(|c| c.text == "日本")
        .unwrap()
        .id
        .clone();
    let chosen = input(&mut engine, Action::SelectCandidate { id });
    assert!(
        chosen
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { text } if text == "日本"))
    );
}

#[test]
fn each_language_uses_the_same_selection_and_utf8_contract() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, reading, expected) in [
        (Language::Latin, "en-US", "keyboa", "keyboard"),
        (Language::Japanese, "ja-JP", "nihon", "日本"),
        (Language::Chinese, "zh-CN", "nihao", "你好"),
    ] {
        start(&mut engine, language, locale);
        let result = input(&mut engine, Action::text(reading));
        assert_eq!(result.generation, 42);
        assert!(
            result
                .composition
                .text
                .is_char_boundary(result.composition.cursor)
        );
        let id = result
            .candidates
            .iter()
            .find(|candidate| candidate.text == expected)
            .unwrap()
            .id
            .clone();
        let result = input(&mut engine, Action::SelectCandidate { id });
        assert!(result.operations.iter().any(|operation| matches!(operation,
            Operation::Commit { text } if text.trim() == expected)));
        assert!(result.composition.text.is_empty());
    }
}

#[test]
fn stale_candidates_cannot_cross_editors_or_languages() {
    let mut engine = ImeEngine::new(None).unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    let old = input(&mut engine, Action::text("nihon")).candidates[0]
        .id
        .clone();
    start(&mut engine, Language::Chinese, "zh-CN");
    let before = input(&mut engine, Action::text("nihao")).composition;
    let result = input(&mut engine, Action::SelectCandidate { id: old });
    assert!(result.operations.is_empty());
    assert_eq!(result.composition, before);
}

#[test]
fn in_memory_dictionary_edits_preserve_composition_and_locale_isolation() {
    let mut engine = ImeEngine::new(None).unwrap();
    start(&mut engine, Language::Latin, "en-US");
    input(&mut engine, Action::text("fumo"));
    let locale: Locale = "en-US".parse().unwrap();
    engine
        .request(Request::AddLatinWord {
            locale: locale.clone(),
            word: "fumoword".into(),
            frequency: 250,
            shortcut: Some("fmw".into()),
        })
        .unwrap();
    engine
        .request(Request::AddLatinWord {
            locale: "fr-FR".parse().unwrap(),
            word: "fumofrancais".into(),
            frequency: 250,
            shortcut: None,
        })
        .unwrap();
    let Response::Spellcheck(result) = engine
        .request(Request::Spellcheck {
            locale: locale.clone(),
            word: "fumoword".into(),
            limit: 5,
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(result.valid);
    let result = input(&mut engine, Action::text("w"));
    assert_eq!(result.composition.text, "fumow");
    assert!(
        result
            .candidates
            .iter()
            .any(|candidate| candidate.text == "fumoword")
    );
    let Response::LatinWords(words) = engine.request(Request::LatinWords { locale }).unwrap()
    else {
        panic!()
    };
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].word, "fumoword");
}

#[test]
fn settings_and_live_engines_do_not_overwrite_each_others_vocabulary() {
    let root = tempfile::tempdir().unwrap();
    let mut live = ImeEngine::new(Some(root.path().into())).unwrap();
    let mut settings = ImeEngine::new(Some(root.path().into())).unwrap();
    start(&mut live, Language::Latin, "en-US");
    input(&mut live, Action::text("fumo"));
    settings
        .request(Request::AddLatinWord {
            locale: "en-US".parse().unwrap(),
            word: "fumoword".into(),
            frequency: 250,
            shortcut: None,
        })
        .unwrap();
    let result = input(&mut live, Action::text("w"));
    assert!(
        result
            .candidates
            .iter()
            .any(|candidate| candidate.text == "fumoword")
    );
    input(&mut live, Action::Space);
    let Response::LatinWords(words) = settings
        .request(Request::LatinWords {
            locale: "en-US".parse().unwrap(),
        })
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(words[0].word, "fumoword");

    for (language, locale, reading, typed) in [
        (Language::Japanese, "ja-JP", "ふも", "fumo"),
        (Language::Chinese, "zh-CN", "fumo", "fumo"),
    ] {
        start(&mut live, language, locale);
        settings
            .request(Request::AddCjkWord {
                language,
                entry: UserEntry {
                    locale: locale.parse().unwrap(),
                    reading: reading.into(),
                    text: "FumoUserWord".into(),
                    previous: String::new(),
                    left_pos: 0,
                    right_pos: 0,
                    learned: false,
                    use_count: 1,
                },
            })
            .unwrap();
        let result = input(&mut live, Action::text(typed));
        assert!(
            result
                .candidates
                .iter()
                .any(|candidate| candidate.text == "FumoUserWord"),
            "{language:?}"
        );
    }
}

#[test]
fn opting_out_of_learning_hides_previous_japanese_history() {
    let mut engine = ImeEngine::new(None).unwrap();
    let locale: Locale = "ja-JP".parse().unwrap();
    engine
        .request(Request::AddCjkWord {
            language: Language::Japanese,
            entry: UserEntry {
                locale,
                reading: "ふも".into(),
                text: "previously learned".into(),
                previous: String::new(),
                left_pos: 0,
                right_pos: 0,
                learned: true,
                use_count: 20,
            },
        })
        .unwrap();
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                personalized_suggestions: false,
                ..EngineSettings::default()
            },
        })
        .unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    assert!(
        !input(&mut engine, Action::text("fumo"))
            .candidates
            .iter()
            .any(|candidate| candidate.text == "previously learned")
    );
}

#[test]
fn one_suggestion_setting_applies_to_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    let settings = EngineSettings {
        suggestions: false,
        ..EngineSettings::default()
    };
    engine.request(Request::Configure { settings }).unwrap();
    for (language, locale, reading) in [
        (Language::Latin, "en-US", "hello"),
        (Language::Japanese, "ja-JP", "nihon"),
        (Language::Chinese, "zh-CN", "nihao"),
    ] {
        start(&mut engine, language, locale);
        let result = input(&mut engine, Action::text(reading));
        assert!(result.candidates.is_empty());
        assert!(!result.composition.text.is_empty());
    }
}

#[test]
fn every_key_publishes_new_suggestions_through_the_same_lifecycle() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, first, second) in [
        (Language::Latin, "en-US", "h", "e"),
        (Language::Japanese, "ja-JP", "ka", "n"),
        (Language::Chinese, "zh-CN", "n", "i"),
    ] {
        start(&mut engine, language, locale);
        let before = input(&mut engine, Action::text(first));
        let after = input(&mut engine, Action::text(second));
        assert_ne!(before.composition, after.composition);
        assert!(!after.candidates.is_empty(), "{language:?}");
        for candidate in &after.candidates {
            assert!(!before.candidates.iter().any(|old| old.id == candidate.id));
        }
        let deleted = input(&mut engine, Action::Delete);
        assert_ne!(after.composition, deleted.composition);
        assert!(!deleted.candidates.is_empty(), "{language:?}");
        for candidate in &deleted.candidates {
            assert!(!after.candidates.iter().any(|old| old.id == candidate.id));
        }
    }
}

#[test]
fn email_fields_offer_address_completions_for_every_keyboard_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for language in [Language::Latin, Language::Japanese, Language::Chinese] {
        update(
            &mut engine,
            Request::Start {
                language,
                session: Session {
                    kind: ime_core::EditorKind::Email,
                    ..Session::default()
                },
            },
        );
        let result = input(&mut engine, Action::text("smile"));
        assert!(
            result
                .candidates
                .iter()
                .all(|c| c.text.starts_with("smile"))
        );
        assert_eq!(result.candidates[0].text, "smile");
        input(&mut engine, Action::Space);
        let result = input(&mut engine, Action::text("Alice+2@gm"));
        assert_eq!(result.composition.text, "Alice+2@gm");
        let candidate = result
            .candidates
            .iter()
            .find(|c| c.text == "Alice+2@gmail.com")
            .unwrap();
        assert!(!candidate.is_correction);
        let result = input(
            &mut engine,
            Action::SelectCandidate {
                id: candidate.id.clone(),
            },
        );
        assert!(result.operations.contains(&Operation::Commit {
            text: "Alice+2@gmail.com".into()
        }));
    }
}

#[test]
fn every_language_preserves_literals_in_technical_editor_contexts() {
    use ime_engine::types::EditorKind;
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale) in [
        (Language::Latin, "en-US"),
        (Language::Japanese, "ja-JP"),
        (Language::Chinese, "zh-CN"),
        (Language::Korean, "ko-KR"),
    ] {
        for kind in [
            EditorKind::Raw,
            EditorKind::Password,
            EditorKind::Number,
            EditorKind::Phone,
            EditorKind::DateTime,
            EditorKind::Url,
            EditorKind::Email,
        ] {
            update(
                &mut engine,
                Request::Start {
                    language,
                    session: Session {
                        kind,
                        locale: locale.parse().unwrap(),
                        private_mode: true,
                        ..Session::default()
                    },
                },
            );
            let mut committed = String::new();
            let mut typed = String::new();
            for ch in "nihao.12@a/b".chars() {
                typed.push(ch);
                let result = input(&mut engine, Action::text(ch.to_string()));
                for op in result.operations {
                    if let Operation::Commit { text } = op {
                        committed.push_str(&text);
                    }
                }
                assert_eq!(
                    format!("{committed}{}", result.composition.text),
                    typed,
                    "{language:?}/{kind:?} must preserve literal characters"
                );
            }
            let result = input(&mut engine, Action::Enter);
            for op in &result.operations {
                if let Operation::Commit { text } = op {
                    committed.push_str(text);
                }
            }
            assert_eq!(committed, "nihao.12@a/b", "{language:?}/{kind:?}");
            assert!(result.operations.contains(&Operation::PerformEnter));
        }
    }
}
