//! Small C boundary. Callers supply valid UTF-8 and serialize access to a handle.
use crate::{ImeEngine, Request};
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

#[unsafe(no_mangle)]
pub extern "C" fn fumo_ime_abi_version() -> u32 {
    2
}

/// Owned MessagePack response. Release exactly once with `fumo_ime_bytes_free`.
#[repr(C)]
pub struct FumoBytes {
    pub data: *mut u8,
    pub len: usize,
}

/// # Safety
/// `storage` is null (in-memory) or a NUL-terminated UTF-8 path.
/// `error` is writable; returned errors must be released with `fumo_ime_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fumo_ime_create(
    storage: *const c_char,
    error: *mut *mut c_char,
) -> *mut ImeEngine {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path = if storage.is_null() {
            None
        } else {
            Some(PathBuf::from(unsafe { utf8(storage) }))
        };
        ImeEngine::new(path).map_err(|error| error.to_string())
    }))
    .unwrap_or_else(|_| Err("engine initialization panicked".into()));
    unsafe {
        *error = std::ptr::null_mut();
    }
    match result {
        Ok(engine) => Box::into_raw(Box::new(engine)),
        Err(message) => {
            unsafe {
                *error = CString::new(message).unwrap().into_raw();
            }
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// Handle comes from `fumo_ime_create`; request points to `len` readable bytes.
/// Request/result use MessagePack with UTF-8 strings, not NUL-terminated text.
/// The returned bytes belong to the caller until `fumo_ime_bytes_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fumo_ime_request(
    engine: *mut ImeEngine,
    request: *const u8,
    len: usize,
) -> FumoBytes {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let bytes = unsafe { std::slice::from_raw_parts(request, len) };
        let request: Request = rmp_serde::from_slice(bytes).map_err(|error| error.to_string())?;
        unsafe { &mut *engine }
            .request(request)
            .map_err(|error| error.to_string())
    }))
    .unwrap_or_else(|_| Err("engine request panicked".into()));
    let bytes = rmp_serde::to_vec_named(&result)
        .expect("serializable engine response")
        .into_boxed_slice();
    let len = bytes.len();
    FumoBytes {
        data: Box::into_raw(bytes).cast::<u8>(),
        len,
    }
}

/// # Safety
/// `bytes` must be the unchanged value returned by request, freed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fumo_ime_bytes_free(bytes: FumoBytes) {
    if !bytes.data.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes.data, bytes.len)) });
    }
}

/// # Safety
/// `engine` must be a live handle returned by create; use it exactly once here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fumo_ime_destroy(engine: *mut ImeEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// # Safety
/// `string` must be a string returned by this API, freed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fumo_ime_string_free(string: *mut c_char) {
    if !string.is_null() {
        drop(unsafe { CString::from_raw(string) });
    }
}

unsafe fn utf8<'a>(value: *const c_char) -> &'a str {
    // UTF-8 is the C API precondition; platform conversion belongs to the caller.
    unsafe { std::str::from_utf8_unchecked(CStr::from_ptr(value).to_bytes()) }
}
