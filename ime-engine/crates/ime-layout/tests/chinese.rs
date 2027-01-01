use ime_core::{Action, EditorKind};
use ime_layout::*;
fn request(arrangement: Arrangement) -> LayoutRequest {
    LayoutRequest {
        locale: "zh-TW".parse().unwrap(),
        arrangement,
        page: Page::Letters,
        uppercase: false,
        editor: EditorKind::Text,
    }
}
fn text(key: &LayoutKey) -> Option<&str> {
    if let LayoutAction::Input(Action::Text { text, .. }) = &key.action {
        Some(text)
    } else {
        None
    }
}
#[test]
fn zhuyin_contains_every_phonetic_symbol_and_tone_as_real_input_actions() {
    let layout = resolve_layout(request(Arrangement::Zhuyin));
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    for symbol in
        "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦˊˇˋ˙".chars()
    {
        assert_eq!(
            keys.iter()
                .filter(|key| text(key) == Some(symbol.to_string().as_str()))
                .count(),
            1,
            "missing/duplicated {symbol}"
        );
    }
    assert_eq!(layout.rows.len(), 5);
    for (row, expected) in layout.rows.iter().take(4).zip([
        "ㄅㄉˇˋㄓˊ˙ㄚㄞㄢ",
        "ㄆㄊㄍㄐㄔㄗㄧㄛㄟㄣ",
        "ㄇㄋㄎㄑㄕㄘㄨㄜㄠㄤ",
        "ㄈㄌㄏㄒㄖㄙㄩㄝㄡㄥ",
    ]) {
        assert_eq!(
            row.len(),
            10,
            "Ortholinear Zhuyin rows must share ten physical columns"
        );
        assert_eq!(
            row.iter().filter_map(|key| text(key)).collect::<String>(),
            expected
        );
        assert!(row.iter().all(|key| key.width == 1.));
    }
    assert!(
        keys.iter()
            .any(|key| key.action == LayoutAction::Input(Action::Delete))
    );
    assert!(
        keys.iter()
            .any(|key| key.action == LayoutAction::Input(Action::Space))
    );
}
#[test]
fn zhuyin_bottom_controls_and_hints_keep_the_measured_taiwan_positions() {
    let layout = resolve_layout(request(Arrangement::Zhuyin));
    let bottom = &layout.rows[4];
    assert_eq!(
        bottom.iter().map(|key| key.width).collect::<Vec<_>>(),
        [1.5, 1., 1., 3., 1., 1., 1.5]
    );
    assert_eq!(bottom[0].action, LayoutAction::Page(Page::Symbols));
    assert_eq!(text(&bottom[1]), Some("，"));
    assert_eq!(bottom[2].action, LayoutAction::Language);
    assert_eq!(bottom[3].action, LayoutAction::Input(Action::Space));
    assert_eq!(bottom[3].label, "注音");
    assert_eq!(text(&bottom[4]), Some("ㄦ"));
    assert_eq!(bottom[5].action, LayoutAction::Input(Action::Delete));
    assert_eq!(bottom[6].action, LayoutAction::Input(Action::Enter));
    for (row, hints) in
        layout
            .rows
            .iter()
            .take(4)
            .zip(["1234567890", "qwertyuiop", "asdfghjkl：", "zxcvbnm…！？"])
    {
        assert_eq!(
            row.iter().map(|key| key.hint.as_str()).collect::<String>(),
            hints
        );
    }
    // Exact syllable separation and explicit conversion remain available via
    // alternatives instead of displacing the familiar phonetic columns.
    assert!(
        bottom[1]
            .alternatives
            .iter()
            .any(|a| a.action == LayoutAction::Input(Action::text("'")))
    );
    assert!(
        bottom[1]
            .alternatives
            .iter()
            .any(|a| a.action == LayoutAction::Input(Action::text("。")))
    );
    assert!(
        bottom[4]
            .alternatives
            .iter()
            .any(|a| a.action == LayoutAction::Input(Action::Convert))
    );
    // The user explicitly retained the ordinary English apostrophe too.
    let mut english = request(Arrangement::Qwerty);
    english.locale = "en-US".parse().unwrap();
    assert!(
        resolve_layout(english)
            .rows
            .iter()
            .flatten()
            .any(|key| text(key) == Some("'"))
    );
}
#[test]
fn taller_zhuyin_control_row_uses_one_native_geometry_for_every_touch_target() {
    let layout = resolve_layout(request(Arrangement::Zhuyin));
    let heights = [45.2, 45.2, 45.2, 45.2, 47.2];
    let geometry = geometry_with_row_heights(layout.clone(), 392.72726, &heights, 0.);
    assert_eq!(geometry.len(), 47);
    let keys = layout.rows.iter().flatten().cloned().collect::<Vec<_>>();
    let interaction = KeyboardInteraction::with_row_heights(layout, 392.72726, &heights, 0., 1.);
    assert_eq!(interaction.geometry(), geometry);
    for (index, g) in geometry.iter().enumerate() {
        let row = if index < 40 { index / 10 } else { 4 };
        assert!((g.bounds.top - heights[..row].iter().sum::<f32>()).abs() < 0.001);
        assert!((g.bounds.bottom - g.bounds.top - heights[row]).abs() < 0.001);
        let x = (g.bounds.left + g.bounds.right) / 2.;
        let y = (g.bounds.top + g.bounds.bottom) / 2.;
        assert!(g.bounds.contains(x, y));
        if let Some(value) = text(&keys[index]) {
            let output = interaction.pointer(PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 10,
            });
            let released = interaction.pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 11,
            });
            assert!(
                output
                    .actions
                    .iter()
                    .chain(&released.actions)
                    .any(|a| matches!(a,LayoutAction::Input(Action::Text{text,..})if text==value)),
                "{value}"
            );
        }
    }
    for invalid in [
        vec![45.; 4],
        vec![45., 45., 0., 45., 47.],
        vec![45., 45., f32::NAN, 45., 47.],
    ] {
        assert!(
            geometry_with_row_heights(
                resolve_layout(request(Arrangement::Zhuyin)),
                392.,
                &invalid,
                0.
            )
            .is_empty()
        );
    }
}

