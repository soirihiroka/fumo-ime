use super::*;
#[test]
fn typographic_word_connectors_preserve_composition_completion_and_persisted_history() {
    let directory = tempfile::tempdir().unwrap();
    for (tag, word) in [
        ("he-IL", "ג׳ון"),
        ("he-IL", "צה״ל"),
        ("he-IL", "בין־לאומי"),
        ("en-US", "non‑breaking"),
    ] {
        let locale = tag.parse().unwrap();
        let mut engine = LatinEngine::for_locale(&locale, Some(directory.path().into())).unwrap();
        engine.settings.auto_correction = false;
        engine.personal.add_word(&locale, word.into(), 230, None);
        engine.flush().unwrap();
        drop(engine);
        let mut engine = LatinEngine::for_locale(&locale, Some(directory.path().into())).unwrap();
        engine.settings.auto_correction = false;
        engine.start(Session {
            locale: locale.clone(),
            ..Default::default()
        });
        let mut typed = String::new();
        for c in word.chars() {
            typed.push(c);
            let update = engine.process(Action::text(c.to_string()));
            assert_eq!(
                update.composition.text, typed,
                "connector prematurely committed {word}"
            );
            assert!(
                update
                    .candidates
                    .iter()
                    .any(|candidate| candidate.text == word),
                "persisted completion {word}/{typed}"
            );
        }
        let update = engine.process(Action::Space);
        assert!(
            update
                .operations
                .contains(&Operation::Commit { text: word.into() })
        );
        assert_eq!(find_token(word, "", EditorKind::Text).unwrap().word, word);
    }
}
#[test]
fn native_scripts_keep_marks_candidates_and_persisted_user_words() {
    let directory = tempfile::tempdir().unwrap();
    for (tag, word, marked, personal) in [
        ("he-IL", "שלום", "שָׁלוֹם", "בדיקתמקשים"),
        ("ar-SA", "مرحبا", "مَرْحَبًا", "اختبارالمفاتيح"),
        ("hi-IN", "नमस्ते", "क्\u{200d}षेत्र", "निजीशब्दपरीक्षण"),
    ] {
        let locale: ime_core::Locale = tag.parse().unwrap();
        let mut engine = LatinEngine::for_locale(&locale, Some(directory.path().into())).unwrap();
        engine.settings.auto_correction = false;
        engine.start(Session {
            locale: locale.clone(),
            ..Default::default()
        });
        assert!(engine.dictionary.len() > 90_000, "{tag}: real dictionary");
        assert!(
            engine.spellcheck(word, 8).valid,
            "{tag}: common vocabulary {word}"
        );
        let mut prefix = String::new();
        for c in marked.chars() {
            prefix.push(c);
            let update = engine.process(Action::text(c.to_string()));
            assert_eq!(
                update.composition.text, prefix,
                "{tag}: signs must stay in the word"
            );
        }
        let committed = engine.process(Action::Space);
        assert!(committed.operations.contains(&Operation::Commit {
            text: marked.into()
        }));
        engine
            .personal
            .add_word(&locale, personal.into(), 240, None);
        engine.flush().unwrap();
        drop(engine);
        let mut restored = LatinEngine::for_locale(&locale, Some(directory.path().into())).unwrap();
        restored.start(Session {
            locale: locale.clone(),
            ..Default::default()
        });
        let prefix: String = personal.chars().take(4).collect();
        assert!(
            restored
                .process(Action::text(prefix))
                .candidates
                .iter()
                .any(|c| c.text == personal),
            "{tag}: persisted user vocabulary"
        );
        assert!(restored.spellcheck(personal, 8).valid);
    }
}

#[test]
fn common_email_domains_complete_before_and_after_at() {
    let mut engine = engine();
    engine.settings.candidate_count = 48;
    for typed in ["Alice+2", "Alice+2@"] {
        engine.start(Session {
            kind: EditorKind::Email,
            ..Session::default()
        });
        let update = engine.process(Action::text(typed));
        for domain in [
            "gmail.com",
            "outlook.com",
            "yahoo.com",
            "icloud.com",
            "hotmail.com",
            "aol.com",
            "proton.me",
            "protonmail.com",
            "live.com",
            "msn.com",
            "me.com",
            "mac.com",
            "mail.com",
            "gmx.com",
        ] {
            assert!(
                update
                    .candidates
                    .iter()
                    .any(|c| c.text == format!("Alice+2@{domain}")),
                "{typed}: {domain}"
            );
        }
        let candidate = update
            .candidates
            .iter()
            .find(|c| c.text == "Alice+2@outlook.com")
            .unwrap();
        let update = engine.process(Action::SelectCandidate {
            id: candidate.id.clone(),
        });
        assert!(update.operations.contains(&Operation::Commit {
            text: "Alice+2@outlook.com".into()
        }));
    }
    for (typed, expected) in [
        ("Alice@OUT", "Alice@outlook.com"),
        ("Alice@protonm", "Alice@protonmail.com"),
    ] {
        engine.start(Session {
            kind: EditorKind::Email,
            ..Session::default()
        });
        let update = engine.process(Action::text(typed));
        assert!(update.candidates.iter().any(|c| c.text == expected));
        assert!(
            !update
                .candidates
                .iter()
                .any(|c| c.text == "Alice@gmail.com")
        );
    }
}

