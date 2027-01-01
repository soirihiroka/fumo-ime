//! Ownership, integrity and durable publication of compiled QNN contexts.
//! Never recurse into a directory or remove a name outside a validated inventory.
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::CString,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
};

use super::HashFile;
type Result<T> = io::Result<T>;
const OWNER: &[u8] = b"FUMO_QNN_CONTEXT_CACHE_V1\n";
const MANIFEST: &str = "FUMO_QNN_CONTEXT_MANIFEST_V1";
const MAX_FILES: usize = 64;
pub(super) const MAX_METADATA: usize = 1024 * 1024;
pub(super) const BUCKETS: [&str; 4] = ["64", "136", "256", "512"];

pub(super) fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub(super) fn identity(key: &str) -> bool {
    digest(key)
        || key
            .split_once('-')
            .is_some_and(|(a, b)| digest(a) && digest(b))
}
pub(super) fn entry_name(name: &str) -> bool {
    name.rsplit_once("-b")
        .is_some_and(|(prefix, bucket)| identity(prefix) && BUCKETS.contains(&bucket))
}
fn managed(name: &str) -> bool {
    if matches!(
        name,
        "owner.v1" | "manifest.v1" | "compatibility.txt" | ".manifest.tmp" | "encoder-weights.bin"
    ) {
        return true;
    }
    if name.len() > 200
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return false;
    }
    ((name.starts_with("model_ctx") || name.starts_with("context"))
        && (name.ends_with(".onnx") || name.ends_with(".bin")))
        || (name.ends_with(".bin")
            && BUCKETS
                .iter()
                .any(|b| name.starts_with(&format!("encoder-b{b}_QNN_"))))
}

