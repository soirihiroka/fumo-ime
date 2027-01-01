//! Exercise the shipped English vocabulary through the same tap and commit
//! events as the native keyboard, including when run on Android with a pack.
use ime_core::{Action, Operation, Session, SwipePoint, SwipeStroke, Update};
use ime_latin::{KeyboardGeometry, LatinEngine};
use ime_session::Engine;

fn type_taps(engine: &mut LatinEngine, input: &str) -> Update {
    let mut geometry = KeyboardGeometry::qwerty();
    for key in &mut geometry.keys {
        key.x *= 100.;
        key.y *= 100.;
        key.width *= 100.;
        key.height *= 100.;
    }
    engine.update_geometry(geometry.clone());
    let mut update = engine.start(Session::default());
    for (i, ch) in input.chars().enumerate() {
        let key = geometry
            .keys
            .iter()
            .find(|k| k.key.to_char() == Some(ch.to_ascii_lowercase()))
            .unwrap();
        update = engine.process(Action::Swipe {
            strokes: vec![SwipeStroke {
                id: i as u64 + 1,
                text: ch.to_string(),
                sliding: false,
                finished: true,
                points: vec![SwipePoint {
                    x: key.x + 50.,
                    y: key.y + 50.,
                    time: i as u64 * 100,
                }],
            }],
        });
    }
    assert_eq!(update.composition.text, input);
    update
}

fn committed(update: &Update) -> String {
    update
        .operations
        .iter()
        .filter_map(|op| match op {
            Operation::Commit { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn english_taps_spellcheck_and_commit_agree() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (input, expected) in [
        ("teh", "the"),
        ("Adn", "And"),
        ("taht", "that"),
        ("waht", "what"),
        ("thier", "their"),
        ("recieve", "receive"),
        ("freind", "friend"),
        ("becuase", "because"),
        ("Keybaord", "Keyboard"),
        ("helo", "hello"),
        ("tomorow", "tomorrow"),
        ("wierd", "weird"),
        ("alot", "a lot"),
        ("im", "I'm"),
        ("ive", "I've"),
        ("dont", "don't"),
        ("keyboarf", "keyboard"),
    ] {
        let update = type_taps(&mut engine, input);
        let marked = update.candidates.iter().find(|c| c.is_correction);
        assert_eq!(
            marked.map(|c| c.text.as_str()),
            Some(expected),
            "{input}: {:?}",
            update.candidates
        );
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} ")
        );
        let result = engine.spellcheck(input, 3);
        assert!(!result.valid, "{input}");
        assert_eq!(
            result.suggestions.first().map(String::as_str),
            Some(expected),
            "{input}"
        );
    }
}

#[test]
fn contemporary_words_and_names_survive_space_and_punctuation() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for word in [
        "Grok",
        "Elon",
        "LGBTQ",
        "Kabylie",
        "ChatGPT",
        "OpenAI",
        "DeepSeek",
        "TikTok",
        "Instagram",
        "WhatsApp",
        "Reddit",
        "livestream",
        "selfie",
        "emoji",
        "Bitcoin",
        "blockchain",
        "deepfake",
        "podcast",
        "vlogging",
        "veganism",
        "COVID",
        "doomscrolling",
        "smartphone",
        "hashtag",
        "LOL",
        "cant",
        "wont",
    ] {
        let update = type_taps(&mut engine, word);
        assert!(engine.spellcheck(word, 5).valid, "{word}");
        assert!(update.candidates.iter().all(|c| !c.is_correction), "{word}");
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{word} ")
        );
        engine.process(Action::text(word));
        assert_eq!(
            committed(&engine.process(Action::text("."))),
            format!("{word}.")
        );
    }
    assert!(engine.spellcheck("don’t", 5).valid);
}

