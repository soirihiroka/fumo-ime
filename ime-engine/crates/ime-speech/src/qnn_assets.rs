//! Validated, explicitly selected QNN encoder representation. CPU/Auto never
//! read this bundle or initialize vendor libraries.
use crate::{ModelId, SpeechError, failed};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString, c_char},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../android/app/src/main/assets/speech-qnn/english-tiny-v1/manifest.json"
));

#[derive(Deserialize)]
struct Weight {
    file: String,
    sha256: String,
    bytes: u64,
}
#[derive(Deserialize)]
struct Bucket {
    bucket: u64,
    model: String,
    sha256: String,
    bytes: u64,
}
#[derive(Deserialize)]
struct Manifest {
    source_sha256: String,
    runtime: String,
    source_sdk_revision: String,
    validated_input_alignment: u32,
    weights: Weight,
    models: Vec<Bucket>,
}
#[repr(C)]
pub(super) struct NativeAsset {
    frames: u64,
    path: *const c_char,
    sha256: *const c_char,
}
#[repr(C)]
pub(super) struct NativeConfig {
    assets: *const NativeAsset,
    asset_count: usize,
    cache_root: *const c_char,
    bundle_key: *const c_char,
    device_key: *const c_char,
    profile_directory: *const c_char,
    hash_file: extern "C" fn(*const c_char, *mut c_char, usize) -> i32,
    weights_path: *const c_char,
    weights_sha256: *const c_char,
    cache_api: *const std::ffi::c_void,
}

