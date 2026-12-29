//! Ai đang giữ trục nào của camera, và khi nào phải dừng.
//!
//! Nơi điều khiển không gửi "bắt đầu" rồi "dừng", mà gửi đi gửi lại toàn bộ những gì tay đang giữ.
//! Mỗi lần gửi chỉ giữ được trục trong [`LEASE`]. Không ai nhắc lại nữa thì trục tự dừng, dù mất
//! mạng, đóng cửa sổ hay rút tay cầm (BR-36).

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::Command;

/// Im lặng quá mức này thì coi như đã mất nguồn điều khiển. BR-36 cho 500 ms tính tới lúc lệnh
/// dừng rời máy, nên phải chừa phần cho bộ hẹn giờ của Windows và đường truyền.
pub const LEASE: Duration = Duration::from_millis(400);
/// Quên một nơi điều khiển đã im lặng lâu, để danh sách không dài mãi.
const FORGET: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    Pan,
    Tilt,
    Zoom,
    Focus,
}

pub const AXES: [Axis; 4] = [Axis::Pan, Axis::Tilt, Axis::Zoom, Axis::Focus];

/// Tất cả những gì một nơi điều khiển đang giữ, theo thứ tự của [`AXES`], mỗi trục −1 đến 1.
#[derive(Clone, Debug)]
pub struct Order<H> {
    pub holder: H,
    /// Tăng dần theo từng nơi. Mạng có thể đưa tin cũ tới sau tin dừng, tin đó phải bị bỏ.
    /// `None` là nơi gửi không đánh số.
    pub sequence: Option<u64>,
    pub values: [f32; 4],
    /// Máy tự lái theo hình nhận lúc này, không phải tay người. Khi đó:
    ///
    /// * hạn giữ tính từ lúc nhận hình chứ không từ lúc ra lệnh, nên hình cũ không lái được gì;
    /// * không bao giờ giành trục của người, còn người thì luôn giành được;
    /// * giá trị là phần tốc độ cao nhất của camera, tốc độ người dùng đặt chỉ là trần.
    pub auto: Option<Instant>,
}

struct Hold<H> {
    holder: H,
    value: f32,
    until: Instant,
    auto: bool,
}

struct Seen {
    sequence: Option<u64>,
    values: [f32; 4],
    /// Trục vừa bị ra lệnh dừng. Phải thả tay rồi giữ lại thì mới chạy tiếp.
    halted: [bool; 4],
    at: Instant,
}

pub struct Motion<H> {
    axes: [Option<Hold<H>>; 4],
    seen: HashMap<H, Seen>,
}

impl<H> Default for Motion<H> {
    fn default() -> Self {
        Self {
            axes: [None, None, None, None],
            seen: HashMap::new(),
        }
    }
}

/// Tốc độ gửi cho camera, theo nấc của VISCA. 0 là dừng.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Speeds {
    pub pan: i8,
    pub tilt: i8,
    pub zoom: i8,
    pub focus: i8,
}

impl<H: Clone + Eq + std::hash::Hash> Motion<H> {
    /// Nhận một tin. Trả `false` nếu tin đã cũ.
    pub fn apply(&mut self, order: &Order<H>, now: Instant) -> bool {
        let before = self.seen.get(&order.holder);
        if let (Some(new), Some(Some(old))) = (order.sequence, before.map(|s| s.sequence))
            && new <= old
        {
            return false;
        }
        let was = before.map_or([0.0; 4], |seen| seen.values);
        let mut halted = before.map_or([false; 4], |seen| seen.halted);
        let values = order.values.map(|v| match v.is_finite() {
            true => v.clamp(-1.0, 1.0),
            false => 0.0,
        });
        for (index, value) in values.into_iter().enumerate() {
            let slot = &mut self.axes[index];
            let mine = slot.as_ref().is_some_and(|h| h.holder == order.holder);
            if value == 0.0 {
                halted[index] = false;
                // Chỉ người đang giữ mới thả được.
                if mine {
                    *slot = None;
                }
                continue;
            }
            let taken = slot.as_ref().filter(|h| !mine && h.until > now);
            if let Some(seen) = order.auto {
                let until = seen.min(now) + LEASE;
                if taken.is_some_and(|other| !other.auto) {
                    continue;
                }
                *slot = (until > now).then(|| Hold {
                    holder: order.holder.clone(),
                    value,
                    until,
                    auto: true,
                });
                continue;
            }
            if halted[index] {
                continue;
            }
            // Người khác vừa giành trục này: tin nhắc lại của người cũ không giành lại. Máy tự lái
            // thì không tính là người.
            if taken.is_some_and(|other| !other.auto) && was[index] == value {
                continue;
            }
            *slot = Some(Hold {
                holder: order.holder.clone(),
                value,
                until: now + LEASE,
                auto: false,
            });
        }
        self.seen
            .retain(|holder, seen| *holder == order.holder || now < seen.at + FORGET);
        self.seen.insert(
            order.holder.clone(),
            Seen {
                // Tin không đánh số không xóa số đã biết.
                sequence: order
                    .sequence
                    .or(self.seen.get(&order.holder).and_then(|s| s.sequence)),
                values,
                halted,
                at: now,
            },
        );
        true
    }

