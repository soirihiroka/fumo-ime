use ime_engine::types::{Action, JapaneseMode, Language, Operation, Session, Update};
use ime_engine::{EngineSettings, ImeEngine, Request, Response};

fn update(engine: &mut ImeEngine, request: Request) -> Update {
    match engine.request(request).unwrap() {
        Response::Update(update) => update,
        other => panic!("{other:?}"),
    }
}
fn start(engine: &mut ImeEngine, language: Language, locale: &str) {
    update(
        engine,
        Request::Start {
            language,
            session: Session {
                locale: locale.parse().unwrap(),
                private_mode: true,
                ..Default::default()
            },
        },
    );
}
#[test]
fn native_japanese_space_request_converts_cycles_and_preserves_explicit_separator() {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                auto_correction: false,
                ..Default::default()
            },
        })
        .unwrap();
    start(&mut engine, Language::Japanese, "ja-JP");
    let space = update(&mut engine, Request::JapaneseSpace);
    assert!(
        space
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text==" "))
    );
    update(
        &mut engine,
        Request::Input {
            action: Action::text("にほん"),
        },
    );
    let converted = update(&mut engine, Request::JapaneseSpace);
    assert_eq!(converted.composition.text, "日本");
    let cycled = update(&mut engine, Request::JapaneseSpace);
    assert!(!cycled.composition.text.is_empty());
    assert_ne!(cycled.composition.text, converted.composition.text);
    let explicit = update(
        &mut engine,
        Request::Input {
            action: Action::Space,
        },
    );
    assert!(explicit.composition.text.is_empty());
    assert!(
        explicit
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text==" "))
    );
    start(&mut engine, Language::Japanese, "ja-JP");
    update(
        &mut engine,
        Request::Input {
            action: Action::SetJapaneseMode {
                mode: JapaneseMode::Latin,
            },
        },
    );
    update(
        &mut engine,
        Request::Input {
            action: Action::text("abc"),
        },
    );
    let direct = update(&mut engine, Request::JapaneseSpace);
    assert!(direct.composition.text.is_empty());
    assert!(
        direct
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text==" "))
    );
    start(&mut engine, Language::Latin, "en-US");
    update(
        &mut engine,
        Request::Input {
            action: Action::text("hello"),
        },
    );
    let fallback = update(&mut engine, Request::JapaneseSpace);
    assert!(
        fallback
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text=="hello"))
    );
    assert!(
        fallback
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text==" "))
    );
}
