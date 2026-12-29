use std::{
    fs,
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use thumbs::Thumbs;
use vmix::VmixState;

use crate::{
    FileError, FileErrorCode,
    file::{read_package, write_package},
};

pub const MOCK_EXTENSION: &str = "rmmock";
const FORMAT: u32 = 1;
const MAX_XML: u64 = 32 * 1024 * 1024;

/// Trạng thái vMix lưu lại để soạn khi không có vMix (F-12).
#[derive(Clone, Debug, PartialEq)]
pub struct Mock {
    pub state: VmixState,
    /// Mili giây Unix.
    pub saved_at: u64,
    pub thumbs: Thumbs,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Content {
    format: u32,
    saved_at: u64,
    state: VmixState,
}

pub fn save_mock(path: &Path, mock: &Mock) -> Result<(), FileError> {
    let content = Content {
        format: FORMAT,
        saved_at: mock.saved_at,
        state: mock.state.clone(),
    };
    write_package(path, "state.json", &content, &mock.thumbs)
}

/// Đọc `.rmmock`, hoặc file XML lấy thẳng từ `http://<máy vMix>:8088/api/`.
pub fn load_mock(path: &Path) -> Result<Mock, FileError> {
    let is_xml = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"));
    if !is_xml {
        let (content, thumbs): (Content, _) =
            read_package(path, "state.json", FileErrorCode::NotMock)?;
        return Ok(Mock {
            state: content.state,
            saved_at: content.saved_at,
            thumbs,
        });
    }
    let mut file = fs::File::open(path)?;
    let modified = file.metadata()?.modified().unwrap_or(SystemTime::now());
    let mut bytes = Vec::new();
    file.by_ref().take(MAX_XML).read_to_end(&mut bytes)?;
    let state = vmix::parse_state(&String::from_utf8_lossy(&bytes))
        .map_err(|error| FileError::new(FileErrorCode::NotMock, error.detail))?;
    Ok(Mock {
        state,
        saved_at: modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64),
        thumbs: Thumbs::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<vmix><version>29.0.0.48</version><edition>Pro</edition><inputs>\
        <input key=\"a-1\" number=\"1\" type=\"Capture\" title=\"Cam 1 · Toàn cảnh\" state=\"Running\" duration=\"0\"/>\
        </inputs><active>1</active></vmix>";

    #[test]
    fn round_trips_and_reads_raw_xml() {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock {
            state: vmix::parse_state(XML).unwrap(),
            saved_at: 1_798_400_000_000,
            thumbs: Thumbs::from([("a-1".into(), [0xff, 0xd8, 0xff, 0].as_slice().into())]),
        };
        let path = dir.path().join("Trường quay A.rmmock");
        save_mock(&path, &mock).unwrap();
        assert_eq!(load_mock(&path).unwrap(), mock);

        let xml = dir.path().join("api.XML");
        fs::write(&xml, XML).unwrap();
        assert_eq!(load_mock(&xml).unwrap().state, mock.state);
    }

    #[test]
    fn explains_wrong_files() {
        let dir = tempfile::tempdir().unwrap();
        let plan = dir.path().join("a.rmplan");
        crate::save(&plan, &domain::Plan::new("Kế hoạch"), &Thumbs::new()).unwrap();
        let xml = dir.path().join("a.xml");
        fs::write(&xml, "<html/>").unwrap();
        for path in [&plan, &xml] {
            assert_eq!(load_mock(path).unwrap_err().code, FileErrorCode::NotMock);
        }
    }
}
