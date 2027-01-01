use super::*;

#[test]
fn stationary_space_hold_latches_broad_dialog_without_inserting_space() {
    let mut scene = language_scene(5);
    let (x, y) = space_position(&scene);
    let old = scene.frame.height;
    scene.screen_pointer(
        PointerEvent::Down {
            id: 7,
            x,
            y,
            time: 0,
        },
        0,
    );
    let opened = scene.timers(500);
    assert!(scene.language_picker);
    assert!(scene.frame.height > old + 300.);
    assert!(
        !opened
            .iter()
            .any(|n| matches!(n, Notification::Layout(LayoutAction::LanguagePicker)))
    );
    let raw_y = y + 760. - old;
    let projected = scene.project_pointer_y(y, raw_y);
    assert!(
        ((scene.frame.height - projected) - (old - y)).abs() < 0.001,
        "Resizing cannot move a stationary contact by a pixel"
    );
    let up = scene.screen_pointer(
        PointerEvent::Up {
            id: 7,
            x,
            y: projected,
            time: 550,
        },
        550,
    );
    assert!(scene.language_picker);
    assert!(scene.space_language.is_none());
    assert!(!up.iter().any(|n| matches!(
        n,
        Notification::Layout(_) | Notification::Ui(UiCommand::SelectLanguage { .. })
    )));
    scene.command(UiCommand::ClosePopup);
    assert_eq!(scene.frame.height, old);
    assert_eq!(scene.overlay_inset(), 0.);
}
#[test]
fn space_drag_selects_only_the_row_physically_entered_on_release() {
    {
        let held = false;
        let mut scene = language_scene(5);
        let (x, y) = space_position(&scene);
        scene.screen_pointer(
            PointerEvent::Down {
                id: 9,
                x,
                y,
                time: 0,
            },
            0,
        );
        if held {
            scene.timers(500);
        } else {
            scene.screen_pointer(
                PointerEvent::Move {
                    id: 9,
                    x,
                    y: y - 28.,
                    time: 50,
                },
                50,
            );
        }
        let dialog = scene.language_dialog();
        let row = dialog.rows[2];
        let (rx, ry) = ((row.left + row.right) / 2., (row.top + row.bottom) / 2.);
        // Another finger cannot steal the captured space contact.
        scene.screen_pointer(
            PointerEvent::Down {
                id: 10,
                x: rx,
                y: ry,
                time: 510,
            },
            510,
        );
        assert!(scene.held_ui.is_none());
        scene.screen_pointer(
            PointerEvent::Move {
                id: 9,
                x: rx,
                y: ry,
                time: 520,
            },
            520,
        );
        assert_eq!(scene.language_hover, Some(2));
        let released = scene.screen_pointer(
            PointerEvent::Up {
                id: 9,
                x: rx,
                y: ry,
                time: 550,
            },
            550,
        );
        assert_eq!(released.iter().filter(|n|matches!(n,Notification::Ui(UiCommand::SelectLanguage{id}) if id=="language-2")).count(),1);
        assert!(!scene.language_picker);
        assert_eq!(scene.overlay_inset(), 0.);
        assert!(scene.touch.pressed.is_empty());
    }
}
#[test]
fn space_picker_outside_release_latches_cancel_and_outside_tap_dismiss() {
    let mut scene = language_scene(3);
    let (x, y) = space_position(&scene);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        },
        0,
    );
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y: y - 28.,
            time: 50,
        },
        50,
    );
    let up = scene.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: 0.,
            y: 0.,
            time: 80,
        },
        80,
    );
    assert!(!scene.language_picker && !scene.quick_language);
    assert!(
        !up.iter()
            .any(|n| matches!(n, Notification::Ui(UiCommand::SelectLanguage { .. })))
    );
    scene.command(UiCommand::Languages);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 2,
            x: 0.,
            y: 0.,
            time: 100,
        },
        100,
    );
    scene.screen_pointer(
        PointerEvent::Up {
            id: 2,
            x: 0.,
            y: 0.,
            time: 140,
        },
        140,
    );
    assert!(!scene.language_picker);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 200,
        },
        200,
    );
    scene.timers(700);
    let cancelled = scene.screen_pointer(PointerEvent::Cancel { id: 1 }, 750);
    assert!(scene.language_picker);
    assert!(
        !cancelled
            .iter()
            .any(|n| matches!(n, Notification::Ui(UiCommand::SelectLanguage { .. })))
    );
}
#[test]
fn captured_language_drag_scrolls_long_lists_at_the_edge() {
    let mut scene = language_scene(40);
    let (x, y) = space_position(&scene);
    scene.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        },
        0,
    );
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y: y - 28.,
            time: 50,
        },
        50,
    );
    let dialog = scene.language_dialog();
    let y = dialog.body.bottom - 10.;
    scene.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y,
            time: 520,
        },
        520,
    );
    scene.animate(520);
    scene.animate(620);
    assert!(scene.panel_scroll > 0.);
    assert!(scene.language_hover.is_some());
    scene.cancel(700);
    assert!(!scene.language_picker);
    assert_eq!(scene.overlay_inset(), 0.);
}