#[test]
fn compact_zhuyin_typography_follows_unicode_phonetic_cells_without_changing_other_scripts() {
    use ime_layout::chinese::{KeyTypography, key_typography};
    let layout = resolve_layout(request(Arrangement::Zhuyin));
    let mut count = 0;
    let mut symbols = 0;
    let mut tones = 0;
    let mut bottom = 0;
    for (row_index, row) in layout.rows.iter().enumerate() {
        for key in row {
            let control = row_index == layout.rows.len() - 1;
            let expected = text(key).is_some_and(|text| {
                text.chars().count() == 1
                    && text
                        .chars()
                        .all(|c| ('ㄅ'..='ㄩ').contains(&c) || matches!(c, 'ˊ' | 'ˇ' | 'ˋ' | '˙'))
            });
            let role = key_typography(key, true, control);
            assert_eq!(role != KeyTypography::Standard, expected);
            if expected {
                count += 1;
                match role {
                    KeyTypography::CompactZhuyinPhonetic => {
                        symbols += 1;
                        assert_eq!(role.size_sp(), Some(17.25));
                        assert_eq!(role.optical_center_em(), Some(-0.04));
                    }
                    KeyTypography::CompactZhuyinTone => {
                        tones += 1;
                        assert_eq!(role.size_sp(), Some(17.25));
                        assert_eq!(role.optical_center_em(), None);
                    }
                    KeyTypography::CompactZhuyinBottomPhonetic => {
                        bottom += 1;
                        assert_eq!(role.size_sp(), Some(20.));
                        assert_eq!(role.optical_center_em(), Some(-0.04));
                    }
                    KeyTypography::Standard => unreachable!(),
                }
            }
            assert_eq!(key_typography(key, false, control), KeyTypography::Standard);
        }
    }
    assert_eq!(
        (count, symbols, tones, bottom),
        (41, 36, 4, 1),
        "37Bopomofo plus4tone cells, including bottomㄦ"
    );
    assert_eq!(
        layout.rows[4][3].style,
        KeyStyle::Character,
        "Space keeps its ordinary cap/background role"
    );
    for (locale, arrangement) in [
        ("en-US", Arrangement::Qwerty),
        ("ja-JP", Arrangement::Kana12),
        ("ja-JP", Arrangement::Qwerty),
        ("zh-TW", Arrangement::Zhuyin9),
    ] {
        let mut r = request(arrangement);
        r.locale = locale.parse().unwrap();
        for key in resolve_layout(r).rows.iter().flatten() {
            assert_eq!(key_typography(key, false, false), KeyTypography::Standard);
        }
    }
}

