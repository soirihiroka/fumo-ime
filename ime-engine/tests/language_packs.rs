//! Runs the actual Android byte-provider branch in an isolated host process.
//! No network/model-output changes, Android, or user storage are involved.
use ime_core::{
    Action, EditorKind, EngineSettings, Language, Operation, Session, SwipePoint, SwipeStroke,
};
use ime_engine::{ImeEngine, Request, Response};
use ime_key::Key;
use ime_latin::{KeyGeometry, KeyboardGeometry};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn update(engine: &mut ImeEngine, request: Request) -> ime_core::Update {
    match engine.request(request).unwrap() {
        Response::Update(update) => update,
        _ => panic!("expected update"),
    }
}
fn start(
    engine: &mut ImeEngine,
    language: Language,
    locale: &str,
    kind: EditorKind,
) -> ime_core::Update {
    update(
        engine,
        Request::Start {
            language,
            session: Session {
                locale: locale.parse().unwrap(),
                kind,
                ..Session::default()
            },
        },
    )
}
fn text(engine: &mut ImeEngine, text: &str) -> ime_core::Update {
    update(
        engine,
        Request::Input {
            action: Action::Text {
                text: text.into(),
                x: -1,
                y: -1,
            },
        },
    )
}
fn native_tap(id: u64, text: &str, time: u64, finished: bool) -> SwipeStroke {
    SwipeStroke {
        id,
        text: text.into(),
        sliding: false,
        finished,
        points: vec![
            SwipePoint {
                x: 12.0,
                y: 34.0,
                time,
            },
            SwipePoint {
                x: 12.0,
                y: 34.0,
                time: time + 1,
            },
        ],
    }
}
fn native_type(engine: &mut ImeEngine, text: &str) -> ime_core::Update {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1000);
    let mut latest = None;
    for character in text.chars() {
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        latest = Some(update(
            engine,
            Request::Input {
                action: Action::Swipe {
                    strokes: vec![native_tap(id, &character.to_string(), id * 10, true)],
                },
            },
        ));
    }
    latest.unwrap()
}
fn pack(id: &str) -> serde_json::Value {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../data/language-packs/catalog.json")).unwrap();
    catalog["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pack| pack["id"] == id)
        .unwrap()
        .clone()
}
fn install(root: &Path, id: &str, publish_receipt: bool) {
    let pack = pack(id);
    for asset in pack["files"].as_array().unwrap() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data")
            .join(asset["path"].as_str().unwrap());
        let temporary = root.join("objects/.partial");
        fs::copy(&source, &temporary).unwrap();
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o400)).unwrap();
        fs::rename(
            &temporary,
            root.join("objects").join(asset["sha256"].as_str().unwrap()),
        )
        .unwrap();
    }
    if publish_receipt {
        fs::write(
            root.join("packs").join(format!("{id}.ready")),
            format!("{}\n", pack["revision"].as_str().unwrap()),
        )
        .unwrap();
    }
}