#[test]
fn active_language_identity_survives_layout_overrides_and_shared_locales() {
    let mut c = config();
    let ids = [
        "zh_TW:qwerty",
        "zh_TW:zhuyin",
        "zh_TW:zhuyin9",
        "zh_TW:cangjie",
        "zh_TW:quick",
        "zh_TW:q9",
        "zh_CN:pinyin9",
        "zh_CN:shuangpin",
        "zh_CN:wubi",
        "zh_CN:stroke",
        "ja_JP:qwerty",
        "ja_JP:kana12",
        "ja_JP:godan",
        "ja_JP:kana_jis",
    ];
    c.languages = ids
        .iter()
        .map(|id| ime_layout::Alternative {
            label: id.to_string(),
            action: LayoutAction::SelectLanguage { id: id.to_string() },
        })
        .collect();
    // Numeric/email/symbol editor overrides can all render a common layout.
    c.request.arrangement = Arrangement::Qwerty;
    c.request.page = ime_layout::Page::Symbols;
    for (index, id) in ids.iter().enumerate() {
        c.active_language_id = id.to_string();
        assert_eq!(crate::languages::selected(&c), Some(index));
    }
}

#[test]
fn quick_and_full_language_switchers_have_distinct_lifecycles() {
    let mut quick = language_scene(5);
    let (x, y) = space_position(&quick);
    let height = quick.frame.height;
    quick.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        },
        0,
    );
    quick.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x,
            y: y - 28.,
            time: 40,
        },
        40,
    );
    assert!(quick.quick_language);
    assert!(!quick.language_picker);
    assert_eq!(quick.frame.height, height);
    assert!(
        quick.language_hover.is_some(),
        "First quick frame previews the release choice"
    );
    let dialog = quick.language_dialog();
    let row = dialog.rows[1];
    let point = ((row.left + row.right) / 2., (row.top + row.bottom) / 2.);
    let up = quick.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: point.0,
            y: point.1,
            time: 80,
        },
        80,
    );
    assert!(!quick.modal());
    assert!(
        up.iter().any(
            |n| matches!(n,Notification::Ui(UiCommand::SelectLanguage{id})if id=="language-1")
        )
    );
    let mut full = language_scene(5);
    let (x, y) = space_position(&full);
    full.screen_pointer(
        PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        },
        0,
    );
    full.timers(500);
    assert!(full.language_picker);
    assert!(!full.quick_language);
    assert!(full.frame.height > height);
    let row = full.language_dialog().rows[1];
    let point = ((row.left + row.right) / 2., (row.top + row.bottom) / 2.);
    full.screen_pointer(
        PointerEvent::Move {
            id: 1,
            x: point.0,
            y: point.1,
            time: 520,
        },
        520,
    );
    let up = full.screen_pointer(
        PointerEvent::Up {
            id: 1,
            x: point.0,
            y: point.1,
            time: 560,
        },
        560,
    );
    assert!(
        full.language_picker,
        "Long press opens an independent latched popup"
    );
    assert!(
        !up.iter()
            .any(|n| matches!(n, Notification::Ui(UiCommand::SelectLanguage { .. })))
    );
}