#[test]
fn proper_case_is_a_distinct_candidate_and_undo_keeps_the_literal() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (typed, expected) in [
        ("i", "I"),
        ("monday", "Monday"),
        ("english", "English"),
        ("london", "London"),
        ("youtube", "YouTube"),
        ("instagram", "Instagram"),
        ("whatsapp", "WhatsApp"),
        ("tiktok", "TikTok"),
    ] {
        let update = type_taps(&mut engine, typed);
        assert_eq!(update.candidates[0].text, typed);
        assert!(!update.candidates[0].is_correction);
        assert_eq!(update.candidates[1].text, expected);
        assert!(update.candidates[1].is_correction);
        assert!(engine.spellcheck(typed, 3).valid);
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} ")
        );
        assert_eq!(engine.process(Action::Delete).composition.text, typed);
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{typed} ")
        );
    }
}

#[test]
fn ambiguous_words_acronyms_and_internal_capitals_are_selectable() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (typed, expected) in [
        ("google", "Google"),
        ("apple", "Apple"),
        ("march", "March"),
        ("usa", "USA"),
        ("nasa", "NASA"),
        ("lgbtq", "LGBTQ"),
        ("iphone", "iPhone"),
        ("openai", "OpenAI"),
        ("chatgpt", "ChatGPT"),
    ] {
        let update = type_taps(&mut engine, typed);
        assert_eq!(update.candidates[1].text, expected);
        assert!(update.candidates.iter().all(|c| !c.is_correction));
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{typed} ")
        );
        let id = type_taps(&mut engine, typed).candidates[1].id.clone();
        assert_eq!(
            committed(&engine.process(Action::SelectCandidate { id })),
            format!("{expected} ")
        );
    }
}

#[test]
fn next_words_keep_engine_rank_and_exclude_existing_editor_tokens() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (before, next) in [
        ("have a ", "good"),
        ("how are ", "you"),
        ("thank you ", "for"),
    ] {
        let update = engine.start(Session {
            surrounding_before: before.into(),
            ..Default::default()
        });
        assert!(update.predicting);
        assert_eq!(update.candidates[0].text, next);
        let selected = engine.process(Action::SelectCandidate {
            id: update.candidates[0].id.clone(),
        });
        assert_eq!(committed(&selected).trim_end(), next);
    }
    let existing = engine.selection_changed("how a", "re you");
    assert!(existing.composition.text.is_empty());
    assert!(!existing.candidates.is_empty());
    assert!(!existing.predicting);
    engine.start(Session::default());
    assert!(!engine.process(Action::text("wor")).predicting);
}

#[test]
fn pair_case_obeys_word_boundaries_in_predictions_and_corrections() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.configure(ime_core::EngineSettings {
        candidate_count: 48, // Android's scrollable suggestion strip
        personalized_suggestions: false,
        ..Default::default()
    });
    // This very broad history can have more valid continuations than
    // the strip holds. Check spelling after typing the current word.
    engine.start(Session {
        surrounding_before: "the ".into(),
        ..Default::default()
    });
    let typed = engine.process(Action::text("american"));
    assert!(typed.candidates.iter().any(|c| c.text == "American"));
    assert_eq!(committed(&engine.process(Action::Space)), "American ");
    for (before, typed, expected) in [
        ("the ", "united", "United"),
        ("United ", "states", "States"),
        ("an ", "american", "American"),
        ("the ", "internet", "internet"),
        ("the. ", "united", "united"),
        ("United\n", "states", "states"),
        ("", "newyork", "New York"),
        ("", "unitedstates", "United States"),
        ("", "i'm", "I'm"),
    ] {
        let update = engine.start(Session {
            surrounding_before: before.into(),
            ..Default::default()
        });
        if !before.is_empty() && typed != expected {
            assert!(
                update.candidates.iter().any(|c| c.text == expected),
                "{before} {expected} {:?}",
                update.candidates
            );
        }
        engine.process(Action::text(typed));
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} "),
            "{before}{typed}"
        );
    }
}

