//! Gói thử vMix: một file ZIP để gửi về sau khi thử với vMix thật, thay cho việc tự lưu XML và nhật ký.
//! Mọi tên người dùng đặt đều được che trước khi ghi.

use std::io::{self, Cursor, Write};

use plan_store::FileError;
use serde::Serialize;
use ts_rs::TS;
use vmix::VmixError;
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{Connection, ConnectionView, Logs, commands::is_this_machine, journal::now_stamp};

/// Buổi thử có thể qua nửa đêm, nên lấy hai ngày gần nhất.
const DAYS: usize = 2;

#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "kind", content = "error", rename_all = "camelCase")]
#[ts(export)]
pub enum TrialError {
    Vmix(VmixError),
    File(FileError),
}

impl From<VmixError> for TrialError {
    fn from(error: VmixError) -> Self {
        Self::Vmix(error)
    }
}
impl From<FileError> for TrialError {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}
impl From<io::Error> for TrialError {
    fn from(error: io::Error) -> Self {
        Self::File(error.into())
    }
}

/// Chỉ đọc vMix, không gửi lệnh nào, nên làm được cả khi vMix đang bị khóa lệnh.
pub async fn trial_pack(
    connection: &Connection,
    logs: &Logs,
    version: &str,
) -> Result<Vec<u8>, TrialError> {
    let view = connection.view().borrow().clone();
    let xml = vmix::redact_state(&connection.raw_state().await?)?;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: String, content: &[u8]| {
        zip.start_file(name, SimpleFileOptions::default())
            .map_err(io::Error::other)?;
        zip.write_all(content)
    };
    add("thong-tin.txt".into(), about(&view, version).as_bytes())?;
    add("vmix.xml".into(), xml.as_bytes())?;
    for day in logs.days().into_iter().take(DAYS) {
        add(
            format!("nhat-ky-lenh-{day}.csv"),
            &logs.redacted_commands(&day)?,
        )?;
        add(format!("nhat-ky-phat-{day}.csv"), &logs.redacted_air(&day)?)?;
    }
    Ok(zip.finish().map_err(io::Error::other)?.into_inner())
}

fn about(view: &ConnectionView, version: &str) -> String {
    let yes = |on| if on { "có" } else { "không" };
    let (vmix, edition, inputs, simulated) =
        view.vmix.as_ref().map_or_else(Default::default, |v| {
            (
                v.version.clone(),
                v.edition.clone(),
                v.inputs.len(),
                v.simulated,
            )
        });
    let lines = [
        "Gói thử vMix của RecMedia Director".to_owned(),
        format!("Lúc tạo: {}", now_stamp()),
        format!("App: {version}"),
        format!("vMix: {vmix} {edition}, {inputs} input"),
        format!("vMix giả lập: {}", yes(simulated)),
        format!(
            "vMix ở cùng máy với app: {}",
            yes(is_this_machine(&view.host))
        ),
        format!("Cổng Web Controller: {}", view.port),
        format!("Tally tức thời qua cổng 8099: {}", yes(view.live_tally)),
        format!("Đã cho phép gửi lệnh: {}", yes(view.allowed)),
        String::new(),
        "Đã che: tên input, tên cue, đường dẫn file, chữ trong title và địa chỉ mạng.".to_owned(),
        "Còn giữ: mã và số input, loại input, tên trường của title, tên hàm vMix, giờ và kết quả."
            .to_owned(),
        String::new(),
    ];
    // BOM để Notepad bản cũ cũng đọc đúng tiếng Việt.
    format!("\u{feff}{}", lines.join("\r\n"))
}