#[test]
fn email_completion_preserves_addresses_and_does_not_correct_or_space() {
    let mut engine = engine();
    let session = Session {
        kind: EditorKind::Email,
        ..Session::default()
    };
    engine.start(session.clone());
    let update = engine.process(Action::text("keyboarf"));
    assert!(
        update
            .candidates
            .iter()
            .all(|c| c.text.starts_with("keyboarf"))
    );
    assert_eq!(update.candidates[0].text, "keyboarf");
    let update = engine.process(Action::Space);
    assert!(update.operations.contains(&Operation::Commit {
        text: "keyboarf".into()
    }));
    assert!(update.candidates.is_empty());
    let update = engine.process(Action::Space);
    assert_eq!(
        update.operations,
        vec![
            Operation::DeleteSurrounding {
                before: 1,
                after: 0
            },
            Operation::Commit { text: ". ".into() }
        ]
    );

    engine.start(session.clone());
    for ch in "Alice.Smith+2@gm".chars() {
        engine.process(Action::text(ch.to_string()));
    }
    let update = engine.process(Action::text("a"));
    assert_eq!(update.composition.text, "Alice.Smith+2@gma");
    assert!(update.candidates.iter().all(|c| !c.is_correction));
    let candidate = update
        .candidates
        .iter()
        .find(|c| c.text == "Alice.Smith+2@gmail.com")
        .unwrap();
    let selected = engine.process(Action::SelectCandidate {
        id: candidate.id.clone(),
    });
    assert!(selected.operations.contains(&Operation::Commit {
        text: "Alice.Smith+2@gmail.com".into()
    }));
    engine.start(session.clone());
    let update = engine.process(Action::text("Alice"));
    assert!(
        update
            .candidates
            .iter()
            .any(|c| c.text == "Alice.Smith+2@gmail.com")
    );
    engine.start(Session {
        private_mode: true,
        ..session.clone()
    });
    let update = engine.process(Action::text("Alice"));
    assert!(
        !update
            .candidates
            .iter()
            .any(|c| c.text == "Alice.Smith+2@gmail.com")
    );
    assert!(
        update
            .candidates
            .iter()
            .any(|c| c.text == "Alice@gmail.com")
    );
    engine.start(session.clone());
    engine.settings.personalized_suggestions = false;
    let update = engine.process(Action::text("Alice"));
    assert!(
        !update
            .candidates
            .iter()
            .any(|c| c.text == "Alice.Smith+2@gmail.com")
    );
    assert!(
        update
            .candidates
            .iter()
            .any(|c| c.text == "Alice@gmail.com")
    );
    engine.settings.suggestions = false;
    assert!(engine.process(Action::text("@g")).candidates.is_empty());
}

#[test]
fn email_cursor_edits_replace_the_whole_address() {
    let mut engine = engine();
    engine.start(Session {
        kind: EditorKind::Email,
        surrounding_before: "Alice.Smith+2@g".into(),
        surrounding_after: "ail.com".into(),
        ..Session::default()
    });
    let update = engine.process(Action::text("m"));
    assert_eq!(update.composition.text, "Alice.Smith+2@gmail.com");
    assert_eq!(update.composition.cursor, "Alice.Smith+2@gm".len());
    assert!(update.operations.contains(&Operation::DeleteSurrounding {
        before: "Alice.Smith+2@g".chars().count(),
        after: "ail.com".chars().count()
    }));
    assert_eq!(
        engine.process(Action::Delete).composition.text,
        "Alice.Smith+2@gail.com"
    );
    let update = engine.selection_changed("Alice.Smith+2@gm", "");
    let candidate = update
        .candidates
        .iter()
        .find(|c| c.text == "Alice.Smith+2@gmail.com")
        .unwrap();
    let update = engine.process(Action::SelectCandidate {
        id: candidate.id.clone(),
    });
    assert!(update.operations.contains(&Operation::DeleteSurrounding {
        before: "Alice.Smith+2@gm".chars().count(),
        after: 0
    }));
    assert!(update.operations.contains(&Operation::Commit {
        text: "Alice.Smith+2@gmail.com".into()
    }));
}

#[test]
fn extending_a_committed_or_reselected_word_ranks_the_whole_word() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for via_selection in [false, true] {
        engine.start(Session {
            surrounding_before: "This is actual".into(),
            surrounding_after: " text".into(),
            ..Session::default()
        });
        if via_selection {
            engine.selection_changed("This is actual", " text");
        }
        let update = engine.process(Action::text("l"));
        assert_eq!(update.composition.text, "actuall");
        assert!(matches!(
            update.operations.first(),
            Some(Operation::DeleteSurrounding {
                before: 6,
                after: 0
            })
        ));
        let update = engine.process(Action::text("y"));
        assert_eq!(update.composition.text, "actually");
        assert!(update.candidates.iter().any(|c| c.text == "actually"));
        let committed = engine.process(Action::Space);
        assert_eq!(
            committed
                .operations
                .iter()
                .filter_map(|op| if let Operation::Commit { text } = op {
                    Some(text.as_str())
                } else {
                    None
                })
                .collect::<String>(),
            "actually "
        );
        assert_eq!(engine.context_before, "This is actually ");
        assert_eq!(engine.context_after, " text");
    }
}

