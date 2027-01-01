//! Experimental per-channel int8 encoder acceleration. Decoder and remaining
//! operations stay in Burn's float32 CPU backend. Calibration never clips data.
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android as platform;
#[cfg(not(target_os = "android"))]
mod reference;
#[cfg(not(target_os = "android"))]
use reference as platform;

use crate::{SpeechError, failed};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct NpuStats {
    pub device: String,
    pub executed: u64,
    pub used: u64,
    pub calibrated: u64,
    pub cpu_fallbacks: u64,
    pub compilations: u64,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct OperationSupport {
    pub operation: String,
    pub precision: String,
    pub shape: String,
    pub supported: bool,
    pub error: String,
}
#[derive(Clone, Debug)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct DeviceCapabilities {
    pub name: String,
    pub version: String,
    pub device_type: i32,
    pub feature_level: i64,
    pub operations: Vec<OperationSupport>,
}
pub(crate) fn capabilities() -> Result<Vec<DeviceCapabilities>, SpeechError> {
    platform::capabilities().map_err(failed)
}

pub(crate) fn device_description() -> Result<String, SpeechError> {
    platform::device_description().map_err(failed)
}

pub(super) struct Parameters {
    pub input: usize,
    pub output: usize,
    pub weights: Vec<i8>,
    pub scales: Vec<f32>,
    pub bias: Vec<f32>,
}
struct Entry {
    key: (u64, u32, u32),
    graph: platform::Graph,
    bytes: usize,
}
struct State {
    graphs: VecDeque<Entry>,
    bytes: usize,
    stats: NpuStats,
}
pub(crate) struct Session {
    state: Mutex<State>,
    next: AtomicU64,
}
impl Session {
    pub fn new() -> Result<Arc<Self>, SpeechError> {
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                graphs: VecDeque::new(),
                bytes: 0,
                stats: NpuStats {
                    device: device_description()?,
                    ..Default::default()
                },
            }),
            next: AtomicU64::new(0),
        }))
    }
    pub fn stats(&self) -> NpuStats {
        self.state.lock().unwrap().stats.clone()
    }
    fn invalidate(&self, id: u64) {
        let mut state = self.state.lock().unwrap();
        state.graphs.retain(|e| e.key.0 != id);
        state.bytes = state.graphs.iter().map(|e| e.bytes).sum();
    }
    fn execute(
        &self,
        id: u64,
        parameters: &Arc<Parameters>,
        input_scale: f32,
        output_scale: f32,
        data: &[u8],
    ) -> Result<Vec<u8>, String> {
        let mut state = self.state.lock().unwrap();
        let key = (id, input_scale.to_bits(), output_scale.to_bits());
        let entry = if let Some(index) = state.graphs.iter().position(|e| e.key == key) {
            state.graphs.remove(index).unwrap()
        } else {
            // Driver allocations are opaque. Bound graph count and a conservative
            // weight/buffer estimate globally, not independently in every layer.
            let bytes =
                parameters.weights.len() * 4 + 128 * (parameters.input + parameters.output) * 4;
            const BUDGET: usize = 256 * 1024 * 1024;
            if bytes > BUDGET {
                return Err("Encoder layer exceeds Hexagon graph budget".into());
            }
            while state.bytes + bytes > BUDGET || state.graphs.len() >= 128 {
                if let Some(old) = state.graphs.pop_front() {
                    state.bytes -= old.bytes;
                } else {
                    break;
                }
            }
            let graph = platform::Graph::new(parameters.clone(), input_scale, output_scale)?;
            state.bytes += bytes;
            state.stats.compilations += 1;
            Entry { key, graph, bytes }
        };
        let result = entry.graph.execute(data);
        if result.is_ok() {
            state.stats.executed += 1;
        }
        state.graphs.push_back(entry);
        result
    }
}

/// One fixed 128-row graph per encoder Linear; short tails are zero padded.
/// A model owns its own accelerator state, never a global enable/disable flag.
pub(crate) struct Linear {
    session: Arc<Session>,
    parameters: Arc<Parameters>,
    original_weights: Option<Vec<f32>>,
    input_divisors: Vec<f32>,
    id: u64,
    input_scale: f32,
    output_scale: f32,
    disabled: bool,
    needs_validation: bool,
    recalibrations: usize,
}
impl Linear {
    pub fn new(
        session: Arc<Session>,
        input: usize,
        output: usize,
        weights: Vec<f32>,
        bias: Vec<f32>,
    ) -> Self {
        let id = session.next.fetch_add(1, Ordering::Relaxed);
        Self {
            session,
            original_weights: Some(weights),
            input_divisors: vec![1.; input],
            parameters: Arc::new(Parameters {
                input,
                output,
                weights: Vec::new(),
                scales: Vec::new(),
                bias,
            }),
            id,
            input_scale: 0.,
            output_scale: 0.,
            disabled: false,
            needs_validation: true,
            recalibrations: 0,
        }
    }