    /// Dừng mọi trục, ai đang giữ cũng vậy. Tay còn đang giữ ở đâu đó cũng không chạy lại.
    pub fn stop(&mut self) {
        self.axes = [None, None, None, None];
        for seen in self.seen.values_mut() {
            seen.halted = seen.values.map(|value| value != 0.0);
        }
    }

    /// Thả những gì các nơi này đang giữ.
    pub fn release(&mut self, which: impl Fn(&H) -> bool) {
        for slot in &mut self.axes {
            if slot.as_ref().is_some_and(|hold| which(&hold.holder)) {
                *slot = None;
            }
        }
    }

    /// Bỏ các trục không còn ai nhắc lại. Trả về nơi vừa bị mất.
    pub fn expire(&mut self, now: Instant) -> Option<H> {
        let mut lost = None;
        for slot in &mut self.axes {
            if slot.as_ref().is_some_and(|hold| hold.until <= now) {
                lost = slot.take().map(|hold| hold.holder);
            }
        }
        lost
    }

    /// Lúc sớm nhất phải gọi lại [`Motion::expire`].
    pub fn next_expiry(&self) -> Option<Instant> {
        self.axes.iter().flatten().map(|hold| hold.until).min()
    }

    /// Người đang giữ, lấy trục đầu tiên có người.
    pub fn holder(&self) -> Option<&H> {
        self.axes.iter().flatten().map(|hold| &hold.holder).next()
    }

    pub fn moving(&self) -> bool {
        self.axes.iter().any(Option::is_some)
    }

