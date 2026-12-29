//! Tình trạng của một trận. Cách tính của từng nhóm môn nằm ở `sets`, `tennis`, `rounds`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Rules, Scoring, SportSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ScoreSide")]
pub enum Side {
    Home,
    Away,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Home, Self::Away];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn other(self) -> Self {
        match self {
            Self::Home => Self::Away,
            Self::Away => Self::Home,
        }
    }

    /// Bên có số lớn hơn, `None` là bằng nhau.
    pub fn leader<T: Ord>([home, away]: [T; 2]) -> Option<Self> {
        match home.cmp(&away) {
            std::cmp::Ordering::Greater => Some(Self::Home),
            std::cmp::Ordering::Less => Some(Self::Away),
            std::cmp::Ordering::Equal => None,
        }
    }
}

/// Điểm của một phần đã xong: hiệp, inning, set, hoặc thẻ điểm của một hiệp đấu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "ScorePart")]
pub struct Part {
    pub points: [u16; 2],
    /// Điểm tiebreak của set này, nếu có.
    pub tiebreak: Option<[u16; 2]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "InningHalf")]
pub enum Half {
    /// Đội khách đánh.
    #[default]
    Top,
    /// Đội nhà đánh.
    Bottom,
}

/// Bảng đếm của bóng chày và softball.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "BatCount")]
pub struct Count {
    pub half: Half,
    pub balls: u8,
    pub strikes: u8,
    pub outs: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ScoreFinish")]
pub enum Finish {
    /// Theo điểm đang có.
    #[default]
    Score,
    Penalties,
    Draw,
    /// Tính điểm sau khi hết các hiệp đấu.
    Decision,
    Knockout,
    TechnicalKnockout,
    Submission,
    Disqualified,
    Walkover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "ScoreResult")]
pub struct Ending {
    /// `None` là hòa.
    pub winner: Option<Side>,
    pub by: Finish,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, rename = "ScoreGame")]
pub struct Game {
    /// Bàn, điểm, điểm của set đang đánh, số thứ tự điểm trong game quần vợt, hoặc số còn lại của
    /// phi tiêu.
    pub score: [u16; 2],
    /// Hiệp, inning, set hoặc round thứ mấy, tính từ 1.
    pub period: u8,
    pub parts: Vec<Part>,
    pub sets: [u8; 2],
    /// Game của set đang đánh, hoặc leg của phi tiêu.
    pub games: [u8; 2],
    /// Bên đang giao bóng hoặc đang ném.
    pub serving: Option<Side>,
    /// Bên giao đầu tiên của set, tiebreak hoặc leg này.
    pub first: Option<Side>,
    /// Bên ném đầu tiên của set phi tiêu này.
    pub set_first: Option<Side>,
    /// Người giao thứ mấy của đội (pickleball đôi).
    pub server_number: u8,
    pub tiebreak: bool,
    /// Set, leg hoặc round vừa xong, chờ bấm sang phần kế.
    pub between: bool,
    pub fouls: [u8; 2],
    /// Số lần hội ý đã dùng.
    pub timeouts: [u8; 2],
    pub penalties: [u8; 2],
    /// Lượt ném gần nhất của phi tiêu. `0` có thể là quá điểm.
    pub last: [Option<u16>; 2],
    pub count: Count,
    pub over: Option<Ending>,
}

impl Game {
    pub fn start(spec: &SportSpec, rules: &Rules) -> Self {
        let turns = matches!(
            spec.scoring,
            Scoring::Sets | Scoring::Tennis | Scoring::Darts
        );
        let first = turns.then_some(Side::Home);
        Self {
            score: [rules.start; 2],
            period: 1,
            serving: first,
            first,
            set_first: first,
            // Lượt giao đầu tiên của game chỉ có một người giao, gọi là người thứ hai.
            server_number: if rules.side_out && rules.doubles {
                2
            } else {
                1
            },
            tiebreak: spec.scoring == Scoring::Tennis
                && rules.best_of == 1
                && rules.final_set == crate::FinalSet::MatchTiebreak,
            ..Self::default()
        }
    }

    pub fn overtime(&self, rules: &Rules) -> bool {
        rules.periods > 0 && self.period > rules.periods
    }

    pub fn end(&mut self, winner: Option<Side>, by: Finish) {
        self.between = false;
        self.over = Some(Ending { winner, by });
    }

    /// Tổng điểm của các phần đã xong.
    fn finished(&self) -> [u16; 2] {
        self.parts.iter().fold([0, 0], |[home, away], part| {
            [home + part.points[0], away + part.points[1]]
        })
    }

    /// Điểm ghi được trong hiệp đang đá.
    pub fn this_period(&self) -> [u16; 2] {
        let before = self.finished();
        [0, 1].map(|i| self.score[i].saturating_sub(before[i]))
    }

    /// Đặt điểm của một bên. Bớt quá số ghi trong hiệp này thì trừ lùi vào hiệp trước, để tổng
    /// các hiệp luôn bằng điểm trên bảng.
    pub fn set_total(&mut self, side: Side, value: u16) {
        let index = side.index();
        self.score[index] = value;
        let mut extra = self.finished()[index].saturating_sub(value);
        for part in self.parts.iter_mut().rev() {
            let cut = extra.min(part.points[index]);
            part.points[index] -= cut;
            extra -= cut;
        }
    }

    /// Bên này thắng thêm một set. Trả `true` nếu thắng luôn cả trận.
    pub fn take_set(&mut self, side: Side, part: Part, best_of: u8) -> bool {
        self.parts.push(part);
        self.sets[side.index()] += 1;
        let won = self.sets[side.index()] > best_of / 2;
        if won {
            self.end(Some(side), Finish::Score);
        } else {
            self.between = true;
        }
        won
    }
}
