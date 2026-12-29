use std::{
    fmt::Display,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::Path,
};

use domain::Plan;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thumbs::{Thumbs, valid_key};
use ts_rs::TS;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const EXTENSION: &str = "rmplan";
const FORMAT: u32 = 1;
/// Chặn file nén cố tình phình to.
const MAX_JSON: u64 = 64 * 1024 * 1024;
const MAX_THUMB: u64 = 1024 * 1024;
const MAX_THUMBS: usize = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FileErrorCode {
    NotFound,
    Denied,
    DiskFull,
    /// Không phải file kế hoạch, hoặc nội dung hỏng.
    NotPlan,
    /// Không phải trạng thái vMix đã lưu, hoặc nội dung hỏng.
    NotMock,
    /// File do bản app mới hơn ghi.
    Newer,
    /// Đang phát thì không mở kế hoạch khác.
    Playing,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct FileError {
    pub code: FileErrorCode,
    pub detail: String,
}

impl FileError {
    pub(crate) fn not_plan(detail: impl Display) -> Self {
        Self::new(FileErrorCode::NotPlan, detail)
    }

    pub(crate) fn new(code: FileErrorCode, detail: impl Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }
}

impl From<FileErrorCode> for FileError {
    fn from(code: FileErrorCode) -> Self {
        Self::new(code, "")
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        let code = match error.kind() {
            io::ErrorKind::NotFound => FileErrorCode::NotFound,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                FileErrorCode::Denied
            }
            io::ErrorKind::StorageFull => FileErrorCode::DiskFull,
            _ => FileErrorCode::Other,
        };
        Self {
            code,
            detail: error.to_string(),
        }
    }
}

#[derive(Serialize)]
struct Written<'a> {
    format: u32,
    plan: &'a Plan,
}

#[derive(Deserialize)]
struct Header {
    format: u32,
}

#[derive(Deserialize)]
struct Read1 {
    plan: Plan,
}

pub fn save(path: &Path, plan: &Plan, thumbs: &Thumbs) -> Result<(), FileError> {
    let written = Written {
        format: FORMAT,
        plan,
    };
    write_package(path, "plan.json", &written, thumbs)
}

pub fn load(path: &Path) -> Result<(Plan, Thumbs), FileError> {
    let (Read1 { plan }, thumbs) = read_package(path, "plan.json", FileErrorCode::NotPlan)?;
    Ok((plan, thumbs))
}

/// Gói ZIP gồm một file JSON và ảnh `thumbs/{khóa}.jpg`.
pub(crate) fn write_package(
    path: &Path,
    name: &str,
    content: &impl Serialize,
    thumbs: &Thumbs,
) -> Result<(), FileError> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(name, SimpleFileOptions::default())
        .map_err(io::Error::other)?;
    serde_json::to_writer_pretty(&mut zip, content).map_err(io::Error::other)?;
    // JPEG đã nén sẵn.
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (key, thumb) in thumbs.iter().filter(|(key, _)| valid_key(key)) {
        zip.start_file(format!("thumbs/{key}.jpg"), stored)
            .map_err(io::Error::other)?;
        zip.write_all(thumb)?;
    }
    let bytes = zip.finish().map_err(io::Error::other)?.into_inner();
    Ok(write_atomic(path, &bytes)?)
}

/// `bad` là mã lỗi khi file không đúng loại hoặc hỏng.
pub(crate) fn read_package<T: DeserializeOwned>(
    path: &Path,
    name: &str,
    bad: FileErrorCode,
) -> Result<(T, Thumbs), FileError> {
    fn wrong<E: Display>(bad: FileErrorCode) -> impl Fn(E) -> FileError {
        move |detail| FileError::new(bad, detail)
    }
    let mut zip = ZipArchive::new(File::open(path)?).map_err(wrong(bad))?;
    let mut json = Vec::new();
    zip.by_name(name)
        .map_err(wrong(bad))?
        .take(MAX_JSON)
        .read_to_end(&mut json)
        .map_err(wrong(bad))?;
    // Đọc số phiên bản trước, để file của bản mới hơn không bị báo nhầm là hỏng.
    let Header { format } = serde_json::from_slice(&json).map_err(wrong(bad))?;
    if format > FORMAT {
        let detail = format!("format {format}");
        return Err(FileError::new(FileErrorCode::Newer, detail));
    }
    let content = serde_json::from_slice(&json).map_err(wrong(bad))?;

    // Ảnh hỏng chỉ làm mất ảnh đó, không làm hỏng việc mở file.
    let mut thumbs = Thumbs::new();
    for index in 0..zip.len().min(MAX_THUMBS) {
        let Ok(entry) = zip.by_index(index) else {
            continue;
        };
        let key = entry.name().ok().and_then(|name| {
            let key = name.strip_prefix("thumbs/")?.strip_suffix(".jpg")?;
            valid_key(key).then(|| key.to_owned())
        });
        let mut bytes = Vec::new();
        if let Some(key) = key
            && entry.take(MAX_THUMB).read_to_end(&mut bytes).is_ok()
            && bytes.starts_with(&[0xff, 0xd8, 0xff])
        {
            thumbs.insert(key, bytes.into());
        }
    }
    Ok((content, thumbs))
}

/// Ghi ra file tạm cùng thư mục, đẩy xuống đĩa rồi mới đổi tên (FR-02).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    let (file, temporary) = file.keep().map_err(|error| error.error)?;
    drop(file);
    let moved = replace(&temporary, path);
    if moved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    moved
}

/// Đổi tên đè lên file cũ. `fs::rename` của Rust thay được cả khi nơi khác đang đọc file cũ, còn
/// `persist` của `tempfile` thì bị Windows từ chối. Chương trình nào mở file kiểu độc quyền, ví dụ
/// trình diệt virus, thì chờ nó xong một chút rồi thử lại.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_load_gives_the_same_plan() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Bản tin tối.rmplan");
        let (plan, _, thumbs) = crate::import(include_str!("../tests/data/day-du.dplan")).unwrap();
        assert_eq!(thumbs.len(), 1);
        save(&path, &plan, &thumbs).unwrap();
        assert_eq!(load(&path).unwrap(), (plan.clone(), thumbs.clone()));
        save(&path, &plan, &thumbs).unwrap();
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "không để lại file tạm"
        );
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.rmplan");
        save(&path, &Plan::new("Cũ"), &Thumbs::new()).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).unwrap();
        let error = save(&path, &Plan::new("Mới"), &Thumbs::new()).unwrap_err();
        assert_eq!(error.code, FileErrorCode::Denied);
        assert_eq!(load(&path).unwrap().0.name, "Cũ");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        #[expect(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
    }

    #[test]
    fn explains_unreadable_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.rmplan");
        let code = || load(&path).unwrap_err().code;
        assert_eq!(code(), FileErrorCode::NotFound);
        fs::write(&path, "không phải zip").unwrap();
        assert_eq!(code(), FileErrorCode::NotPlan);

        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file("plan.json", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"format": 2, "plan": "?"}"#).unwrap();
        zip.finish().unwrap();
        assert_eq!(code(), FileErrorCode::Newer);
    }
}
