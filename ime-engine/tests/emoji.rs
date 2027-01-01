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
