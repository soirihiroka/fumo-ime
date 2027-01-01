use ime_core::{Action, EditorKind, Operation, Session, SwipePoint, SwipeStroke};
use ime_latin::{KeyboardGeometry, LatinEngine};
use ime_session::Engine;

fn stroke(id: u64, path: &[(char, u64)], sliding: bool, finished: bool) -> SwipeStroke {
    let geometry = KeyboardGeometry::qwerty();
    SwipeStroke {
        id,
        text: path[0].0.to_string(),
        sliding,
        finished,
        points: path
            .iter()
            .map(|(letter, time)| {
                let key = geometry
                    .keys
                    .iter()
                    .find(|k| k.key.to_char() == Some(letter.to_ascii_lowercase()))
                    .unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: *time,
                }
            })
            .collect(),
    }
}

#[test]
fn two_sliding_contacts_redecode_the_whole_word_from_live_frames() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    let frames = vec![
        vec![stroke(1, &[('n', 100), ('i', 180)], true, false)],
        vec![
            stroke(1, &[('n', 100), ('i', 180)], true, true),
            stroke(2, &[('c', 260)], false, false),
        ],
        vec![stroke(2, &[('c', 260), ('e', 380)], true, false)],
        vec![stroke(2, &[('c', 260), ('e', 380)], true, true)],
        vec![stroke(3, &[('l', 440)], false, false)],
        vec![stroke(3, &[('l', 440), ('y', 540)], true, false)],
        vec![stroke(3, &[('l', 440), ('y', 540)], true, true)],
    ];
    let mut text = String::new();
    for strokes in frames {
        let update = engine.process(Action::Swipe { strokes });
        eprintln!("live {:?}", update.composition.text);
        assert!(
            !update
                .operations
                .iter()
                .any(|op| matches!(op, Operation::Commit { .. }))
        );
        text = update.composition.text;
    }
    assert_eq!(text, "nicely");
}

#[test]
fn two_finger_word_continues_across_a_brief_all_fingers_lifted_gap() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    engine.process(Action::Swipe {
        strokes: vec![
            stroke(1, &[('n', 100), ('i', 300)], true, true),
            stroke(2, &[('c', 350), ('e', 450)], true, true),
        ],
    });
    // A new contact first arrives as a down frame, then becomes a slide.
    engine.process(Action::Swipe {
        strokes: vec![stroke(3, &[('l', 500)], false, false)],
    });
    let completed = engine.process(Action::Swipe {
        strokes: vec![stroke(3, &[('l', 500), ('y', 650)], true, true)],
    });
    assert_eq!(
        completed.composition.text, "nicely",
        "{:?}",
        completed.candidates
    );
    assert!(
        !completed
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
    // A pause then a new swipe starts a separate word with ordinary spacing.
    let next = engine.process(Action::Swipe {
        strokes: vec![stroke(
            4,
            &[
                ('w', 1000),
                ('o', 1100),
                ('r', 1200),
                ('l', 1300),
                ('d', 1400),
            ],
            true,
            true,
        )],
    });
    assert_eq!(next.composition.text, "world");
    assert!(next.operations.contains(&Operation::Commit {
        text: "nicely".into()
    }));
    assert!(
        next.operations
            .contains(&Operation::Commit { text: " ".into() })
    );
}

#[test]
fn two_finger_order_tolerates_a_late_other_thumb_without_reversing_a_stroke() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for tap_time in [300, 420, 490] {
        engine.start(Session::default());
        let update = engine.process(Action::Swipe {
            strokes: vec![
                stroke(1, &[('f', 100), ('a', 200), ('e', 400)], true, true),
                stroke(2, &[('k', tap_time)], false, true),
            ],
        });
        assert_eq!(
            update.composition.text, "fake",
            "tap at {tap_time}: {:?}",
            update.candidates
        );
    }
}