#[test]
fn inserting_inside_a_word_preserves_its_suffix_and_cursor() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session {
        surrounding_before: "a key".into(),
        surrounding_after: "oard example".into(),
        ..Session::default()
    });
    let update = engine.process(Action::text("b"));
    assert_eq!(update.composition.text, "keyboard");
    assert_eq!(update.composition.cursor, 4);
    assert!(matches!(
        update.operations.first(),
        Some(Operation::DeleteSurrounding {
            before: 3,
            after: 4
        })
    ));
    let update = engine.process(Action::Delete);
    assert_eq!(update.composition.text, "keyoard");
    assert_eq!(update.composition.cursor, 3);
    assert_eq!(engine.context_before, "a ");
    assert_eq!(engine.context_after, " example");
}

fn engine() -> LatinEngine {
    LatinEngine::bundled(None).unwrap()
}

#[test]
fn deleting_a_word_separator_reopens_the_whole_composition() {
    let mut engine = engine();
    engine.settings.auto_correction = false;
    for word in ["its", "keyboard", "café"] {
        engine.start(Session {
            surrounding_before: "Before ".into(),
            surrounding_after: " after".into(),
            ..Session::default()
        });
        engine.process(Action::text(word));
        for _ in 0..3 {
            engine.process(Action::Space);
            let update = engine.process(Action::Delete);
            assert_eq!(update.composition.text, word);
            assert_eq!(update.composition.cursor, word.len());
            assert_eq!(engine.context_before, "Before ");
            assert_eq!(engine.context_after, " after");
            assert!(
                update
                    .candidates
                    .iter()
                    .any(|candidate| candidate.text == word)
            );
            if word == "its" {
                assert!(
                    update
                        .candidates
                        .iter()
                        .any(|candidate| candidate.text == "it's")
                );
            }
        }
    }
}

#[test]
fn deleting_after_an_editor_restart_or_cursor_move_uses_the_current_word_range() {
    let mut engine = engine();
    engine.start(Session {
        surrounding_before: "Before its ".into(),
        surrounding_after: " after".into(),
        ..Session::default()
    });
    assert_eq!(engine.process(Action::Delete).composition.text, "its");
    engine.selection_changed("A keyx", "board example");
    let update = engine.process(Action::Delete);
    assert_eq!(update.composition.text, "keyboard");
    assert_eq!(update.composition.cursor, 3);
    assert_eq!(engine.context_before, "A ");
    assert_eq!(engine.context_after, " example");
    engine.selection_changed("Before  ", " after");
    assert!(engine.process(Action::Delete).composition.text.is_empty());
}

#[test]
fn contractions_rank_as_alternatives_and_respect_case_preferences() {
    let mut engine = engine();
    for (typed, expected) in [
        ("its", "it's"),
        ("ive", "I've"),
        ("dont", "don't"),
        ("youre", "you're"),
        ("isnt", "isn't"),
        ("Ive", "I've"),
        ("IVE", "I'VE"),
    ] {
        engine.start(Session::default());
        let update = engine.process(Action::text(typed));
        assert!(
            update
                .candidates
                .iter()
                .take(3)
                .any(|candidate| candidate.text == expected),
            "{typed}: {:?}",
            update
                .candidates
                .iter()
                .map(|c| &c.text)
                .collect::<Vec<_>>()
        );
    }
    engine.settings.lowercase_suggestions = true;
    engine.start(Session::default());
    let update = engine.process(Action::text("ive"));
    assert!(
        update
            .candidates
            .iter()
            .any(|candidate| candidate.text == "i've")
    );
    engine.start(Session::default());
    engine.process(Action::text("its"));
    let update = engine.process(Action::Space);
    assert!(
        update
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { text } if text == "its"))
    );
    assert!(
        !update
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { text } if text == "it's"))
    );
}

#[test]
fn indexed_spelling_matches_exhaustive_weighted_search() {
    let engine = engine();
    for geometry in [
        KeyboardGeometry { keys: vec![] },
        KeyboardGeometry::qwerty(),
    ] {
        for word in [
            "a",
            "ac",
            "actually",
            "keybo",
            "keyboarf",
            "qwerty",
            "its",
            "ive",
            "dont",
            "rocknroll",
            "café",
            "über",
            "İ",
            "zzzzzz",
            "actuallykeyboard",
        ] {
            for positioned in [false, true] {
                let input = vec![if positioned { (2, 1) } else { (-1, -1) }; word.chars().count()];
                let folded = word.to_lowercase();
                let mut reference = SpellingDistance::new(&folded, &input, &geometry);
                let mut seen = std::collections::HashSet::new();
                let expected: Vec<_> = engine
                    .dictionary
                    .prefix_indices(&folded)
                    .into_iter()
                    .chain(engine.dictionary.length_indices(folded.chars().count()))
                    .filter(|&i| seen.insert(i))
                    .filter_map(|i| {
                        let entry = engine.dictionary.entry(i).word.to_lowercase();
                        let d = reference.measure(&entry);
                        let contraction = entry.contains(['\'', '’'])
                            && entry
                                .chars()
                                .filter(|c| !matches!(c, '\'' | '’'))
                                .eq(folded.chars().filter(|c| !matches!(c, '\'' | '’')));
                        (d <= 2.25 || entry.starts_with(&folded) || contraction).then_some((i, d))
                    })
                    .collect();
                let actual = engine
                    .dictionary
                    .spelling
                    .search(&folded, &input, &geometry);
                assert_eq!(actual, expected, "{word}, positioned={positioned}");
            }
        }
    }
}