#[test]
fn nine_key_layouts_emit_ambiguous_codes_instead_of_committing_latin_labels() {
    for (arrangement, expected) in [
        (Arrangement::Pinyin9, "23456789"),
        (Arrangement::Zhuyin9, "123456789"),
    ] {
        let layout = resolve_layout(request(arrangement));
        let mut codes = layout
            .rows
            .iter()
            .flatten()
            .filter_map(text)
            .filter(|value| value.len() == 1 && value.chars().all(|c| c.is_ascii_digit()))
            .collect::<Vec<_>>();
        codes.sort();
        assert_eq!(codes.concat(), expected);
        assert!(
            layout
                .rows
                .iter()
                .flatten()
                .any(|key| text(key) == Some("'"))
        );
        assert!(
            layout
                .rows
                .iter()
                .flatten()
                .any(|key| key.action == LayoutAction::Input(Action::Convert))
        );
    }
}
#[test]
fn cangjie_roots_keep_independent_ascii_codes_and_all_controls_reachable() {
    for arrangement in [Arrangement::Cangjie, Arrangement::Quick] {
        let layout = resolve_layout(request(arrangement));
        let keys: Vec<_> = layout.rows.iter().flatten().collect();
        let mut letters = keys
            .iter()
            .filter_map(|key| text(key))
            .filter(|text| text.len() == 1 && text.chars().all(|c| c.is_ascii_alphabetic()))
            .collect::<Vec<_>>();
        letters.sort();
        assert_eq!(letters.concat(), "abcdefghijklmnopqrstuvwxyz");
        assert!(
            keys.iter()
                .any(|key| key.label == "人" && text(key) == Some("o"))
        );
        for action in [
            LayoutAction::Language,
            LayoutAction::Page(Page::Symbols),
            LayoutAction::Input(Action::Delete),
            LayoutAction::Input(Action::Enter),
        ] {
            assert!(keys.iter().any(|key| key.action == action));
        }
    }
}
#[test]
fn specialized_chinese_topologies_survive_tablet_profiles_without_overlaps() {
    for arrangement in [
        Arrangement::Pinyin9,
        Arrangement::Zhuyin,
        Arrangement::Zhuyin9,
        Arrangement::Cangjie,
        Arrangement::Quick,
        Arrangement::Shuangpin,
        Arrangement::Wubi,
        Arrangement::Stroke,
        Arrangement::Q9,
    ] {
        let base = resolve_layout(request(arrangement));
        for (form, width) in [
            (FormFactor::Compact, 1080.),
            (FormFactor::Tablet, 1600.),
            (FormFactor::LargeTablet, 2400.),
        ] {
            for split in [false, true] {
                let layout = resolve_layout_for_form(request(arrangement), form, split);
                assert_eq!(layout.rows, base.rows);
                let cells = geometry(layout, width, 144., split);
                for (index, a) in cells.iter().enumerate() {
                    assert!(
                        a.bounds.left >= 0.
                            && a.bounds.right <= width + 0.01
                            && a.bounds.left < a.bounds.right,
                        "{arrangement:?}/{form:?}/{a:?}"
                    );
                    for b in cells.iter().skip(index + 1) {
                        assert!(
                            a.bounds.right <= b.bounds.left + 0.01
                                || b.bounds.right <= a.bounds.left + 0.01
                                || a.bounds.bottom <= b.bounds.top + 0.01
                                || b.bounds.bottom <= a.bounds.top + 0.01
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn editor_modes_keep_direct_ascii_and_numeric_input_with_chinese_selected() {
    for arrangement in [
        Arrangement::Pinyin9,
        Arrangement::Zhuyin,
        Arrangement::Cangjie,
        Arrangement::Stroke,
    ] {
        let mut password = request(arrangement);
        password.editor = EditorKind::Password;
        let layout = resolve_layout(password);
        assert!(layout.rows.iter().flatten().any(|k| text(k) == Some("q")));
        let mut numeric = request(arrangement);
        numeric.editor = EditorKind::Number;
        let layout = resolve_layout(numeric);
        for digit in '0'..='9' {
            assert!(
                layout
                    .rows
                    .iter()
                    .flatten()
                    .any(|k| text(k) == Some(digit.to_string().as_str()))
            );
        }
    }
}
