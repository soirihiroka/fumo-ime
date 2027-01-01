// Analytic spring model based on the Android spring differential equation.
// Reference: AOSP SpringForce / AndroidX SpringSimulation, Apache-2.0.
// Pinned source identities: ime-engine/crates/ime-render/assets/aosp/sources.json.
// No frame-rate-dependent integration; retargets preserve instantaneous velocity.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub damping: f32,
    pub stiffness: f32,
}
impl Spring {
    pub fn new(value: f32, damping: f32, stiffness: f32) -> Self {
        Self {
            value,
            velocity: 0.,
            target: value,
            damping,
            stiffness,
        }
    }
    pub fn effects(value: f32) -> Self {
        Self::new(value, 1., 3800.)
    }
    pub fn spatial(value: f32) -> Self {
        Self::new(value, 0.8, 380.)
    }
    pub fn advance(&mut self, seconds: f64, scale: f32) -> bool {
        if scale <= 0. {
            self.value = self.target;
            self.velocity = 0.;
            return false;
        }
        if seconds <= 0. {
            return self.running();
        }
        let t = seconds / scale as f64;
        let x = (self.value - self.target) as f64;
        let v = self.velocity as f64;
        let w = (self.stiffness.max(0.001) as f64).sqrt();
        let z = self.damping.max(0.) as f64;
        let (position, velocity) = if z > 1. {
            let r1 = -w * (z - (z * z - 1.).sqrt());
            let r2 = -w * (z + (z * z - 1.).sqrt());
            let a = (v - r2 * x) / (r1 - r2);
            let b = x - a;
            (
                a * (r1 * t).exp() + b * (r2 * t).exp(),
                a * r1 * (r1 * t).exp() + b * r2 * (r2 * t).exp(),
            )
        } else if z == 1. {
            let b = v + w * x;
            let e = (-w * t).exp();
            ((x + b * t) * e, (v - w * b * t) * e)
        } else {
            let wd = w * (1. - z * z).sqrt();
            let r = -z * w;
            let b = (v - r * x) / wd;
            let (sin, cos) = (wd * t).sin_cos();
            let p = (r * t).exp() * (x * cos + b * sin);
            (p, r * p + (r * t).exp() * wd * (b * cos - x * sin))
        };
        self.value = self.target + position as f32;
        self.velocity = velocity as f32;
        if !self.running() {
            self.value = self.target;
            self.velocity = 0.;
            return false;
        }
        true
    }
    pub fn running(&self) -> bool {
        (self.value - self.target).abs() >= 0.001 || self.velocity.abs() >= 0.0625
    }
}

/// Android OverScroller's spline fling, in pixels and monotonic milliseconds.
/// The physical coefficient scales with display density, as ViewConfiguration
/// and SplineOverScroller do. No numerical integration depends on frame rate.
#[derive(Clone, Copy, Debug)]
pub struct Fling {
    pub started: u64,
    pub origin: f32,
    duration: f64,
    distance: f64,
}
const fn spline_positions() -> [f64; 101] {
    let mut values = [0.; 101];
    let mut i = 0;
    let mut minimum = 0.;
    while i < 100 {
        let alpha = i as f64 / 100.;
        let mut maximum = 1.;
        let mut x;
        loop {
            x = (minimum + maximum) / 2.;
            let coefficient = 3. * x * (1. - x);
            let tx = coefficient * ((1. - x) * 0.175 + x * 0.35) + x * x * x;
            if (tx - alpha).abs() < 0.00001 {
                break;
            }
            if tx > alpha {
                maximum = x;
            } else {
                minimum = x;
            }
        }
        values[i] = 3. * x * (1. - x) * ((1. - x) * 0.5 + x) + x * x * x;
        i += 1;
    }
    values[100] = 1.;
    values
}
const SPLINE_POSITION: [f64; 101] = spline_positions();
impl Fling {
    pub fn new(velocity: f32, density: f32, origin: f32, started: u64) -> Option<Self> {
        let density = density.max(0.1) as f64;
        let velocity = velocity as f64;
        // Android's default minimum is 50dp/s. Controls and bounds remain owned
        // by the scene; an aborted fling never continues behind a new contact.
        if !velocity.is_finite() || velocity.abs() < 50. * density {
            return None;
        }
        let physical = 9.80665 * 39.37 * 160. * density * 0.84;
        let friction = 0.015;
        let rate = 0.78f64.ln() / 0.9f64.ln();
        let deceleration = (0.35 * velocity.abs() / (friction * physical)).ln();
        Some(Self {
            started,
            origin,
            duration: 1000. * (deceleration / (rate - 1.)).exp(),
            distance: velocity.signum()
                * friction
                * physical
                * (rate / (rate - 1.) * deceleration).exp(),
        })
    }
    pub fn position(&self, now: u64) -> (f32, bool) {
        let progress = (now.saturating_sub(self.started) as f64 / self.duration).clamp(0., 1.);
        let index = (progress * 100.) as usize;
        let fraction = if index >= 100 {
            1.
        } else {
            let local = progress * 100. - index as f64;
            SPLINE_POSITION[index] + (SPLINE_POSITION[index + 1] - SPLINE_POSITION[index]) * local
        };
        (
            (self.origin as f64 + self.distance * fraction) as f32,
            progress < 1.,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn analytic_springs_are_independent_of_frame_partition_and_preserve_velocity() {
        for damping in [0.6, 0.8, 1., 1.4] {
            let mut whole = Spring::new(0., damping, 800.);
            whole.target = 1.;
            whole.velocity = 2.;
            let mut frames = whole;
            whole.advance(0.125, 1.);
            for _ in 0..15 {
                frames.advance(1. / 120., 1.);
            }
            assert!((whole.value - frames.value).abs() < 0.00001);
            assert!((whole.velocity - frames.velocity).abs() < 0.0001);
            let velocity = frames.velocity;
            frames.target = 0.;
            assert_eq!(frames.velocity, velocity);
        }
    }
    #[test]
    fn zero_duration_scale_finishes_without_scheduling_more_frames() {
        let mut spring = Spring::effects(0.);
        spring.target = 1.;
        assert!(!spring.advance(0.016, 0.));
        assert_eq!(spring.value, 1.);
    }
    #[test]
    fn fling_preserves_density_independent_distance_and_is_monotonic() {
        let a = Fling::new(2000., 1., 0., 100).unwrap();
        let b = Fling::new(6000., 3., 0., 100).unwrap();
        let reverse = Fling::new(-2000., 1., 0., 100).unwrap();
        let mut previous = 0.;
        for now in (100..5000).step_by(7) {
            let (position, active) = a.position(now);
            assert!(position >= previous);
            previous = position;
            assert!((b.position(now).0 - position * 3.).abs() < 0.001);
            assert!((reverse.position(now).0 + position).abs() < 0.001);
            if !active {
                assert_eq!(a.position(now + 100).0, position);
            }
        }
        assert!(!a.position(5000).1);
        assert!(Fling::new(49., 1., 0., 0).is_none());
    }
}