#[test]
fn tutorial_words_mix_taps_slides_overlaps_and_repeated_letters() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.configure(ime_core::EngineSettings {
        auto_space_between_swipes: false,
        ..Default::default()
    });
    let cases = [
        (
            "fake",
            vec![
                stroke(1, &[('f', 100), ('a', 200), ('e', 400)], true, true),
                stroke(2, &[('k', 300)], false, true),
            ],
        ),
        (
            "people",
            vec![
                stroke(
                    1,
                    &[('p', 100), ('o', 300), ('p', 400), ('l', 500)],
                    true,
                    true,
                ),
                stroke(2, &[('e', 200)], false, true),
                stroke(3, &[('e', 600)], false, true),
            ],
        ),
        (
            "nicely",
            vec![
                stroke(1, &[('n', 100), ('i', 200)], true, true),
                stroke(2, &[('c', 300), ('e', 400)], true, true),
                stroke(3, &[('l', 500), ('y', 600)], true, true),
            ],
        ),
        (
            "amazing",
            vec![
                stroke(1, &[('a', 100)], false, true),
                stroke(2, &[('m', 200)], false, true),
                stroke(3, &[('a', 300), ('z', 400)], true, true),
                stroke(4, &[('i', 500), ('n', 600), ('g', 700)], true, true),
            ],
        ),
        (
            "son",
            vec![
                stroke(1, &[('s', 100)], false, true),
                stroke(2, &[('o', 200), ('n', 300)], true, true),
            ],
        ),
        (
            "soon",
            vec![
                stroke(1, &[('s', 100)], false, true),
                stroke(2, &[('o', 200)], false, true),
                stroke(3, &[('o', 300), ('n', 400)], true, true),
            ],
        ),
    ];
    for (word, strokes) in cases {
        engine.start(Session::default());
        let update = engine.process(Action::Swipe { strokes });
        assert_eq!(
            update.composition.text, word,
            "candidates: {:?}",
            update.candidates
        );
        assert!(
            !update
                .operations
                .iter()
                .any(|op| matches!(op, Operation::Commit { .. }))
        );
        let committed = engine.process(Action::Space);
        assert!(
            committed
                .operations
                .contains(&Operation::Commit { text: word.into() })
        );
        assert!(committed.composition.text.is_empty());
    }
}

#[test]
fn incremental_word_survives_finger_lifts_and_cancellation_restores_other_strokes() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    engine.process(Action::Swipe {
        strokes: vec![stroke(1, &[('p', 100)], false, false)],
    });
    let tapped = engine.process(Action::Swipe {
        strokes: vec![stroke(2, &[('e', 200)], false, true)],
    });
    assert_eq!(tapped.composition.text, "pe");
    engine.process(Action::Swipe {
        strokes: vec![stroke(
            1,
            &[('p', 100), ('o', 300), ('p', 400), ('l', 500)],
            true,
            true,
        )],
    });
    let word = engine.process(Action::Swipe {
        strokes: vec![stroke(3, &[('e', 600)], false, true)],
    });
    assert_eq!(word.composition.text, "people");
    engine.start(Session::default());
    engine.process(Action::Swipe {
        strokes: vec![
            stroke(1, &[('a', 100)], false, true),
            stroke(2, &[('m', 200)], false, false),
        ],
    });
    let cancelled = engine.process(Action::CancelSwipe { id: 2 });
    assert_eq!(cancelled.composition.text, "a");
    engine.selection_changed("elsewhere ", "");
    assert!(
        engine
            .process(Action::CancelSwipe { id: 1 })
            .composition
            .text
            .is_empty()
    );
}

#[test]
fn invalid_traces_and_direct_editors_do_not_insert_gesture_text() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    for kind in [
        EditorKind::Password,
        EditorKind::Number,
        EditorKind::Email,
        EditorKind::Url,
    ] {
        engine.start(Session {
            kind,
            ..Session::default()
        });
        let update = engine.process(Action::Swipe {
            strokes: vec![stroke(1, &[('a', 100), ('s', 200)], true, true)],
        });
        assert!(update.operations.is_empty());
        assert!(update.composition.text.is_empty());
    }
    engine.start(Session::default());
    let mut bad = stroke(1, &[('a', 100), ('s', 200)], true, true);
    bad.points[1].x = f32::NAN;
    assert!(
        engine
            .process(Action::Swipe { strokes: vec![bad] })
            .operations
            .is_empty()
    );
}

