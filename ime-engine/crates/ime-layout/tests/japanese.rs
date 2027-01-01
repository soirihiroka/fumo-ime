use ime_core::Action;
use ime_layout::japanese::*;
use ime_layout::*;
#[test]
fn kana_flicks_follow_the_standard_cross_and_taps_keep_cycle_semantics() {
    let rows = kana12();
    let key = &rows[0][1];
    assert_eq!(
        japanese_flick_action(key, 0., 0., 20.),
        Some(LayoutAction::Input(Action::KanaKey { kana: "あ".into() }))
    );
    for (x, y, kana) in [
        (-40., 0., "い"),
        (0., -40., "う"),
        (40., 0., "え"),
        (0., 40., "お"),
    ] {
        assert_eq!(
            japanese_flick_action(key, x, y, 20.),
            Some(LayoutAction::Input(Action::text(kana)))
        );
    }
    assert!(japanese_flick_choices(&rows[0][4]).is_none());
    let keys: Vec<_> = rows.iter().flatten().collect();
    assert!(
        keys.iter()
            .any(|k| k.action == LayoutAction::Input(Action::Space))
    );
    assert!(
        keys.iter()
            .any(|k| k.action == LayoutAction::Input(Action::ReverseCycle))
    );
    assert!(
        keys.iter()
            .any(|k| k.action == LayoutAction::Input(Action::ToggleKana))
    );
}
#[test]
fn godan_preserves_directional_voiced_consonants_and_vowel_shortcuts() {
    let rows = godan();
    assert_eq!(rows.len(), 5);
    for (key, dx, dy, text) in [
        (&rows[0][1], -40., 0., "$"),
        (&rows[0][1], 0., -40., "<"),
        (&rows[0][2], 40., 0., "g"),
        (&rows[0][3], -40., 0., "p"),
        (&rows[0][3], 40., 0., "b"),
        (&rows[3][2], 0., -40., "\\"),
        (&rows[4][3], 0., -40., "v"),
        (&rows[4][2], -40., 0., "'"),
    ] {
        assert_eq!(
            japanese_flick_action(key, dx, dy, 20.),
            Some(LayoutAction::Input(Action::text(text)))
        );
    }
}
#[test]
fn japanese_layouts_have_nonoverlapping_taffy_geometry_and_complete_kana() {
    for rows in [kana12(), godan(), kana_jis()] {
        for (width, height, density) in [(411., 59., 1.), (1080., 162.25, 2.75), (2400., 198., 3.)]
        {
            let layout = Layout {
                id: "japanese-native-test".into(),
                locale: "ja-JP".parse().unwrap(),
                rows: rows.clone(),
            };
            let keys: Vec<_> = layout.rows.iter().flatten().cloned().collect();
            let interaction = KeyboardInteraction::new(layout, width, height, false, density);
            let geometry = interaction.geometry();
            assert_eq!(geometry.len(), keys.len());
            for (i, a) in geometry.iter().enumerate() {
                assert!(a.bounds.left >= 0. && a.bounds.right <= width + 0.01);
                for b in geometry.iter().skip(i + 1) {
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
    let rows = kana_jis();
    let keys: Vec<_> = rows.iter().flatten().collect();
    let reachable: String = keys
        .iter()
        .flat_map(|k| {
            std::iter::once(k.label.as_str()).chain(k.alternatives.iter().map(|a| a.label.as_str()))
        })
        .collect();
    for kana in "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをんーがぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽぁぃぅぇぉっゃゅょゎゔ".chars() {
        assert!(reachable.contains(kana),"unreachable JIS kana {kana}");
    }
}

#[test]
fn gojuon_compact_grid_keeps_full_kana_cells_and_readable_controls() {
    use ime_core::{Action, EditorKind};
    use ime_layout::{
        Arrangement, KeyStyle, LayoutAction, LayoutRequest, Page, geometry, resolve_layout,
    };
    let layout = resolve_layout(LayoutRequest {
        locale: "ja-JP".parse().unwrap(),
        arrangement: Arrangement::Gojuon,
        page: Page::Letters,
        uppercase: false,
        editor: EditorKind::Text,
    });
    assert_eq!(layout.rows.len(), 5);
    for row in &layout.rows {
        assert_eq!(row.len(), 12);
        assert_eq!(row.iter().map(|key| key.width).sum::<f32>(), 12.);
    }
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let positions = geometry(layout.clone(), 411., 56., false);
    for key in positions {
        if keys[key.index as usize].style != KeyStyle::Spacer {
            assert!(
                key.bounds.right - key.bounds.left >= 34.,
                "key too narrow: {:?}",
                keys[key.index as usize]
            );
        }
    }
    for action in [
        Action::Space,
        Action::Convert,
        Action::Delete,
        Action::Enter,
        Action::ToggleKana,
    ] {
        assert_eq!(
            keys.iter()
                .filter(|key| key.action == LayoutAction::Input(action.clone()))
                .count(),
            1,
            "{action:?}"
        );
    }
    for punctuation in "、。？！「」『』".chars() {
        assert!(
            keys.iter().any(|key| key.label == punctuation.to_string()
                || key
                    .alternatives
                    .iter()
                    .any(|alt| alt.label == punctuation.to_string())),
            "missing {punctuation}"
        );
    }
    // Orthographic grouping stays the familiar right-to-left あ/か/さ columns.
    for (row, vowels) in ["あいうえお", "かきくけこ", "さしすせそ"]
        .iter()
        .enumerate()
    {
        let col = 10 - row;
        assert_eq!(
            layout
                .rows
                .iter()
                .map(|cells| cells[col].label.as_str())
                .collect::<String>(),
            *vowels
        );
    }
}

#[test]
fn kana_modifier_uses_one_readable_main_glyph_and_separate_voicing_hint() {
    for arrangement in [
        Arrangement::Gojuon,
        Arrangement::Kana12,
        Arrangement::Godan,
        Arrangement::KanaJis,
    ] {
        let layout = resolve_layout(LayoutRequest {
            locale: "ja-JP".parse().unwrap(),
            arrangement,
            page: Page::Letters,
            uppercase: false,
            editor: ime_core::EditorKind::Text,
        });
        let modifier = layout
            .rows
            .iter()
            .flatten()
            .find(|key| key.action == LayoutAction::Input(Action::ToggleKana))
            .unwrap();
        assert_eq!(modifier.label, "小");
        assert_eq!(modifier.hint, "゛゜");
        assert!(modifier.description.contains("voiced"));
    }
}

#[test]
fn kana12_has_a_real_space_control_with_native_scrub_and_hold_gestures() {
    for density in [1., 3.] {
        let layout = resolve_layout(LayoutRequest {
            locale: "ja-JP".parse().unwrap(),
            arrangement: Arrangement::Kana12,
            page: Page::Letters,
            uppercase: false,
            editor: ime_core::EditorKind::Text,
        });
        let keys: Vec<_> = layout.rows.iter().flatten().cloned().collect();
        assert_eq!(layout.rows[2][4].action, LayoutAction::Input(Action::Space));
        assert!(
            keys.iter()
                .filter(|key| matches!(key.action, LayoutAction::Input(Action::KanaKey { .. })))
                .all(|key| key.hint.is_empty() && key.alternatives.len() >= 4)
        );
        let key = keys
            .iter()
            .position(|key| key.action == LayoutAction::Input(Action::Space))
            .unwrap();
        let touch = KeyboardInteraction::new(layout, 500. * density, 80. * density, false, density);
        let rect = touch.geometry()[key].bounds;
        let x = (rect.left + rect.right) / 2.;
        let y = (rect.top + rect.bottom) / 2.;
        touch.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        let drag = touch.pointer(PointerEvent::Move {
            id: 1,
            x: x - 37. * density,
            y,
            time: 40,
        });
        assert!(
            drag.actions
                .iter()
                .any(|action| matches!(action,LayoutAction::MoveTextCursor{delta} if *delta<0))
        );
        let outside = touch.pointer(PointerEvent::Move {
            id: 1,
            x: x - 60. * density,
            y: y - 200. * density,
            time: 80,
        });
        assert!(outside.actions.iter().all(|action| !matches!(
            action,
            LayoutAction::Input(Action::Space) | LayoutAction::LanguagePicker
        )));
        assert!(
            touch
                .pointer(PointerEvent::Up {
                    id: 1,
                    x: x - 60. * density,
                    y: y - 200. * density,
                    time: 100
                })
                .actions
                .is_empty()
        );
        touch.pointer(PointerEvent::Down {
            id: 2,
            x,
            y,
            time: 200,
        });
        assert_eq!(
            touch.advance(700).actions,
            vec![LayoutAction::LanguagePicker]
        );
        assert!(
            touch
                .pointer(PointerEvent::Up {
                    id: 2,
                    x,
                    y,
                    time: 710
                })
                .actions
                .is_empty()
        );
    }
}