    /// `limit` là tốc độ người dùng đặt cho camera, 1–100.
    pub fn speeds(&self, limit: u8) -> Speeds {
        let limit = f32::from(limit.clamp(1, 100)) / 100.0;
        let step = |index: usize, top: i8| match &self.axes[index] {
            None => 0,
            Some(hold) => {
                let part = match hold.auto {
                    true => hold.value.abs().min(limit),
                    false => hold.value.abs() * limit,
                };
                let step = part * f32::from(top);
                // Đang giữ thì luôn có chuyển động, dù chậm.
                (step.round().clamp(1.0, f32::from(top)) as i8) * hold.value.signum() as i8
            }
        };
        Speeds {
            pan: step(0, Command::PAN_TOP),
            tilt: step(1, Command::TILT_TOP),
            zoom: step(2, Command::LENS_TOP),
            focus: step(3, Command::LENS_TOP),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(holder: &'static str, sequence: u64, values: [f32; 4]) -> Order<&'static str> {
        Order {
            holder,
            sequence: Some(sequence),
            values,
            auto: None,
        }
    }
    fn auto(values: [f32; 4], seen: Instant) -> Order<&'static str> {
        Order {
            holder: "tự bám",
            sequence: None,
            values,
            auto: Some(seen),
        }
    }
    const STILL: [f32; 4] = [0.0; 4];
    const RIGHT: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
    const LEFT: [f32; 4] = [-1.0, 0.0, 0.0, 0.0];

    #[test]
    fn silence_stops_the_camera_within_the_limit() {
        assert!(LEASE < Duration::from_millis(500));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut motion = Motion::default();
        for beat in 0..10 {
            motion.apply(&order("ipad", beat, RIGHT), at(beat * 120));
            assert_eq!(motion.expire(at(beat * 120 + 119)), None);
        }
        assert_eq!(motion.speeds(100).pan, 24);
        assert_eq!(motion.next_expiry(), Some(at(9 * 120 + 400)));
        assert_eq!(motion.expire(at(9 * 120 + 399)), None);
        assert_eq!(motion.expire(at(9 * 120 + 400)), Some("ipad"));
        assert_eq!(motion.speeds(100), Speeds::default());
        assert!(!motion.moving() && motion.next_expiry().is_none());
    }

    #[test]
    fn a_late_message_cannot_restart_a_stopped_camera() {
        let now = Instant::now();
        let mut motion = Motion::default();
        assert!(motion.apply(&order("ipad", 1, RIGHT), now));
        assert!(motion.apply(&order("ipad", 4, STILL), now));
        for late in [2, 3, 4] {
            assert!(!motion.apply(&order("ipad", late, RIGHT), now));
        }
        assert!(!motion.moving());
        assert!(motion.apply(&order("ipad", 5, LEFT), now));
        assert_eq!(motion.speeds(100).pan, -24);
    }

    #[test]
    fn two_people_do_not_fight_over_one_axis() {
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.apply(&order("app", 1, RIGHT), now);
        motion.apply(&order("ipad", 1, LEFT), now);
        // Tin nhắc lại của app không giật lại trục, và app thả tay cũng không dừng máy của ipad.
        motion.apply(&order("app", 2, RIGHT), now);
        assert_eq!(motion.speeds(100).pan, -24);
        motion.apply(&order("app", 3, STILL), now);
        assert_eq!(motion.speeds(100).pan, -24);
        // Hai người giữ hai trục khác nhau thì cả hai cùng chạy.
        motion.apply(&order("app", 4, [0.0, 0.0, 0.5, 0.0]), now);
        assert_eq!((motion.speeds(100).pan, motion.speeds(100).zoom), (-24, 4));
        motion.release(|holder| *holder == "ipad");
        assert_eq!((motion.speeds(100).pan, motion.speeds(100).zoom), (0, 4));
        // Có người bấm dừng: tay app còn giữ cũng không chạy lại, cho tới khi thả ra.
        motion.stop();
        motion.apply(&order("app", 5, [0.0, 0.0, 0.7, 0.0]), now);
        assert!(!motion.moving());
        motion.apply(&order("app", 6, STILL), now);
        motion.apply(&order("app", 7, [0.0, 0.0, 0.7, 0.0]), now);
        assert!(motion.moving());
    }

    /// Tự bám nhắc lại đều đặn cũng không giữ được camera quá hạn của khung hình.
    #[test]
    fn an_old_picture_cannot_steer_however_often_it_is_repeated() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut motion = Motion::default();
        for ms in (0..400).step_by(50) {
            motion.apply(&auto(RIGHT, start), at(ms));
            assert!(motion.moving(), "{ms}");
            assert_eq!(motion.next_expiry(), Some(at(400)));
        }
        assert_eq!(motion.expire(at(400)), Some("tự bám"));
        motion.apply(&auto(RIGHT, start), at(401));
        assert!(!motion.moving());
        // Thời điểm ở tương lai không kéo dài thêm hạn.
        motion.apply(&auto(RIGHT, at(9000)), at(500));
        assert_eq!(motion.next_expiry(), Some(at(900)));
    }

    #[test]
    fn a_hand_always_beats_the_machine() {
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.apply(&auto(RIGHT, now), now);
        motion.apply(&order("app", 1, LEFT), now);
        assert_eq!(motion.speeds(100).pan, -24);
        // Tự bám đổi tốc độ liên tục vẫn không giành lại được.
        for step in 1..9u8 {
            let values = [f32::from(step) / 10.0, 0.0, 0.0, 0.0];
            motion.apply(&auto(values, now), now);
            assert_eq!(motion.speeds(100).pan, -24);
        }
        // Tin của người bị trễ quá hạn rồi tới: vẫn giành lại được trục từ tự bám.
        let later = now + LEASE;
        motion.expire(later);
        motion.apply(&auto(RIGHT, later), later);
        motion.apply(&order("app", 2, LEFT), later);
        assert_eq!(motion.speeds(100).pan, -24);
        // Người bấm Dừng thì tự bám không bị khóa mãi: nghỉ bao lâu do nơi khác quyết định.
        motion.stop();
        motion.apply(&auto(RIGHT, later), later);
        assert_eq!(motion.speeds(100).pan, 24);
    }

    #[test]
    fn the_speed_setting_only_caps_the_machine() {
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.apply(&auto([0.25, 0.0, 0.0, 0.0], now), now);
        assert_eq!(
            [100, 50, 25, 10].map(|limit| motion.speeds(limit).pan),
            [6, 6, 6, 2]
        );
    }

    #[test]
    fn speed_limit_scales_but_never_stalls() {
        let now = Instant::now();
        let mut motion = Motion::default();
        motion.apply(&order("app", 1, [0.01, -1.0, 1.0, -0.5]), now);
        assert_eq!(
            motion.speeds(50),
            Speeds {
                pan: 1,
                tilt: -10,
                zoom: 4,
                focus: -2
            }
        );
        assert_eq!(motion.speeds(0).tilt, -1);
        motion.apply(&order("app", 2, [f32::NAN, 9.0, 0.0, 0.0]), now);
        assert_eq!((motion.speeds(100).pan, motion.speeds(100).tilt), (0, 20));
    }
}
