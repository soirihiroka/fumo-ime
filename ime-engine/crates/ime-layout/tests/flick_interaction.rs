use ime_core::{Action, EditorKind};
use ime_layout::*;
fn keyboard(
    arrangement: Arrangement,
    density: f32,
) -> (KeyboardInteraction, Vec<LayoutKey>, Vec<KeyGeometry>) {
    let layout = resolve_layout(LayoutRequest {
        locale: "ja-JP".parse().unwrap(),
        arrangement,
        page: Page::Letters,
        uppercase: false,
        editor: EditorKind::Text,
    });
    let keys = layout.rows.iter().flatten().cloned().collect();
    let touch = KeyboardInteraction::new(layout, 500. * density, 80. * density, false, density);
    // The native model itself guards directional keys from accidental glide.
    touch.set_swipe_enabled(true);
    let geometry = touch.geometry();
    (touch, keys, geometry)
}
fn center(geometry: &[KeyGeometry], index: usize) -> (f32, f32) {
    let b = geometry[index].bounds;
    ((b.left + b.right) / 2., (b.top + b.bottom) / 2.)
}
fn index(keys: &[LayoutKey], label: &str) -> usize {
    keys.iter().position(|key| key.label == label).unwrap()
}
fn down(t: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    t.pointer(PointerEvent::Down {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
fn moving(t: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    t.pointer(PointerEvent::Move {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
fn up(t: &KeyboardInteraction, id: i64, p: (f32, f32), time: u64) -> InteractionUpdate {
    t.pointer(PointerEvent::Up {
        id,
        x: p.0,
        y: p.1,
        time,
    })
}
fn exact_text(update: &InteractionUpdate) -> String {
    update
        .actions
        .iter()
        .map(|action| match action {
            LayoutAction::Input(Action::Text { text, .. }) => text.as_str(),
            other => panic!("Unexpected flick result {other:?}"),
        })
        .collect()
}
#[test]
fn center_taps_keep_kana_cycle_actions_and_native_cross_geometry() {
    let (t, keys, g) = keyboard(Arrangement::Kana12, 1.);
    let a = index(&keys, "あ");
    let p = center(&g, a);
    let update = down(&t, 1, p, 0);
    assert_eq!(update.pressed, vec![a as u32]);
    assert_eq!(update.previews[0].label, "あ");
    let popup = update.popup.unwrap();
    assert_eq!(popup.items.len(), 5);
    assert_eq!(popup.selected, 0);
    assert!(popup.items[1].bounds.right <= popup.items[0].bounds.left + 0.01);
    assert!(popup.items[2].bounds.bottom <= popup.items[0].bounds.top + 0.01);
    assert!(popup.items[3].bounds.left >= popup.items[0].bounds.right - 0.01);
    assert!(popup.items[4].bounds.top >= popup.items[0].bounds.bottom - 0.01);
    assert!(update.trails.is_empty());
    assert_eq!(
        up(&t, 1, p, 50).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "あ".into() })]
    );
}
#[test]
fn directional_flicks_keep_the_down_key_across_other_keys_and_outside_grid() {
    for density in [1., 2.75, 3.] {
        let (t, keys, g) = keyboard(Arrangement::Kana12, density);
        let a = index(&keys, "あ");
        let p = center(&g, a);
        for (i, (dx, dy, kana, selected)) in [
            (-350., 0., "い", 1),
            (0., -200., "う", 2),
            (350., 0., "え", 3),
            (0., 350., "お", 4),
        ]
        .into_iter()
        .enumerate()
        {
            let time = i as u64 * 1000;
            down(&t, 1, p, time);
            let target = (p.0 + dx * density, p.1 + dy * density);
            let update = moving(&t, 1, target, time + 20);
            assert_eq!(update.pressed, vec![a as u32]);
            assert_eq!(update.previews[0].label, kana);
            assert_eq!(update.popup.unwrap().selected, selected);
            assert!(update.trails.is_empty());
            assert_eq!(exact_text(&up(&t, 1, target, time + 40)), kana);
        }
    }
}
#[test]
fn cancel_invalid_samples_and_reused_pointers_never_commit_a_flick() {
    let (t, keys, g) = keyboard(Arrangement::Kana12, 1.);
    let p = center(&g, index(&keys, "か"));
    down(&t, 2, p, 0);
    moving(&t, 2, (p.0 + 50., p.1), 10);
    let cancelled = t.pointer(PointerEvent::Cancel { id: 2 });
    assert!(cancelled.actions.is_empty());
    assert!(cancelled.popup.is_none());
    assert!(up(&t, 2, p, 20).actions.is_empty());
    down(&t, 2, p, 30);
    let invalid = up(&t, 2, (f32::NAN, p.1), 40);
    assert!(invalid.actions.is_empty());
    assert!(invalid.pressed.is_empty());
    down(&t, 2, p, 50);
    assert_eq!(
        up(&t, 2, p, 60).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "か".into() })]
    );
}
#[test]
fn simultaneous_flicks_keep_independent_origins_previews_and_selections() {
    let (t, keys, g) = keyboard(Arrangement::Kana12, 1.);
    let a = center(&g, index(&keys, "あ"));
    let ka = center(&g, index(&keys, "か"));
    down(&t, 1, a, 0);
    down(&t, 2, ka, 5);
    moving(&t, 1, (a.0 - 90., a.1), 10);
    let update = moving(&t, 2, (ka.0 + 90., ka.1), 15);
    assert_eq!(update.pressed.len(), 2);
    assert_eq!(
        update
            .previews
            .iter()
            .map(|p| p.label.as_str())
            .collect::<Vec<_>>(),
        vec!["い", "け"]
    );
    assert_eq!(exact_text(&up(&t, 1, (a.0 - 90., a.1), 20)), "い");
    let remaining = t.advance(1000);
    assert_eq!(
        remaining.popup.unwrap().key_index,
        index(&keys, "か") as u32
    );
    assert_eq!(remaining.previews[0].label, "け");
    assert!(remaining.actions.is_empty());
    assert_eq!(exact_text(&up(&t, 2, (ka.0 + 90., ka.1), 1010)), "け");
}
#[test]
fn long_holds_keep_directional_selection_and_delayed_up_uses_event_time() {
    let (t, keys, g) = keyboard(Arrangement::Kana12, 1.);
    let p = center(&g, index(&keys, "た"));
    down(&t, 1, p, 100);
    let held = t.advance(1500);
    assert!(held.actions.is_empty());
    assert_eq!(held.popup.unwrap().selected, 0);
    // Processing clock is beyond HOLD, but this physically quick UP is queued.
    assert_eq!(
        up(&t, 1, p, 150).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "た".into() })]
    );
    down(&t, 2, p, 2000);
    moving(&t, 2, (p.0, p.1 - 90.), 2020);
    t.advance(5000);
    assert_eq!(exact_text(&up(&t, 2, (p.0, p.1 - 90.), 2040)), "つ");
    down(&t, 3, p, 6000);
    moving(&t, 3, (p.0 + 90., p.1), 6030);
    assert!(
        up(&t, 3, (p.0 - 90., p.1), 6020).actions.is_empty(),
        "Out-of-order UP must cancel rather than retarget"
    );
}
#[test]
fn godan_directional_consonants_and_shortcuts_survive_finger_departure() {
    let (t, keys, g) = keyboard(Arrangement::Godan, 1.);
    let a = center(&g, index(&keys, "A"));
    let k = center(&g, index(&keys, "K"));
    down(&t, 1, a, 0);
    assert_eq!(exact_text(&up(&t, 1, (a.0, a.1 - 90.), 20)), "<");
    down(&t, 2, k, 30);
    assert_eq!(exact_text(&up(&t, 2, (k.0 + 100., k.1), 50)), "g");
}

