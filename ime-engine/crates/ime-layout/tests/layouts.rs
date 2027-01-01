use ime_core::{Action, EditorKind};
use ime_layout::*;

fn request(locale: &str, page: Page) -> LayoutRequest {
    LayoutRequest {
        locale: locale.parse().unwrap(),
        arrangement: Arrangement::Qwerty,
        page,
        uppercase: false,
        editor: EditorKind::Text,
    }
}
fn input(key: &LayoutKey) -> Option<&str> {
    match &key.action {
        LayoutAction::Input(Action::Text { text, .. }) => Some(text),
        _ => None,
    }
}
#[test]
fn reference_symbol_rows_and_return_routes_are_shared() {
    let english = resolve_layout(request("en-US", Page::Symbols));
    assert_eq!(
        english.rows[0].iter().filter_map(input).collect::<String>(),
        "1234567890"
    );
    assert_eq!(
        english.rows[1].iter().filter_map(input).collect::<String>(),
        "@#$_&-+()/"
    );
    assert_eq!(
        english.rows[2].iter().filter_map(input).collect::<String>(),
        "*\"':;!?"
    );
    assert_eq!(
        english.rows[3].iter().map(|k| k.width).collect::<Vec<_>>(),
        vec![1.5, 1., 1., 4., 1., 1.5]
    );
    for page in [Page::Symbols, Page::MoreSymbols, Page::NumberPad] {
        let en = resolve_layout(request("en-US", page));
        let ja = resolve_layout(request("ja-JP", page));
        assert_eq!(
            geometry(en.clone(), 411., 59., false),
            geometry(ja.clone(), 411., 59., false)
        );
        assert!(
            ja.rows
                .iter()
                .flatten()
                .any(|k| k.action == LayoutAction::Page(Page::Letters) && k.label == "あいう")
        );
        if page != Page::NumberPad {
            assert!(ja.rows[3].iter().any(|k|k.action==LayoutAction::Page(Page::NumberPad) && k.label=="12\n34"));
        } else {
            assert!(
                ja.rows[3]
                    .iter()
                    .any(|k| k.action == LayoutAction::Page(Page::Symbols))
            );
        }
    }
    let ja = resolve_layout(request("ja-JP", Page::Symbols));
    let labels = ja
        .rows
        .iter()
        .flatten()
        .filter_map(input)
        .collect::<Vec<_>>();
    for text in [
        "¥", "、", "。", "！", "？", "「", "」", "（", "）", "1", "0",
    ] {
        assert!(labels.contains(&text), "{text}");
    }
    let extra = ja
        .rows
        .iter()
        .flatten()
        .flat_map(|k| &k.alternatives)
        .map(|a| a.label.as_str())
        .collect::<Vec<_>>();
    for text in ["☆", "♪", "→", "〒", "々", "〆", "○", "・"] {
        assert!(extra.contains(&text), "{text}");
    }
}
#[test]
fn qwerty_is_shared_and_dvorak_contains_every_letter_once() {
    let en = resolve_layout(request("en-US", Page::Letters));
    let ja = resolve_layout(request("ja-JP", Page::Letters));
    // The physical QWERTY topology and actions remain shared. Latin accent
    // menus are locale-specific and need not match Japanese romaji menus.
    let base = |row: &[LayoutKey]| {
        row.iter()
            .cloned()
            .map(|mut key| {
                key.alternatives.clear();
                key
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(base(&en.rows[0]), base(&ja.rows[0]));
    assert_eq!(base(&en.rows[2]), base(&ja.rows[2]));
    assert_eq!(
        ja.rows[1].iter().filter_map(input).collect::<String>(),
        "asdfghjklー"
    );
    let mut config = request("en-US", Page::Letters);
    config.arrangement = Arrangement::Dvorak;
    config.uppercase = true;
    let dv = resolve_layout(config);
    let mut letters = dv
        .rows
        .iter()
        .flatten()
        .filter_map(input)
        .flat_map(str::chars)
        .filter(char::is_ascii_alphabetic)
        .collect::<Vec<_>>();
    letters.sort_unstable();
    assert_eq!(letters, ('A'..='Z').collect::<Vec<_>>());
}
#[test]
fn gojuon_has_every_modern_kana_and_spanning_keys_do_not_overlap() {
    let mut config = request("ja-JP", Page::Letters);
    config.arrangement = Arrangement::Gojuon;
    let layout = resolve_layout(config.clone());
    assert_eq!(layout.rows.len(), 5);
    let keys = layout.rows.iter().flatten().collect::<Vec<_>>();
    let text = keys.iter().filter_map(|k| input(k)).collect::<String>();
    for c in "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん".chars() {assert_eq!(text.matches(c).count(),1,"{c}");}
    assert!(
        keys.iter()
            .any(|k| k.action == LayoutAction::Input(Action::ToggleKana))
    );
    for split in [false, true] {
        let positions = geometry(layout.clone(), 411., 59., split);
        for (i, a) in positions
            .iter()
            .enumerate()
            .filter(|(_, p)| keys[p.index as usize].style != KeyStyle::Spacer)
        {
            assert!(a.bounds.right <= 411.01);
            for b in positions
                .iter()
                .skip(i + 1)
                .filter(|p| keys[p.index as usize].style != KeyStyle::Spacer)
            {
                assert!(
                    a.bounds.right <= b.bounds.left + 0.01
                        || b.bounds.right <= a.bounds.left + 0.01
                        || a.bounds.bottom <= b.bounds.top + 0.01
                        || b.bounds.bottom <= a.bounds.top + 0.01,
                    "overlap: {a:?} {b:?}"
                );
            }
        }
    }
    config.editor = EditorKind::Password;
    let password = resolve_layout(config);
    assert_eq!(password.rows.len(), 4);
    assert_eq!(input(&password.rows[0][0]), Some("q"));
}
#[test]
fn layout_and_alternatives_round_trip_in_messagepack() {
    let mut config = request("ja-JP", Page::Letters);
    config.arrangement = Arrangement::Gojuon;
    let layout = resolve_layout(config);
    assert_eq!(
        rmp_serde::from_slice::<Layout>(&rmp_serde::to_vec_named(&layout).unwrap()).unwrap(),
        layout
    );
}

fn keyboard() -> (Layout, KeyboardInteraction) {
    let layout = resolve_layout(request("en-US", Page::Letters));
    let runtime = KeyboardInteraction::new(layout.clone(), 411., 59., false, 1.);
    (layout, runtime)
}
fn center(runtime: &KeyboardInteraction, index: usize) -> (f32, f32) {
    let b = runtime.geometry()[index].bounds;
    ((b.left + b.right) / 2., (b.top + b.bottom) / 2.)
}
#[test]
fn hold_default_and_drag_choice_are_owned_by_rust() {
    let (layout, runtime) = keyboard();
    let keys = layout.rows.iter().flatten().collect::<Vec<_>>();
    let index = keys.iter().position(|k| k.label == "e").unwrap();
    let (x, y) = center(&runtime, index);
    assert_eq!(
        runtime
            .pointer(PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 0
            })
            .wake_at,
        Some(400)
    );
    assert!(runtime.advance(399).popup.is_none());
    let popup = runtime.advance(400).popup.unwrap();
    assert_eq!(popup.items[popup.selected as usize].choice.label, "3");
    let accent = popup.items.iter().find(|i| i.choice.label == "é").unwrap();
    let x = (accent.bounds.left + accent.bounds.right) / 2.;
    let y = (accent.bounds.top + accent.bounds.bottom) / 2.;
    runtime.pointer(PointerEvent::Move {
        id: 1,
        x,
        y,
        time: 410,
    });
    let result = runtime.pointer(PointerEvent::Up {
        id: 1,
        x,
        y,
        time: 420,
    });
    assert_eq!(result.actions, vec![LayoutAction::Input(Action::text("é"))]);
    assert!(result.popup.is_none());
    assert!(result.pressed.is_empty());
}

#[test]
fn long_press_keeps_preview_height_and_selects_nearest_outside_the_pill() {
    for index in [0, 2, 6, 7, 9] {
        let (_, runtime) = keyboard();
        let (x, y) = center(&runtime, index);
        let down = runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        let preview = down.previews[0].bounds;
        let popup = runtime.advance(400).popup.unwrap();
        assert_eq!(popup.bounds.top, preview.top);
        assert_eq!(popup.bounds.bottom, preview.bottom);
        let padding = popup.items[0].bounds.left - popup.bounds.left;
        assert!(
            (padding - (popup.bounds.right - popup.items.last().unwrap().bounds.right)).abs()
                < 0.001
        );
        for item in &popup.items {
            assert!((item.bounds.top - popup.bounds.top - padding).abs() < 0.001);
            assert!((popup.bounds.bottom - item.bounds.bottom - padding).abs() < 0.001);
            assert!(
                (item.bounds.right - item.bounds.left - (item.bounds.bottom - item.bounds.top))
                    .abs()
                    < 0.001
            );
            assert!(item.bounds.left >= 0. && item.bounds.right <= 411.001);
        }
        let last = popup.items.last().unwrap();
        let outside_x = last.bounds.right + 10.;
        // Finger remains at the original key's vertical level, not hovering the menu.
        let moved = runtime.pointer(PointerEvent::Move {
            id: 1,
            x: outside_x,
            y,
            time: 450,
        });
        assert_eq!(
            moved.popup.unwrap().selected as usize,
            popup.items.len() - 1
        );
        let first = &popup.items[0];
        let first_x = (first.bounds.left + first.bounds.right) / 2.;
        let reversed = runtime.pointer(PointerEvent::Move {
            id: 1,
            x: first_x,
            y,
            time: 460,
        });
        assert_eq!(reversed.popup.unwrap().selected, 0);
        // Final release coordinates count even without another Move event.
        let released = runtime.pointer(PointerEvent::Up {
            id: 1,
            x: outside_x,
            y,
            time: 470,
        });
        assert_eq!(released.actions, vec![last.choice.action.clone()]);
        assert!(released.popup.is_none());
    }
}

#[test]
fn long_press_deliberate_departure_cancels_instead_of_committing_the_nearest_item() {
    let (_, runtime) = keyboard();
    let (x, y) = center(&runtime, 2);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    runtime.advance(400);
    let result = runtime.pointer(PointerEvent::Up {
        id: 1,
        x,
        y: y + 200.,
        time: 500,
    });
    assert!(result.actions.is_empty());
    assert!(result.popup.is_none());
}
#[test]
fn repeat_stops_on_release_and_space_hold_never_inserts_space() {
    let (layout, runtime) = keyboard();
    let keys = layout.rows.iter().flatten().collect::<Vec<_>>();
    let index = keys
        .iter()
        .position(|k| k.action == LayoutAction::Input(Action::Delete))
        .unwrap();
    let (x, y) = center(&runtime, index);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    assert_eq!(
        runtime.advance(400).actions,
        vec![LayoutAction::Input(Action::Delete)]
    );
    assert!(runtime.advance(449).actions.is_empty());
    assert_eq!(runtime.advance(450).actions.len(), 1);
    assert!(
        runtime
            .pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 460
            })
            .actions
            .is_empty()
    );
    assert!(runtime.advance(1000).actions.is_empty());
    let index = keys
        .iter()
        .position(|k| k.action == LayoutAction::Input(Action::Space))
        .unwrap();
    let (x, y) = center(&runtime, index);
    runtime.pointer(PointerEvent::Down {
        id: 2,
        x,
        y,
        time: 1100,
    });
    assert_eq!(
        runtime.advance(1500).actions,
        vec![LayoutAction::LanguagePicker]
    );
    assert!(
        runtime
            .pointer(PointerEvent::Up {
                id: 2,
                x,
                y,
                time: 1510
            })
            .actions
            .is_empty()
    );
}
#[test]
fn cancelled_touches_and_outside_releases_do_not_type() {
    let (_, runtime) = keyboard();
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x: 20.,
        y: 20.,
        time: 0,
    });
    assert!(
        runtime
            .pointer(PointerEvent::Up {
                id: 1,
                x: -40.,
                y: 20.,
                time: 50
            })
            .actions
            .is_empty()
    );
    runtime.pointer(PointerEvent::Down {
        id: 2,
        x: 20.,
        y: 20.,
        time: 100,
    });
    runtime.cancel_all();
    let state = runtime.advance(1000);
    assert!(state.popup.is_none() && state.actions.is_empty() && state.pressed.is_empty());
}

