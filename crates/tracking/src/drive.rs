//! Đổi độ lệch của khuôn mặt thành tốc độ quay, sao cho không giật và không dao động (R6).
//!
//! Hình luôn tới muộn, và app không biết camera đang zoom bao nhiêu: cùng một tốc độ quay, zoom gần
//! thì hình trôi nhanh gấp hàng chục lần zoom xa. Vì vậy:
//!
//! * trừ đi phần camera đã quay mà hình chưa kịp cho thấy, để không quay quá;
//! * so hình đã trôi với tốc độ đã gửi để biết camera nhạy tới đâu. Bắt đầu dè dặt, thấy hình trôi
//!   nhanh hoặc quay quá thì giảm, đuổi mãi không kịp thì tăng;
//! * có vùng chết ở giữa: ra khỏi vùng rộng mới bắt đầu quay, vào tới vùng hẹp mới thôi.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Giới hạn tốc độ và gia tốc, theo phần tốc độ cao nhất của camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub top: f32,
    /// Mỗi giây được đổi tốc độ chừng này. Phanh cũng theo mức này.
    pub push: f32,
}

impl Limits {
    /// Đang lên sóng.
    pub const GENTLE: Self = Self {
        top: 0.3,
        push: 0.5,
    };
    /// Không lên sóng, hoặc người dùng chọn bám bình thường cả khi lên sóng.
    pub const NORMAL: Self = Self {
        top: 0.5,
        push: 1.2,
    };
}

/// Khép lại chừng này phần độ lệch mỗi giây.
const CLOSE: f32 = 1.1;
/// Từ lúc camera đổi tốc độ tới lúc app nhận được hình cho thấy điều đó, chưa tính tuổi của khung.
const LAG: Duration = Duration::from_millis(250);
/// Nhớ các tốc độ đã gửi trong khoảng này.
const MEMORY: Duration = Duration::from_millis(1200);
/// Đổi phía trong khoảng này sau khi còn đang quay thì là quay quá, không phải người đi ngược lại.
const RECENT: Duration = Duration::from_millis(1500);
/// Độ nhạy lúc đầu, và khoảng cho phép.
const FIRST_GAIN: f32 = 0.35;
const LEAST_GAIN: f32 = 0.04;
const MOST_GAIN: f32 = 3.0;
/// Người tự đi được chừng này phần khung mỗi giây. Hình trôi trong mức này thì có thể do người đi, không
/// phải do camera quay nhanh.
const WALK: f32 = 0.18;
/// So hình đã trôi trong khoảng này.
const WINDOW: Duration = Duration::from_millis(1000);
/// Dưới nấc nhỏ nhất của VISCA (1/24) thì coi như đứng yên.
const STILL: f32 = 0.02;
/// Chậm nhất khi còn đang quay, được làm tròn thành nấc nhỏ nhất.
const CREEP: f32 = 0.025;

struct Axis {
    /// Tốc độ cao nhất làm hình trôi mấy khung mỗi giây, khi độ nhạy là 1.
    reach: f32,
    inner: f32,
    outer: f32,
    /// Độ nhạy, học dần. 1 là cảnh rộng.
    gain: f32,
    /// Vùng chết rộng ra bao nhiêu lần.
    zone: f32,
    /// Độ lệch đo được, và lúc nhận hình.
    error: Option<(f32, Instant)>,
    speed: f32,
    busy: bool,
    sent: VecDeque<(Instant, f32)>,
    /// Phía vừa quay tới, và lần cuối còn quay.
    pushed: Option<(f32, Instant)>,
    /// Lệch cùng một phía từ lúc nào.
    chasing: Option<Instant>,
    /// Các lần đo gần đây: lúc nhận, camera đã quay tới đâu theo lệnh, và độ lệch.
    marks: VecDeque<(Instant, f32, f32)>,
    /// Tổng quãng đã ra lệnh quay của những gì không còn trong `sent`.
    travelled: f32,
}

impl Axis {
    fn new(reach: f32, inner: f32, outer: f32) -> Self {
        Self {
            reach,
            inner,
            outer,
            gain: FIRST_GAIN,
            zone: 1.0,
            error: None,
            speed: 0.0,
            busy: false,
            sent: VecDeque::new(),
            pushed: None,
            chasing: None,
            marks: VecDeque::new(),
            travelled: 0.0,
        }
    }

    /// Hình trôi mấy khung mỗi giây ở tốc độ cao nhất, theo những gì đã học được.
    fn pull(&self) -> f32 {
        self.reach / self.gain
    }

