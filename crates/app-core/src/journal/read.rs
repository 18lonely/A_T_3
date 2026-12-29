use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;
use time::{Date, Month};
use ts_rs::TS;

use super::{AirEnd, AirInput, AirRow, Entry, LogRow, day_of, file_name, is_day};

/// Show chạy lặp cả ngày có thể ghi hơn trăm nghìn dòng. Màn hình chỉ cần phần mới nhất,
/// bản CSV thì luôn đủ.
const MAX_ROWS: usize = 20_000;
/// Tally tới trước lần đọc cho biết mục nào của Video List đang chọn. Một danh sách đổi mục ngay
/// khi vừa lên sóng là đang sửa lại tên mục, không phải mục cũ đã lên sóng.
const SETTLING: u64 = 400;

/// Một lần đọc nhật ký lệnh.
#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct LogPage {
    /// Theo thứ tự thời gian.
    pub rows: Vec<LogRow>,
    /// Truyền lại ở lần đọc sau để chỉ nhận phần mới.
    pub next: usize,
    /// Có bỏ bớt dòng cũ.
    pub cut: bool,
}

/// Đọc các file nhật ký trong một thư mục.
#[derive(Clone)]
pub struct Logs(PathBuf);

impl Logs {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub fn folder(&self) -> &Path {
        &self.0
    }

    /// Các ngày có nhật ký, mới nhất đứng đầu.
    pub fn days(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut days: Vec<String> = files
            .filter_map(|file| Some(day_of(file.file_name().to_str()?)?.to_owned()))
            .collect();
        days.sort_unstable_by(|a, b| b.cmp(a));
        days
    }

    /// Nhật ký lệnh của một ngày, bỏ qua `after` dòng đầu của file.
    pub fn commands(&self, day: &str, after: usize) -> io::Result<LogPage> {
        let text = self.text(day)?;
        let lines: Vec<&str> = complete(&text).collect();
        let fresh = lines.get(after..).unwrap_or_default();
        let mut rows: Vec<LogRow> = fresh.iter().filter_map(|line| parse(line)).collect();
        rows.retain(|row| !matches!(row.entry, Entry::Air { .. }));
        let extra = rows.len().saturating_sub(MAX_ROWS);
        rows.drain(..extra);
        Ok(LogPage {
            rows,
            next: lines.len(),
            cut: extra > 0,
        })
    }

    /// Mọi dòng của nhật ký lệnh, để xuất ra file.
    pub(super) fn all_commands(&self, day: &str) -> io::Result<Vec<LogRow>> {
        let text = self.text(day)?;
        let rows = complete(&text).filter_map(parse);
        Ok(rows
            .filter(|row| !matches!(row.entry, Entry::Air { .. }))
            .collect())
    }

    /// Nhật ký phát của một ngày, theo lúc lên sóng.
    pub fn air(&self, day: &str) -> io::Result<Vec<AirRow>> {
        let text = self.text(day)?;
        let mut open: BTreeMap<u8, (String, AirInput)> = BTreeMap::new();
        let mut rows = Vec::new();
        for LogRow { at, entry } in complete(&text).filter_map(parse) {
            match entry {
                Entry::Opened => {
                    // Lần trước app tắt đột ngột nên không kịp ghi lúc kết thúc.
                    for (slot, (from, input)) in std::mem::take(&mut open) {
                        rows.push(row(slot, from, input, None, AirEnd::Lost));
                    }
                }
                Entry::Air {
                    slot,
                    input,
                    since,
                    lost,
                } => {
                    let mut from = since.unwrap_or_else(|| at.clone());
                    if let Some((started, old)) = open.remove(&slot) {
                        let end = if lost { AirEnd::Lost } else { AirEnd::Ended };
                        let same = input.as_ref().is_some_and(|new| new.key == old.key);
                        let row = row(slot, started, old, Some(at), end);
                        if same && row.ms.is_some_and(|ms| ms < SETTLING) {
                            from = row.from;
                        } else {
                            rows.push(row);
                        }
                    }
                    if let Some(input) = input {
                        open.insert(slot, (from, input));
                    }
                }
                _ => {}
            }
        }
        let end = self.end_of(day);
        let rest = open.into_iter();
        rows.extend(rest.map(|(slot, (from, input))| row(slot, from, input, None, end)));
        rows.sort_by(|a, b| (&a.from, a.slot).cmp(&(&b.from, b.slot)));
        Ok(rows)
    }

    /// Những gì còn lên sóng ở cuối file của ngày này về sau thế nào.
    fn end_of(&self, day: &str) -> AirEnd {
        let days = self.days();
        let Some(next) = days.iter().rev().find(|d| ***d > *day) else {
            return AirEnd::OnAir;
        };
        let first = self.text(next).ok();
        let first = first.and_then(|text| parse(complete(&text).next()?));
        match first {
            Some(LogRow {
                entry: Entry::Air { .. },
                ..
            }) => AirEnd::NextDay,
            _ => AirEnd::Lost,
        }
    }

