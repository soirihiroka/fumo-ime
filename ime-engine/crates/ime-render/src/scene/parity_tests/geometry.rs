use super::*;

#[test]
fn sticker_library_uses_actual_viewport_and_system_insets() {
    for height in [360., 891., 1280.] {
        let mut configuration = config();
        configuration.style.mode = SurfaceMode::MediaLibrary;
        configuration.style.viewport_height = height;
        configuration.style.status_top = 24.;
        configuration.style.navigation_bottom = 32.;
        configuration.style.height_scale = 1.5;
        configuration.style.inline_height = 48.;
        let frame = Scene::new(configuration, 411.).frame;
        assert_eq!(frame.height, height);
        assert_eq!(frame.toolbar_top, 24.);
        assert_eq!(frame.grid_top, 88.);
        assert_eq!(frame.bottom, 32.);
        assert_eq!(frame.grid_top + frame.grid_height, height - 32.);
        assert_eq!(frame.clause_height, 0.);
        assert_eq!(frame.search_height, 0.);
    }
}
#[test]
fn measured_tablet_modes_adapt_both_orientations_and_preserve_desktop_as_a_choice() {
    for (width_dp, height_dp, smallest, diagonal) in [
        (640, 1024, 640, 6.8),
        (1024, 640, 640, 6.8),
        (800, 1280, 800, 6.8),
        (1280, 800, 800, 6.8),
        (800, 1280, 800, 10.3),
        (1280, 800, 800, 10.3),
    ] {
        for mode in [
            TabletLayout::Auto,
            TabletLayout::Split,
            TabletLayout::Desktop,
            TabletLayout::FullWidth,
        ] {
            let mut c = config();
            c.style.density = 2.;
            c.style.screen_width_dp = width_dp;
            c.style.screen_height_dp = height_dp;
            c.style.smallest_width_dp = smallest;
            c.style.diagonal_inches = diagonal;
            c.style.tablet_layout = mode;
            let split =
                mode == TabletLayout::Split || (mode == TabletLayout::Auto && width_dp >= 720);
            let width = width_dp as f32 * c.style.density;
            assert_eq!(
                effective_split(&c, width),
                split,
                "{width_dp}x{height_dp}/{diagonal}/{mode:?}"
            );
            let full = Scene::new(c.clone(), width);
            assert_eq!(full.frame.split_gap > 0., split);
            assert_eq!(
                full.frame.bottom,
                if form_factor(&c, width) == FormFactor::LargeTablet {
                    108.
                } else {
                    100.
                }
            );
            let keys: Vec<_> = full.layout.rows.iter().flatten().collect();
            let count = |label: &str| keys.iter().filter(|key| key.label == label).count();
            assert_eq!(count("g"), if split { 2 } else { 1 });
            assert_eq!(count("v"), if split { 2 } else { 1 });
            assert!(keys.iter().any(|key| key.label == "'"));
            if mode == TabletLayout::Desktop {
                assert_eq!(full.layout.rows[0][0].action, LayoutAction::Tab);
            }
            c.style.mode = SurfaceMode::LayoutPreview;
            let preview = Scene::new(c, 400.);
            assert_eq!(full.layout.rows, preview.layout.rows);
            assert_eq!(preview.frame.split_gap > 0., split);
            if split {
                let scale = 400. / width;
                assert!((preview.frame.split_gap - full.frame.split_gap * scale).abs() < 0.01);
                let top: Vec<_> = full
                    .geometry
                    .iter()
                    .filter(|g| g.bounds.top == 0.)
                    .collect();
                let target_width: f32 = if diagonal >= 8. { 630. * 2. } else { 550. * 2. };
                let cell = target_width.min(full.frame.grid_width * 0.88) / 10.;
                assert!(
                    (top[0].bounds.right - top[0].bounds.left - cell).abs() < 0.01,
                    "{width_dp}x{height_dp}/{mode:?}"
                );
                let inset = if diagonal >= 8. {
                    if width_dp > height_dp { 19. } else { 7. }
                } else if width_dp > height_dp {
                    42.
                } else {
                    30.
                };
                assert_eq!(full.frame.grid_left, inset * 2.);
            }
        }
    }
}
#[test]
fn tablet_letter_and_control_widths_match_all_rows() {
    // Add the measured5dp inner inset to compare actual hit cells here;
    // allow2px for independent raster/geometry edge rounding.
    for (w, h, d, diagonal, q, a, shift, footer) in [
        (640, 1024, 2.5, 6.8, 131., 130., 208., 208.),
        (1024, 640, 2.5, 6.8, 113., 104., 147., 147.),
        (800, 1280, 2., 6.8, 89., 82., 117., 117.),
        (1280, 800, 2., 6.8, 89., 82., 117., 117.),
        (800, 1280, 3., 10.3, 158., 146., 205., 205.),
        (1280, 800, 3., 10.3, 158., 146., 205., 205.),
    ] {
        let mut c = config();
        c.style.density = d;
        c.style.screen_width_dp = w;
        c.style.screen_height_dp = h;
        c.style.smallest_width_dp = w.min(h);
        c.style.diagonal_inches = diagonal;
        let s = Scene::new(c, w as f32 * d);
        let rows: Vec<Vec<_>> = s.layout.rows.iter().map(|r| r.iter().collect()).collect();
        let flat: Vec<_> = rows.iter().flatten().collect();
        let cell = |predicate: &dyn Fn(&ime_layout::LayoutKey) -> bool| {
            let index = flat.iter().position(|key| predicate(key)).unwrap();
            let b = s.geometry[index].bounds;
            b.right - b.left - 10. * d
        };
        for (name, actual, want) in [
            ("q", cell(&|k| k.label == "q"), q),
            ("a", cell(&|k| k.label == "a"), a),
            ("Shift", cell(&|k| k.action == LayoutAction::Shift), shift),
            (
                "?123",
                cell(&|k| k.action == LayoutAction::Page(ime_layout::Page::Symbols)),
                footer,
            ),
        ] {
            assert!(
                (actual - want).abs() <= 2.,
                "{w}x{h}/{diagonal}/{name}: actual={actual}, reference={want}"
            );
        }
        assert_eq!(
            flat.iter().filter(|k| k.label == "'").count(),
            1,
            "Apostrophe remains directly accessible"
        );
        assert!(s.layout.rows.last().unwrap().iter().any(|k| k.label == "'"));
    }
}
#[test]
fn large_full_width_tablet_controls_match_desktop_rows() {
    let mut c = config();
    c.style.density = 3.;
    c.style.screen_width_dp = 800;
    c.style.screen_height_dp = 1280;
    c.style.smallest_width_dp = 800;
    c.style.diagonal_inches = 10.3;
    c.style.tablet_layout = TabletLayout::FullWidth;
    let s = Scene::new(c, 2400.);
    let pad = cap_horizontal_inset(&s.config, s.frame.width);
    let flat: Vec<_> = s.layout.rows.iter().flatten().collect();
    let cap = |matches: &dyn Fn(&ime_layout::LayoutKey) -> bool| {
        let i = flat.iter().position(|k| matches(k)).unwrap();
        let b = s.geometry[i].bounds;
        (
            b.left + s.frame.grid_left + pad,
            b.right - b.left - 2. * pad,
        )
    };
    for (name, actual, want) in [
        ("Tab", cap(&|k| k.action == LayoutAction::Tab), (36., 174.)),
        ("q", cap(&|k| k.label == "q"), (240., 165.)),
        (
            "Caps Lock",
            cap(&|k| k.action == LayoutAction::CapsLock),
            (36., 222.),
        ),
        ("a", cap(&|k| k.label == "a"), (288., 165.)),
        (
            "Shift",
            cap(&|k| k.action == LayoutAction::Shift),
            (36., 318.),
        ),
        (
            "?123",
            cap(&|k| k.action == LayoutAction::Page(ime_layout::Page::Symbols)),
            (36., 144.),
        ),
    ] {
        assert!(
            (actual.0 - want.0).abs() < 0.1 && (actual.1 - want.1).abs() < 0.1,
            "{name}: {actual:?} vs {want:?}"
        );
    }
    assert!(s.layout.rows.last().unwrap().iter().any(|k| k.label == "'"));
}
#[test]
fn full_width_landscape_symbol_caps_match_standard_layout() {
    let mut c = config();
    c.style.density = 2.;
    c.style.screen_width_dp = 1280;
    c.style.screen_height_dp = 800;
    c.style.smallest_width_dp = 800;
    c.style.diagonal_inches = 6.8;
    c.style.tablet_layout = TabletLayout::FullWidth;
    c.request.page = ime_layout::Page::Symbols;
    let s = Scene::new(c, 2560.);
    let padding = cap_horizontal_inset(&s.config, s.frame.width);
    let digit = s.geometry[0].bounds;
    assert_eq!(s.frame.grid_left + digit.left + padding, 52.);
    assert_eq!(digit.right - digit.left - 2. * padding, 224.);
    let index = s
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.action == LayoutAction::Page(ime_layout::Page::MoreSymbols))
        .unwrap();
    let control = s.geometry[index].bounds;
    assert_eq!(s.frame.grid_left + control.left + padding, 52.);
    assert_eq!(control.right - control.left - 2. * padding, 348.);
}
#[test]
fn tablet_modes_preserve_specialized_numeric_phone_and_bracket_topologies() {
    let mut c = config();
    c.style.density = 2.;
    c.style.screen_width_dp = 800;
    c.style.screen_height_dp = 1280;
    c.style.smallest_width_dp = 800;
    c.style.diagonal_inches = 6.8;
    for mode in [
        TabletLayout::Auto,
        TabletLayout::Split,
        TabletLayout::Desktop,
        TabletLayout::FullWidth,
    ] {
        c.style.tablet_layout = mode;
        for arrangement in [
            Arrangement::Gojuon,
            Arrangement::Kana12,
            Arrangement::Godan,
            Arrangement::KanaJis,
            Arrangement::Zhuyin,
            Arrangement::Zhuyin9,
            Arrangement::Pinyin9,
            Arrangement::Stroke,
            Arrangement::Cangjie,
            Arrangement::Quick,
            Arrangement::Shuangpin,
            Arrangement::Wubi,
            Arrangement::Q9,
        ] {
            c.request.arrangement = arrangement;
            assert!(!effective_split(&c, 1600.), "{arrangement:?}/{mode:?}");
            assert_eq!(form_factor(&c, 1600.), FormFactor::Tablet);
        }
        c.request.arrangement = Arrangement::Qwerty;
        for editor in [
            ime_core::EditorKind::Number,
            ime_core::EditorKind::Phone,
            ime_core::EditorKind::DateTime,
        ] {
            c.request.editor = editor;
            assert!(!effective_split(&c, 1600.));
        }
        c.request.editor = ime_core::EditorKind::Text;
        c.request.page = ime_layout::Page::NumberPad;
        assert!(!effective_split(&c, 1600.));
        c.request.page = ime_layout::Page::MoreSymbols;
        let scene = Scene::new(c.clone(), 1600.);
        for label in ["<", ">"] {
            assert!(
                scene
                    .layout
                    .rows
                    .iter()
                    .flatten()
                    .any(|key| key.label == label),
                "{label}/{mode:?}"
            );
        }
        c.request.page = ime_layout::Page::Letters;
    }
    c.style.smallest_width_dp = 411;
    c.style.screen_width_dp = 411;
    c.style.split = true;
    for mode in [
        TabletLayout::Auto,
        TabletLayout::Split,
        TabletLayout::Desktop,
        TabletLayout::FullWidth,
    ] {
        c.style.tablet_layout = mode;
        assert!(
            effective_split(&c, 822.),
            "Explicit landscape split stays available on a phone"
        );
    }
    c.style.split = false;
    assert!(!effective_split(&c, 822.));
}
#[test]
fn full_width_tablets_override_landscape_split_without_changing_rows_or_touch_geometry() {
    for (width_dp, height_dp, diagonal) in [
        (640, 1024, 6.8),
        (1024, 640, 6.8),
        (800, 1280, 10.3),
        (1280, 800, 10.3),
    ] {
        for (locale, arrangement) in [
            ("en-US", Arrangement::Qwerty),
            ("ja-JP", Arrangement::Gojuon),
            ("ja-JP", Arrangement::Kana12),
            ("ja-JP", Arrangement::Godan),
            ("ja-JP", Arrangement::KanaJis),
            ("zh-TW", Arrangement::Zhuyin),
            ("zh-TW", Arrangement::Zhuyin9),
            ("zh-CN", Arrangement::Pinyin9),
            ("zh-CN", Arrangement::Stroke),
            ("zh-TW", Arrangement::Cangjie),
            ("zh-TW", Arrangement::Quick),
            ("zh-CN", Arrangement::Shuangpin),
            ("zh-CN", Arrangement::Wubi),
            ("zh-TW", Arrangement::Q9),
        ] {
            let mut c = config();
            c.style.density = 2.;
            c.style.screen_width_dp = width_dp;
            c.style.screen_height_dp = height_dp;
            c.style.smallest_width_dp = 640;
            c.style.diagonal_inches = diagonal;
            c.request.locale = locale.parse().unwrap();
            c.request.arrangement = arrangement;
            let width = width_dp as f32 * 2.;
            let automatic_form = form_factor(&c, width);
            c.style.tablet_layout = TabletLayout::FullWidth;
            assert_eq!(
                form_factor(&c, width),
                automatic_form,
                "Full width preserves the native tablet topology"
            );
            let unsplit = Scene::new(c.clone(), width);
            c.style.split = true;
            let landscape_preference = Scene::new(c.clone(), width);
            assert!(
                !effective_split(&c, width),
                "{locale}/{arrangement:?}/{width_dp}"
            );
            assert_eq!(landscape_preference.frame.split_gap, 0.);
            assert_eq!(landscape_preference.layout.rows, unsplit.layout.rows);
            assert_eq!(landscape_preference.geometry, unsplit.geometry);
            let nodes = landscape_preference.key_nodes();
            assert!(!nodes.is_empty());
            assert!(nodes.iter().all(|n| n.left >= 0.
                && n.right <= width + 0.01
                && n.right > n.left
                && n.bottom > n.top));
            c.style.mode = SurfaceMode::LayoutPreview;
            let preview = Scene::new(c, 400.);
            assert_eq!(preview.layout.rows, unsplit.layout.rows);
            assert_eq!(preview.frame.split_gap, 0.);
            let scale = 400. / width;
            for (full, small) in landscape_preference
                .geometry
                .iter()
                .zip(preview.geometry.iter())
            {
                assert_eq!(full.index, small.index);
                for (a, b) in [
                    (full.bounds.left, small.bounds.left),
                    (full.bounds.right, small.bounds.right),
                    (full.bounds.top, small.bounds.top),
                    (full.bounds.bottom, small.bounds.bottom),
                ] {
                    assert!(
                        (a * scale - b).abs() < 0.02,
                        "Native preview must use the same touch layout"
                    );
                }
            }
        }
    }
    for (width_dp, height_dp) in [(411, 891), (891, 411)] {
        let mut c = config();
        c.style.screen_width_dp = width_dp;
        c.style.screen_height_dp = height_dp;
        c.style.smallest_width_dp = 411;
        c.style.tablet_layout = TabletLayout::FullWidth;
        assert_eq!(form_factor(&c, width_dp as f32), FormFactor::Compact);
        for split in [false, true] {
            c.style.split = split;
            assert_eq!(
                effective_split(&c, width_dp as f32),
                split,
                "Tablet choice preserves the phone landscape preference"
            );
        }
    }
}
#[test]
fn one_handed_viewports_preserve_native_rows_semantics_and_preview_geometry() {
    for (width_dp, height_dp, smallest, density) in [
        (320, 700, 320, 1.),
        (411, 891, 411, 2.75),
        (891, 411, 411, 2.),
        (800, 1280, 800, 2.),
        (1280, 800, 800, 1.5),
    ] {
        for (locale, arrangement) in [
            ("en-US", Arrangement::Qwerty),
            ("ja-JP", Arrangement::Kana12),
            ("ja-JP", Arrangement::Gojuon),
            ("zh-TW", Arrangement::Zhuyin),
            ("zh-CN", Arrangement::Pinyin9),
        ] {
            let mut c = config();
            c.style.density = density;
            c.style.screen_width_dp = width_dp;
            c.style.screen_height_dp = height_dp;
            c.style.smallest_width_dp = smallest;
            c.style.diagonal_inches = 10.;
            c.style.split = true;
            c.style.tablet_layout = TabletLayout::Desktop;
            c.request.locale = locale.parse().unwrap();
            c.request.arrangement = arrangement;
            let width = width_dp as f32 * density;
            c.style.one_handed = OneHanded::Left;
            let left = Scene::new(c.clone(), width);
            c.style.one_handed = OneHanded::Right;
            let right = Scene::new(c.clone(), width);
            assert_eq!(left.layout.rows, right.layout.rows);
            assert_eq!(left.geometry, right.geometry);
            assert_eq!(left.frame.offset_x, 0.);
            assert!((right.frame.offset_x + right.frame.width - width).abs() < 0.001);
            assert!(right.frame.width / density <= 360.01);
            assert_eq!(right.frame.split_gap, 0.);
            assert_eq!(form_factor(&c, width), FormFactor::Compact);
            let nodes = right.semantic_snapshot().nodes;
            assert!(!nodes.is_empty());
            assert!(
                nodes
                    .iter()
                    .all(|n| n.left >= right.frame.offset_x - 0.01 && n.right <= width + 0.01)
            );
            c.style.mode = SurfaceMode::LayoutPreview;
            let preview = Scene::new(c, 400.);
            let scale = 400. / width;
            assert_eq!(preview.layout.rows, right.layout.rows);
            assert!((preview.frame.width - right.frame.width * scale).abs() < 0.02);
            assert!((preview.frame.offset_x - right.frame.offset_x * scale).abs() < 0.02);
            for (a, b) in right.geometry.iter().zip(preview.geometry.iter()) {
                assert!((a.bounds.left * scale - b.bounds.left).abs() < 0.02);
                assert!((a.bounds.bottom * scale - b.bounds.bottom).abs() < 0.02);
            }
        }
    }
}
#[test]
fn one_handed_keys_and_handles_use_one_native_hit_space_and_cancel_cleanly() {
    for side in [OneHanded::Left, OneHanded::Right] {
        let mut c = config();
        c.style.one_handed = side;
        let mut scene = Scene::new(c, 411.);
        let key = scene
            .semantic_snapshot()
            .nodes
            .into_iter()
            .find(|n| n.text == "q")
            .unwrap();
        let (x, y) = ((key.left + key.right) / 2., (key.top + key.bottom) / 2.);
        scene.screen_pointer(
            PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 100,
            },
            100,
        );
        let typed = scene.screen_pointer(
            PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 150,
            },
            150,
        );
        assert!(typed.iter().any(|n|matches!(n,Notification::Layout(LayoutAction::Input(Action::Text{text,..}))if text=="q")));
        let controls = one_handed_controls(scene.frame, side, scene.config.style.density);
        assert_eq!(controls.len(), 2);
        assert!(
            controls.iter().all(
                |(_, b, _, _)| b.right - b.left >= 48. - 0.01 && b.bottom - b.top >= 48. - 0.01
            )
        );
        let nodes = controls
            .iter()
            .map(|(id, b, next, label)| {
                (
                    SemanticNode {
                        id: *id,
                        label: (*label).into(),
                        text: String::new(),
                        state: String::new(),
                        left: b.left,
                        top: b.top,
                        right: b.right,
                        bottom: b.bottom,
                        selected: false,
                        enabled: true,
                        scrollable: false,
                        has_long_click: false,
                        alternatives: Vec::new(),
                    },
                    UiCommand::OneHanded { side: *next },
                )
            })
            .collect();
        set_controls(&mut scene, nodes);
        let b = controls[0].1;
        let hx = (b.left + b.right) / 2. + scene.frame.offset_x;
        let hy = (b.top + b.bottom) / 2.;
        scene.screen_pointer(
            PointerEvent::Down {
                id: 2,
                x: hx,
                y: hy,
                time: 200,
            },
            200,
        );
        assert!(scene.ui_ripples.held(3400));
        let notice = scene.screen_pointer(
            PointerEvent::Up {
                id: 2,
                x: hx,
                y: hy,
                time: 230,
            },
            230,
        );
        let opposite = if side == OneHanded::Left {
            OneHanded::Right
        } else {
            OneHanded::Left
        };
        assert!(
            notice.iter().any(
                |n| matches!(n,Notification::Ui(UiCommand::OneHanded{side})if *side==opposite)
            )
        );
        assert_eq!(scene.config.style.one_handed, opposite);
        assert!(scene.touch.pressed.is_empty());
        let width = scene.frame.width;
        scene.content(SurfaceContent {
            panel: Panel::Emoji,
            ..Default::default()
        });
        scene.command(UiCommand::SearchEmoji);
        scene.content(SurfaceContent::default());
        assert_eq!(
            scene.frame.width, width,
            "Panel changes must not shrink the viewport repeatedly"
        );
        scene.command(UiCommand::OneHanded {
            side: OneHanded::Off,
        });
        assert_eq!(scene.frame.width, 411.);
        assert_eq!(scene.frame.offset_x, 0.);
    }
}
#[test]
fn empty_one_handed_gutter_never_types_or_steals_an_independent_key() {
    let mut c = config();
    c.style.one_handed = OneHanded::Right;
    let mut scene = Scene::new(c, 411.);
    let q = scene
        .semantic_snapshot()
        .nodes
        .into_iter()
        .find(|n| n.text == "q")
        .unwrap();
    let (x, y) = ((q.left + q.right) / 2., (q.top + q.bottom) / 2.);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 100,
        },
        100,
    );
    assert!(
        scene
            .screen_pointer(
                PointerEvent::Down {
                    id: 2,
                    x: 2.,
                    y,
                    time: 110
                },
                110
            )
            .is_empty()
    );
    let stray = scene.screen_pointer(
        PointerEvent::Up {
            id: 2,
            x: 2.,
            y,
            time: 120,
        },
        120,
    );
    assert!(
        !stray
            .iter()
            .any(|n| matches!(n, Notification::Layout(_) | Notification::Swipe(..)))
    );
    let typed = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 150,
        },
        150,
    );
    assert!(typed.iter().any(
        |n| matches!(n,Notification::Layout(LayoutAction::Input(Action::Text{text,..}))if text=="q")
    ));
    scene.screen_pointer(
        PointerEvent::Down {
            id: 3,
            x,
            y,
            time: 200,
        },
        200,
    );
    let expanded = scene.command(UiCommand::OneHanded {
        side: OneHanded::Off,
    });
    assert!(scene.touch.pressed.is_empty());
    assert!(!expanded.iter().any(|n| matches!(
        n,
        Notification::Layout(LayoutAction::Input(Action::Text { .. }))
    )));
}
#[test]
fn switching_one_handed_side_retires_an_active_resize_contact() {
    let mut c = config();
    c.style.one_handed = OneHanded::Left;
    let mut scene = Scene::new(c.clone(), 411.);
    scene.content(SurfaceContent {
        panel: Panel::Resize,
        ..Default::default()
    });
    set_controls(
        &mut scene,
        vec![(
            SemanticNode {
                id: 3303,
                label: "Resize keyboard from bottom".into(),
                text: String::new(),
                state: String::new(),
                left: 100.,
                top: 100.,
                right: 150.,
                bottom: 148.,
                selected: false,
                enabled: true,
                scrollable: false,
                has_long_click: false,
                alternatives: Vec::new(),
            },
            UiCommand::BeginResize,
        )],
    );
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x: 120.,
            y: 120.,
            time: 100,
        },
        100,
    );
    assert!(scene.resize_drag.is_some());
    assert!(scene.held_ui.is_some());
    c.style.one_handed = OneHanded::Right;
    scene.configure(c, 411.);
    assert!(scene.resize_drag.is_none());
    assert!(scene.held_ui.is_none());
    let stale = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: 120.,
            y: 120.,
            time: 150,
        },
        150,
    );
    assert!(
        !stale
            .iter()
            .any(|n| matches!(n, Notification::Ui(UiCommand::KeyboardHeight { .. })))
    );
}
#[test]
fn held_accent_popup_requests_a_frame_after_all_visual_effects_have_settled() {
    for side in [OneHanded::Off, OneHanded::Left, OneHanded::Right] {
        for animator_scale in [0., 1.] {
            let mut c = config();
            c.style.one_handed = side;
            c.style.previews = false;
            c.style.effect = Effect::None;
            c.style.animator_scale = animator_scale;
            c.style.swipe = true;
            let mut scene = Scene::new(c, 411.);
            let e = scene
                .semantic_snapshot()
                .nodes
                .into_iter()
                .find(|n| n.text == "e")
                .unwrap();
            let (x, y) = ((e.left + e.right) / 2., (e.top + e.bottom) / 2.);
            scene.screen_pointer(
                PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 100,
                },
                100,
            );
            assert_eq!(scene.next_wake(), Some(500));
            assert!(
                !scene.animate(350),
                "No visual work should keep the frame loop alive before the hold deadline"
            );
            assert!(scene.timers(499).is_empty());
            assert!(scene.touch.popup.is_none());
            let notices = scene.timers(500);
            assert!(
                scene
                    .touch
                    .popup
                    .as_ref()
                    .is_some_and(|p| p.items.iter().any(|item| item.choice.label == "é"))
            );
            assert!(
                notices.iter().any(|n| matches!(n, Notification::Dirty)),
                "A timer-created popup must schedule a frame even without a decoder action: {side:?}/{animator_scale}"
            );
            let alternative = scene
                .semantic_snapshot()
                .nodes
                .into_iter()
                .find(|n| n.text == "é")
                .unwrap();
            assert!(
                alternative.left >= scene.frame.offset_x
                    && alternative.right <= scene.frame.offset_x + scene.frame.width + 0.01
            );
            scene.screen_pointer(PointerEvent::Cancel { id: 1 }, 510);
            assert!(scene.touch.popup.is_none());
        }
    }
}
#[test]
fn layout_previews_scale_the_real_keyboard_for_every_row_count_and_form() {
    for (locale, arrangement) in [
        ("en-US", Arrangement::Qwerty),
        ("ja-JP", Arrangement::Gojuon),
        ("ja-JP", Arrangement::Kana12),
        ("zh-CN", Arrangement::Stroke),
        ("zh-TW", Arrangement::Zhuyin),
        ("zh-TW", Arrangement::Zhuyin9),
    ] {
        for tablet in [false, true] {
            let mut configuration = config();
            configuration.request.locale = locale.parse().unwrap();
            configuration.request.arrangement = arrangement;
            configuration.style.density = 2.5;
            configuration.style.screen_width_dp = if tablet { 800 } else { 411 };
            configuration.style.smallest_width_dp = configuration.style.screen_width_dp;
            configuration.style.diagonal_inches = if tablet { 9.3 } else { 6. };
            let full_width =
                configuration.style.screen_width_dp as f32 * configuration.style.density;
            let full = Scene::new(configuration.clone(), full_width);
            configuration.style.mode = SurfaceMode::LayoutPreview;
            let preview = Scene::new(configuration, 600.);
            let scale = 600. / full_width;
            assert_eq!(
                full.layout.rows, preview.layout.rows,
                "{locale} {arrangement:?}"
            );
            assert!(
                (preview.config.style.density - full.config.style.density * scale).abs() < 0.001
            );
            assert_eq!(preview.frame.margin, 0.);
            assert_eq!(preview.frame.bottom, 0.);
            assert!(
                (preview.frame.height
                    - (full.frame.grid_height + full.frame.toolbar_height) * scale)
                    .abs()
                    < 0.01
            );
            assert_eq!(full.geometry.len(), preview.geometry.len());
            for (a, b) in full.geometry.iter().zip(preview.geometry.iter()) {
                for (actual, expected) in [
                    (b.bounds.left, a.bounds.left * scale),
                    (b.bounds.right, a.bounds.right * scale),
                    (b.bounds.top, a.bounds.top * scale),
                    (b.bounds.bottom, a.bounds.bottom * scale),
                ] {
                    assert!(
                        (actual - expected).abs() < 0.02,
                        "{locale} {arrangement:?}: {actual} != {expected}"
                    );
                }
            }
        }
    }
}
#[test]
fn kana_and_chinese_rows_share_the_input_viewport() {
    let mut configuration = config();
    configuration.style.density = 2.75;
    let base = Scene::new(configuration.clone(), 1080.);
    // Visible height excludes the transparent top margin.
    assert_eq!(base.frame.height.ceil() as i32 - 176, 833);
    for (locale, arrangement) in [
        ("ja-JP", Arrangement::Gojuon),
        ("ja-JP", Arrangement::Kana12),
        ("ja-JP", Arrangement::Godan),
        ("ja-JP", Arrangement::KanaJis),
        ("zh-TW", Arrangement::Zhuyin9),
        ("zh-CN", Arrangement::Stroke),
    ] {
        configuration.request.locale = locale.parse().unwrap();
        configuration.request.arrangement = arrangement;
        let scene = Scene::new(configuration.clone(), 1080.);
        assert_eq!(
            scene.frame.height, base.frame.height,
            "{locale} {arrangement:?}"
        );
        assert!(
            (scene.frame.row_height * scene.layout.rows.len() as f32 - scene.frame.grid_height)
                .abs()
                < 0.01
        );
    }
}
#[test]
fn ortholinear_zhuyin_matches_its_independently_measured_phone_viewport() {
    let mut c = config();
    c.request.locale = "zh-TW".parse().unwrap();
    c.request.arrangement = Arrangement::Zhuyin;
    c.style.density = 2.75;
    let scene = Scene::new(c.clone(), 1080.);
    assert_eq!(scene.frame.height.ceil() as i32 - 176, 913);
    assert_eq!(scene.frame.grid_height, 228. * 2.75);
    assert_eq!(scene.frame.toolbar_height, 49. * 2.75);
    assert_eq!(scene.frame.bottom, 55. * 2.75);
    assert_eq!(
        scene
            .layout
            .rows
            .iter()
            .take(4)
            .map(Vec::len)
            .collect::<Vec<_>>(),
        [10; 4]
    );
    let visible_top = 2160. - (scene.frame.height - scene.frame.margin);
    let keys = scene.layout.rows.iter().flatten().collect::<Vec<_>>();
    for (symbol, expected) in [
        ("ㄅ", 1390.),
        ("ㄆ", 1514.),
        ("ㄇ", 1638.),
        ("ㄈ", 1762.),
        ("ㄦ", 1887.),
    ] {
        let g = scene
            .geometry
            .iter()
            .find(|g| keys[g.index as usize].label == symbol)
            .unwrap();
        let cap_top =
            visible_top + scene.frame.grid_top - scene.frame.margin + g.bounds.top + 3. * 2.75;
        assert!(
            (cap_top - expected).abs() <= 1.,
            "{symbol}: {cap_top} != {expected}"
        );
    }
    let last = scene.geometry.last().unwrap();
    assert!((last.bounds.bottom - scene.frame.grid_height).abs() < 0.001);
    let bottom = scene
        .geometry
        .iter()
        .find(|g| keys[g.index as usize].label == "ㄦ")
        .unwrap();
    assert!((bottom.bounds.bottom - bottom.bounds.top - 47.2 * 2.75).abs() < 0.001);
    // A thumbnail preserves the exact physical row proportions, not five
    // equal slices of either the Latin viewport or the preview card.
    c.style.mode = SurfaceMode::LayoutPreview;
    let preview = Scene::new(c.clone(), 540.);
    let scale = preview.config.style.density / scene.config.style.density;
    for (a, b) in scene.geometry.iter().zip(preview.geometry.iter()) {
        assert!((a.bounds.top * scale - b.bounds.top).abs() < 0.001);
        assert!((a.bounds.bottom * scale - b.bounds.bottom).abs() < 0.001);
    }
    // Direct editors and landscape retain their existing safe topology and
    // height policy; nine-key Zhuyin is a separate, unchanged profile.
    for editor in [
        ime_core::EditorKind::Password,
        ime_core::EditorKind::Email,
        ime_core::EditorKind::Number,
    ] {
        c.style.mode = SurfaceMode::Keyboard;
        c.request.editor = editor;
        assert!(!compact_zhuyin(&c, 1080.));
    }
    c.request.editor = ime_core::EditorKind::Text;
    c.request.arrangement = Arrangement::Zhuyin9;
    assert!(!compact_zhuyin(&c, 1080.));
    c.request.arrangement = Arrangement::Zhuyin;
    c.style.screen_width_dp = 891;
    c.style.screen_height_dp = 411;
    assert!(!compact_zhuyin(&c, 1080.));
}

