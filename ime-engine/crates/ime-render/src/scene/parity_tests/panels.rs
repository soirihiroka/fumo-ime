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
fn portrait_search_separates_scrollable_results_from_private_word_choices() {
    let mut c = config();
    c.style.viewport_height = 891.;
    let mut scene = Scene::new(c, 393.);
    scene
        .emoji_picker
        .attach(Arc::new(ime_engine::SharedInputEngine::new(None).unwrap()));
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::SearchEmoji);
    let empty = scene.emoji_picker.view();
    let layout = crate::emoji::EmojiLayout::for_picker(scene.frame, &scene.config.style, &empty);
    let grid = crate::emoji::SearchGrid::new(scene.frame, 1., layout.cell_width);
    assert_eq!(grid.rows, 2);
    assert_eq!(grid.area.bottom, layout.header.top);
    assert_eq!(
        layout.header.bottom,
        scene.frame.grid_top - scene.frame.toolbar_height
    );
    assert_eq!(grid.cell(0, 0.).bottom, grid.cell(1, 0.).top);
    assert_eq!(grid.cell(0, 0.).right, grid.cell(2, 0.).left);
    for n in [1, 13, 22, 39] {
        let last = grid.cell(n - 1, grid.limit(n));
        assert!(last.right <= grid.area.right + 0.01);
        assert!(last.bottom <= grid.area.bottom);
    }
    assert!(empty.items.len() >= 16 && empty.items.len() < 100);
    for key in ["h", "e", "a", "r"] {
        assert!(scene.local_input(Action::text(key)));
    }
    let view = scene.emoji_picker.view();
    assert_eq!(view.query, "hear");
    assert_eq!(scene.picker_motion.results.value, 0.);
    assert!(scene.animate_picker(1., 1.));
    assert!(scene.picker_motion.results.value > 0. && scene.picker_motion.results.value < 0.5);
    scene.animate_picker(0.016, 0.);
    assert_eq!(scene.picker_motion.results.value, 1.);
    let choice = view
        .update
        .candidates
        .iter()
        .find(|c| c.text != "hear" && !ime_emoji::is_emoji(&c.text))
        .unwrap_or_else(|| panic!("missing completions {:?}", view.update.candidates));
    let command = UiCommand::SelectEmojiQueryCandidate {
        id: choice.id.clone(),
    };
    scene.panel_scroll = 80.;
    scene.candidate_scroll = 20.;
    let notices = scene.command(command.clone());
    assert!(notices.iter().all(|n| matches!(n, Notification::Dirty)));
    assert_eq!(scene.emoji_picker.view().query, choice.text);
    assert_eq!((scene.panel_scroll, scene.candidate_scroll), (0., 0.));
    scene.command(UiCommand::BrowseEmoji);
    scene.content(SurfaceContent::default());
    assert!(
        scene
            .command(command)
            .iter()
            .all(|n| matches!(n, Notification::Dirty))
    );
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
    let layout = crate::emoji::EmojiLayout::new(scene.frame, &scene.config.style);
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
    assert!(scene.animate(1));
    assert!(scene.panel_scroll > 0.);
    let start = scene.panel_scroll;
    assert!(scene.animate(17));
    assert!(scene.panel_scroll > start);
    assert!((0.0..1.0).contains(&scene.picker_motion.categories.value));
    assert!(scene.picker_motion.indicator.value > 0.);
    for n in 2..60 {
        scene.animate(1 + n * 16);
    }
    assert!(!scene.animate(1000));
    assert_eq!(scene.picker_motion.categories.value, 1.);
    assert_eq!(scene.picker_motion.indicator.value, 4.);
    assert_eq!(
        scene.panel_scroll,
        sections[4].heading.top - layout.grid.top - 4.
    );
    let position = scene.panel_scroll;
    scene.emoji_variants = view.items.iter().find(|e| e.variants.len() > 1).cloned();
    scene.command(UiCommand::ClosePopup);
    assert_eq!(scene.panel_scroll, position);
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
        let layout = crate::emoji::EmojiLayout::new(scene.frame, &scene.config.style);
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