    fn text(&self, day: &str) -> io::Result<String> {
        // Tên ngày tới từ giao diện, không được trỏ ra ngoài thư mục nhật ký.
        if !is_day(day) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let bytes = fs::read(self.0.join(file_name(day)))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Dòng cuối có thể đang được ghi dở.
fn complete(text: &str) -> impl Iterator<Item = &str> {
    let end = text.rfind('\n').map_or(0, |at| at + 1);
    text[..end].lines()
}

/// Dòng do bản app mới hơn ghi thì bỏ qua.
fn parse(line: &str) -> Option<LogRow> {
    serde_json::from_str(line).ok()
}

fn row(slot: u8, from: String, input: AirInput, to: Option<String>, end: AirEnd) -> AirRow {
    let ms = to.as_deref().and_then(|to| {
        let passed = millis(to)? - millis(&from)?;
        u64::try_from(passed).ok()
    });
    AirRow {
        slot,
        number: input.number,
        title: input.title,
        item: input.item,
        from,
        to,
        ms,
        end,
    }
}

/// Mili giây từ một mốc cố định, đọc từ `2026-12-28 19:30:05.123`.
fn millis(stamp: &str) -> Option<i64> {
    let numbers: Vec<u32> = stamp
        .split(['-', ' ', ':', '.'])
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [year, month, day, h, m, s, ms] = numbers[..] else {
        return None;
    };
    let month = Month::try_from(u8::try_from(month).ok()?).ok()?;
    let date = Date::from_calendar_date(year as i32, month, u8::try_from(day).ok()?).ok()?;
    let seconds = i64::from(date.to_julian_day()) * 86_400 + i64::from(h * 3600 + m * 60 + s);
    Some(seconds * 1000 + i64::from(ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logs(files: &[(&str, &str)]) -> (tempfile::TempDir, Logs) {
        let dir = tempfile::tempdir().unwrap();
        for (day, text) in files {
            fs::write(dir.path().join(file_name(day)), text).unwrap();
        }
        let logs = Logs::new(dir.path().into());
        (dir, logs)
    }

    #[test]
    fn reads_old_lines_and_only_the_new_part() {
        // Dòng thứ hai do bản trước ghi, chưa có nguồn. Dòng cuối đang ghi dở.
        let text = concat!(
            r#"{"at":"2026-12-28 10:00:00.000","event":"opened"}"#,
            "\n",
            r#"{"at":"2026-12-28 10:00:01.000","event":"command","item":"Cam 1","request":"Function=Cut","outcome":"done","took_ms":3}"#,
            "\n",
            r#"{"at":"2026-12-28 10:00:02.000","event":"chưa biết"}"#,
            "\n",
            r#"{"at":"2026-12-28 10:00:03.000","event":"air","slot":0,"input":null}"#,
            "\n",
            r#"{"at":"2026-12-28 10:00:04.000","event":"g"#,
        );
        let (_dir, logs) = logs(&[("2026-12-28", text)]);
        let page = logs.commands("2026-12-28", 0).unwrap();
        assert_eq!((page.rows.len(), page.next, page.cut), (2, 4, false));
        let Entry::Command { source, detail, .. } = &page.rows[1].entry else {
            panic!("{:?}", page.rows[1]);
        };
        assert_eq!((source, detail.as_str()), (&None, ""));
        let again = logs.commands("2026-12-28", page.next).unwrap();
        assert_eq!((again.rows.len(), again.next), (0, 4));
        for bad in ["..\\..\\x", "2026-12-2", "2026/12/28"] {
            assert!(logs.commands(bad, 0).is_err());
        }
    }

    #[test]
    fn a_crash_leaves_the_end_unknown() {
        let air = r#"{"at":"2026-12-28 10:00:00.500","event":"air","slot":0,"input":{"key":"a","number":1,"title":"Cam 1"}}"#;
        let opened = |day: &str| format!(r#"{{"at":"{day} 11:00:00.000","event":"opened"}}"#);
        let same_day = format!("{air}\n{}\n", opened("2026-12-28"));
        for files in [
            vec![("2026-12-28", same_day)],
            vec![
                ("2026-12-28", format!("{air}\n")),
                ("2026-12-30", opened("2026-12-30") + "\n"),
            ],
        ] {
            let files: Vec<_> = files.iter().map(|(d, t)| (*d, t.as_str())).collect();
            let (_dir, logs) = logs(&files);
            let rows = logs.air("2026-12-28").unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].end, &rows[0].to), (AirEnd::Lost, &None));
        }
    }
}