fn delete_position(layout: &Layout, runtime: &KeyboardInteraction) -> (f32, f32) {
    center(
        runtime,
        layout
            .rows
            .iter()
            .flatten()
            .position(|k| k.action == LayoutAction::Input(Action::Delete))
            .unwrap(),
    )
}

#[test]
fn delete_accelerates_and_release_at_deadline_does_not_delete_again() {
    let (layout, runtime) = keyboard();
    let (x, y) = delete_position(&layout, &runtime);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    assert!(runtime.advance(399).actions.is_empty());
    assert_eq!(runtime.advance(400).wake_at, Some(450));
    assert_eq!(runtime.advance(1500).wake_at, Some(1535));
    assert_eq!(runtime.advance(3000).wake_at, Some(3025));
    assert!(
        runtime
            .pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 3025
            })
            .actions
            .is_empty()
    );
    assert!(runtime.advance(5000).actions.is_empty());
}

#[test]
fn swipe_delete_selects_expands_retracts_and_commits_without_repeat() {
    let (layout, runtime) = keyboard();
    let (x, y) = delete_position(&layout, &runtime);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    let first = runtime.pointer(PointerEvent::Move {
        id: 1,
        x: x - 20.,
        y,
        time: 400,
    });
    assert_eq!(
        first.actions,
        vec![LayoutAction::PreviewSwipeDeletion { units: 1 }]
    );
    assert_eq!(first.wake_at, None);
    assert!(runtime.advance(1500).actions.is_empty());
    assert_eq!(
        runtime
            .pointer(PointerEvent::Move {
                id: 1,
                x: x - 55.,
                y,
                time: 1510
            })
            .actions,
        vec![LayoutAction::PreviewSwipeDeletion { units: 3 }]
    );
    assert_eq!(
        runtime
            .pointer(PointerEvent::Move {
                id: 1,
                x: x - 20.,
                y,
                time: 1520
            })
            .actions,
        vec![LayoutAction::PreviewSwipeDeletion { units: 1 }]
    );
    assert_eq!(
        runtime
            .pointer(PointerEvent::Up {
                id: 1,
                x: x - 20.,
                y,
                time: 1530
            })
            .actions,
        vec![LayoutAction::CommitSwipeDeletion]
    );
    assert!(runtime.advance(2000).actions.is_empty());
}