#[test]
#[cfg(feature = "source-data")]
#[ignore = "complete short-prefix ranking and personalization oracle across all bundled vocabularies"]
fn prepared_completion_frontiers_preserve_full_ranking() {
    for tag in [
        "en-US", "de-DE", "es-ES", "fr-FR", "it-IT", "pt-BR", "ru-RU", "cs-CZ", "da-DK", "el-GR",
        "fi-FI", "hr-HR", "lt-LT", "lv-LV", "nb-NO", "nl-NL", "pl-PL", "pt-PT", "ro-RO", "sl-SI",
        "sr-RS", "sv-SE", "tr-TR", "he-IL", "ar-SA", "hi-IN",
    ] {
        let locale: ime_core::Locale = tag.parse().unwrap();
        let dictionary = Arc::new(LatinDictionary::from_packed(
            crate::bundled_bytes::packed(&locale),
            locale.id.language.as_str(),
        ));
        let mut engine = LatinEngine::with_dictionary(dictionary, &locale, None, false);
        engine.start(Session {
            locale: locale.clone(),
            ..Session::default()
        });
        let words: Vec<_> = engine
            .dictionary
            .spelling
            .common(true, 48)
            .map(|id| engine.dictionary.entry(id).word.to_owned())
            .filter(|word| word.chars().count() >= 3)
            .take(2)
            .collect();
        let mut queries = std::collections::BTreeSet::<String>::new();
        for word in &words {
            for length in 1..=word.chars().count().min(6) {
                queries.insert(
                    lower_for_locale(word, &locale)
                        .chars()
                        .take(length)
                        .collect(),
                );
            }
        }
        // Force a long low-frequency completion outside the base frontier
        // to beat ordinary corpus scores through real user vocabulary.
        let long = engine
            .dictionary
            .iter_views()
            .find(|entry| {
                entry.word.chars().count() > 7
                    && queries
                        .iter()
                        .any(|q| entry.word.to_lowercase().starts_with(q))
            })
            .map(|entry| entry.word.to_owned());
        if let Some(word) = long {
            engine.personal.add(ime_dictionary::UserEntry {
                locale: locale.clone(),
                reading: word.to_lowercase(),
                text: word,
                previous: String::new(),
                left_pos: 0,
                right_pos: 0,
                learned: false,
                use_count: 100_000,
            });
        }
        for block in [false, true] {
            engine.settings.block_potentially_offensive = block;
            for query in &queries {
                let folded = crate::dictionary::fold_case(query);
                if engine.dictionary.prefix_indices(&folded).len() > 128 {
                    assert!(
                        engine
                            .dictionary
                            .packed
                            .as_ref()
                            .unwrap()
                            .completion_frontier(&folded)
                            .is_some(),
                        "missing {tag}/{folded}"
                    );
                }
                for positioned in [false, true] {
                    let input =
                        vec![if positioned { (2, 1) } else { (-1, -1) }; query.chars().count()];
                    for limit in [48, 128] {
                        let fast = engine.rank(query, &input, limit);
                        let full = engine.rank_exhaustive(query, &input, limit);
                        let view = |values: Vec<Ranked>| {
                            values
                                .into_iter()
                                .map(|r| (r.word, r.score, r.appropriate))
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(
                            view(fast),
                            view(full),
                            "{tag}/{query}/{block}/{positioned}/{limit}"
                        );
                    }
                }
            }
        }
        assert!(engine.dictionary.materialized.get().is_none());
    }
}

#[test]
fn indexed_ranking_preserves_scores_order_and_personalization() {
    let mut engine = engine();
    engine.start(Session::default());
    engine
        .personal
        .add_word(&engine.session.locale, "keyboardist".into(), 250, None);
    for word in [
        "a", "ac", "actually", "keybo", "keyboarf", "its", "ive", "dont", "café", "zzzzzz",
    ] {
        let input = vec![(-1, -1); word.chars().count()];
        let indexed = engine.rank(word, &input, 48);
        let exhaustive = engine.rank_exhaustive(word, &input, 48);
        assert_eq!(
            indexed
                .iter()
                .map(|r| (&r.word, r.score, r.appropriate))
                .collect::<Vec<_>>(),
            exhaustive
                .iter()
                .map(|r| (&r.word, r.score, r.appropriate))
                .collect::<Vec<_>>(),
            "{word}"
        );
    }
}

#[test]
fn single_key_costs_distinguish_repeats_omissions_and_substitutions() {
    assert_eq!(single_key_bonus("helo", "hello"), 1.25);
    assert_eq!(single_key_bonus("heello", "hello"), 1.25);
    assert_eq!(single_key_bonus("caféé", "café"), 1.25);
    assert_eq!(single_key_bonus("wnts", "wants"), 0.35);
    assert_eq!(single_key_bonus("caf", "café"), 0.);
    assert_eq!(single_key_bonus("ello", "hello"), 0.);
    assert_eq!(single_key_bonus("café", "cafe"), 0.);
    assert_eq!(single_key_bonus("helxo", "hello"), 0.);
    assert_eq!(single_key_bonus("mrchen", "märchen"), 0.35);
}

#[test]
fn single_tap_corrections_preserve_complete_words() {
    for (typed, expected) in [
        ("wnts", "wants"),
        ("keybooard", "keyboard"),
        ("keyboarrd", "keyboard"),
        ("Grok", "Grok"),
        ("letter", "letter"),
    ] {
        let mut engine = engine();
        engine.start(Session::default());
        engine.process(Action::text(typed));
        let update = engine.process(Action::Space);
        assert!(
            update.operations.contains(&Operation::Commit {
                text: expected.into()
            }),
            "{typed}: {:?}",
            update.operations
        );
    }
}

#[test]
fn typing_uses_full_dictionary_for_completion_and_correction() {
    let mut engine = engine();
    engine.start(Session::default());
    let update = engine.process(Action::text("keybo"));
    assert!(
        update
            .candidates
            .iter()
            .any(|value| value.text == "keyboard")
    );

    engine.start(Session::default());
    engine.process(Action::text("keyboarf"));
    let update = engine.process(Action::Space);
    assert!(update.operations.iter().any(|operation| matches!(operation,
        Operation::Commit { text } if text == "keyboard")));
}

#[test]
fn address_fields_keep_their_spacing_contract_and_candidate_suffixes() {
    for kind in [EditorKind::Url, EditorKind::Email] {
        let mut engine = engine();
        engine.start(Session {
            kind,
            ..Session::default()
        });
        engine.process(Action::text("keyboarf"));
        let space = engine.process(Action::Space);
        assert!(space.operations.contains(&Operation::Commit {
            text: "keyboarf".into()
        }));
        let second_space = engine.process(Action::Space);
        assert!(
            second_space
                .operations
                .contains(&Operation::Commit { text: ". ".into() })
        );
        let dot = engine.process(Action::text("."));
        assert_eq!(
            format!("{}{}", engine.context_before, dot.composition.text),
            "keyboarf. ."
        );

        engine.start(Session {
            kind,
            ..Session::default()
        });
        let update = engine.process(Action::text("keybo"));
        let candidate = &update.candidates[0];
        let selected = engine.process(Action::SelectCandidate {
            id: candidate.id.clone(),
        });
        assert!(selected.operations.contains(&Operation::Commit {
            text: candidate.text.clone()
        }));
    }
}

#[test]
fn editor_can_show_suggestions_without_authorizing_auto_correction() {
    let mut engine = engine();
    engine.start(Session {
        allow_auto_correction: false,
        ..Session::default()
    });
    let update = engine.process(Action::text("keyboarf"));
    assert!(
        update
            .candidates
            .iter()
            .any(|candidate| candidate.text == "keyboard")
    );
    assert!(
        update
            .candidates
            .iter()
            .all(|candidate| !candidate.is_correction)
    );
    let update = engine.process(Action::Space);
    assert!(update.operations.contains(&Operation::Commit {
        text: "keyboarf".into()
    }));
}

#[test]
fn form_editor_can_accept_candidates_without_appending_a_space() {
    let mut engine = engine();
    engine.start(Session {
        allow_auto_space: false,
        ..Session::default()
    });
    let update = engine.process(Action::text("keybo"));
    let candidate = update
        .candidates
        .iter()
        .find(|candidate| candidate.text == "keyboard")
        .unwrap();
    let selected = engine.process(Action::SelectCandidate {
        id: candidate.id.clone(),
    });
    assert!(selected.operations.contains(&Operation::Commit {
        text: "keyboard".into()
    }));
}

#[test]
fn user_shortcuts_history_contacts_and_privacy_are_separate() {
    let mut engine = engine();
    engine.start(Session::default());
    engine.personal.add_word(
        &engine.session.locale,
        "On my way".into(),
        250,
        Some("omw".into()),
    );
    let update = engine.process(Action::text("omw"));
    assert!(
        update
            .candidates
            .iter()
            .any(|value| value.text == "On my way")
    );

    engine.start(Session::default());
    engine.import_contacts(["Zaphod Beeblebrox".into()]);
    let update = engine.process(Action::text("zaph"));
    assert!(update.candidates.iter().any(|value| value.text == "Zaphod"));
    let full = engine.process(Action::text("od"));
    assert_eq!(full.candidates[0].text, "zaphod");
    assert_eq!(full.candidates[1].text, "Zaphod");
    assert!(!full.candidates[1].is_correction);

    let private = Session {
        private_mode: true,
        ..Session::default()
    };
    engine.start(private);
    let update = engine.process(Action::text("omw"));
    assert!(
        !update
            .candidates
            .iter()
            .any(|value| value.text == "On my way")
    );
}

#[test]
fn supplementary_delete_counts_one_scalar_and_cursor_is_utf8() {
    let mut engine = engine();
    engine.start(Session::default());
    let update = engine.process(Action::text("é"));
    assert_eq!(2, update.composition.cursor);
    let update = engine.process(Action::Delete);
    assert!(matches!(
        update.operations.last(),
        Some(Operation::FinishComposition)
    ));

    let session = Session {
        kind: EditorKind::Password,
        surrounding_before: "𐐀".into(),
        ..Session::default()
    };
    engine.start(session);
    let update = engine.process(Action::Delete);
    assert!(matches!(
        update.operations.as_slice(),
        [Operation::DeleteSurrounding {
            before: 1,
            after: 0
        }]
    ));
}

#[test]
fn spacing_recorrection_and_spellcheck_behave_like_latin_ime() {
    let mut engine = engine();
    let session = Session {
        surrounding_before: "hello ".into(),
        ..Session::default()
    };
    engine.start(session);
    let update = engine.process(Action::text(","));
    assert!(
        matches!(update.operations.as_slice(), [Operation::DeleteSurrounding { before: 1, after: 0 }, Operation::Commit { text }] if text == ",")
    );

    engine.start(Session {
        surrounding_before: "hello ".into(),
        ..Session::default()
    });
    engine.process(Action::text("world"));
    let update = engine.process(Action::text("."));
    assert!(
        !update
            .operations
            .iter()
            .any(|operation| matches!(operation, Operation::DeleteSurrounding { .. }))
    );
    assert_eq!(engine.context_before, "hello world.");

    let result = engine.spellcheck("keyboarf", 5);
    assert!(!result.valid);
    assert!(result.suggestions.iter().any(|word| word == "keyboard"));

    let update = engine.selection_changed("a keyb", "oard test");
    assert!(
        update
            .candidates
            .iter()
            .any(|value| value.text == "keyboard")
    );
}

#[test]
fn english_predictions_use_context_and_preserve_persisted_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let session = Session {
        surrounding_before: "Thank ".into(),
        ..Default::default()
    };
    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine.start(session.clone());
    assert_eq!(engine.predictions()[0].word, "you");
    engine.context_before = "Thank you ".into();
    assert_eq!(engine.predictions()[0].word, "for");
    for prefix in ["t", "w", "fo"] {
        let input = vec![(-1, -1); prefix.len()];
        let indexed = engine.rank(prefix, &input, 3);
        let complete = engine.rank_exhaustive(prefix, &input, 3);
        assert!(
            indexed
                .iter()
                .map(|r| (&r.word, r.score))
                .eq(complete.iter().map(|r| (&r.word, r.score))),
            "{prefix}"
        );
    }
    for history in ["thank. ", "thank\n", "thank! "] {
        engine.context_before = history.into();
        assert!(engine.context_links().is_empty(), "{history:?}");
    }
    engine
        .personal
        .learn_word(&session.locale, "thank", "everyone");
    engine.flush().unwrap();
    drop(engine);

    let mut engine = LatinEngine::bundled(Some(dir.path().into())).unwrap();
    engine.settings.personalized_suggestions = true;
    engine.start(session);
    assert_eq!(engine.predictions()[0].word, "everyone");
    engine.settings.personalized_suggestions = false;
    assert_eq!(engine.predictions()[0].word, "you");
}

