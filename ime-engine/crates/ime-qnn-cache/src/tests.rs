use super::lease::Lease;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, OsStr, c_char},
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::Path,
};

unsafe extern "C" fn hash(path: *const c_char, out: *mut c_char, capacity: usize) -> i32 {
    let path = Path::new(OsStr::from_bytes(
        unsafe { CStr::from_ptr(path) }.to_bytes(),
    ));
    let Ok(bytes) = fs::read(path) else {
        return -1;
    };
    let hex = format!("{:x}", Sha256::digest(bytes));
    if hex.len() >= capacity {
        return -1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(hex.as_ptr(), out.cast(), hex.len());
        *out.add(hex.len()) = 0;
    }
    0
}

fn acquire(root: &Path, key: &str) -> std::io::Result<Lease> {
    Lease::acquire(root, key, 64, 8, 256 * 1024 * 1024, hash)
}

fn payload(lease: &Lease) {
    for (name, bytes) in [
        ("model_ctx.onnx", &[b'm'; 32][..]),
        ("encoder-b64_QNN_hash.bin", b"opaque-context-binary"),
        ("encoder-weights.bin", b"unchanged-original-weights"),
    ] {
        fs::write(lease.directory().join(name), bytes).unwrap();
    }
}

#[test]
fn native_v1_inventory_round_trips_without_recompilation() {
    // Captured from the previous C++ writer with the same synthetic fixture.
    let key = format!("{:064}-{}", 1, "a".repeat(64));
    let manifest = format!(
        "FUMO_QNN_CONTEXT_MANIFEST_V1\n{key}\n64\n\
22\tc6fd030faa284143f2467b491dff02c3b20498b0143399ac378a4fda8dd1f8ba\tcompatibility.txt\n\
21\t9a1f02e984c240e131d54e9d91ef15249f547b7fdb1a754d37a978b571dd9c65\tencoder-b64_QNN_hash.bin\n\
26\t3f655145311a5b28888d9526e8085221e4d2b19304d1e6f07f900507f90378ca\tencoder-weights.bin\n\
32\t0c0524a72a27631c8da35155361d40ccaa627803afa39b78a0bcf666d25456c8\tmodel_ctx.onnx\n\
26\t34518282b8bbf8d716d7e67f794178569e3f41c19947956b9528a07b139663c4\towner.v1\n"
    );
    let root = tempfile::tempdir().unwrap();
    let mut writer = acquire(root.path(), &key).unwrap();
    payload(&writer);
    let metadata = b"new-compatible-version";
    writer.publish(metadata).unwrap();
    assert_eq!(
        fs::read_to_string(writer.directory().join("manifest.v1")).unwrap(),
        manifest
    );
    writer.finish();
    let mut reader = acquire(root.path(), &key).unwrap();
    assert_eq!(reader.compatibility.as_deref(), Some(metadata.as_slice()));
    assert!(!reader.writable());
    assert!(reader.invalidate().is_err());
    drop(writer);
    reader.invalidate().unwrap();
    payload(&reader);
    reader.publish(b"a\0b\nc").unwrap();
    drop(reader);
    assert_eq!(
        acquire(root.path(), &key).unwrap().compatibility.as_deref(),
        Some(b"a\0b\nc".as_slice())
    );
}

#[test]
fn abandoned_or_corrupt_entries_do_not_overwrite_unknown_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    let key = "b".repeat(64);
    let mut writer = acquire(&root, &key).unwrap();
    payload(&writer);
    writer.publish(b"ok").unwrap();
    let model = writer.directory().join("model_ctx.onnx");
    writer.finish();
    fs::write(&model, [b'x'; 32]).unwrap();
    assert!(acquire(&root, &key).is_err());
    assert!(model.exists());
    drop(writer);
    let writer = acquire(&root, &key).unwrap();
    assert!(writer.writable());
    assert!(!model.exists());
    let extra = writer.directory().join("notes");
    fs::write(&extra, "unrelated").unwrap();
    drop(writer);
    let _again = acquire(&root, &key).unwrap();
    assert_eq!(fs::read_to_string(extra).unwrap(), "unrelated");
}

#[test]
fn cache_rejects_symlinks_and_noncanonical_paths() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    let key = "a".repeat(64);
    symlink(temp.path(), &root).unwrap();
    assert!(acquire(&root.join("cache"), &key).is_err());
    assert!(!temp.path().join("cache").exists());
    assert!(acquire(&temp.path().join("../cache"), &key).is_err());
    assert!(acquire(temp.path(), "../escape").is_err());
}
