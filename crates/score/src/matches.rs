//! Một trận đấu: nhận lệnh, kiểm luật, giữ lịch sử để hoàn tác.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    Clock, ClockOrder, Finish, Fouls, Game, Rules, Scoring, Side, Sport, SportSpec, rounds, sets,
    sport::find, tennis,
};

/// Số bước hoàn tác (UC-19).
pub const MAX_UNDO: usize = 100;

/// Mọi lệnh bấm được trên bảng tỷ số. Điểm luôn là cộng thêm, không phải "đặt thành", nên bấm hai
/// lần thật nhanh hay hai máy cùng bấm đều được tính đủ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "cmd", rename_all = "camelCase")]
#[ts(export, rename = "ScoreOrder")]
pub enum Order {
    /// Thêm điểm. `-1` là bớt để sửa nhầm.
    Add {
        side: Side,
        value: i16,
    },
    /// Đặt thẳng một con số để sửa.
    Set {
        side: Side,
        value: u16,
    },
    Foul {
        side: Side,
        value: i8,
    },
    Timeout {
        side: Side,
        value: i8,
    },
    /// Quả luân lưu thành công.
    Penalty {
        side: Side,
        value: i8,
    },
    Serve {
        side: Side,
    },
    /// Một lượt ba mũi phi tiêu.
    Throw {
        side: Side,
        value: u16,
    },
    /// Lượt vừa rồi quá điểm, hoặc về 0 mà không kết thúc bằng ô đôi.
    Bust {
        side: Side,
    },
    /// Thẻ điểm của hiệp đấu vừa xong.
    Cards {
        home: u8,
        away: u8,
    },
    Ball,
    Strike,
    Out,
    /// Sang hiệp, set, leg hoặc lượt đánh kế.
    Next,
    Finish {
        winner: Option<Side>,
        by: Finish,
    },
    /// Trận mới, giữ nguyên môn, luật và hai đội.
    New,
    Undo,
    Clock {
        order: ClockOrder,
    },
    /// Cộng hoặc trừ vào số đang hiện.
    ClockAdjust {
        ms: i32,
    },
    ClockSet {
        ms: i32,
    },
}