#[test]
fn conversational_predictions_follow_the_full_history() {
    let mut engine = engine();
    engine.settings.personalized_suggestions = false;
    engine.start(Session::default());
    for (prefix, expected) in [
        ("let me ", "know"),
        ("talk to ", "you"),
        ("on my ", "phone"),
    ] {
        engine.context_before = prefix.into();
        let candidates = engine.predictions();
        assert_eq!(candidates[0].word, expected, "{prefix}");
        assert!(candidates.iter().all(|item| !item.appropriate));
        let last = prefix.split_whitespace().last().unwrap();
        engine.context_before = format!("{last} ");
        let single = engine.predictions()[0].word.clone();
        engine.context_before = prefix.replacen(' ', "\n", 1);
        assert_eq!(engine.predictions()[0].word, single);
    }
}

// Use one immutable packed dictionary for the whole audit process, just as
// the bundled engine does. Ordinary tests always exercise the actual bundle.
fn english_audit_engine() -> LatinEngine {
    let Some(path) = std::env::var_os("FUMO_AUDIT_ENGLISH_PACK") else {
        return engine();
    };
    static PACK: OnceLock<Vec<u8>> = OnceLock::new();
    let data = PACK.get_or_init(|| {
        eprintln!("Auditing English dictionary {path:?}");
        std::fs::read(path).expect("read previous English pack")
    });
    LatinEngine::with_dictionary(
        Arc::new(LatinDictionary::from_packed(data, "en")),
        &icu_locale_core::locale!("en-US"),
        None,
        false,
    )
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_predictions_improve_on_unigram_fallback() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/vocab");
    prediction_audit(&root.join("english-held-out.tsv"));
    if let Some(path) = std::env::var_os("FUMO_PREDICTION_EVAL") {
        for file in std::env::split_paths(&path) {
            prediction_audit(&file);
        }
    }
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate Common Voice evaluation splits"]
fn english_held_out_common_voice_predictions() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/vocab");
    for source in ["spoken-eval.tsv", "wiki-eval.tsv"] {
        prediction_audit(&root.join(source));
    }
}

