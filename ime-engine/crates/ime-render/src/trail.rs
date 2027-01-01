//! Bounded, smoothed swipe ribbon. The feather is vertex alpha, so rendering
//! needs one GPU mesh and no blur layer, bitmap or JNI point transfer.
use ime_core::SwipePoint;

#[derive(Default)]
pub(crate) struct Mesh {
    pub positions: Vec<(f32, f32)>,
    pub colors: Vec<u32>,
    pub indices: Vec<u16>,
}
pub(crate) struct Style {
    pub width: f32,
    pub taper: f32,
    pub glow: bool,
    pub color: u32,
    pub age: u64,
    pub offset: (f32, f32),
}
#[derive(Clone, Copy)]
struct Sample {
    x: f32,
    y: f32,
    age: f32,
}
impl Sample {
    fn mix(self, rhs: Self, t: f32) -> Self {
        Self {
            x: self.x + (rhs.x - self.x) * t,
            y: self.y + (rhs.y - self.y) * t,
            age: self.age + (rhs.age - self.age) * t,
        }
    }
    fn distance(self, rhs: Self) -> f32 {
        (self.x - rhs.x).hypot(self.y - rhs.y)
    }
}
const BANDS: [f32; 15] = [
    -4., -3., -2., -1.5, -1., -0.7, -0.35, 0., 0.35, 0.7, 1., 1.5, 2., 3., 4.,
];
fn opacity(radius: f32, glow: bool) -> f32 {
    let r = radius.abs();
    let core = (1. - r * r).max(0.).powi(2) * 0.86;
    let halo = if glow {
        0.16 * (-r * r / 3.).exp() * (1. - (r / 4.).powi(4)).max(0.)
    } else {
        0.
    };
    (core + halo).min(1.)
}
fn vertex(mesh: &mut Mesh, point: (f32, f32), color: u32, alpha: f32) {
    mesh.positions.push(point);
    mesh.colors.push(
        (color & 0x00ffffff)
            | ((((color >> 24) as f32 * alpha.clamp(0., 1.)).round() as u32) << 24),
    );
}
fn quad(mesh: &mut Mesh, a: usize, b: usize, c: usize, d: usize) {
    mesh.indices
        .extend([a as u16, b as u16, c as u16, c as u16, b as u16, d as u16]);
}
pub(crate) fn ribbon(points: &[SwipePoint], style: Style) -> Mesh {
    let mut mesh = Mesh::default();
    if style.age >= 220 || points.len() < 2 || !style.width.is_finite() || style.width <= 0. {
        return mesh;
    }
    let end = points.last().unwrap().time;
    let samples: Vec<_> = points
        .iter()
        .rev()
        .take(48)
        .take_while(|p| end.saturating_sub(p.time) + style.age < 220)
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| Sample {
            x: p.x,
            y: p.y,
            age: (end.saturating_sub(p.time) + style.age) as f32,
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if samples.len() < 2 {
        return mesh;
    }
    // Midpoint quadratic curves remove angular sample joins without ringing or
    // overshooting a sharp reversal. At most eight subdivisions per input point.
    let mut smooth = vec![samples[0]];
    let step = (style.width * 0.3).clamp(2., 5.);
    let mut start = samples[0];
    for i in 1..samples.len() {
        let control = samples[i];
        let finish = if i + 1 < samples.len() {
            control.mix(samples[i + 1], 0.5)
        } else {
            control
        };
        let count = ((start.distance(control) + control.distance(finish)) / step)
            .ceil()
            .clamp(1., 8.) as usize;
        for j in 1..=count {
            let t = j as f32 / count as f32;
            let value = start.mix(control, t).mix(control.mix(finish, t), t);
            if smooth.last().unwrap().distance(value) > 0.05 {
                smooth.push(value);
            }
        }
        start = finish;
    }
    if smooth.len() < 2 {
        return mesh;
    }
    let mut distances = vec![0.; smooth.len()];
    for i in 1..smooth.len() {
        distances[i] = distances[i - 1] + smooth[i - 1].distance(smooth[i]);
    }
    let total = *distances.last().unwrap();
    if total < 0.1 {
        return mesh;
    }
    let bands = if style.glow {
        &BANDS[..]
    } else {
        &BANDS[4..=10]
    };
    let taper = style.taper.clamp(0., 1.);
    let radii: Vec<_> = distances
        .iter()
        .map(|d| style.width * 0.5 * (1. - taper + taper * (d / total).sqrt()))
        .collect();
    let fades: Vec<_> = smooth
        .iter()
        .zip(&distances)
        .map(|(s, d)| {
            let tail = (d / (total * 0.12).max(style.width)).clamp(0., 1.);
            (1. - s.age / 220.).clamp(0., 1.).powf(1.5) * tail * tail * (3. - 2. * tail)
        })
        .collect();
    let mut head_direction = (1., 0.);
    for (i, sample) in smooth.iter().enumerate() {
        let previous = smooth[i.saturating_sub(1)];
        let next = smooth[(i + 1).min(smooth.len() - 1)];
        let dx = next.x - previous.x;
        let dy = next.y - previous.y;
        let length = dx.hypot(dy).max(0.001);
        let tangent = (dx / length, dy / length);
        head_direction = tangent;
        for band in bands {
            vertex(
                &mut mesh,
                (
                    sample.x - tangent.1 * radii[i] * band + style.offset.0,
                    sample.y + tangent.0 * radii[i] * band + style.offset.1,
                ),
                style.color,
                fades[i] * opacity(*band, style.glow),
            );
        }
        if i > 0 {
            for j in 0..bands.len() - 1 {
                let a = (i - 1) * bands.len() + j;
                quad(&mut mesh, a, a + 1, a + bands.len(), a + bands.len() + 1);
            }
        }
    }
    // A feathered semicircle joins the head cross-section without a square end
    // or an overlapping bright disk. Every ring uses the same radial profile.
    let head = *smooth.last().unwrap();
    let radius = *radii.last().unwrap();
    let fade = *fades.last().unwrap();
    let rings: Vec<_> = bands.iter().copied().filter(|r| *r >= 0.).collect();
    let base = mesh.positions.len();
    const ARC: usize = 12;
    for ring in &rings {
        for k in 0..=ARC {
            let angle = -std::f32::consts::FRAC_PI_2 + k as f32 / ARC as f32 * std::f32::consts::PI;
            let (sin, cos) = angle.sin_cos();
            vertex(
                &mut mesh,
                (
                    head.x
                        + radius * ring * (head_direction.0 * cos - head_direction.1 * sin)
                        + style.offset.0,
                    head.y
                        + radius * ring * (head_direction.1 * cos + head_direction.0 * sin)
                        + style.offset.1,
                ),
                style.color,
                fade * opacity(*ring, style.glow),
            );
        }
    }
    for r in 1..rings.len() {
        for j in 0..ARC {
            let a = base + (r - 1) * (ARC + 1) + j;
            quad(&mut mesh, a, a + 1, a + ARC + 1, a + ARC + 2);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    fn style() -> Style {
        Style {
            width: 8.,
            taper: 0.8,
            glow: true,
            color: 0xffabcdef,
            age: 0,
            offset: (0., 0.),
        }
    }
    #[test]
    fn bounded_finite_mesh_for_long_reversing_input() {
        let points: Vec<_> = (0..10_000)
            .map(|i| SwipePoint {
                x: if i % 2 == 0 { 0. } else { 100. },
                y: i as f32 % 60.,
                time: i / 2,
            })
            .collect();
        let mesh = ribbon(&points, style());
        assert!(mesh.positions.len() < 6000);
        assert!(
            mesh.positions
                .iter()
                .all(|(x, y)| x.is_finite() && y.is_finite())
        );
        assert!(
            mesh.indices
                .iter()
                .all(|i| (*i as usize) < mesh.positions.len())
        );
        assert_eq!(mesh.positions.len(), mesh.colors.len());
        assert!(!mesh.indices.is_empty());
    }
    #[test]
    fn fade_and_soft_edges_and_retirement() {
        let points = [
            SwipePoint {
                x: 0.,
                y: 0.,
                time: 0,
            },
            SwipePoint {
                x: 100.,
                y: 0.,
                time: 100,
            },
        ];
        let fresh = ribbon(&points, style());
        let mut old = style();
        old.age = 100;
        let old = ribbon(&points, old);
        assert_eq!(fresh.colors[0] >> 24, 0);
        assert!(fresh.colors.iter().any(|c| c >> 24 > 200));
        assert!(
            old.colors.iter().map(|c| c >> 24).max() < fresh.colors.iter().map(|c| c >> 24).max()
        );
        let mut retired = style();
        retired.age = 220;
        assert!(ribbon(&points, retired).positions.is_empty());
    }
    #[test]
    fn coincident_and_invalid_coordinates_are_harmless() {
        let points = [SwipePoint {
            x: 4.,
            y: 8.,
            time: 0,
        }; 4];
        assert!(ribbon(&points, style()).positions.is_empty());
        let points = [SwipePoint {
            x: f32::NAN,
            y: 8.,
            time: 0,
        }; 4];
        assert!(ribbon(&points, style()).positions.is_empty());
    }
}
