use super::*;

#[test]
fn emoji_search_preserves_grid_and_adds_only_a_result_strip() {
    let mut scene = Scene::new(config(), 411.);
    let original = scene.frame;
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::SearchEmoji);
    assert_eq!(scene.frame.grid_height, original.grid_height);
    assert_eq!(scene.frame.height, original.height + 44.);
    assert_eq!(scene.frame.grid_top, original.grid_top + 44.);
    assert!(!scene.key_nodes().is_empty());
    let g = scene.geometry[0].bounds;
    let x = (g.left + g.right) / 2. + scene.frame.grid_left;
    let y = (g.top + g.bottom) / 2. + scene.frame.grid_top;
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 1,
        },
        1,
    );
    let events = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 2,
        },
        2,
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Notification::Layout(_) | Notification::Swipe(..)))
    );
    assert!(!scene.emoji_picker.view().query.is_empty());
    scene.command(UiCommand::BrowseEmoji);
    assert!(scene.key_nodes().is_empty());
    assert_eq!(scene.frame.height, original.height);
}
#[test]
fn picker_queries_are_native_and_isolated_from_host_and_survive_surface_recovery() {
    let host = Arc::new(ime_engine::SharedInputEngine::new(None).unwrap());
    host.request(ime_engine::Request::Start {
        language: ime_core::Language::Latin,
        session: ime_core::Session {
            generation: 10,
            ..Default::default()
        },
    })
    .unwrap();
    host.request(ime_engine::Request::Input {
        action: Action::text("keep"),
    })
    .unwrap();
    let mut scene = Scene::new(config(), 411.);
    scene.emoji_picker.attach(host.clone());
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::SearchEmoji);
    assert!(scene.query_layout(&LayoutAction::Input(Action::text("rocket"))));
    assert_eq!(scene.emoji_picker.view().query, "rocket");
    assert_eq!(scene.emoji_picker.view().items[0].text, "🚀");
    scene.command(UiCommand::SearchEmoji);
    assert!(scene.emoji_searching(), "Focusing the query is idempotent");
    let picker = scene.emoji_picker.clone();
    let mut restored = Scene::new(config(), 411.);
    restored.emoji_picker = picker;
    restored.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    assert_eq!(restored.snapshot().emoji.query, "rocket");
    assert!(restored.emoji_searching());
    restored.command(UiCommand::BrowseEmoji);
    assert_eq!(restored.emoji_picker.view().query, "rocket");
    let events = restored.command(UiCommand::SelectEmoji {
        text: "🚀".into()
    });
    let token = events
        .into_iter()
        .find_map(|n| {
            if let Notification::Swipe(token, _) = n {
                Some(token)
            } else {
                None
            }
        })
        .unwrap();
    let update = process_native_editor_input(token, host, 10).unwrap();
    assert!(
        update
            .operations
            .iter()
            .any(|op| matches!(op,ime_core::Operation::Commit{text} if text=="keep"))
    );
    assert!(
        matches!(update.operations.last(),Some(ime_core::Operation::Commit{text}) if text=="🚀")
    );
    restored.command(UiCommand::ClearEmojiSearch);
    assert!(restored.emoji_picker.view().query.is_empty());
    restored.content(SurfaceContent::default());
    assert!(!restored.emoji_searching());
}

