use ime_core::{Action, EditorKind};
use ime_layout::{Arrangement, LayoutAction, LayoutRequest, Page};
fn request(upper: bool, editor: EditorKind) -> LayoutRequest {
    LayoutRequest {
        locale: "ko-KR".parse().unwrap(),
        arrangement: Arrangement::Dubeolsik,
        page: Page::Letters,
        uppercase: upper,
        editor,
    }
}
fn letters(row: &[ime_layout::LayoutKey]) -> String {
    row.iter()
        .filter_map(|key| {
            if let LayoutAction::Input(Action::Text { text, .. }) = &key.action {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}
#[test]
fn standard_two_set_rows_and_shifted_tense_jamo_have_real_native_actions() {
    let lower = ime_layout::resolve_layout(request(false, EditorKind::Text));
    assert_eq!(letters(&lower.rows[0]), "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ");
    assert!(letters(&lower.rows[1]).starts_with("ㅁㄴㅇㄹㅎㅗㅓㅏㅣ"));
    assert!(letters(&lower.rows[2]).contains("ㅋㅌㅊㅍㅠㅜㅡ"));
    let upper = ime_layout::resolve_layout(request(true, EditorKind::Text));
    assert_eq!(letters(&upper.rows[0]), "ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ");
    let g = lower
        .rows
        .iter()
        .flatten()
        .find(|key| key.label == "ㄱ")
        .unwrap();
    assert_eq!(g.hint, "4");
    assert!(
        g.alternatives
            .iter()
            .any(|a| a.label == "ㄲ" && a.action == LayoutAction::Input(Action::text("ㄲ")))
    );
}
#[test]
fn numbers_match_long_press_actions_without_roman_hardware_hints() {
    for uppercase in [false, true] {
        let layout = ime_layout::resolve_layout(request(uppercase, EditorKind::Text));
        let top=layout.rows[0].iter().filter(|key|matches!(&key.action,LayoutAction::Input(Action::Text{text,..})if text.chars().any(char::is_alphabetic))).collect::<Vec<_>>();
        assert_eq!(top.len(), 10);
        for (key, number) in top.into_iter().zip("1234567890".chars()) {
            assert_eq!(key.hint, number.to_string());
            assert_eq!(key.alternatives[0].label, number.to_string());
            assert!(
                key.alternatives
                    .iter()
                    .any(|a| a.label == number.to_string()
                        && a.action == LayoutAction::Input(Action::text(number.to_string())))
            );
        }
        for key in layout.rows.iter().skip(1).flatten() {
            if matches!(&key.action,LayoutAction::Input(Action::Text{text,..})if text.chars().any(char::is_alphabetic))
            {
                assert!(key.hint.is_empty(), "{}: {}", key.label, key.hint);
            }
        }
    }
    let lower = ime_layout::resolve_layout(request(false, EditorKind::Text));
    for (key, tense) in [
        ('ㅂ', 'ㅃ'),
        ('ㅈ', 'ㅉ'),
        ('ㄷ', 'ㄸ'),
        ('ㄱ', 'ㄲ'),
        ('ㅅ', 'ㅆ'),
        ('ㅐ', 'ㅒ'),
        ('ㅔ', 'ㅖ'),
    ] {
        assert!(
            lower.rows[0]
                .iter()
                .find(|k| k.label == key.to_string())
                .unwrap()
                .alternatives
                .iter()
                .any(|a| a.label == tense.to_string())
        );
    }
}
#[test]
fn ascii_editors_and_symbols_do_not_receive_jamo_artwork() {
    for editor in [EditorKind::Password, EditorKind::Url, EditorKind::Email] {
        let layout = ime_layout::resolve_layout(request(false, editor));
        assert!(
            layout
                .rows
                .iter()
                .flatten()
                .any(|key| key.action == LayoutAction::Input(Action::text("q")))
        );
        assert!(!layout.rows.iter().flatten().any(|key| key.label == "ㄱ"));
    }
}
#[test]
fn phone_tablet_and_split_share_korean_actions_with_positive_native_geometry() {
    for (width, form, split) in [
        (411., ime_layout::FormFactor::Compact, false),
        (800., ime_layout::FormFactor::Tablet, false),
        (1000., ime_layout::FormFactor::Compact, true),
    ] {
        let layout =
            ime_layout::resolve_layout_for_form(request(false, EditorKind::Text), form, split);
        assert!(
            layout
                .rows
                .iter()
                .flatten()
                .any(|key| key.action == LayoutAction::Input(Action::text("ㄱ")))
        );
        let geometry = ime_layout::geometry(layout, width, 50., split);
        assert!(
            geometry
                .iter()
                .all(|g| g.bounds.right > g.bounds.left && g.bounds.bottom > g.bounds.top)
        );
    }
}