    // Balance activation outliers against each input column's weight range.
    // (x / s) * (w * s) preserves the float32 dense operation before rounding.
    // Original weights are needed only for this first local calibration.
    fn balance(&mut self, input: &[f32]) {
        let Some(weights) = self.original_weights.take() else {
            return;
        };
        let width = self.parameters.input;
        let mut activation_max = vec![0f32; width];
        let mut weight_max = vec![0f32; width];
        for row in input.chunks_exact(width) {
            for (maximum, value) in activation_max.iter_mut().zip(row) {
                *maximum = maximum.max(value.abs());
            }
        }
        for row in weights.chunks_exact(width) {
            for (maximum, value) in weight_max.iter_mut().zip(row) {
                *maximum = maximum.max(value.abs());
            }
        }
        self.input_divisors = activation_max
            .iter()
            .zip(&weight_max)
            .map(|(a, w)| (a.max(1e-6) / w.max(1e-6)).sqrt().clamp(1e-3, 1e3))
            .collect();
        let mut quantized = Vec::with_capacity(weights.len());
        let scales = weights
            .chunks_exact(width)
            .map(|row| {
                let balanced: Vec<f32> = row
                    .iter()
                    .zip(&self.input_divisors)
                    .map(|(w, s)| w * s)
                    .collect();
                let scale = balanced
                    .iter()
                    .map(|v| v.abs())
                    .fold(0f32, f32::max)
                    .max(1e-6)
                    / 127.;
                quantized.extend(
                    balanced
                        .iter()
                        .map(|v| (v / scale).round().clamp(-127., 127.) as i8),
                );
                scale
            })
            .collect();
        self.parameters = Arc::new(Parameters {
            input: width,
            output: self.parameters.output,
            weights: quantized,
            scales,
            bias: self.parameters.bias.clone(),
        });
    }