#[test]
fn candidates_can_be_selected_and_swipe_can_be_edited_normally() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    let update = engine.process(Action::Swipe {
        strokes: vec![
            stroke(1, &[('s', 100)], false, true),
            stroke(2, &[('o', 200), ('n', 300)], true, true),
        ],
    });
    let candidate = update.candidates.iter().find(|c| c.text == "son").unwrap();
    let selected = engine.process(Action::SelectCandidate {
        id: candidate.id.clone(),
    });
    assert!(selected.operations.contains(&Operation::Commit {
        text: "son ".into()
    }));
    engine.start(Session::default());
    engine.process(Action::Swipe {
        strokes: vec![
            stroke(1, &[('s', 100)], false, true),
            stroke(2, &[('o', 200), ('n', 300)], true, true),
        ],
    });
    assert_eq!(engine.process(Action::Delete).composition.text, "so");
    assert_eq!(engine.process(Action::text("me")).composition.text, "some");
}

#[test]
fn single_finger_words_and_scaled_geometry() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    let mut elapsed = std::time::Duration::ZERO;
    for word in [
        "hello", "world", "keyboard", "preserve", "software", "typing",
    ] {
        engine.start(Session::default());
        let path: Vec<_> = word
            .chars()
            .enumerate()
            .map(|(i, c)| (c, 100 + i as u64 * 100))
            .collect();
        let start = std::time::Instant::now();
        let update = engine.process(Action::Swipe {
            strokes: vec![stroke(1, &path, true, true)],
        });
        elapsed += start.elapsed();
        assert_eq!(
            update.composition.text, word,
            "{word}: {:?}",
            update.candidates
        );
    }
    eprintln!("Six complete swipe decodes: {elapsed:?}");
    let mut geometry = KeyboardGeometry::qwerty();
    for key in &mut geometry.keys {
        key.x = key.x * 41. + 8.;
        key.y = key.y * 59. + 12.;
        key.width *= 41.;
        key.height *= 59.;
    }
    engine.update_geometry(geometry);
    engine.start(Session::default());
    let mut trace = stroke(
        9,
        &[('w', 100), ('o', 200), ('r', 300), ('l', 400), ('d', 500)],
        true,
        true,
    );
    for p in &mut trace.points {
        p.x = p.x * 41. + 8.;
        p.y = p.y * 59. + 12.;
    }
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![trace]
            })
            .composition
            .text,
        "world"
    );
}

#[test]
fn learned_swipe_vocabulary_persists_locally_and_respects_privacy_and_reset() {
    use ime_core::EngineSettings;
    let directory = tempfile::tempdir().unwrap();
    let word = "zomufeka";
    let path: Vec<_> = word
        .chars()
        .enumerate()
        .map(|(i, c)| (c, 100 + i as u64 * 100))
        .collect();
    let gesture = || Action::Swipe {
        strokes: vec![stroke(1, &path, true, true)],
    };
    let locale = Session::default().locale;
    {
        let mut engine = LatinEngine::bundled(Some(directory.path().into())).unwrap();
        engine.start(Session::default());
        assert!(
            !engine
                .process(gesture())
                .candidates
                .iter()
                .any(|c| c.text == word)
        );
        engine.start(Session::default());
        engine.process(Action::text(word));
        engine.process(Action::Space);
        engine.flush().unwrap();
    }
    let mut engine = LatinEngine::bundled(Some(directory.path().into())).unwrap();
    engine.start(Session::default());
    let learned = engine.process(gesture());
    assert_eq!(learned.composition.text, word);
    let candidate = learned.candidates.iter().find(|c| c.text == word).unwrap();
    engine.process(Action::SelectCandidate {
        id: candidate.id.clone(),
    });
    let uses = engine
        .user_dictionary()
        .entries(&locale, true)
        .filter(|e| e.text == word)
        .map(|e| e.use_count)
        .sum::<u32>();
    assert_eq!(uses, 2);
    engine.start(Session {
        private_mode: true,
        ..Session::default()
    });
    assert!(
        !engine
            .process(gesture())
            .candidates
            .iter()
            .any(|c| c.text == word)
    );
    engine.start(Session {
        private_mode: true,
        ..Session::default()
    });
    engine.process(Action::text("secretnovelword"));
    engine.process(Action::Space);
    assert!(
        !engine
            .user_dictionary()
            .entries(&locale, true)
            .any(|e| e.text == "secretnovelword")
    );
    engine.configure(EngineSettings {
        personalized_suggestions: false,
        ..EngineSettings::default()
    });
    engine.start(Session::default());
    assert!(
        !engine
            .process(gesture())
            .candidates
            .iter()
            .any(|c| c.text == word)
    );
    engine.configure(EngineSettings::default());
    engine.user_dictionary().reset_word(&locale, word);
    engine.reset_swipe_learning(&locale, Some(word));
    engine.start(Session::default());
    assert!(
        !engine
            .process(gesture())
            .candidates
            .iter()
            .any(|c| c.text == word)
    );
}