    fn edges(&self) -> (f32, f32) {
        (self.inner * self.zone.sqrt(), self.outer * self.zone)
    }

    fn aim(&mut self, error: f32, at: Instant) {
        let (inner, outer) = self.edges();
        let raw = error;
        // Lọc nhiễu của bộ nhận diện.
        let error = match self.error {
            Some((old, _)) => 0.7 * error + 0.3 * old,
            None => error,
        };
        self.error = Some((error, at));
        let seen = self.pull_seen(raw, at);
        if let Some((_, sure)) = seen
            && sure > 1.25 * self.pull()
        {
            let less = (self.pull() / sure).powf(0.6).max(0.4);
            self.gain = (self.gain * less).max(LEAST_GAIN);
        }
        if let Some((side, last)) = self.pushed
            && error * side < 0.0
            && error.abs() > inner
        {
            self.pushed = None;
            if at.saturating_duration_since(last) < RECENT {
                self.gain = (self.gain * 0.6).max(LEAST_GAIN);
                self.zone = (self.zone * 1.15).min(2.2);
                self.chasing = None;
            }
        }
        if self.busy && error.abs() > outer {
            let since = *self.chasing.get_or_insert(at);
            let slow = seen.is_some_and(|(seen, _)| seen < 0.8 * self.pull());
            if slow && at.saturating_duration_since(since) > Duration::from_millis(500) {
                self.gain = (self.gain * 1.15).min(MOST_GAIN);
            }
        } else {
            self.chasing = None;
            self.zone = (self.zone * 0.999).max(1.0);
        }
    }

    /// Hình thật sự trôi mấy khung mỗi giây ở tốc độ cao nhất, nếu camera vừa quay đủ xa để đo. Số thứ
    /// hai là phần chắc chắn do camera, đã trừ phần người có thể tự đi.
    fn pull_seen(&mut self, error: f32, at: Instant) -> Option<(f32, f32)> {
        let place = self.travelled_until(at.checked_sub(LAG).unwrap_or(at));
        while self.marks.front().is_some_and(|m| m.0 + WINDOW < at) {
            self.marks.pop_front();
        }
        self.marks.push_back((at, place, error));
        let (since, place_then, error_then) = *self.marks.front()?;
        let (turned, moved) = (place - place_then, error_then - error);
        // Quay ít mà hình trôi nhiều thì chính là dấu hiệu zoom gần, nên không đòi quay đủ xa.
        let enough =
            turned.abs() * self.pull() > 0.04 || (turned.abs() > 0.002 && moved.abs() > 0.08);
        let walked = WALK * at.saturating_duration_since(since).as_secs_f32();
        enough.then(|| {
            let seen = (moved / turned).max(0.0);
            (seen, seen - walked / turned.abs())
        })
    }

    fn travelled_until(&self, until: Instant) -> f32 {
        let mut sum = self.travelled;
        for (index, (at, speed)) in self.sent.iter().enumerate() {
            let end = self.sent.get(index + 1).map_or(until, |(next, _)| *next);
            sum += speed * end.min(until).saturating_duration_since(*at).as_secs_f32();
        }
        sum
    }

    /// Phần hình sẽ trôi nốt do các tốc độ đã gửi mà khung mới nhất chưa cho thấy.
    fn under_way(&self, taken: Instant, now: Instant) -> f32 {
        let from = taken.checked_sub(LAG).unwrap_or(taken);
        let mut sum = 0.0;
        for (index, (at, speed)) in self.sent.iter().enumerate() {
            let end = self.sent.get(index + 1).map_or(now, |(next, _)| *next);
            let begin = (*at).max(from);
            sum += speed * end.saturating_duration_since(begin).as_secs_f32();
        }
        sum * self.pull()
    }

    fn step(&mut self, limits: Limits, cap: f32, passed: f32, now: Instant) -> f32 {
        let (inner, outer) = self.edges();
        let want = match self.error {
            None => 0.0,
            Some((error, taken)) => {
                let ahead = error - self.under_way(taken, now);
                if !self.busy {
                    self.busy = error.abs() > outer && ahead * error > 0.0 && ahead.abs() > inner;
                } else if ahead.abs() < inner || ahead * error < 0.0 {
                    self.busy = false;
                }
                match self.busy {
                    true => {
                        let far = ahead.abs() - 0.5 * inner;
                        // Còn ở ngoài vùng chết thì ít nhất cũng phải nhích, kẻo đứng mãi ở đó.
                        (far * CLOSE / self.pull()).max(CREEP).copysign(ahead)
                    }
                    false => 0.0,
                }
            }
        };
        let top = limits.top * cap;
        let most = limits.push * passed;
        let want = want.clamp(-top, top);
        let next = self.speed + (want - self.speed).clamp(-most, most);
        // Hình sắp quá cũ thì phải chậm lại đúng hạn, dù vượt giới hạn gia tốc.
        self.speed = match cap < 1.0 {
            true => next.clamp(-top, top),
            false => next,
        };
        let out = match self.speed.abs() < STILL {
            true => 0.0,
            false => self.speed,
        };
        if out != 0.0 {
            self.pushed = Some((out.signum(), now));
        }
        self.note(out, now);
        out
    }