#[test]
fn returning_to_delete_or_cancelling_preserves_selected_text() {
    let (layout, runtime) = keyboard();
    let (x, y) = delete_position(&layout, &runtime);
    for cancel in 0..4 {
        runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        runtime.pointer(PointerEvent::Move {
            id: 1,
            x: x - 30.,
            y,
            time: 50,
        });
        let result = match cancel {
            0 => {
                assert_eq!(
                    runtime
                        .pointer(PointerEvent::Move {
                            id: 1,
                            x,
                            y,
                            time: 60
                        })
                        .actions,
                    vec![LayoutAction::PreviewSwipeDeletion { units: 0 }]
                );
                runtime.pointer(PointerEvent::Up {
                    id: 1,
                    x,
                    y,
                    time: 70,
                })
            }
            1 => runtime.pointer(PointerEvent::Cancel { id: 1 }),
            2 => runtime.cancel_all(),
            _ => runtime.pointer(PointerEvent::Move {
                id: 1,
                x: x - 30.,
                y: y + 100.,
                time: 60,
            }),
        };
        assert_eq!(result.actions, vec![LayoutAction::CancelSwipeDeletion]);
        assert!(runtime.advance(1000).actions.is_empty());
    }
}

#[test]
fn top_row_preview_is_above_key_and_stays_inside_horizontal_edges() {
    let (_, runtime) = keyboard();
    for index in [0, 7, 9] {
        let (x, y) = center(&runtime, index);
        let state = runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        let preview = &state.previews[0];
        assert!(preview.bounds.top < 0. && preview.bounds.bottom < 0.);
        assert!(preview.bounds.left >= 0. && preview.bounds.right <= 411.);
        let released = runtime.pointer(PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 50,
        });
        assert!(released.previews.is_empty());
        assert_eq!(released.actions.len(), 1);
    }
}

