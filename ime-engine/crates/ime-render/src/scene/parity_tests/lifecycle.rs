use super::*;

#[test]
fn predictive_modal_back_cancel_restores_the_latched_dialog() {
    let mut scene = language_scene(5);
    scene.command(UiCommand::Languages);
    scene.back_progress.value = 0.65;
    scene.back_progress.target = 0.65;
    assert_eq!(scene.snapshot().back_progress, 0.65);
    scene.back_progress.target = 0.;
    scene.animate(1000);
    for time in (1016..=2000).step_by(16) {
        scene.animate(time);
    }
    assert!(scene.language_picker);
    assert!(scene.snapshot().back_progress < 0.001);
    scene.command(UiCommand::ClosePopup);
    assert!(!scene.modal());
    assert_eq!(scene.snapshot().back_progress, 0.);
}

#[test]
fn framework_touch_cancel_preserves_full_popup_but_retires_quick_switcher() {
    let mut scene = language_scene(5);
    scene.command(UiCommand::Languages);
    scene.cancel_pointers(1000);
    assert!(scene.language_picker);
    assert!(scene.modal());
    scene.command(UiCommand::ClosePopup);
    let (x, y) = space_position(&scene);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 1100,
        },
        1100,
    );
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y: y - 28.,
            time: 1150,
        },
        1150,
    );
    assert!(scene.quick_language);
    scene.cancel_pointers(1200);
    assert!(!scene.quick_language);
    assert!(!scene.modal());
    scene.command(UiCommand::Languages);
    scene.cancel(1300);
    assert!(
        !scene.modal(),
        "Window hide still closes native transient UI"
    );
}

#[test]
fn emoji_browse_matches_measured_phone_tray_and_keeps_landscape_compact() {
    let mut c = config();
    c.style.density = 2.75;
    c.style.viewport_height = 2160.;
    c.style.status_top = 77.;
    let mut scene = Scene::new(c.clone(), 1080.);
    let buffer = scene.buffer_height();
    assert_eq!(scene.frame.height.ceil() - scene.frame.margin, 833.);
    scene.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    assert_eq!(scene.frame.height.ceil() - scene.frame.margin, 1174.);
    assert_eq!(scene.buffer_height(), buffer);
    assert_eq!(scene.overlay_inset(), 0.);
    scene.command(UiCommand::SearchEmoji);
    let search_height = scene.frame.height;
    assert_eq!(scene.buffer_height(), buffer);
    assert_eq!(search_height.ceil() - scene.frame.margin, 1284.);
    assert_eq!(scene.frame.search_height, 451.);
    scene.command(UiCommand::BrowseEmoji);
    assert_eq!(scene.frame.height.ceil() - scene.frame.margin, 1174.);
    assert_eq!(scene.buffer_height(), buffer);
    scene.content(SurfaceContent::default());
    assert_eq!(scene.frame.height.ceil() - scene.frame.margin, 833.);
    c.style.screen_width_dp = 786;
    c.style.screen_height_dp = 392;
    c.style.viewport_height = 1080.;
    let mut landscape = Scene::new(c, 2160.);
    let ordinary = landscape.frame.height;
    landscape.content(SurfaceContent {
        panel: Panel::Emoji,
        ..Default::default()
    });
    assert_eq!(landscape.frame.height, ordinary);
}

#[test]
fn platform_overlay_rounding_preserves_the_original_keyboard_pixel_height() {
    let mut c = config();
    c.style.density = 2.75;
    c.style.viewport_height = 2160.;
    c.style.status_top = 77.;
    let mut scene = Scene::new(c, 1080.);
    let base = scene.frame.height.ceil();
    assert_eq!(base, 1009.);
    scene.command(UiCommand::Languages);
    assert_eq!(scene.frame.height.ceil(), 2083.);
    assert_eq!(scene.frame.height.ceil() - scene.overlay_inset(), base);
}

#[test]
fn raw_keyboard_coordinates_use_desired_bottom_origin_during_both_resize_directions() {
    let mut scene = language_scene(5);
    let base = scene.frame.height.ceil();
    let target_y = scene.frame.grid_top + scene.frame.row_height / 2.;
    let global = 760. - base + target_y;
    assert!((scene.project_pointer_y(-100., global) - target_y).abs() < 0.001);
    scene.command(UiCommand::Languages);
    let full = scene.frame.height.ceil();
    assert!((scene.project_pointer_y(-100., global) - (global - (760. - full))).abs() < 0.001);
    scene.command(UiCommand::ClosePopup);
    assert!((scene.project_pointer_y(9999., global) - target_y).abs() < 0.001);
    let mut c = (*scene.config).clone();
    c.style.viewport_top = 100.;
    scene.configure(c, 411.);
    assert!((scene.project_pointer_y(-100., global + 100.) - target_y).abs() < 0.001);
}

#[test]
fn semantic_geometry_and_bottom_origin_are_one_revision_across_modal_resize() {
    let mut scene = language_scene(5);
    let before = scene.semantic_snapshot();
    assert!(before.nodes.iter().any(|n| n.label == "q"));
    let base = before.height;
    scene.command(UiCommand::Languages);
    let modal = scene.semantic_snapshot();
    assert!(modal.height > base);
    assert_ne!(modal.version, before.version);
    assert!(modal.nodes.iter().all(|n| n.label != "q"));
    scene.command(UiCommand::ClosePopup);
    let closed = scene.semantic_snapshot();
    assert_eq!(closed.height, base);
    assert_ne!(closed.version, modal.version);
    let old = before.nodes.iter().find(|n| n.label == "q").unwrap();
    let new = closed.nodes.iter().find(|n| n.label == "q").unwrap();
    assert_eq!(old.top, new.top);
    assert_eq!(
        760. - before.height as f32 + old.top,
        760. - closed.height as f32 + new.top
    );
}