#[test]
fn casing_survives_learning_and_respects_editor_and_typing_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session {
        surrounding_before: "use ".into(),
        ..Default::default()
    };
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine.start(session.clone());
    let update = engine.process(Action::text("chatgpt"));
    let id = update
        .candidates
        .iter()
        .find(|c| c.text == "ChatGPT")
        .unwrap()
        .id
        .clone();
    engine.process(Action::SelectCandidate { id });
    engine
        .user_dictionary()
        .add_word(&session.locale, "monday".into(), 220, None);
    engine.flush().unwrap();
    drop(engine);
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    assert_eq!(engine.start(session.clone()).candidates[0].text, "ChatGPT");
    engine.process(Action::text("monday"));
    assert_eq!(committed(&engine.process(Action::Space)), "monday ");
    let private = engine.start(Session {
        private_mode: true,
        ..session.clone()
    });
    assert!(private.candidates.iter().all(|c| c.text != "ChatGPT"));
    for settings in [
        ime_core::EngineSettings {
            auto_capitalization: false,
            ..Default::default()
        },
        ime_core::EngineSettings {
            auto_correction: false,
            ..Default::default()
        },
        ime_core::EngineSettings {
            lowercase_suggestions: true,
            ..Default::default()
        },
    ] {
        let lowercase = settings.lowercase_suggestions;
        engine.configure(settings);
        let update = type_taps(&mut engine, "london");
        assert_eq!(
            update.candidates.iter().any(|c| c.text == "London"),
            !lowercase
        );
        assert_eq!(committed(&engine.process(Action::Space)), "london ");
        let update = type_taps(&mut engine, "iPhone");
        assert_eq!(update.candidates[0].text, "iPhone");
        assert_eq!(committed(&engine.process(Action::Space)), "iPhone ");
    }
}

#[test]
fn missing_spaces_use_observed_pairs_and_can_be_undone() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (input, expected) in [
        ("ilove", "I love"),
        ("iam", "I am"),
        ("idont", "I don't"),
        ("icant", "I can't"),
        ("imgoing", "I'm going"),
        ("ivebeen", "I've been"),
        ("idontknow", "I don't know"),
        ("iloveyou", "I love you"),
        ("howareyou", "how are you"),
        ("Thisisthe", "This is the"),
        ("withthe", "with the"),
        ("Inthe", "In the"),
        ("thankyou", "thank you"),
        ("areyou", "are you"),
        ("ofthe", "of the"),
        ("forexample", "for example"),
        ("forthe", "for the"),
        ("howare", "how are"),
    ] {
        let update = type_taps(&mut engine, input);
        let correction = update.candidates.iter().find(|c| c.is_correction);
        assert_eq!(
            correction.map(|c| c.text.as_str()),
            Some(expected),
            "{input}"
        );
        let result = engine.spellcheck(input, 3);
        assert!(result.has_recommended_suggestion);
        assert_eq!(result.suggestions[0], expected);
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} ")
        );
        assert_eq!(engine.process(Action::Delete).composition.text, input);
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{input} ")
        );
    }
}

#[test]
fn a_sparse_history_still_distinguishes_spelling_from_spacing() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (before, typed, expected) in [
        ("a samurai ", "aword", "sword"),
        ("ways of ", "aking", "making"),
        ("wouldn't ", "amost", "almost"),
    ] {
        engine.start(Session {
            surrounding_before: before.into(),
            ..Default::default()
        });
        engine.process(Action::text(typed));
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} "),
            "{before}{typed}"
        );
    }
    engine.configure(ime_core::EngineSettings {
        lowercase_suggestions: true,
        ..Default::default()
    });
    type_taps(&mut engine, "imgoing");
    assert_eq!(committed(&engine.process(Action::Space)), "i'm going ");
}

