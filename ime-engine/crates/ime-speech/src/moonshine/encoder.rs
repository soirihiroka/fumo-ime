use super::{
    Config,
    nn::{Attention, Linear, Norm},
    weights::Weights,
};
use crate::{SpeechError, failed};
use burn::tensor::{
    Tensor, TensorData, activation, backend::Backend, module::conv1d, ops::ConvOptions,
};
use std::sync::Mutex;

struct Conv<B: Backend> {
    weight: Tensor<B, 3>,
    bias: Tensor<B, 1>,
}
impl<B: Backend> Conv<B> {
    fn load(
        w: &Weights,
        name: &str,
        input: usize,
        output: usize,
        d: &B::Device,
    ) -> Result<Self, SpeechError> {
        Ok(Self {
            weight: w.tensor(&format!("{name}.weight"), [output, input, 5], d)?,
            bias: w.tensor(&format!("{name}.bias"), [output], d)?,
        })
    }
    fn forward(&self, x: Tensor<B, 3>) -> Tensor<B, 3> {
        let [b, c, _] = x.dims();
        let device = x.device();
        let x = Tensor::cat(
            vec![Tensor::zeros([b, c, 4], super::options::<B>(&device)), x],
            2,
        );
        conv1d(
            x,
            self.weight.clone(),
            Some(self.bias.clone()),
            ConvOptions::new([2], [0], [1], 1),
        )
    }
}
struct Layer<B: Backend> {
    norm: Norm<B>,
    post: Norm<B>,
    attention: Attention<B>,
    fc1: Linear<B>,
    fc2: Linear<B>,
    window: [usize; 2],
}
struct Session<B: Backend> {
    samples: Vec<f32>,
    sealed: bool,
    features: Option<Tensor<B, 3>>,
    encoded: Option<Tensor<B, 3>>,
    stable: usize,
}
impl<B: Backend> Default for Session<B> {
    fn default() -> Self {
        Self {
            samples: Vec::new(),
            sealed: false,
            features: None,
            encoded: None,
            stable: 0,
        }
    }
}
pub(super) struct Encoder<B: Backend> {
    session: Mutex<Session<B>>,
    linear: Linear<B>,
    k: f32,
    conv1: Conv<B>,
    conv2: Conv<B>,
    layers: Vec<Layer<B>>,
    norm: Norm<B>,
    device: B::Device,
}
impl<B: Backend> Encoder<B> {
    pub fn load(w: &Weights, c: &Config, d: &B::Device) -> Result<Self, SpeechError> {
        let e = &c.encoder_config;
        let h = e.hidden_size;
        let p = "model.encoder.embedder";
        let mut layers = Vec::new();
        for i in 0..e.num_hidden_layers {
            let p = format!("model.encoder.layers.{i}");
            layers.push(Layer {
                norm: Norm::load(w, &format!("{p}.input_layernorm"), h, true, d)?,
                post: Norm::load(w, &format!("{p}.post_attention_layernorm"), h, true, d)?,
                attention: Attention::load(
                    w,
                    &format!("{p}.self_attn"),
                    h,
                    e.num_attention_heads,
                    e.head_dim,
                    d,
                )?,
                fc1: Linear::load(w, &format!("{p}.mlp.fc1"), h, e.intermediate_size, true, d)?,
                fc2: Linear::load(w, &format!("{p}.mlp.fc2"), e.intermediate_size, h, true, d)?,
                window: e.sliding_windows[i],
            });
        }
        Ok(Self {
            session: Mutex::new(Session::default()),
            linear: Linear::load(w, &format!("{p}.linear"), 80, h, false, d)?,
            k: w.scalar(&format!("{p}.comp.log_k"))?.exp(),
            conv1: Conv::load(w, &format!("{p}.conv1"), h, h * 2, d)?,
            conv2: Conv::load(w, &format!("{p}.conv2"), h * 2, h, d)?,
            layers,
            norm: Norm::load(w, "model.encoder.final_norm", h, true, d)?,
            device: d.clone(),
        })
    }
    pub fn reset(&self) {
        if let Ok(mut session) = self.session.lock() {
            *session = Session::default();
        }
    }
    pub fn forward(&self, samples: &[f32], final_chunk: bool) -> Result<Tensor<B, 3>, SpeechError> {
        let mut session = self.session.lock().map_err(failed)?;
        if !samples.starts_with(&session.samples)
            || (session.sealed && samples.len() != session.samples.len())
        {
            *session = Session::default();
        }
        // CMVN and learned asinh compression are per 5 ms frame, so the
        // audio frontend needs no FFT library or platform DSP runtime.
        let kept = session.features.as_ref().map_or(0, |v| v.dims()[1]);
        // Two kernel-5 stride-2 convolutions have a 13-frame receptive field.
        // Keep 12 preceding input frames, aligned to the four-frame output stride.
        let frontend_start = kept.saturating_sub(3);
        let suffix = &samples[frontend_start * 320..];
        let frames = suffix.len().div_ceil(80).max(1);
        let mut data = vec![0.; frames * 80];
        data[..suffix.len()].copy_from_slice(suffix);
        for frame in data.chunks_exact_mut(80) {
            let mean = frame.iter().sum::<f32>() / 80.;
            let rms = (frame.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / 80. + 1e-6).sqrt();
            for v in frame {
                *v = (self.k * (*v - mean) / rms).asinh();
            }
        }
        let x = Tensor::from_data(
            TensorData::new(data, [1, frames, 80]),
            super::options::<B>(&self.device),
        );
        let x = activation::silu(self.linear.forward(x)).swap_dims(1, 2);
        let x = activation::silu(self.conv1.forward(x));
        let mut x = self.conv2.forward(x).swap_dims(1, 2);
        let [_, produced, hidden] = x.dims();
        if let Some(old) = &session.features {
            if kept - frontend_start < produced {
                x = Tensor::cat(
                    vec![
                        old.clone(),
                        x.slice([0..1, kept - frontend_start..produced, 0..hidden]),
                    ],
                    1,
                );
            } else {
                x = old.clone();
            }
        }
        let total = x.dims()[1];
        let keep = (samples.len() / 80).div_ceil(4);
        if keep > 0 {
            session.features = Some(x.clone().slice([0..1, 0..keep, 0..hidden]));
        }
        let lookahead: usize = self
            .layers
            .iter()
            .map(|l| l.window[1].saturating_sub(1))
            .sum();
        let stable = if final_chunk {
            total
        } else {
            total.saturating_sub(lookahead + 1)
        };
        if stable == 0 {
            return Err(failed("Need more audio for streaming encoder lookahead"));
        }
        // Recompute only the boundary window; older encoded memory is immutable.
        // The summed receptive field protects new outputs from the truncated left edge.
        let left: usize = self
            .layers
            .iter()
            .map(|l| l.window[0].saturating_sub(1))
            .sum();
        let start = session.stable.saturating_sub(left);
        let hidden = x.dims()[2];
        x = x.slice([0..1, start..total, 0..hidden]);
        let n = x.dims()[1];

        for layer in &self.layers {
            let y = layer.norm.forward(x.clone());
            let kv = layer.attention.kv(y.clone());
            let mut mask = vec![f32::NEG_INFINITY; n * n];
            for q in 0..n {
                for k in q.saturating_sub(layer.window[0].saturating_sub(1))
                    ..(q + layer.window[1].max(1)).min(n)
                {
                    mask[q * n + k] = 0.;
                }
            }
            let mask = Tensor::from_data(
                TensorData::new(mask, [1, 1, n, n]),
                super::options::<B>(&self.device),
            );
            x = x + layer.attention.forward(y, &kv, None, Some(mask));
            let y = layer.post.forward(x.clone());
            x = x + layer.fc2.forward(activation::gelu(layer.fc1.forward(y)));
        }
        let x = self.norm.forward(x);
        if stable > session.stable {
            let new = x.slice([0..1, session.stable - start..stable - start, 0..hidden]);
            session.encoded = Some(match session.encoded.take() {
                Some(old) => Tensor::cat(vec![old, new], 1),
                None => new,
            });
            session.stable = stable;
        }
        session.samples = samples.to_vec();
        session.sealed = final_chunk;
        let output = session.encoded.as_ref().unwrap().clone();
        if final_chunk {
            *session = Session::default();
        }
        Ok(output)
    }
}
