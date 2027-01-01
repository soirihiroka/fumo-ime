//! Read official Safetensors directly; no Python, ONNX conversion, or runtime.
use crate::{SpeechError, failed};
use burn::tensor::{Tensor, TensorData, backend::Backend};
use safetensors::{Dtype, SafeTensors};
use std::{collections::HashMap, fs::File, path::Path};

pub(super) struct Weights {
    pub npu: Option<std::sync::Arc<crate::npu::Session>>,
    maps: Vec<memmap2::Mmap>,
    locations: HashMap<String, usize>,
}
impl Weights {
    pub fn open(directory: &Path) -> Result<Self, SpeechError> {
        let mut paths: Vec<_> = std::fs::read_dir(directory)
            .map_err(failed)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|s| s == "safetensors"))
            .collect();
        paths.sort();
        if paths.is_empty() {
            return Err(failed("Missing Moonshine Safetensors weights"));
        }
        let mut maps = Vec::new();
        let mut locations = HashMap::new();
        for path in paths {
            let file = File::open(&path).map_err(failed)?;
            // SAFETY: the app owns this private cache. SpeechEngine holds its cache
            // write lock throughout loading/inference, so downloads/removal cannot
            // modify these files while mapped. External callers must likewise not
            // modify checkpoint files during loading.
            let map = unsafe { memmap2::MmapOptions::new().map(&file) }.map_err(failed)?;
            let tensors = SafeTensors::deserialize(&map).map_err(failed)?;
            for name in tensors.names() {
                if locations.insert(name.to_string(), maps.len()).is_some() {
                    return Err(failed(format!("Duplicate checkpoint tensor {name}")));
                }
            }
            maps.push(map);
        }
        Ok(Self {
            maps,
            locations,
            npu: None,
        })
    }
    pub fn scalar(&self, name: &str) -> Result<f32, SpeechError> {
        let index = self
            .locations
            .get(name)
            .ok_or_else(|| failed(format!("Missing tensor {name}")))?;
        let tensors = SafeTensors::deserialize(&self.maps[*index]).map_err(failed)?;
        let view = tensors.tensor(name).map_err(failed)?;
        if !view.shape().is_empty() || view.dtype() != Dtype::F32 {
            return Err(failed("Expected float32 scalar"));
        }
        Ok(f32::from_le_bytes(view.data().try_into().map_err(failed)?))
    }
    pub fn tensor<B: Backend, const D: usize>(
        &self,
        name: &str,
        shape: [usize; D],
        device: &B::Device,
    ) -> Result<Tensor<B, D>, SpeechError> {
        let index = self
            .locations
            .get(name)
            .ok_or_else(|| failed(format!("Missing checkpoint tensor {name}")))?;
        let tensors = SafeTensors::deserialize(&self.maps[*index]).map_err(failed)?;
        let view = tensors.tensor(name).map_err(failed)?;
        if view.shape() != shape {
            return Err(failed(format!(
                "Unexpected shape for {name}: {:?}, expected {shape:?}",
                view.shape()
            )));
        }
        let values: Vec<f32> = match view.dtype() {
            Dtype::BF16 => view
                .data()
                .chunks_exact(2)
                .map(|v| half::bf16::from_le_bytes(v.try_into().unwrap()).to_f32())
                .collect(),
            Dtype::F16 => view
                .data()
                .chunks_exact(2)
                .map(|v| half::f16::from_le_bytes(v.try_into().unwrap()).to_f32())
                .collect(),
            Dtype::F32 => view
                .data()
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect(),
            dtype => {
                return Err(failed(format!(
                    "Unsupported checkpoint dtype {dtype:?} for {name}"
                )));
            }
        };
        if values.iter().any(|v| !v.is_finite()) {
            return Err(failed(format!("Non-finite weight {name}")));
        }
        Ok(Tensor::from_data(
            TensorData::new(values, shape),
            super::options::<B>(device),
        ))
    }
}
