use ime_core::{Action, Language, Operation, Session};
use ime_engine::{ImeEngine, Request, Response};
fn session(generation: i64) -> Session {
    Session {
        generation,
        locale: "ko-KR".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    }
}
#[test]
fn korean_is_a_real_language_route_and_native_jamo_operations_do_not_fall_back_to_latin() {
    let mut e = ImeEngine::new(None).unwrap();
    e.request(Request::InputScheme {
        language: Language::Korean,
        scheme: "dubeolsik".into(),
    })
    .unwrap();
    e.request(Request::Start {
        language: Language::Korean,
        session: session(42),
    })
    .unwrap();
    let mut update = Default::default();
    for c in "ㅎㅏㄴㄱㅡㄹ".chars() {
        let Response::Update(u) = e
            .request(Request::Input {
                action: Action::text(c.to_string()),
            })
            .unwrap()
        else {
            panic!()
        };
        update = u;
    }
    assert_eq!(update.generation, 42);
    assert_eq!(update.composition.text, "한글");
    assert_eq!(update.composition.reading, "ㅎㅏㄴㄱㅡㄹ");
    assert!(!update.candidates.is_empty());
    let Response::Update(switched) = e
        .request(Request::SwitchLanguage {
            language: Language::Latin,
            session: Session {
                generation: 43,
                ..Default::default()
            },
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(switched.operations.contains(&Operation::Commit {
        text: "한글".into()
    }));
    assert!(switched.composition.text.is_empty());
}
#[test]
fn korean_scheme_validation_rejects_unsupported_layouts_instead_of_silently_using_another_decoder()
{
    let mut e = ImeEngine::new(None).unwrap();
    assert!(
        e.request(Request::InputScheme {
            language: Language::Korean,
            scheme: "q9".into()
        })
        .is_err()
    );
    let Response::CjkWords(words) = e
        .request(Request::CjkWords {
            language: Language::Korean,
            locale: "ko-KR".parse().unwrap(),
        })
        .unwrap()
    else {
        panic!()
    };
    assert!(words.is_empty());
}
#[test]
fn android_ascii_editor_scheme_alias_starts_without_recovery_and_commits_literal_keys() {
    for kind in [
        ime_core::EditorKind::Password,
        ime_core::EditorKind::Url,
        ime_core::EditorKind::Email,
    ] {
        let mut e = ImeEngine::new(None).unwrap();
        e.request(Request::InputScheme {
            language: Language::Korean,
            scheme: "qwerty".into(),
        })
        .unwrap();
        e.request(Request::Start {
            language: Language::Korean,
            session: Session {
                kind,
                ..session(50)
            },
        })
        .unwrap();
        let Response::Update(update) = e
            .request(Request::Input {
                action: Action::text("q"),
            })
            .unwrap()
        else {
            panic!()
        };
        if matches!(
            kind,
            ime_core::EditorKind::Email | ime_core::EditorKind::Url
        ) {
            assert_eq!(update.composition.text, "q");
        } else {
            assert!(update.composition.text.is_empty());
            assert!(
                update
                    .operations
                    .contains(&Operation::Commit { text: "q".into() })
            );
        }
    }
}