#[test]
fn final_release_position_updates_or_cancels_swipe_deletion() {
    let (layout, runtime) = keyboard();
    let (x, y) = delete_position(&layout, &runtime);
    for (release_x, release_y, expected) in [
        (x, y, vec![LayoutAction::CancelSwipeDeletion]),
        (x - 30., y + 100., vec![LayoutAction::CancelSwipeDeletion]),
        (
            x - 55.,
            y,
            vec![
                LayoutAction::PreviewSwipeDeletion { units: 3 },
                LayoutAction::CommitSwipeDeletion,
            ],
        ),
    ] {
        runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        runtime.pointer(PointerEvent::Move {
            id: 1,
            x: x - 20.,
            y,
            time: 50,
        });
        assert_eq!(
            runtime
                .pointer(PointerEvent::Up {
                    id: 1,
                    x: release_x,
                    y: release_y,
                    time: 80
                })
                .actions,
            expected
        );
    }
}

#[test]
fn space_swipe_moves_and_reverses_without_typing_or_opening_picker() {
    let (layout, runtime) = keyboard();
    let index = layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.action == LayoutAction::Input(Action::Space))
        .unwrap();
    let (x, y) = center(&runtime, index);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    assert_eq!(
        runtime
            .pointer(PointerEvent::Move {
                id: 1,
                x: x - 36.,
                y,
                time: 40
            })
            .actions,
        vec![LayoutAction::MoveTextCursor { delta: -3 }]
    );
    assert_eq!(
        runtime
            .pointer(PointerEvent::Move {
                id: 1,
                x: x - 12.,
                y,
                time: 80
            })
            .actions,
        vec![LayoutAction::MoveTextCursor { delta: 2 }]
    );
    assert!(runtime.advance(450).actions.is_empty());
    assert_eq!(
        runtime
            .pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 470
            })
            .actions,
        vec![LayoutAction::MoveTextCursor { delta: 1 }]
    );
    assert!(runtime.advance(1000).actions.is_empty());
    runtime.pointer(PointerEvent::Down {
        id: 2,
        x,
        y,
        time: 1100,
    });
    assert_eq!(
        runtime
            .pointer(PointerEvent::Up {
                id: 2,
                x: x + 4.,
                y,
                time: 1150
            })
            .actions,
        vec![LayoutAction::Input(Action::Space)]
    );
    runtime.pointer(PointerEvent::Down {
        id: 3,
        x,
        y,
        time: 1200,
    });
    runtime.pointer(PointerEvent::Move {
        id: 3,
        x: x - 60.,
        y,
        time: 1220,
    });
    assert!(
        runtime
            .pointer(PointerEvent::Cancel { id: 3 })
            .actions
            .is_empty()
    );
    assert!(runtime.advance(2000).actions.is_empty());
}

#[test]
fn upward_space_swipe_requests_native_dialog_and_horizontal_motion_stays_cursor_control() {
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        let layout = resolve_layout(request(locale, Page::Letters));
        let index = layout
            .rows
            .iter()
            .flatten()
            .position(|key| key.action == LayoutAction::Input(Action::Space))
            .unwrap();
        let runtime = KeyboardInteraction::new(layout, 411., 59., false, 1.);
        let (x, y) = center(&runtime, index);
        runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        let opened = runtime.pointer(PointerEvent::Move {
            id: 1,
            x: x + 8.,
            y: y - 28.,
            time: 60,
        });
        assert_eq!(opened.actions, vec![LayoutAction::LanguagePicker]);
        assert!(opened.popup.is_none());
        assert!(runtime.advance(500).actions.is_empty());
        let hovered = runtime.pointer(PointerEvent::Move {
            id: 1,
            x: 400.,
            y: y - 40.,
            time: 550,
        });
        assert!(hovered.popup.is_none());
        assert!(hovered.actions.is_empty());
        // The scene owns release selection; interaction must never insert Space.
        assert_eq!(
            runtime
                .pointer(PointerEvent::Up {
                    id: 1,
                    x: 10.,
                    y: y - 40.,
                    time: 600
                })
                .actions,
            vec![]
        );
        runtime.pointer(PointerEvent::Down {
            id: 2,
            x,
            y,
            time: 700,
        });
        assert_eq!(
            runtime
                .pointer(PointerEvent::Move {
                    id: 2,
                    x: x + 36.,
                    y: y - 8.,
                    time: 760
                })
                .actions,
            vec![LayoutAction::MoveTextCursor { delta: 3 }]
        );
        assert!(
            !runtime
                .pointer(PointerEvent::Move {
                    id: 2,
                    x: x + 36.,
                    y: y - 40.,
                    time: 800
                })
                .actions
                .contains(&LayoutAction::LanguagePicker)
        );
        assert!(
            runtime
                .pointer(PointerEvent::Cancel { id: 2 })
                .actions
                .is_empty()
        );
        runtime.pointer(PointerEvent::Down {
            id: 3,
            x,
            y,
            time: 900,
        });
        runtime.pointer(PointerEvent::Move {
            id: 3,
            x,
            y: y - 40.,
            time: 950,
        });
        assert!(
            runtime
                .pointer(PointerEvent::Cancel { id: 3 })
                .actions
                .is_empty()
        );
        assert!(
            runtime
                .pointer(PointerEvent::Up {
                    id: 3,
                    x,
                    y: y - 40.,
                    time: 1000
                })
                .actions
                .is_empty()
        );
    }
}