pub(super) struct Config {
    _paths: Vec<CString>,
    _hashes: Vec<CString>,
    assets: Vec<NativeAsset>,
    cache: CString,
    bundle: CString,
    device: CString,
    profile: CString,
    weights_path: CString,
    weights_sha256: CString,
}
fn digest(path: &Path) -> Result<String, SpeechError> {
    let mut file = fs::File::open(path).map_err(failed)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let count = file.read(&mut buffer).map_err(failed)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
extern "C" fn hash_file(path: *const c_char, output: *mut c_char, capacity: usize) -> i32 {
    if path.is_null() || output.is_null() || capacity < 65 {
        return -1;
    }
    std::panic::catch_unwind(|| {
        let path = unsafe { CStr::from_ptr(path) }.to_str().map_err(failed)?;
        let hex = digest(Path::new(path))?;
        unsafe {
            std::ptr::copy_nonoverlapping(hex.as_ptr(), output.cast(), 64);
            *output.add(64) = 0;
        }
        Ok::<_, SpeechError>(())
    })
    .ok()
    .and_then(Result::ok)
    .map_or(-1, |()| 0)
}
fn cstring(path: &Path) -> Result<CString, SpeechError> {
    CString::new(path.to_string_lossy().as_bytes()).map_err(failed)
}
fn checked_asset(
    root: &Path,
    name: &str,
    size: u64,
    expected: &str,
) -> Result<PathBuf, SpeechError> {
    if Path::new(name).components().count() != 1 || name == "." || name == ".." {
        return Err(failed("Invalid QNN asset filename"));
    }
    let path = root.join(name);
    let metadata = fs::symlink_metadata(&path).map_err(failed)?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() != size
        || digest(&path)? != expected
    {
        return Err(failed("QNN encoder asset integrity mismatch"));
    }
    Ok(path)
}
impl Config {
    pub(super) fn load(original: &Path, id: ModelId, profile: &Path) -> Result<Self, SpeechError> {
        if id != ModelId::EnglishTiny {
            return Err(failed(
                "Experimental QNN encoder supports the original English Tiny model only",
            ));
        }
        let manifest: Manifest = serde_json::from_str(MANIFEST).map_err(failed)?;
        if manifest.runtime != "1.29.0"
            || manifest.source_sdk_revision != "d8d8fa29d05ca67441a7719e70099f9f48917a93"
            || manifest.validated_input_alignment != 4
            || manifest
                .models
                .iter()
                .map(|model| model.bucket)
                .collect::<Vec<_>>()
                != [64, 136, 256, 512]
        {
            return Err(failed("Unsupported QNN encoder representation"));
        }
        if digest(&original.join("encoder.ort"))? != manifest.source_sha256 {
            return Err(failed(
                "QNN representation does not match the installed original encoder",
            ));
        }
        let root = PathBuf::from(std::env::var("FUMO_QNN_ENCODER_ASSETS").map_err(failed)?);
        if !root.is_absolute()
            || fs::symlink_metadata(&root)
                .map_err(failed)?
                .file_type()
                .is_symlink()
            || fs::read(root.join("manifest.json")).map_err(failed)? != MANIFEST.as_bytes()
        {
            return Err(failed(
                "QNN encoder bundle is not the pinned application bundle",
            ));
        }
        let weights_path = checked_asset(
            &root,
            &manifest.weights.file,
            manifest.weights.bytes,
            &manifest.weights.sha256,
        )?;
        let mut paths = Vec::new();
        let mut hashes = Vec::new();
        for model in &manifest.models {
            paths.push(cstring(&checked_asset(
                &root,
                &model.model,
                model.bytes,
                &model.sha256,
            )?)?);
            hashes.push(CString::new(model.sha256.as_bytes()).map_err(failed)?);
        }
        let assets = manifest
            .models
            .iter()
            .enumerate()
            .map(|(i, model)| NativeAsset {
                frames: model.bucket,
                path: paths[i].as_ptr(),
                sha256: hashes[i].as_ptr(),
            })
            .collect();
        let cache = PathBuf::from(std::env::var("FUMO_QNN_CONTEXT_CACHE").map_err(failed)?);
        if !cache.is_absolute() {
            return Err(failed("QNN context cache must be absolute"));
        }
        fs::create_dir_all(&cache).map_err(failed)?;
        let cache = fs::canonicalize(cache).map_err(failed)?;
        let canonical_assets = fs::canonicalize(&root).map_err(failed)?;
        let canonical_original = fs::canonicalize(original).map_err(failed)?;
        if cache.starts_with(&canonical_assets)
            || canonical_assets.starts_with(&cache)
            || cache.starts_with(&canonical_original)
            || canonical_original.starts_with(&cache)
        {
            return Err(failed(
                "QNN context cache must be separate from model and immutable asset directories",
            ));
        }
        let device = std::env::var("FUMO_QNN_DEVICE_FINGERPRINT").map_err(failed)?;
        if device.is_empty() {
            return Err(failed("Missing QNN device cache identity"));
        }
        // Cache compiled math, not prose/build timestamps in the manifest.
        // Integrity still requires the full pinned manifest bytes above.
        let mut bundle_key = Sha256::new();
        bundle_key.update(manifest.source_sha256.as_bytes());
        bundle_key.update(manifest.source_sdk_revision.as_bytes());
        bundle_key.update(manifest.weights.sha256.as_bytes());
        for model in &manifest.models {
            bundle_key.update(model.bucket.to_le_bytes());
            bundle_key.update(model.sha256.as_bytes());
        }
        Ok(Self {
            _paths: paths,
            _hashes: hashes,
            assets,
            cache: cstring(&cache)?,
            bundle: CString::new(format!("{:x}", bundle_key.finalize())).map_err(failed)?,
            device: CString::new(format!(
                "{:x}",
                Sha256::digest(
                    format!("ORT1.29.0|QNN2.7.0|QAIRT2.51.0|HTPburst|{device}").as_bytes()
                )
            ))
            .map_err(failed)?,
            profile: cstring(profile)?,
            weights_path: cstring(&weights_path)?,
            weights_sha256: CString::new(manifest.weights.sha256.as_bytes()).map_err(failed)?,
        })
    }
    pub(super) fn native(&self) -> NativeConfig {
        NativeConfig {
            assets: self.assets.as_ptr(),
            asset_count: self.assets.len(),
            cache_root: self.cache.as_ptr(),
            bundle_key: self.bundle.as_ptr(),
            device_key: self.device.as_ptr(),
            profile_directory: self.profile.as_ptr(),
            hash_file,
            weights_path: self.weights_path.as_ptr(),
            weights_sha256: self.weights_sha256.as_ptr(),
            cache_api: ime_qnn_cache::api(),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pinned_encoder_bucket_contract() {
        let manifest: super::Manifest = serde_json::from_str(super::MANIFEST).unwrap();
        assert_eq!(
            manifest
                .models
                .iter()
                .map(|model| model.bucket)
                .collect::<Vec<_>>(),
            [64, 136, 256, 512]
        );
        assert_eq!(manifest.validated_input_alignment, 4);
        assert_eq!(
            manifest.source_sha256,
            "617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e"
        );
    }
}
