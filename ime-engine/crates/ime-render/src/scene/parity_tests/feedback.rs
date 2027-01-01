use super::*;

#[test]
fn prediction_sheet_is_directly_controlled_then_settles_and_cancel_restores() {
    let mut scene = Scene::new(config(), 411.);
    let mut state = (*scene.engine).clone();
    state.candidates.push(ime_core::Candidate {
        id: "one".into(),
        text: "one".into(),
        ..Default::default()
    });
    scene.engine = Arc::new(state);
    let mut entry = node(2000, UiCommand::SelectCandidate { id: "one".into() });
    entry.0.left = 100.;
    entry.0.right = 300.;
    entry.0.top = scene.frame.toolbar_top;
    entry.0.bottom = scene.frame.grid_top;
    set_controls(&mut scene, vec![entry]);
    let y = (scene.frame.toolbar_top + scene.frame.grid_top) / 2.;
    let extent = scene.frame.grid_height;
    scene.screen_pointer(
        PointerEvent::Down {
            id: 7,
            x: 200.,
            y,
            time: 0,
        },
        0,
    );
    for (time, value) in [(100, 0.2), (200, 0.6), (300, 0.35)] {
        scene.screen_pointer(
            PointerEvent::Move {
                id: 7,
                x: 200.,
                y: y + extent * value,
                time,
            },
            time,
        );
        assert!((scene.expanded.value - value).abs() < 0.001);
        assert!((scene.expanded.target - value).abs() < 0.001);
    }
    scene.screen_pointer(PointerEvent::Cancel { id: 7 }, 310);
    assert_eq!(scene.expanded.target, 0.);
    assert!(scene.prediction_drag.is_none());
    scene.animate(310);
    scene.animate(5000);
    assert!(scene.expanded.value < 0.001);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 8,
            x: 200.,
            y,
            time: 5100,
        },
        5100,
    );
    scene.screen_pointer(
        PointerEvent::Move {
            id: 8,
            x: 200.,
            y: y + extent * 0.75,
            time: 5200,
        },
        5200,
    );
    scene.screen_pointer(
        PointerEvent::Up {
            id: 8,
            x: 200.,
            y: y + extent * 0.75,
            time: 5210,
        },
        5210,
    );
    assert_eq!(scene.expanded.target, 1.);
    scene.animate(5210);
    scene.animate(10000);
    assert!((scene.expanded.value - 1.).abs() < 0.001);
}
#[test]
fn stationary_candidate_reorder_preserves_its_long_press_wake_and_identity() {
    let mut scene = Scene::new(config(), 411.);
    set_controls(
        &mut scene,
        vec![node(
            2000,
            UiCommand::SelectCandidate {
                id: "held-word".into(),
            },
        )],
    );
    scene.screen_pointer(
        PointerEvent::Down {
            id: 4,
            x: 12.,
            y: 20.,
            time: 1000,
        },
        1000,
    );
    assert_eq!(scene.next_wake(), Some(1400));
    let replacement = node(
        2007,
        UiCommand::SelectCandidate {
            id: "held-word".into(),
        },
    );
    let mut b = crate::ui::ControlFrameBuilder::default();
    b.begin(0., 0.);
    b.register(
        replacement.0.id,
        &replacement.1,
        crate::ui::UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 48.,
            bottom: 48.,
        }),
        true,
    );
    scene.install_controls(b.finish(), vec![replacement]);
    assert_eq!(scene.held_ui.as_ref().unwrap().node, Some(2007));
    assert_eq!(
        scene.next_wake(),
        Some(1400),
        "A reordered stationary item must retain its scheduled long press"
    );
    scene.timers(1400);
    assert_eq!(scene.candidate_menu.as_deref(), Some("held-word"));
    assert!(scene.held_ui.as_ref().is_none_or(|held| held.long_fired));
}
#[test]
fn removed_control_cancels_its_pressed_state_and_revision_tracks_presented_geometry() {
    let mut scene = Scene::new(config(), 411.);
    set_controls(&mut scene, vec![node(700, UiCommand::ToggleClipboard)]);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 4,
            x: 12.,
            y: 20.,
            time: 1000,
        },
        1000,
    );
    assert!(scene.ui_ripples.held(700));
    let old = scene.semantic_version();
    let mut b = crate::ui::ControlFrameBuilder::default();
    b.begin(0., 0.);
    scene.install_controls(b.finish(), Vec::new());
    assert!(scene.held_ui.is_none());
    assert!(!scene.ui_ripples.held(700));
    assert_ne!(scene.semantic_version(), old);
    assert_eq!(scene.semantic_snapshot().version, scene.semantic_version());
}
#[test]
fn semantic_controls_receive_native_ink_at_the_actual_hotspot_and_cancel() {
    let mut scene = Scene::new(config(), 411.);
    set_controls(&mut scene, vec![node(700, UiCommand::ToggleClipboard)]);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 4,
            x: 12.,
            y: 20.,
            time: 1000,
        },
        1000,
    );
    let ink = scene.ui_ripples.snapshot();
    assert_eq!(ink.len(), 1);
    assert_eq!(ink[0].hotspot, (12. / 48., 20. / 48.));
    assert!(scene.ui_ripples.held(700));
    scene.animate(1100);
    scene.screen_pointer(PointerEvent::Cancel { id: 4 }, 1150);
    assert!(!scene.ui_ripples.held(700));
    scene.animate(2000);
    assert!(scene.ui_ripples.snapshot().is_empty());
    // Keyboard keys retain their selected key effect, without generic UI ink.
    scene.ui_nodes.clear();
    let b = scene.geometry[0].bounds;
    scene.screen_pointer(
        PointerEvent::Down {
            id: 5,
            x: (b.left + b.right) / 2. + scene.frame.grid_left,
            y: (b.top + b.bottom) / 2. + scene.frame.grid_top,
            time: 1500,
        },
        1500,
    );
    assert!(scene.ui_ripples.snapshot().is_empty());
    scene.cancel(1600);
}
#[test]
fn accessible_native_button_activation_also_has_bounded_feedback() {
    let mut scene = Scene::new(config(), 411.);
    set_controls(&mut scene, vec![node(700, UiCommand::ToggleClipboard)]);
    scene.animate(1000);
    scene.activate(700, false);
    let ink = scene.ui_ripples.snapshot();
    assert_eq!(ink.len(), 1);
    assert_eq!(ink[0].hotspot, (0.5, 0.5));
    assert!(ink[0].released.is_some());
    scene.animate(2000);
    assert!(scene.ui_ripples.snapshot().is_empty());
}