fn prediction_audit(path: &std::path::Path) {
    let rows = std::fs::read_to_string(path).unwrap();
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    engine.settings.candidate_count = 3;
    engine.start(Session::default());
    engine.context_before = "unknownnonword ".into();
    assert!(engine.context_links().is_empty());
    let baseline = engine.predictions();
    assert_eq!(baseline.len(), 3);
    let mut counts = [[0; 2]; 2];
    for row in rows.lines() {
        let (history, target) = row.split_once('\t').unwrap();
        engine.context_before = format!("{history} ");
        for (index, candidates) in [&baseline, &engine.predictions()].into_iter().enumerate() {
            if let Some(rank) = candidates
                .iter()
                .position(|r| r.word.to_lowercase() == target)
            {
                counts[index][0] += usize::from(rank == 0);
                counts[index][1] += 1;
            }
        }
    }
    eprintln!(
        "{}: {} targets, [top one, top three] unigram and contextual: {counts:?}",
        path.file_name().unwrap().to_string_lossy(),
        rows.lines().count()
    );
    for (contextual, unigram) in counts[1].into_iter().zip(counts[0]) {
        assert!(contextual > unigram);
    }
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_capitalization() {
    let rows = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/vocab/english-case-held-out.tsv"
    ))
    .unwrap();
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    engine.settings.emoji_suggestions = false;
    let mut needed = 0;
    let mut correct = 0;
    let mut wrong = 0;
    let mut offered = 0;
    for row in rows.lines() {
        let (history, target) = row.split_once('\t').unwrap();
        let typed = target.to_ascii_lowercase();
        engine.start(Session {
            surrounding_before: format!("{history} "),
            ..Default::default()
        });
        let update = engine.process(Action::text(&typed));
        if typed != target {
            needed += 1;
            if update.candidates.iter().take(3).any(|c| c.text == target) {
                offered += 1;
            }
        }
        if let Some(c) = update.candidates.iter().find(|c| c.is_correction)
            && c.text.eq_ignore_ascii_case(&typed)
        {
            if c.text == target {
                correct += 1;
            } else {
                wrong += 1;
            }
        }
    }
    eprintln!(
        "{} tokens, {needed} need casing, {correct} correct automatic changes, {wrong} incorrect, {offered} correct in top three",
        rows.lines().count()
    );
    assert!(correct > wrong);
    assert!(offered >= correct);
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_correctly_typed_words() {
    let rows = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/vocab/english-case-held-out.tsv"
    ))
    .unwrap();
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    engine.settings.emoji_suggestions = false;
    let mut changes = [0usize; 3];
    let mut examples = BTreeMap::new();
    for row in rows.lines() {
        let (history, target) = row.split_once('\t').unwrap();
        engine.start(Session {
            surrounding_before: format!("{history} "),
            ..Default::default()
        });
        let update = engine.process(Action::text(target));
        let expected = update
            .candidates
            .iter()
            .find(|c| c.is_correction)
            .map_or(target, |c| c.text.as_str());
        let committed = engine.process(Action::Space);
        let word = committed
            .operations
            .iter()
            .find_map(|op| match op {
                Operation::Commit { text } => Some(text.as_str()),
                _ => None,
            })
            .unwrap();
        assert_eq!(word, expected, "preview disagrees with Space for {row}");
        if word != target {
            let class = if word.eq_ignore_ascii_case(target) {
                0
            } else if word.contains(' ') {
                1
            } else {
                2
            };
            changes[class] += 1;
            *examples.entry((target, word.to_owned())).or_insert(0usize) += 1;
        }
    }
    let mut examples: Vec<_> = examples.into_iter().collect();
    examples.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    eprintln!(
        "{} original tokens, changes [case, split, other]: {changes:?}, most common: {:?}",
        rows.lines().count(),
        &examples[..examples.len().min(15)]
    );
    assert!(!rows.is_empty());
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_missing_spaces() {
    let rows = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/vocab/english-held-out.tsv"
    ))
    .unwrap();
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    let mut trials = 0;
    let mut correct = 0;
    let mut other = 0;
    let mut wrong_boundary = 0;
    for row in rows.lines() {
        let (history, right) = row.split_once('\t').unwrap();
        let (prefix, left) = history.rsplit_once(' ').unwrap_or(("", history));
        let joined = format!("{left}{right}");
        if !joined.bytes().all(|b| b.is_ascii_lowercase()) {
            continue;
        }
        trials += 1;
        engine.start(Session {
            surrounding_before: format!("{prefix} "),
            ..Default::default()
        });
        let update = engine.process(Action::text(joined));
        if let Some(candidate) = update.candidates.iter().find(|c| c.is_correction) {
            let replacement = &candidate.text;
            if replacement.eq_ignore_ascii_case(&format!("{left} {right}")) {
                correct += 1;
            } else if replacement.contains(' ') {
                wrong_boundary += 1;
            } else {
                other += 1;
            }
        }
    }
    eprintln!(
        "{trials} joined pairs, {correct} restored, {wrong_boundary} other phrases, {other} single-word replacements"
    );
    assert!(correct > wrong_boundary);
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_contextual_typo_audit() {
    typo_audit(false);
}

