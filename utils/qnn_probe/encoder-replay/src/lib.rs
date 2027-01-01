//! Linux-only Moonshine diagnostic. Keep the original ORT table intact except
//! for the single-input features -> encoded Run call.
use std::{
    env,
    ffi::{CStr, CString, c_char},
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    ptr,
    sync::{Mutex, OnceLock},
};

#[allow(
    clippy::type_complexity,
    non_camel_case_types,
    non_upper_case_globals,
    non_snake_case,
    dead_code
)]
mod ort {
    include!(concat!(env!("OUT_DIR"), "/ort.rs"));
}
use ort::*;
const _: () = assert!(ORT_API_VERSION == 29);
const FLOAT: ONNXTensorElementDataType =
    ONNXTensorElementDataType_ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Runtime {
    _library: libloading::Library,
    base: OrtApiBase,
    real: OrtApi,
    wrapped: OrtApi,
}

fn path(name: &str) -> Result<PathBuf> {
    env::var_os(name)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("Missing {name}").into())
}

fn load() -> Result<Runtime> {
    // The caller supplies the pinned full runtime, independent of the SDK's
    // private library. Keep it loaded for the lifetime of both API tables.
    unsafe {
        let library = libloading::Library::new(path("FUMO_DIAG_ORT")?)?;
        let get = library.get::<unsafe extern "C" fn() -> *const OrtApiBase>(b"OrtGetApiBase\0")?;
        let base = *get().as_ref().ok_or("missing runtime API base")?;
        let real = *base.GetApi.unwrap()(ORT_API_VERSION)
            .as_ref()
            .ok_or("runtime lacks API 29")?;
        let wrapped = OrtApi {
            Run: Some(run),
            ..real
        };
        let version = CStr::from_ptr(base.GetVersionString.unwrap()());
        eprintln!(
            "FUMO_SDK_REPLAY_BOUND runtime={} api={ORT_API_VERSION}",
            version.to_string_lossy()
        );
        Ok(Runtime {
            _library: library,
            base,
            real,
            wrapped,
        })
    }
}

fn runtime() -> &'static Runtime {
    static INSTANCE: OnceLock<Runtime> = OnceLock::new();
    INSTANCE.get_or_init(|| {
        load().unwrap_or_else(|e| {
            eprintln!("FUMO_SDK_REPLAY_INIT_ERROR {e}");
            std::process::abort()
        })
    })
}

extern "C" fn get_api(version: u32) -> *const OrtApi {
    let rt = runtime();
    // Never advertise an API newer than the table we compiled against.
    if version > ORT_API_VERSION || unsafe { rt.base.GetApi.unwrap()(version) }.is_null() {
        ptr::null()
    } else {
        &rt.wrapped
    }
}
extern "C" fn version() -> *const c_char {
    unsafe { runtime().base.GetVersionString.unwrap()() }
}
#[unsafe(no_mangle)]
pub extern "C" fn OrtGetApiBase() -> *const OrtApiBase {
    static BASE: OrtApiBase = OrtApiBase {
        GetApi: Some(get_api),
        GetVersionString: Some(version),
    };
    &BASE
}

// Forward the original status pointer to the SDK, including on CPU fallback.
#[derive(Debug)]
enum Failure {
    Ort(OrtStatusPtr),
    Diagnostic(Box<dyn std::error::Error>),
}
impl From<Box<dyn std::error::Error>> for Failure {
    fn from(error: Box<dyn std::error::Error>) -> Self {
        Self::Diagnostic(error)
    }
}
type RunResult<T> = std::result::Result<T, Failure>;
fn check(status: OrtStatusPtr) -> RunResult<()> {
    if status.is_null() {
        Ok(())
    } else {
        Err(Failure::Ort(status))
    }
}

// The tensor must be live and owned by this runtime.
unsafe fn frames(api: &OrtApi, tensor: *const OrtValue) -> RunResult<usize> {
    // The SDK owns the tensors throughout Run. Only the shape info is ours.
    let mut info = ptr::null_mut();
    unsafe {
        check(api.GetTensorTypeAndShape.unwrap()(tensor, &mut info))?;
        let result = (|| {
            let mut dtype = 0;
            let mut rank = 0;
            check(api.GetTensorElementType.unwrap()(info, &mut dtype))?;
            check(api.GetDimensionsCount.unwrap()(info, &mut rank))?;
            let mut dim = [0; 3];
            if rank == 3 && dtype == FLOAT {
                check(api.GetDimensions.unwrap()(info, dim.as_mut_ptr(), rank))?;
                if let [1, n @ 1..=20_000, 320] = dim {
                    return Ok(n as usize);
                }
            }
            Err(Failure::Diagnostic(
                "Expected float32 encoder tensor [1,N,320]".into(),
            ))
        })();
        api.ReleaseTensorTypeAndShapeInfo.unwrap()(info);
        result
    }
}

