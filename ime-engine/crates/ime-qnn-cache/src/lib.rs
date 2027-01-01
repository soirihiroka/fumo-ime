//! A QNN session owns its compiled-context lease until ORT releases the
//! session. Coordination spans compilation, while finished sessions retain
//! only a shared lock. Failure to obtain a cache entry never requires caching.
#[cfg(unix)]
mod bridge;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod lease;
#[cfg(unix)]
pub use bridge::api;

#[cfg(not(unix))]
pub fn api() -> *const std::ffi::c_void {
    std::ptr::null()
}

#[cfg(unix)]
type HashFile = unsafe extern "C" fn(*const std::ffi::c_char, *mut std::ffi::c_char, usize) -> i32;

#[cfg(all(test, unix))]
mod tests;