#[test]
fn emoji_sections_share_one_continuous_grid_and_category_navigation() {
    let host = Arc::new(ime_engine::SharedInputEngine::new(None).unwrap());
    let mut scene = Scene::new(config(), 411.);
    scene.emoji_picker.attach(host);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    let view = scene.emoji_picker.view();
    assert_eq!(view.sections.len(), 10);
    assert!(
        view.sections
            .windows(2)
            .all(|pair| pair[0].end == pair[1].start)
    );
    assert_eq!(view.sections.last().unwrap().end, view.items.len());
    let layout = crate::emoji::EmojiLayout::new(scene.frame, 1., 1.);
    let sections = layout.sections(&view, 1.);
    assert!(
        sections
            .windows(2)
            .all(|pair| pair[0].cells.bottom < pair[1].heading.top)
    );
    scene.panel_limit = sections.last().unwrap().cells.bottom - layout.grid.bottom;
    scene.command(UiCommand::EmojiCategory {
        name: "FOOD".into(),
    });
    assert!(scene.panel_scroll > 0.);
    assert_eq!(scene.emoji_picker.view().items.len(), view.items.len());
    assert_eq!(scene.emoji_picker.view().category, "FOOD");
    scene.command(UiCommand::SearchEmoji);
    scene.local_input(Action::text("rocket"));
    assert_eq!(scene.emoji_picker.view().sections.len(), 1);
    assert_eq!(scene.emoji_picker.view().items[0].text, "🚀");
}
#[test]
fn cursor_drag_uses_the_writing_direction_without_changing_input_actions() {
    for (locale, expected) in [("en-US", -1), ("he-IL", 1), ("ar-SA", 1), ("hi-IN", -1)] {
        let mut c = config();
        c.request.locale = locale.parse().unwrap();
        let scene = Scene::new(c, 411.);
        assert!(
            matches!(scene.layout_notification(LayoutAction::MoveTextCursor{delta:-1}),Notification::Layout(LayoutAction::MoveTextCursor{delta}) if delta==expected)
        );
        assert!(matches!(
            scene.layout_notification(LayoutAction::Input(Action::text("a"))),
            Notification::Layout(LayoutAction::Input(_))
        ));
    }
}
#[test]
fn content_transitions_retire_hit_targets_and_reject_inflight_frames() {
    let mut scene = Scene::new(config(), 411.);
    let snapshot = scene.snapshot();
    assert!(scene.matches_snapshot(&snapshot));
    let mut builder = crate::ui::ControlFrameBuilder::default();
    builder.begin(0., 0.);
    builder.register(
        6000,
        &UiCommand::SearchEmoji,
        crate::ui::UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 48.,
            bottom: 48.,
        }),
        true,
    );
    scene.install_controls(builder.finish(), vec![node(6000, UiCommand::SearchEmoji)]);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    assert!(scene.controls.by_node(6000).is_none());
    assert!(scene.ui_hit(20., 20.).is_none());
    assert!(
        !scene.matches_snapshot(&snapshot),
        "Old pixels and controls must be rejected together"
    );
    let snapshot = scene.snapshot();
    scene.panel_scroll = 4.;
    assert!(!scene.matches_snapshot(&snapshot));
}
#[test]
fn accessibility_scroll_targets_the_controls_own_layer() {
    let mut scene = Scene::new(config(), 411.);
    let mut builder = crate::ui::ControlFrameBuilder::default();
    builder.begin(0., 0.);
    builder.push_layer(crate::ui::ScrollLayer::Candidates);
    builder.register(
        70000,
        &UiCommand::SearchEmoji,
        crate::ui::UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 48.,
            bottom: 48.,
        }),
        true,
    );
    let mut entry = node(70000, UiCommand::SearchEmoji);
    entry.0.scrollable = true;
    scene.install_controls(builder.finish(), vec![entry]);
    scene.candidate_limit = 1000.;
    scene.panel_limit = 1000.;
    assert!(scene.scroll_control(70000, true));
    assert!(scene.candidate_scroll > 0.);
    assert_eq!(scene.panel_scroll, 0.);
    assert!(scene.scroll_control(70000, false));
    assert_eq!(scene.candidate_scroll, 0.);
    assert!(!scene.scroll_control(6300, true));
}
#[test]
fn search_owns_symbols_shift_and_hardware_text_even_in_a_numeric_host() {
    let mut c = config();
    c.request.editor = ime_core::EditorKind::Number;
    c.request.page = ime_layout::Page::Numeric;
    let mut scene = Scene::new(c, 411.);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::SearchEmoji);
    assert!(scene.key_nodes().iter().any(|node| node.label == "q"));
    assert!(scene.query_layout(&LayoutAction::Page(ime_layout::Page::Symbols)));
    assert!(scene.emoji_searching());
    assert_eq!(
        scene.snapshot().config.request.page,
        ime_layout::Page::Symbols
    );
    scene.query_layout(&LayoutAction::Page(ime_layout::Page::Letters));
    scene.query_layout(&LayoutAction::Shift);
    assert!(scene.key_nodes().iter().any(|node| node.text == "Q"));
    assert!(scene.local_input(Action::text("ROCKET")));
    assert_eq!(scene.emoji_picker.view().query, "ROCKET");
    scene.query_layout(&LayoutAction::Page(ime_layout::Page::Symbols));
    scene.content(SurfaceContent::default());
    assert_eq!(scene.layout.rows, native_layout(&scene.config, 411.).rows);
    assert_eq!(
        scene.snapshot().config.request.editor,
        ime_core::EditorKind::Number
    );
}
#[test]
fn emoji_query_shift_is_one_shot_and_double_tap_locks_until_toggled() {
    let mut scene = Scene::new(config(), 411.);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::SearchEmoji);
    scene.last_frame = 100;
    scene.query_layout(&LayoutAction::Shift);
    assert_eq!(scene.emoji_picker.view().shift, 1);
    scene.local_input(Action::text("A"));
    assert_eq!(scene.emoji_picker.view().shift, 0);
    scene.last_frame = 200;
    scene.query_layout(&LayoutAction::Shift);
    scene.last_frame = 300;
    scene.query_layout(&LayoutAction::Shift);
    assert_eq!(scene.emoji_picker.view().shift, 2);
    scene.local_input(Action::text("B"));
    assert_eq!(scene.emoji_picker.view().shift, 2);
    scene.query_layout(&LayoutAction::Shift);
    assert_eq!(scene.emoji_picker.view().shift, 0);
}
#[test]
fn emoji_layout_has_disjoint_regions_and_bounded_glyphs_on_small_and_large_screens() {
    for (width, height, scale, font) in [
        (320, 700, 0.7, 2.0),
        (411, 891, 1.0, 1.0),
        (891, 411, 0.75, 1.5),
        (800, 1280, 1.4, 2.0),
    ] {
        let mut c = config();
        c.style.screen_width_dp = width;
        c.style.screen_height_dp = height;
        c.style.height_scale = scale;
        c.style.font_scale = font;
        let scene = Scene::new(c, width as f32);
        let layout = crate::emoji::EmojiLayout::new(scene.frame, 1., font);
        assert!(layout.header.bottom <= layout.grid.top);
        assert!(layout.categories.bottom <= layout.grid.top);
        assert!(layout.search.right <= layout.categories.left);
        assert!(layout.grid.bottom <= layout.footer.top);
        assert!(layout.grid.bottom > layout.grid.top);
        assert!(layout.cell_height >= layout.glyph_size + 12.);
        let cells = flow_layout(
            layout.grid,
            &vec![(layout.cell_width, layout.cell_height); 100],
            true,
            0.,
            0.,
        );
        assert!(
            cells
                .iter()
                .all(|cell| cell.left >= 0. && cell.right <= width as f32 + 0.01)
        );
        for pair in cells.windows(2) {
            assert!(pair[0].right <= pair[1].left + 0.01 || pair[0].bottom <= pair[1].top + 0.01);
        }
    }
}
#[test]
fn decoder_rebase_preserves_held_cursor_contact_until_session_changes() {
    let mut scene = Scene::new(config(), 411.);
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|key| key.action == LayoutAction::Input(Action::Space))
        .unwrap();
    let b = scene.geometry[index].bounds;
    let x = (b.left + b.right) / 2.;
    let y = (b.top + b.bottom) / 2.;
    scene.pointer(
        PointerEvent::Down {
            id: 71,
            x,
            y,
            time: 10,
        },
        10,
    );
    let mut next = config();
    next.editor_generation = 11;
    let notifications = scene.configure(next.clone(), 411.);
    let token = notifications
        .iter()
        .find_map(|n| {
            if let Notification::EngineConfiguration(token) = n {
                Some(*token)
            } else {
                None
            }
        })
        .expect("new-generation geometry token");
    assert_eq!(inputs().lock().unwrap().get(&token).unwrap().generation, 11);
    assert!(scene.touch.pressed.contains(&(index as u32)));
    let events = scene.pointer(
        PointerEvent::Move {
            id: 71,
            x: x - 37.,
            y,
            time: 70,
        },
        70,
    );
    assert!(events.iter().any(|event|matches!(event,Notification::Layout(LayoutAction::MoveTextCursor{delta}) if *delta<0)));
    next.session += 1;
    scene.configure(next, 411.);
    assert!(scene.touch.pressed.is_empty());
}
#[test]
fn modal_opening_hides_and_blocks_underlying_controls_until_dismissed() {
    let mut scene = Scene::new(config(), 411.);
    scene.ui_nodes.push(node(9999, UiCommand::Voice));
    let g = scene.geometry[0].bounds;
    scene.pointer(
        PointerEvent::Down {
            id: 99,
            x: (g.left + g.right) / 2.,
            y: (g.top + g.bottom) / 2.,
            time: 0,
        },
        0,
    );
    scene.command(UiCommand::JapaneseModes);
    assert!(scene.touch.pressed.is_empty());
    assert!(scene.ui_nodes.is_empty());
    assert!(scene.key_nodes().is_empty());
    assert!(scene.activate(1, false).is_empty());
    scene.screen_pointer(
        PointerEvent::Down {
            id: 4,
            x: 400.,
            y: 70.,
            time: 1,
        },
        1,
    );
    let events = scene.screen_pointer(
        PointerEvent::Up {
            id: 4,
            x: 400.,
            y: 70.,
            time: 2,
        },
        2,
    );
    assert!(!events.iter().any(|e| matches!(
        e,
        Notification::Layout(_) | Notification::Ui(UiCommand::Voice)
    )));
    assert!(!scene.modal());
    assert!(!scene.key_nodes().is_empty());
}
#[test]
fn clipboard_selection_supports_pin_and_clears_after_action() {
    let mut scene = Scene::new(config(), 411.);
    scene.content(SurfaceContent {
        panel: Panel::Clipboard,
        clipboard_enabled: true,
        clipboard: vec![SurfaceClipboard {
            id: "a".into(),
            text: "hola".into(),
            created_at: 1,
            pinned: false,
        }],
        ..Default::default()
    });
    scene.ui_nodes.push(node(
        4100,
        UiCommand::PasteClipboard {
            text: "hola".into(),
        },
    ));
    scene.activate(4100, true);
    assert_eq!(scene.selected_clipboard, vec!["a"]);
    let events = scene.command(UiCommand::PinClipboard {
        ids: vec!["a".into()],
        pinned: true,
    });
    assert!(scene.selected_clipboard.is_empty());
    assert!(events.iter().any(|e| matches!(
        e,
        Notification::Ui(UiCommand::PinClipboard { pinned: true, .. })
    )));
}
#[test]
fn composing_clauses_resize_native_frame_without_rebuilding_geometry() {
    let mut scene = Scene::new(config(), 411.);
    let frame = scene.frame;
    let geometry = scene.geometry.clone();
    let composition = ime_core::Composition {
        text: "日本語".into(),
        reading: "にほんご".into(),
        cursor: 9,
        clauses: vec![
            ime_core::ClauseRange { start: 0, end: 6 },
            ime_core::ClauseRange { start: 6, end: 9 },
        ],
        selected_clause: 1,
    };
    assert!(scene.engine_update(
        100,
        Arc::new(ime_core::Update {
            generation: 10,
            composition,
            ..Default::default()
        })
    ));
    assert_eq!(scene.frame.clause_height, 32.);
    assert_eq!(scene.frame.grid_top, frame.grid_top + 32.);
    assert!(Arc::ptr_eq(&geometry, &scene.geometry));
    scene.engine_update(
        101,
        Arc::new(ime_core::Update {
            generation: 10,
            ..Default::default()
        }),
    );
    assert_eq!(scene.frame.height, frame.height);
    let mut query = config();
    query.editor_generation = -123;
    scene.configure(query, 411.);
    assert!(!scene.engine_update(
        102,
        Arc::new(ime_core::Update {
            generation: 10,
            ..Default::default()
        })
    ));
    assert!(scene.engine_update(
        1,
        Arc::new(ime_core::Update {
            generation: -123,
            ..Default::default()
        })
    ));
}
#[test]
fn script_modes_use_native_tokens_and_stale_query_tokens_cannot_edit_host() {
    let mut scene = Scene::new(config(), 411.);
    let engine = Arc::new(ime_engine::SharedInputEngine::new(None).unwrap());
    for choice in ime_layout::japanese::japanese_modes() {
        let LayoutAction::Input(action) = choice.action else {
            panic!("mode action")
        };
        let events = scene.command(UiCommand::NativeAction { action });
        let token = events
            .into_iter()
            .find_map(|e| match e {
                Notification::Swipe(token, _) => Some(token),
                _ => None,
            })
            .expect("native action token");
        let update = process_native_editor_input(token, engine.clone(), -5).unwrap();
        assert_eq!(update.generation, -5);
        assert!(update.operations.is_empty());
    }
}
#[test]
fn interactive_alternatives_stay_inside_the_ime_window_including_top_row_marks() {
    for (locale, label) in [
        ("en-US", "e"),
        ("he-IL", "ק"),
        ("ar-SA", "."),
        ("hi-IN", "."),
    ] {
        let mut c = config();
        c.request.locale = locale.parse().unwrap();
        let mut scene = Scene::new(c, 393.);
        let index = scene
            .layout
            .rows
            .iter()
            .flatten()
            .position(|k| k.label == label)
            .unwrap();
        scene.activate(index as u32 + 1, true);
        assert!(scene.touch.popup.is_some());
        for node in scene.key_nodes() {
            assert!(
                node.top >= scene.frame.margin && node.bottom <= scene.frame.height,
                "{locale}/{label}: {node:?}"
            );
            assert!(node.left >= 0. && node.right <= scene.frame.width);
        }
    }
}
#[test]
fn held_key_palette_owns_toolbar_overlap_and_hides_underlying_accessibility() {
    let mut scene = Scene::new(config(), 411.);
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.label == "e")
        .unwrap();
    let b = scene.geometry[index].bounds;
    let x = (b.left + b.right) / 2. + scene.frame.grid_left;
    let y = (b.top + b.bottom) / 2. + scene.frame.grid_top;
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        },
        0,
    );
    scene.timers(400);
    let choice = scene
        .touch
        .popup
        .as_ref()
        .unwrap()
        .items
        .last()
        .unwrap()
        .clone();
    let mut target = choice.bounds;
    target.left += scene.frame.grid_left;
    target.right += scene.frame.grid_left;
    target.top += scene.frame.grid_top;
    target.bottom += scene.frame.grid_top;
    let x = (target.left + target.right) / 2.;
    let y = (target.top + target.bottom) / 2.;
    let mut builder = crate::ui::ControlFrameBuilder::default();
    builder.begin(0., 0.);
    builder.register(
        1000,
        &UiCommand::Tools,
        crate::ui::UiShape::Rect(target),
        true,
    );
    scene.install_controls(builder.finish(), vec![node(1000, UiCommand::Tools)]);
    assert!(
        scene
            .semantic_snapshot()
            .nodes
            .iter()
            .all(|n| n.id >= 110000)
    );
    assert!(scene.activate(1000, false).is_empty());
    assert!(
        scene
            .screen_pointer(
                PointerEvent::Down {
                    id: 2,
                    x,
                    y,
                    time: 410
                },
                410
            )
            .is_empty()
    );
    scene.screen_pointer(
        PointerEvent::Up {
            id: 2,
            x,
            y,
            time: 420,
        },
        420,
    );
    assert!(scene.touch.popup.is_some());
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y,
            time: 430,
        },
        430,
    );
    let result = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 440,
        },
        440,
    );
    assert!(
        result
            .iter()
            .any(|n| matches!(n,Notification::Layout(action) if action==&choice.choice.action))
    );
    assert!(scene.touch.popup.is_none());
    assert_eq!(scene.content.panel, Panel::Keys);
}
#[test]
fn accessible_alternatives_hide_base_keys_and_commit_selected_choice() {
    let mut scene = Scene::new(config(), 411.);
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.label == "e")
        .unwrap();
    scene.activate(index as u32 + 1, true);
    let nodes = scene.key_nodes();
    assert!(!nodes.is_empty());
    assert!(nodes.iter().all(|n| n.id >= 110000 && !n.label.is_empty()));
    let selected = nodes.iter().find(|n| n.text != "e").unwrap();
    let id = selected.id;
    let label = selected.text.clone();
    let events = scene.activate(id, false);
    assert!(events.iter().any(|e|matches!(e,Notification::Layout(LayoutAction::Input(Action::Text{text,..})) if text==&label)));
    assert!(scene.touch.popup.is_none());
    assert!(scene.touch.pressed.is_empty());
}
