//! Native preprocessing/readout for the MIT Compose Keyboard spatial TCN.
//! Model source: xxparthparekhxx/keyboard, commit
//! 01cc732a04bf2c9c5aba45b12bf40d5efd25adbf, Copyright2026 Parth Parekh.
//! Mathematical implementation follows its time sampler, SG features and DCT
//! head. The ONNX graph takes [1,8,64], outputs [1,32,64] and [1,32].
use crate::{Codebook, Error};

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub t_ms: f64,
}

/// Published float32 correlation kernels; the derivative sign is intentional.
#[allow(clippy::excessive_precision)] // Keep the published coefficients verbatim.
pub const KERNELS: [[f32; 7]; 3] = [
    [
        -0.095238097,
        0.14285715,
        0.2857143,
        0.33333334,
        0.2857143,
        0.14285715,
        -0.095238097,
    ],
    [
        0.10714286,
        0.071428575,
        0.035714287,
        1.306862e-17,
        -0.035714287,
        -0.071428575,
        -0.10714286,
    ],
    [
        0.11904762,
        2.0816682e-17,
        -0.071428575,
        -0.095238097,
        -0.071428575,
        -2.0816682e-17,
        0.11904762,
    ],
];

fn interpolate(points: &[(f64, f64)], target: f64) -> f64 {
    let right = points.partition_point(|p| p.0 <= target);
    if right == 0 {
        return points[0].1;
    }
    if right == points.len() {
        return points[right - 1].1;
    }
    let a = points[right - 1];
    let b = points[right];
    if b.0 == a.0 {
        return b.1;
    }
    a.1 + (target - a.0) / (b.0 - a.0) * (b.1 - a.1)
}

/// Two-stage uniform TIME sampling:60Hz, then64points, not arc-length sampling.
/// Inputs already share the model's normalized coordinate box with the keys.
pub fn resample(points: &[Point]) -> Result<[[f32; 64]; 2], Error> {
    if points.len() < 2
        || points.len() > 10000
        || points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.t_ms.is_finite())
    {
        return Err(Error::Emissions);
    }
    let mut points = points.to_vec();
    points.sort_by(|a, b| a.t_ms.total_cmp(&b.t_ms));
    let first = points[0].t_ms;
    let duration = points.last().unwrap().t_ms - first;
    if duration <= 0. || duration > 20000. {
        return Err(Error::Emissions);
    }
    let count = ((duration / 1000. * 60.) as usize + 1).max(2);
    let mut result = [[0.; 64]; 2];
    for (axis, out) in result.iter_mut().enumerate() {
        let raw = points
            .iter()
            .map(|p| {
                (
                    p.t_ms - first,
                    if axis == 0 { p.x as f64 } else { p.y as f64 },
                )
            })
            .collect::<Vec<_>>();
        let hz = (0..count)
            .map(|i| {
                let t = duration * i as f64 / (count - 1) as f64;
                (t, interpolate(&raw, t))
            })
            .collect::<Vec<_>>();
        for (i, value) in out.iter_mut().enumerate() {
            *value = interpolate(&hz, duration * i as f64 / 63.) as f32;
        }
    }
    Ok(result)
}

/// Row-major8×64 SG features. Clamp padding matches Torch `replicate`.
pub fn features(xy: &[[f32; 64]; 2]) -> [f32; 512] {
    let mut out = [0.; 512];
    for axis in 0..2 {
        for (derivative, kernel) in KERNELS.iter().enumerate() {
            for t in 0..64 {
                let mut value = 0.;
                for (j, &weight) in kernel.iter().enumerate() {
                    let at = (t as isize + j as isize - 3).clamp(0, 63) as usize;
                    value = xy[axis][at].mul_add(weight, value);
                }
                out[(derivative * 2 + axis) * 64 + t] = value;
            }
        }
    }
    let mut last_theta = 0.;
    for t in 0..64 {
        let vx = out[2 * 64 + t];
        let vy = out[3 * 64 + t];
        out[6 * 64 + t] = (vx * vx + vy * vy + 1e-8).sqrt();
        let theta = vy.atan2(vx);
        let delta = if t == 0 { 0. } else { theta - last_theta };
        last_theta = theta;
        out[7 * 64 + t] = ((delta + std::f32::consts::PI).rem_euclid(2. * std::f32::consts::PI)
            - std::f32::consts::PI)
            .clamp(-2., 2.);
    }
    out
}

