//! Moonshine Voice 0.1.6 C ABI (header version 30000), backed directly by ORT.
//! Keep the library alive for the process lifetime. Handles are serialized by
//! State; borrowed transcript memory is copied before another native call.
use crate::{ModelId, SpeechError, compute::Recognizer, failed, moonshine::Recognition};
use std::{
    ffi::{CStr, CString, c_char},
    path::Path,
    sync::{Mutex, OnceLock},
};

#[repr(C)]
struct OptionPair {
    name: *const c_char,
    value: *const c_char,
}
#[repr(C)]
struct Line {
    text: *const c_char,
    audio: *const f32,
    audio_count: usize,
    start: f32,
    duration: f32,
    id: u64,
    complete: i8,
    updated: i8,
    new: i8,
    text_changed: i8,
    speakers_changed: i8,
    speakers: *const std::ffi::c_void,
    speaker_count: u64,
    latency: u32,
    words: *const std::ffi::c_void,
    word_count: u64,
}
#[repr(C)]
struct Transcript {
    lines: *const Line,
    count: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct NativeQnnStats {
    sessions: u64,
    qnn_nodes: u64,
    cpu_nodes: u64,
    qnn_partitions: u64,
    qnn_runs: u64,
    cpu_runs: u64,
    failed_qnn_runs: u64,
    context_cache_hits: u64,
    context_cache_misses: u64,
    session_load_ns: u64,
    compiled_session_ns: u64,
    cached_session_ns: u64,
    qnn_run_ns: u64,
    cpu_run_ns: u64,
    fallback_code: u64,
}
const _: [(); 15 * 8] = [(); std::mem::size_of::<NativeQnnStats>()];
struct QnnApi {
    set_config: unsafe extern "C" fn(*const crate::qnn_assets::NativeConfig),
    last_error: unsafe extern "C" fn() -> *const c_char,
    device: unsafe extern "C" fn(*mut c_char, usize) -> i32,
    stats: unsafe extern "C" fn(i32, *mut NativeQnnStats) -> i32,
}

struct Api {
    _library: libloading::Library,
    load: unsafe extern "C" fn(*const c_char, u32, *const OptionPair, u64, i32) -> i32,
    free: unsafe extern "C" fn(i32),
    create: unsafe extern "C" fn(i32, u32) -> i32,
    free_stream: unsafe extern "C" fn(i32, i32) -> i32,
    start: unsafe extern "C" fn(i32, i32) -> i32,
    stop: unsafe extern "C" fn(i32, i32) -> i32,
    append: unsafe extern "C" fn(i32, i32, *const f32, u64, i32, u32) -> i32,
    poll: unsafe extern "C" fn(i32, i32, u32, *mut *const Transcript) -> i32,
    context: unsafe extern "C" fn(i32, *const c_char, i32) -> i32,
    error: unsafe extern "C" fn(i32) -> *const c_char,
    qnn: Option<QnnApi>,
}
fn api() -> Result<&'static Api, SpeechError> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        (|| {
            let path = std::env::var("FUMO_MOONSHINE_LIBRARY")
                .unwrap_or_else(|_| "libmoonshine.so".into());
            let library = libloading::Library::new(path).map_err(|e| e.to_string())?;
            let version = library
                .get::<unsafe extern "C" fn() -> i32>(b"moonshine_get_version\0")
                .map_err(|e| e.to_string())?();
            if version != 30000 {
                return Err(format!("Expected Moonshine C ABI 30000, found {version}"));
            }
            macro_rules! symbol {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            Ok(Api {
                load: symbol!("moonshine_load_transcriber_from_files"),
                free: symbol!("moonshine_free_transcriber"),
                create: symbol!("moonshine_create_stream"),
                free_stream: symbol!("moonshine_free_stream"),
                start: symbol!("moonshine_start_stream"),
                stop: symbol!("moonshine_stop_stream"),
                append: symbol!("moonshine_transcribe_add_audio_to_stream"),
                poll: symbol!("moonshine_transcribe_stream"),
                context: symbol!("moonshine_transcriber_set_context"),
                error: symbol!("moonshine_error_to_string"),
                qnn: (|| -> Result<QnnApi, libloading::Error> {
                    Ok(QnnApi {
                        set_config: *library.get(b"fumo_qnn_set_encoder_config_v2\0")?,
                        last_error: *library.get(b"fumo_qnn_last_error\0")?,
                        device: *library.get(b"fumo_qnn_device_description\0")?,
                        stats: *library.get(b"fumo_qnn_transcriber_stats\0")?,
                    })
                })()
                .ok(),
                _library: library,
            })
        })()
    })
    .as_ref()
    .map_err(failed)
}
impl Api {
    fn check(&self, code: i32) -> Result<(), SpeechError> {
        if code >= 0 {
            return Ok(());
        }
        let reason = unsafe { (self.error)(code) };
        Err(failed(if reason.is_null() {
            format!("Moonshine ORT error {code}")
        } else {
            unsafe { CStr::from_ptr(reason) }
                .to_string_lossy()
                .into_owned()
        }))
    }
}

