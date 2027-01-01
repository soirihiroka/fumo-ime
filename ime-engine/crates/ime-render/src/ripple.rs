// Patterned control ink, ported from AOSP android-16.0.0_r4.
// Copyright (C) 2020-2021 The Android Open Source Project, Apache-2.0.
// Exact upstream sources and hashes: assets/aosp-ripple/ and the source receipt
// ime-engine/crates/ime-render/assets/aosp-ripple/sources.json. Geometry belongs to ui.rs.
use crate::ui::ControlId;
use std::collections::VecDeque;

const ENTER: f32 = 450.;
const EXIT: f32 = 375.;
const NOISE_DURATION: f32 = 7000.;
// Java integer division in RippleAnimationSession.MAX_NOISE_PHASE.
const MAX_NOISE_PHASE: f32 = 32.;
const MAX_RIPPLES: usize = 16;

#[derive(Clone, Debug)]
pub struct Ripple {
    pub control: u32,
    pub geometry_id: ControlId,
    pub pointer: i64,
    /// Normalized in the control's local bounds, never frozen screen pixels.
    pub hotspot: (f32, f32),
    pub started: u64,
    pub released: Option<u64>,
}
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub progress: f32,
    pub noise_phase: f32,
    pub animating: bool,
}

// PathInterpolator(0.4,0,0.2,1), as used by RippleAnimationSession.
fn fast_out_slow_in(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x == 0. || x == 1. {
        return x;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..18 {
        let t = (lo + hi) / 2.;
        let v = 1. - t;
        let position = 3. * v * v * t * 0.4 + 3. * v * t * t * 0.2 + t * t * t;
        if position < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) / 2.;
    3. * (1. - t) * t * t + t * t * t
}
impl Ripple {
    pub fn sample(&self, now: u64, scale: f32) -> Option<Sample> {
        if !scale.is_finite() || scale <= 0. {
            return self.released.is_none().then_some(Sample {
                progress: 0.5,
                noise_phase: self.started as f32,
                animating: false,
            });
        }
        let elapsed = now.saturating_sub(self.started) as f32 / scale;
        let exit = self
            .released
            .map(|at| (at.saturating_sub(self.started) as f32 / scale).max(ENTER));
        if exit.is_some_and(|at| elapsed >= at + EXIT) {
            return None;
        }
        let progress = if let Some(at) = exit.filter(|at| elapsed >= *at) {
            0.5 + 0.5 * ((elapsed - at) / EXIT).clamp(0., 1.)
        } else {
            0.5 * fast_out_slow_in(elapsed / ENTER)
        };
        Some(Sample {
            progress,
            noise_phase: self.started as f32
                + MAX_NOISE_PHASE * (elapsed / NOISE_DURATION).clamp(0., 1.),
            // AOSP keeps its independent linear noise animator running after
            // the450ms expansion, for up to7000ms while the press is held.
            animating: elapsed < NOISE_DURATION || exit.is_some(),
        })
    }
}

#[derive(Default)]
pub struct Ripples {
    entries: VecDeque<Ripple>,
}
impl Ripples {
    pub fn press(
        &mut self,
        pointer: i64,
        control: u32,
        geometry_id: ControlId,
        hotspot: (f32, f32),
        now: u64,
    ) {
        if ![hotspot.0, hotspot.1].iter().all(|x| x.is_finite()) {
            return;
        }
        self.release(pointer, now);
        if self.entries.len() == MAX_RIPPLES {
            self.entries.pop_front();
        }
        self.entries.push_back(Ripple {
            pointer,
            control,
            geometry_id,
            hotspot: (hotspot.0.clamp(0., 1.), hotspot.1.clamp(0., 1.)),
            started: now,
            released: None,
        });
    }
    pub fn release(&mut self, pointer: i64, now: u64) {
        for ripple in self
            .entries
            .iter_mut()
            .filter(|r| r.pointer == pointer && r.released.is_none())
        {
            ripple.released = Some(now);
        }
    }
    pub fn held(&self, control: u32) -> bool {
        self.entries
            .iter()
            .any(|r| r.control == control && r.released.is_none())
    }
    pub fn advance(&mut self, now: u64, scale: f32) -> bool {
        self.entries.retain(|r| r.sample(now, scale).is_some());
        self.entries
            .iter()
            .any(|r| r.sample(now, scale).is_some_and(|sample| sample.animating))
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn snapshot(&self) -> VecDeque<Ripple> {
        self.entries.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ripple() -> Ripple {
        Ripple {
            control: 1,
            geometry_id: ControlId(1),
            pointer: 3,
            hotspot: (0.1, 0.25),
            started: 1000,
            released: None,
        }
    }
    #[test]
    fn actual_aosp_patterned_progress_and_minimum_hold() {
        let mut r = ripple();
        assert_eq!(r.sample(1000, 1.).unwrap().progress, 0.);
        assert!((r.sample(1225, 1.).unwrap().progress - 0.5 * 0.77556).abs() < 0.0001);
        let full = r.sample(1450, 1.).unwrap();
        assert_eq!(full.progress, 0.5);
        assert!(full.animating);
        r.released = Some(1010);
        assert_eq!(r.sample(1450, 1.).unwrap().progress, 0.5);
        assert!((r.sample(1600, 1.).unwrap().progress - 0.7).abs() < 0.0001);
        assert!(r.sample(1825, 1.).is_none());
    }
    #[test]
    fn held_controls_keep_aosp_noise_running_until_its_end_and_resume_exit_on_release() {
        let mut state = Ripples::default();
        state.press(3, 1, ControlId(1), (0.1, 0.25), 1000);
        assert!(state.advance(1100, 1.));
        assert!(state.advance(1500, 1.));
        assert!(state.held(1));
        let before = state.snapshot()[0].sample(1500, 1.).unwrap();
        let after = state.snapshot()[0].sample(2000, 1.).unwrap();
        assert_eq!(before.progress, after.progress);
        assert_ne!(before.noise_phase, after.noise_phase);
        assert!(state.advance(7999, 1.));
        assert!(!state.advance(8000, 1.));
        state.release(3, 8100);
        assert!(state.advance(8101, 1.));
        assert!(!state.advance(8475, 1.));
        assert!(state.snapshot().is_empty());
    }
    #[test]
    fn reduced_motion_animator_scale_noise_and_bounded_lifetime() {
        let mut r = ripple();
        assert!(!r.sample(1000, 0.).unwrap().animating);
        r.released = Some(1010);
        assert!(r.sample(1010, 0.).is_none());
        assert!(r.sample(2649, 2.).is_some());
        assert!(r.sample(2650, 2.).is_none());
        assert_eq!(ripple().sample(8000, 1.).unwrap().noise_phase, 1032.);
        let mut state = Ripples::default();
        for id in 0..100 {
            state.press(id, id as u32, ControlId(id as u64), (0.5, 0.5), 1000);
            state.release(id, 1010);
        }
        assert_eq!(state.snapshot().len(), MAX_RIPPLES);
        state.advance(2000, 1.);
        assert!(state.snapshot().is_empty());
    }
    #[test]
    fn cubic_curve_uses_android_control_points() {
        let mut previous = 0.;
        for step in 0..101 {
            let value = fast_out_slow_in(step as f32 / 100.);
            assert!(value >= previous);
            previous = value;
        }
        assert!((fast_out_slow_in(0.5) - 0.77556).abs() < 0.0001);
    }
    #[test]
    fn invalid_hotspot_cannot_enter_render_snapshot() {
        let mut state = Ripples::default();
        state.press(1, 1, ControlId(1), (f32::NAN, 0.), 0);
        assert!(state.snapshot().is_empty());
        state.clear();
    }
}
