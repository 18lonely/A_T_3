//! ffmpeg cho tự bám. Bộ nhận diện khuôn mặt nằm sẵn trong app.

use std::{path::PathBuf, sync::Arc};

use app_core::Vision;

/// `folder` là thư mục cấu hình khi kiểm thử.
pub fn vision(folder: Option<&PathBuf>) -> Vision {
    let test = folder.is_some();
    Vision {
        ffmpeg: Arc::new(move || match test {
            // Khi kiểm thử thì không bao giờ tự chạy ffmpeg có sẵn trên máy.
            true => std::env::var_os("RECMEDIA_DIRECTOR_FFMPEG").map(PathBuf::from),
            false => find_ffmpeg(),
        }),
        ..Vision::default()
    }
}

/// `ffmpeg.exe` nằm trong một thư mục của PATH. Chỉ nhận đường dẫn đầy đủ, để không chạy nhầm file
/// nằm trong thư mục đang mở.
fn find_ffmpeg() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let folders = std::env::split_paths(&path).filter(|folder| folder.is_absolute());
    let mut files = folders.map(|folder| folder.join("ffmpeg.exe"));
    files.find(|file| file.is_file())
}
