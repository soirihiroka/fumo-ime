//! Internal callback table passed with the existing native encoder config.
//! C++ owns each returned handle exactly once. Calls are serialized by its
//! owning session. Views are borrowed until the next mutating call.
use crate::{HashFile, files::MAX_METADATA, lease::Lease};
use std::{
    ffi::{CStr, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr, slice,
};

#[repr(C)]
struct View {
    data: *const u8,
    len: usize,
}
impl From<&[u8]> for View {
    fn from(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
}

#[repr(C)]
struct Api {
    acquire: unsafe extern "C" fn(
        *const c_char,
        *const c_char,
        u64,
        usize,
        u64,
        Option<HashFile>,
    ) -> *mut Lease,
    directory: unsafe extern "C" fn(*const Lease) -> View,
    compatibility: unsafe extern "C" fn(*const Lease) -> View,
    writable: unsafe extern "C" fn(*const Lease) -> bool,
    invalidate: unsafe extern "C" fn(*mut Lease) -> bool,
    publish: unsafe extern "C" fn(*mut Lease, *const u8, usize) -> bool,
    finish: unsafe extern "C" fn(*mut Lease),
    release: unsafe extern "C" fn(*mut Lease),
}

unsafe extern "C" fn acquire(
    root: *const c_char,
    key: *const c_char,
    bucket: u64,
    entries: usize,
    bytes: u64,
    hash: Option<HashFile>,
) -> *mut Lease {
    if root.is_null() || key.is_null() {
        return ptr::null_mut();
    }
    catch_unwind(|| {
        // The encoder owns both NUL-terminated strings for the call.
        let path = Path::new(OsStr::from_bytes(
            unsafe { CStr::from_ptr(root) }.to_bytes(),
        ));
        let key = unsafe { CStr::from_ptr(key) }.to_str().ok()?;
        let lease = Lease::acquire(path, key, bucket, entries, bytes, hash?).ok()?;
        Some(Box::into_raw(Box::new(lease)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}
unsafe extern "C" fn directory(lease: *const Lease) -> View {
    unsafe { &*lease }.directory().as_os_str().as_bytes().into()
}
unsafe extern "C" fn compatibility(lease: *const Lease) -> View {
    unsafe { &*lease }
        .compatibility
        .as_deref()
        .unwrap_or_default()
        .into()
}
unsafe extern "C" fn writable(lease: *const Lease) -> bool {
    unsafe { &*lease }.writable()
}
unsafe extern "C" fn invalidate(lease: *mut Lease) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { &mut *lease }.invalidate().is_ok()
    }))
    .unwrap_or(false)
}
unsafe extern "C" fn publish(lease: *mut Lease, data: *const u8, len: usize) -> bool {
    if data.is_null() || len == 0 || len > MAX_METADATA {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| {
        // Compatibility is opaque binary and may contain embedded NULs.
        unsafe { &mut *lease }
            .publish(unsafe { slice::from_raw_parts(data, len) })
            .is_ok()
    }))
    .unwrap_or(false)
}
unsafe extern "C" fn finish(lease: *mut Lease) {
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { &mut *lease }.finish()));
}
unsafe extern "C" fn release(lease: *mut Lease) {
    if !lease.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(lease) })));
    }
}
static API: Api = Api {
    acquire,
    directory,
    compatibility,
    writable,
    invalidate,
    publish,
    finish,
    release,
};
pub fn api() -> *const c_void {
    (&raw const API).cast()
}