#[test]
fn kana_cycle_timeout_confirms_using_actual_release_times_and_cancel_keeps_cycle() {
    let (t, keys, g) = keyboard(Arrangement::Kana12, 1.);
    let p = center(&g, index(&keys, "あ"));
    down(&t, 1, p, 0);
    assert_eq!(
        up(&t, 1, p, 20).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "あ".into() })]
    );
    down(&t, 1, p, 100);
    assert_eq!(
        up(&t, 1, p, 120).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "あ".into() })]
    );
    down(&t, 2, p, 200);
    t.pointer(PointerEvent::Cancel { id: 2 });
    down(&t, 3, p, 250);
    assert_eq!(
        up(&t, 3, p, 270).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "あ".into() })]
    );
    // A timer running later cannot turn a physically quick tap into a new chunk.
    down(&t, 1, p, 300);
    t.advance(2000);
    assert_eq!(
        up(&t, 1, p, 320).actions,
        vec![LayoutAction::Input(Action::KanaKey { kana: "あ".into() })]
    );
    down(&t, 1, p, 1100);
    assert_eq!(
        up(&t, 1, p, 1120).actions,
        vec![
            LayoutAction::Input(Action::MoveCursor { delta: 0 }),
            LayoutAction::Input(Action::KanaKey { kana: "あ".into() })
        ]
    );
}
