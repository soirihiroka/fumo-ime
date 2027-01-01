use super::weights::Weights;
use crate::SpeechError;
use burn::tensor::{FloatDType, Tensor, TensorData, activation, backend::Backend};

pub(super) struct Linear<B: Backend> {
    pub weight: Tensor<B, 2>,
    bias: Option<Tensor<B, 1>>,
    npu: Option<std::sync::Mutex<crate::npu::Linear>>,
}
impl<B: Backend> Linear<B> {
    pub fn load(
        w: &Weights,
        name: &str,
        input: usize,
        output: usize,
        bias: bool,
        device: &B::Device,
    ) -> Result<Self, SpeechError> {
        // Preserve attention projections and the audio embedder in float32.
        // The feed-forward matrices dominate encoder dense arithmetic.
        let npu = if name.starts_with("model.encoder.layers.") && name.contains(".mlp.") {
            w.npu
                .as_ref()
                .map(|session| {
                    let weight = w
                        .tensor::<B, 2>(&format!("{name}.weight"), [output, input], device)?
                        .into_data()
                        .to_vec::<f32>()
                        .map_err(crate::failed)?;
                    let bias = if bias {
                        w.tensor::<B, 1>(&format!("{name}.bias"), [output], device)?
                            .into_data()
                            .to_vec::<f32>()
                            .map_err(crate::failed)?
                    } else {
                        vec![0.; output]
                    };
                    Ok::<_, SpeechError>(std::sync::Mutex::new(crate::npu::Linear::new(
                        session.clone(),
                        input,
                        output,
                        weight,
                        bias,
                    )))
                })
                .transpose()?
        } else {
            None
        };
        Ok(Self {
            npu,
            weight: w
                .tensor(&format!("{name}.weight"), [output, input], device)?
                .transpose(),
            bias: if bias {
                Some(w.tensor(&format!("{name}.bias"), [output], device)?)
            } else {
                None
            },
        })
    }
    pub fn forward(&self, x: Tensor<B, 3>) -> Tensor<B, 3> {
        let cpu = || {
            let y = x.clone().matmul(self.weight.clone().unsqueeze());
            if let Some(bias) = &self.bias {
                y + bias.clone().unsqueeze()
            } else {
                y
            }
        };
        if let Some(npu) = &self.npu {
            let [batch, rows, _] = x.dims();
            let input = x
                .clone()
                .into_data()
                .to_vec::<f32>()
                .expect("CPU float32 encoder input");
            let values = npu
                .lock()
                .unwrap()
                .forward(&input, || {
                    cpu()
                        .into_data()
                        .to_vec::<f32>()
                        .expect("CPU float32 calibration")
                })
                .unwrap_or_else(|error| panic!("Hexagon encoder: {error}"));
            Tensor::from_data(
                TensorData::new(values, [batch, rows, self.weight.dims()[1]]),
                super::options::<B>(&x.device()),
            )
        } else {
            cpu()
        }
    }
}
pub(super) struct Norm<B: Backend> {
    weight: Tensor<B, 1>,
}
impl<B: Backend> Norm<B> {
    pub fn load(
        w: &Weights,
        name: &str,
        width: usize,
        encoder: bool,
        device: &B::Device,
    ) -> Result<Self, SpeechError> {
        let mut weight = w.tensor(
            &format!("{name}.{}", if encoder { "gamma" } else { "weight" }),
            [width],
            device,
        )?;
        if encoder {
            weight = weight + 1.;
        }
        Ok(Self { weight })
    }
    pub fn forward(&self, x: Tensor<B, 3>) -> Tensor<B, 3> {
        let dtype = FloatDType::from(x.dtype());
        let x = x.cast(FloatDType::F32);
        let centered = x.clone() - x.mean_dim(2);
        let variance = centered.clone().square().mean_dim(2);
        ((centered / (variance + 1e-5).sqrt())
            * self.weight.clone().cast(FloatDType::F32).unsqueeze())
        .cast(dtype)
    }
}
pub(super) struct Rotary<B: Backend> {
    cos: Tensor<B, 4>,
    sin: Tensor<B, 4>,
    width: usize,
}
impl<B: Backend> Rotary<B> {
    pub fn new(length: usize, offset: usize, width: usize, theta: f32, device: &B::Device) -> Self {
        let mut cos = Vec::with_capacity(length * width);
        let mut sin = Vec::with_capacity(length * width);
        for p in offset..offset + length {
            for i in 0..width {
                let angle = p as f32 * theta.powf(-(((i / 2) * 2) as f32) / width as f32);
                cos.push(angle.cos());
                sin.push(angle.sin());
            }
        }
        Self {
            cos: Tensor::from_data(
                TensorData::new(cos, [1, 1, length, width]),
                super::options::<B>(device),
            ),
            sin: Tensor::from_data(
                TensorData::new(sin, [1, 1, length, width]),
                super::options::<B>(device),
            ),
            width,
        }
    }
    pub fn apply(&self, x: Tensor<B, 4>) -> Tensor<B, 4> {
        let [b, h, l, w] = x.dims();
        let r = self.width;
        let rotary = x.clone().slice([0..b, 0..h, 0..l, 0..r]);
        let pairs = rotary.clone().reshape([b, h, l, r / 2, 2]);
        let half = Tensor::cat(
            vec![
                pairs
                    .clone()
                    .slice([0..b, 0..h, 0..l, 0..r / 2, 1..2])
                    .neg(),
                pairs.slice([0..b, 0..h, 0..l, 0..r / 2, 0..1]),
            ],
            4,
        )
        .reshape([b, h, l, r]);
        let rotated = rotary * self.cos.clone() + half * self.sin.clone();
        if r == w {
            rotated
        } else {
            Tensor::cat(vec![rotated, x.slice([0..b, 0..h, 0..l, r..w])], 3)
        }
    }
}
pub(super) struct Kv<B: Backend> {
    pub key: Tensor<B, 4>,
    pub value: Tensor<B, 4>,
}
pub(super) struct Attention<B: Backend> {
    q: Linear<B>,
    k: Linear<B>,
    v: Linear<B>,
    o: Linear<B>,
    heads: usize,
    width: usize,
}
impl<B: Backend> Attention<B> {
    pub fn load(
        w: &Weights,
        name: &str,
        hidden: usize,
        heads: usize,
        width: usize,
        device: &B::Device,
    ) -> Result<Self, SpeechError> {
        Ok(Self {
            q: Linear::load(
                w,
                &format!("{name}.q_proj"),
                hidden,
                heads * width,
                false,
                device,
            )?,
            k: Linear::load(
                w,
                &format!("{name}.k_proj"),
                hidden,
                heads * width,
                false,
                device,
            )?,
            v: Linear::load(
                w,
                &format!("{name}.v_proj"),
                hidden,
                heads * width,
                false,
                device,
            )?,
            o: Linear::load(
                w,
                &format!("{name}.o_proj"),
                heads * width,
                hidden,
                false,
                device,
            )?,
            heads,
            width,
        })
    }
    fn split(&self, x: Tensor<B, 3>) -> Tensor<B, 4> {
        let [b, l, _] = x.dims();
        x.reshape([b, l, self.heads, self.width]).swap_dims(1, 2)
    }
    pub fn kv(&self, x: Tensor<B, 3>) -> Kv<B> {
        Kv {
            key: self.split(self.k.forward(x.clone())),
            value: self.split(self.v.forward(x)),
        }
    }
    pub fn forward(
        &self,
        x: Tensor<B, 3>,
        kv: &Kv<B>,
        rope: Option<&Rotary<B>>,
        mask: Option<Tensor<B, 4>>,
    ) -> Tensor<B, 3> {
        let [b, l, _] = x.dims();
        let mut q = self.split(self.q.forward(x));
        if let Some(r) = rope {
            q = r.apply(q);
        }
        let mut scores = q.matmul(kv.key.clone().transpose()) / (self.width as f32).sqrt();
        if let Some(mask) = mask {
            scores = scores + mask;
        }
        let dtype = FloatDType::from(scores.dtype());
        let result = activation::softmax(scores.cast(FloatDType::F32), 3)
            .cast(dtype)
            .matmul(kv.value.clone())
            .swap_dims(1, 2)
            .reshape([b, l, self.heads * self.width]);
        self.o.forward(result)
    }
}
