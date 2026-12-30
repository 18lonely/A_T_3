//! Nhật ký đã che, để gửi đi nhờ xem lỗi: giữ giờ, tên hàm, mã input và kết quả, bỏ tên cue, tên
//! input, nội dung title và địa chỉ.

use std::io;

use export::{CsvSeparator, table};

use super::{AirEnd, Entry, Logs};

const HIDDEN: &str = "[che]";
/// Hàm mà `Value` là chữ hay đường dẫn do người dùng đặt.
const FREE_TEXT: [&str; 5] = ["SetText", "SetImage", "Script", "ListAdd", "Browser"];

impl Logs {
    pub(crate) fn redacted_commands(&self, day: &str) -> io::Result<Vec<u8>> {
        let heading = [
            "at", "event", "source", "function", "request", "outcome", "detail", "tookMs",
        ];
        let rows = self.all_commands(day)?.into_iter().map(|row| {
            let source = row.entry.source().map(|source| json_name(&source));
            let mut cells = vec![row.at, event(&row.entry), source.unwrap_or_default()];
            cells.extend(match row.entry {
                Entry::Command {
                    function,
                    request,
                    outcome,
                    detail,
                    took_ms,
                    ..
                } => [
                    function,
                    hide_request(&request),
                    json_name(&outcome),
                    hide_detail(&detail),
                    took_ms.to_string(),
                ],
                _ => Default::default(),
            });
            cells
        });
        let heading = heading.map(String::from).to_vec();
        Ok(table(
            CsvSeparator::Semicolon,
            std::iter::once(heading).chain(rows),
        ))
    }

    pub(crate) fn redacted_air(&self, day: &str) -> io::Result<Vec<u8>> {
        let heading = ["from", "to", "ms", "slot", "input", "end"];
        let rows = self.air(day)?.into_iter().map(|row| {
            let end = match row.end {
                AirEnd::Ended => "ended",
                AirEnd::OnAir => "onAir",
                AirEnd::NextDay => "nextDay",
                AirEnd::Lost => "lost",
            };
            vec![
                row.from,
                row.to.unwrap_or_default(),
                row.ms.map(|ms| ms.to_string()).unwrap_or_default(),
                row.slot.to_string(),
                row.number.to_string(),
                end.to_owned(),
            ]
        });
        let heading = heading.map(String::from).to_vec();
        Ok(table(
            CsvSeparator::Semicolon,
            std::iter::once(heading).chain(rows),
        ))
    }
}

fn event(entry: &Entry) -> String {
    match entry {
        Entry::Cue { number, .. } => format!("cue {number}"),
        entry => {
            let entry = serde_json::to_value(entry).unwrap_or_default();
            entry["event"].as_str().unwrap_or_default().to_owned()
        }
    }
}

fn json_name(value: &impl serde::Serialize) -> String {
    let value = serde_json::to_value(value).unwrap_or_default();
    value.as_str().unwrap_or_default().to_owned()
}

/// `Function=…&Input=…&Value=…`, có thể nhiều lệnh nối bằng mũi tên. Dạng khác thì che hết.
fn hide_request(request: &str) -> String {
    let calls = request.split(" → ").map(|call| {
        let Some(rest) = call.strip_prefix("Function=") else {
            return if call.is_empty() { "" } else { HIDDEN }.to_owned();
        };
        let mut parts = rest.split('&');
        let function = parts.next().unwrap_or_default();
        // Lệnh gộp ghi thêm số lần, ví dụ `Restart × 3`.
        let name = function.split(' ').next().unwrap_or_default();
        let free = FREE_TEXT.iter().any(|prefix| name.starts_with(prefix));
        let mut shown = format!("Function={function}");
        for part in parts {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let word = value.len() <= 24 && value.chars().all(|c| c.is_ascii_alphanumeric());
            let keep = match key {
                "Value" => !free && (word || vmix::is_plain(value)),
                // Tên trường của title và kiểu chuyển cảnh, do vMix hoặc mẫu title đặt.
                "SelectedName" | "SelectedIndex" | "Transition" | "Mix" | "Channel" => true,
                _ => vmix::is_plain(value),
            };
            shown.push_str(&format!("&{key}={}", if keep { value } else { HIDDEN }));
        }
        shown
    });
    calls.collect::<Vec<_>>().join(" → ")
}

/// Câu báo lỗi của Windows và của vMix. Bỏ từng từ có dạng đường dẫn, địa chỉ hay nằm trong ngoặc kép.
fn hide_detail(detail: &str) -> String {
    let mut quoted = false;
    let words = detail.split_whitespace().map(|word| {
        let quotes = word.matches(['"', '“', '”']).count();
        let inside = quoted || quotes > 0;
        quoted ^= quotes % 2 == 1;
        let address = word.contains(['/', '\\', '@', '='])
            || word.matches('.').count() >= 2
            || (word.contains(':') && !word.ends_with(':'));
        if inside || address { HIDDEN } else { word }
    });
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_keep_what_vmix_defines() {
        const KEY: &str = "5e1f0000-0000-4000-8000-000000000001";
        for (request, shown) in [
            (
                format!("Function=Cut&Input={KEY}"),
                format!("Function=Cut&Input={KEY}"),
            ),
            (
                "Function=SetText&Input=3&SelectedName=Ten.Text&Value=Hoan".into(),
                "Function=SetText&Input=3&SelectedName=Ten.Text&Value=[che]".into(),
            ),
            (
                "Function=ReplayACamera2 → Function=SetOutput2&Value=MultiView".into(),
                "Function=ReplayACamera2 → Function=SetOutput2&Value=MultiView".into(),
            ),
            (
                "Function=Fade&Input=Cam Lan&Duration=500".into(),
                "Function=Fade&Input=[che]&Duration=500".into(),
            ),
            ("Function=Restart × 3".into(), "Function=Restart × 3".into()),
            ("GET http://10.0.0.5/den?pin=1".into(), "[che]".into()),
            (String::new(), String::new()),
        ] {
            assert_eq!(hide_request(&request), shown);
        }
    }

    #[test]
    fn details_lose_addresses_and_names() {
        assert_eq!(
            hide_detail("Không nối được 10.0.0.5:8088 (os error 10061)"),
            "Không nối được [che] (os error 10061)"
        );
        assert_eq!(hide_detail(r"Mở C:\Lan\a.mp4 hỏng"), "Mở [che] hỏng");
        assert_eq!(
            hide_detail("Input “Cam Lan Hoa” đã mất"),
            "Input [che] [che] [che] đã mất"
        );
        assert_eq!(hide_detail("HTTP 500"), "HTTP 500");
    }
}