/// Immutable geometry-conditioned64DCT basis, computed once per native layout.
pub struct SpectralHead {
    basis: Vec<[f32; 64]>,
    aliases: Vec<Vec<usize>>,
}
impl SpectralHead {
    /// Codebook rectangles and trace coordinates must be in the SAME normalized
    /// coordinate box. No language-dependent or target-dependent transform.
    pub fn new(book: &Codebook) -> Self {
        let basis = book
            .keys()
            .iter()
            .map(|key| {
                let x = (key.left + key.right) * 0.5;
                let y = (key.top + key.bottom) * 0.5;
                let mut row = [0.; 64];
                for u in 0..8 {
                    for v in 0..8 {
                        row[u * 8 + v] = (std::f32::consts::PI * u as f32 * x).cos()
                            * (std::f32::consts::PI * v as f32 * y).cos();
                    }
                }
                row
            })
            .collect();
        Self {
            basis,
            aliases: book.physical_aliases().to_vec(),
        }
    }
    /// T×(K+1) normalized log emissions, blank LAST; arbitrary runtime K.
    pub fn emissions(&self, coefficients: &[f32], gates: &[f32]) -> Result<Vec<f32>, Error> {
        if gates.is_empty()
            || gates.len() > 512
            || coefficients.len() != gates.len() * 64
            || !coefficients.iter().chain(gates).all(|v| v.is_finite())
        {
            return Err(Error::Emissions);
        }
        let keys = self.basis.len();
        let mut output = Vec::with_capacity(gates.len() * (self.aliases.len() + 1));
        let mut logits = vec![0.; keys];
        for (row, &gate) in coefficients.chunks(64).zip(gates) {
            for (logit, basis) in logits.iter_mut().zip(&self.basis) {
                *logit = row.iter().zip(basis).map(|(a, b)| a * b).sum::<f32>();
            }
            let high = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let lse = high + logits.iter().map(|v| (*v - high).exp()).sum::<f32>().ln();
            // Stable log sigmoid for both the emit gate and its blank complement.
            let softplus = |v: f32| v.max(0.) + (-v.abs()).exp().ln_1p();
            // Two physical halves of a split key are one lexical code. Sum
            // probabilities before CTC so either physical center is usable.
            for group in &self.aliases {
                let high = group
                    .iter()
                    .map(|&i| logits[i])
                    .fold(f32::NEG_INFINITY, f32::max);
                let logical = high
                    + group
                        .iter()
                        .map(|&i| (logits[i] - high).exp())
                        .sum::<f32>()
                        .ln();
                output.push(logical - lse - softplus(-gate));
            }
            output.push(-softplus(gate));
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Key;
    #[test]
    fn time_sampler_preserves_dwell_and_order_not_arc_length() {
        let input = [
            Point {
                x: 0.,
                y: 0.,
                t_ms: 0.,
            },
            Point {
                x: 0.,
                y: 0.,
                t_ms: 700.,
            },
            Point {
                x: 1.,
                y: 1.,
                t_ms: 1000.,
            },
        ];
        let xy = resample(&input).unwrap();
        assert_eq!(xy[0][0], 0.);
        assert_eq!(xy[0][63], 1.);
        assert_eq!(xy[0][32], 0.);
        assert!(xy[0][50] > 0.);
        let reverse = [input[2], input[1], input[0]];
        assert_eq!(xy, resample(&reverse).unwrap());
    }
    #[test]
    fn native_sg_features_are_finite_and_keep_published_derivative_sign() {
        let xy =
            std::array::from_fn(|axis| std::array::from_fn(|i| i as f32 / 63. * (axis + 1) as f32));
        let out = features(&xy);
        assert!(out.iter().all(|v| v.is_finite()));
        assert!((out[32] - 32. / 63.).abs() < 1e-6);
        assert!((out[2 * 64 + 32] + 1. / 63.).abs() < 1e-6);
        assert!((out[3 * 64 + 32] + 2. / 63.).abs() < 1e-6);
        assert!(out[4 * 64 + 32].abs() < 1e-6);
        assert!(out[7 * 64 + 32].abs() < 1e-5);
    }
    #[test]
    fn dynamic_unicode_spectral_keys_and_extreme_gates_stay_normalized() {
        for count in [2, 26, 37, 64] {
            let book = Codebook::new(
                (0..count)
                    .map(|i| Key {
                        native_id: i,
                        code: char::from_u32(0x3105 + i).unwrap().to_string(),
                        left: i as f32 / count as f32,
                        top: 0.2,
                        right: (i as f32 + 0.8) / count as f32,
                        bottom: 0.4,
                    })
                    .collect(),
            )
            .unwrap();
            let head = SpectralHead::new(&book);
            let coefficients = vec![0.; 64 * 3];
            let out = head.emissions(&coefficients, &[-100., 0., 100.]).unwrap();
            for row in out.chunks(count as usize + 1) {
                assert!(row.iter().all(|v| v.is_finite()));
                assert!((row.iter().map(|v| v.exp()).sum::<f32>() - 1.).abs() < 1e-5);
            }
            assert!((out[count as usize + 1].exp() - 0.5 / count as f32).abs() < 1e-6);
        }
    }
    #[test]
    fn split_physical_aliases_recognize_either_half_without_losing_probability() {
        let keys = [("g", 0.1), ("g", 0.9), ("v", 0.5)]
            .into_iter()
            .enumerate()
            .map(|(i, (code, x))| Key {
                native_id: i as u32,
                code: code.into(),
                left: x - 0.03,
                top: 0.4,
                right: x + 0.03,
                bottom: 0.6,
            })
            .collect::<Vec<_>>();
        assert!(matches!(
            Codebook::new(keys.clone()),
            Err(Error::DuplicateCode)
        ));
        let book = Codebook::with_physical_aliases(keys).unwrap();
        assert_eq!(book.logical_key_count(), 2);
        assert_eq!(book.encode_chars("ggv").unwrap(), vec![0, 0, 1]);
        let head = SpectralHead::new(&book);
        for direction in [-1., 1.] {
            let mut coefficients = [0.; 64];
            coefficients[8] = 4. * direction;
            let out = head.emissions(&coefficients, &[0.]).unwrap();
            assert_eq!(out.len(), 3);
            assert!(out[0] > out[1]);
            assert!((out.iter().map(|v| v.exp()).sum::<f32>() - 1.).abs() < 1e-6);
        }
    }
}