pub(super) fn open(path: &Path, options: &mut OpenOptions) -> Result<File> {
    let file = options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    require(file.metadata()?.is_file())?;
    Ok(file)
}
pub(super) fn sync_dir(dir: &Path) -> Result<()> {
    File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dir)?
        .sync_all()
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let file = open(path, File::options().read(true))?;
    let size = file.metadata()?.len();
    require(size <= MAX_METADATA as u64)?;
    let mut bytes = vec![0; size as usize];
    (&file).read_exact(&mut bytes)?;
    Ok(bytes)
}
pub(super) fn write(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = open(path, File::options().write(true).create_new(true))?;
    file.write_all(data)?;
    file.sync_all()
}
pub(super) fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub(super) fn root_dir(path: &Path) -> Result<()> {
    require(path.is_absolute() && path.parent().is_some())?;
    let mut current = PathBuf::new();
    for part in path.components() {
        match part {
            Component::RootDir => current.push(part),
            Component::Normal(name) => {
                current.push(name);
                if !exists(&current)?
                    && let Err(e) = DirBuilder::new().mode(0o700).create(&current)
                    && e.kind() != io::ErrorKind::AlreadyExists
                {
                    return Err(e);
                }
                require(current.symlink_metadata()?.is_dir())?;
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    require(current.as_os_str() == path.as_os_str())
}
pub(super) fn claim(root: &Path) -> Result<()> {
    let marker = root.join("owner.v1");
    if !exists(&marker)? {
        for entry in root.read_dir()? {
            require(entry?.file_name() == ".coordination.lock")?;
        }
        write(&marker, OWNER)?;
        sync_dir(root)?;
    }
    require(read(&marker)? == OWNER)
}
pub(super) fn stage(dir: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(dir)?;
    let marker = dir.join("owner.v1");
    if let Err(e) = write(&marker, OWNER) {
        if marker.symlink_metadata().is_ok_and(|m| m.is_file()) {
            let _ = fs::remove_file(marker);
        }
        let _ = fs::remove_dir(dir);
        return Err(e);
    }
    Ok(())
}

fn declared_names(text: &str) -> Result<BTreeSet<&str>> {
    let mut lines = text.split_terminator('\n');
    require(
        lines.next() == Some(MANIFEST)
            && lines.next().is_some_and(identity)
            && lines.next().is_some_and(|b| BUCKETS.contains(&b)),
    )?;
    let mut names = BTreeSet::from(["manifest.v1"]);
    for line in lines {
        let mut fields = line.splitn(3, '\t');
        let size = fields.next().unwrap_or_default();
        let hash = fields.next().unwrap_or_default();
        let name = fields.next().unwrap_or_default();
        require(
            !size.is_empty()
                && size.bytes().all(|b| b.is_ascii_digit())
                && digest(hash)
                && managed(name)
                && name != ".manifest.tmp"
                && names.insert(name)
                && names.len() <= MAX_FILES,
        )?;
    }
    require(names.contains("owner.v1") && names.contains("compatibility.txt"))?;
    Ok(names)
}

fn contents(dir: &Path) -> Result<BTreeMap<String, u64>> {
    require(dir.symlink_metadata()?.is_dir() && read(&dir.join("owner.v1"))? == OWNER)?;
    let mut files = BTreeMap::new();
    for entry in dir.read_dir()? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let metadata = entry.metadata()?;
        require(metadata.is_file() && managed(&name) && files.len() < MAX_FILES)?;
        files.insert(name, metadata.len());
    }
    if files.contains_key("manifest.v1") {
        let raw = read(&dir.join("manifest.v1"))?;
        let text = str::from_utf8(&raw).map_err(|_| io::ErrorKind::InvalidData)?;
        require(
            declared_names(text)?
                .into_iter()
                .eq(files.keys().map(String::as_str)),
        )?;
    } else {
        require(
            dir.file_name()
                .is_some_and(|s| s.as_bytes().starts_with(b".stage-")),
        )?;
    }
    Ok(files)
}

pub(super) fn size(dir: &Path) -> Result<u64> {
    contents(dir)?.into_values().try_fold(0u64, |sum, n| {
        sum.checked_add(n)
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    })
}
pub(super) fn remove_owned(dir: &Path) -> Result<()> {
    let files = contents(dir)?;
    for name in files.keys().filter(|s| s.as_str() != "owner.v1") {
        fs::remove_file(dir.join(name))?;
    }
    fs::remove_file(dir.join("owner.v1"))?;
    fs::remove_dir(dir)
}

pub(super) fn manifest(dir: &Path, key: &str, bucket: u64, hash: HashFile) -> Result<String> {
    let files = contents(dir)?;
    require(
        files.get("model_ctx.onnx").is_some_and(|&size| size > 0)
            && files.contains_key("compatibility.txt"),
    )?;
    let mut text = format!("{MANIFEST}\n{key}\n{bucket}\n");
    for (name, size) in files {
        if matches!(name.as_str(), "manifest.v1" | ".manifest.tmp") {
            continue;
        }
        let path = dir.join(&name);
        let file = open(&path, File::options().read(true))?;
        let before = file.metadata()?;
        file.sync_all()?;
        let cpath = CString::new(path.as_os_str().as_bytes())?;
        let mut hex = [0u8; 65];
        // The caller supplies a synchronous, process-lifetime SHA-256 function.
        require(unsafe { hash(cpath.as_ptr(), hex.as_mut_ptr().cast(), hex.len()) } == 0)?;
        let sha = str::from_utf8(&hex[..64]).map_err(|_| io::ErrorKind::InvalidData)?;
        let after = file.metadata()?;
        require(
            hex[64] == 0
                && digest(sha)
                && size == before.len()
                && size == after.len()
                && before.modified()? == after.modified()?,
        )?;
        text.push_str(&format!("{size}\t{sha}\t{name}\n"));
    }
    Ok(text)
}

pub(super) fn validate(dir: &Path, key: &str, bucket: u64, hash: HashFile) -> Result<Vec<u8>> {
    let expected = manifest(dir, key, bucket, hash)?;
    require(read(&dir.join("manifest.v1"))? == expected.as_bytes())?;
    let metadata = read(&dir.join("compatibility.txt"))?;
    require(!metadata.is_empty())?;
    Ok(metadata)
}