#[test]
#[ignore = "Run utils/import_english_context.py to populate the held-out split"]
fn english_held_out_adjacent_and_extra_key_audit() {
    typo_audit(true);
}

fn typo_audit(tap_errors: bool) {
    let rows = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/vocab/english-held-out.tsv"
    ))
    .unwrap();
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    engine.start(Session::default());
    // Exercise the actual editor path separately. It retains the literal
    // and may surface a case variant before a ranked correction.
    let mut editor = english_audit_engine();
    editor.settings.personalized_suggestions = false;
    editor.settings.emoji_suggestions = false;
    let mut commits = [0usize; 3];
    let mut results = [[0usize; 3]; 2];
    let mut trials = 0;
    let verbose = std::env::var_os("FUMO_AUDIT_TYPOS").is_some();
    for (i, row) in rows.lines().enumerate() {
        let (history, target) = row.split_once('\t').unwrap();
        if target.len() < 4 || !target.bytes().all(|b| b.is_ascii_lowercase()) {
            continue;
        }
        // Rotate the error position independently of dictionary membership.
        // Include ambiguous edits that yield another valid word.
        let mut bytes = target.as_bytes().to_vec();
        let position = (i / 2) % (bytes.len() - 1);
        if tap_errors {
            let at = (i / 2) % bytes.len();
            if i % 2 == 0 {
                // Alternate left and right neighbours, moving inward at the edges.
                let (row, key) = [b"qwertyuiop".as_slice(), b"asdfghjkl", b"zxcvbnm"]
                    .into_iter()
                    .find_map(|row| row.iter().position(|c| *c == bytes[at]).map(|j| (row, j)))
                    .unwrap();
                let left = key + 1 == row.len() || (key > 0 && i % 4 == 0);
                bytes[at] = row[if left { key - 1 } else { key + 1 }];
            } else {
                bytes.insert(at, bytes[at]);
            }
        } else if i % 2 == 0 {
            bytes.swap(position, position + 1);
        } else {
            bytes.remove(position);
        }
        let typo = String::from_utf8(bytes).unwrap();
        if typo == target {
            continue;
        }
        editor.start(Session {
            surrounding_before: format!("{history} "),
            ..Default::default()
        });
        let update = editor.process(Action::text(&typo));
        let highlighted = update.candidates.iter().find(|c| c.is_correction);
        let expected = highlighted.map_or(typo.as_str(), |c| c.text.as_str());
        let committed = editor.process(Action::Space);
        let actual = committed.operations.iter().find_map(|op| match op {
            Operation::Commit { text } => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(
            actual,
            Some(expected),
            "preview disagrees with Space for {typo}"
        );
        let outcome = if expected.eq_ignore_ascii_case(target) {
            0
        } else if expected == typo {
            2
        } else {
            1
        };
        commits[outcome] += 1;
        engine.composing.set(typo.clone());
        let points = vec![(-1, -1); typo.len()];
        for (counts, context) in results.iter_mut().zip(["", history]) {
            engine.context_before = format!("{context} ");
            let ranked = engine.rank(&typo, &points, 3);
            if verbose && !context.is_empty() {
                let applied = engine.should_correct(ranked.first());
                let choices = ranked
                    .iter()
                    .map(|r| (&r.word, r.score, r.appropriate))
                    .collect::<Vec<_>>();
                eprintln!(
                    "TYPO\t{context}\t{typo}\t{target}\t{applied}\t{}",
                    serde_json::to_string(&choices).unwrap()
                );
            }
            if engine.should_correct(ranked.first()) {
                if ranked[0].word.eq_ignore_ascii_case(target) {
                    counts[0] += 1;
                } else {
                    counts[1] += 1;
                }
            }
            if ranked.iter().any(|r| r.word.eq_ignore_ascii_case(target)) {
                counts[2] += 1;
            }
        }
        trials += 1;
    }
    let kind = if tap_errors {
        "adjacent/extra"
    } else {
        "swap/omission"
    };
    eprintln!(
        "{trials} {kind} typos, [correct replacements, wrong replacements, top three] unigram and contextual: {results:?}"
    );
    eprintln!("{kind} Space commits [correct, wrong, unchanged]: {commits:?}");
    assert_eq!(commits.iter().sum::<usize>(), trials);
    assert!(commits[0] > commits[1]);
    assert!(trials > 0);
    assert!(results[1][0] >= results[0][0]);
    assert!(results[1][1] <= results[0][1]);
    assert!(results[1][2] >= results[0][2]);
}

#[test]
#[ignore = "Run utils/import_english_context.py and optionally utils/english_chat_eval.py"]
fn english_held_out_joined_phrases() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/vocab");
    let mut engine = english_audit_engine();
    engine.settings.personalized_suggestions = false;
    engine.settings.emoji_suggestions = false;
    let mut sources = vec!["english-held-out.tsv"];
    if root.join("chat-eval.tsv").is_file() {
        sources.push("chat-eval.tsv");
    }
    for source in sources {
        let rows = std::fs::read_to_string(root.join(source)).unwrap();
        let mut totals = [[0usize; 4]; 3];
        for line in rows.lines() {
            let (before, last) = line.split_once('\t').unwrap();
            let words: Vec<_> = before.split_whitespace().chain([last]).collect();
            for size in 2..=words.len().min(3) {
                let words = &words[words.len() - size..];
                let expected = words.join(" ");
                let contracted = expected.contains('\'');
                if !contracted && size == 2 && words[0].len() > 1 {
                    continue;
                }
                let typed = words.join("").replace('\'', "");
                if !typed.bytes().all(|c| c.is_ascii_lowercase()) {
                    continue;
                }
                let class = if contracted { 2 } else { size - 2 };
                engine.start(Session::default());
                let update = engine.process(Action::text(typed.clone()));
                let preview = update
                    .candidates
                    .iter()
                    .find(|c| c.is_correction)
                    .map_or(typed.as_str(), |c| &c.text);
                let result = engine.process(Action::Space);
                let word = result
                    .operations
                    .iter()
                    .find_map(|op| match op {
                        Operation::Commit { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(preview, word);
                let outcome = if word.eq_ignore_ascii_case(&expected) {
                    0
                } else if word.eq_ignore_ascii_case(&typed) {
                    1
                } else if word.contains(' ') {
                    2
                } else {
                    3
                };
                totals[class][outcome] += 1;
            }
        }
        eprintln!(
            "{source} one-letter starts, triples, contractions [restored, untouched, other split, other replacement] {totals:?}"
        );
        assert!(totals.iter().all(|row| row.iter().sum::<usize>() > 0));
    }
}