#[test]
fn emoji_header_follows_the_active_section_without_stealing_scroll_or_focus() {
    for width in [280., 393., 800.] {
        let mut scene = Scene::new(config(), width);
        scene
            .emoji_picker
            .attach(Arc::new(ime_engine::SharedInputEngine::new(None).unwrap()));
        scene.content(SurfaceContent {
            panel: Panel::Emoji,
            ..Default::default()
        });
        let mut layout = crate::emoji::EmojiLayout::new(scene.frame, &scene.config.style);
        let sections = layout.sections(&scene.emoji_picker.view(), 1.);
        scene.panel_limit = sections.last().unwrap().cells.bottom - layout.grid.bottom;
        let offset = sections[8].heading.top - layout.grid.top;
        scene.panel_scroll = offset;
        scene.animate_picker(0.05, 0.);
        assert_eq!(scene.emoji_picker.view().category, "SYMBOLS");
        assert_eq!(scene.picker_motion.categories.value, 0.);
        layout.browse_header(0., 1.);
        assert!(layout.search.right - layout.search.left > width * 0.7);
        let mut previous = layout.search.right;
        for p in [0.1, 0.5, 0.8, 1.] {
            layout.browse_header(p, 1.);
            assert!(layout.search.right < previous);
            assert!(layout.search.right < layout.categories.left);
            previous = layout.search.right;
        }
        let tab = layout.browse_header(1., 1.);
        scene.command(UiCommand::SetEmojiCategories { expanded: true });
        scene.animate_picker(2., 1.);
        let partial = scene.picker_motion.categories.value;
        assert!(
            partial > 0. && partial < 0.2,
            "idle time skipped the reveal"
        );
        scene.command(UiCommand::SetEmojiCategories { expanded: false });
        assert_eq!(scene.picker_motion.categories.value, partial);
        scene.animate_picker(0.016, 0.);
        assert_eq!(scene.picker_motion.categories.value, 0.);
        assert_eq!(scene.candidate_scroll, 0.);
        scene.command(UiCommand::SetEmojiCategories { expanded: true });
        scene.animate_picker(0.016, 0.);
        assert_eq!(scene.picker_motion.categories.value, 1.);
        let left = layout.categories.left + 8. * tab - scene.candidate_scroll;
        assert!(left >= layout.categories.left && left + tab <= layout.categories.right + 0.01);
        assert_eq!(scene.panel_scroll, offset);
        assert!(!scene.emoji_searching());
        scene.command(UiCommand::SearchEmoji);
        scene.command(UiCommand::SetEmojiCategories { expanded: true });
        assert!(scene.emoji_searching());
        assert_eq!(scene.picker_motion.categories.target, 0.);
        scene.command(UiCommand::BrowseEmoji);
        assert_eq!(scene.picker_motion.categories.value, 0.);
    }
}

#[test]
fn emoji_reduced_motion_and_direct_manipulation_stop_category_animation() {
    for scale in [0., 1.] {
        let mut c = config();
        c.style.animator_scale = scale;
        let mut scene = Scene::new(c, 390.);
        scene
            .emoji_picker
            .attach(Arc::new(ime_engine::SharedInputEngine::new(None).unwrap()));
        scene.content(SurfaceContent {
            panel: Panel::Emoji,
            ..Default::default()
        });
        let layout = crate::emoji::EmojiLayout::new(scene.frame, &scene.config.style);
        let sections = layout.sections(&scene.emoji_picker.view(), 1.);
        scene.panel_limit = sections.last().unwrap().cells.bottom - layout.grid.bottom;
        scene.command(UiCommand::EmojiCategory {
            name: "TRAVEL".into(),
        });
        scene.animate(1);
        let target = sections[5].heading.top - layout.grid.top - 4.;
        if scale == 0. {
            assert_eq!(scene.panel_scroll, target);
            assert_eq!(scene.picker_motion.reveal.value, 1.);
            assert_eq!(scene.picker_motion.indicator.value, 5.);
            assert!(!scene.animate(17));
        } else {
            assert!(scene.panel_scroll < target);
            let before = scene.panel_scroll;
            scene.screen_pointer(
                PointerEvent::Down {
                    id: 1,
                    x: 110.,
                    y: scene.frame.grid_top + 80.,
                    time: 5,
                },
                5,
            );
            scene.animate(17);
            assert_eq!(scene.panel_scroll, before);
            assert!(scene.picker_motion.reveal.value > 0. && scene.picker_motion.reveal.value < 1.);
        }
    }
}

