//! CPU simulation is test-only; never advertised as hardware acceleration.
use super::Parameters;
use std::sync::Arc;

pub(super) fn device_description() -> Result<String, String> {
    if cfg!(test) {
        Ok("CPU quantization simulation (test only)".into())
    } else {
        Err("Hexagon acceleration requires Android".into())
    }
}
pub(super) struct Graph {
    p: Arc<Parameters>,
    input_scale: f32,
    output_scale: f32,
}
impl Graph {
    pub fn new(p: Arc<Parameters>, input_scale: f32, output_scale: f32) -> Result<Self, String> {
        device_description()?;
        Ok(Self {
            p,
            input_scale,
            output_scale,
        })
    }
    pub fn execute(&self, input: &[u8]) -> Result<Vec<u8>, String> {
        use burn::tensor::{Tensor, TensorData};
        use burn_ndarray::NdArray;
        let weights: Vec<f32> = self
            .p
            .weights
            .chunks_exact(self.p.input)
            .zip(&self.p.scales)
            .flat_map(|(row, scale)| row.iter().map(move |w| *w as f32 * scale))
            .collect();
        let bias: Vec<f32> = self
            .p
            .bias
            .iter()
            .zip(&self.p.scales)
            .map(|(b, w)| (b / (self.input_scale * w)).round() * (self.input_scale * w))
            .collect();
        let x = Tensor::<NdArray, 2>::from_data(
            TensorData::new(
                input
                    .iter()
                    .map(|v| (*v as f32 - 128.) * self.input_scale)
                    .collect::<Vec<_>>(),
                [128, self.p.input],
            ),
            &Default::default(),
        );
        let w = Tensor::<NdArray, 2>::from_data(
            TensorData::new(weights, [self.p.output, self.p.input]),
            &Default::default(),
        );
        let b = Tensor::<NdArray, 1>::from_data(
            TensorData::new(bias, [self.p.output]),
            &Default::default(),
        );
        let values = (x.matmul(w.transpose()) + b.unsqueeze())
            .into_data()
            .to_vec::<f32>()
            .map_err(|e| format!("{e:?}"))?;
        Ok(values
            .iter()
            .map(|v| ((v / self.output_scale).round() + 128.).clamp(0., 255.) as u8)
            .collect())
    }
}

pub(super) fn capabilities() -> Result<Vec<super::DeviceCapabilities>, String> {
    Ok(Vec::new())
}
