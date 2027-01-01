//! Immutable language data. Android maps only installed catalog-pinned objects;
//! desktop tests/generators retain the exact original compile-time byte slices.
use ime_core::{Language, Locale};
use serde::Deserialize;
use std::sync::OnceLock;

pub const EXTERNAL_DATA: bool = cfg!(any(target_os = "android", feature = "external-data"));

#[derive(Deserialize)]
struct Catalog {
    schema_version: u32,
    packs: Vec<Pack>,
}
#[derive(Deserialize)]
#[cfg_attr(
    not(any(target_os = "android", feature = "external-data", test)),
    allow(dead_code)
)]
struct Pack {
    id: String,
    revision: String,
    files: Vec<Asset>,
}
#[derive(Deserialize)]
#[cfg_attr(
    not(any(target_os = "android", feature = "external-data", test)),
    allow(dead_code)
)]
struct Asset {
    path: String,
    sha256: String,
    bytes: u64,
}
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../../../data/language-packs/catalog.json"))
                .expect("generated language catalog");
        assert_eq!(catalog.schema_version, 1);
        catalog
    })
}

pub fn pack_id_for(language: Language, locale: &Locale) -> &'static str {
    match language {
        Language::Japanese => "ja",
        Language::Chinese => "zh",
        Language::Korean => "ko",
        Language::Latin => match locale.id.language.as_str() {
            "pt" if locale
                .id
                .region
                .is_some_and(|region| region.as_str() == "PT") =>
            {
                "pt-PT"
            }
            "no" => "nb",
            code => catalog()
                .packs
                .iter()
                .find(|pack| pack.id == code && !matches!(code, "ja" | "zh" | "ko"))
                .map_or("en", |pack| pack.id.as_str()),
        },
    }
}
pub fn language_ready(locale: &Locale) -> bool {
    let language = match locale.id.language.as_str() {
        "ja" => Language::Japanese,
        "zh" => Language::Chinese,
        "ko" => Language::Korean,
        _ => Language::Latin,
    };
    language_ready_for(language, locale)
}
pub fn language_ready_for(language: Language, locale: &Locale) -> bool {
    #[cfg(not(any(target_os = "android", feature = "external-data")))]
    {
        let _ = (language, locale);
        true
    }
    #[cfg(any(target_os = "android", feature = "external-data"))]
    {
        let Some(root) = std::env::var_os("FUMO_LANGUAGE_DATA") else {
            return false;
        };
        let id = pack_id_for(language, locale);
        catalog()
            .packs
            .iter()
            .find(|pack| pack.id == id)
            .is_some_and(|pack| provider::ready(std::path::Path::new(&root), pack))
    }
}

/// Missing objects never poison a OnceLock/cache or panic: the caller's Start
/// availability gate keeps packed decoders out of this path until installation.
#[cfg(any(target_os = "android", feature = "external-data"))]
pub fn bytes(path: &str) -> &'static [u8] {
    let Some(root) = std::env::var_os("FUMO_LANGUAGE_DATA") else {
        return &[];
    };
    let Some(asset) = catalog()
        .packs
        .iter()
        .flat_map(|pack| &pack.files)
        .find(|asset| asset.path == path)
    else {
        return &[];
    };
    provider::mapped(std::path::Path::new(&root), asset).unwrap_or(&[])
}

#[macro_export]
#[cfg(any(target_os = "android", feature = "external-data"))]
macro_rules! bytes {
    ($path:literal) => {
        $crate::bytes($path)
    };
}
#[macro_export]
#[cfg(not(any(target_os = "android", feature = "external-data")))]
macro_rules! bytes {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/", $path)).as_slice()
    };
}

