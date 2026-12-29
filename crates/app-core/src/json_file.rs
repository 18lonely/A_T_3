//! File JSON của thiết bị: `ptz.json`, `midi.json`, `tally.json` (mục 13.4 của đặc tả).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use plan_store::write_atomic;
use serde::{Serialize, de::DeserializeOwned};

pub(crate) struct JsonFile(Option<PathBuf>);

impl JsonFile {
    /// `folder` là `None` thì không đọc ghi gì. File hỏng được đổi tên thành `.bad`, để không mất
    /// dữ liệu, rồi dùng giá trị mặc định.
    pub fn open<T: DeserializeOwned + Default>(folder: Option<&Path>, name: &str) -> (Self, T) {
        let Some(path) = folder.map(|folder| folder.join(name)) else {
            return (Self(None), T::default());
        };
        let value = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                let _ = fs::rename(&path, path.with_extension("json.bad"));
                T::default()
            }),
            Err(_) => T::default(),
        };
        (Self(Some(path)), value)
    }

    pub fn save(&self, value: &impl Serialize) {
        let Some(path) = &self.0 else { return };
        let write = || -> io::Result<()> {
            let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
            write_atomic(path, &bytes)
        };
        if let Err(error) = write() {
            eprintln!("không ghi được {}: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_copy_of_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let (file, list) = JsonFile::open::<Vec<u8>>(Some(dir.path()), "ptz.json");
        assert!(list.is_empty());
        file.save(&[1, 2]);
        assert_eq!(
            JsonFile::open::<Vec<u8>>(Some(dir.path()), "ptz.json").1,
            [1, 2]
        );
        fs::write(dir.path().join("ptz.json"), "{hỏng").unwrap();
        let (_, list) = JsonFile::open::<Vec<u8>>(Some(dir.path()), "ptz.json");
        assert!(list.is_empty());
        assert!(dir.path().join("ptz.json.bad").exists());
    }
}
