use ime_core::Action;
use ime_layout::*;

fn keyboard(enabled: bool) -> (KeyboardInteraction, impl Fn(&str) -> (f32, f32)) {
    let layout = resolve_layout(LayoutRequest {
        locale: "en-US".parse().unwrap(),
        arrangement: Arrangement::Qwerty,
        page: Page::Letters,
        uppercase: false,
        editor: ime_core::EditorKind::Text,
    });
    let keys: Vec<_> = layout.rows.iter().flatten().cloned().collect();
    let keyboard = KeyboardInteraction::new(layout, 1000., 100., false, 1.);
    keyboard.set_swipe_enabled(enabled);
    let bounds = keyboard.geometry();
    (keyboard, move |text| {
        let i = keys
            .iter()
            .position(|k| {
                k.label == text
                    || (text == "Delete" && k.action == LayoutAction::Input(Action::Delete))
            })
            .unwrap();
        let b = bounds[i].bounds;
        ((b.left + b.right) / 2., (b.top + b.bottom) / 2.)
    })
}
fn down(k: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    k.pointer(PointerEvent::Down {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
fn up(k: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    k.pointer(PointerEvent::Up {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
fn moving(k: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    k.pointer(PointerEvent::Move {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
#[test]
fn overlapping_taps_publish_both_contacts_and_lifts_do_not_emit_text() {
    let (k, p) = keyboard(true);
    down(&k, 1, p("p"), 100);
    down(&k, 2, p("e"), 200);
    let update = up(&k, 2, p("e"), 220);
    let LayoutAction::Input(Action::Swipe { strokes }) = &update.actions[0] else {
        panic!()
    };
    assert_eq!(strokes.len(), 2);
    assert!(strokes.iter().any(|s| s.text == "e" && s.finished));
    assert!(strokes.iter().any(|s| s.text == "p" && !s.finished));
    assert_eq!(moving(&k, 1, p("o"), 300).trails.len(), 1);
    assert!(k.advance(800).popup.is_none());
    let update = up(&k, 1, p("l"), 900);
    assert!(update.trails.is_empty());
    assert!(
        update
            .actions
            .iter()
            .all(|a| matches!(a, LayoutAction::Input(Action::Swipe { .. })))
    );
}
#[test]
fn second_finger_joining_a_slide_cannot_open_a_long_press_popup() {
    let (k, p) = keyboard(true);
    down(&k, 1, p("n"), 100);
    moving(&k, 1, p("i"), 200);
    down(&k, 2, p("c"), 250);
    up(&k, 1, p("i"), 300);
    let held = k.advance(700);
    assert!(held.popup.is_none());
    assert!(held.actions.is_empty());
    assert_eq!(moving(&k, 2, p("e"), 750).trails.len(), 1);
    assert!(
        up(&k, 2, p("e"), 800)
            .actions
            .iter()
            .any(|a| matches!(a, LayoutAction::Input(Action::Swipe { .. })))
    );
}

#[test]
fn cancellation_and_reused_pointer_ids() {
    let (k, p) = keyboard(true);
    down(&k, 1, p("p"), 100);
    let id = moving(&k, 1, p("o"), 200).trails[0].id;
    assert_eq!(
        k.cancel_all().actions,
        vec![LayoutAction::Input(Action::CancelSwipe { id })]
    );
    assert!(up(&k, 1, p("l"), 300).actions.is_empty());
    down(&k, 1, p("p"), 400);
    assert_ne!(moving(&k, 1, p("o"), 500).trails[0].id, id);
}
#[test]
fn commands_retire_held_traces_and_disabled_mode_keeps_classic_taps() {
    let (k, p) = keyboard(true);
    down(&k, 1, p("p"), 100);
    moving(&k, 1, p("o"), 200);
    down(&k, 2, p("Delete"), 210);
    let update = k.advance(620);
    assert!(
        update
            .actions
            .contains(&LayoutAction::Input(Action::Delete))
    );
    assert!(
        update
            .actions
            .iter()
            .any(|a| matches!(a, LayoutAction::Input(Action::CancelSwipe { .. })))
    );
    assert!(moving(&k, 1, p("l"), 630).trails.is_empty());
    assert!(!up(&k, 1, p("l"), 640).actions.iter().any(|a| matches!(
        a,
        LayoutAction::Input(Action::Swipe { .. } | Action::Text { .. })
    )));
    let (k, p) = keyboard(false);
    down(&k, 1, p("a"), 100);
    assert!(
        matches!(&up(&k,1,p("a"),200).actions[0],LayoutAction::Input(Action::Text {text,..}) if text=="a")
    );
}
#[test]
fn stationary_holds_open_alternatives_and_invalid_moves_cancel() {
    let (k, p) = keyboard(true);
    down(&k, 1, p("e"), 100);
    assert!(k.advance(501).popup.is_some());
    assert!(
        up(&k, 1, p("e"), 520)
            .actions
            .iter()
            .all(|a| !matches!(a, LayoutAction::Input(Action::Swipe { .. })))
    );
    down(&k, 1, p("p"), 600);
    moving(&k, 1, p("o"), 700);
    let update = moving(&k, 1, (f32::NAN, 0.), 800);
    assert!(update.trails.is_empty());
    assert!(matches!(
        update.actions[0],
        LayoutAction::Input(Action::CancelSwipe { .. })
    ));
}