#[test]
fn japanese_period_choices_are_shared_by_qwerty_gojuon_and_symbols() {
    for arrangement in [Arrangement::Qwerty, Arrangement::Gojuon] {
        for page in [
            Page::Letters,
            Page::Symbols,
            Page::MoreSymbols,
            Page::NumberPad,
        ] {
            let mut request = request("ja-JP", page);
            request.arrangement = arrangement;
            let layout = resolve_layout(request);
            for period in layout
                .rows
                .iter()
                .flatten()
                .filter(|key| input(key) == Some("。"))
            {
                let labels: String = period
                    .alternatives
                    .iter()
                    .map(|choice| choice.label.as_str())
                    .collect();
                assert_eq!(labels, "、？！…・「」");
                assert!(period.alternatives.iter().all(
                    |choice| choice.action == LayoutAction::Input(Action::text(&choice.label))
                ));
            }
        }
    }
}

#[test]
fn adaptive_regions_share_exact_edges_and_match_taps_across_layouts() {
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        for arrangement in [
            Arrangement::Qwerty,
            Arrangement::Dvorak,
            Arrangement::Gojuon,
        ] {
            for page in [
                Page::Letters,
                Page::Symbols,
                Page::MoreSymbols,
                Page::NumberPad,
                Page::Numeric,
                Page::Phone,
            ] {
                let mut config = request(locale, page);
                config.arrangement = arrangement;
                let layout = resolve_layout(config);
                let keys: Vec<_> = layout.rows.iter().flatten().collect();
                for split in [false, true] {
                    for width in [320., 411., 1080.] {
                        let runtime =
                            KeyboardInteraction::new(layout.clone(), width, 59.3, split, 1.);
                        let base = runtime.geometry();
                        for favored in 0..keys.len() {
                            let mut probabilities = vec![0.; keys.len()];
                            probabilities[favored] = 1.;
                            let regions = runtime.set_probabilities(probabilities);
                            for (i, a) in regions
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| keys[*i].style != KeyStyle::Spacer)
                            {
                                assert!(a.bounds.right > a.bounds.left);
                                for (j, b) in regions
                                    .iter()
                                    .enumerate()
                                    .skip(i + 1)
                                    .filter(|(j, _)| keys[*j].style != KeyStyle::Spacer)
                                {
                                    assert!(
                                        a.bounds.right <= b.bounds.left
                                            || b.bounds.right <= a.bounds.left
                                            || a.bounds.bottom <= b.bounds.top
                                            || b.bounds.bottom <= a.bounds.top,
                                        "overlap {locale} {arrangement:?} {page:?} {split} {width}: {i} {j}"
                                    );
                                }
                                for x in [a.bounds.left, a.bounds.right - 0.001] {
                                    let y = (a.bounds.top + a.bounds.bottom) / 2.;
                                    let down = runtime.pointer(PointerEvent::Down {
                                        id: 1,
                                        x,
                                        y,
                                        time: 0,
                                    });
                                    assert_eq!(down.pressed, vec![i as u32]);
                                    runtime.cancel_all();
                                }
                                if i > 0
                                    && base[i - 1].bounds.right == base[i].bounds.left
                                    && base[i - 1].bounds.top == base[i].bounds.top
                                {
                                    assert_eq!(regions[i - 1].bounds.right, a.bounds.left);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn likely_letter_grows_and_geometry_freezes_until_all_fingers_release() {
    let (layout, runtime) = keyboard();
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let e = keys.iter().position(|k| k.label == "e").unwrap();
    let base = runtime.geometry();
    let mut probabilities = vec![0.; keys.len()];
    probabilities[e] = 1.;
    let enlarged = runtime.set_probabilities(probabilities);
    assert!(enlarged[e].bounds.left < base[e].bounds.left);
    assert!(enlarged[e].bounds.right > base[e].bounds.right);
    let x = enlarged[e].bounds.left;
    let y = 20.;
    for id in [1, 2] {
        runtime.pointer(PointerEvent::Down { id, x, y, time: 0 });
    }
    assert_eq!(runtime.set_probabilities(vec![]), enlarged);
    let up = runtime.pointer(PointerEvent::Up {
        id: 1,
        x,
        y,
        time: 1,
    });
    assert!(
        matches!(&up.actions[0], LayoutAction::Input(Action::Text { text, .. }) if text == "e")
    );
    assert_eq!(runtime.set_probabilities(vec![]), enlarged);
    runtime.pointer(PointerEvent::Up {
        id: 2,
        x,
        y,
        time: 2,
    });
    assert_eq!(runtime.set_probabilities(vec![]), base);
    assert_eq!(runtime.set_probabilities(vec![f32::NAN; keys.len()]), base);
}

#[test]
fn adaptive_hit_regions_do_not_move_preview_or_popup_anchors() {
    let (layout, runtime) = keyboard();
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let e = keys.iter().position(|k| k.label == "e").unwrap();
    let r = keys.iter().position(|k| k.label == "r").unwrap();
    let (x, y) = center(&runtime, e);
    let before = runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 0,
    });
    let popup_before = runtime.advance(400).popup.unwrap();
    runtime.cancel_all();
    let mut probabilities = vec![0.; keys.len()];
    probabilities[r] = 1.;
    let base = runtime.geometry();
    let resized = runtime.set_probabilities(probabilities);
    assert_ne!(base[e].bounds, resized[e].bounds);
    let after = runtime.pointer(PointerEvent::Down {
        id: 1,
        x,
        y,
        time: 500,
    });
    assert_eq!(before.previews, after.previews);
    assert_eq!(popup_before, runtime.advance(900).popup.unwrap());
}

#[test]
fn delayed_short_release_cannot_turn_into_an_accent_but_real_holds_still_work() {
    for swipe in [false, true] {
        let (layout, runtime) = keyboard();
        runtime.set_swipe_enabled(swipe);
        let keys: Vec<_> = layout.rows.iter().flatten().collect();
        let n = keys.iter().position(|key| key.label == "n").unwrap();
        let (x, y) = center(&runtime, n);
        runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 1000,
        });
        assert!(runtime.advance(1500).popup.is_some());
        // Timer delivery precedes the queued UP, but the actual contact was 40ms.
        let released = runtime.pointer(PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 1040,
        });
        assert!(released.popup.is_none());
        assert!(released.actions.iter().any(|action| match action {
            LayoutAction::Input(Action::Text { text, .. }) => text == "n",
            LayoutAction::Input(Action::Swipe { strokes }) =>
                strokes.len() == 1
                    && strokes[0].text == "n"
                    && !strokes[0].sliding
                    && strokes[0].finished,
            _ => false,
        }));
        runtime.pointer(PointerEvent::Down {
            id: 2,
            x,
            y,
            time: 2000,
        });
        let popup = runtime.advance(2400).popup.unwrap();
        let expected = popup.items[popup.selected as usize].choice.action.clone();
        let held = runtime.pointer(PointerEvent::Up {
            id: 2,
            x,
            y,
            time: 2450,
        });
        assert_eq!(held.actions, vec![expected]);
    }
}

#[test]
fn queued_slide_recovers_original_stroke_when_timer_overtakes_motion() {
    let (layout, runtime) = keyboard();
    runtime.set_swipe_enabled(true);
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let n = keys.iter().position(|key| key.label == "n").unwrap();
    let a = keys.iter().position(|key| key.label == "a").unwrap();
    let (nx, ny) = center(&runtime, n);
    let (ax, ay) = center(&runtime, a);
    runtime.pointer(PointerEvent::Down {
        id: 1,
        x: nx,
        y: ny,
        time: 1000,
    });
    assert!(runtime.advance(1500).popup.is_some());
    let moved = runtime.pointer(PointerEvent::Move {
        id: 1,
        x: ax,
        y: ay,
        time: 1090,
    });
    assert!(moved.popup.is_none());
    let released = runtime.pointer(PointerEvent::Up {
        id: 1,
        x: ax,
        y: ay,
        time: 1180,
    });
    let stroke = released
        .actions
        .iter()
        .find_map(|action| match action {
            LayoutAction::Input(Action::Swipe { strokes }) => strokes.first(),
            _ => None,
        })
        .unwrap();
    assert!(stroke.sliding && stroke.finished);
    assert_eq!(
        (
            stroke.points[0].x,
            stroke.points[0].y,
            stroke.points[0].time
        ),
        (nx, ny, 1000)
    );
    assert_eq!(
        (
            stroke.points.last().unwrap().x,
            stroke.points.last().unwrap().y
        ),
        (ax, ay)
    );
}

#[test]
fn smoothed_pairwise_model_uses_context_without_amplifying_tiny_priors() {
    let (_, runtime) = keyboard();
    let base = runtime.geometry();
    let mut probabilities = vec![0.; base.len()];
    probabilities[0] = 0.01;
    probabilities[1] = 0.03;
    let first = runtime.set_probabilities(probabilities.clone());
    let max_shift = COMPACT_KEYCAP_HORIZONTAL_INSET_DP;
    assert!((first[0].bounds.right - (base[0].bounds.right - max_shift / 3.)).abs() < 0.0001);
    assert_eq!(first[0].bounds.right, first[1].bounds.left);
    probabilities[2] = 1.;
    assert_eq!(
        runtime.set_probabilities(probabilities.clone())[0],
        first[0]
    );
    probabilities[0] = 0.1;
    probabilities[1] = 0.3;
    assert!(
        runtime.set_probabilities(probabilities.clone())[0]
            .bounds
            .right
            < first[0].bounds.right
    );
    probabilities[0] = 0.3;
    probabilities[1] = 0.1;
    assert!(runtime.set_probabilities(probabilities)[0].bounds.right > base[0].bounds.right);
    let mut tiny = vec![0.; base.len()];
    tiny[0] = 0.000001;
    assert!((runtime.set_probabilities(tiny)[0].bounds.right - base[0].bounds.right).abs() < 0.001);
}

#[test]
fn edge_taps_use_frozen_context_and_latest_queued_prediction_applies_on_lift() {
    let (layout, runtime) = keyboard();
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let e = keys.iter().position(|key| key.label == "e").unwrap();
    let base = runtime.geometry();
    let x = base[e].bounds.right + COMPACT_KEYCAP_HORIZONTAL_INSET_DP * 0.5;
    let y = (base[e].bounds.top + base[e].bounds.bottom) / 2.;
    let mut likely_e = vec![0.; keys.len()];
    likely_e[e] = 0.8;
    runtime.set_probabilities(likely_e);
    assert_eq!(
        runtime
            .pointer(PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 1
            })
            .pressed,
        vec![e as u32]
    );
    // A newer prediction arrives while E is down; it must not change this tap.
    let mut likely_r = vec![0.; keys.len()];
    likely_r[e + 1] = 0.8;
    runtime.update_probabilities(likely_r.clone());
    assert!(runtime.geometry()[e].bounds.right > x);
    let lifted = runtime.pointer(PointerEvent::Up {
        id: 1,
        x,
        y,
        time: 10,
    });
    assert!(
        matches!(&lifted.actions[0], LayoutAction::Input(Action::Text { text, .. }) if text == "e")
    );
    assert!(runtime.geometry()[e].bounds.right < base[e].bounds.right);
    assert_eq!(runtime.geometry(), runtime.set_probabilities(likely_r));
}

#[test]
fn hit_regions_preserve_entire_visible_caps_even_with_mixed_widths() {
    let mut layout = resolve_layout(request("en-US", Page::Letters));
    layout.rows[0][0].width = 0.7;
    layout.rows[0][1].width = 1.6;
    for width in [320., 411., 1080.] {
        for density in [1., 1.5, 2.625, 3.5] {
            for split in [false, true] {
                let runtime = KeyboardInteraction::new(layout.clone(), width, 59., split, density);
                let base = runtime.geometry();
                for parity in [0, 1] {
                    // Both neighbors can be more likely than the key between them.
                    let probabilities = (0..base.len())
                        .map(|i| if i % 2 == parity { 1. } else { 0. })
                        .collect();
                    let resized = runtime.set_probabilities(probabilities);
                    for (hit, cap) in resized.iter().zip(&base) {
                        let margin = COMPACT_KEYCAP_HORIZONTAL_INSET_DP * density;
                        let visible_left = cap.bounds.left + margin;
                        let visible_right = cap.bounds.right - margin;
                        assert!(hit.bounds.left <= visible_left);
                        assert!(hit.bounds.right >= visible_right);
                        assert_eq!(hit.bounds.top, cap.bounds.top);
                        assert_eq!(hit.bounds.bottom, cap.bounds.bottom);
                        if layout
                            .rows
                            .iter()
                            .flatten()
                            .nth(cap.index as usize)
                            .unwrap()
                            .style
                            != KeyStyle::Spacer
                        {
                            for x in [visible_left, visible_right - 0.001] {
                                for y in [cap.bounds.top + 0.001, cap.bounds.bottom - 0.001] {
                                    assert_eq!(
                                        runtime
                                            .pointer(PointerEvent::Down {
                                                id: 1,
                                                x,
                                                y,
                                                time: 0
                                            })
                                            .pressed,
                                        vec![cap.index],
                                        "a painted key must keep its tap at {x}, {y}"
                                    );
                                    runtime.cancel_all();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn adaptive_borders_use_painted_padding_instead_of_a_fraction_of_key_width() {
    let layout = resolve_layout(request("en-US", Page::Letters));
    for density in [1., 2.625] {
        for inset_dp in [0., 2.2, COMPACT_KEYCAP_HORIZONTAL_INSET_DP, 5., 6.] {
            let inset = inset_dp * density;
            let runtime = KeyboardInteraction::new(
                layout.clone(),
                411. * density,
                59. * density,
                false,
                density,
            )
            .with_keycap_inset(inset);
            let base = runtime.geometry();
            for favored in [0, 1] {
                let mut priors = vec![0.; base.len()];
                priors[favored] = 1.;
                let regions = runtime.set_probabilities(priors);
                let edge = regions[0].bounds.right;
                assert!((edge - base[0].bounds.right).abs() <= inset);
                assert_eq!(edge, regions[1].bounds.left);
                for index in [0, 1] {
                    let cap = base[index].bounds;
                    for x in [cap.left + inset, cap.right - inset - 0.001] {
                        let y = (cap.top + cap.bottom) / 2.;
                        assert_eq!(
                            runtime
                                .pointer(PointerEvent::Down {
                                    id: 1,
                                    x,
                                    y,
                                    time: 0
                                })
                                .pressed,
                            vec![index as u32]
                        );
                        let up = runtime.pointer(PointerEvent::Up {
                            id: 1,
                            x,
                            y,
                            time: 1,
                        });
                        assert!(
                            matches!(&up.actions[..], [LayoutAction::Input(Action::Text { text, .. })]
                            if text == &layout.rows[0][index].label)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn numeric_editor_has_equal_columns_and_direct_punctuation() {
    for editor in [EditorKind::Number, EditorKind::DateTime] {
        let mut config = request("en-US", Page::Letters);
        config.editor = editor;
        let layout = resolve_layout(config);
        assert_eq!(layout.rows.len(), 4);
        for row in &layout.rows {
            assert_eq!(row.len(), 4);
            assert!(row.iter().all(|key| key.width == 2.5 && key.capsule));
        }
        assert_eq!(
            layout.rows[0].iter().filter_map(input).collect::<String>(),
            "123-"
        );
        assert_eq!(
            layout.rows[1].iter().filter_map(input).collect::<String>(),
            if editor == EditorKind::DateTime {
                "456/"
            } else {
                "456"
            }
        );
        assert_eq!(
            layout.rows[2].iter().filter_map(input).collect::<String>(),
            "789"
        );
        assert_eq!(
            layout.rows[3].iter().filter_map(input).collect::<String>(),
            if editor == EditorKind::DateTime {
                ":0."
            } else {
                ",0."
            }
        );
        if editor == EditorKind::Number {
            assert_eq!(layout.rows[1][3].action, LayoutAction::Input(Action::Space));
            assert_eq!(layout.rows[1][3].style, KeyStyle::Accent);
        }
        assert_eq!(
            layout.rows[2][3].action,
            LayoutAction::Input(Action::Delete)
        );
        assert_eq!(layout.rows[3][3].action, LayoutAction::Input(Action::Enter));
        // Rendered columns and actual taps must agree, including function keys.
        let interaction = KeyboardInteraction::new(layout.clone(), 400., 60., false, 1.);
        for (index, key) in layout.rows.iter().flatten().enumerate() {
            let x = (index % 4) as f32 * 100. + 50.;
            let y = (index / 4) as f32 * 60. + 30.;
            let mut actions = interaction
                .pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: index as u64 * 100,
                })
                .actions;
            actions.extend(
                interaction
                    .pointer(PointerEvent::Up {
                        id: 1,
                        x,
                        y,
                        time: index as u64 * 100 + 50,
                    })
                    .actions,
            );
            assert!(
                actions.iter().any(|action| match (action, &key.action) {
                    (
                        LayoutAction::Input(Action::Text { text: a, .. }),
                        LayoutAction::Input(Action::Text { text: b, .. }),
                    ) => a == b,
                    (a, b) => a == b,
                }),
                "key {}: {actions:?}",
                key.description
            );
        }
    }
}

#[test]
fn phone_keys_keep_dialling_hints_and_international_prefix() {
    let mut config = request("en-US", Page::Letters);
    config.editor = EditorKind::Phone;
    let layout = resolve_layout(config);
    assert_eq!(
        layout.rows[3].iter().filter_map(input).collect::<String>(),
        "*0#"
    );
    for (digit, letters) in [
        ("2", "ABC"),
        ("3", "DEF"),
        ("4", "GHI"),
        ("5", "JKL"),
        ("6", "MNO"),
        ("7", "PQRS"),
        ("8", "TUV"),
        ("9", "WXYZ"),
        ("0", "+"),
    ] {
        let key = layout
            .rows
            .iter()
            .flatten()
            .find(|key| input(key) == Some(digit))
            .unwrap();
        assert_eq!(key.hint, letters);
        assert_eq!(key.width, 2.5);
        assert!(key.capsule);
    }
    assert!(
        layout.rows[3][1]
            .alternatives
            .iter()
            .any(|alt| alt.action == LayoutAction::Input(Action::text("+")))
    );
    assert!(
        layout.rows[3][0]
            .alternatives
            .iter()
            .any(|alt| alt.action == LayoutAction::Input(Action::text(",")))
    );
    assert!(
        layout.rows[3][0]
            .alternatives
            .iter()
            .any(|alt| alt.action == LayoutAction::Input(Action::text(";")))
    );
}

#[test]
fn password_letters_and_symbols_use_english_from_every_language() {
    for locale in ["ja-JP", "zh-CN", "en-US"] {
        for page in [Page::Letters, Page::Symbols, Page::MoreSymbols] {
            let mut config = request(locale, page);
            config.editor = EditorKind::Password;
            config.arrangement = Arrangement::Gojuon;
            let layout = resolve_layout(config);
            assert_eq!(layout.locale.to_string(), "en-US");
            let english = resolve_layout(request("en-US", page));
            assert_eq!(
                layout
                    .rows
                    .iter()
                    .flatten()
                    .filter_map(input)
                    .collect::<Vec<_>>(),
                english
                    .rows
                    .iter()
                    .flatten()
                    .filter_map(input)
                    .collect::<Vec<_>>()
            );
            if page == Page::Letters {
                assert!(
                    layout
                        .rows
                        .iter()
                        .flatten()
                        .filter_map(input)
                        .all(str::is_ascii)
                );
                assert_eq!(
                    layout.rows[0].iter().filter_map(input).collect::<String>(),
                    "qwertyuiop"
                );
            }
        }
    }
}

#[test]
fn datetime_layout_exposes_date_and_time_separators_without_a_symbol_page() {
    let mut config = request("en-US", Page::Letters);
    config.editor = EditorKind::DateTime;
    let layout = resolve_layout(config);
    let keys: Vec<_> = layout.rows.iter().flatten().filter_map(input).collect();
    for text in ["0", "1", "9", "-", "/", ":", "."] {
        assert!(keys.contains(&text), "date/time editors need {text}");
    }
    assert!(
        keys.iter()
            .all(|text| !text.chars().any(char::is_alphabetic))
    );
}

#[test]
fn large_script_menus_wrap_keep_readable_targets_and_preserve_held_default() {
    for width in [240., 280., 393., 411., 800.] {
        let mut definition = resolve_layout(LayoutRequest {
            locale: "he-IL".parse().unwrap(),
            arrangement: Arrangement::Qwerty,
            page: Page::Letters,
            uppercase: false,
            editor: EditorKind::Text,
        });
        let first = &mut definition.rows[0][0];
        first.alternatives = (0..27)
            .map(|i| Alternative {
                label: i.to_string(),
                action: LayoutAction::Input(Action::text(i.to_string())),
            })
            .collect();
        let runtime = KeyboardInteraction::new(definition, width, 50., false, 1.);
        let b = runtime.geometry()[0].bounds;
        let (x, y) = ((b.left + b.right) / 2., (b.top + b.bottom) / 2.);
        runtime.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        let popup = runtime.advance(400).popup.unwrap();
        assert!(popup.bounds.bottom - popup.bounds.top > 60.);
        assert!(
            popup.bounds.top >= -64.
                && popup.bounds.left >= 0.
                && popup.bounds.right <= width + 0.01
        );
        assert!(
            popup
                .items
                .iter()
                .all(|i| i.bounds.right - i.bounds.left >= 39.99
                    && i.bounds.bottom - i.bounds.top >= 39.99)
        );
        let released = runtime.pointer(PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 410,
        });
        assert_eq!(
            released.actions,
            vec![LayoutAction::Input(Action::text("0"))]
        );
        for item in &popup.items {
            runtime.pointer(PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 1000,
            });
            runtime.advance(1400);
            let x = (item.bounds.left + item.bounds.right) / 2.;
            let y = (item.bounds.top + item.bounds.bottom) / 2.;
            let out = runtime.pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 1500,
            });
            assert_eq!(out.actions, vec![item.choice.action.clone()]);
        }
    }
}
