use crate::{
    HashFile,
    files::{self, require},
};
use std::{
    fs::{self, File},
    io::{self, Result},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

static SERIAL: AtomicU64 = AtomicU64::new(0);

fn lock_file(path: &Path) -> Result<File> {
    files::open(path, File::options().read(true).write(true).create(true))
}
fn lock(file: &File, op: i32) -> Result<()> {
    loop {
        // Keep flock's lock conversion semantics across Rust and native clients.
        if unsafe { libc::flock(file.as_raw_fd(), op) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) struct Lease {
    root: PathBuf,
    target: PathBuf,
    name: String,
    stage: Option<PathBuf>,
    key: String,
    bucket: u64,
    max_entries: usize,
    max_bytes: u64,
    hash: HashFile,
    coordination: Option<File>,
    entry: File,
    exclusive: bool,
    pub compatibility: Option<Vec<u8>>,
}

impl Lease {
    pub fn acquire(
        root: &Path,
        key: &str,
        bucket: u64,
        max_entries: usize,
        max_bytes: u64,
        hash: HashFile,
    ) -> Result<Self> {
        require(
            files::identity(key)
                && files::BUCKETS.contains(&bucket.to_string().as_str())
                && max_entries > 0
                && max_bytes > 0,
        )?;
        files::root_dir(root)?;
        let name = format!("{key}-b{bucket}");
        let target = root.join(&name);
        let coordination = lock_file(&root.join(".coordination.lock"))?;
        lock(&coordination, libc::LOCK_EX)?;
        files::claim(root)?;
        let entry = lock_file(&root.join(format!(".lease-{name}")))?;
        let exclusive = lock(&entry, libc::LOCK_EX | libc::LOCK_NB).is_ok();
        if !exclusive {
            lock(&entry, libc::LOCK_SH | libc::LOCK_NB)?;
        }
        let mut lease = Self {
            root: root.to_owned(),
            key: key.to_owned(),
            bucket,
            target,
            name,
            stage: None,
            hash,
            max_entries,
            max_bytes,
            coordination: Some(coordination),
            entry,
            exclusive,
            compatibility: None,
        };
        lease.compatibility = files::validate(&lease.target, key, bucket, hash).ok();
        if lease.compatibility.is_some() {
            if let Ok(file) = files::open(
                &lease.target.join("manifest.v1"),
                File::options().read(true),
            ) {
                let _ = file.set_modified(SystemTime::now());
            }
        } else {
            lease.invalidate()?;
        }
        Ok(lease)
    }

    pub fn directory(&self) -> &Path {
        self.stage.as_deref().unwrap_or(&self.target)
    }

    pub fn writable(&self) -> bool {
        self.exclusive && self.stage.is_some() && self.coordination.is_some()
    }

    pub fn invalidate(&mut self) -> Result<()> {
        require(self.coordination.is_some())?;
        if !self.exclusive {
            if let Err(error) = lock(&self.entry, libc::LOCK_EX | libc::LOCK_NB) {
                // A failed flock conversion may drop the original shared lock.
                // The coordinator still excludes new writers until we restore it.
                lock(&self.entry, libc::LOCK_SH)?;
                return Err(error);
            }
            self.exclusive = true;
        }
        if self.stage.is_some() {
            return Ok(());
        }
        if files::exists(&self.target)? {
            files::remove_owned(&self.target)?;
        }
        self.compatibility = None;
        self.trim(0)?;
        let path = self.root.join(format!(
            ".stage-{}-{}-{}",
            self.name,
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        files::stage(&path)?;
        self.stage = Some(path);
        Ok(())
    }

    pub fn publish(&mut self, metadata: &[u8]) -> Result<()> {
        require(self.writable() && !metadata.is_empty() && metadata.len() <= files::MAX_METADATA)?;
        let dir = self.directory();
        files::write(&dir.join("compatibility.txt"), metadata)?;
        let manifest = files::manifest(dir, &self.key, self.bucket, self.hash)?;
        let temp = dir.join(".manifest.tmp");
        files::write(&temp, manifest.as_bytes())?;
        fs::rename(temp, dir.join("manifest.v1"))?;
        files::sync_dir(dir)?;
        self.trim(files::size(dir)?)?;
        require(!files::exists(&self.target)?)?;
        fs::rename(dir, &self.target)?;
        self.stage = None;
        files::sync_dir(&self.root)?;
        self.compatibility = Some(metadata.to_vec());
        Ok(())
    }

    fn reclaim(&self, dir: &Path, suffix: &str) -> Result<()> {
        let mut parts = suffix.rsplitn(3, '-');
        let (Some(serial), Some(pid), Some(target)) = (parts.next(), parts.next(), parts.next())
        else {
            return Ok(());
        };
        if serial.parse::<u64>().is_err()
            || pid.parse::<u32>().is_err()
            || !files::entry_name(target)
            || files::size(dir).is_err()
        {
            return Ok(());
        }
        if target == self.name && self.exclusive {
            return files::remove_owned(dir);
        }
        let path = self.root.join(format!(".lease-{target}"));
        let lease = lock_file(&path)?;
        if lock(&lease, libc::LOCK_EX | libc::LOCK_NB).is_ok() {
            files::remove_owned(dir)?;
            if !files::exists(&self.root.join(target))? {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn trim(&self, reserved: u64) -> Result<()> {
        require(reserved <= self.max_bytes)?;
        let mut total = reserved;
        let mut entries = Vec::new();
        for entry in self.root.read_dir()? {
            let entry = entry?;
            let path = entry.path();
            if path == self.directory() || path == self.target {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if let Some(suffix) = name.strip_prefix(".stage-") {
                self.reclaim(&path, suffix)?;
            } else if files::entry_name(&name)
                && let Ok(bytes) = files::size(&path)
            {
                total = total.checked_add(bytes).ok_or(io::ErrorKind::InvalidData)?;
                let modified = path.join("manifest.v1").symlink_metadata()?.modified()?;
                entries.push((modified, name, bytes));
            }
        }
        entries.sort_unstable();
        let mut count = entries.len() + 1;
        for (_, name, bytes) in entries {
            if count <= self.max_entries && total <= self.max_bytes {
                break;
            }
            let path = self.root.join(format!(".lease-{name}"));
            let lease = lock_file(&path)?;
            if lock(&lease, libc::LOCK_EX | libc::LOCK_NB).is_err() {
                continue;
            }
            files::remove_owned(&self.root.join(name))?;
            count -= 1;
            total -= bytes;
            fs::remove_file(path)?;
        }
        require(count <= self.max_entries && total <= self.max_bytes)
    }

    pub fn finish(&mut self) {
        let Some(_coordinator) = self.coordination.take() else {
            return;
        };
        if let Some(path) = self.stage.take() {
            let _ = files::remove_owned(&path);
        }
        if self.exclusive {
            if matches!(files::exists(&self.target), Ok(false)) {
                let _ = fs::remove_file(self.root.join(format!(".lease-{}", self.name)));
            }
            let _ = lock(&self.entry, libc::LOCK_SH);
            self.exclusive = false;
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.finish();
    }
}
