//! Trường quay ảo khép kín cho kiểm thử: camera quay thì khuôn mặt trong hình dịch theo, có độ trễ,
//! quán tính và nhiễu. Mọi khuôn mặt đều là hình vẽ, không dùng ảnh người thật.
//!
//! Góc tính bằng độ: sang phải và lên trên là dương.

mod draw;

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Bước tính chuyển động.
const STEP: Duration = Duration::from_millis(5);
/// Động cơ cần chừng này để theo kịp tốc độ mới, tính bằng giây.
const MOTOR: f64 = 0.08;
/// Tốc độ khi tự về Home hay preset, độ mỗi giây.
const TRAVEL: f64 = 40.0;
/// Nhớ vị trí cũ chừng này, để vẽ hình trễ.
const MEMORY: Duration = Duration::from_secs(3);

/// Người trong trường quay đi thế nào.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    Stand,
    /// Qua lại hai bên chỗ đứng: đi xa bao nhiêu độ, mỗi vòng bao nhiêu giây.
    Pace {
        reach: f64,
        seconds: f64,
    },
    /// Đi một mạch tới góc này rồi đứng lại.
    Go {
        to: f64,
        speed: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Person {
    pub pan: f64,
    pub tilt: f64,
    /// Chiều cao khuôn mặt, độ.
    pub size: f64,
    pub walk: Walk,
    since: Instant,
    /// Quay mặt đi thì không thấy khuôn mặt.
    pub hidden: bool,
}

impl Person {
    pub fn new(pan: f64, tilt: f64) -> Self {
        Self {
            pan,
            tilt,
            size: 9.0,
            walk: Walk::Stand,
            since: Instant::now(),
            hidden: false,
        }
    }

    pub fn walking(self, walk: Walk) -> Self {
        Self {
            walk,
            since: Instant::now(),
            ..self
        }
    }

    pub fn at(&self, now: Instant) -> f64 {
        let t = now.saturating_duration_since(self.since).as_secs_f64();
        match self.walk {
            Walk::Stand => self.pan,
            Walk::Pace { reach, seconds } => {
                self.pan + reach * (t * std::f64::consts::TAU / seconds).sin()
            }
            Walk::Go { to, speed } => {
                let gone = (speed * t).min((to - self.pan).abs());
                self.pan + gone.copysign(to - self.pan)
            }
        }
    }
}

/// Đầu quay của một camera. Tốc độ nhận theo phần tốc độ cao nhất, −1 đến 1.
pub struct Head {
    pan: f64,
    tilt: f64,
    speed: [f64; 2],
    wanted: [f64; 2],
    /// Đang tự về đây.
    going: Option<[f64; 2]>,
    /// Vị trí Home.
    home: [f64; 2],
    now: Instant,
    past: VecDeque<(Instant, f64, f64)>,
    /// Mọi lần đổi lệnh tốc độ, để đo độ giật.
    pub orders: Vec<(Instant, [f64; 2])>,
    /// Góc nhìn ngang. Nhỏ là zoom gần.
    pub view: f64,
    /// Tốc độ cao nhất, độ mỗi giây.
    pub top: [f64; 2],
    /// Từ lúc chụp tới lúc hình rời camera.
    pub delay: Duration,
}

impl Default for Head {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            pan: 0.0,
            tilt: 0.0,
            speed: [0.0; 2],
            wanted: [0.0; 2],
            going: None,
            home: [0.0; 2],
            now,
            past: VecDeque::from([(now, 0.0, 0.0)]),
            orders: Vec::new(),
            view: 60.0,
            top: [100.0, 80.0],
            delay: Duration::from_millis(120),
        }
    }
}

impl Head {
    fn advance(&mut self, now: Instant) {
        let step = STEP.as_secs_f64();
        while self.now + STEP <= now {
            self.now += STEP;
            match self.going {
                Some([pan, tilt]) => {
                    self.speed = [0.0; 2];
                    let far = [pan - self.pan, tilt - self.tilt];
                    let near = |d: f64| d.clamp(-TRAVEL * step, TRAVEL * step);
                    self.pan += near(far[0]);
                    self.tilt += near(far[1]);
                    if far.iter().all(|d| d.abs() < 1e-6) {
                        self.going = None;
                    }
                }
                None => {
                    for axis in 0..2 {
                        let gap = self.wanted[axis] - self.speed[axis];
                        self.speed[axis] += gap * step / MOTOR;
                    }
                    self.pan += self.speed[0] * self.top[0] * step;
                    self.tilt += self.speed[1] * self.top[1] * step;
                    self.tilt = self.tilt.clamp(-30.0, 90.0);
                }
            }
            self.past.push_back((self.now, self.pan, self.tilt));
            if self.past.front().is_some_and(|p| p.0 + MEMORY < self.now) {
                self.past.pop_front();
            }
        }
    }

