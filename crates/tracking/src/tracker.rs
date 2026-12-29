//! Máy trạng thái của mục 10.5 trong đặc tả. Nhận khuôn mặt, tally và thời gian từ ngoài, trả về tốc
//! độ quay. Không tự đọc đồng hồ, nên thử được từng chuyển trạng thái.

use std::time::{Duration, Instant};

use crate::{Drive, FRESH, Face, Limits, Target};

/// Người dùng điều khiển tay thì tự bám nghỉ chừng này (BR-37).
pub const HAND_PAUSE: Duration = Duration::from_secs(4);
/// Mở nguồn hình mà chừng này chưa có khung nào thì báo lỗi.
const OPENING: Duration = Duration::from_secs(5);
/// Đang chạy mà chừng này không có khung nào.
const CUT_OFF: Duration = Duration::from_secs(2);
/// Khung vẫn tới nhưng giống hệt nhau chừng này.
const FROZEN: Duration = Duration::from_secs(5);
/// Một hai khung không nhận ra mặt thì chưa coi là mất, camera chỉ chậm lại.
const BLINK: Duration = Duration::from_millis(500);
/// Mất mặt chừng này thì làm theo cài đặt *Khi mất khuôn mặt*.
const LOST: Duration = Duration::from_millis(2500);
/// Camera không báo lúc tới nơi, nên chờ chừng này rồi mới tìm tiếp.
const TRAVEL: Duration = Duration::from_secs(3);
/// Bỏ người cũ rồi chờ chừng này xem trong hình còn ai khác, trước khi về chỗ cũ.
const OTHERS: Duration = Duration::from_millis(700);
/// Lúc khung kế tới mà khung đang dùng đã cũ quá mức này thì hình quá thưa hoặc quá trễ để lái, về lại
/// mức kia thì lái tiếp.
const SPARSE: f32 = 0.39;
const DENSE: f32 = 0.35;
/// Một lần khựng dài chỉ tính tới mức này, để không bị coi là hình lúc nào cũng thưa.
const HICCUP: f32 = 0.6;
/// Khung mới nhất cũ hơn mức này thì bắt đầu chậm lại, để tới [`FRESH`] thì đã đứng.
const AGING: Duration = Duration::from_millis(340);
/// Camera quay chừng này phần khung hình mà hình không nhúc nhích thì là hình đứng, không phải cảnh
/// tĩnh.
const OWED: f32 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    /// Đang mở nguồn hình.
    Starting,
    Failed,
    Searching,
    Following,
    Lost,
    /// Đang về Home hoặc preset.
    Returning,
    /// Có người vừa điều khiển tay.
    Hand,
    /// Đang lên sóng và người dùng chọn đứng yên.
    Still,
}

/// Camera có đang lên sóng hay không. Không biết thì coi như đang lên sóng.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Air {
    On,
    Off,
    #[default]
    Unknown,
}

/// Hành vi khi lên sóng (FR-52).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnAir {
    /// Quay chậm, đổi tốc độ từ từ, và không tự về Home.
    #[default]
    Gentle,
    Still,
    Normal,
}

/// Vì sao chưa bám được, khi nguồn hình không tự báo lỗi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoPicture,
    /// Hình không đổi, hoặc không nhúc nhích dù camera đang quay.
    Frozen,
    /// Hình tới quá thưa để lái an toàn.
    Sparse,
}

/// Thời điểm của một khung hình.
#[derive(Clone, Copy, Debug)]
pub struct Shot {
    /// Camera chụp lúc này, theo ước lượng.
    pub at: Instant,
    /// Hình có thể đã đứng từ lúc này: ngay sau khung trước. BR-36 tính từ đây.
    pub oldest: Instant,
    /// Từ lúc này tới nay hình không nhúc nhích.
    pub still: Option<Instant>,
}

/// Việc phải làm sau một nhịp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Pan và tilt theo phần tốc độ cao nhất của camera. Phải và lên là dương.
    pub speed: [f32; 2],
    /// Hình còn sống tới lúc nào, theo khung mà tốc độ này dựa vào. Quá [`FRESH`] thì không được dùng nữa.
    pub seen: Option<Instant>,
    /// Đưa camera về Home hoặc preset. Chỉ `true` một lần.
    pub go: bool,
}