    fn note(&mut self, speed: f32, now: Instant) {
        if self.sent.back().is_none_or(|(_, last)| *last != speed) {
            self.sent.push_back((now, speed));
        }
        while self.sent.len() > 1 && self.sent[1].0 + MEMORY < now {
            let (from, speed) = self.sent.pop_front().expect("vừa đếm");
            let length = self.sent[0].0.saturating_duration_since(from);
            self.travelled += speed * length.as_secs_f32();
        }
    }

    fn rest(&mut self) {
        self.marks.clear();
        self.error = None;
        self.busy = false;
        self.chasing = None;
    }

    fn halt(&mut self, now: Instant) {
        self.rest();
        self.speed = 0.0;
        self.pushed = None;
        self.note(0.0, now);
    }
}

/// Lái pan và tilt. Độ nhạy đã học được giữ lại qua các lần mất mặt.
pub struct Drive {
    pan: Axis,
    tilt: Axis,
    last: Option<Instant>,
    /// Camera qua vMix chỉ nhận một tốc độ chung cho cả hai trục.
    single: bool,
}

impl Drive {
    pub fn new(single: bool) -> Self {
        Self {
            // Camera thường gặp: pan 100 độ/giây, tilt 80 độ/giây, cảnh rộng 60×34 độ.
            pan: Axis::new(1.7, 0.04, 0.09),
            tilt: Axis::new(2.4, 0.06, 0.12),
            last: None,
            single,
        }
    }

    /// Khuôn mặt lệch khỏi tâm bao nhiêu, theo khung nhận lúc `at`. Sang phải và lên trên là dương.
    pub fn aim(&mut self, pan: f32, tilt: f32, at: Instant) {
        self.pan.aim(pan, at);
        self.tilt.aim(tilt, at);
    }

    /// Không còn gì để nhắm: chậm dần rồi dừng.
    pub fn rest(&mut self) {
        self.pan.rest();
        self.tilt.rest();
    }

    /// Đứng ngay, vì người khác đã giành camera.
    pub fn halt(&mut self, now: Instant) {
        self.pan.halt(now);
        self.tilt.halt(now);
        self.last = None;
    }

    /// Hình phải trôi ít nhất mấy phần khung giữa hai lần chụp này, theo những gì đã ra lệnh. Tính như
    /// đang zoom xa nhất, và camera có thể làm theo ngay hoặc muộn hơn thường lệ một chút.
    pub fn owed(&self, from: Instant, to: Instant) -> f32 {
        let late = [0, 250, 350].map(Duration::from_millis);
        let least = late.map(|late| {
            let shift = |axis: &Axis| {
                let at =
                    |time: Instant| axis.travelled_until(time.checked_sub(late).unwrap_or(time));
                (at(to) - at(from)).abs() * axis.reach
            };
            shift(&self.pan).max(shift(&self.tilt))
        });
        least.into_iter().fold(f32::INFINITY, f32::min)
    }

    /// Tốc độ lúc này, −1 đến 1. `cap` dưới 1 khi hình sắp quá cũ.
    pub fn step(&mut self, limits: Limits, cap: f32, now: Instant) -> [f32; 2] {
        let passed = self.last.replace(now).map_or(0.05, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.1)
        });
        let pan = self.pan.step(limits, cap, passed, now);
        let tilt = self.tilt.step(limits, cap, passed, now);
        if self.single {
            // Trục chậm hơn hẳn sẽ bị kéo theo tốc độ của trục kia, nên đợi tới lượt.
            let (x, y) = (pan.abs(), tilt.abs());
            if x > 0.0 && y > 0.0 && x.min(y) < 0.7 * x.max(y) {
                let slow = match x < y {
                    true => &mut self.pan,
                    false => &mut self.tilt,
                };
                slow.speed = 0.0;
                slow.note(0.0, now);
                return match x < y {
                    true => [0.0, tilt],
                    false => [pan, 0.0],
                };
            }
        }
        [pan, tilt]
    }
}
