use ime_core::{Action, EditorKind, JapaneseMode, Operation, Session};
use ime_japanese::{JapaneseEngine, convert_godan, convert_romaji, to_hiragana};
use ime_session::Engine;
fn engine(scheme: &str) -> JapaneseEngine {
    let mut engine = JapaneseEngine::memory();
    assert!(engine.set_input_scheme(scheme));
    engine.start(Session::default());
    engine
}
fn committed(update: &ime_core::Update) -> String {
    update
        .operations
        .iter()
        .filter_map(|op| {
            if let Operation::Commit { text } = op {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn direct_kana_combines_jis_dakuten_handakuten_and_halfwidth_sequences() {
    let mut engine = engine("kanajis");
    engine.process(Action::text("は"));
    assert_eq!(engine.process(Action::text("゛")).composition.text, "ば");
    engine.process(Action::text("は"));
    assert_eq!(engine.process(Action::text("゜")).composition.text, "ばぱ");
    assert_eq!(engine.process(Action::text("ｳﾞ")).composition.text, "ばぱゔ");
    assert_eq!(
        engine.process(Action::text("カ\u{3099}")).composition.text,
        "ばぱゔが"
    );
    assert_eq!(to_hiragana("ｶﾞﾊﾟヴ"), "がぱゔ");
    assert_eq!(to_hiragana("Ａ１、。"), "Ａ１、。");
    assert_eq!(engine.process(Action::Delete).composition.text, "ばぱゔ");
}
#[test]
fn repeated_kana_cycles_and_confirm_allows_two_identical_kana() {
    let mut engine = engine("kana12");
    assert_eq!(
        engine
            .process(Action::KanaKey { kana: "あ".into() })
            .composition
            .text,
        "あ"
    );
    assert_eq!(
        engine
            .process(Action::KanaKey { kana: "あ".into() })
            .composition
            .text,
        "い"
    );
    assert_eq!(engine.process(Action::ReverseCycle).composition.text, "あ");
    engine.process(Action::MoveCursor { delta: 1 });
    assert_eq!(
        engine
            .process(Action::KanaKey { kana: "あ".into() })
            .composition
            .text,
        "ああ"
    );
    // Flick values are exact kana; consecutive identical flicks never toggle.
    assert_eq!(
        engine.process(Action::text("き")).composition.text,
        "ああき"
    );
    assert_eq!(
        engine.process(Action::text("き")).composition.text,
        "ああきき"
    );
}
#[test]
fn kana_and_romaji_produce_real_dictionary_conversion_candidates() {
    for (scheme, input) in [
        ("gojuon", "にほん"),
        ("kanajis", "ニホン"),
        ("kana12", "にほん"),
        ("qwerty", "nihon"),
    ] {
        let mut engine = engine(scheme);
        let update = engine.process(Action::text(input));
        assert!(
            update
                .candidates
                .iter()
                .any(|candidate| candidate.text == "日本"),
            "{scheme}: {:?}",
            update.candidates
        );
        let conversion = engine.process(Action::Convert);
        assert_eq!(conversion.composition.text, "日本");
        assert_eq!(committed(&engine.process(Action::Enter)), "日本");
    }
}
#[test]
fn godan_vowel_flick_shortcuts_use_its_own_preedit_table() {
    assert_eq!(convert_godan("k<", true).converted, "かん");
    assert_eq!(convert_godan("k$", true).converted, "かっ");
    assert_eq!(convert_godan("k#", true).converted, "きゃ");
    assert_eq!(convert_godan("n\\", true).converted, "んん");
    let mut engine = engine("godan");
    engine.process(Action::text("k"));
    assert_eq!(engine.process(Action::text("<")).composition.text, "かん");
    assert!(engine.set_input_scheme("qwerty"));
    engine.start(Session::default());
    assert_eq!(engine.process(Action::text("k<")).composition.text, "k＜");
    assert!(!engine.set_input_scheme("unknown"));
}
#[test]
fn unicode_preedit_fallback_never_splits_a_utf8_scalar() {
    assert_eq!(convert_romaji("ああ😀", true).converted, "ああ😀");
    assert_eq!(convert_godan("日本語", true).converted, "日本語");
}
#[test]
fn direct_modes_and_script_switches_do_not_cycle_or_lose_kana() {
    let mut engine = engine("kana12");
    engine.process(Action::SetJapaneseMode {
        mode: JapaneseMode::Katakana,
    });
    assert_eq!(
        engine.process(Action::text("がっこう")).composition.text,
        "ガッコウ"
    );
    engine.process(Action::SetJapaneseMode {
        mode: JapaneseMode::HalfKatakana,
    });
    assert_eq!(engine.process(Action::text("ぱ")).composition.text, "ﾊﾟ");
    engine.start(Session {
        kind: EditorKind::Password,
        ..Default::default()
    });
    let first = engine.process(Action::KanaKey { kana: "a".into() });
    let second = engine.process(Action::KanaKey { kana: "a".into() });
    assert_eq!(committed(&first) + &committed(&second), "aa");
    assert!(second.composition.text.is_empty());
}

#[test]
fn zero_delta_confirmation_starts_a_new_toggle_chunk_without_moving_the_caret() {
    let mut engine = engine("kana12");
    engine.process(Action::text("な"));
    engine.process(Action::MoveCursor { delta: -1 });
    let first = engine.process(Action::KanaKey { kana: "あ".into() });
    assert_eq!(first.composition.text, "あな");
    assert_eq!(first.composition.cursor, "あ".len());
    let confirmed = engine.process(Action::MoveCursor { delta: 0 });
    assert_eq!(confirmed.composition.text, "あな");
    assert_eq!(confirmed.composition.cursor, first.composition.cursor);
    assert!(
        !confirmed
            .operations
            .iter()
            .any(|op| matches!(op, Operation::MoveCursor { .. }))
    );
    let repeated = engine.process(Action::KanaKey { kana: "あ".into() });
    assert_eq!(repeated.composition.text, "ああな");
    assert_eq!(repeated.composition.cursor, "ああ".len());
}
