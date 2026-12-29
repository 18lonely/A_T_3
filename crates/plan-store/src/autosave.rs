use std::{
    fs, io,
    path::{Path, PathBuf},
};

use domain::Plan;
use serde::{Deserialize, Serialize};

use crate::write_atomic;

/// Bản sao lưu khi soạn (FR-03). File chỉ còn lại nếu app tắt ngang,
/// nên thấy file lúc mở app nghĩa là có việc chưa lưu.
pub struct Autosave {
    file: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// File gốc của kế hoạch, trống nếu chưa lưu lần nào.
    pub path: Option<PathBuf>,
    /// Mili giây Unix.
    pub saved_at: u64,
    pub plan: Plan,
}

impl Autosave {
    pub fn new(folder: &Path) -> Self {
        Self {
            file: folder.join("autosave.json"),
        }
    }

    pub fn write(&self, snapshot: &Snapshot) -> io::Result<()> {
        write_atomic(&self.file, &serde_json::to_vec(snapshot)?)
    }

    /// Bản sao lưu không đọc được thì được giữ lại với đuôi `.bad`.
    pub fn read(&self) -> Option<Snapshot> {
        let bytes = fs::read(&self.file).ok()?;
        serde_json::from_slice(&bytes)
            .inspect_err(|_| {
                let _ = fs::rename(&self.file, self.file.with_extension("json.bad"));
            })
            .ok()
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_unsaved_work_until_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let autosave = Autosave::new(dir.path());
        assert_eq!(autosave.read(), None);
        let snapshot = Snapshot {
            path: Some("D:/show/Bản tin.rmplan".into()),
            saved_at: 1,
            plan: Plan::new("Bản tin"),
        };
        autosave.write(&snapshot).unwrap();
        assert_eq!(Autosave::new(dir.path()).read(), Some(snapshot));
        autosave.clear();
        assert_eq!(autosave.read(), None);
        fs::write(dir.path().join("autosave.json"), "{").unwrap();
        assert_eq!(autosave.read(), None);
        assert!(dir.path().join("autosave.json.bad").exists());
    }
}