#[test]
fn a_new_layout_instance_retires_all_old_key_motion_and_ink() {
    let mut c = config();
    c.style.effect = Effect::Bounce;
    let mut scene = Scene::new(c, 411.);
    let old = scene.layout_instance;
    let b = scene.geometry[0].bounds;
    scene.pointer(
        PointerEvent::Down {
            id: 1,
            x: (b.left + b.right) / 2.,
            y: (b.top + b.bottom) / 2.,
            time: 1000,
        },
        1000,
    );
    assert!(!scene.bursts.is_empty());
    assert!(!scene.touch.previews.is_empty());
    scene
        .ui_ripples
        .press(9, 1, crate::ui::ControlId(1), (0.5, 0.5), 1000);
    scene.trail(
        SwipeStroke {
            id: 20,
            text: "q".into(),
            sliding: true,
            finished: true,
            points: vec![ime_core::SwipePoint {
                x: 1.,
                y: 1.,
                time: 1000,
            }],
        },
        Some(1000),
        1000,
    );
    scene.expanded.value = 0.4;
    scene.expanded.target = 1.;
    let mut next = (*scene.config).clone();
    next.request.locale = "ja-JP".parse().unwrap();
    next.active_language_id = "ja_JP:qwerty".into();
    scene.configure(next, 411.);
    assert_ne!(scene.layout_instance, old);
    assert!(scene.bursts.is_empty());
    assert!(scene.trails.is_empty());
    assert!(scene.ui_ripples.snapshot().is_empty());
    assert!(scene.touch.previews.is_empty());
    assert!(scene.touch.pressed.is_empty());
    assert_eq!(scene.expanded.value, 0.);
    assert!(scene.held_ui.is_none());
}