// The tensor must be live and owned by this runtime. Check that its storage
// is CPU-accessible before borrowing it as a slice.
unsafe fn data(api: &OrtApi, tensor: *mut OrtValue) -> RunResult<*mut u8> {
    let mut info = ptr::null();
    let mut device = 0;
    unsafe {
        check(api.GetTensorMemoryInfo.unwrap()(tensor, &mut info))?;
        api.MemoryInfoGetDeviceType.unwrap()(info, &mut device);
    }
    if device != OrtMemoryInfoDeviceType_OrtMemoryInfoDeviceType_CPU {
        return Err(Failure::Diagnostic("Expected CPU tensor storage".into()));
    }
    let mut address = ptr::null_mut();
    check(unsafe { api.GetTensorMutableData.unwrap()(tensor, &mut address) })?;
    if address.is_null() {
        return Err(Failure::Diagnostic("Missing tensor data".into()));
    }
    Ok(address.cast())
}

fn save(file: &Path, bytes: &[u8]) -> Result<()> {
    File::create_new(file)?.write_all(bytes)?;
    Ok(())
}

fn read_exact(file: &Path, size: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size);
    File::open(file)?
        .take(size as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() != size {
        return Err(format!("Incorrect tensor size in {}", file.display()).into());
    }
    Ok(bytes)
}

enum Action {
    Capture,
    Cpu,
    Replay(Vec<u8>),
}
fn prepare(
    stem: &str,
    capture: &Path,
    input: &[u8],
    mode: &str,
    replay: impl FnOnce() -> Result<PathBuf>,
) -> Result<Action> {
    let file = capture.join(format!("{stem}.input.f32"));
    match mode {
        "capture" => {
            save(&file, input)?;
            Ok(Action::Capture)
        }
        "replay" => {
            if read_exact(&file, input.len())? != input {
                return Err(format!("Replay input mismatch at {stem}").into());
            }
            let output = replay()?.join(format!("{stem}.output.f32"));
            if output.try_exists()? {
                Ok(Action::Replay(read_exact(&output, input.len())?))
            } else {
                Ok(Action::Cpu)
            }
        }
        _ => Err("Unknown diagnostic mode".into()),
    }
}

fn log(index: usize, n: usize, mode: &str) -> Result<()> {
    let runtime = unsafe { CStr::from_ptr(version()) }.to_string_lossy();
    let event = serde_json::json!({"index": index, "N": n, "dtype": "float32le",
        "shape": [1,n,320], "mode": mode, "runtime": runtime});
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path("FUMO_DIAG_LOG")?)?;
    writeln!(file, "{event}")?;
    Ok(())
}

unsafe fn encoder(
    input: *const OrtValue,
    output: *mut *mut OrtValue,
    original: impl FnOnce() -> OrtStatusPtr,
) -> RunResult<()> {
    static INDEX: Mutex<usize> = Mutex::new(0);
    let mut counter = INDEX.lock().unwrap();
    let api = &runtime().real;
    let n = unsafe { frames(api, input)? };
    let size = n * 320 * size_of::<f32>();
    let index = *counter;
    *counter += 1;
    let stem = format!("window_{index:05}");
    let capture = path("FUMO_DIAG_CAPTURE_DIR")?;
    // Only borrow the CPU tensor for I/O, never across the original Run.
    let bytes = unsafe { std::slice::from_raw_parts(data(api, input.cast_mut())?, size) };
    let mode = match prepare(
        &stem,
        &capture,
        bytes,
        &env::var("FUMO_DIAG_MODE").unwrap_or_default(),
        || path("FUMO_DIAG_REPLAY_DIR"),
    )? {
        Action::Capture => {
            check(original())?;
            let result = unsafe { *output };
            if result.is_null() || unsafe { frames(api, result)? } != n {
                return Err(Failure::Diagnostic(
                    "Encoder output shape differs from input".into(),
                ));
            }
            let bytes = unsafe { std::slice::from_raw_parts(data(api, result)?, size) };
            save(&capture.join(format!("{stem}.cpu.f32")), bytes)?;
            "original_cpu_capture"
        }
        Action::Cpu => {
            check(original())?;
            "original_cpu_no_replay_file"
        }
        Action::Replay(bytes) => unsafe {
            if !(*output).is_null() {
                return Err(Failure::Diagnostic(
                    "Unexpected preallocated SDK encoder output".into(),
                ));
            }
            let mut allocator = ptr::null_mut();
            check(api.GetAllocatorWithDefaultOptions.unwrap()(&mut allocator))?;
            let shape = [1, n as i64, 320];
            let mut result = ptr::null_mut();
            check(api.CreateTensorAsOrtValue.unwrap()(
                allocator,
                shape.as_ptr(),
                shape.len(),
                FLOAT,
                &mut result,
            ))?;
            let written = data(api, result).and_then(|dst| {
                ptr::copy_nonoverlapping(bytes.as_ptr(), dst, size);
                log(index, n, "strict_recorded_tensor_replay")?;
                Ok(())
            });
            if written.is_err() {
                api.ReleaseValue.unwrap()(result);
            } else {
                *output = result;
            }
            return written;
        },
    };
    log(index, n, mode)?;
    Ok(())
}