    /// Lệnh quay. Như camera thật, lệnh quay hay dừng cắt ngang việc đang tự về Home.
    pub fn drive(&mut self, pan: f64, tilt: f64) {
        let now = Instant::now();
        self.advance(now);
        self.going = None;
        self.wanted = [pan, tilt];
        self.orders.push((now, self.wanted));
    }

    /// Về một vị trí đã lưu.
    pub fn go(&mut self, pan: f64, tilt: f64) {
        self.advance(Instant::now());
        self.wanted = [0.0; 2];
        self.going = Some([pan, tilt]);
    }

    pub fn go_home(&mut self) {
        let [pan, tilt] = self.home;
        self.go(pan, tilt);
    }

    /// Đặt ngay vào vị trí này.
    pub fn place(&mut self, pan: f64, tilt: f64) {
        self.advance(Instant::now());
        (self.pan, self.tilt, self.going) = (pan, tilt, None);
    }

    pub fn aim(&mut self) -> [f64; 2] {
        self.advance(Instant::now());
        [self.pan, self.tilt]
    }

    pub fn travelling(&mut self) -> bool {
        self.advance(Instant::now());
        self.going.is_some()
    }

    fn aim_at(&mut self, at: Instant) -> [f64; 2] {
        self.advance(Instant::now());
        let past = self.past.iter().rev().find(|p| p.0 <= at);
        let (_, pan, tilt) = *past.or(self.past.front()).expect("luôn có một vị trí");
        [pan, tilt]
    }

    /// Người này đang lệch khỏi tâm khung bao nhiêu, theo phần của khung: phải và lên là dương.
    pub fn offset(&mut self, person: &Person) -> [f64; 2] {
        let now = Instant::now();
        let [pan, tilt] = self.aim();
        [
            (person.at(now) - pan) / self.view,
            (person.tilt - tilt) / (self.view * 9.0 / 16.0),
        ]
    }

    /// Chụp cảnh như camera thấy lúc này, trừ đi độ trễ. `take` đổi thì nhiễu đổi.
    pub fn picture(&mut self, people: &[Person], width: u32, take: u32) -> Vec<u8> {
        let at = Instant::now().checked_sub(self.delay).unwrap_or(self.now);
        let [pan, tilt] = self.aim_at(at);
        draw::scene(people, at, [pan, tilt], self.view, width, take)
    }
}

/// Độ giật của những gì đã ra lệnh trong khoảng thời gian này.
#[derive(Clone, Copy, Debug, Default)]
pub struct Jerk {
    /// Tốc độ cao nhất, theo phần tốc độ cao nhất của camera.
    pub fastest: f64,
    /// Thay đổi lớn nhất trong một lệnh.
    pub step: f64,
    /// Thay đổi lớn nhất trong mọi khoảng 250 ms, đổi ra mỗi giây.
    pub hardest: f64,
    /// Số lần đổi chiều pan.
    pub turns: u32,
    pub orders: usize,
}

pub fn jerk(orders: &[(Instant, [f64; 2])], since: Instant) -> Jerk {
    let mut jerk = Jerk::default();
    let window = Duration::from_millis(250);
    let mut side = 0.0;
    for (index, (at, now)) in orders.iter().enumerate() {
        if *at < since {
            continue;
        }
        jerk.orders += 1;
        let before = |span: Duration| {
            let old = orders[..index].iter().rev().find(|(t, _)| *t + span <= *at);
            old.map_or([0.0; 2], |(_, speed)| *speed)
        };
        let last = before(Duration::ZERO);
        let earlier = before(window);
        for axis in 0..2 {
            jerk.fastest = jerk.fastest.max(now[axis].abs());
            jerk.step = jerk.step.max((now[axis] - last[axis]).abs());
            let change = (now[axis] - earlier[axis]).abs() / window.as_secs_f64();
            jerk.hardest = jerk.hardest.max(change);
        }
        if now[0] != 0.0 {
            jerk.turns += u32::from(side * now[0] < 0.0);
            side = now[0];
        }
    }
    jerk
}
