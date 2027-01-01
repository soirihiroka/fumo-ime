use ime_engine::types::{Action, Language, Operation, Session, SwipePoint, SwipeStroke, Update};
use ime_engine::{ImeEngine, Request, Response};
fn input(engine: &mut ImeEngine, action: Action) -> Update {
    match engine.request(Request::Input { action }).unwrap() {
        Response::Update(u) => u,
        _ => panic!(),
    }
}
fn trace(id: u64, word: &str, start: u64) -> SwipeStroke {
    let geometry = ime_engine::latin::KeyboardGeometry::qwerty();
    SwipeStroke {
        id,
        text: word.chars().next().unwrap().to_string(),
        sliding: word.len() > 1,
        finished: true,
        points: word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let k = geometry
                    .keys
                    .iter()
                    .find(|k| k.key.to_char() == Some(c))
                    .unwrap();
                SwipePoint {
                    x: k.x + k.width / 2.,
                    y: k.y + k.height / 2.,
                    time: start + i as u64 * 90,
                }
            })
            .collect(),
    }
}
#[test]
fn chinese_and_japanese_swipes_use_phonetic_vocabulary_and_convert_candidates() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, cases) in [
        (
            Language::Chinese,
            "zh-CN",
            vec![
                ("nihao", "你好"),
                ("zhongguo", "中国"),
                ("xiexie", "谢谢"),
                ("beijing", "北京"),
            ],
        ),
        (
            Language::Japanese,
            "ja-JP",
            vec![
                ("nihon", "日本"),
                ("kanji", "漢字"),
                ("arigatou", "ありがとう"),
                ("toukyou", "東京"),
            ],
        ),
    ] {
        for (word, expected) in cases {
            engine
                .request(Request::Start {
                    language,
                    session: Session {
                        locale: locale.parse().unwrap(),
                        ..Session::default()
                    },
                })
                .unwrap();
            let update = input(
                &mut engine,
                Action::Swipe {
                    strokes: vec![trace(1, word, 100)],
                },
            );
            let candidate = update
                .candidates
                .iter()
                .find(|c| c.text == expected)
                .unwrap_or_else(|| {
                    panic!(
                        "{word}: {} {:?}",
                        update.composition.text, update.candidates
                    )
                });
            let selected = input(
                &mut engine,
                Action::SelectCandidate {
                    id: candidate.id.clone(),
                },
            );
            assert!(selected.operations.contains(&Operation::Commit {
                text: expected.into()
            }));
        }
    }
}
#[test]
fn cjk_separate_swipes_commit_conversion_without_adding_ascii_spaces() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, first, second, expected) in [
        (Language::Chinese, "zh-CN", "nihao", "zhongguo", "你好"),
        (Language::Japanese, "ja-JP", "nihon", "kanji", "日本"),
    ] {
        engine
            .request(Request::Start {
                language,
                session: Session {
                    locale: locale.parse().unwrap(),
                    ..Session::default()
                },
            })
            .unwrap();
        input(
            &mut engine,
            Action::Swipe {
                strokes: vec![trace(1, first, 100)],
            },
        );
        let next = input(
            &mut engine,
            Action::Swipe {
                strokes: vec![trace(2, second, 1500)],
            },
        );
        assert!(
            next.operations.contains(&Operation::Commit {
                text: expected.into()
            }),
            "{:?}",
            next.operations
        );
        assert!(
            !next
                .operations
                .contains(&Operation::Commit { text: " ".into() })
        );
    }
}

#[test]
fn japanese_taps_keep_incremental_romaji_and_backspace_semantics() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Start {
            language: Language::Japanese,
            session: Session {
                locale: "ja-JP".parse().unwrap(),
                ..Session::default()
            },
        })
        .unwrap();
    let mut update = None;
    for (i, c) in "nihon".chars().enumerate() {
        update = Some(input(
            &mut engine,
            Action::Swipe {
                strokes: vec![trace(i as u64 + 1, &c.to_string(), 100 + i as u64 * 90)],
            },
        ));
    }
    let update = update.unwrap();
    assert_eq!(update.composition.text, "にほn");
    assert!(update.candidates.iter().any(|c| c.text == "日本"));
    assert_eq!(input(&mut engine, Action::Delete).composition.text, "にほ");
    let restored = input(
        &mut engine,
        Action::Swipe {
            strokes: vec![trace(6, "n", 700)],
        },
    );
    assert_eq!(restored.composition.text, "にほn");
    assert!(restored.candidates.iter().any(|c| c.text == "日本"));
    let continued = input(
        &mut engine,
        Action::Swipe {
            strokes: vec![trace(7, "a", 800)],
        },
    );
    assert_eq!(continued.composition.text, "にほな");
}
