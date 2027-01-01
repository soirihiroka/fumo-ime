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
#[test]
fn angle_brackets_are_direct_keys_at_the_observed_phone_positions() {
    for locale in ["en-US", "zh-CN", "ja-JP"] {
        let layout = resolve_layout(request(locale, Page::MoreSymbols));
        let bottom = &layout.rows[3];
        assert_eq!(bottom[1].label, if locale == "ja-JP" { "＜" } else { "<" });
        assert_eq!(bottom[4].label, if locale == "ja-JP" { "＞" } else { ">" });
        assert_eq!(bottom[2].action, LayoutAction::Page(Page::NumberPad));
        assert_eq!(bottom[5].action, LayoutAction::Input(Action::Enter));
        assert!(!bottom[1].alternatives.is_empty());
        assert!(!bottom[4].alternatives.is_empty());
    }
}
#[test]
fn tablet_topology_preserves_letters_apostrophe_navigation_and_all_symbols() {
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        for page in [Page::Letters, Page::Symbols, Page::MoreSymbols] {
            let compact = resolve_layout(request(locale, page));
            let tablet =
                resolve_layout_for_form(request(locale, page), FormFactor::LargeTablet, false);
            assert_eq!(tablet.rows.len(), 4);
            assert_eq!(tablet.rows[0][0].action, LayoutAction::Tab);
            assert_eq!(
                tablet.rows[0].last().unwrap().action,
                LayoutAction::Input(Action::Delete)
            );
            assert_eq!(tablet.rows[1][0].action, LayoutAction::CapsLock);
            assert_eq!(
                tablet.rows[1].last().unwrap().action,
                LayoutAction::Input(Action::Enter)
            );
            let keys: Vec<_> = tablet.rows.iter().flatten().collect();
            assert!(
                keys.iter()
                    .any(|k| k.action == LayoutAction::MoveTextCursor { delta: -1 })
            );
            assert!(
                keys.iter()
                    .any(|k| k.action == LayoutAction::MoveTextCursor { delta: 1 })
            );
            for key in compact.rows.iter().flatten().filter(|k| {
                k.style != KeyStyle::Spacer
                    && matches!(k.action, LayoutAction::Input(Action::Text { .. }))
            }) {
                assert!(
                    keys.iter().any(|candidate| candidate.action == key.action),
                    "missing {} in {locale}/{page:?}",
                    key.label
                );
            }
            if page == Page::Letters {
                assert!(keys.iter().any(|k| k.label == "'"));
            } else {
                assert!(
                    keys.iter()
                        .any(|k| k.action == LayoutAction::Page(Page::NumberPad))
                );
            }
            let geometry = geometry(tablet, 2400., 198., false);
            for (i, a) in geometry.iter().enumerate() {
                assert!(a.bounds.left >= 0. && a.bounds.right <= 2400.01);
                for b in geometry.iter().skip(i + 1) {
                    assert!(
                        a.bounds.right <= b.bounds.left + 0.01
                            || b.bounds.right <= a.bounds.left + 0.01
                            || a.bounds.bottom <= b.bounds.top + 0.01
                            || b.bounds.bottom <= a.bounds.top + 0.01
                    );
                }
            }
        }
    }
}
#[test]
fn split_tablet_boundary_letters_are_reachable_from_either_thumb() {
    let layout = resolve_layout_for_form(request("en-US", Page::Letters), FormFactor::Tablet, true);
    for (row, letter) in [(1, "g"), (2, "v")] {
        assert_eq!(
            layout.rows[row]
                .iter()
                .filter(|k| k.label == letter)
                .count(),
            2
        );
    }
    assert!(layout.rows.last().unwrap().iter().any(|k| k.label == "'"));
    let geometry = geometry_with_spanning_space(layout.clone(), 1472., 112., 392.);
    let wider = geometry_with_spanning_space(layout.clone(), 2072., 112., 992.);
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    let space = geometry
        .iter()
        .find(|g| keys[g.index as usize].action == LayoutAction::Input(Action::Space))
        .unwrap();
    assert!(space.bounds.left < 736. && space.bounds.right > 736.);
    for (a, b) in geometry
        .iter()
        .zip(wider.iter())
        .filter(|(g, _)| g.bounds.top == 336.)
    {
        let delta = (b.bounds.right - b.bounds.left) - (a.bounds.right - a.bounds.left);
        let expected = if keys[a.index as usize].action == LayoutAction::Input(Action::Space) {
            600.
        } else {
            0.
        };
        assert!(
            (delta - expected).abs() < 0.01,
            "Only Space absorbs tablet width growth"
        );
    }
    let top: Vec<_> = geometry.iter().filter(|g| g.bounds.top == 0.).collect();
    assert!((top[5].bounds.left - top[4].bounds.right - 392.).abs() < 0.01);
}
