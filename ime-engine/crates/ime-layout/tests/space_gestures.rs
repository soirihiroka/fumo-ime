use ime_core::{Action, EditorKind};
use ime_layout::*;

fn keyboard(locale: &str, density: f32) -> (KeyboardInteraction, f32, f32) {
    let layout = resolve_layout(LayoutRequest {
        locale: locale.parse().unwrap(),
        arrangement: Arrangement::Qwerty,
        page: Page::Letters,
        uppercase: false,
        editor: EditorKind::Text,
    });
    let index = layout
        .rows
        .iter()
        .flatten()
        .position(|key| key.action == LayoutAction::Input(Action::Space))
        .unwrap();
    let runtime = KeyboardInteraction::new(layout, 411. * density, 59. * density, false, density);
    let bounds = runtime.geometry()[index].bounds;
    (
        runtime,
        (bounds.left + bounds.right) / 2.,
        (bounds.top + bounds.bottom) / 2.,
    )
}

#[test]
fn space_hold_and_upward_drag_request_one_scene_owned_picker() {
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        for density in [1., 3.] {
            for hold in [false, true] {
                let (k, x, y) = keyboard(locale, density);
                k.pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 0,
                });
                let opened = if hold {
                    k.advance(500)
                } else {
                    k.pointer(PointerEvent::Move {
                        id: 1,
                        x,
                        y: y - 28. * density,
                        time: 40,
                    })
                };
                assert_eq!(opened.actions, vec![LayoutAction::LanguagePicker]);
                assert_eq!(opened.quick_language, !hold);
                assert!(
                    opened.popup.is_none(),
                    "The scene owns broad dialog artwork, never an alternatives strip"
                );
                assert!(k.advance(1000).actions.is_empty());
                assert!(
                    k.pointer(PointerEvent::Move {
                        id: 1,
                        x: 600. * density,
                        y: -200. * density,
                        time: 1050
                    })
                    .actions
                    .is_empty()
                );
                assert!(
                    k.pointer(PointerEvent::Up {
                        id: 1,
                        x,
                        y,
                        time: 1100
                    })
                    .actions
                    .is_empty()
                );
                k.pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 1200,
                });
                assert_eq!(
                    k.pointer(PointerEvent::Up {
                        id: 1,
                        x,
                        y,
                        time: 1240
                    })
                    .actions,
                    vec![LayoutAction::Input(Action::Space)]
                );
            }
        }
    }
}

#[test]
fn cancelling_space_language_activation_never_inserts_text() {
    let (k, x, y) = keyboard("en-US", 1.);
    for all in [false, true] {
        k.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        assert_eq!(
            k.pointer(PointerEvent::Move {
                id: 1,
                x,
                y: y - 30.,
                time: 50
            })
            .actions,
            vec![LayoutAction::LanguagePicker]
        );
        let cancelled = if all {
            k.cancel_all()
        } else {
            k.pointer(PointerEvent::Cancel { id: 1 })
        };
        assert!(cancelled.actions.is_empty());
        assert!(cancelled.pressed.is_empty());
        assert!(
            k.pointer(PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 100
            })
            .actions
            .is_empty()
        );
    }
}

#[test]
fn space_cursor_drag_stays_active_outside_vertical_band_until_lift() {
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        for density in [1., 3.] {
            for direction in [-1., 1.] {
                let (k, x, y) = keyboard(locale, density);
                k.pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 0,
                });
                let started = k.pointer(PointerEvent::Move {
                    id: 1,
                    x: x - 36. * density,
                    y,
                    time: 40,
                });
                assert_eq!(
                    started.actions,
                    vec![LayoutAction::MoveTextCursor { delta: -3 }]
                );
                // Vertical drift must neither stop scrubbing nor open the language
                // chooser, even when returning across the original horizontal origin.
                let far_y = y + direction * 300. * density;
                for (distance, delta, time) in [(-60., -2, 80), (-12., 4, 120), (24., 3, 160)] {
                    let moved = k.pointer(PointerEvent::Move {
                        id: 1,
                        x: x + distance * density,
                        y: far_y,
                        time,
                    });
                    assert_eq!(moved.actions, vec![LayoutAction::MoveTextCursor { delta }]);
                    assert!(moved.popup.is_none());
                    assert!(moved.wake_at.is_none());
                }
                assert!(k.advance(1000).actions.is_empty());
                let released = k.pointer(PointerEvent::Up {
                    id: 1,
                    x,
                    y: far_y,
                    time: 1100,
                });
                assert_eq!(
                    released.actions,
                    vec![LayoutAction::MoveTextCursor { delta: -2 }]
                );
                assert!(released.pressed.is_empty());
                k.pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 1200,
                });
                assert_eq!(
                    k.pointer(PointerEvent::Up {
                        id: 1,
                        x,
                        y,
                        time: 1240
                    })
                    .actions,
                    vec![LayoutAction::Input(Action::Space)]
                );
            }
        }
    }
}

#[test]
fn cancelling_space_cursor_drag_resets_mode_for_next_contact() {
    let (k, x, y) = keyboard("en-US", 1.);
    for all in [false, true] {
        k.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 0,
        });
        k.pointer(PointerEvent::Move {
            id: 1,
            x: x - 36.,
            y,
            time: 40,
        });
        let cancelled = if all {
            k.cancel_all()
        } else {
            k.pointer(PointerEvent::Cancel { id: 1 })
        };
        assert!(cancelled.pressed.is_empty());
        assert!(cancelled.actions.is_empty());
        assert!(
            k.pointer(PointerEvent::Up {
                id: 1,
                x,
                y: -200.,
                time: 100
            })
            .actions
            .is_empty()
        );
        k.pointer(PointerEvent::Down {
            id: 1,
            x,
            y,
            time: 200,
        });
        let next = k.pointer(PointerEvent::Move {
            id: 1,
            x,
            y: y - 30.,
            time: 250,
        });
        assert_eq!(next.actions, vec![LayoutAction::LanguagePicker]);
        k.cancel_all();
    }
}