#[test]
fn emoji_long_press_can_slide_to_tone_or_release_to_latch() {
    let mut scene = Scene::new(config(), 390.);
    scene
        .emoji_picker
        .attach(Arc::new(ime_engine::SharedInputEngine::new(None).unwrap()));
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    for slide in [false, true] {
        let mut grid = node(
            60000,
            UiCommand::SelectEmoji {
                text: "👍".into()
            },
        );
        grid.0.top = scene.frame.grid_top;
        grid.0.bottom = grid.0.top + 48.;
        let y = grid.0.top + 24.;
        set_controls(&mut scene, vec![grid]);
        scene.screen_pointer(
            PointerEvent::Down {
                id: 8,
                x: 24.,
                y,
                time: 100,
            },
            100,
        );
        scene.timers(501);
        assert!(scene.emoji_variants.is_some());
        assert_eq!(scene.picker_motion.drag, Some(8));
        set_controls(
            &mut scene,
            vec![node(
                8103,
                UiCommand::SelectEmoji {
                    text: "👍🏽".into()
                },
            )],
        );
        if slide {
            scene.screen_pointer(
                PointerEvent::Move {
                    id: 8,
                    x: 22.,
                    y: 20.,
                    time: 530,
                },
                530,
            );
            assert_eq!(scene.picker_motion.hover, Some(3));
        }
        let notices = scene.screen_pointer(
            PointerEvent::Up {
                id: 8,
                x: 22.,
                y: if slide { 20. } else { y },
                time: 550,
            },
            550,
        );
        assert_eq!(scene.picker_motion.drag, None);
        assert_eq!(scene.emoji_variants.is_none(), slide);
        assert_eq!(
            notices
                .iter()
                .filter(|n| matches!(n, Notification::Swipe(..)))
                .count(),
            usize::from(slide)
        );
        scene.command(UiCommand::ClosePopup);
    }
}