#[test]
fn optional_digits_respect_password_preference_and_keep_symbols_height() {
    for (locale, arrangement) in [
        ("en-US", Arrangement::Qwerty),
        ("de-DE", Arrangement::Qwertz),
        ("fr-FR", Arrangement::Azerty),
    ] {
        let mut c = config();
        c.request.locale = locale.parse().unwrap();
        c.request.arrangement = arrangement;
        let mut scene = Scene::new(c.clone(), 411.);
        let height = scene.frame.height;
        assert_eq!(scene.layout.rows.len(), 4);
        c.style.key_options.number_row = true;
        scene.configure(c.clone(), 411.);
        let taller = scene.frame.height;
        assert!(taller > height);
        assert_eq!(scene.layout.rows.len(), 5);
        let digits = &scene.layout.rows[0];
        assert_eq!(
            digits.iter().map(|k| k.label.as_str()).collect::<String>(),
            "1234567890"
        );
        assert!(digits[0].alternatives.iter().any(|a| a.label == "½"));
        assert!(scene.layout.rows[1].iter().all(|k| k.hint.is_empty()));
        let nodes = scene.key_nodes();
        let first = nodes.iter().find(|n| n.text == "1").unwrap();
        assert!((first.top - scene.frame.grid_top).abs() < 0.1);
        assert!(first.bottom <= nodes.iter().find(|n| n.text == "a").unwrap().top + 0.1);
        c.request.page = ime_layout::Page::Symbols;
        scene.configure(c.clone(), 411.);
        assert_eq!(scene.layout.rows.len(), 4);
        assert_eq!(scene.frame.height, taller);
        c.request.page = ime_layout::Page::Letters;
        c.request.editor = ime_core::EditorKind::Password;
        c.style.key_options.number_row = false;
        scene.configure(c.clone(), 411.);
        assert_eq!(scene.layout.rows.len(), 5);
        let expected = match arrangement {
            Arrangement::Azerty => "azertyuiop",
            Arrangement::Qwertz => "qwertzuiop",
            _ => "qwertyuiop",
        };
        assert_eq!(
            scene.layout.rows[1]
                .iter()
                .map(|k| k.label.as_str())
                .collect::<String>(),
            expected
        );
        c.style.key_options.password_number_row = false;
        c.style.key_options.number_row = true;
        scene.configure(c.clone(), 411.);
        assert_eq!(scene.layout.rows.len(), 4);
        c.request.editor = ime_core::EditorKind::Number;
        scene.configure(c, 411.);
        assert_eq!(
            scene
                .layout
                .rows
                .iter()
                .flatten()
                .filter(|k| k.label == "1")
                .count(),
            1
        );
    }
}