#[test]
fn missing_then_installed_selected_pack_preserves_basic_input_and_activates_real_models() {
    if std::env::var_os("FUMO_PACK_TEST_CHILD").is_none() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("objects")).unwrap();
        fs::create_dir(root.path().join("packs")).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .arg("--exact").arg("missing_then_installed_selected_pack_preserves_basic_input_and_activates_real_models")
            .arg("--nocapture").env("FUMO_PACK_TEST_CHILD", "1").env("FUMO_LANGUAGE_DATA", root.path())
            .status().unwrap();
        assert!(result.success());
        return;
    }
    let root = std::path::PathBuf::from(std::env::var_os("FUMO_LANGUAGE_DATA").unwrap());
    let mut engine = ImeEngine::new(None).unwrap();
    assert!(!engine.data_ready());
    engine
        .request(Request::Configure {
            settings: EngineSettings {
                adaptive_keys: false,
                ..EngineSettings::default()
            },
        })
        .unwrap();
    engine
        .request(Request::Geometry {
            geometry: KeyboardGeometry {
                keys: vec![KeyGeometry {
                    key: Key::from_char('d'),
                    x: 50.0,
                    y: 50.0,
                    width: 100.0,
                    height: 100.0,
                }],
            },
        })
        .unwrap();
    engine
        .request(Request::InputScheme {
            language: Language::Chinese,
            scheme: "zhuyin".into(),
        })
        .unwrap();
    start(&mut engine, Language::Latin, "en-US", EditorKind::Text);
    assert!(!engine.data_ready());
    let typed = native_type(&mut engine, "臺灣a");
    assert_eq!(typed.composition.text, "臺灣a");
    assert!(typed.next_keys.is_empty());
    let deleted = update(
        &mut engine,
        Request::Input {
            action: Action::Delete,
        },
    );
    assert_eq!(deleted.composition.text, "臺灣");
    let space = update(
        &mut engine,
        Request::Input {
            action: Action::Space,
        },
    );
    assert!(
        space
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { text } if text == "臺灣"))
    );
    assert!(space.next_keys.is_empty());
    start(&mut engine, Language::Latin, "es-ES", EditorKind::Text);
    let spanish = native_type(&mut engine, "mañana");
    assert_eq!(spanish.composition.text, "mañana");
    assert!(spanish.next_keys.is_empty());
    // A caret change cancels the whole pending frame. Neither a delayed
    // lift nor the tap queued behind it belongs at the new insertion point.
    start(&mut engine, Language::Latin, "en-US", EditorKind::Text);
    update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![native_tap(1, "a", 1, false), native_tap(2, "b", 2, true)],
            },
        },
    );
    update(
        &mut engine,
        Request::SelectionChanged {
            before: "new ".into(),
            after: String::new(),
        },
    );
    let late = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![native_tap(1, "a", 1, true), native_tap(2, "b", 2, true)],
            },
        },
    );
    assert!(late.operations.is_empty());
    assert!(late.composition.text.is_empty());

    // Native frames carry still-held contacts with the lifted tap. Preserve
    // original down order, then run space/delete through the ordinary composer.
    start(&mut engine, Language::Latin, "en-US", EditorKind::Text);
    let held = native_tap(10, "a", 10, false);
    let finished = native_tap(11, "b", 20, true);
    let waiting = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![held, finished.clone()],
            },
        },
    );
    assert!(waiting.composition.text.is_empty());
    let rolling = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![native_tap(10, "a", 10, true)],
            },
        },
    );
    assert_eq!(rolling.composition.text, "ab");
    let duplicate = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe {
                strokes: vec![finished],
            },
        },
    );
    assert_eq!(duplicate.composition.text, "ab");
    let deleted = update(
        &mut engine,
        Request::Input {
            action: Action::Delete,
        },
    );
    assert_eq!(deleted.composition.text, "a");
    let spaced = update(
        &mut engine,
        Request::Input {
            action: Action::Space,
        },
    );
    assert!(
        spaced
            .operations
            .iter()
            .any(|operation| matches!(operation,Operation::Commit{text} if text=="a"))
    );
    assert!(
        spaced
            .operations
            .iter()
            .any(|operation| matches!(operation,Operation::Commit{text} if text==" "))
    );
    start(&mut engine, Language::Chinese, "zh-TW", EditorKind::Text);
    let reading = text(&mut engine, "ㄊㄞˊㄨㄢ");
    assert_eq!(reading.composition.text, "ㄊㄞˊㄨㄢ");
    assert!(reading.candidates.is_empty() && reading.next_keys.is_empty());
    let converted = update(
        &mut engine,
        Request::Input {
            action: Action::Convert,
        },
    );
    assert!(
        converted.operations.iter().any(
            |operation| matches!(operation, Operation::Commit { text } if text == "ㄊㄞˊㄨㄢ")
        )
    );
    start(&mut engine, Language::Japanese, "ja-JP", EditorKind::Text);
    let romaji = native_type(&mut engine, "nihon");
    assert_eq!(romaji.composition.text, "にほn"); // Standard trailing-n ambiguity.
    let kana_reading = update(&mut engine, Request::JapaneseSpace);
    assert_eq!(kana_reading.composition.text, "にほん");
    let built_in_faces = ime_emoji::expression_suggestions("にほん", 16);
    assert!(
        kana_reading
            .candidates
            .iter()
            .all(|candidate| built_in_faces.contains(&candidate.text))
    );
    assert!(
        !kana_reading
            .candidates
            .iter()
            .any(|candidate| candidate.text == "日本")
    );
    assert!(kana_reading.next_keys.is_empty());
    let confirmed = update(
        &mut engine,
        Request::Input {
            action: Action::Enter,
        },
    );
    assert!(
        confirmed
            .operations
            .iter()
            .any(|operation| matches!(operation, Operation::Commit { text } if text == "にほん"))
    );
    match engine
        .request(Request::CjkWords {
            language: Language::Japanese,
            locale: "ja-JP".parse().unwrap(),
        })
        .unwrap()
    {
        Response::CjkWords(words) => assert!(words.is_empty()), // No automatic learning before data readiness.
        response => panic!("unexpected response: {response:?}"),
    }
    let kana = update(
        &mut engine,
        Request::Input {
            action: Action::KanaKey { kana: "あ".into() },
        },
    );
    assert_eq!(kana.composition.text, "あ");
    let swipe = update(
        &mut engine,
        Request::Input {
            action: Action::Swipe { strokes: vec![] },
        },
    );
    assert_eq!(swipe.composition.text, "あ");
    assert!(swipe.next_keys.is_empty());
    start(&mut engine, Language::Korean, "ko-KR", EditorKind::Text);
    let hangul = native_type(&mut engine, "gksrnr");
    assert_eq!(hangul.composition.text, "한국");
    let built_in_faces = ime_emoji::expression_suggestions("한국", 16);
    assert!(
        hangul
            .candidates
            .iter()
            .all(|candidate| built_in_faces.contains(&candidate.text))
    );
    assert!(hangul.next_keys.is_empty());
    let committed = update(
        &mut engine,
        Request::Input {
            action: Action::Space,
        },
    );
    assert!(
        committed
            .operations
            .iter()
            .any(|operation| matches!(operation, Operation::Commit { text } if text == "한국"))
    );
    match engine
        .request(Request::CjkWords {
            language: Language::Korean,
            locale: "ko-KR".parse().unwrap(),
        })
        .unwrap()
    {
        Response::CjkWords(words) => assert!(words.is_empty()),
        response => panic!("unexpected response: {response:?}"),
    }
    assert_eq!(fs::read_dir(root.join("objects")).unwrap().count(), 0);

    install(&root, "ja", false); // Complete objects without receipt are still unavailable.
    start(&mut engine, Language::Japanese, "ja-JP", EditorKind::Text);
    assert!(!engine.data_ready());
    fs::write(root.join("packs/ja.ready"), "wrong-revision\n").unwrap();
    start(&mut engine, Language::Japanese, "ja-JP", EditorKind::Text);
    assert!(!engine.data_ready());
    fs::write(
        root.join("packs/ja.ready"),
        format!("{}\n", pack("ja")["revision"].as_str().unwrap()),
    )
    .unwrap();
    start(&mut engine, Language::Japanese, "ja-JP", EditorKind::Email);
    assert!(!engine.data_ready()); // A ready Japanese pack must not implicitly demand/map English.
    let email = text(&mut engine, "address");
    assert_eq!(email.composition.text, "address");
    start(&mut engine, Language::Japanese, "ja-JP", EditorKind::Text);
    assert!(engine.data_ready());
    let japanese = text(&mut engine, "nihon");
    assert!(
        japanese
            .candidates
            .iter()
            .any(|candidate| candidate.text == "日本")
    );
    assert!(!root.join("packs/en.ready").exists());

    start(&mut engine, Language::Latin, "en-US", EditorKind::Text);
    let pending = text(&mut engine, "preserved");
    assert_eq!(pending.composition.text, "preserved");
    install(&root, "en", true);
    let switched = update(
        &mut engine,
        Request::SwitchLanguage {
            language: Language::Latin,
            session: Session {
                locale: "en-US".parse().unwrap(),
                ..Session::default()
            },
        },
    );
    assert!(engine.data_ready());
    assert!(
        switched
            .operations
            .iter()
            .any(|op| matches!(op, Operation::Commit { text } if text == "preserved"))
    );
    let english = native_type(&mut engine, "keyboar");
    assert!(
        english
            .candidates
            .iter()
            .any(|candidate| candidate.text.eq_ignore_ascii_case("keyboard"))
    );
    assert!(english.next_keys.is_empty()); // Disabled adaptive setting survives suspend/download/Start.
    let enabled = update(
        &mut engine,
        Request::Configure {
            settings: EngineSettings::default(),
        },
    );
    assert!(!enabled.next_keys.is_empty());
    assert!(
        enabled
            .next_keys
            .iter()
            .all(|probability| probability.key == Key::from_char('d'))
    );
    assert!(
        (enabled
            .next_keys
            .iter()
            .map(|probability| probability.probability)
            .sum::<f32>()
            - 1.0)
            .abs()
            < 1e-6
    );
    assert_eq!(fs::read_dir(root.join("packs")).unwrap().count(), 2); // Only selected ja/en installed.

    install(&root, "zh", true);
    engine
        .request(Request::InputScheme {
            language: Language::Chinese,
            scheme: "zhuyin".into(),
        })
        .unwrap();
    start(&mut engine, Language::Chinese, "zh-TW", EditorKind::Text);
    assert!(engine.data_ready());
    let traditional = text(&mut engine, "ㄊㄞˊㄨㄢ");
    assert!(
        traditional
            .candidates
            .iter()
            .any(|candidate| matches!(candidate.text.as_str(), "臺灣" | "台灣"))
    );
    assert!(
        !traditional
            .candidates
            .iter()
            .any(|candidate| candidate.text == "台湾")
    );
    install(&root, "ko", true);
    start(&mut engine, Language::Korean, "ko-KR", EditorKind::Text);
    assert!(engine.data_ready());
    let korean = text(&mut engine, "gksrnr");
    assert_eq!(korean.composition.text, "한국");
    assert!(!korean.candidates.is_empty());
    assert_eq!(fs::read_dir(root.join("packs")).unwrap().count(), 4);
    install(&root, "es", true);
    start(&mut engine, Language::Latin, "es-ES", EditorKind::Text);
    assert!(engine.data_ready());
    let spanish = native_type(&mut engine, "mañana");
    assert_eq!(spanish.composition.text, "mañana");
    assert_eq!(fs::read_dir(root.join("packs")).unwrap().count(), 5);
}