#[test]
fn center_only_visible_word_predictions() {
    let sizes = [(80., 52.); 4];
    let mut update = ime_core::Update {
        predicting: true,
        candidates: ["you", "they", "👍", "🙏"]
            .into_iter()
            .map(|text| ime_core::Candidate {
                text: text.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    assert!(center_prediction(&update, &sizes, 312.));
    assert!(!center_prediction(&update, &sizes, 155.));
    assert!(!center_prediction(&update, &sizes[..2], 312.));
    update.predicting = false;
    assert!(!center_prediction(&update, &sizes, 312.));
    update.predicting = true;
    update.composition.text = "yo".into();
    assert!(!center_prediction(&update, &sizes, 312.));
    update.composition.text.clear();
    update.candidates.swap(1, 2);
    assert!(!center_prediction(&update, &sizes, 312.));
}

#[test]
fn suggestion_cells_share_space_without_shrinking_long_labels_or_overflow() {
    let mut sizes = [(48., 52.); 6];
    balance_suggestions(&mut sizes, 312., false);
    assert_eq!(sizes.map(|s| s.0), [104., 104., 104., 48., 48., 48.]);
    let mut sizes = [(48., 52.); 6];
    balance_suggestions(&mut sizes, 312., true);
    assert_eq!(sizes.map(|s| s.0), [104., 104., 52., 52., 48., 48.]);
    sizes = [(48., 52.); 6];
    sizes[1].0 = 140.;
    balance_suggestions(&mut sizes, 312., true);
    assert_eq!(sizes.map(|s| s.0), [76., 140., 48., 48., 48., 48.]);
    let before = sizes;
    balance_suggestions(&mut sizes, 180., true);
    assert_eq!(sizes, before);
}

#[test]
fn emoji_suggestion_motion_follows_glyphs_and_respects_reduced_motion() {
    let change = |scene: &mut Scene, revision, names: [&str; 4]| {
        assert!(
            scene.engine_update(
                revision,
                Arc::new(ime_core::Update {
                    generation: 10,
                    candidates: names
                        .into_iter()
                        .enumerate()
                        .map(|(i, text)| ime_core::Candidate {
                            id: format!("{revision}:{i}"),
                            text: text.into(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
            )
        );
    };
    let mut scene = Scene::new(config(), 411.);
    scene.animate(100);
    change(&mut scene, 1, ["apple", "Apple", "🍎", "🍏"]);
    assert!(scene.animate(2200));
    let reveal = scene.inline_emoji_reveal[2].value;
    assert!(reveal > 0. && reveal < 1.);
    change(&mut scene, 2, ["Apple", "apples", "🍏", "🍎"]);
    assert_eq!(scene.inline_emoji_reveal[3].value, reveal);
    change(&mut scene, 3, ["pizza", "pizzas", "🍕", "pizzeria"]);
    assert_eq!(scene.inline_emoji_reveal[2].value, 0.);
    assert_eq!(scene.inline_emoji_reveal[3].value, 1.);
    scene.animate(2216);
    scene.animate(2616);
    assert_eq!(scene.inline_emoji_reveal[2].value, 1.);
    let mut reduced = config();
    reduced.style.animator_scale = 0.;
    scene.configure(reduced, 411.);
    change(&mut scene, 4, ["dog", "dogs", "🐶", "🐕"]);
    scene.animate(2632);
    assert!(
        scene
            .inline_emoji_reveal
            .iter()
            .all(|s| s.value == 1. && !s.running())
    );
}

#[test]
fn correction_emphasis_tracks_the_word_across_revisions_and_reduced_motion() {
    let change = |scene: &mut Scene, revision: u64, text: &str| {
        assert!(scene.engine_update(
            revision,
            Arc::new(ime_core::Update {
                generation: 10,
                candidates: vec![ime_core::Candidate {
                    id: revision.to_string(),
                    text: text.into(),
                    is_correction: !text.is_empty(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        ));
    };
    let mut scene = Scene::new(config(), 411.);
    scene.animate(100);
    change(&mut scene, 1, "London");
    assert!(scene.animate(2100));
    let partial = scene.correction_reveal.value;
    assert!(partial > 0. && partial < 1.);
    change(&mut scene, 2, "London");
    assert_eq!(scene.correction_reveal.value, partial);
    change(&mut scene, 3, "Londoners");
    assert_eq!(scene.correction_reveal.value, 0.);
    scene.animate(2116);
    scene.animate(2416);
    assert_eq!(scene.correction_reveal.value, 1.);
    change(&mut scene, 4, "");
    assert_eq!(scene.correction_reveal.value, 0.);
    let mut reduced = config();
    reduced.style.animator_scale = 0.;
    scene.configure(reduced, 411.);
    change(&mut scene, 5, "Monday");
    scene.animate(2432);
    assert_eq!(scene.correction_reveal.value, 1.);
}

#[test]
fn undo_crossfade_reverses_and_respects_system_animation_scale() {
    let change = |scene: &mut Scene, revision, undo: bool| {
        assert!(scene.engine_update(
            revision,
            Arc::new(ime_core::Update {
                generation: 10,
                undo_correction_id: undo.then(|| "undo:1:0".into()),
                ..Default::default()
            })
        ));
    };
    let mut scene = Scene::new(config(), 411.);
    scene.animate(100);
    change(&mut scene, 1, true);
    // Starting after idle must still draw intermediate frames.
    assert!(scene.animate(2100));
    let partial = scene.undo_reveal.value;
    assert!(partial > 0. && partial < 1.);
    change(&mut scene, 2, false);
    assert_eq!(scene.undo_reveal.value, partial);
    scene.animate(2180);
    assert!(scene.undo_reveal.value < partial);
    scene.animate(2600);
    assert_eq!(scene.undo_reveal.value, 0.);
    let mut reduced = config();
    reduced.style.animator_scale = 0.;
    scene.configure(reduced, 411.);
    change(&mut scene, 3, true);
    scene.animate(2616);
    assert_eq!(scene.undo_reveal.value, 1.);
    change(&mut scene, 4, false);
    scene.animate(2632);
    assert_eq!(scene.undo_reveal.value, 0.);
}

#[test]
fn quick_emoji_preserves_recents_and_never_exposes_them_to_private_fields() {
    let host = Arc::new(ime_engine::SharedInputEngine::new(None).unwrap());
    host.request(ime_engine::Request::Start {
        language: ime_core::Language::Latin,
        session: ime_core::Session {
            generation: 10,
            ..Default::default()
        },
    })
    .unwrap();
    host.request(ime_engine::Request::InsertEmoji {
        text: "🦊".into()
    })
    .unwrap();
    let mut c = config();
    c.style.key_options.emoji_row = true;
    c.style.key_options.personalized_emoji = true;
    let mut scene = Scene::new(c.clone(), 411.);
    scene.emoji_picker.attach(host.clone());
    scene.engine_update(
        1,
        Arc::new(ime_core::Update {
            generation: 10,
            ..Default::default()
        }),
    );
    assert_eq!(scene.quick_emoji[0].text, "🦊");
    assert!(scene.frame.quick_height > 0.);
    assert_eq!(
        scene.frame.grid_top,
        scene.frame.toolbar_top + scene.frame.toolbar_height + scene.frame.quick_height
    );
    let before = scene.frame;
    scene.content(SurfaceContent {
        private_mode: true,
        ..Default::default()
    });
    assert!(scene.quick_emoji.iter().all(|e| e.text != "🦊"));
    scene.content(SurfaceContent::default());
    assert_eq!(scene.quick_emoji[0].text, "🦊");
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    assert_eq!(scene.frame.quick_height, 0.);
    assert_eq!(
        scene.frame.grid_top,
        scene.frame.toolbar_top + scene.frame.toolbar_height
    );
    scene.command(UiCommand::SearchEmoji);
    assert_eq!(scene.frame.quick_height, 0.);
    assert_eq!(scene.frame.search_height, 44.);
    scene.content(SurfaceContent::default());
    assert_eq!(scene.frame.height, before.height);
    c.style.key_options.personalized_emoji = false;
    scene.configure(c.clone(), 411.);
    assert!(scene.quick_emoji.iter().all(|e| e.text != "🦊"));
    c.request.page = ime_layout::Page::Symbols;
    scene.configure(c.clone(), 411.);
    assert!(scene.quick_emoji.is_empty());
    c.style.key_options.symbols_emoji_row = true;
    scene.configure(c.clone(), 411.);
    assert!(scene.frame.quick_height > 0.);
    c.request.editor = ime_core::EditorKind::Password;
    scene.configure(c, 411.);
    assert_eq!(scene.frame.quick_height, 0.);
    assert!(scene.quick_emoji.is_empty());
}

#[test]
fn grid_and_quick_row_use_the_same_emoji_scale_in_both_orientations() {
    for width in [320., 411., 891.] {
        let mut c = config();
        c.style.key_options.emoji_row = true;
        let mut previous = (0., usize::MAX);
        for scale in [0.75, 1., 1.35] {
            c.style.key_options.emoji_scale = scale;
            let scene = Scene::new(c.clone(), width);
            let layout = crate::emoji::EmojiLayout::new(scene.frame, &c.style);
            assert!(layout.glyph_size > previous.0);
            assert!(layout.columns() < previous.1);
            assert!(layout.cell_width >= layout.glyph_size);
            assert!(layout.cell_height >= layout.glyph_size + 12.);
            previous = (layout.glyph_size, layout.columns());
        }
    }
}

#[test]
fn face_tabs_and_grid_share_motion_geometry_and_honor_reduced_motion() {
    for (width, font, scale) in [(393., 1., 1.), (320., 1.4, 0.), (780., 1., 0.)] {
        let mut c = config();
        c.style.font_scale = font;
        c.style.animator_scale = scale;
        c.style.viewport_height = 800.;
        let mut scene = Scene::new(c, width);
        scene
            .emoji_picker
            .attach(Arc::new(ime_engine::SharedInputEngine::new(None).unwrap()));
        scene.content(SurfaceContent {
            panel: Panel::Emoji,
            ..Default::default()
        });
        let height = scene.buffer_height();
        scene.animate(1);
        scene.command(UiCommand::BrowseKaomoji);
        scene.animate(17);
        let view = scene.emoji_picker.view();
        assert!(view.faces && !view.searching);
        assert_eq!(view.category, "Classic");
        assert_eq!(view.items[0].text, ":-)");
        assert!(scene.key_nodes().is_empty());
        if scale > 0. {
            assert!(scene.picker_motion.tab.value > 0. && scene.picker_motion.tab.value < 1.);
        } else {
            assert_eq!(scene.picker_motion.tab.value, 1.);
        }
        let layout = crate::emoji::EmojiLayout::for_picker(scene.frame, &scene.config.style, &view);
        let sections = layout.sections(&view, 1.);
        let tabs = layout.face_tabs(&scene.config.style);
        assert_eq!(tabs.len(), sections.len());
        assert!(tabs.windows(2).all(|p| p[0].right == p[1].left));
        assert!(
            sections
                .windows(2)
                .all(|p| p[0].end == p[1].start && p[0].cells.bottom < p[1].heading.top)
        );
        assert_eq!(sections.last().unwrap().end, view.items.len());
        if width == 393. {
            assert_eq!(layout.columns(), 4);
        }
        scene.candidate_limit = tabs.last().unwrap().right - layout.categories.right;
        scene.panel_limit = sections.last().unwrap().cells.bottom - layout.grid.bottom;
        scene.command(UiCommand::EmojiCategory {
            name: "Shrug".into(),
        });
        let i = sections.iter().position(|s| s.category == "Shrug").unwrap();
        let target = sections[i].heading.top - layout.grid.top - 4.;
        scene.animate(33);
        assert_eq!(
            scene.picker_motion.scrollbar.value,
            if scale > 0. { 1. } else { 0. }
        );
        if scale > 0. {
            assert!(scene.panel_scroll < target && scene.candidate_scroll > 0.);
            assert!(
                scene.picker_motion.indicator.value > 0.
                    && scene.picker_motion.indicator.value < i as f32
            );
        } else {
            assert_eq!(scene.panel_scroll, target);
        }
        for tick in 3..60 {
            scene.animate(tick * 16 + 1);
        }
        assert_eq!(scene.panel_scroll, target);
        assert_eq!(scene.emoji_picker.view().category, "Shrug");
        assert_eq!(scene.picker_motion.scrollbar.value, 0.);
        assert!(tabs[i].right - scene.candidate_scroll <= layout.categories.right + 0.01);
        assert!(tabs[i].left - scene.candidate_scroll >= layout.categories.left - 0.01);
        let offsets = (scene.panel_scroll, scene.candidate_scroll);
        scene.engine_update(
            1,
            Arc::new(ime_core::Update {
                generation: 10,
                candidates: vec![ime_core::Candidate {
                    id: "host".into(),
                    text: "next".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
        assert_eq!((scene.panel_scroll, scene.candidate_scroll), offsets);
        assert_eq!(scene.buffer_height(), height);
        scene.command(UiCommand::BrowseEmoji);
        assert!(!scene.emoji_picker.view().faces);
        assert_eq!(scene.panel_scroll, 0.);
        assert_eq!(scene.candidate_scroll, 0.);
        assert_eq!(scene.buffer_height(), height);
        scene.command(UiCommand::BrowseKaomoji);
        scene.content(SurfaceContent::default());
        scene.content(SurfaceContent {
            panel: Panel::Emoji,
            ..Default::default()
        });
        assert!(!scene.emoji_picker.view().faces);
    }
}

#[test]
fn picker_drag_continues_after_original_cell_scrolls_offscreen() {
    let mut scene = Scene::new(config(), 390.);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    scene.command(UiCommand::BrowseKaomoji);
    scene.panel_limit = 2000.;
    let mut face = node(65000, UiCommand::SelectKaomoji { text: ":-)".into() });
    face.0.scrollable = true;
    face.0.top = scene.frame.grid_top + 40.;
    face.0.bottom = face.0.top + 60.;
    let y = face.0.top + 30.;
    set_controls(&mut scene, vec![face]);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x: 22.,
            y,
            time: 1,
        },
        1,
    );
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x: 22.,
            y: y - 105.,
            time: 31,
        },
        31,
    );
    assert_eq!(scene.panel_scroll, 105.);
    // The renderer culls the origin as soon as it leaves the viewport.
    scene.install_controls(Arc::default(), vec![]);
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x: 22.,
            y: y - 155.,
            time: 50,
        },
        50,
    );
    assert_eq!(scene.panel_scroll, 155.);
    let notices = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: 22.,
            y: y - 155.,
            time: 52,
        },
        52,
    );
    assert!(!notices.iter().any(|n| matches!(n, Notification::Swipe(..))));
    assert!(scene.scroll_fling.is_some());
}