#[test]
fn ambiguous_spaces_require_history_and_preserve_explicit_spelling() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (before, typed, expected) in [
        ("want ", "togo", "to go"),
        ("will ", "bethe", "be the"),
        ("", "togo", "Togo"),
        ("want ", "Togo", "Togo"),
        ("want. ", "togo", "Togo"),
        ("want ", "together", "together"),
    ] {
        engine.start(Session {
            surrounding_before: before.into(),
            ..Default::default()
        });
        engine.process(Action::text(typed));
        assert!(
            !engine
                .spellcheck(typed, 3)
                .suggestions
                .iter()
                .any(|s| s.contains(' '))
        );
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{expected} "),
            "{before}{typed}"
        );
        if expected.contains(' ') {
            assert_eq!(engine.process(Action::Delete).composition.text, typed);
            assert_eq!(
                committed(&engine.process(Action::Space)),
                format!("{typed} ")
            );
        }
    }
    let session = Session {
        surrounding_before: "want ".into(),
        ..Default::default()
    };
    engine
        .user_dictionary()
        .add_word(&session.locale, "togo".into(), 225, None);
    engine.start(session);
    engine.process(Action::text("togo"));
    assert_eq!(committed(&engine.process(Action::Space)), "togo ");
}

#[test]
fn restored_spaces_learn_separate_words_and_respect_editor_flags() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session {
        surrounding_before: "works ".into(),
        ..Default::default()
    };
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine.start(session.clone());
    engine.process(Action::text("withthe"));
    assert_eq!(committed(&engine.process(Action::text(","))), "with the,");
    engine.flush().unwrap();
    drop(engine);
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine.start(session.clone());
    for (previous, expected) in [("works", "with"), ("with", "the")] {
        assert_eq!(
            engine
                .user_dictionary()
                .learned_next(&session.locale, previous),
            [(expected, 1)]
        );
    }
    engine.start(Session {
        allow_auto_correction: false,
        ..session.clone()
    });
    let update = engine.process(Action::text("withthe"));
    assert!(update.candidates.iter().all(|c| !c.is_correction));
    assert_eq!(committed(&engine.process(Action::Space)), "withthe ");
    engine.start(Session {
        private_mode: true,
        ..session.clone()
    });
    engine.process(Action::text("withthe"));
    assert_eq!(committed(&engine.process(Action::Space)), "with the ");
    assert_eq!(
        engine
            .user_dictionary()
            .learned_next(&session.locale, "with"),
        [("the", 1)]
    );
}

#[test]
fn space_insertion_respects_compounds_casing_and_saved_words() {
    let dir = tempfile::tempdir().unwrap();
    let locale = Session::default().locale;
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine
        .user_dictionary()
        .add_word(&locale, "thankyou".into(), 225, None);
    engine
        .user_dictionary()
        .add_word(&locale, "iloveyou".into(), 225, None);
    engine.flush().unwrap();
    drop(engine);
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    for input in [
        "iloveyou", "idea", "iPhone", "ahead", "everyday", "without", "together", "thankyou",
        "WithThe", "WITHTHE",
    ] {
        let update = type_taps(&mut engine, input);
        assert!(
            update.candidates.iter().all(|c| !c.is_correction),
            "{input}"
        );
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{input} ")
        );
    }
}

#[test]
fn completions_require_selection_even_when_exact_word_is_unknown() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    let update = type_taps(&mut engine, "keyboar");
    assert!(!engine.spellcheck("keyboar", 5).has_recommended_suggestion);
    assert!(
        update
            .candidates
            .iter()
            .any(|c| c.text == "keyboard" && !c.is_correction)
    );
    assert_eq!(committed(&engine.process(Action::Space)), "keyboar ");
    let update = type_taps(&mut engine, "keyboar");
    let id = update
        .candidates
        .iter()
        .find(|c| c.text == "keyboard")
        .unwrap()
        .id
        .clone();
    assert_eq!(
        committed(&engine.process(Action::SelectCandidate { id })),
        "keyboard "
    );
}

