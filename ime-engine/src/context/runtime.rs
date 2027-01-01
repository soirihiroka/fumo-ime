//! Small owning adapter for the bundled rwkv.cpp C ABI (rwkv.h).
use libloading::Library;
use std::ffi::{CString, c_char, c_void};
use std::path::Path;
use std::ptr::{self, NonNull};

type Eval = unsafe extern "C" fn(*mut c_void, u32, *const f32, *mut f32, *mut f32) -> bool;
type Length = unsafe extern "C" fn(*const c_void) -> usize;

pub(super) struct Model {
    context: NonNull<c_void>,
    eval: Eval,
    free: unsafe extern "C" fn(*mut c_void),
    state: Vec<f32>,
    next: Vec<f32>,
    logits: Vec<f32>,
    _library: Library,
}

// rwkv.h permits moving a context between threads. Evaluation requires &mut self.
unsafe impl Send for Model {}

impl Drop for Model {
    fn drop(&mut self) {
        // The library and buffers outlive the unique native context.
        unsafe { (self.free)(self.context.as_ptr()) }
    }
}

impl Model {
    pub(super) fn open(weights: &Path) -> Result<Self, &'static str> {
        let path = CString::new(weights.as_os_str().as_encoded_bytes())
            .map_err(|_| "Invalid weights path")?;
        // Resolve all symbols before acquiring a context. Keep the library
        // loaded until Drop has freed the last handle using these functions.
        unsafe {
            let library = Library::new("librwkv.so").map_err(|_| "Missing RWKV runtime")?;
            let init = library.get::<unsafe extern "C" fn(*const c_char, u32, u32) -> *mut c_void>(
                b"rwkv_init_from_file\0",
            );
            let init = init.map_err(|_| "Missing model loader")?;
            let state_len = library
                .get::<Length>(b"rwkv_get_state_len\0")
                .map_err(|_| "Missing state size")?;
            let logits_len = library
                .get::<Length>(b"rwkv_get_logits_len\0")
                .map_err(|_| "Missing vocabulary size")?;
            let eval = *library
                .get::<Eval>(b"rwkv_eval\0")
                .map_err(|_| "Missing model evaluation")?;
            let free = *library
                .get::<unsafe extern "C" fn(*mut c_void)>(b"rwkv_free\0")
                .map_err(|_| "Missing model cleanup")?;
            let context =
                NonNull::new(init(path.as_ptr(), 2, 0)).ok_or("Could not open RWKV model")?;
            let state = state_len(context.as_ptr());
            let logits = logits_len(context.as_ptr());
            let mut model = Self {
                context,
                eval,
                free,
                state: Vec::new(),
                next: Vec::new(),
                logits: Vec::new(),
                _library: library,
            };
            if state == 0 || logits != 65536 {
                return Err("Incompatible RWKV model dimensions");
            }
            model.state.resize(state, 0.);
            model.next.resize(state, 0.);
            model.logits.resize(logits, 0.);
            Ok(model)
        }
    }

    pub(super) fn step(&mut self, token: u32, first: bool, last: bool) -> bool {
        // NULL state starts a fresh sequence. Only the final token needs logits.
        let input = if first {
            ptr::null()
        } else {
            self.state.as_ptr()
        };
        let output = if last {
            self.logits.as_mut_ptr()
        } else {
            ptr::null_mut()
        };
        // Sizes come from this context, input and output never alias, and
        // the tokenizer validates IDs against the same vocabulary size.
        let ok = unsafe {
            (self.eval)(
                self.context.as_ptr(),
                token,
                input,
                self.next.as_mut_ptr(),
                output,
            )
        };
        if ok {
            std::mem::swap(&mut self.state, &mut self.next);
        }
        ok
    }

    pub(super) fn logits(&self) -> &[f32] {
        &self.logits
    }
}