unsafe extern "C" fn run(
    session: *mut OrtSession,
    options: *const OrtRunOptions,
    names: *const *const c_char,
    inputs: *const *const OrtValue,
    count: usize,
    targets: *const *const c_char,
    target_count: usize,
    outputs: *mut *mut OrtValue,
) -> OrtStatusPtr {
    let api = &runtime().real;
    let original = || unsafe {
        api.Run.unwrap()(
            session,
            options,
            names,
            inputs,
            count,
            targets,
            target_count,
            outputs,
        )
    };
    // ORT Run supplies arrays with the corresponding counts and NUL-terminated names.
    unsafe {
        if count != 1
            || target_count != 1
            || names.is_null()
            || targets.is_null()
            || inputs.is_null()
            || outputs.is_null()
            || (*inputs).is_null()
            || (*names).is_null()
            || (*targets).is_null()
            || CStr::from_ptr(*names) != c"features"
            || CStr::from_ptr(*targets) != c"encoded"
        {
            return original();
        }
        match encoder(*inputs, outputs, original) {
            Ok(()) => ptr::null_mut(),
            Err(Failure::Ort(status)) => status,
            Err(Failure::Diagnostic(error)) => {
                eprintln!("FUMO_SDK_REPLAY_ERROR {error}");
                let message = CString::new(error.to_string()).unwrap_or_default();
                api.CreateStatus.unwrap()(OrtErrorCode_ORT_FAIL, message.as_ptr())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_matching_windows_can_be_replayed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let window =
            |mode, input: &[u8]| prepare("window_00000", root, input, mode, || Ok(root.into()));
        let input = [1, 2, 3, 4];
        assert!(matches!(window("capture", &input), Ok(Action::Capture)));
        assert!(window("capture", &[0; 4]).is_err());
        assert!(matches!(window("replay", &input), Ok(Action::Cpu)));
        let output = root.join("window_00000.output.f32");
        for n in [3, 5] {
            fs::write(&output, vec![0; n]).unwrap();
            assert!(window("replay", &input).is_err());
        }
        fs::write(&output, [8; 4]).unwrap();
        assert!(window("replay", &[0; 4]).is_err());
        assert!(matches!(window("replay", &input), Ok(Action::Replay(data)) if data == [8;4]));
        assert!(window("unknown", &input).is_err());
    }

    #[test]
    #[ignore = "Set FUMO_DIAG_ORT to the full Linux ORT 1.29 shared library"]
    fn checks_real_runtime_tensors_and_api_bounds() {
        assert!(get_api(30).is_null());
        let api = unsafe { &*get_api(29) };
        unsafe {
            let mut alloc = ptr::null_mut();
            check(api.GetAllocatorWithDefaultOptions.unwrap()(&mut alloc)).unwrap();
            for dims in [[1, 2, 320], [2, 2, 320], [1, 2, 319], [1, 0, 320]] {
                let mut value = ptr::null_mut();
                check(api.CreateTensorAsOrtValue.unwrap()(
                    alloc,
                    dims.as_ptr(),
                    dims.len(),
                    FLOAT,
                    &mut value,
                ))
                .unwrap();
                if dims == [1, 2, 320] {
                    assert_eq!(frames(api, value).unwrap(), 2);
                    assert!(!data(api, value).unwrap().is_null());
                } else {
                    assert!(frames(api, value).is_err());
                }
                api.ReleaseValue.unwrap()(value);
            }
        }
    }
}