#[test]
fn repeated_acceptance_changes_ambiguous_swipe_ranking() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    let gesture = || Action::Swipe {
        strokes: vec![
            stroke(1, &[('s', 100)], false, true),
            stroke(2, &[('o', 200), ('n', 300)], true, true),
        ],
    };
    engine.start(Session::default());
    assert_eq!(engine.process(gesture()).composition.text, "son");
    for _ in 0..16 {
        engine.start(Session::default());
        engine.process(Action::text("soon"));
        engine.process(Action::Space);
    }
    engine.start(Session::default());
    let result = engine.process(gesture());
    assert_eq!(result.composition.text, "soon", "{:?}", result.candidates);
    engine
        .user_dictionary()
        .clear_learning(&Session::default().locale);
    engine.start(Session::default());
    assert_eq!(engine.process(gesture()).composition.text, "son");
}

#[test]
fn offset_and_rounded_paths_recognize_common_words() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    let words = [
        "hello",
        "world",
        "keyboard",
        "people",
        "because",
        "something",
        "android",
        "phone",
        "really",
        "working",
        "thanks",
        "please",
        "message",
        "another",
        "tomorrow",
        "morning",
        "where",
        "there",
        "about",
        "would",
        "could",
        "should",
        "with",
        "this",
        "that",
        "from",
        "have",
        "your",
        "what",
        "when",
        "software",
        "preserve",
        "amazing",
        "nicely",
        "typing",
        "different",
        "important",
        "remember",
        "learning",
        "backspace",
    ];
    let mut correct = 0;
    for word in words {
        engine.start(Session {
            private_mode: true,
            ..Session::default()
        });
        let path: Vec<_> = word
            .chars()
            .enumerate()
            .map(|(i, c)| (c, 100 + i as u64 * 90))
            .collect();
        let original = stroke(1, &path, true, true);
        let mut points = vec![original.points[0]];
        // Cut corners and offset contact centers: thumbs do not hit key centers.
        for window in original.points.windows(3) {
            let a = window[0];
            let b = window[1];
            let c = window[2];
            points.push(SwipePoint {
                x: b.x * 0.8 + a.x * 0.2,
                y: b.y * 0.8 + a.y * 0.2,
                time: b.time - 18,
            });
            points.push(SwipePoint {
                x: b.x * 0.8 + c.x * 0.2,
                y: b.y * 0.8 + c.y * 0.2,
                time: b.time + 18,
            });
        }
        points.push(*original.points.last().unwrap());
        for (i, p) in points.iter_mut().enumerate() {
            p.x += 0.22 + (i as f32 * 1.3).sin() * 0.04;
            p.y += 0.18;
        }
        let result = engine.process(Action::Swipe {
            strokes: vec![SwipeStroke { points, ..original }],
        });
        if result.composition.text == word {
            correct += 1;
        } else {
            eprintln!(
                "{word} -> {} ({:?})",
                result.composition.text,
                result
                    .candidates
                    .iter()
                    .map(|c| &c.text)
                    .collect::<Vec<_>>()
            );
        }
    }
    eprintln!("Rounded/offset path top-1: {correct}/{}", words.len());
    assert!(
        correct >= 36,
        "Only {correct}/{} words recognized",
        words.len()
    );
}

