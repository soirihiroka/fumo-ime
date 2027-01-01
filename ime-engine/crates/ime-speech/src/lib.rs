//! Portable local speech recognition and on-demand model cache.
//! The host supplies 16 kHz mono PCM; no microphone or Android API lives here.
mod compute;
mod models;
mod moonshine;
mod npu;
mod onnx;
mod qnn_assets;
pub use npu::{DeviceCapabilities, NpuStats, OperationSupport};
mod stream;
mod text;
pub use stream::{SpeechStream, SpeechUpdate};

use ime_core::Language;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum ModelId {
    EnglishTiny,
    EnglishSmall,
    EnglishMedium,
    JapaneseTiny,
    JapaneseSmall,
    ChineseTiny,
}
impl ModelId {
    const ALL: [Self; 6] = [
        Self::EnglishTiny,
        Self::EnglishSmall,
        Self::EnglishMedium,
        Self::JapaneseTiny,
        Self::JapaneseSmall,
        Self::ChineseTiny,
    ];
    fn directory(self) -> &'static str {
        match self {
            Self::EnglishTiny => "moonshine-streaming-tiny",
            Self::EnglishSmall => "moonshine-streaming-small",
            Self::EnglishMedium => "moonshine-streaming-medium",
            Self::JapaneseTiny => "moonshine-streaming-tiny-ja",
            Self::JapaneseSmall => "moonshine-streaming-small-ja",
            Self::ChineseTiny => "moonshine-streaming-tiny-zh",
        }
    }
    fn languages(self) -> Vec<Language> {
        vec![match self {
            Self::EnglishTiny | Self::EnglishSmall | Self::EnglishMedium => Language::Latin,
            Self::JapaneseTiny | Self::JapaneseSmall => Language::Japanese,
            Self::ChineseTiny => Language::Chinese,
        }]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Backend {
    Auto,
    Cpu,
    Onnx,
    Qnn,
    Vulkan,
    Hexagon,
}

/// Precision is selected independently for each model. Auto follows the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Precision {
    Auto,
    Float32,
    Float16,
    Int8,
}

fn precision_backend(backend: Backend, precision: Precision) -> Result<Backend, SpeechError> {
    match (backend, precision) {
        (Backend::Qnn, Precision::Float32 | Precision::Float16) => Err(failed(
            "Experimental QNN uses backend-managed HTP FP16 and original ONNX CPU operations; select Automatic precision",
        )),
        (_, Precision::Float16) => Err(failed(
            "FP16 Moonshine inference is not validated in this build; select FP32 or INT8",
        )),
        (Backend::Auto, Precision::Int8) => Ok(Backend::Hexagon),
        (Backend::Onnx, Precision::Float32) => Err(failed(
            "ONNX Runtime uses quantized INT8 models; select Automatic/INT8 precision or CPU/Vulkan for FP32",
        )),
        (Backend::Cpu | Backend::Vulkan, Precision::Int8) => Err(failed(
            "INT8 currently requires Hexagon or Automatic processing",
        )),
        (Backend::Hexagon, Precision::Float32) => Err(failed(
            "This Hexagon path uses INT8 encoder layers; select Automatic precision or INT8, or use CPU/Vulkan for FP32",
        )),
        _ => Ok(backend),
    }
}

/// Graph/session/cache fields describe this loaded owner. Consumed encoder runs,
/// run timings and fallback diagnostics describe the current utterance. These
/// are not a percentage of full STT compute; frontend/decoder stay on CPU. Actual
/// EP execution is independently validated by opt-in ORT profiles.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct QnnGraphStats {
    pub sessions: u64,
    pub qnn_nodes: u64,
    pub cpu_nodes: u64,
    pub qnn_partitions: u64,
    pub qnn_encoder_runs: u64,
    pub cpu_encoder_runs: u64,
    /// Owner totals span utterance resets within one live recording worker.
    pub owner_qnn_encoder_runs: u64,
    pub owner_cpu_encoder_runs: u64,
    pub failed_qnn_runs: u64,
    pub context_cache_hits: u64,
    pub context_cache_misses: u64,
    pub session_load_ns: u64,
    pub compiled_session_ns: u64,
    pub cached_session_ns: u64,
    pub qnn_run_ns: u64,
    pub cpu_run_ns: u64,
    pub fallback_code: u64,
    pub fallback_reason: String,
    pub profile_directory: String,
}