#[test]
fn native_resize_preview_is_immediate_and_old_setting_acknowledgements_cannot_rewind_it() {
    let mut scene = Scene::new(config(), 411.);
    scene.content = Arc::new(SurfaceContent {
        panel: Panel::Resize,
        ..Default::default()
    });
    let original = scene.frame.grid_height;
    scene.resize_drag = Some(crate::ui::ResizeDrag::new(1, false, 200., 1., original));
    let notices = scene.preview_height(1.2);
    let revision = scene.config.style.height_revision;
    assert_ne!(revision, 0);
    assert!((scene.frame.grid_height - original * 1.2).abs() < 0.001);
    assert!(notices.iter().any(|n|matches!(n,Notification::Ui(UiCommand::KeyboardHeight{scale,..})if(*scale-1.2).abs()<0.0001)));
    let mut stale = (*scene.config).clone();
    stale.style.height_scale = 1.05;
    stale.style.height_revision = 0;
    scene.configure(stale, 411.);
    assert_eq!(scene.config.style.height_scale, 1.2);
    assert_eq!(scene.config.style.height_revision, revision);
    scene.resize_drag = None;
    scene.resize_commit = Some((1.2, scene.config.style.height_revision));
    let mut stale = (*scene.config).clone();
    stale.style.height_scale = 1.1;
    stale.style.height_revision = 0;
    scene.configure(stale, 411.);
    assert_eq!(scene.config.style.height_scale, 1.2);
    assert!(scene.resize_commit.is_some());
    let current = (*scene.config).clone();
    scene.configure(current, 411.);
    assert!(scene.resize_commit.is_none());
}

#[test]
fn native_resize_ack_before_release_retains_request_identity_and_allows_later_settings_changes() {
    let mut scene = Scene::new(config(), 411.);
    scene.content = Arc::new(SurfaceContent {
        panel: Panel::Resize,
        ..Default::default()
    });
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x: 200.,
            y: scene.frame.grid_top + 100.,
            time: 900,
        },
        900,
    );
    scene.resize_drag = Some(crate::ui::ResizeDrag::new(
        1,
        false,
        200.,
        1.,
        scene.frame.grid_height,
    ));
    scene.preview_height(1.2);
    let revision = scene.config.style.height_revision;
    let current = (*scene.config).clone();
    scene.configure(current, 411.);
    assert!(scene.resize_commit.is_none());
    assert!(scene.resize_drag.is_some());
    let mut stale = (*scene.config).clone();
    stale.style.height_scale = 1.;
    stale.style.height_revision = 0;
    scene.configure(stale, 411.);
    assert_eq!(scene.config.style.height_revision, revision);
    assert_eq!(scene.config.style.height_scale, 1.2);
    let notices = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: 200.,
            y: 200.,
            time: 1000,
        },
        1000,
    );
    assert!(notices.iter().any(|n|matches!(n,Notification::Ui(UiCommand::KeyboardHeight{scale,revision:r})if *r==revision&&*scale==1.2)));
    let mut stale = (*scene.config).clone();
    stale.style.height_scale = 1.;
    stale.style.height_revision = 0;
    scene.configure(stale, 411.);
    assert_eq!(scene.config.style.height_scale, 1.2);
    let mut slider = (*scene.config).clone();
    slider.style.height_scale = 0.9;
    slider.style.height_revision = revision + 1;
    scene.configure(slider, 411.);
    assert_eq!(scene.config.style.height_scale, 0.9);
}