#[test]
fn separate_swipes_insert_one_space_and_taps_can_finish_the_current_word() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    let hello = stroke(
        1,
        &[('h', 100), ('e', 200), ('l', 300), ('l', 400), ('o', 500)],
        true,
        true,
    );
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![hello]
            })
            .composition
            .text,
        "hello"
    );
    let world = stroke(
        2,
        &[('w', 600), ('o', 700), ('r', 800), ('l', 900), ('d', 1000)],
        true,
        true,
    );
    engine.process(Action::Swipe {
        strokes: vec![stroke(2, &[('w', 600)], false, false)],
    });
    let update = engine.process(Action::Swipe {
        strokes: vec![world],
    });
    assert_eq!(update.composition.text, "world");
    assert!(update.operations.contains(&Operation::Commit {
        text: "hello".into()
    }));
    assert!(
        update
            .operations
            .contains(&Operation::Commit { text: " ".into() })
    );
    let updated = engine.process(Action::Swipe {
        strokes: vec![stroke(3, &[('s', 1100)], false, true)],
    });
    assert_eq!(updated.composition.text, "worlds");
    assert!(
        !updated
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { .. }))
    );
}

#[test]
fn backspace_and_cursor_edits_retire_old_frames_and_keep_literal_prefixes() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session::default());
    let hello = stroke(
        1,
        &[('h', 100), ('e', 200), ('l', 300), ('l', 400), ('o', 500)],
        true,
        true,
    );
    engine.process(Action::Swipe {
        strokes: vec![hello.clone()],
    });
    assert_eq!(engine.process(Action::Delete).composition.text, "hell");
    assert_eq!(engine.process(Action::Delete).composition.text, "hel");
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![hello.clone()]
            })
            .composition
            .text,
        "hel"
    );
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![stroke(2, &[('p', 600)], false, true)]
            })
            .composition
            .text,
        "help"
    );
    engine.selection_changed("hel", "o");
    assert!(
        engine
            .process(Action::Swipe {
                strokes: vec![hello]
            })
            .operations
            .is_empty()
    );
    assert_eq!(
        engine
            .process(Action::Swipe {
                strokes: vec![stroke(3, &[('l', 700)], false, true)]
            })
            .composition
            .text,
        "hello"
    );
    engine.start(Session::default());
    engine.process(Action::text("xyz"));
    let update = engine.process(Action::Swipe {
        strokes: vec![stroke(
            4,
            &[
                ('w', 800),
                ('o', 900),
                ('r', 1000),
                ('l', 1100),
                ('d', 1200),
            ],
            true,
            true,
        )],
    });
    assert_eq!(update.composition.text, "xyz");
}

#[test]
fn corrected_trajectory_is_learned_separately_from_word_frequency() {
    let directory = tempfile::tempdir().unwrap();
    let gesture = || Action::Swipe {
        strokes: vec![stroke(
            1,
            &[('h', 100), ('e', 200), ('l', 300), ('p', 400)],
            true,
            true,
        )],
    };
    let locale = Session::default().locale;
    {
        let mut engine = LatinEngine::bundled(Some(directory.path().into())).unwrap();
        engine.start(Session::default());
        assert_eq!(engine.process(gesture()).composition.text, "help");
        for _ in 0..4 {
            engine.process(Action::Delete);
        }
        // Deliberately use a different initial: a vocabulary boost alone cannot
        // make an h-starting shape match world in the geometric dictionary search.
        engine.process(Action::text("world"));
        engine.process(Action::Space);
        engine.flush().unwrap();
    }
    assert!(directory.path().join("swipe-trajectories.msgpack").exists());
    let mut engine = LatinEngine::bundled(Some(directory.path().into())).unwrap();
    engine.start(Session::default());
    assert_eq!(engine.process(gesture()).composition.text, "world");
    engine.start(Session {
        private_mode: true,
        ..Session::default()
    });
    assert_eq!(engine.process(gesture()).composition.text, "help");
    engine.reset_swipe_learning(&locale, None);
    engine.start(Session::default());
    assert_eq!(engine.process(gesture()).composition.text, "help");
}