fn consumed_backend(requested: Backend, qnn: Option<&QnnGraphStats>) -> Backend {
    if requested == Backend::Qnn && qnn.is_none_or(|stats| stats.qnn_encoder_runs == 0) {
        Backend::Onnx
    } else {
        requested
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct ModelInfo {
    pub id: ModelId,
    pub name: String,
    pub languages: Vec<Language>,
    pub download_bytes: u64,
    pub installed: bool,
    pub license: String,
    pub source_url: String,
    pub optimized: bool,
    pub full_precision: bool,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Transcription {
    pub text: String,
    pub backend: Backend,
    pub precision: Precision,
}

#[derive(Debug, thiserror::Error)]
#[cfg_attr(feature = "bindings", derive(uniffi::Error))]
pub enum SpeechError {
    #[error("{reason}")]
    Failed { reason: String },
    #[error("Download cancelled")]
    Cancelled,
}

fn failed(error: impl std::fmt::Display) -> SpeechError {
    SpeechError::Failed {
        reason: error.to_string(),
    }
}

#[cfg_attr(feature = "bindings", uniffi::export(callback_interface))]
pub trait DownloadProgress: Send + Sync {
    /// Returning false cancels this download. Partial files are removed.
    fn update(&self, downloaded: u64, total: u64) -> bool;
}

struct Loaded {
    id: ModelId,
    backend: Backend,
    model: Box<dyn compute::Recognizer>,
}

#[cfg_attr(feature = "bindings", derive(uniffi::Object))]
pub struct SpeechEngine {
    directory: PathBuf,
    loaded: Mutex<Option<Loaded>>,
    cache_write: [Mutex<()>; ModelId::ALL.len()],
    automatic_gpu_failed: AtomicBool,
}

#[cfg_attr(feature = "bindings", uniffi::export)]
impl SpeechEngine {
    /// Incremental recognition over bounded utterances using the selected local model.
    pub fn stream(
        self: std::sync::Arc<Self>,
        id: ModelId,
        language: Language,
        backend: Backend,
        precision: Precision,
    ) -> Result<std::sync::Arc<SpeechStream>, SpeechError> {
        precision_backend(backend, precision)?;
        Ok(std::sync::Arc::new(SpeechStream::new(
            self, id, language, backend, precision,
        )))
    }

    #[cfg_attr(feature = "bindings", uniffi::constructor)]
    pub fn new(cache_directory: String) -> Self {
        Self {
            directory: cache_directory.into(),
            loaded: Mutex::new(None),
            cache_write: std::array::from_fn(|_| Mutex::new(())),
            automatic_gpu_failed: AtomicBool::new(false),
        }
    }

    pub fn models(&self) -> Vec<ModelInfo> {
        ModelId::ALL
            .into_iter()
            .map(|id| {
                let source = models::source(id);
                let directory = self.directory.join(id.directory());
                ModelInfo {
                    id,
                    name: match id {
                        ModelId::EnglishTiny => "Moonshine Tiny Streaming",
                        ModelId::EnglishSmall => "Moonshine Small Streaming",
                        ModelId::EnglishMedium => "Moonshine Medium Streaming",
                        ModelId::JapaneseTiny => "Moonshine Tiny Streaming",
                        ModelId::JapaneseSmall => "Moonshine Small Streaming",
                        ModelId::ChineseTiny => "Moonshine Tiny Streaming",
                    }
                    .into(),
                    languages: id.languages(),
                    download_bytes: models::all_files(id).iter().map(|file| file.size).sum(),
                    installed: models::onnx_files(id).iter().all(|file| {
                        fs::metadata(directory.join(file.name))
                            .is_ok_and(|info| info.len() == file.size)
                    }) || source.files.iter().all(|file| {
                        fs::metadata(directory.join(file.name))
                            .is_ok_and(|info| info.len() == file.size)
                    }),
                    full_precision: source.files.iter().all(|file| {
                        fs::metadata(directory.join(file.name))
                            .is_ok_and(|info| info.len() == file.size)
                    }),
                    optimized: models::onnx_files(id).iter().all(|file| {
                        fs::metadata(directory.join(file.name))
                            .is_ok_and(|info| info.len() == file.size)
                    }),
                    license: "MIT".into(),
                    source_url: format!("https://huggingface.co/{}", source.repository),
                }
            })
            .collect()
    }

    pub fn download(
        &self,
        id: ModelId,
        progress: Box<dyn DownloadProgress>,
    ) -> Result<(), SpeechError> {
        let _write = self.cache_write[id as usize].lock().map_err(failed)?;
        let directory = self.directory.join(id.directory());
        fs::create_dir_all(&directory).map_err(failed)?;
        let source = models::source(id);
        let files = models::all_files(id);
        let total = files.iter().map(|file| file.size).sum();
        let mut completed = 0;
        for file in files {
            let target = directory.join(file.name);
            if valid_file(&target, file) {
                completed += file.size;
                continue;
            }
            let partial = target.with_extension("part");
            let result = (|| {
                let url = if file.remote.starts_with("https://") {
                    file.remote.to_owned()
                } else {
                    format!(
                        "https://huggingface.co/{}/resolve/{}/{}",
                        source.repository, source.revision, file.remote
                    )
                };
                let mut response = ureq::get(&url).call().map_err(failed)?;
                let mut reader = response.body_mut().as_reader();
                let mut output = fs::File::create(&partial).map_err(failed)?;
                let mut hash = Sha256::new();
                let mut received = 0_u64;
                let mut buffer = [0; 64 * 1024];
                loop {
                    if !progress.update(completed + received, total) {
                        return Err(SpeechError::Cancelled);
                    }
                    let count = reader.read(&mut buffer).map_err(failed)?;
                    if count == 0 {
                        break;
                    }
                    received += count as u64;
                    if received > file.size {
                        return Err(failed("Model download exceeded expected size"));
                    }
                    hash.update(&buffer[..count]);
                    output.write_all(&buffer[..count]).map_err(failed)?;
                }
                if received != file.size || format!("{:x}", hash.finalize()) != file.sha256 {
                    return Err(failed("Model checksum mismatch"));
                }
                output.sync_all().map_err(failed)?;
                fs::rename(&partial, &target).map_err(failed)?;
                Ok(())
            })();
            if result.is_err() {
                let _ = fs::remove_file(&partial);
            }
            result?;
            completed += file.size;
        }
        progress.update(total, total);
        Ok(())
    }

    pub fn remove(&self, id: ModelId) -> Result<(), SpeechError> {
        let _write = self.cache_write[id as usize].lock().map_err(failed)?;
        let mut loaded = self.loaded.lock().map_err(failed)?;
        if loaded.as_ref().is_some_and(|model| model.id == id) {
            *loaded = None;
        }
        let directory = self.directory.join(id.directory());
        if directory.exists() {
            fs::remove_dir_all(directory).map_err(failed)?;
        }
        Ok(())
    }

    /// Query driver operation support without compiling or executing inference.
    pub fn accelerator_capabilities(&self) -> Result<Vec<DeviceCapabilities>, SpeechError> {
        npu::capabilities()
    }

    /// Verify integer execution on a Qualcomm accelerator with CPU fallback disabled.
    pub fn hexagon_device(&self) -> Result<String, SpeechError> {
        npu::device_description()
    }
    pub fn hexagon_stats(&self) -> Result<NpuStats, SpeechError> {
        Ok(self
            .loaded
            .lock()
            .map_err(failed)?
            .as_ref()
            .and_then(|m| m.model.npu_stats())
            .unwrap_or_default())
    }

    /// Probe Vulkan and return the adapter identity, or the actual compute error.
    pub fn vulkan_device(&self) -> Result<String, SpeechError> {
        compute::device_description()
    }

    pub fn onnx_available(&self) -> bool {
        onnx::Onnx::available()
    }

    /// Discover the genuine QNN plugin's NPU device. This does not validate a model.
    pub fn qnn_device(&self) -> Result<String, SpeechError> {
        onnx::Onnx::qnn_device()
    }
    pub fn qnn_graph_stats(&self) -> Result<QnnGraphStats, SpeechError> {
        Ok(self
            .loaded
            .lock()
            .map_err(failed)?
            .as_ref()
            .and_then(|loaded| loaded.model.qnn_stats())
            .unwrap_or_default())
    }

    pub fn backends(&self) -> Result<Vec<Backend>, SpeechError> {
        let mut backends = vec![Backend::Cpu];
        if onnx::Onnx::available() {
            backends.push(Backend::Onnx);
        }
        if onnx::Onnx::qnn_device().is_ok() {
            backends.push(Backend::Qnn);
        }
        if compute::available() {
            backends.push(Backend::Vulkan);
        }
        if npu::device_description().is_ok() {
            backends.push(Backend::Hexagon);
        }
        Ok(backends)
    }

    pub fn transcribe(
        &self,
        id: ModelId,
        backend: Backend,
        precision: Precision,
        language: Language,
        samples: Vec<f32>,
    ) -> Result<Transcription, SpeechError> {
        self.recognize(
            id,
            backend,
            precision,
            language,
            SpeechInput {
                samples: &samples,
                final_chunk: true,
                context: "",
            },
        )
    }
}

struct SpeechInput<'a> {
    samples: &'a [f32],
    final_chunk: bool,
    context: &'a str,
}

impl SpeechEngine {
    pub(crate) fn reset_stream(&self) {
        if let Ok(loaded) = self.loaded.lock()
            && let Some(loaded) = loaded.as_ref()
        {
            loaded.model.reset();
        }
    }
    fn recognize(
        &self,
        id: ModelId,
        backend: Backend,
        precision: Precision,
        language: Language,
        SpeechInput {
            samples,
            final_chunk,
            context,
        }: SpeechInput<'_>,
    ) -> Result<Transcription, SpeechError> {
        if !id.languages().contains(&language) {
            return Err(failed("This model does not support the keyboard language"));
        }
        if samples.is_empty() || samples.iter().any(|value| !value.is_finite()) {
            return Err(failed("Expected finite 16 kHz mono PCM samples"));
        }
        if samples.len() > moonshine::MAX_SAMPLES {
            return Err(failed(
                "Speech input exceeds 12 seconds; use the streaming API for longer recordings",
            ));
        }
        let _write = self.cache_write[id as usize].lock().map_err(failed)?;
        let mut loaded = self.loaded.lock().map_err(failed)?;
        let directory = self.directory.join(id.directory());
        let onnx_ready = models::onnx_files(id).iter().all(|file| {
            fs::metadata(directory.join(file.name)).is_ok_and(|info| info.len() == file.size)
        });
        let backend = if backend == Backend::Auto
            && precision != Precision::Float32
            && precision != Precision::Float16
            && onnx_ready
            && onnx::Onnx::available()
        {
            Backend::Onnx
        } else {
            precision_backend(backend, precision)?
        };
        let required = if matches!(backend, Backend::Onnx | Backend::Qnn) {
            models::onnx_files(id)
        } else {
            models::source(id).files
        };
        if !loaded
            .as_ref()
            .is_some_and(|m| m.id == id && m.backend == backend)
            && !required
                .iter()
                .all(|file| valid_file(&directory.join(file.name), file))
        {
            return Err(failed("Download this speech model before recording"));
        }
        let automatic = backend == Backend::Auto;
        let backend = match backend {
            Backend::Auto
                if !self.automatic_gpu_failed.load(Ordering::Relaxed) && compute::available() =>
            {
                Backend::Vulkan
            }
            Backend::Auto => Backend::Cpu,
            value => value,
        };
        let mut run = |backend| -> Result<String, SpeechError> {
            if !loaded
                .as_ref()
                .is_some_and(|m| m.id == id && m.backend == backend)
            {
                *loaded = None;
                let model = compute::load(&directory, id, backend)?;
                *loaded = Some(Loaded { id, backend, model });
            }
            compute::guarded(|| {
                loaded
                    .as_ref()
                    .unwrap()
                    .model
                    .transcribe(samples, language, final_chunk, context)
                    .map(|r| r.text)
            })
        };
        let result = run(backend);
        let (result, backend) = if automatic && backend == Backend::Vulkan && result.is_err() {
            self.automatic_gpu_failed.store(true, Ordering::Relaxed);
            (run(Backend::Cpu), Backend::Cpu)
        } else {
            (result, backend)
        };
        let backend = consumed_backend(
            backend,
            loaded.as_ref().and_then(|m| m.model.qnn_stats()).as_ref(),
        );
        Ok(Transcription {
            text: text::normalize(&result?, language),
            backend,
            precision: if backend == Backend::Qnn {
                Precision::Auto
            } else if matches!(backend, Backend::Hexagon | Backend::Onnx) {
                Precision::Int8
            } else {
                Precision::Float32
            },
        })
    }
}

fn valid_file(path: &Path, expected: &models::ModelFile) -> bool {
    if !fs::metadata(path).is_ok_and(|info| info.len() == expected.size) {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return format!("{:x}", hash.finalize()) == expected.sha256,
            Ok(count) => hash.update(&buffer[..count]),
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qnn_backend_requires_a_consumed_encoder_result() {
        let mut stats = QnnGraphStats {
            sessions: 4,
            qnn_nodes: 1356,
            ..Default::default()
        };
        assert_eq!(consumed_backend(Backend::Qnn, Some(&stats)), Backend::Onnx);
        stats.failed_qnn_runs = 1;
        stats.cpu_encoder_runs = 3;
        assert_eq!(consumed_backend(Backend::Qnn, Some(&stats)), Backend::Onnx);
        stats.qnn_encoder_runs = 1;
        assert_eq!(consumed_backend(Backend::Qnn, Some(&stats)), Backend::Qnn);
        assert_eq!(consumed_backend(Backend::Onnx, Some(&stats)), Backend::Onnx);
        assert_eq!(
            precision_backend(Backend::Qnn, Precision::Auto).unwrap(),
            Backend::Qnn
        );
        assert!(precision_backend(Backend::Qnn, Precision::Float32).is_err());
    }
    #[test]
    fn precision_routes_only_to_implemented_backends() {
        assert_eq!(
            precision_backend(Backend::Auto, Precision::Int8).unwrap(),
            Backend::Hexagon
        );
        assert_eq!(
            precision_backend(Backend::Auto, Precision::Float32).unwrap(),
            Backend::Auto
        );
        assert_eq!(
            precision_backend(Backend::Hexagon, Precision::Auto).unwrap(),
            Backend::Hexagon
        );
        for backend in [Backend::Cpu, Backend::Vulkan] {
            assert!(precision_backend(backend, Precision::Int8).is_err());
        }
        assert!(precision_backend(Backend::Hexagon, Precision::Float32).is_err());
        for backend in [
            Backend::Auto,
            Backend::Cpu,
            Backend::Vulkan,
            Backend::Hexagon,
        ] {
            assert!(precision_backend(backend, Precision::Float16).is_err());
        }
    }

    #[test]
    fn catalog_is_moonshine_only_and_rejects_invalid_input_before_loading() {
        let cache = tempfile::tempdir().unwrap();
        let engine = SpeechEngine::new(cache.path().to_string_lossy().into());
        let models = engine.models();
        assert_eq!(models.len(), 6);
        assert!(
            models
                .iter()
                .all(|m| !m.installed && m.languages.len() == 1)
        );
        assert!(
            engine
                .transcribe(
                    ModelId::EnglishTiny,
                    Backend::Auto,
                    Precision::Auto,
                    Language::Latin,
                    vec![0.; 16000]
                )
                .is_err()
        );
        assert!(
            !engine.automatic_gpu_failed.load(Ordering::Relaxed),
            "Missing download must not disable GPU"
        );
        for samples in [
            vec![],
            vec![f32::NAN],
            vec![f32::INFINITY],
            vec![0.; moonshine::MAX_SAMPLES + 1],
        ] {
            assert!(
                engine
                    .transcribe(
                        ModelId::EnglishTiny,
                        Backend::Cpu,
                        Precision::Auto,
                        Language::Latin,
                        samples
                    )
                    .is_err()
            );
        }
        assert!(
            engine
                .transcribe(
                    ModelId::EnglishTiny,
                    Backend::Cpu,
                    Precision::Auto,
                    Language::Japanese,
                    vec![0.; 16000]
                )
                .is_err()
        );
        assert!(
            engine
                .transcribe(
                    ModelId::EnglishTiny,
                    Backend::Cpu,
                    Precision::Auto,
                    Language::Latin,
                    vec![0.; 16000]
                )
                .unwrap_err()
                .to_string()
                .contains("Download")
        );
    }
}