#[derive(Default)]
struct State {
    stream: Option<i32>,
    samples: Vec<f32>,
    sealed: bool,
    context: Option<String>,
    qnn_start: NativeQnnStats,
}
fn prune_qnn_profiles(directory: &Path, keep: usize) -> Result<(), SpeechError> {
    let mut files = std::fs::read_dir(directory)
        .map_err(failed)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("speech-qnn-")
                && entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
        })
        .map(|entry| {
            (
                entry
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                entry.path(),
            )
        })
        .collect::<Vec<_>>();
    files.sort();
    for (_, path) in files.iter().take(files.len().saturating_sub(keep)) {
        std::fs::remove_file(path).map_err(failed)?;
    }
    Ok(())
}
pub(crate) struct Onnx {
    api: &'static Api,
    handle: i32,
    state: Mutex<State>,
    qnn: Option<String>,
    qnn_error: String,
}
impl Onnx {
    pub fn available() -> bool {
        api().is_ok()
    }
    pub fn qnn_device() -> Result<String, SpeechError> {
        let api = api()?;
        let qnn = api
            .qnn
            .as_ref()
            .ok_or_else(|| failed("Moonshine was built without the QNN plugin adapter"))?;
        let mut buffer = [0 as c_char; 4096];
        if unsafe { (qnn.device)(buffer.as_mut_ptr(), buffer.len()) } != 0 {
            return Err(failed(
                unsafe { CStr::from_ptr((qnn.last_error)()) }.to_string_lossy(),
            ));
        }
        Ok(unsafe { CStr::from_ptr(buffer.as_ptr()) }
            .to_string_lossy()
            .into_owned())
    }
    pub fn load(directory: &Path, id: ModelId) -> Result<Self, SpeechError> {
        Self::load_backend(directory, id, false)
    }
    pub fn load_qnn(directory: &Path, id: ModelId) -> Result<Self, SpeechError> {
        Self::load_backend(directory, id, true)
    }
    fn load_backend(directory: &Path, id: ModelId, use_qnn: bool) -> Result<Self, SpeechError> {
        let api = api()?;
        let path = CString::new(directory.to_string_lossy().as_bytes()).map_err(failed)?;
        let architecture = match id {
            ModelId::EnglishSmall | ModelId::JapaneseSmall => 4,
            ModelId::EnglishMedium => 5,
            _ => 2,
        };
        let mut options = vec![OptionPair {
            name: c"return_audio_data".as_ptr(),
            value: c"false".as_ptr(),
        }];
        // Diagnostic opt-in only; ordinary dictation performs no profile IO.
        let diagnostics =
            use_qnn && std::env::var("FUMO_QNN_PROFILE").is_ok_and(|value| value == "1");
        let profile_directory = if diagnostics {
            directory.join("qnn-profiles")
        } else {
            std::path::PathBuf::new()
        };
        let mut qnn_error = String::new();
        let prepared = if use_qnn {
            match crate::qnn_assets::Config::load(directory, id, &profile_directory) {
                Ok(config) => Some(config),
                Err(error) => {
                    qnn_error = error.to_string();
                    None
                }
            }
        } else {
            None
        };
        let native_config = prepared.as_ref().map(crate::qnn_assets::Config::native);
        if use_qnn {
            let qnn = api
                .qnn
                .as_ref()
                .ok_or_else(|| failed("Moonshine was built without the QNN plugin adapter"))?;
            if diagnostics {
                std::fs::create_dir_all(&profile_directory).map_err(failed)?;
                // At most 16 previous profiles plus the current five/six
                // component sessions; no unbounded diagnostic storage growth.
                prune_qnn_profiles(&profile_directory, 16)?;
            }
            unsafe {
                (qnn.set_config)(
                    native_config
                        .as_ref()
                        .map_or(std::ptr::null(), |config| config),
                );
            }
            options.push(OptionPair {
                name: c"ort_providers".as_ptr(),
                value: c"QNN".as_ptr(),
            });
        }
        let handle = unsafe {
            (api.load)(
                path.as_ptr(),
                architecture,
                options.as_ptr(),
                options.len() as u64,
                30000,
            )
        };
        let qnn = if use_qnn {
            let qnn = api.qnn.as_ref().unwrap();
            let error = unsafe { CStr::from_ptr((qnn.last_error)()) }
                .to_string_lossy()
                .into_owned();
            unsafe {
                (qnn.set_config)(std::ptr::null());
            }
            if handle < 0 {
                return Err(failed(format!("QNN speech model could not load: {error}")));
            }
            // Buckets compile lazily when an actual encoder window exists.
            // Assignment alone is not an inference/backend success signal.
            Some(profile_directory.to_string_lossy().into_owned())
        } else {
            None
        };
        api.check(handle)?;
        Ok(Self {
            api,
            handle,
            state: Mutex::new(State::default()),
            qnn,
            qnn_error,
        })
    }
    fn raw_qnn_stats(&self) -> NativeQnnStats {
        let mut stats = NativeQnnStats::default();
        if let Some(qnn) = self.api.qnn.as_ref().filter(|_| self.qnn.is_some())
            && unsafe { (qnn.stats)(self.handle, &mut stats) } < 0
        {
            return NativeQnnStats::default();
        }
        stats
    }
    fn clear(&self, state: &mut State) {
        if let Some(stream) = state.stream.take() {
            unsafe {
                (self.api.free_stream)(self.handle, stream);
            }
        }
        *state = State {
            qnn_start: self.raw_qnn_stats(),
            ..State::default()
        };
    }
}
impl Recognizer for Onnx {
    fn reset(&self) {
        if let Ok(mut state) = self.state.lock() {
            self.clear(&mut state);
        }
    }
    fn npu_stats(&self) -> Option<crate::NpuStats> {
        None
    }
    fn qnn_stats(&self) -> Option<crate::QnnGraphStats> {
        let profile = self.qnn.as_ref()?;
        let state = self.state.lock().ok()?;
        let raw = self.raw_qnn_stats();
        let start = state.qnn_start;
        let cpu_encoder_runs = raw.cpu_runs.saturating_sub(start.cpu_runs);
        let fallback_reason = if cpu_encoder_runs == 0 {
            String::new()
        } else if !self.qnn_error.is_empty() {
            self.qnn_error.clone()
        } else {
            unsafe { CStr::from_ptr((self.api.qnn.as_ref()?.last_error)()) }
                .to_string_lossy()
                .into_owned()
        };
        Some(crate::QnnGraphStats {
            sessions: raw.sessions,
            qnn_nodes: raw.qnn_nodes,
            cpu_nodes: raw.cpu_nodes,
            qnn_partitions: raw.qnn_partitions,
            qnn_encoder_runs: raw.qnn_runs.saturating_sub(start.qnn_runs),
            cpu_encoder_runs,
            owner_qnn_encoder_runs: raw.qnn_runs,
            owner_cpu_encoder_runs: raw.cpu_runs,
            failed_qnn_runs: raw.failed_qnn_runs.saturating_sub(start.failed_qnn_runs),
            context_cache_hits: raw.context_cache_hits,
            context_cache_misses: raw.context_cache_misses,
            session_load_ns: raw.session_load_ns,
            compiled_session_ns: raw.compiled_session_ns,
            cached_session_ns: raw.cached_session_ns,
            qnn_run_ns: raw.qnn_run_ns.saturating_sub(start.qnn_run_ns),
            cpu_run_ns: raw.cpu_run_ns.saturating_sub(start.cpu_run_ns),
            fallback_code: if cpu_encoder_runs > 0 {
                raw.fallback_code
            } else {
                0
            },
            fallback_reason,
            profile_directory: profile.clone(),
        })
    }
    fn transcribe(
        &self,
        samples: &[f32],
        language: ime_core::Language,
        final_chunk: bool,
        context: &str,
    ) -> Result<Recognition, SpeechError> {
        let mut state = self.state.lock().map_err(failed)?;
        if state.sealed || !samples.starts_with(&state.samples) {
            self.clear(&mut state);
        }
        if state.stream.is_none() {
            state.qnn_start = self.raw_qnn_stats();
            let stream = unsafe { (self.api.create)(self.handle, 0) };
            self.api.check(stream)?;
            state.stream = Some(stream);
            self.api
                .check(unsafe { (self.api.start)(self.handle, stream) })?;
        }
        if state.context.as_deref() != Some(context) {
            let text = CString::new(context.replace('\0', "")).map_err(failed)?;
            self.api
                .check(unsafe { (self.api.context)(self.handle, text.as_ptr(), 200) })?;
            state.context = Some(context.into());
        }
        let stream = state.stream.unwrap();
        let suffix = &samples[state.samples.len()..];
        if !suffix.is_empty() {
            self.api.check(unsafe {
                (self.api.append)(
                    self.handle,
                    stream,
                    suffix.as_ptr(),
                    suffix.len() as u64,
                    16000,
                    0,
                )
            })?;
        }
        state.samples.clear();
        state.samples.extend_from_slice(samples);
        if final_chunk {
            // Upstream 0.1.6 returns its cached provisional text if stop follows
            // a poll with no pending audio. A short silence tail gives flush a
            // real final batch, releasing encoder lookahead and re-decoding EOS.
            let tail = [0f32; 320];
            self.api.check(unsafe {
                (self.api.append)(
                    self.handle,
                    stream,
                    tail.as_ptr(),
                    tail.len() as u64,
                    16000,
                    0,
                )
            })?;
            self.api
                .check(unsafe { (self.api.stop)(self.handle, stream) })?;
            state.sealed = true;
        }
        let mut transcript = std::ptr::null();
        self.api.check(unsafe {
            (self.api.poll)(self.handle, stream, u32::from(final_chunk), &mut transcript)
        })?;
        let mut text = String::new();
        if let Some(transcript) = unsafe { transcript.as_ref() } {
            if transcript.count > 4096 || (transcript.count > 0 && transcript.lines.is_null()) {
                return Err(failed("Invalid Moonshine transcript"));
            }
            if transcript.count > 0 {
                for line in unsafe {
                    std::slice::from_raw_parts(transcript.lines, transcript.count as usize)
                } {
                    if !line.text.is_null() {
                        let part = unsafe { CStr::from_ptr(line.text) }.to_string_lossy();
                        if !part.is_empty() {
                            if !text.is_empty() && language == ime_core::Language::Latin {
                                text.push(' ');
                            }
                            text.push_str(part.trim());
                        }
                    }
                }
            }
        }
        Ok(Recognition {
            text,
            #[cfg(test)]
            tokens: Vec::new(),
        })
    }
}
impl Drop for Onnx {
    fn drop(&mut self) {
        self.reset();
        unsafe {
            (self.api.free)(self.handle);
        }
    }
}

#[cfg(test)]
mod qnn_profile_tests {
    #[test]
    fn retention_only_removes_our_old_completed_profiles() {
        let directory = tempfile::tempdir().unwrap();
        for i in 0..24 {
            std::fs::write(
                directory.path().join(format!("speech-qnn-{i:02}.json")),
                b"[]",
            )
            .unwrap();
        }
        std::fs::write(directory.path().join("user-note.txt"), b"keep").unwrap();
        std::fs::write(directory.path().join("speech-qnn-live.partial"), b"keep").unwrap();
        super::prune_qnn_profiles(directory.path(), 16).unwrap();
        let entries = std::fs::read_dir(directory.path())
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(18, entries.len());
        assert_eq!(
            b"keep",
            std::fs::read(directory.path().join("user-note.txt"))
                .unwrap()
                .as_slice()
        );
        assert_eq!(
            b"keep",
            std::fs::read(directory.path().join("speech-qnn-live.partial"))
                .unwrap()
                .as_slice()
        );
    }
}