#[test]
fn compact_shortcut_and_punctuation_return_space_to_the_spacebar() {
    let mut c = config();
    let base = native_layout(&c, 411.);
    let original = base.rows.last().unwrap();
    let sum = |row: &Vec<ime_layout::LayoutKey>| row.iter().map(|k| k.width).sum::<f32>();
    let space = |row: &Vec<ime_layout::LayoutKey>| {
        row.iter()
            .find(|k| k.action == LayoutAction::Input(Action::Space))
            .unwrap()
            .width
    };
    c.style.key_options.comma = false;
    c.style.key_options.period = false;
    for (utility, extra) in [
        (UtilityKey::Language, 2.),
        (UtilityKey::Emoji, 2.),
        (UtilityKey::None, 3.),
    ] {
        c.style.key_options.utility = utility;
        let result = native_layout(&c, 411.);
        let row = result.rows.last().unwrap();
        assert_eq!(sum(row), sum(original));
        assert_eq!(space(row), space(original) + extra);
        assert_eq!(
            row.iter().any(|k| k.action == LayoutAction::Language),
            utility == UtilityKey::Language
        );
        assert_eq!(
            row.iter().any(|k| k.action == LayoutAction::Emoji),
            utility == UtilityKey::Emoji
        );
    }
    c.request.editor = ime_core::EditorKind::Email;
    let email = native_layout(&c, 411.);
    for text in ["@", "."] {
        assert!(email.rows.last().unwrap().iter().any(|k| k.label == text));
    }
}
