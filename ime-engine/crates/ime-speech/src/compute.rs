//! Native Vulkan compute (Adreno on Snapdragon), with portable Rust CPU fallback.
use crate::{
    Backend, ModelId, SpeechError, failed,
    moonshine::{Moonshine, Recognition},
};
use burn::{
    backend::{
        Wgpu,
        wgpu::{WgpuDevice, graphics::Vulkan, init_setup},
    },
    tensor::{Tensor, TensorCreationOptions, TensorData},
};
use burn_ndarray::NdArray;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::OnceLock,
};

pub(crate) trait Recognizer: Send {
    fn reset(&self);
    fn npu_stats(&self) -> Option<crate::NpuStats>;
    fn qnn_stats(&self) -> Option<crate::QnnGraphStats> {
        None
    }
    fn transcribe(
        &self,
        samples: &[f32],
        language: ime_core::Language,
        final_chunk: bool,
        context: &str,
    ) -> Result<Recognition, SpeechError>;
}
impl<B: burn::tensor::backend::Backend> Recognizer for Moonshine<B> {
    fn reset(&self) {
        self.reset();
    }
    fn npu_stats(&self) -> Option<crate::NpuStats> {
        self.npu_stats()
    }
    fn transcribe(
        &self,
        samples: &[f32],
        language: ime_core::Language,
        final_chunk: bool,
        context: &str,
    ) -> Result<Recognition, SpeechError> {
        self.transcribe(samples, language, final_chunk, context)
    }
}

#[derive(Clone)]
struct Gpu {
    device: WgpuDevice,
    description: String,
}
static GPU: OnceLock<Result<Gpu, String>> = OnceLock::new();

/// Burn may panic on unsupported drivers. Keep initialization and inference
/// inside an unwind boundary so Auto can retry the utterance on CPU.
pub(crate) fn guarded<T>(run: impl FnOnce() -> Result<T, SpeechError>) -> Result<T, SpeechError> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|panic| {
        let reason = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("Unknown compute failure");
        Err(failed(format!("Burn speech computation failed: {reason}")))
    })
}

fn gpu() -> Result<Gpu, SpeechError> {
    GPU.get_or_init(|| {
        guarded(|| {
            let device = WgpuDevice::DefaultDevice;
            let setup = guarded(|| Ok(init_setup::<Vulkan>(&device, Default::default())))
                .map_err(|error| failed(format!("Vulkan initialization: {error}")))?;
            let info = setup.adapter.get_info();
            let description = format!(
                "{} ({:?}; {} {})",
                info.name, info.device_type, info.driver, info.driver_info
            );
            if setup.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                return Err(failed(format!(
                    "Vulkan selected a software adapter: {description}"
                )));
            }
            // Verify a submitted compute shader and readback, not just adapter discovery.
            guarded(|| {
                let x = Tensor::<Wgpu, 2>::from_data(
                    TensorData::new(vec![1.0_f32, 2., 3., 4.], [2, 2]),
                    TensorCreationOptions::<Wgpu>::float().with_device(device.clone()),
                );
                check_values(
                    "upload/readback",
                    &x.clone().into_data().to_vec::<f32>().map_err(failed)?,
                    &[1., 2., 3., 4.],
                )?;
                check_values(
                    "elementwise addition",
                    &(x.clone() + 1.0)
                        .into_data()
                        .to_vec::<f32>()
                        .map_err(failed)?,
                    &[2., 3., 4., 5.],
                )?;
                let result = x
                    .clone()
                    .matmul(x)
                    .into_data()
                    .to_vec::<f32>()
                    .map_err(failed)?;
                <Wgpu as burn::tensor::backend::Backend>::sync(&device).map_err(failed)?;
                check_values(
                    "2×2 float32 matrix multiplication",
                    &result,
                    &[7., 10., 15., 22.],
                )?;
                Ok(())
            })
            .map_err(|error| {
                failed(format!(
                    "Vulkan compute self-test on {description}: {error}"
                ))
            })?;
            Ok(Gpu {
                device,
                description,
            })
        })
        .map_err(|e| e.to_string())
    })
    .clone()
    .map_err(failed)
}

fn check_values(stage: &str, actual: &[f32], expected: &[f32]) -> Result<(), SpeechError> {
    if actual.len() != expected.len()
        || actual
            .iter()
            .zip(expected)
            .any(|(a, b)| !a.is_finite() || (a - b).abs() > 0.01)
    {
        return Err(failed(format!(
            "{stage} failed: expected {expected:?}, received {actual:?}"
        )));
    }
    Ok(())
}

pub(crate) fn device_description() -> Result<String, SpeechError> {
    gpu().map(|gpu| gpu.description)
}

pub(crate) fn available() -> bool {
    gpu().is_ok()
}
pub(crate) fn load(
    directory: &Path,
    id: ModelId,
    backend: Backend,
) -> Result<Box<dyn Recognizer>, SpeechError> {
    guarded(|| match backend {
        Backend::Cpu => Ok(Box::new(Moonshine::<NdArray>::load(
            directory,
            id,
            Default::default(),
        )?) as Box<dyn Recognizer>),
        Backend::Onnx => {
            Ok(Box::new(crate::onnx::Onnx::load(directory, id)?) as Box<dyn Recognizer>)
        }
        Backend::Qnn => {
            Ok(Box::new(crate::onnx::Onnx::load_qnn(directory, id)?) as Box<dyn Recognizer>)
        }
        Backend::Vulkan => {
            let gpu = gpu()?;
            // Keep checkpoint precision: f16 exceeded encoder parity tolerances
            // for Medium and Japanese models. Vulkan still accelerates f32.
            Ok(
                Box::new(Moonshine::<Wgpu>::load(directory, id, gpu.device)?)
                    as Box<dyn Recognizer>,
            )
        }
        Backend::Hexagon => Ok(Box::new(Moonshine::<NdArray>::load_with_npu(
            directory,
            id,
            Default::default(),
            Some(crate::npu::Session::new()?),
        )?) as Box<dyn Recognizer>),
        Backend::Auto => Err(failed("Resolve automatic backend before loading a model")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compute_probe_rejects_wrong_lengths_nonfinite_and_incorrect_values() {
        for actual in [
            vec![],
            vec![7., 10., 15.],
            vec![7., 10., 15., f32::NAN],
            vec![7., 10., 15., 0.],
        ] {
            assert!(check_values("probe", &actual, &[7., 10., 15., 22.]).is_err());
        }
        assert!(check_values("probe", &[7., 10., 15., 22.], &[7., 10., 15., 22.]).is_ok());
    }
    #[test]
    #[ignore = "Requires a hardware Vulkan adapter"]
    fn vulkan_compute_probe() {
        println!("{}", device_description().unwrap());
    }
}