#[test]
fn queued_final_and_cancel_survive_ten_thousand_coalesced_native_frames() {
    fn token(notice: Notification) -> u64 {
        match notice {
            Notification::Swipe(token, _) => token,
            _ => panic!("expected native request"),
        }
    }
    let mut scene = Scene::new(config(), 411.);
    let owner = scene.input_owner;
    let stroke = |finished| SwipeStroke {
        id: 17,
        text: "c".into(),
        sliding: true,
        finished,
        points: vec![ime_core::SwipePoint {
            x: 10.,
            y: 10.,
            time: 1,
        }],
    };
    let final_token = token(scene.native_action(Action::Swipe {
        strokes: vec![stroke(true)],
    }));
    let cancel_token = token(scene.native_action(Action::CancelSwipe { id: 17 }));
    let mut waiting = None;
    for _ in 0..10_000 {
        let next = token(scene.native_action(Action::Swipe {
            strokes: vec![stroke(false)],
        }));
        if let Some(previous) = waiting {
            discard_native_input(previous);
        }
        waiting = Some(next);
    }
    {
        let mut registry = inputs().lock().unwrap();
        assert_eq!(
            registry.owner_tokens.get(&owner).unwrap().len(),
            3,
            "Only live work, never historical IDs"
        );
        assert!(
            matches!(registry.remove(&final_token).unwrap().request,ime_engine::Request::Input{action:Action::Swipe{strokes}} if strokes[0].finished)
        );
        assert!(matches!(
            registry.remove(&cancel_token).unwrap().request,
            ime_engine::Request::Input {
                action: Action::CancelSwipe { id: 17 }
            }
        ));
        assert_eq!(registry.owner_tokens.get(&owner).unwrap().len(), 1);
    }
    discard_native_input(waiting.unwrap());
    discard_native_input(waiting.unwrap());
    assert!(!inputs().lock().unwrap().owner_tokens.contains_key(&owner));
}
#[test]
fn native_owner_drop_cleans_all_unconsumed_work_without_touching_another_surface() {
    let mut scene = Scene::new(config(), 411.);
    let owner = scene.input_owner;
    let mut neighbor = Scene::new(config(), 411.);
    let other = match neighbor.geometry_request() {
        Notification::EngineConfiguration(token) => token,
        _ => unreachable!(),
    };
    for _ in 0..1000 {
        scene.native_action(Action::CancelSwipe { id: 19 });
    }
    assert_eq!(
        inputs()
            .lock()
            .unwrap()
            .owner_tokens
            .get(&owner)
            .unwrap()
            .len(),
        1000
    );
    // Presentation-session changes do not retire queued decoder cancellation:
    // hide/show may keep the same decoder generation until its worker drains.
    let mut next = (*scene.config).clone();
    next.session += 1;
    scene.configure(next, 411.);
    assert!(
        inputs()
            .lock()
            .unwrap()
            .owner_tokens
            .get(&owner)
            .unwrap()
            .len()
            >= 1000
    );
    drop(scene);
    let registry = inputs().lock().unwrap();
    assert!(!registry.owner_tokens.contains_key(&owner));
    assert!(registry.contains_key(&other));
}

#[test]
fn one_gpu_buffer_across_optional_rows_and_picker_pages() {
    for (letters, symbols) in [(true, false), (false, true), (true, true)] {
        for landscape in [false, true] {
            let mut c = config();
            c.style.key_options.number_row = true;
            c.style.key_options.emoji_row = letters;
            c.style.key_options.symbols_emoji_row = symbols;
            c.style.density = 2.75;
            c.style.viewport_height = if landscape { 1080. } else { 2160. };
            c.style.status_top = 77.;
            if landscape {
                c.style.screen_width_dp = 786;
                c.style.screen_height_dp = 392;
            }
            let width = if landscape { 2160. } else { 1080. };
            let mut initial = c.clone();
            initial.style.key_options = Default::default();
            let mut scene = Scene::new(initial, width);
            let buffer = scene.buffer_height();
            scene.configure(c.clone(), width);
            assert_eq!(
                scene.buffer_height(),
                buffer,
                "enabling rows must not move the backing surface"
            );
            for page in [ime_layout::Page::Symbols, ime_layout::Page::Letters] {
                c.request.page = page;
                scene.configure(c.clone(), width);
                assert_eq!(scene.buffer_height(), buffer);
                let keyboard = scene.frame.height;
                scene.content(SurfaceContent {
                    panel: Panel::Emoji,
                    ..Default::default()
                });
                assert_eq!(scene.buffer_height(), buffer);
                scene.command(UiCommand::SearchEmoji);
                assert_eq!(scene.buffer_height(), buffer);
                assert_eq!(scene.frame.quick_height, 0.);
                assert_eq!(
                    scene.frame.search_height,
                    if landscape { 121. } else { 451. }
                );
                assert_eq!(scene.layout.rows.len(), 5);
                scene.command(UiCommand::BrowseEmoji);
                assert_eq!(scene.buffer_height(), buffer);
                scene.content(SurfaceContent::default());
                assert_eq!(scene.frame.height, keyboard);
            }
        }
    }
}
