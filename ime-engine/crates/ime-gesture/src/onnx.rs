//! Lazy generic ORT C API23 adapter for the already-bundled Android runtime.
//! No symbol lookup, environment/session construction or model IO occurs until
//! `Model::load` on its owning decoder worker. No Moonshine handles are used.
use std::{
    ffi::{CStr, c_char, c_void},
    ptr,
    sync::{Arc, Mutex, OnceLock},
};
#[path = "ort_indices.rs"]
mod indices;
type Handle = *mut c_void;
type Status = Handle;
#[repr(C)]
struct ApiBase {
    get_api: unsafe extern "C" fn(u32) -> *const *const c_void,
    version: unsafe extern "C" fn() -> *const c_char,
}
struct Api {
    _library: libloading::Library,
    table: usize,
    environment: usize,
    version: String,
}
// The official immutable API table/environment are process-owned. Session runs
// and buffers below are serialized separately; no borrowed output escapes.
macro_rules! call{
    ($api:expr,$slot:ident,$sig:ty $(,$arg:expr)* $(,)?)=>{{
        let function: $sig=unsafe{std::mem::transmute(*(($api.table as *const *const c_void).add(indices::$slot)))};
        unsafe{function($($arg),*)}
    }}
}
impl Api {
    fn check(&self, status: Status) -> Result<(), String> {
        if status.is_null() {
            return Ok(());
        }
        let message = call!(
            self,
            GETERRORMESSAGE,
            unsafe extern "C" fn(Handle) -> *const c_char,
            status
        );
        let error = if message.is_null() {
            "ONNX Runtime error".into()
        } else {
            unsafe { CStr::from_ptr(message) }
                .to_string_lossy()
                .into_owned()
        };
        call!(self, RELEASESTATUS, unsafe extern "C" fn(Handle), status);
        Err(error)
    }
    fn load() -> Result<Self, String> {
        // Resolve the versioned table while its owning library is alive.
        let (library, table, version) = unsafe {
            let path =
                std::env::var_os("FUMO_ONNX_LIBRARY").unwrap_or_else(|| "libonnxruntime.so".into());
            let library = libloading::Library::new(path).map_err(|e| e.to_string())?;
            let get = library
                .get::<unsafe extern "C" fn() -> *const ApiBase>(b"OrtGetApiBase\0")
                .map_err(|e| e.to_string())?;
            let base = get().as_ref().ok_or("Missing ORT API base")?;
            let table = (base.get_api)(23);
            if table.is_null() {
                return Err("Bundled runtime does not support ORT C API23".into());
            }
            let version = CStr::from_ptr((base.version)())
                .to_string_lossy()
                .into_owned();
            (library, table, version)
        };
        let mut api = Self {
            _library: library,
            table: table as usize,
            environment: 0,
            version,
        };
        let mut environment = ptr::null_mut();
        api.check(call!(
            &api,
            CREATEENV,
            unsafe extern "C" fn(i32, *const c_char, *mut Handle) -> Status,
            2,
            c"fumo-gesture".as_ptr(),
            &mut environment
        ))?;
        if let Err(error) = api.check(call!(
            &api,
            DISABLETELEMETRYEVENTS,
            unsafe extern "C" fn(Handle) -> Status,
            environment
        )) {
            call!(&api, RELEASEENV, unsafe extern "C" fn(Handle), environment);
            return Err(error);
        }
        api.environment = environment as usize;
        Ok(api)
    }
}
fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(Api::load).as_ref().map_err(Clone::clone)
}

struct State {
    api: &'static Api,
    session: Handle,
    memory: Handle,
    input: Handle,
    outputs: [Handle; 2],
    features: [f32; 512],
    coefficients: [f32; 2048],
    gates: [f32; 32],
}
// ORT documents CPU sessions as thread-safe. We additionally guard every buffer
// and call with the owning Mutex, and never move a live buffer allocation.
unsafe impl Send for State {}
impl Drop for State {
    fn drop(&mut self) {
        for value in [self.input, self.outputs[0], self.outputs[1]] {
            if !value.is_null() {
                call!(self.api, RELEASEVALUE, unsafe extern "C" fn(Handle), value);
            }
        }
        if !self.session.is_null() {
            call!(
                self.api,
                RELEASESESSION,
                unsafe extern "C" fn(Handle),
                self.session
            );
        }
        if !self.memory.is_null() {
            call!(
                self.api,
                RELEASEMEMORYINFO,
                unsafe extern "C" fn(Handle),
                self.memory
            );
        }
    }
}

