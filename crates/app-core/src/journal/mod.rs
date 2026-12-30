//! Nhật ký lệnh và nhật ký phát, mỗi ngày một file JSON Lines, giữ 30 ngày.

mod air;
mod csv;
mod read;
mod redacted;

use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;

use crate::{AlarmNote, Outcome};

pub(crate) use air::OnAir;
pub use air::{AirEnd, AirInput, AirRow};
pub use read::{LogPage, Logs};

const PREFIX: &str = "phat-";
const KEEP_DAYS: i64 = 30;

/// Giờ địa phương. Không đọc được múi giờ thì dùng UTC.
pub fn local_now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

fn day(time: OffsetDateTime) -> String {
    let date = time.date();
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// `2026-12-28 19:30:05.123`. So theo chữ cũng là so theo thời gian.
fn stamp(time: OffsetDateTime) -> String {
    format!(
        "{} {:02}:{:02}:{:02}.{:03}",
        day(time),
        time.hour(),
        time.minute(),
        time.second(),
        time.millisecond()
    )
}

/// Lúc này, cùng cách ghi với nhật ký.
pub(crate) fn now_stamp() -> String {
    stamp(local_now())
}

fn file_name(day: &str) -> String {
    format!("{PREFIX}{day}.jsonl")
}

/// Ngày trong tên file, `None` nếu không phải file do app đặt tên.
fn day_of(name: &str) -> Option<&str> {
    let day = name.strip_prefix(PREFIX)?.strip_suffix(".jsonl")?;
    is_day(day).then_some(day)
}

fn is_day(text: &str) -> bool {
    text.len() == 10
        && text.bytes().enumerate().all(|(index, byte)| match index {
            4 | 7 => byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// Ai đã ra lệnh (FR-80).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Source {
    /// Bấm nút hoặc phím tắt trong app.
    #[default]
    App,
    /// Bộ phát tự chạy theo kế hoạch.
    Show,
    /// Trang điều khiển trên máy tính bảng.
    Tablet,
    /// Chương trình khác gọi qua HTTP API.
    Api,
    /// Bitfocus Companion, theo cấu hình app xuất ra.
    Companion,
    /// Bàn MIDI.
    Midi,
    /// Tay cầm, bàn điều khiển camera cắm USB.
    Joystick,
    /// Tự động bám khuôn mặt (F-24).
    Track,
}

impl Source {
    /// Mã chuỗi tiếng Việt.
    fn label(self) -> &'static str {
        match self {
            Self::App => "log-source-app",
            Self::Show => "log-source-show",
            Self::Tablet => "log-source-tablet",
            Self::Api => "log-source-api",
            Self::Companion => "log-source-companion",
            Self::Midi => "log-source-midi",
            Self::Joystick => "log-source-joystick",
            Self::Track => "log-source-track",
        }
    }
}

impl Entry {
    pub fn source(&self) -> Option<Source> {
        match self {
            Self::Command { source, .. }
            | Self::Go { source }
            | Self::Pause { source }
            | Self::Resume { source }
            | Self::Stop { source } => *source,
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum Entry {
    /// App vừa mở. Những gì đang lên sóng ở các dòng trước không còn được theo dõi.
    Opened,
    Cue {
        number: usize,
        name: String,
    },
    Command {
        /// Bản ghi trước khi có trường này thì không biết nguồn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Source>,
        /// Tên hàm vMix, hoặc `http`.
        #[serde(default)]
        function: String,
        item: String,
        request: String,
        outcome: Outcome,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        detail: String,
        #[ts(type = "number")]
        took_ms: u64,
    },
    Go {
        /// Bản ghi trước khi có trường này thì không biết nguồn.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Source>,
    },
    Pause {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Source>,
    },
    Resume {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Source>,
    },
    Stop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Source>,
    },
    End,
    /// Hẹn giờ vừa tới. `note` là lý do nếu không phát được.
    Alarm {
        note: Option<AlarmNote>,
    },
    /// Thứ đang hiện ở một vị trí trên hình vừa đổi (FR-81).
    Air {
        slot: u8,
        /// `None` là vị trí đó vừa trống, hoặc app thôi theo dõi.
        input: Option<AirInput>,
        /// Đã lên từ ngày hôm trước, nên file của ngày này đọc riêng vẫn đủ.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<String>,
        /// Mất kết nối hoặc tắt app, nên không biết sau đó thế nào.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lost: bool,
    },
}

/// Một dòng trong file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogRow {
    pub at: String,
    #[serde(flatten)]
    pub entry: Entry,
}

enum Message {
    Line { day: String, row: LogRow },
    Flush(mpsc::Sender<()>),
}

/// Ghi trên một luồng riêng, để ổ đĩa chậm không làm trễ lệnh.
pub struct Journal(Option<mpsc::Sender<Message>>);

impl Journal {
    pub fn open(folder: Option<PathBuf>) -> Self {
        let Some(folder) = folder else {
            return Self(None);
        };
        let (lines, inbox) = mpsc::channel();
        thread::spawn(move || {
            remove_old(&folder);
            let mut writer = Writer {
                folder,
                day: String::new(),
                air: BTreeMap::new(),
            };
            for message in inbox {
                match message {
                    Message::Line { day, row } => writer.write(day, &row),
                    Message::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        let journal = Self(Some(lines));
        journal.write(Entry::Opened);
        journal
    }

    pub fn write(&self, entry: Entry) {
        let Some(lines) = &self.0 else { return };
        let now = local_now();
        let row = LogRow {
            at: stamp(now),
            entry,
        };
        let _ = lines.send(Message::Line { day: day(now), row });
    }

    /// Chờ mọi dòng đã gửi được ghi xuống file.
    pub fn flush(&self, at_most: Duration) {
        let Some(lines) = &self.0 else { return };
        let (done, wait) = mpsc::channel();
        if lines.send(Message::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(at_most);
        }
    }
}

struct Writer {
    folder: PathBuf,
    /// Ngày của dòng vừa ghi.
    day: String,
    /// Đang lên sóng, kèm lúc bắt đầu.
    air: BTreeMap<u8, (String, AirInput)>,
}

impl Writer {
    fn write(&mut self, day: String, row: &LogRow) {
        let mut text = String::new();
        if self.day != day {
            // Sang ngày mới: nhắc lại những gì đang lên sóng ở đầu file mới.
            for (slot, (since, input)) in &self.air {
                let entry = Entry::Air {
                    slot: *slot,
                    input: Some(input.clone()),
                    since: Some(since.clone()),
                    lost: false,
                };
                push_line(
                    &mut text,
                    &LogRow {
                        at: row.at.clone(),
                        entry,
                    },
                );
            }
            self.day = day;
        }
        if let Entry::Air { slot, input, .. } = &row.entry {
            match input {
                Some(input) => self.air.insert(*slot, (row.at.clone(), input.clone())),
                None => self.air.remove(slot),
            };
        }
        push_line(&mut text, row);
        let path = self.folder.join(file_name(&self.day));
        let result = fs::create_dir_all(&self.folder)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(path))
            .and_then(|mut file| file.write_all(text.as_bytes()));
        if let Err(error) = result {
            eprintln!("không ghi được nhật ký: {error}");
        }
    }
}

fn push_line(text: &mut String, row: &LogRow) {
    if let Ok(line) = serde_json::to_string(row) {
        text.push_str(&line);
        text.push('\n');
    }
}

/// Chỉ đụng tới file do app đặt tên. Tên chứa ngày nên so theo chữ là đủ.
fn remove_old(folder: &Path) {
    let oldest = day(local_now() - time::Duration::days(KEEP_DAYS));
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if day_of(&name).is_some_and(|day| *day < *oldest) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_day_repeats_what_is_still_on_air() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Writer {
            folder: dir.path().into(),
            day: String::new(),
            air: BTreeMap::new(),
        };
        let mut write = |at: &str, entry| {
            let at = at.to_owned();
            writer.write(at[..10].into(), &LogRow { at, entry });
        };
        let air = |slot, title: &str| Entry::Air {
            slot,
            input: (!title.is_empty()).then(|| AirInput {
                title: title.into(),
                ..Default::default()
            }),
            since: None,
            lost: false,
        };
        write("2026-12-28 23:50:00.000", Entry::Opened);
        write("2026-12-28 23:50:01.000", air(0, "Cam 1"));
        write("2026-12-28 23:50:02.000", air(1, "Logo"));
        write("2026-12-28 23:59:00.000", air(1, ""));
        write("2026-12-29 00:10:01.000", air(0, "Cam 2"));

        let logs = Logs::new(dir.path().into());
        assert_eq!(logs.days(), ["2026-12-29", "2026-12-28"]);
        let rows = |day| -> Vec<_> {
            let rows = logs.air(day).unwrap().into_iter();
            rows.map(|r| (r.title, r.from, r.ms, r.end)).collect()
        };
        assert_eq!(
            rows("2026-12-28"),
            [
                (
                    "Cam 1".into(),
                    "2026-12-28 23:50:01.000".into(),
                    None,
                    AirEnd::NextDay
                ),
                (
                    "Logo".into(),
                    "2026-12-28 23:50:02.000".into(),
                    Some(538_000),
                    AirEnd::Ended
                ),
            ]
        );
        assert_eq!(
            rows("2026-12-29"),
            [
                (
                    "Cam 1".into(),
                    "2026-12-28 23:50:01.000".into(),
                    Some(1_200_000),
                    AirEnd::Ended
                ),
                (
                    "Cam 2".into(),
                    "2026-12-29 00:10:01.000".into(),
                    None,
                    AirEnd::OnAir
                ),
            ]
        );
    }

    #[test]
    fn removes_only_its_own_old_files() {
        let dir = tempfile::tempdir().unwrap();
        let today = file_name(&day(local_now()));
        let names = [
            "phat-2020-01-01.jsonl",
            "phat-ghi chu.jsonl",
            "2020-01-01.jsonl",
            &today,
        ];
        for name in names {
            fs::write(dir.path().join(name), "").unwrap();
        }
        remove_old(dir.path());
        let left = names.map(|name| dir.path().join(name).exists());
        assert_eq!(left, [false, true, true, true]);
    }
}
