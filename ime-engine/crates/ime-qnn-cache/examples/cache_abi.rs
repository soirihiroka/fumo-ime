// Test-only static library entry point. Android passes this table in NativeConfig.
#[unsafe(no_mangle)]
pub extern "C" fn fumo_test_cache_api() -> *const std::ffi::c_void {
    ime_qnn_cache::api()
}