pub struct Model {
    state: Mutex<Box<State>>,
    _bytes: Arc<[u8]>,
    api: &'static Api,
}
impl Model {
    pub fn load(bytes: Arc<[u8]>) -> Result<Self, String> {
        if bytes.len() < 16 || bytes.len() > 16 * 1024 * 1024 {
            return Err("Invalid gesture model size".into());
        }
        let api = api()?;
        let mut options = ptr::null_mut();
        api.check(call!(
            api,
            CREATESESSIONOPTIONS,
            unsafe extern "C" fn(*mut Handle) -> Status,
            &mut options
        ))?;
        let mut state = Box::new(State {
            api,
            session: ptr::null_mut(),
            memory: ptr::null_mut(),
            input: ptr::null_mut(),
            outputs: [ptr::null_mut(); 2],
            features: [0.; 512],
            coefficients: [0.; 2048],
            gates: [0.; 32],
        });
        // Box is allocated before exposing tensor pointers; moving the Box or
        // Mutex never moves these buffers. OrtValues are released before them.
        let initialize = (|| -> Result<(), String> {
            for (slot, value) in [
                (indices::SETINTRAOPNUMTHREADS, 1),
                (indices::SETINTEROPNUMTHREADS, 1),
                (indices::SETSESSIONEXECUTIONMODE, 0),
                (indices::SETSESSIONGRAPHOPTIMIZATIONLEVEL, 1),
            ] {
                let function: unsafe extern "C" fn(Handle, i32) -> Status = unsafe {
                    std::mem::transmute(*((api.table as *const *const c_void).add(slot)))
                };
                api.check(unsafe { function(options, value) })?;
            }
            api.check(call!(
                api,
                ADDSESSIONCONFIGENTRY,
                unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> Status,
                options,
                c"session.intra_op.allow_spinning".as_ptr(),
                c"0".as_ptr()
            ))?;
            api.check(call!(
                api,
                CREATESESSIONFROMARRAY,
                unsafe extern "C" fn(Handle, *const c_void, usize, Handle, *mut Handle) -> Status,
                api.environment as Handle,
                bytes.as_ptr().cast(),
                bytes.len(),
                options,
                &mut state.session
            ))?;
            api.check(call!(
                api,
                CREATECPUMEMORYINFO,
                unsafe extern "C" fn(i32, i32, *mut Handle) -> Status,
                1,
                0,
                &mut state.memory
            ))?;
            let create = |buffer: *mut f32, len: usize, shape: &[i64], output: &mut Handle| {
                api.check(call!(
                    api,
                    CREATETENSORWITHDATAASORTVALUE,
                    unsafe extern "C" fn(
                        Handle,
                        *mut c_void,
                        usize,
                        *const i64,
                        usize,
                        i32,
                        *mut Handle,
                    ) -> Status,
                    state.memory,
                    buffer.cast(),
                    len * 4,
                    shape.as_ptr(),
                    shape.len(),
                    1,
                    output
                ))
            };
            create(
                state.features.as_mut_ptr(),
                512,
                &[1, 8, 64],
                &mut state.input,
            )?;
            create(
                state.coefficients.as_mut_ptr(),
                2048,
                &[1, 32, 64],
                &mut state.outputs[0],
            )?;
            create(
                state.gates.as_mut_ptr(),
                32,
                &[1, 32],
                &mut state.outputs[1],
            )?;
            Ok(())
        })();
        call!(
            api,
            RELEASESESSIONOPTIONS,
            unsafe extern "C" fn(Handle),
            options
        );
        initialize?;
        Ok(Self {
            state: Mutex::new(state),
            _bytes: bytes,
            api,
        })
    }
    pub fn runtime_version(&self) -> &str {
        &self.api.version
    }
    /// Copy a small result out before releasing serialization; ORT arena buffers
    /// and its three tensor objects are reused for every inference.
    pub fn infer(&self, features: &[f32; 512]) -> Result<([f32; 2048], [f32; 32]), String> {
        if !features.iter().all(|v| v.is_finite()) {
            return Err("Nonfinite gesture features".into());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Gesture model mutex poisoned")?;
        state.features.copy_from_slice(features);
        let input_names = [c"features".as_ptr()];
        let output_names = [c"coefficients".as_ptr(), c"gate_logits".as_ptr()];
        let inputs = [state.input];
        state.api.check(call!(
            state.api,
            RUN,
            unsafe extern "C" fn(
                Handle,
                Handle,
                *const *const c_char,
                *const Handle,
                usize,
                *const *const c_char,
                usize,
                *mut Handle,
            ) -> Status,
            state.session,
            ptr::null_mut(),
            input_names.as_ptr(),
            inputs.as_ptr(),
            1,
            output_names.as_ptr(),
            2,
            state.outputs.as_mut_ptr()
        ))?;
        if !state
            .coefficients
            .iter()
            .chain(&state.gates)
            .all(|v| v.is_finite())
        {
            return Err("Nonfinite gesture model output".into());
        }
        Ok((state.coefficients, state.gates))
    }
}
