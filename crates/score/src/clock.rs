//! Đồng hồ trận đấu (FR-61). Thời gian là mili giây Unix do nơi gọi đưa vào, để tắt mở app giữa
//! trận thì đồng hồ đang chạy vẫn đúng.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Số lớn nhất hiện được: 999:59.
const MAX: i64 = 59_999_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clock {
    /// Số đang hiện lúc `since`, hoặc lúc dừng.
    pub shown_ms: i64,
    /// Chạy từ lúc này. `None` là đang dừng.
    pub since: Option<i64>,
    pub down: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClockOrder {
    Start,
    Stop,
    Toggle,
    /// Về đầu hiệp.
    Reset,
}

impl Clock {
    pub fn new(shown_ms: i64, down: bool) -> Self {
        Self {
            shown_ms: shown_ms.clamp(0, MAX),
            since: None,
            down,
        }
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// Số đang hiện, tính bằng mili giây.
    pub fn read(&self, now: i64) -> i64 {
        let passed = self.since.map_or(0, |since| (now - since).max(0));
        let shown = match self.down {
            true => self.shown_ms - passed,
            false => self.shown_ms + passed,
        };
        shown.clamp(0, MAX)
    }

    /// Giây như trên bảng: đếm xuống thì còn 0,4 giây vẫn là 1, đếm lên thì chưa đủ giây chưa tính.
    pub fn seconds(&self, now: i64) -> u32 {
        let shown = self.read(now);
        let seconds = if self.down {
            (shown + 999) / 1000
        } else {
            shown / 1000
        };
        seconds as u32
    }

    /// Hết giờ thì tự dừng ở 0. Trả `true` nếu vừa dừng.
    pub fn settle(&mut self, now: i64) -> bool {
        let over = self.running() && self.down && self.read(now) == 0;
        if over {
            self.stop(now);
        }
        over
    }

    /// Bao lâu nữa thì số trên bảng đổi. `None` khi đang dừng.
    pub fn next_change(&self, now: i64) -> Option<i64> {
        self.since?;
        let shown = self.read(now);
        let left = match self.down {
            // 5000 vẫn là 5 giây, 4999 cũng là 5, tới 4000 thì thành 4.
            true => (shown - 1).rem_euclid(1000) + 1,
            false => 1000 - shown.rem_euclid(1000),
        };
        Some(left)
    }

    pub fn start(&mut self, now: i64) {
        // Hết giờ rồi thì không có gì để chạy.
        if !self.running() && !(self.down && self.shown_ms == 0) {
            self.since = Some(now);
        }
    }

    pub fn stop(&mut self, now: i64) {
        self.shown_ms = self.read(now);
        self.since = None;
    }

    /// Đặt số đang hiện. Đang chạy thì chạy tiếp từ đó.
    pub fn set(&mut self, shown_ms: i64, now: i64) {
        self.shown_ms = shown_ms.clamp(0, MAX);
        if self.running() {
            self.since = Some(now);
        }
    }

    pub fn adjust(&mut self, by_ms: i64, now: i64) {
        self.set(self.read(now).saturating_add(by_ms), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_stops_at_zero_and_reads_like_a_scoreboard() {
        let mut clock = Clock::new(600_000, true);
        assert_eq!((clock.seconds(50), clock.next_change(50)), (600, None));
        clock.start(1000);
        assert_eq!(clock.seconds(1000), 600);
        assert_eq!(clock.seconds(1999), 600);
        assert_eq!(clock.next_change(1000), Some(1000));
        assert_eq!(clock.seconds(2000), 599);
        assert_eq!(clock.next_change(2400), Some(600));
        assert_eq!(clock.seconds(600_600), 1, "còn 0,4 giây vẫn là 1");
        assert!(!clock.settle(600_999));
        assert!(clock.settle(601_000));
        assert!(!clock.running() && clock.seconds(9_999_999) == 0);
        clock.start(700_000);
        assert!(!clock.running(), "hết giờ thì bấm chạy cũng không chạy");
    }

    #[test]
    fn counts_up_and_adjusts_while_running() {
        let mut clock = Clock::new(45 * 60_000, false);
        clock.start(0);
        assert_eq!(clock.seconds(999), 2700);
        assert_eq!(clock.next_change(999), Some(1));
        assert_eq!(clock.seconds(1000), 2701);
        clock.adjust(-60_000, 1000);
        assert_eq!((clock.seconds(1000), clock.seconds(3000)), (2641, 2643));
        clock.adjust(1000, 3000);
        clock.stop(3500);
        assert_eq!(clock.seconds(90_000), 2644);
        clock.adjust(-99_999_999, 0);
        assert_eq!(clock.seconds(0), 0);
        // Đồng hồ máy bị lùi lại thì số trên bảng không nhảy lùi quá lúc bấm chạy.
        clock.start(10_000);
        assert_eq!(clock.seconds(5000), 0);
    }
}