pub struct Tracker {
    on_air: OnAir,
    /// Mất mặt thì về chỗ đã chọn, thay vì đứng nguyên.
    returns: bool,
    state: State,
    since: Instant,
    why: Option<Why>,
    target: Target,
    drive: Drive,
    /// Lần cuối nhận được khung nào đó, và khung khác khung trước.
    heard: Option<Instant>,
    looked: Option<Instant>,
    /// Khung đang dùng thường cũ tới đâu khi khung kế tới, tính bằng giây.
    strain: f32,
    /// Camera quay mà hình không nhúc nhích.
    stuck: bool,
    /// Lần cuối thấy người đang bám.
    seen: Option<Instant>,
    /// Lần cuối có người điều khiển tay.
    hand: Option<Instant>,
}

impl Tracker {
    /// `single` là camera chỉ nhận một tốc độ chung cho pan và tilt.
    pub fn new(on_air: OnAir, returns: bool, single: bool, now: Instant) -> Self {
        Self {
            on_air,
            returns,
            state: State::Starting,
            since: now,
            why: None,
            target: Target::default(),
            drive: Drive::new(single),
            heard: None,
            looked: None,
            strain: 0.2,
            stuck: false,
            seen: None,
            hand: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Lý do khi [`State::Failed`].
    pub fn why(&self) -> Option<Why> {
        self.why.filter(|_| self.state == State::Failed)
    }

    pub fn set(&mut self, on_air: OnAir, returns: bool) {
        (self.on_air, self.returns) = (on_air, returns);
    }

    fn enter(&mut self, state: State, now: Instant) {
        if self.state != state {
            (self.state, self.since) = (state, now);
        }
    }

    /// Các khuôn mặt trong một khung.
    pub fn look(&mut self, faces: &[Face], shot: Shot, now: Instant) {
        if !self.glance(shot, now) {
            return;
        }
        let at = shot.at;
        // Lúc camera đang tự về chỗ cũ hay đang có người lái thì mọi thứ đều trôi.
        if matches!(self.state, State::Returning | State::Hand) {
            self.target.forget();
            return;
        }
        let face = self.target.find(faces, at);
        if let Some(face) = face {
            self.seen = Some(at);
            self.drive.aim(face.x - 0.5, 0.5 - face.y, at);
        } else {
            self.drive.rest();
        }
    }

    /// Có khung mới, chưa tìm khuôn mặt. `false` là khung này không dùng để lái được.
    pub fn glance(&mut self, shot: Shot, now: Instant) -> bool {
        // Đã biết là hình đứng thì chỉ tin lại khi hình nhúc nhích.
        self.stuck = shot
            .still
            .is_some_and(|since| self.stuck || self.drive.owed(since, shot.at) > OWED);
        if self.stuck {
            self.same(now);
            return false;
        }
        let gap = self.heard.map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let age = now.saturating_duration_since(shot.oldest).as_secs_f32();
        self.strain = match gap < CUT_OFF.as_secs_f32() {
            true => 0.85 * self.strain + 0.15 * (gap + age).min(HICCUP),
            false => 0.2,
        };
        self.heard = Some(now);
        self.looked = Some(shot.oldest);
        if matches!(self.state, State::Starting | State::Failed) {
            if self.strain > DENSE && self.why == Some(Why::Sparse) {
                return false;
            }
            self.enter(State::Searching, now);
        }
        true
    }

    /// Có khung mới, nhưng không khác khung trước: đường truyền còn sống mà hình thì đứng.
    pub fn same(&mut self, now: Instant) {
        self.heard = Some(now);
    }

    /// Nguồn hình đang được mở lại.
    pub fn retry(&mut self, now: Instant) {
        if self.state == State::Failed && self.why != Some(Why::Sparse) {
            self.enter(State::Starting, now);
        }
    }

    /// Nguồn hình báo lỗi.
    pub fn fail(&mut self, now: Instant) {
        self.give_up(Why::NoPicture, now);
    }

    fn give_up(&mut self, why: Why, now: Instant) {
        self.why = Some(why);
        self.target.forget();
        self.seen = None;
        self.drive.halt(now);
        self.enter(State::Failed, now);
    }

    /// Có người điều khiển tay. Gọi mỗi lần tay còn giữ.
    pub fn hand(&mut self, now: Instant) {
        self.hand = Some(now);
        self.target.forget();
        self.seen = None;
        self.drive.halt(now);
        if !matches!(self.state, State::Starting | State::Failed) {
            self.enter(State::Hand, now);
        }
    }

    /// Một nhịp điều khiển. Gọi đều mỗi 50 ms, kể cả khi không có khung mới.
    pub fn tick(&mut self, air: Air, now: Instant) -> Step {
        let past = |at: Option<Instant>, limit| {
            at.is_none_or(|at| now.saturating_duration_since(at) >= limit)
        };
        let on_air = air != Air::Off;
        let mut go = false;

        if self.state == State::Starting {
            if past(Some(self.since), OPENING) {
                self.give_up(Why::NoPicture, now);
            }
        } else if self.state == State::Failed {
            if self.why == Some(Why::Sparse) && past(self.heard, CUT_OFF) {
                self.why = Some(Why::NoPicture);
            }
        } else if past(self.heard, CUT_OFF) {
            self.give_up(Why::NoPicture, now);
        } else if past(self.looked, FROZEN) {
            self.give_up(Why::Frozen, now);
        } else if self.strain > SPARSE {
            self.give_up(Why::Sparse, now);
        }
        let held = self.hand.is_some() && !past(self.hand, HAND_PAUSE);
        match self.state {
            State::Off | State::Starting | State::Failed => {}
            _ if held => self.enter(State::Hand, now),
            State::Hand => self.enter(State::Searching, now),
            State::Returning => {
                if past(Some(self.since), TRAVEL) {
                    self.enter(State::Searching, now);
                }
            }
            _ if on_air && self.on_air == OnAir::Still => {
                self.enter(State::Still, now);
            }
            State::Searching | State::Still => {
                self.enter(State::Searching, now);
                if !past(self.seen, BLINK) {
                    self.enter(State::Following, now);
                }
            }
            State::Following => {
                if past(self.seen, BLINK) {
                    self.enter(State::Lost, now);
                }
            }
            State::Lost => {
                if !past(self.seen, BLINK) {
                    self.enter(State::Following, now);
                } else if past(self.seen, LOST) {
                    // Từ đây ai cũng được, không cứ người cũ.
                    let free = !on_air || self.on_air == OnAir::Normal;
                    if self.seen.take().is_some() {
                        self.target.forget();
                        // Còn người khác trong hình thì khung kế sẽ thấy, chờ một chút.
                        self.since = now;
                    } else if !self.returns {
                        self.enter(State::Searching, now);
                    } else if free && past(Some(self.since), OTHERS) {
                        go = true;
                        self.enter(State::Returning, now);
                    }
                }
            }
        }

        // Hình cũ thì không lái. Chậm dần từ trước đó, để không dừng khựng. Đã biết chắc là hình đứng thì
        // dừng luôn, không đợi hết hạn.
        let age = self.looked.map(|at| now.saturating_duration_since(at));
        let cap = age.map_or(0.0, |age| {
            let left = FRESH.saturating_sub(age).as_secs_f32();
            (left / (FRESH - AGING).as_secs_f32()).min(1.0)
        });
        let cap = if self.stuck { 0.0 } else { cap };
        let speed = match self.state {
            State::Following | State::Lost => {
                let limits = match on_air && self.on_air != OnAir::Normal {
                    true => Limits::GENTLE,
                    false => Limits::NORMAL,
                };
                self.drive.step(limits, cap, now)
            }
            // Đang quay dở thì phanh từ từ rồi mới đứng.
            State::Searching | State::Still if cap > 0.0 => {
                self.drive.rest();
                self.drive.step(Limits::NORMAL, cap, now)
            }
            _ => {
                self.drive.halt(now);
                [0.0; 2]
            }
        };
        Step {
            speed,
            seen: self.looked.filter(|_| speed != [0.0; 2]),
            go,
        }
    }
}