/// Vì sao lệnh không được nhận.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ScoreRefused")]
pub enum Refused {
    /// Trận đã kết thúc.
    Over,
    /// Set vừa xong, phải sang set kế trước. Nhờ vậy hai người cùng bấm điểm cuối của set thì
    /// điểm thứ hai không rơi vào set sau.
    Between,
    /// Set, leg hoặc round chưa xong.
    NotFinished,
    NotYourTurn,
    BadValue,
    /// Môn này không có lệnh đó.
    NotThisSport,
    NothingToUndo,
    /// Hết hiệp mà vẫn hòa, và luật không có hiệp phụ.
    Tied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Step {
    /// Lệnh đã làm, để nói cho người dùng biết sắp hoàn tác cái gì.
    order: Order,
    sport: Sport,
    rules: Rules,
    game: Game,
    /// Chỉ có khi lệnh đó đổi cả đồng hồ. Hoàn tác một bàn thắng thì đồng hồ vẫn chạy tiếp.
    clock: Option<Clock>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Match {
    pub sport: Sport,
    pub rules: Rules,
    pub game: Game,
    pub clock: Clock,
    history: VecDeque<Step>,
}

impl Default for Match {
    fn default() -> Self {
        Self::new(Sport::default())
    }
}

impl Match {
    pub fn new(sport: Sport) -> Self {
        let spec = find(sport);
        let rules = spec.rules.clone();
        Self {
            sport,
            game: Game::start(spec, &rules),
            clock: period_clock(&rules, 1),
            rules,
            history: VecDeque::new(),
        }
    }

    /// File cũ hoặc sửa tay có thể mang số ngoài khoảng.
    pub fn tidy(mut self) -> Self {
        self.rules = self.rules.tidy(self.sport);
        self.game.period = self.game.period.max(1);
        let extra = self.history.len().saturating_sub(MAX_UNDO);
        self.history.drain(..extra);
        self
    }

    pub fn spec(&self) -> &'static SportSpec {
        find(self.sport)
    }

    /// Lệnh sẽ bị hoàn tác ở lần bấm kế.
    pub fn undoable(&self) -> Option<Order> {
        self.history.back().map(|step| step.order)
    }

    /// Các thời điểm trong lịch sử, để đổi mốc khi ghi và đọc file.
    pub fn clocks(&mut self) -> impl Iterator<Item = &mut Clock> {
        let old = self.history.iter_mut().filter_map(|s| s.clock.as_mut());
        std::iter::once(&mut self.clock).chain(old)
    }

    fn remember(&mut self, order: Order, with_clock: bool) -> Step {
        Step {
            order,
            sport: self.sport,
            rules: self.rules.clone(),
            game: self.game.clone(),
            clock: with_clock.then(|| self.clock.clone()),
        }
    }

    fn keep(&mut self, step: Step) {
        if self.history.len() == MAX_UNDO {
            self.history.pop_front();
        }
        self.history.push_back(step);
    }

    /// Đổi môn thì bắt đầu trận mới. Hoàn tác được.
    pub fn set_sport(&mut self, sport: Sport) {
        if sport == self.sport {
            return;
        }
        let step = self.remember(Order::New, true);
        let fresh = Self::new(sport);
        (self.sport, self.rules) = (sport, fresh.rules);
        (self.game, self.clock) = (fresh.game, fresh.clock);
        self.keep(step);
    }

    /// Đổi luật giữa trận thì giữ nguyên tỷ số. Trận chưa bắt đầu thì đồng hồ và điểm khởi đầu
    /// theo luật mới.
    pub fn set_rules(&mut self, rules: Rules) {
        let rules = rules.tidy(self.sport);
        let spec = self.spec();
        let fresh = self.game == Game::start(spec, &self.rules);
        let clock_fresh = self.clock == period_clock(&self.rules, self.game.period);
        self.rules = rules;
        if fresh {
            self.game = Game::start(spec, &self.rules);
        }
        if clock_fresh {
            self.clock = period_clock(&self.rules, self.game.period);
        }
    }

    pub fn apply(&mut self, order: Order, now: i64) -> Result<(), Refused> {
        self.clock.settle(now);
        match order {
            Order::Undo => return self.undo(),
            Order::Clock { order } => {
                match order {
                    ClockOrder::Start => self.clock.start(now),
                    ClockOrder::Stop => self.clock.stop(now),
                    ClockOrder::Toggle if self.clock.running() => self.clock.stop(now),
                    ClockOrder::Toggle => self.clock.start(now),
                    ClockOrder::Reset => {
                        let step = self.remember(Order::Clock { order }, true);
                        self.clock = period_clock(&self.rules, self.game.period);
                        self.keep(step);
                    }
                }
                return Ok(());
            }
            Order::ClockAdjust { ms } => {
                self.clock.adjust(ms.into(), now);
                return Ok(());
            }
            Order::ClockSet { ms } if ms < 0 => return Err(Refused::BadValue),
            Order::ClockSet { ms } => {
                let step = self.remember(order, true);
                self.clock.set(ms.into(), now);
                self.keep(step);
                return Ok(());
            }
            _ => {}
        }
        // Lệnh bị từ chối thì không để lại dấu vết gì.
        let clock_before = self.clock.clone();
        let mut game = self.game.clone();
        let mut clock = self.clock.clone();
        self.play(&mut game, &mut clock, order, now)?;
        let mut step = self.remember(order, false);
        (self.game, self.clock) = (game, clock);
        step.clock = (self.clock != clock_before).then_some(clock_before);
        self.keep(step);
        Ok(())
    }

    fn undo(&mut self) -> Result<(), Refused> {
        let step = self.history.pop_back().ok_or(Refused::NothingToUndo)?;
        // Sửa luật không phải một bước, nên luật chỉ quay lại khi bước đó là đổi môn.
        if step.sport != self.sport {
            (self.sport, self.rules) = (step.sport, step.rules);
        }
        self.game = step.game;
        if let Some(clock) = step.clock {
            self.clock = clock;
        }
        Ok(())
    }

    fn play(
        &self,
        game: &mut Game,
        clock: &mut Clock,
        order: Order,
        now: i64,
    ) -> Result<(), Refused> {
        let (spec, rules, sport) = (self.spec(), &self.rules, self.sport);
        if matches!(order, Order::New) {
            *game = Game::start(spec, rules);
            *clock = period_clock(rules, 1);
            return Ok(());
        }
        if game.over.is_some() {
            return Err(Refused::Over);
        }
        let innings = matches!(sport, Sport::Baseball | Sport::Softball);
        let resting = |game: &Game| match game.between {
            true => Err(Refused::Between),
            false => Ok(()),
        };
        match order {
            Order::Add { side, value } => {
                resting(game)?;
                match spec.scoring {
                    Scoring::Goals | Scoring::Points => {
                        self.add_points(game, side, value)?;
                        if innings && value > 0 {
                            rounds::after_run(game, sport, rules);
                        }
                    }
                    Scoring::Sets => sets::add(game, sport, rules, side, value)?,
                    Scoring::Tennis => tennis::add(game, rules, side, value)?,
                    Scoring::Darts | Scoring::Rounds => return Err(Refused::NotThisSport),
                }
            }
            Order::Set { side, value } => {
                resting(game)?;
                let fits = match spec.scoring {
                    Scoring::Goals | Scoring::Points => value <= 999,
                    Scoring::Sets => value <= 199,
                    Scoring::Tennis => value <= 3 || game.tiebreak && value <= 99,
                    Scoring::Darts => (2..=rules.start).contains(&value),
                    Scoring::Rounds => return Err(Refused::NotThisSport),
                };
                if !fits {
                    return Err(Refused::BadValue);
                }
                match spec.scoring {
                    Scoring::Goals | Scoring::Points => game.set_total(side, value),
                    _ => game.score[side.index()] = value,
                }
            }
            Order::Foul { side, value } => {
                if spec.fouls == Fouls::None {
                    return Err(Refused::NotThisSport);
                }
                count(&mut game.fouls[side.index()], value, 99)?;
            }
            Order::Timeout { side, value } => {
                if rules.timeouts == 0 {
                    return Err(Refused::NotThisSport);
                }
                let most = self.timeouts_allowed(game.period);
                count(&mut game.timeouts[side.index()], value, most)?;
            }
            Order::Penalty { side, value } => {
                if !spec.shootout {
                    return Err(Refused::NotThisSport);
                }
                count(&mut game.penalties[side.index()], value, 99)?;
            }
            Order::Serve { side } => {
                resting(game)?;
                if game.serving.is_none() {
                    return Err(Refused::NotThisSport);
                }
                if game.score == [rules.start; 2] && !game.tiebreak || game.score == [0, 0] {
                    // Chưa có điểm nào thì đây là chọn bên giao đầu tiên.
                    game.first = Some(side);
                    if game.games == [0, 0] {
                        game.set_first = Some(side);
                    }
                }
                game.serving = Some(side);
            }
            Order::Throw { side, value } => {
                self.only(Scoring::Darts)?;
                resting(game)?;
                rounds::throw(game, rules, side, value)?;
            }
            Order::Bust { side } => {
                self.only(Scoring::Darts)?;
                resting(game)?;
                rounds::bust(game, side)?;
            }
            Order::Cards { home, away } => {
                self.only(Scoring::Rounds)?;
                resting(game)?;
                rounds::cards(game, rules, [home, away])?;
                clock.stop(now);
            }
            Order::Ball | Order::Strike | Order::Out if !innings => {
                return Err(Refused::NotThisSport);
            }
            Order::Ball => rounds::ball(game),
            Order::Strike => rounds::strike(game, sport, rules),
            Order::Out => rounds::out(game, sport, rules),
            Order::Next if innings => rounds::next_half(game, sport, rules),
            Order::Next => self.next(game, clock)?,
            Order::Finish { winner, by } => {
                finish(game, winner, by, spec.scoring)?;
            }
            Order::New
            | Order::Undo
            | Order::Clock { .. }
            | Order::ClockAdjust { .. }
            | Order::ClockSet { .. } => unreachable!("đã xử lý ở trên"),
        }
        if game.over.is_some() {
            clock.stop(now);
        }
        Ok(())
    }

    fn only(&self, scoring: Scoring) -> Result<(), Refused> {
        match self.spec().scoring == scoring {
            true => Ok(()),
            false => Err(Refused::NotThisSport),
        }
    }

    fn add_points(&self, game: &mut Game, side: Side, value: i16) -> Result<(), Refused> {
        let (spec, rules) = (self.spec(), &self.rules);
        let own = game.score[side.index()];
        if value == -1 {
            game.set_total(side, own.checked_sub(1).ok_or(Refused::BadValue)?);
            return Ok(());
        }
        let known = u8::try_from(value).is_ok_and(|value| spec.values.contains(&value));
        if !known {
            return Err(Refused::BadValue);
        }
        let total = own + value.unsigned_abs();
        if total > 999 {
            return Err(Refused::BadValue);
        }
        game.score[side.index()] = total;
        let sudden = match game.overtime(rules) {
            true => {
                let scored = game.this_period()[side.index()];
                rules.overtime_target > 0 && scored >= rules.overtime_target
            }
            false => rules.target > 0 && total >= rules.target,
        };
        // Esports: thắng quá nửa số ván là xong.
        let majority = rules.best_of > 0 && total > u16::from(rules.best_of / 2);
        if sudden || majority {
            game.end(Some(side), Finish::Score);
        }
        Ok(())
    }

    /// Số lần hội ý mỗi đội được dùng lúc này.
    pub fn timeouts_allowed(&self, period: u8) -> u8 {
        let own = self.rules.timeouts;
        let regular = self.rules.periods;
        let overtime = regular > 0 && period > regular;
        match (self.sport, overtime) {
            // FIBA 18.2.5: hiệp một 2 lần, hiệp hai 3 lần, mỗi hiệp phụ 1 lần.
            (Sport::Basketball, true) => 1,
            (Sport::Basketball, false) if own == 2 && period > regular / 2 => 3,
            (Sport::AmericanFootball, true) => own.min(2),
            (Sport::Handball | Sport::Futsal | Sport::Lacrosse, true) => 0,
            _ => own,
        }
    }

    /// Hội ý đếm lại từ đầu khi vào hiệp này hay không.
    fn timeouts_renew(&self, period: u8) -> bool {
        // Giải tính hội ý cho cả trận, như NBA 7 lần.
        if self.sport == Sport::Basketball && self.rules.timeouts > 3 {
            return false;
        }
        let every = self.spec().timeouts_reset;
        let regular = self.rules.periods;
        every > 0 && (regular > 0 && period > regular || (period - 1).is_multiple_of(every))
    }

    fn next(&self, game: &mut Game, clock: &mut Clock) -> Result<(), Refused> {
        let (spec, rules) = (self.spec(), &self.rules);
        match spec.scoring {
            Scoring::Goals | Scoring::Points => return self.next_period(game, clock),
            _ if !game.between => return Err(Refused::NotFinished),
            Scoring::Sets => sets::next(game, self.sport, rules),
            Scoring::Tennis => tennis::next(game, rules),
            Scoring::Darts => rounds::next_leg(game, rules),
            Scoring::Rounds => {
                game.period += 1;
                game.between = false;
                *clock = period_clock(rules, game.period);
            }
        }
        if self.timeouts_renew(game.period) {
            game.timeouts = [0, 0];
        }
        Ok(())
    }

    fn next_period(&self, game: &mut Game, clock: &mut Clock) -> Result<(), Refused> {
        let (spec, rules) = (self.spec(), &self.rules);
        if rules.periods == 0 {
            return Err(Refused::NotThisSport);
        }
        let extra = game.period.saturating_sub(rules.periods);
        let leader = Side::leader(game.score);
        if game.period >= rules.periods {
            // Hiệp phụ của bóng đá, bóng ném, rugby luôn đá đủ hai hiệp.
            let halves = rules.periods == 2 && rules.overtime_target == 0;
            let decided = extra == 0 || !halves || extra.is_multiple_of(2);
            let part = game.this_period();
            if let (Some(winner), true) = (leader, decided) {
                push(game, part);
                game.end(Some(winner), Finish::Score);
                return Ok(());
            }
            let no_overtime = rules.overtime_seconds == 0 && rules.overtime_target == 0;
            if no_overtime || game.period >= rules.periods + 20 {
                return Err(Refused::Tied);
            }
        }
        let part = game.this_period();
        push(game, part);
        game.period += 1;
        let regular = game.period <= rules.periods;
        let every = spec.fouls_reset;
        if every > 0 && regular && (game.period - 1).is_multiple_of(every) {
            game.fouls = [0, 0];
        }
        if self.timeouts_renew(game.period) {
            game.timeouts = [0, 0];
        }
        *clock = period_clock(rules, game.period);
        Ok(())
    }
}

fn push(game: &mut Game, points: [u16; 2]) {
    game.parts.push(crate::Part {
        points,
        tiebreak: None,
    });
}

fn count(slot: &mut u8, by: i8, most: u8) -> Result<(), Refused> {
    let next = slot.checked_add_signed(by).filter(|n| *n <= most);
    if by.abs() != 1 {
        return Err(Refused::BadValue);
    }
    *slot = next.ok_or(Refused::BadValue)?;
    Ok(())
}

fn finish(
    game: &mut Game,
    winner: Option<Side>,
    by: Finish,
    scoring: Scoring,
) -> Result<(), Refused> {
    match by {
        Finish::Score | Finish::Penalties | Finish::Draw | Finish::Decision => {
            let ahead = match scoring {
                Scoring::Goals | Scoring::Points | Scoring::Rounds => Side::leader(game.score),
                _ => Side::leader(game.sets).or(Side::leader(game.games)),
            };
            let kicks = Side::leader(game.penalties);
            let (winner, by) = match (ahead, kicks) {
                (Some(side), _) if scoring == Scoring::Rounds => (Some(side), Finish::Decision),
                (Some(side), _) => (Some(side), Finish::Score),
                (None, Some(side)) => (Some(side), Finish::Penalties),
                (None, None) => (None, Finish::Draw),
            };
            game.end(winner, by);
        }
        _ => {
            let winner = winner.ok_or(Refused::BadValue)?;
            game.end(Some(winner), by);
        }
    }
    Ok(())
}

/// Đồng hồ lúc bắt đầu một hiệp. Đếm lên thì hiệp hai nối tiếp hiệp một, như bóng đá.
fn period_clock(rules: &Rules, period: u8) -> Clock {
    let (regular, extra) = (rules.periods, period.saturating_sub(rules.periods));
    let ms = |seconds: u32| i64::from(seconds) * 1000;
    let shown = match (rules.count_down, extra) {
        (true, 0) => ms(rules.period_seconds),
        (true, _) => ms(rules.overtime_seconds),
        (false, 0) => ms(rules.period_seconds) * i64::from(period - 1),
        (false, _) => {
            ms(rules.period_seconds) * i64::from(regular)
                + ms(rules.overtime_seconds) * i64::from(extra - 1)
        }
    };
    Clock::new(shown, rules.count_down)
}

impl Match {
    /// Điểm trong game quần vợt như trên bảng.
    pub fn point_label(&self, side: Side) -> String {
        match self.spec().scoring {
            Scoring::Tennis => tennis::label(&self.game, side),
            _ => self.game.score[side.index()].to_string(),
        }
    }

    /// Golden point hoặc star point.
    pub fn deciding_point(&self) -> bool {
        self.spec().scoring == Scoring::Tennis && tennis::deciding(&self.game, &self.rules)
    }

    /// Đội này đã phạm đủ lỗi để đối phương được hưởng phạt.
    pub fn in_penalty(&self, side: Side) -> bool {
        let limit = self.rules.foul_limit;
        // Đủ `limit - 1` lỗi thì lỗi kế tiếp bị phạt.
        limit > 0 && self.game.fouls[side.index()] + 1 >= limit
    }
}