#[test]
fn undo_then_separator_accepts_literal_and_new_words_still_correct() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    type_taps(&mut engine, "teh");
    assert_eq!(committed(&engine.process(Action::Space)), "the ");
    let restored = engine.process(Action::Delete);
    assert_eq!(restored.composition.text, "teh");
    assert!(restored.candidates.iter().all(|c| !c.is_correction));
    assert_eq!(committed(&engine.process(Action::text(","))), "teh,");
    engine.process(Action::Space);
    engine.process(Action::text("teh"));
    assert_eq!(committed(&engine.process(Action::Space)), "the ");
}

#[test]
fn saved_spelling_beats_dictionary_trigger_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let locale = Session::default().locale;
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine
        .user_dictionary()
        .add_word(&locale, "Wierd".into(), 250, None);
    engine.flush().unwrap();
    drop(engine);
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    type_taps(&mut engine, "Wierd");
    assert!(engine.spellcheck("Wierd", 5).valid);
    assert_eq!(committed(&engine.process(Action::Space)), "Wierd ");
    let result = engine
        .spellcheck_for_locale(&"en-GB".parse().unwrap(), "Wierd", 3)
        .unwrap();
    assert_eq!(result.suggestions[0], "Weird");
}

#[test]
fn undo_button_is_scoped_to_one_correction_even_without_predictions() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.configure(ime_core::EngineSettings {
        next_word_predictions: false,
        ..Default::default()
    });
    type_taps(&mut engine, "recieve");
    let first = engine.process(Action::Space);
    assert!(first.candidates.is_empty());
    let undo = first.undo_correction_id.unwrap();
    let reverted = engine.process(Action::SelectCandidate { id: undo.clone() });
    assert_eq!(reverted.composition.text, "recieve");
    assert!(reverted.undo_correction_id.is_none());
    assert_eq!(committed(&engine.process(Action::Space)), "recieve ");
    type_taps(&mut engine, "teh");
    let second = engine.process(Action::Space).undo_correction_id.unwrap();
    assert_ne!(undo, second);
    let stale = engine.process(Action::SelectCandidate { id: undo });
    assert!(stale.operations.is_empty());
    assert_eq!(stale.undo_correction_id.as_ref(), Some(&second));
    engine.selection_changed("another ", "");
    assert!(
        engine
            .process(Action::SelectCandidate { id: second })
            .operations
            .is_empty()
    );
}

#[test]
fn contraction_needs_context_to_override_a_valid_literal() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for (history, typed, expected) in [
        ("I ", "cant", "can't"),
        ("I ", "wont", "won't"),
        ("the ", "cant", "cant"),
        ("as is his ", "wont", "wont"),
        ("I ", "Cant", "Cant"),
        ("I ", "Grok", "Grok"),
    ] {
        engine.start(Session {
            surrounding_before: history.into(),
            ..Default::default()
        });
        let update = engine.process(Action::text(typed));
        let result = engine.process(Action::Space);
        assert_eq!(
            committed(&result),
            format!("{expected} "),
            "{history}{typed} {:?}",
            update.candidates
        );
        if typed != expected {
            engine.process(Action::Delete);
            assert_eq!(
                committed(&engine.process(Action::Space)),
                format!("{typed} ")
            );
        }
    }
}

#[test]
fn contextual_contractions_respect_saved_and_previously_accepted_words() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session {
        surrounding_before: "I ".into(),
        ..Default::default()
    };
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine
        .user_dictionary()
        .add_word(&session.locale, "cant".into(), 230, None);
    engine
        .user_dictionary()
        .learn_word(&session.locale, "I", "wont");
    engine.flush().unwrap();
    drop(engine);
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    for literal in ["cant", "wont"] {
        engine.start(session.clone());
        engine.process(Action::text(literal));
        assert_eq!(
            committed(&engine.process(Action::Space)),
            format!("{literal} ")
        );
    }
}
