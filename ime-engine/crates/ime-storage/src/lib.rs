//! Portable MessagePack persistence shared by vocabulary and learning stores.
//! Pending changes are replayed against the latest file while holding a lock,
//! so independent settings, spellchecker and input instances cannot lose edits.
use serde::{Serialize, de::DeserializeOwned};
use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub trait Mutation<T> {
    fn apply(&self, data: &mut T);
}

#[derive(Debug)]
pub struct Store<T, M> {
    data: T,
    path: Option<PathBuf>,
    pending: RefCell<Vec<M>>,
}

impl<T: Default, M> Default for Store<T, M> {
    fn default() -> Self {
        Self {
            data: T::default(),
            path: None,
            pending: RefCell::default(),
        }
    }
}

impl<T: Default + Serialize + DeserializeOwned, M: Mutation<T>> Store<T, M> {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
    pub fn data(&self) -> &T {
        &self.data
    }
    pub fn change(&mut self, mutation: M) {
        mutation.apply(&mut self.data);
        if self.path.is_some() {
            self.pending.get_mut().push(mutation);
        }
    }
    pub fn refresh(&mut self) -> io::Result<()> {
        self.flush()?;
        if let Some(path) = &self.path {
            self.data = read(path)?;
        }
        Ok(())
    }
    pub fn flush(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut pending = self.pending.borrow_mut();
        if pending.is_empty() {
            return Ok(());
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        fs4::FileExt::lock(&lock)?;
        let mut latest = read(path)?;
        for mutation in pending.iter() {
            mutation.apply(&mut latest);
        }
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        rmp_serde::encode::write_named(&mut temporary, &latest).map_err(io::Error::other)?;
        temporary.flush()?;
        temporary.as_file().sync_all()?;
        temporary.persist(path).map_err(|error| error.error)?;
        pending.clear();
        Ok(())
    }
}

fn read<T: Default + DeserializeOwned>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => rmp_serde::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Add(u32);
    impl Mutation<Vec<u32>> for Add {
        fn apply(&self, data: &mut Vec<u32>) {
            data.push(self.0);
        }
    }
    #[test]
    fn independent_writers_preserve_each_others_changes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dictionary.msgpack");
        let mut first: Store<Vec<u32>, Add> = Store::new(Some(path.clone()));
        let mut second: Store<Vec<u32>, Add> = Store::new(Some(path.clone()));
        first.refresh().unwrap();
        second.refresh().unwrap();
        first.change(Add(1));
        second.change(Add(2));
        first.flush().unwrap();
        second.flush().unwrap();
        first.refresh().unwrap();
        assert_eq!(first.data(), &[1, 2]);
        // Read-only instances do not overwrite or create files.
        let before = fs::read(&path).unwrap();
        first.flush().unwrap();
        assert_eq!(fs::read(path).unwrap(), before);
    }
    #[test]
    fn malformed_storage_is_reported_without_replacing_it() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dictionary.msgpack");
        fs::write(&path, "broken").unwrap();
        let mut store: Store<Vec<u32>, Add> = Store::new(Some(path.clone()));
        assert!(store.refresh().is_err());
        store.change(Add(1));
        assert!(store.flush().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "broken");
    }
}
