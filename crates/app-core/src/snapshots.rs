use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use ::thumbs::{Thumb, shrink, valid_key};
use tokio::time::sleep;
use vmix::{Call, CommandClient, Sent};

use crate::Gate;

const POLL: Duration = Duration::from_millis(50);
/// vMix trả lời ngay rồi mới ghi file. Quá 2 giây chưa có là không chụp được.
const POLLS: usize = 40;

/// Tự chụp ảnh input bằng `SnapshotInput`. vMix ghi ảnh ra đĩa của chính nó, nên chỉ dùng được
/// khi vMix chạy trên máy này, xem [`Gate::open_here`]. vMix ở máy khác thì cần máy chủ ảnh.
pub struct Snapshots {
    gate: Gate,
    client: CommandClient,
    folder: PathBuf,
}

impl Snapshots {
    /// `folder` chỉ chứa ảnh tạm của app, ảnh sót lại từ lần trước bị xóa.
    pub fn new(gate: Gate, folder: PathBuf, timeout: Duration) -> Self {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|e| e == "jpg") {
                let _ = fs::remove_file(entry.path());
            }
        }
        Self {
            gate,
            client: CommandClient::new(timeout),
            folder,
        }
    }

    pub fn available(&self) -> bool {
        self.gate.open_here().is_some()
    }

    /// Chụp input `key`. `name` là tên file tạm, để hai lần chụp cùng lúc không đè nhau.
    pub async fn take(&self, key: &str, name: &str) -> Option<Thumb> {
        if !valid_key(key) || !valid_key(name) {
            return None;
        }
        let endpoint = self.gate.open_here()?;
        fs::create_dir_all(&self.folder).ok()?;
        let path = self.folder.join(format!("{name}.jpg"));
        remove(&path).ok()?;
        let call = Call::new("SnapshotInput")
            .with("Input", key)
            .with("Value", path.to_string_lossy());
        if self.client.call(&endpoint, &call).await != Sent::Done {
            return None;
        }
        let picture = read_when_complete(&path).await;
        let _ = remove(&path);
        let picture = picture?;
        tokio::task::spawn_blocking(move || shrink(&picture))
            .await
            .ok()?
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// File JPEG ghi xong thì kết thúc bằng `FF D9`. Đọc sớm hơn sẽ được nửa tấm ảnh.
async fn read_when_complete(path: &Path) -> Option<Vec<u8>> {
    for _ in 0..POLLS {
        sleep(POLL).await;
        if let Ok(bytes) = fs::read(path)
            && bytes.ends_with(&[0xff, 0xd9])
        {
            return Some(bytes);
        }
    }
    None
}
