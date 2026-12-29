use serde::{Deserialize, Serialize};
use ts_rs::TS;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Trễ quá mức này, ví dụ máy vừa ngủ dậy, thì coi như đã lỡ giờ.
const TOO_LATE: i64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Repeat {
    Once,
    Hourly,
    Daily,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Schedule {
    pub repeat: Repeat,
    /// Giây kể từ 00:00. Hằng giờ thì chỉ dùng phút và giây.
    pub at: u32,
}

impl Schedule {
    fn period(&self) -> i64 {
        match self.repeat {
            Repeat::Hourly => HOUR,
            Repeat::Once | Repeat::Daily => DAY,
        }
    }

    /// Lần tới giờ đầu tiên sau `now`. Giờ địa phương, tính bằng giây từ một nửa đêm bất kỳ.
    pub fn next(&self, now: i64) -> i64 {
        let period = self.period();
        let wait = (i64::from(self.at) - now).rem_euclid(period);
        now + if wait == 0 { period } else { wait }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fire {
    Start,
    Missed,
}

/// Một hẹn giờ đang chờ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub schedule: Schedule,
    pub next: i64,
}

impl Alarm {
    pub fn new(schedule: Schedule, now: i64) -> Self {
        Self {
            schedule,
            next: schedule.next(now),
        }
    }

    /// Gọi ít nhất mỗi giây. Trả về việc vừa xảy ra và hẹn giờ còn lại, nếu có.
    pub fn tick(self, now: i64) -> (Option<Fire>, Option<Self>) {
        // Đồng hồ máy vừa bị chỉnh lùi thì tính lại.
        if self.next - now > self.schedule.period() {
            return (None, Some(Self::new(self.schedule, now)));
        }
        if now < self.next {
            return (None, Some(self));
        }
        let fire = match now - self.next > TOO_LATE {
            true => Fire::Missed,
            false => Fire::Start,
        };
        let next = (self.schedule.repeat != Repeat::Once).then(|| Self::new(self.schedule, now));
        (Some(fire), next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENING: i64 = 23 * HOUR + 50 * 60;

    #[test]
    fn daily_alarm_crosses_midnight() {
        let schedule = Schedule {
            repeat: Repeat::Daily,
            at: 10 * 60,
        };
        let mut alarm = Alarm::new(schedule, EVENING);
        assert_eq!(alarm.next, DAY + 10 * 60);
        let mut fired = Vec::new();
        for now in EVENING..EVENING + 2 * DAY {
            let (fire, next) = alarm.tick(now);
            fired.extend(fire.map(|f| (f, now)));
            alarm = next.unwrap();
        }
        let at = |day| (Fire::Start, day * DAY + 10 * 60);
        assert_eq!(fired, [at(1), at(2)]);
    }

    #[test]
    fn hourly_uses_minutes_only_and_once_ends() {
        let hourly = Schedule {
            repeat: Repeat::Hourly,
            at: 19 * 3600 + 30 * 60,
        };
        assert_eq!(Alarm::new(hourly, EVENING).next, DAY + 30 * 60);
        // Hẹn đúng giờ hiện tại là hẹn lần sau, không phát ngay.
        assert_eq!(hourly.next(DAY + 30 * 60), DAY + 90 * 60);

        let once = Schedule {
            repeat: Repeat::Once,
            at: 60,
        };
        let alarm = Alarm::new(once, EVENING);
        assert_eq!(alarm.tick(DAY + 59), (None, Some(alarm)));
        assert_eq!(alarm.tick(DAY + 61), (Some(Fire::Start), None));
    }

    #[test]
    fn waking_up_late_does_not_start_the_show() {
        let daily = Schedule {
            repeat: Repeat::Daily,
            at: 0,
        };
        let (fire, next) = Alarm::new(daily, EVENING).tick(DAY + HOUR);
        assert_eq!(fire, Some(Fire::Missed));
        assert_eq!(next.unwrap().next, 2 * DAY);
        // Chỉnh đồng hồ lùi một ngày.
        let (fire, next) = Alarm::new(daily, EVENING + DAY).tick(EVENING);
        assert_eq!((fire, next.unwrap().next), (None, DAY));
    }
}
