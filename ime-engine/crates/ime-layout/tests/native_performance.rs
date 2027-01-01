//! Can run as an ordinary release test executable on Android through adb. There
//! is no Android UI, JNI serialization, model download or editor process involved.
use ime_core::{Action, EditorKind};
use ime_layout::*;
use std::{hint::black_box, time::Instant};
fn percentile(samples: &mut [u128], p: usize) -> f64 {
    samples.sort_unstable();
    samples[(samples.len() * p).div_ceil(100).saturating_sub(1)] as f64 / 1000.
}
#[test]
fn adaptive_model_update_and_hit_cost() {
    const SAMPLES: usize = 2000;
    for locale in ["en-US", "ja-JP", "zh-CN"] {
        let layout = resolve_layout(LayoutRequest {
            locale: locale.parse().unwrap(),
            arrangement: Arrangement::Qwerty,
            page: Page::Letters,
            uppercase: false,
            editor: EditorKind::Text,
        });
        let keys: Vec<_> = layout.rows.iter().flatten().cloned().collect();
        let e = keys.iter().position(|key| key.label == "e").unwrap();
        let touch = KeyboardInteraction::new(layout, 1080., 154., false, 2.75);
        touch.set_swipe_enabled(false);
        let base = touch.geometry();
        let b = base[e].bounds;
        let x = b.right + COMPACT_KEYCAP_HORIZONTAL_INSET_DP * 2.75 * 0.5;
        let y = (b.top + b.bottom) / 2.;
        let mut likely_e = vec![0.; keys.len()];
        likely_e[e] = 0.8;
        let mut likely_r = vec![0.; keys.len()];
        likely_r[e + 1] = 0.8;
        // Also verify the frozen-origin model with an update while pressed.
        touch.update_probabilities(likely_e.clone());
        assert_eq!(
            touch
                .pointer(PointerEvent::Down {
                    id: 1,
                    x,
                    y,
                    time: 0
                })
                .pressed,
            vec![e as u32]
        );
        touch.update_probabilities(likely_r.clone());
        let released = touch.pointer(PointerEvent::Up {
            id: 1,
            x,
            y,
            time: 10,
        });
        assert!(
            matches!(&released.actions[0],LayoutAction::Input(Action::Text{text,..}) if text=="e")
        );
        assert_eq!(
            touch
                .pointer(PointerEvent::Down {
                    id: 2,
                    x,
                    y,
                    time: 20
                })
                .pressed,
            vec![e as u32 + 1]
        );
        touch.cancel_all();
        let mut update_samples = Vec::with_capacity(SAMPLES);
        let mut hit_samples = Vec::with_capacity(SAMPLES);
        for i in 0..SAMPLES + 200 {
            let probabilities = if i % 2 == 0 { &likely_e } else { &likely_r };
            let before = Instant::now();
            touch.update_probabilities(probabilities.clone());
            let update = before.elapsed().as_nanos();
            let before = Instant::now();
            let hit = touch.pointer(PointerEvent::Down {
                id: 3,
                x,
                y,
                time: 100 + i as u64 * 10,
            });
            let down = before.elapsed().as_nanos();
            black_box(hit);
            touch.cancel_all();
            if i >= 200 {
                update_samples.push(update);
                hit_samples.push(down);
            }
        }
        let update_p50 = percentile(&mut update_samples, 50);
        let update_p95 = percentile(&mut update_samples, 95);
        let hit_p50 = percentile(&mut hit_samples, 50);
        let hit_p95 = percentile(&mut hit_samples, 95);
        println!(
            "NATIVE_ADAPTIVE locale={locale} n={SAMPLES} release={} update_p50_us={update_p50:.3} update_p95_us={update_p95:.3} down_snapshot_p50_us={hit_p50:.3} down_snapshot_p95_us={hit_p95:.3}",
            !cfg!(debug_assertions)
        );
        if !cfg!(debug_assertions) {
            assert!(
                update_p95 < 1000.,
                "Adaptive update p95 must stay below 1 ms"
            );
            assert!(
                hit_p95 < 1000.,
                "Native hit plus visual snapshot p95 must stay below 1 ms"
            );
        }
    }
}