    pub fn forward(
        &mut self,
        input: &[f32],
        mut cpu: impl FnMut() -> Vec<f32>,
    ) -> Result<Vec<f32>, String> {
        if self.disabled {
            self.session.state.lock().unwrap().stats.cpu_fallbacks += 1;
            return Ok(cpu());
        }
        self.balance(input);
        let balanced: Vec<f32> = input
            .iter()
            .enumerate()
            .map(|(i, x)| x / self.input_divisors[i % self.parameters.input])
            .collect();
        let input = balanced.as_slice();
        let maximum = input.iter().map(|v| v.abs()).fold(0f32, f32::max);
        let mut reference = None;
        if self.input_scale == 0. || maximum > self.input_scale * 127. {
            let output = cpu();
            self.calibrate(maximum, &output);
            if self.disabled {
                self.session.state.lock().unwrap().stats.cpu_fallbacks += 1;
                return Ok(output);
            }
            reference = Some(output);
        }
        if self.needs_validation && reference.is_none() {
            reference = Some(cpu());
        }
        let quantized: Vec<u8> = input
            .iter()
            .map(|v| ((v / self.input_scale).round() + 128.).clamp(0., 255.) as u8)
            .collect();
        let mut raw =
            Vec::with_capacity(input.len() / self.parameters.input * self.parameters.output);
        for chunk in quantized.chunks(128 * self.parameters.input) {
            let rows = chunk.len() / self.parameters.input;
            let mut padded = vec![128u8; 128 * self.parameters.input];
            padded[..chunk.len()].copy_from_slice(chunk);
            let output = self.session.execute(
                self.id,
                &self.parameters,
                self.input_scale,
                self.output_scale,
                &padded,
            )?;
            raw.extend_from_slice(&output[..rows * self.parameters.output]);
        }
        if raw.iter().any(|v| *v == 0 || *v == 255) {
            // Never return a clipped accelerator hypothesis. Widen and invalidate
            // every compiled graph before the next attempt, or disable this layer.
            let output = reference.unwrap_or_else(&mut cpu);
            self.calibrate(maximum, &output);
            self.session.state.lock().unwrap().stats.cpu_fallbacks += 1;
            return Ok(output);
        }
        let output: Vec<f32> = raw
            .iter()
            .map(|v| (*v as f32 - 128.) * self.output_scale)
            .collect();
        if let Some(reference) = reference {
            let error = output
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>();
            let energy = reference.iter().map(|v| v * v).sum::<f32>().max(1e-12);
            if error > energy * 0.05f32.powi(2) {
                self.disabled = true;
                self.session.invalidate(self.id);
                self.session.state.lock().unwrap().stats.cpu_fallbacks += 1;
                return Ok(reference);
            }
        }
        self.needs_validation = false;
        self.session.state.lock().unwrap().stats.used += 1;
        Ok(output)
    }
    fn calibrate(&mut self, input_max: f32, output: &[f32]) {
        self.needs_validation = true;
        self.recalibrations += 1;
        if self.recalibrations > 8 {
            self.disabled = true;
        }
        self.input_scale = self.input_scale.max(input_max.max(1e-6) * 1.5 / 127.);
        self.output_scale = self.output_scale.max(
            output
                .iter()
                .map(|v| v.abs())
                .fold(0f32, f32::max)
                .max(1e-6)
                * 1.5
                / 127.,
        );
        self.session.invalidate(self.id);
        self.session.state.lock().unwrap().stats.calibrated += 1;
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn balancing_preserves_non_square_dense_and_bias_with_fixed_divisors() {
        let session = Session::new().unwrap();
        let mut layer = Linear::new(
            session.clone(),
            3,
            2,
            vec![0.001, 100., 2., -0.003, 50., -1.],
            vec![0.25, -0.5],
        );
        let expected = [4.25, -4., 1.25, 2.25];
        let actual = layer
            .forward(&[1000., 0.01, 1., -500., 0.02, -0.25], || expected.to_vec())
            .unwrap();
        assert_eq!(session.stats().used, 1);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 0.15)
        );
        assert!(layer.original_weights.is_none());
        let divisors = layer.input_divisors.clone();
        let warm = layer
            .forward(&[250., 0.01, 0.5], || {
                panic!("fixed calibration must avoid CPU")
            })
            .unwrap();
        assert!(
            warm.iter()
                .zip([2.5, -1.25])
                .all(|(a, b)| (a - b).abs() < 0.15)
        );
        assert_eq!(divisors, layer.input_divisors);
    }

    #[test]
    fn balancing_zero_channels_and_clamps_remains_finite() {
        let mut layer = Linear::new(Session::new().unwrap(), 3, 1, vec![0., 1e6, 1e-9], vec![0.]);
        layer.balance(&[0., 1e-9, 1e6]);
        assert_eq!(layer.input_divisors, [1., 1e-3, 1e3]);
        assert!(
            layer
                .parameters
                .scales
                .iter()
                .all(|s| s.is_finite() && *s > 0.)
        );
    }

    #[test]
    fn cached_quantized_results_skip_cpu_and_recalibrate_for_larger_inputs() {
        let session = Session::new().unwrap();
        let mut layer = Linear::new(session.clone(), 2, 2, vec![1., 0., 0., 1.], vec![0., 0.]);
        let input = [1., -1., 0.5, -0.5];
        let first = layer.forward(&input, || input.to_vec()).unwrap();
        assert!(first.iter().zip(input).all(|(a, b)| (a - b).abs() < 0.02));
        let again = layer
            .forward(&input, || panic!("calibrated graph must avoid CPU matmul"))
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(session.stats().compilations, 1);
        let larger = [10., -10.];
        let output = layer.forward(&larger, || larger.to_vec()).unwrap();
        assert!(output.iter().zip(larger).all(|(a, b)| (a - b).abs() < 0.2));
        assert_eq!(session.stats().calibrated, 2);
        assert_eq!(session.state.lock().unwrap().graphs.len(), 1);
    }

    #[test]
    fn clipped_output_is_discarded_and_recomputed() {
        let session = Session::new().unwrap();
        let mut layer = Linear::new(session.clone(), 2, 1, vec![1., 1.], vec![0.]);
        // Cancellation hides the full output range during initial calibration.
        layer.forward(&[1., -0.5], || vec![0.5]).unwrap();
        let result = layer.forward(&[1., 1.], || vec![2.]).unwrap();
        assert_eq!(result, [2.]);
        assert_eq!(session.stats().cpu_fallbacks, 1);
        assert!(session.state.lock().unwrap().graphs.is_empty());
    }

    #[test]
    fn wider_output_range_requires_another_accuracy_check() {
        let session = Session::new().unwrap();
        let mut layer = Linear::new(session.clone(), 2, 1, vec![1., 1.], vec![0.]);
        layer.forward(&[1., -0.5], || vec![0.5]).unwrap();
        layer.forward(&[1., 1.], || vec![2.]).unwrap();
        assert!(layer.needs_validation);
        let mut checked = false;
        let result = layer
            .forward(&[1., -0.999], || {
                checked = true;
                vec![0.001]
            })
            .unwrap();
        assert!(checked);
        assert_eq!(result, [0.001]);
        assert!(layer.disabled);
    }

    #[test]
    fn excessive_quantization_error_disables_layer() {
        let session = Session::new().unwrap();
        let mut layer = Linear::new(session.clone(), 2, 1, vec![1., 1.], vec![0.]);
        let result = layer.forward(&[1., -0.999], || vec![0.001]).unwrap();
        assert_eq!(result, [0.001]);
        assert!(layer.disabled);
        assert_eq!(session.stats().used, 0);
        assert_eq!(layer.forward(&[1., 1.], || vec![2.]).unwrap(), [2.]);
        assert_eq!(session.stats().executed, 1);
    }
}
