//! Ticker (F-29): các tin chạy, thứ tự và cách ghép.

use domain::new_id;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const MAX_ITEMS: usize = 100;
const MAX_TEXT: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct TickerItem {
    pub id: String,
    pub text: String,
    pub on: bool,
}

impl Default for TickerItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            text: String::new(),
            on: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TickerMode {
    /// Chữ chạy ngang liên tục.
    #[default]
    Scroll,
    /// Lật từng tin.
    Flip,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Ticker {
    pub items: Vec<TickerItem>,
    /// Đặt tỷ số lên đầu, tự đổi theo bảng tỷ số.
    pub with_score: bool,
    pub mode: TickerMode,
    /// Điểm ảnh mỗi giây khi chạy ngang.
    pub speed: u16,
    /// Thời gian hiện một tin khi lật.
    pub seconds: u8,
}

impl Default for Ticker {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            with_score: false,
            mode: TickerMode::default(),
            speed: 120,
            seconds: 6,
        }
    }
}

/// Lệnh cho ticker. Mỗi lệnh chỉ nêu phần nó đổi, để hai máy cùng sửa không đè lên nhau.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "cmd", rename_all = "camelCase")]
#[ts(export)]
pub enum TickerOrder {
    Add {
        text: String,
    },
    Edit {
        id: String,
        text: String,
    },
    /// Dời tới vị trí này, tính từ 0.
    Move {
        id: String,
        to: usize,
    },
    /// Nhích lên hoặc xuống chừng này chỗ. Bấm hai lần thật nhanh là nhích hai chỗ.
    Shift {
        id: String,
        by: i32,
    },
    Show {
        id: String,
        on: bool,
    },
    Remove {
        id: String,
    },
    Score {
        on: bool,
    },
    Mode {
        mode: TickerMode,
    },
    Speed {
        speed: u16,
    },
    Seconds {
        seconds: u8,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TickerProblem {
    Empty,
    Full,
    /// Tin này vừa bị máy khác xóa.
    Missing,
}

/// Một dòng, không ký tự điều khiển.
fn clean(text: &str) -> Result<String, TickerProblem> {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<_> = line.split_whitespace().collect();
    let text: String = words.join(" ").chars().take(MAX_TEXT).collect();
    match text.is_empty() {
        true => Err(TickerProblem::Empty),
        false => Ok(text),
    }
}

impl Ticker {
    pub fn tidy(mut self) -> Self {
        let mut seen = std::collections::HashSet::new();
        self.items.truncate(MAX_ITEMS);
        self.items.retain_mut(|item| {
            if item.id.is_empty() || !seen.insert(item.id.clone()) {
                item.id = new_id();
                seen.insert(item.id.clone());
            }
            clean(&item.text).map(|text| item.text = text).is_ok()
        });
        self.speed = self.speed.clamp(20, 600);
        self.seconds = self.seconds.clamp(2, 60);
        self
    }

    fn find(&mut self, id: &str) -> Result<usize, TickerProblem> {
        let at = self.items.iter().position(|item| item.id == id);
        at.ok_or(TickerProblem::Missing)
    }

    pub fn apply(&mut self, order: TickerOrder) -> Result<(), TickerProblem> {
        match order {
            TickerOrder::Add { text } => {
                if self.items.len() >= MAX_ITEMS {
                    return Err(TickerProblem::Full);
                }
                self.items.push(TickerItem {
                    id: new_id(),
                    text: clean(&text)?,
                    on: true,
                });
            }
            TickerOrder::Edit { id, text } => {
                let at = self.find(&id)?;
                self.items[at].text = clean(&text)?;
            }
            TickerOrder::Move { id, to } => {
                let at = self.find(&id)?;
                let item = self.items.remove(at);
                self.items.insert(to.min(self.items.len()), item);
            }
            TickerOrder::Shift { id, by } => {
                let at = self.find(&id)?;
                let last = self.items.len() as i32 - 1;
                let to = (at as i32).saturating_add(by).clamp(0, last);
                let item = self.items.remove(at);
                self.items.insert(to as usize, item);
            }
            TickerOrder::Show { id, on } => {
                let at = self.find(&id)?;
                self.items[at].on = on;
            }
            TickerOrder::Remove { id } => {
                let at = self.find(&id)?;
                self.items.remove(at);
            }
            TickerOrder::Score { on } => self.with_score = on,
            TickerOrder::Mode { mode } => self.mode = mode,
            TickerOrder::Speed { speed } => self.speed = speed.clamp(20, 600),
            TickerOrder::Seconds { seconds } => self.seconds = seconds.clamp(2, 60),
        }
        Ok(())
    }

    /// Các dòng đang chạy, theo thứ tự. `score` là dòng tỷ số lúc này.
    pub fn lines(&self, score: &str) -> Vec<String> {
        let first = (self.with_score && !score.is_empty()).then(|| score.to_owned());
        let rest = self.items.iter().filter(|item| item.on);
        first
            .into_iter()
            .chain(rest.map(|item| item.text.clone()))
            .collect()
    }

    /// Tin đang hiện khi lật. Tính từ giờ đồng hồ, nên title và mọi trang web lật cùng lúc.
    pub fn flip_index(&self, count: usize, now: i64) -> usize {
        let every = i64::from(self.seconds.max(1)) * 1000;
        match i64::try_from(count) {
            Ok(count) if count > 0 => now.div_euclid(every).rem_euclid(count) as usize,
            _ => 0,
        }
    }

    pub fn next_flip(&self, now: i64) -> i64 {
        let every = i64::from(self.seconds.max(1)) * 1000;
        every - now.rem_euclid(every)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(ticker: &Ticker) -> Vec<&str> {
        ticker.items.iter().map(|i| i.text.as_str()).collect()
    }

    #[test]
    fn edits_from_two_places_do_not_undo_each_other() {
        let mut ticker = Ticker::default();
        for text in ["Một", " Hai\n dòng ", "Ba"] {
            ticker
                .apply(TickerOrder::Add { text: text.into() })
                .unwrap();
        }
        assert_eq!(texts(&ticker), ["Một", "Hai dòng", "Ba"]);
        let ids: Vec<_> = ticker.items.iter().map(|i| i.id.clone()).collect();
        let edit = |id: &String, text: &str| TickerOrder::Edit {
            id: id.clone(),
            text: text.into(),
        };
        // Một máy sửa chữ trong khi máy kia dời đúng tin đó.
        ticker
            .apply(TickerOrder::Move {
                id: ids[2].clone(),
                to: 0,
            })
            .unwrap();
        ticker.apply(edit(&ids[2], "Ba mới")).unwrap();
        assert_eq!(texts(&ticker), ["Ba mới", "Một", "Hai dòng"]);
        ticker
            .apply(TickerOrder::Show {
                id: ids[0].clone(),
                on: false,
            })
            .unwrap();
        ticker
            .apply(TickerOrder::Move {
                id: ids[2].clone(),
                to: 99,
            })
            .unwrap();
        assert_eq!(ticker.lines("A 1–0 B"), ["Hai dòng", "Ba mới"]);
        ticker.apply(TickerOrder::Score { on: true }).unwrap();
        assert_eq!(ticker.lines("A 1–0 B"), ["A 1–0 B", "Hai dòng", "Ba mới"]);
        assert_eq!(ticker.lines(""), ["Hai dòng", "Ba mới"]);
        ticker
            .apply(TickerOrder::Remove { id: ids[1].clone() })
            .unwrap();
        assert_eq!(
            ticker.apply(edit(&ids[1], "x")),
            Err(TickerProblem::Missing)
        );
        assert_eq!(
            ticker.apply(edit(&ids[0], " \t")),
            Err(TickerProblem::Empty)
        );
        assert_eq!(texts(&ticker), ["Một", "Ba mới"]);
        // Bấm xuống hai lần thật nhanh là xuống hai chỗ, không bao giờ rơi khỏi danh sách.
        ticker
            .apply(TickerOrder::Add {
                text: "Cuối".into(),
            })
            .unwrap();
        for by in [1, 1, i32::MAX] {
            let id = ids[0].clone();
            ticker.apply(TickerOrder::Shift { id, by }).unwrap();
        }
        assert_eq!(texts(&ticker), ["Ba mới", "Cuối", "Một"]);
    }

    #[test]
    fn flips_in_step_with_the_clock() {
        let ticker = Ticker::default();
        assert_eq!(
            [0, 5999, 6000, 17_999, 18_000].map(|t| ticker.flip_index(3, t)),
            [0, 0, 1, 2, 0]
        );
        assert_eq!((ticker.next_flip(5999), ticker.next_flip(6000)), (1, 6000));
        assert_eq!(ticker.flip_index(0, 9999), 0);
    }
}