#[cfg(any(target_os = "android", feature = "external-data", test))]
mod provider {
    use super::{Asset, Pack};
    use memmap2::MmapOptions;
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        fs::{self, File, OpenOptions},
        io::{self, Read},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::{Path, PathBuf},
        sync::{Mutex, OnceLock},
    };
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Identity {
        dev: u64,
        ino: u64,
        size: u64,
        modified: i64,
        nanos: i64,
    }
    struct State {
        verified: HashMap<PathBuf, Identity>,
        mapped: HashMap<PathBuf, &'static [u8]>,
    }
    fn state() -> &'static Mutex<State> {
        static STATE: OnceLock<Mutex<State>> = OnceLock::new();
        STATE.get_or_init(|| {
            Mutex::new(State {
                verified: HashMap::new(),
                mapped: HashMap::new(),
            })
        })
    }
    fn file(root: &Path, asset: &Asset) -> io::Result<(File, PathBuf, Identity)> {
        if asset.sha256.len() != 64
            || !asset
                .sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            || asset.bytes == 0
            || !root.is_absolute()
            || fs::symlink_metadata(root)?.file_type().is_symlink()
            || fs::symlink_metadata(root.join("objects"))?
                .file_type()
                .is_symlink()
        {
            return Err(io::Error::other("Invalid language object location"));
        }
        let path = root.join("objects").join(&asset.sha256);
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        let info = file.metadata()?;
        if !info.is_file() || info.len() != asset.bytes || info.mode() & 0o222 != 0 {
            return Err(io::Error::other(
                "Language objects must be immutable, exact-size regular files",
            ));
        }
        let identity = Identity {
            dev: info.dev(),
            ino: info.ino(),
            size: info.len(),
            modified: info.mtime(),
            nanos: info.mtime_nsec(),
        };
        Ok((file, path, identity))
    }
    fn verified(
        file: &mut File,
        path: &Path,
        identity: Identity,
        asset: &Asset,
        state: &mut State,
    ) -> io::Result<()> {
        if state.verified.get(path) == Some(&identity) {
            return Ok(());
        }
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        if format!("{:x}", hash.finalize()) != asset.sha256 {
            return Err(io::Error::other("Language object SHA-256 mismatch"));
        }
        state.verified.insert(path.to_owned(), identity);
        Ok(())
    }
    pub(super) fn ready(root: &Path, pack: &Pack) -> bool {
        if fs::read(root.join("packs").join(format!("{}.ready", pack.id)))
            .ok()
            .as_deref()
            != Some(format!("{}\n", pack.revision).as_bytes())
        {
            return false;
        }
        let Ok(mut state) = state().lock() else {
            return false;
        };
        pack.files.iter().all(|asset| {
            file(root, asset)
                .and_then(|(mut file, path, identity)| {
                    verified(&mut file, &path, identity, asset, &mut state)
                })
                .is_ok()
        })
    }
    pub(super) fn mapped(root: &Path, asset: &Asset) -> Option<&'static [u8]> {
        let mut state = state().lock().ok()?;
        let (mut file, path, identity) = file(root, asset).ok()?;
        if let Some(bytes) = state.mapped.get(&path) {
            return Some(*bytes);
        }
        verified(&mut file, &path, identity, asset, &mut state).ok()?;
        // Downloaders publish read-only objects by atomic rename, never mutate
        // them. Retain each mapping for process lifetime because existing packed
        // codecs expose borrowed &'static strings/FST data. No heap corpus copy.
        let mapping = unsafe { MmapOptions::new().map(&file) }.ok()?;
        let bytes: &'static [u8] = Box::leak(Box::new(mapping));
        state.mapped.insert(path, bytes);
        Some(bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::fs::{PermissionsExt, symlink};
        #[test]
        fn catalog_paths_are_unique_and_relative() {
            let mut paths = std::collections::HashSet::new();
            for asset in crate::catalog().packs.iter().flat_map(|pack| &pack.files) {
                let path = Path::new(&asset.path);
                assert!(
                    !asset.path.is_empty()
                        && path
                            .components()
                            .all(|c| matches!(c, std::path::Component::Normal(_)))
                );
                assert!(paths.insert(path), "ambiguous language asset {path:?}");
            }
        }

        #[test]
        fn missing_partial_corrupt_and_atomic_install_do_not_poison_readiness() {
            let root = tempfile::tempdir().unwrap();
            let root = root.path();
            fs::create_dir(root.join("objects")).unwrap();
            fs::create_dir(root.join("packs")).unwrap();
            let original = b"exact original language bytes";
            let asset = Asset {
                path: "test/lexicon.bin".into(),
                sha256: format!("{:x}", Sha256::digest(original)),
                bytes: original.len() as u64,
            };
            let pack = Pack {
                id: "en".into(),
                revision: "revision".into(),
                files: vec![asset],
            };
            assert!(!ready(root, &pack));
            assert!(mapped(root, &pack.files[0]).is_none());
            fs::write(root.join("packs/en.ready"), "wrong\n").unwrap();
            assert!(!ready(root, &pack));
            fs::write(root.join("packs/en.ready"), "revision\n").unwrap();
            let object = root.join("objects").join(&pack.files[0].sha256);
            fs::write(&object, original).unwrap();
            assert!(!ready(root, &pack)); // Writable objects rejected.
            fs::set_permissions(&object, fs::Permissions::from_mode(0o400)).unwrap();
            assert!(ready(root, &pack));
            assert_eq!(mapped(root, &pack.files[0]), Some(original.as_slice()));
            let replacement = root.join("objects/.partial");
            fs::write(&replacement, vec![b'x'; original.len()]).unwrap();
            fs::set_permissions(&replacement, fs::Permissions::from_mode(0o400)).unwrap();
            fs::rename(&replacement, &object).unwrap();
            assert!(!ready(root, &pack)); // New inode is SHA-checked again.
            fs::write(&replacement, original).unwrap();
            fs::set_permissions(&replacement, fs::Permissions::from_mode(0o400)).unwrap();
            fs::rename(&replacement, &object).unwrap();
            assert!(ready(root, &pack));
            assert_eq!(mapped(root, &pack.files[0]), Some(original.as_slice()));
            // Prior borrowed mapping survives atomic replacement unchanged.
            fs::remove_file(&object).unwrap();
            symlink(root.join("packs/en.ready"), &object).unwrap();
            assert!(!ready(root, &pack));
        }
    }
}
