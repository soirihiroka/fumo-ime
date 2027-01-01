use ime_core::{Action, Language, Operation, Session};
use ime_emoji::Category;
use ime_engine::{ImeEngine, Request, Response};

#[test]
fn emoji_commits_full_sequences_after_composition_in_every_language() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, reading) in [
        (Language::Latin, "en-US", "hello"),
        (Language::Japanese, "ja-JP", "nihon"),
        (Language::Chinese, "zh-CN", "nihao"),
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
        engine
            .request(Request::Input {
                action: Action::text(reading),
            })
            .unwrap();
        let Response::Update(update) = engine
            .request(Request::InsertEmoji {
                text: "👩🏽‍💻".into()
            })
            .unwrap()
        else {
            panic!("update expected")
        };
        assert!(update.composition.text.is_empty());
        assert!(
            matches!(update.operations.last(), Some(Operation::Commit { text }) if text == "👩🏽‍💻")
        );
        assert!(
            update.operations.iter().any(
                |op| matches!(op, Operation::Commit { text } if !text.is_empty() && text != "👩🏽‍💻")
            ),
            "{language:?}"
        );
    }
    assert!(
        engine
            .request(Request::InsertEmoji {
                text: "plain text".into()
            })
            .is_err()
    );
}

#[test]
fn private_session_cannot_see_or_update_emoji_recents() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Start {
            language: Language::Latin,
            session: Session::default(),
        })
        .unwrap();
    engine
        .request(Request::InsertEmoji {
            text: "🚀".into()
        })
        .unwrap();
    engine
        .request(Request::Start {
            language: Language::Japanese,
            session: Session {
                private_mode: true,
                ..Session::default()
            },
        })
        .unwrap();
    engine
        .request(Request::InsertEmoji {
            text: "😎".into()
        })
        .unwrap();
    let Response::Emoji(items) = engine
        .request(Request::Emoji {
            category: Category::Recent,
            query: String::new(),
        })
        .unwrap()
    else {
        panic!("emoji expected")
    };
    assert!(items.is_empty());
    engine
        .request(Request::Start {
            language: Language::Latin,
            session: Session::default(),
        })
        .unwrap();
    let Response::Emoji(items) = engine
        .request(Request::Emoji {
            category: Category::Recent,
            query: String::new(),
        })
        .unwrap()
    else {
        panic!("emoji expected")
    };
    assert_eq!(
        items
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        ["🚀"]
    );
}

#[test]
fn backspace_removes_one_picker_grapheme_without_rewriting_earlier_text() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Start {
            language: Language::Latin,
            session: Session {
                surrounding_before: "keep ".into(),
                ..Session::default()
            },
        })
        .unwrap();
    let items = ["👍🏽", "👩🏽‍💻", "🇨🇦", "❤️", "1️⃣", "👨‍👩‍👧‍👦"];
    for emoji in items {
        engine
            .request(Request::InsertEmoji { text: emoji.into() })
            .unwrap();
    }
    for emoji in items.into_iter().rev() {
        let Response::Update(update) = engine
            .request(Request::Input {
                action: Action::Delete,
            })
            .unwrap()
        else {
            panic!("expected an editor update")
        };
        assert!(
            update.composition.text.is_empty(),
            "{emoji}: {:?}",
            update.composition
        );
        assert_eq!(
            update.operations,
            [Operation::DeleteSurrounding {
                before: emoji.chars().count(),
                after: 0
            }],
            "{emoji}"
        );
    }
}

#[test]
fn kaomoji_commit_exactly_after_preedit_without_entering_emoji_history() {
    let mut engine = ImeEngine::new(None).unwrap();
    for (language, locale, reading) in [
        (Language::Latin, "en-US", "testing"),
        (Language::Japanese, "ja-JP", "nihon"),
        (Language::Chinese, "zh-CN", "nihao"),
    ] {
        engine
            .request(Request::Start {
                language,
                session: Session {
                    locale: locale.parse().unwrap(),
                    ..Default::default()
                },
            })
            .unwrap();
        engine
            .request(Request::Input {
                action: Action::text(reading),
            })
            .unwrap();
        assert!(
            engine
                .request(Request::InsertKaomoji {
                    text: "invalid".into()
                })
                .is_err()
        );
        for (i, face) in [r"¯\_(ツ)_/¯", ":-)", "(╯°□°）╯︵ ┻━┻"]
            .into_iter()
            .enumerate()
        {
            let Response::Update(update) = engine
                .request(Request::InsertKaomoji { text: face.into() })
                .unwrap()
            else {
                panic!()
            };
            assert!(update.composition.text.is_empty());
            assert!(matches!(update.operations.last(),Some(Operation::Commit{text}) if text==face));
            let commits: Vec<_> = update
                .operations
                .iter()
                .filter_map(|op| match op {
                    Operation::Commit { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(commits.iter().filter(|text| **text == face).count(), 1);
            if i == 0 {
                assert!(commits.len() >= 2);
            }
        }
        let Response::Emoji(items) = engine
            .request(Request::Emoji {
                category: Category::Recent,
                query: String::new(),
            })
            .unwrap()
        else {
            panic!()
        };
        assert!(items.is_empty());
    }
}
