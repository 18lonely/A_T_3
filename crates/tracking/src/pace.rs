//! Khung hình từ luồng video trễ thêm bao nhiêu so với lúc thông suốt.
//!
//! Khi mạng nghẽn hoặc app bị treo rồi chạy lại, các khung đang xếp hàng tới dồn dập: vừa nhận nhưng đã
//! cũ. So thời điểm trong video với khung tới nhanh nhất gần đây thì biết trễ.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Nhớ khung nhanh nhất trong khoảng này, để đồng hồ camera lệch dần không bị tính là trễ.
const WINDOW: Duration = Duration::from_secs(30);

/// Hai khung liền nhau không thể cách nhau quá mức này, kể cả khi đồng hồ chạy lùi.
const JUMP: u16 = 5000;

pub struct Pace {
    start: Instant,
    /// Thời điểm trong video của khung trước, dạng gốc và dạng đã cộng dồn, mili giây.
    last: Option<(u16, u64)>,
    /// Lúc nhận, và độ lệch giữa lúc nhận với thời điểm trong video, tính bằng giây.
    recent: VecDeque<(Instant, f64)>,
}

impl Pace {
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            last: None,
            recent: VecDeque::new(),
        }
    }

    /// Ghi nhận khung kế tiếp. `stamp` là thời điểm trong video, mili giây, quay về 0 sau 65536. Trả về
    /// độ trễ thêm của khung.
    pub fn next(&mut self, stamp: u16, arrived: Instant) -> Duration {
        let media = self.last.map_or(0, |(old, sum)| {
            let step = stamp.wrapping_sub(old);
            if step > JUMP {
                // Camera chỉnh lại đồng hồ, nên không so với các khung cũ được nữa.
                self.recent.clear();
            }
            sum + u64::from(step)
        });
        self.last = Some((stamp, media));
        let media = media as f64 / 1000.0;
        let shift = arrived.saturating_duration_since(self.start).as_secs_f64() - media;
        while self
            .recent
            .front()
            .is_some_and(|(at, _)| *at + WINDOW < arrived)
        {
            self.recent.pop_front();
        }
        self.recent.push_back((arrived, shift));
        let best = self.recent.iter().map(|(_, shift)| *shift);
        let best = best.fold(f64::INFINITY, f64::min);
        Duration::from_secs_f64((shift - best).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backlog_is_old_even_though_it_just_arrived() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut pace = Pace::new(start);
        for frame in 0..20 {
            // Nhịp đều, xê dịch 15 ms.
            let late = pace.next(frame as u16 * 200, at(500 + frame * 200 + frame % 3 * 15));
            assert!(late < Duration::from_millis(40), "{late:?}");
        }
        // Đứng hai giây, rồi mười khung cũ tới cùng lúc.
        let mut late = Vec::new();
        for frame in 20..35 {
            let own = 500 + frame * 200;
            late.push(
                pace.next(frame as u16 * 200, at(own.max(6_300 + frame)))
                    .as_millis(),
            );
        }
        assert!(late[0] > 1700, "{late:?}");
        assert!(late[5] > 700, "{late:?}");
        assert!(late[14] < 40, "hết dồn thì hình lại mới: {late:?}");
    }

    #[test]
    fn a_missing_frame_or_a_reset_clock_is_not_delay() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        for frame in (0..100u64).filter(|frame| frame % 7 != 3) {
            let late = pace.next(
                (frame * 67) as u16,
                start + Duration::from_millis(frame * 67),
            );
            assert_eq!(late.as_millis(), 0, "khung {frame}");
        }
        for frame in 100..120u64 {
            let late = pace.next(
                (frame * 67 - 6000) as u16,
                start + Duration::from_millis(frame * 67),
            );
            assert_eq!(late.as_millis(), 0, "khung {frame}");
        }
    }

    #[test]
    fn a_slow_clock_is_not_mistaken_for_delay() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        // Đồng hồ camera chậm 0,02 phần trăm, chạy một giờ.
        let mut worst = Duration::ZERO;
        for frame in 0..18_000u64 {
            let at = start + Duration::from_micros(frame * 200_040);
            worst = worst.max(pace.next((frame * 200) as u16, at));
        }
        assert!(worst < Duration::from_millis(10), "{worst:?}");
    }
}
