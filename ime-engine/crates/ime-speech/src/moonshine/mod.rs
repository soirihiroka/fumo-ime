//! Native Burn port of Moonshine Voice's streaming encoder/decoder checkpoints.
mod context;
mod encoder;
mod nn;
mod weights;
use crate::{ModelId, SpeechError, failed};
use burn::tensor::{Int, Tensor, TensorData, activation, backend::Backend};
use ime_core::Language;
use nn::{Attention, Kv, Linear, Norm, Rotary};
use serde::Deserialize;
use std::path::Path;
use weights::Weights;

fn options<B: Backend>(device: &B::Device) -> burn::tensor::TensorCreationOptions<B> {
    // Burn 0.21 device defaults are independent of B::FloatElem. Specify the
    // precision explicitly so device-wide settings cannot change inference.
    burn::tensor::TensorCreationOptions::float().with_device(device.clone())
}

pub(crate) const MAX_SAMPLES: usize = 16_000 * 12;
#[derive(Deserialize)]
struct EncoderConfig {
    hidden_size: usize,
    intermediate_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    num_key_value_heads: usize,
    head_dim: usize,
    sliding_windows: Vec<[usize; 2]>,
    sample_rate: usize,
    frame_ms: f32,
}
#[derive(Deserialize)]
struct Rope {
    partial_rotary_factor: f32,
    rope_theta: f32,
}
#[derive(Deserialize)]
struct Config {
    model_type: String,
    #[serde(default)]
    tie_word_embeddings: bool,
    encoder_config: EncoderConfig,
    hidden_size: usize,
    intermediate_size: usize,
    num_hidden_layers: usize,
    num_attention_heads: usize,
    num_key_value_heads: usize,
    head_dim: usize,
    vocab_size: usize,
    max_position_embeddings: usize,
    decoder_start_token_id: u32,
    eos_token_id: u32,
    rope_parameters: Rope,
}
struct DecoderLayer<B: Backend> {
    input: Norm<B>,
    post: Norm<B>,
    final_norm: Norm<B>,
    attention: Attention<B>,
    cross: Attention<B>,
    fc1: Linear<B>,
    fc2: Linear<B>,
}
pub(crate) struct Recognition {
    pub text: String,
    #[cfg(test)]
    pub tokens: Vec<u32>,
}
pub(crate) struct Moonshine<B: Backend> {
    npu: Option<std::sync::Arc<crate::npu::Session>>,
    config: Config,
    encoder: encoder::Encoder<B>,
    layers: Vec<DecoderLayer<B>>,
    embedding: Tensor<B, 2>,
    positions: Tensor<B, 2>,
    projection: Option<Linear<B>>,
    norm: Norm<B>,
    output: Tensor<B, 2>,
    tokenizer: tokenizers::Tokenizer,
    device: B::Device,
}
impl<B: Backend> Moonshine<B> {
    pub fn load(directory: &Path, id: ModelId, device: B::Device) -> Result<Self, SpeechError> {
        Self::load_with_npu(directory, id, device, None)
    }
    pub fn npu_stats(&self) -> Option<crate::NpuStats> {
        self.npu.as_ref().map(|n| n.stats())
    }
    pub fn load_with_npu(
        directory: &Path,
        _id: ModelId,
        device: B::Device,
        npu: Option<std::sync::Arc<crate::npu::Session>>,
    ) -> Result<Self, SpeechError> {
        let mut c: Config =
            serde_json::from_slice(&std::fs::read(directory.join("config.json")).map_err(failed)?)
                .map_err(failed)?;
        if c.model_type != "moonshine_streaming"
            || c.num_attention_heads != c.num_key_value_heads
            || c.encoder_config.num_attention_heads != c.encoder_config.num_key_value_heads
            || c.encoder_config.sample_rate != 16000
            || c.encoder_config.frame_ms != 5.
            || c.encoder_config.sliding_windows.len() != c.encoder_config.num_hidden_layers
        {
            return Err(failed("Unsupported Moonshine streaming configuration"));
        }
        // The original English HF exports stored inclusive window radii, but
        // Transformers interprets them as exclusive limits. Moonshine Voice's
        // shipped encoder uses -right <= query-key <= left (verified in its
        // pinned encoder.ort graph). The newer JA/ZH exports already add one.
        if c.encoder_config.sliding_windows.iter().all(|w| w[0] == 16) {
            for window in &mut c.encoder_config.sliding_windows {
                window[0] += 1;
                window[1] += 1;
            }
        }
        let mut w = Weights::open(directory)?;
        w.npu = npu.clone();
        let h = c.hidden_size;
        let e = c.encoder_config.hidden_size;
        let d = &device;
        let encoder = encoder::Encoder::load(&w, &c, d)?;
        let mut layers = Vec::new();
        for i in 0..c.num_hidden_layers {
            let p = format!("model.decoder.layers.{i}");
            layers.push(DecoderLayer {
                input: Norm::load(&w, &format!("{p}.input_layernorm"), h, false, d)?,
                post: Norm::load(&w, &format!("{p}.post_attention_layernorm"), h, false, d)?,
                final_norm: Norm::load(&w, &format!("{p}.final_layernorm"), h, false, d)?,
                attention: Attention::load(
                    &w,
                    &format!("{p}.self_attn"),
                    h,
                    c.num_attention_heads,
                    c.head_dim,
                    d,
                )?,
                cross: Attention::load(
                    &w,
                    &format!("{p}.encoder_attn"),
                    h,
                    c.num_attention_heads,
                    c.head_dim,
                    d,
                )?,
                fc1: Linear::load(
                    &w,
                    &format!("{p}.mlp.fc1"),
                    h,
                    c.intermediate_size * 2,
                    true,
                    d,
                )?,
                fc2: Linear::load(&w, &format!("{p}.mlp.fc2"), c.intermediate_size, h, true, d)?,
            });
        }
        let embedding: Tensor<B, 2> =
            w.tensor("model.decoder.embed_tokens.weight", [c.vocab_size, h], d)?;
        let output = if c.tie_word_embeddings {
            embedding.clone().transpose()
        } else {
            w.tensor::<B, 2>("proj_out.weight", [c.vocab_size, h], d)?
                .transpose()
        };
        Ok(Self {
            npu,
            encoder,
            layers,
            embedding,
            positions: w.tensor(
                "model.decoder.pos_emb.weight",
                [c.max_position_embeddings, e],
                d,
            )?,
            projection: if e != h {
                Some(Linear::load(&w, "model.decoder.proj", e, h, false, d)?)
            } else {
                None
            },
            norm: Norm::load(&w, "model.decoder.norm", h, false, d)?,
            output,
            tokenizer: tokenizers::Tokenizer::from_file(directory.join("tokenizer.json"))
                .map_err(failed)?,
            config: c,
            device,
        })
    }
    pub fn reset(&self) {
        self.encoder.reset();
    }
    pub fn transcribe(
        &self,
        samples: &[f32],
        language: Language,
        final_chunk: bool,
        context: &str,
    ) -> Result<Recognition, SpeechError> {
        let c = &self.config;
        let mut audio = self.encoder.forward(samples, final_chunk)?;
        let n = audio.dims()[1];
        if n > c.max_position_embeddings {
            return Err(failed("Audio exceeds Moonshine positional capacity"));
        }
        audio = audio
            + self
                .positions
                .clone()
                .slice([0..n, 0..c.encoder_config.hidden_size])
                .unsqueeze();
        if let Some(proj) = &self.projection {
            audio = proj.forward(audio);
        }
        let cross: Vec<_> = self
            .layers
            .iter()
            .map(|l| l.cross.kv(audio.clone()))
            .collect();
        let mut cache: Vec<Option<Kv<B>>> = self.layers.iter().map(|_| None).collect();
        let mut biaser = context::Biaser::new(context, &self.tokenizer)?;
        let mut tokens = Vec::new();
        let mut token = c.decoder_start_token_id;
        let limit = ((samples.len() as f32 / 16000.)
            * if language == Language::Latin { 8. } else { 13. })
        .ceil() as usize
            + 16;
        for position in 0..limit.min(512) {
            let ids = Tensor::<B, 1, Int>::from_data(
                TensorData::new(vec![token as i32], [1]),
                &self.device,
            );
            let mut x = self.embedding.clone().select(0, ids).unsqueeze();
            let rotary = Rotary::new(
                1,
                position,
                (c.head_dim as f32 * c.rope_parameters.partial_rotary_factor) as usize,
                c.rope_parameters.rope_theta,
                &self.device,
            );
            for (i, l) in self.layers.iter().enumerate() {
                let y = l.input.forward(x.clone());
                let mut kv = l.attention.kv(y.clone());
                kv.key = rotary.apply(kv.key);
                if let Some(old) = cache[i].take() {
                    kv.key = Tensor::cat(vec![old.key, kv.key], 2);
                    kv.value = Tensor::cat(vec![old.value, kv.value], 2);
                }
                x = x + l.attention.forward(y, &kv, Some(&rotary), None);
                cache[i] = Some(kv);
                let y = l.post.forward(x.clone());
                x = x + l.cross.forward(y, &cross[i], None, None);
                let y = l.fc1.forward(l.final_norm.forward(x.clone()));
                let f = c.intermediate_size;
                let gated = y.clone().slice([0..1, 0..1, 0..f])
                    * activation::silu(y.slice([0..1, 0..1, f..f * 2]));
                x = x + l.fc2.forward(gated);
            }
            let logits = self.norm.forward(x).matmul(self.output.clone().unsqueeze());
            token = if biaser.is_empty() {
                logits
                    .argmax(2)
                    .into_data()
                    .convert::<i32>()
                    .to_vec::<i32>()
                    .map_err(failed)?[0] as u32
            } else {
                let mut logits = logits
                    .into_data()
                    .convert::<f32>()
                    .to_vec::<f32>()
                    .map_err(failed)?;
                biaser.apply(&mut logits);
                logits
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(&a.0)))
                    .unwrap()
                    .0 as u32
            };
            // Readback alone does not surface all deferred CubeCL launch errors.
            B::sync(&self.device).map_err(failed)?;
            biaser.advance(token);
            if token == c.eos_token_id {
                break;
            }
            tokens.push(token);
        }
        if self.npu.as_ref().is_some_and(|n| n.stats().used == 0) {
            return Err(failed(
                "No quantized encoder outputs were accepted; use CPU instead",
            ));
        }
        let text = self.tokenizer.decode(&tokens, true).map_err(failed)?;
        Ok(Recognition {
            text,
            #[cfg(test)]
            tokens,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires pinned checkpoint and utils/moonshine_reference.py fixtures"]
    fn reference_cpu() {
        reference::<burn_ndarray::NdArray>(Default::default(), 0.01, 0.001);
    }
    #[test]
    #[ignore = "requires Vulkan hardware and pinned reference fixtures"]
    fn reference_vulkan() {
        assert!(crate::compute::available());
        reference::<burn::backend::Wgpu>(Default::default(), 0.01, 0.001);
    }
    #[test]
    #[ignore = "requires pinned Moonshine checkpoint and speech fixtures"]
    fn reference_quantized() {
        let checkpoint = std::env::var("MOONSHINE_CHECKPOINT").unwrap();
        let fixtures = std::path::PathBuf::from(std::env::var("MOONSHINE_REFERENCE").unwrap());
        let samples: Vec<f32> = std::fs::read(fixtures.join("samples.f32"))
            .unwrap()
            .chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
            .collect();
        let language = if checkpoint.ends_with("-ja") {
            Language::Japanese
        } else if checkpoint.ends_with("-zh") {
            Language::Chinese
        } else {
            Language::Latin
        };
        let cpu = Moonshine::<burn::backend::NdArray>::load(
            Path::new(&checkpoint),
            ModelId::EnglishTiny,
            Default::default(),
        )
        .unwrap();
        let expected = cpu.transcribe(&samples, language, true, "").unwrap();
        drop(cpu);
        let session = crate::npu::Session::new().unwrap();
        let model = Moonshine::<burn::backend::NdArray>::load_with_npu(
            Path::new(&checkpoint),
            ModelId::EnglishTiny,
            Default::default(),
            Some(session.clone()),
        )
        .unwrap();
        let result = model.transcribe(&samples, language, true, "").unwrap();
        eprintln!(
            "CPU: {}\nInt8: {}\nStats: {:?}",
            expected.text,
            result.text,
            session.stats()
        );
        assert!(session.stats().used > 0);
        assert_eq!(result.text, expected.text);
        drop(model);
        let session = crate::npu::Session::new().unwrap();
        let model = Moonshine::<burn::backend::NdArray>::load_with_npu(
            Path::new(&checkpoint),
            ModelId::EnglishTiny,
            Default::default(),
            Some(session.clone()),
        )
        .unwrap();
        for end in (32_001..samples.len()).step_by(32_017) {
            let partial = model
                .transcribe(&samples[..end], language, false, "")
                .unwrap();
            eprintln!("quantized prefix {end}: {}", partial.text);
        }
        let final_text = model.transcribe(&samples, language, true, "").unwrap().text;
        eprintln!(
            "Quantized streamed: {final_text}; stats={:?}",
            session.stats()
        );
        assert_eq!(final_text, expected.text);
    }
    fn reference<B: Backend>(device: B::Device, max_tolerance: f32, rms_tolerance: f32) {
        let checkpoint = std::env::var("MOONSHINE_CHECKPOINT").unwrap();
        let fixtures = std::path::PathBuf::from(std::env::var("MOONSHINE_REFERENCE").unwrap());
        let read = |name: &str| {
            std::fs::read(fixtures.join(name))
                .unwrap()
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect::<Vec<_>>()
        };
        let samples = read("samples.f32");
        let expected = read("encoder.f32");
        let model =
            Moonshine::<B>::load(Path::new(&checkpoint), ModelId::EnglishTiny, device).unwrap();
        let short_before = model
            .encoder
            .forward(&samples[..79], true)
            .unwrap()
            .into_data()
            .convert::<f32>()
            .to_vec::<f32>()
            .unwrap();
        let actual = model
            .encoder
            .forward(&samples, true)
            .unwrap()
            .into_data()
            .convert::<f32>()
            .to_vec::<f32>()
            .unwrap();
        assert_eq!(actual.len(), expected.len());
        let max = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        let rms = (actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            / actual.len() as f32)
            .sqrt();
        eprintln!("encoder max_abs={max}, rms={rms}");
        assert!(max < max_tolerance && rms < rms_tolerance);
        for end in (16001..samples.len()).step_by(4817) {
            model.encoder.forward(&samples[..end], false).unwrap();
        }
        let streamed = model
            .encoder
            .forward(&samples, true)
            .unwrap()
            .into_data()
            .convert::<f32>()
            .to_vec::<f32>()
            .unwrap();
        let error = streamed
            .iter()
            .zip(&actual)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("streaming encoder max_abs={error}");
        assert!(error < max_tolerance);
        let short_after = model
            .encoder
            .forward(&samples[..79], true)
            .unwrap()
            .into_data()
            .convert::<f32>()
            .to_vec::<f32>()
            .unwrap();
        assert_eq!(
            short_before, short_after,
            "Finalization must discard preceding audio cache"
        );
        let language = if checkpoint.ends_with("-ja") {
            Language::Japanese
        } else if checkpoint.ends_with("-zh") {
            Language::Chinese
        } else {
            Language::Latin
        };
        let result = model.transcribe(&samples, language, true, "").unwrap();
        let reference: serde_json::Value =
            serde_json::from_slice(&std::fs::read(fixtures.join("reference.json")).unwrap())
                .unwrap();
        let mut tokens: Vec<u32> = serde_json::from_value(reference["tokens"].clone()).unwrap();
        tokens.remove(0);
        if tokens.last() == Some(&2) {
            tokens.pop();
        }
        assert_eq!(result.tokens, tokens, "{}", result.text);
    }
}
