//! Danh mục 28 môn (FR-60). Luật mặc định theo luật thi đấu công khai, tra ngày 28/12/2026. Nguồn
//! từng môn ghi ở `source`, và trong mục 15.5 của đặc tả.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Sport {
    #[default]
    Football,
    Futsal,
    Handball,
    IceHockey,
    FieldHockey,
    Floorball,
    WaterPolo,
    Lacrosse,
    Baseball,
    Softball,
    Esports,
    Basketball,
    Basketball3x3,
    AmericanFootball,
    RugbyUnion,
    RugbyLeague,
    RugbySevens,
    Volleyball,
    BeachVolleyball,
    TableTennis,
    Badminton,
    Squash,
    Pickleball,
    Tennis,
    Padel,
    Darts,
    Boxing,
    Mma,
}

/// Sáu cách tính điểm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Scoring {
    /// Bàn thắng hoặc điểm, mỗi lần cộng 1.
    Goals,
    /// Mỗi cách ghi điểm có giá trị cố định.
    Points,
    Sets,
    Tennis,
    /// Trừ dần từ 501.
    Darts,
    /// Chấm điểm từng hiệp đấu.
    Rounds,
}

/// Xử lý khi hòa 40–40.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Deuce {
    /// Phải hơn hai điểm liền.
    #[default]
    Advantage,
    /// Điểm kế tiếp quyết định luôn (No-Ad, golden point).
    Golden,
    /// Hai lần lợi thế không xong thì điểm kế tiếp quyết định (star point).
    Star,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FinalSet {
    /// Như các set khác.
    #[default]
    Same,
    /// Tới 6–6 thì tiebreak 10 điểm.
    LongTiebreak,
    /// Thay cả set cuối bằng tiebreak 10 điểm.
    MatchTiebreak,
    /// Không có tiebreak, đánh tới khi hơn 2 game.
    Advantage,
}

/// Bộ đếm phụ của mỗi đội. Giao diện chọn tên gọi theo giá trị này.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Fouls {
    #[default]
    None,
    Fouls,
    RedCards,
    Knockdowns,
    Takedowns,
}

/// Luật của trận. Mỗi cách tính chỉ dùng vài trường, các trường khác để 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, rename = "ScoreRules")]
pub struct Rules {
    /// Số hiệp chính, inning hoặc round.
    pub periods: u8,
    /// Độ dài một hiệp, tính bằng giây. 0 là môn này không dùng đồng hồ.
    pub period_seconds: u32,
    /// 0 là không có hiệp phụ, hòa thì kết thúc hoặc sang luân lưu.
    pub overtime_seconds: u32,
    pub count_down: bool,
    /// Ghi điểm trong hiệp phụ là thắng ngay khi được chừng này điểm. 0 là đá hết hiệp phụ.
    pub overtime_target: u16,
    /// Đủ điểm thì thắng: set, hoặc cả trận với bóng rổ 3x3. 0 là không có.
    pub target: u16,
    /// Điểm của set quyết định.
    pub final_target: u16,
    /// Tới mức này thì thắng dù chỉ hơn 1 điểm. 0 là không giới hạn.
    pub cap: u16,
    pub win_by: u8,
    /// Số set tối đa, luôn là số lẻ. Với esports là số ván tối đa.
    pub best_of: u8,
    /// Số leg tối đa của một set phi tiêu.
    pub legs: u8,
    /// Chỉ bên giao mới ghi điểm (pickleball).
    pub side_out: bool,
    pub doubles: bool,
    /// Số game để thắng một set quần vợt.
    pub games: u8,
    pub deuce: Deuce,
    pub final_set: FinalSet,
    /// Điểm bắt đầu của một leg phi tiêu.
    pub start: u16,
    pub double_out: bool,
    /// Hội ý của mỗi đội. 0 là không có.
    pub timeouts: u8,
    /// Đội phạm từ lỗi này trở đi thì bị phạt. 0 là không báo.
    pub foul_limit: u8,
    /// Kết thúc sớm khi chênh lệch quá lớn (bóng chày, softball).
    pub run_ahead: bool,
}

impl Rules {
    const NONE: Self = Self {
        periods: 0,
        period_seconds: 0,
        overtime_seconds: 0,
        count_down: false,
        overtime_target: 0,
        target: 0,
        final_target: 0,
        cap: 0,
        win_by: 0,
        best_of: 0,
        legs: 0,
        side_out: false,
        doubles: false,
        games: 0,
        deuce: Deuce::Advantage,
        final_set: FinalSet::Same,
        start: 0,
        double_out: false,
        timeouts: 0,
        foul_limit: 0,
        run_ahead: false,
    };

    /// Đưa mọi giá trị về khoảng dùng được. Trường môn này không dùng thì giữ như mặc định.
    pub fn tidy(mut self, sport: Sport) -> Self {
        let spec = find(sport);
        let own = &spec.rules;
        let odd = |n: u8| n.clamp(1, 11) | 1;
        let keep = |used: bool, value: u32, low: u32, high: u32| match used {
            true => value.clamp(low, high),
            false => 0,
        };
        self.periods = keep(own.periods > 0, self.periods.into(), 1, 20) as u8;
        self.period_seconds = keep(own.period_seconds > 0, self.period_seconds, 10, 5999);
        self.overtime_seconds = keep(own.period_seconds > 0, self.overtime_seconds, 0, 5999);
        self.overtime_target = self.overtime_target.min(99);
        let sets = matches!(spec.scoring, Scoring::Sets);
        self.target = match spec.scoring {
            Scoring::Sets => self.target.clamp(1, 99),
            _ => keep(own.target > 0, self.target.into(), 0, 999) as u16,
        };
        self.final_target = keep(sets, self.final_target.into(), 1, 99) as u16;
        self.win_by = keep(sets, self.win_by.into(), 1, 2) as u8;
        self.cap = match self.cap {
            0 => 0,
            // Mức chặn thấp hơn điểm thắng thì set không bao giờ đúng luật.
            cap => cap.clamp(self.target.max(self.final_target), 199),
        };
        self.best_of = if own.best_of > 0 {
            odd(self.best_of)
        } else {
            0
        };
        self.legs = if own.legs > 0 { odd(self.legs) } else { 0 };
        self.games = keep(own.games > 0, self.games.into(), 1, 9) as u8;
        self.start = keep(own.start > 0, self.start.into(), 101, 1001) as u16;
        self.timeouts = self.timeouts.min(9);
        self.foul_limit = self.foul_limit.min(20);
        self
    }
}

impl Default for Rules {
    fn default() -> Self {
        find(Sport::default()).rules.clone()
    }
}

/// Bộ luật đặt sẵn khác của cùng một môn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export, rename = "ScorePreset")]
pub struct Preset {
    /// Mã chuỗi `score-preset-<id>`.
    pub id: &'static str,
    pub rules: Rules,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SportSpec {
    pub sport: Sport,
    pub scoring: Scoring,
    /// Các giá trị điểm có nút bấm riêng.
    pub values: &'static [u8],
    pub rules: Rules,
    pub presets: Vec<Preset>,
    pub fouls: Fouls,
    /// Lỗi đếm lại từ 0 sau chừng này hiệp. 0 là đếm cả trận.
    pub fouls_reset: u8,
    pub timeouts_reset: u8,
    /// Có thể phân thắng thua bằng luân lưu.
    pub shootout: bool,
    /// Văn bản luật đã đối chiếu.
    #[serde(skip)]
    pub source: &'static str,
}

const MINUTE: u32 = 60;

fn timed(periods: u8, minutes: u32, overtime: u32, count_down: bool, timeouts: u8) -> Rules {
    Rules {
        periods,
        period_seconds: minutes * MINUTE,
        overtime_seconds: overtime * MINUTE,
        count_down,
        timeouts,
        ..Rules::NONE
    }
}

fn sets(best_of: u8, target: u16, final_target: u16, cap: u16, timeouts: u8) -> Rules {
    Rules {
        best_of,
        target,
        final_target,
        cap,
        win_by: 2,
        timeouts,
        ..Rules::NONE
    }
}

pub static SPORTS: std::sync::LazyLock<Vec<SportSpec>> = std::sync::LazyLock::new(all);

pub fn find(sport: Sport) -> &'static SportSpec {
    let mut specs = SPORTS.iter();
    specs
        .find(|spec| spec.sport == sport)
        .expect("môn nào cũng có trong danh mục, có ca thử")
}

fn all() -> Vec<SportSpec> {
    use Fouls::{Knockdowns, RedCards, Takedowns};
    use Scoring::{Goals, Points, Rounds, Sets};
    use Sport::*;
    let spec = |sport, scoring, values, rules, source| SportSpec {
        sport,
        scoring,
        values,
        rules,
        presets: Vec::new(),
        fouls: Fouls::None,
        fouls_reset: 0,
        timeouts_reset: 0,
        shootout: false,
        source,
    };
    let sudden = |rules: Rules| Rules {
        overtime_target: 1,
        ..rules
    };
    let limit = |foul_limit, rules: Rules| Rules {
        foul_limit,
        ..rules
    };
    let tennis = |best_of, deuce| Rules {
        best_of,
        games: 6,
        deuce,
        ..Rules::NONE
    };
    let bout = |rounds, minutes| timed(rounds, minutes, 0, true, 0);
    let innings = |periods, run_ahead| Rules {
        periods,
        run_ahead,
        ..Rules::NONE
    };
    let preset = |id, rules| Preset { id, rules };
    vec![
        SportSpec {
            fouls: RedCards,
            shootout: true,
            ..spec(
                Football,
                Goals,
                &[1],
                timed(2, 45, 15, false, 0),
                "IFAB Laws of the Game 2025/26, Luật 7 và 10",
            )
        },
        SportSpec {
            fouls: Fouls::Fouls,
            fouls_reset: 1,
            timeouts_reset: 1,
            shootout: true,
            ..spec(
                Futsal,
                Goals,
                &[1],
                // Lỗi thứ sáu trở đi bị đá phạt không hàng rào.
                limit(6, timed(2, 20, 5, true, 1)),
                "FIFA Futsal Laws of the Game 2025-26, Luật 7, 12, 13",
            )
        },
        SportSpec {
            timeouts_reset: 1,
            shootout: true,
            ..spec(
                Handball,
                Goals,
                &[1],
                timed(2, 30, 5, false, 1),
                "IHF Rules of the Game (Indoor) 7/2025, điều 2:1, 2:2, 2:10",
            )
        },
        SportSpec {
            shootout: true,
            ..spec(
                IceHockey,
                Goals,
                &[1],
                sudden(timed(3, 20, 5, true, 1)),
                "IIHF Official Rule Book 2026/27, luật 77, 84, 87",
            )
        },
        SportSpec {
            shootout: true,
            ..spec(
                FieldHockey,
                Goals,
                &[1],
                timed(4, 15, 0, true, 0),
                "FIH Rules of Hockey 2026, điều 5.1",
            )
        },
        SportSpec {
            shootout: true,
            ..spec(
                Floorball,
                Goals,
                &[1],
                sudden(timed(3, 20, 10, true, 1)),
                "IFF Rules of the Game 2026, điều 201–204",
            )
        },
        SportSpec {
            shootout: true,
            ..spec(
                WaterPolo,
                Goals,
                &[1],
                timed(4, 8, 0, true, 2),
                "World Aquatics Competition Regulations 2026, phần Water Polo",
            )
        },
        SportSpec {
            timeouts_reset: 2,
            ..spec(
                Lacrosse,
                Goals,
                &[1],
                sudden(timed(4, 15, 4, true, 2)),
                "World Lacrosse Men's Field Rules 2025-2027, luật 29.1 và 31.1",
            )
        },
        spec(
            Baseball,
            Goals,
            &[1],
            innings(9, false),
            "WBSC Official Rules of Baseball 2025-2026, luật 5 và 7",
        ),
        spec(
            Softball,
            Goals,
            &[1],
            innings(7, true),
            "WBSC Official Rules of Softball (Fast Pitch), luật 1.2 và 1.2.3",
        ),
        SportSpec {
            presets: vec![
                preset(
                    "bo5",
                    Rules {
                        best_of: 5,
                        ..Rules::NONE
                    },
                ),
                preset(
                    "bo1",
                    Rules {
                        best_of: 1,
                        ..Rules::NONE
                    },
                ),
            ],
            ..spec(
                Esports,
                Goals,
                &[1],
                Rules {
                    best_of: 3,
                    ..Rules::NONE
                },
                "Không có luật chung. Mặc định thắng 2 trong 3 ván",
            )
        },
        SportSpec {
            fouls: Fouls::Fouls,
            fouls_reset: 1,
            timeouts_reset: 2,
            presets: vec![preset("nba", limit(5, timed(4, 12, 5, true, 7)))],
            ..spec(
                Basketball,
                Points,
                &[1, 2, 3],
                // Đủ 4 lỗi thì từ lỗi thứ 5 đối phương được ném phạt.
                limit(5, timed(4, 10, 5, true, 2)),
                "FIBA Official Basketball Rules 2026, điều 8, 16, 18.2.5, 41",
            )
        },
        SportSpec {
            fouls: Fouls::Fouls,
            ..spec(
                Basketball3x3,
                Points,
                &[1, 2],
                Rules {
                    target: 21,
                    overtime_target: 2,
                    ..limit(7, timed(1, 10, 0, true, 1))
                },
                "FIBA 3x3 Official Rules 1/2026, điều 5, 7, 8, 18",
            )
        },
        SportSpec {
            timeouts_reset: 2,
            ..spec(
                AmericanFootball,
                Points,
                &[6, 3, 2, 1],
                timed(4, 15, 10, true, 3),
                "NFL Official Playing Rules 2026, luật 4 mục 1 và 5, luật 11 mục 1",
            )
        },
        SportSpec {
            shootout: true,
            ..spec(
                RugbyUnion,
                Points,
                &[5, 2, 3, 7],
                timed(2, 40, 10, false, 0),
                "World Rugby Laws of the Game, luật 5 và 8.1",
            )
        },
        spec(
            RugbyLeague,
            Points,
            &[4, 2, 1],
            Rules {
                overtime_target: 1,
                ..timed(2, 40, 5, false, 0)
            },
            "IRL Laws of the Game, phần 6 (Scoring) và 7",
        ),
        spec(
            RugbySevens,
            Points,
            &[5, 2, 3, 7],
            sudden(timed(2, 7, 5, false, 0)),
            "World Rugby Laws, biến thể 7 người, luật 5 và 8",
        ),
        SportSpec {
            timeouts_reset: 1,
            ..spec(
                Volleyball,
                Sets,
                &[1],
                sets(5, 25, 15, 0, 2),
                "FIVB Official Volleyball Rules 2025-2028, luật 6 và 15",
            )
        },
        SportSpec {
            timeouts_reset: 1,
            ..spec(
                BeachVolleyball,
                Sets,
                &[1],
                sets(3, 21, 15, 0, 1),
                "FIVB Beach Volleyball Rules 2025-2028, luật 6 và 15",
            )
        },
        SportSpec {
            presets: vec![preset("bo7", sets(7, 11, 11, 0, 1))],
            ..spec(
                TableTennis,
                Sets,
                &[1],
                sets(5, 11, 11, 0, 1),
                "ITTF Laws of Table Tennis 2026, điều 2.11, 2.12, 2.13",
            )
        },
        SportSpec {
            // BWF đổi sang 3×15 từ 04/01/2027, 3×21 vẫn là thể thức được công nhận.
            presets: vec![preset("bwf15", sets(3, 15, 15, 21, 0))],
            ..spec(
                Badminton,
                Sets,
                &[1],
                sets(3, 21, 21, 30, 0),
                "BWF Laws of Badminton, luật 7 và thông báo 3×15 ngày 26/04/2026",
            )
        },
        SportSpec {
            presets: vec![preset("bo3", sets(3, 11, 11, 0, 0))],
            ..spec(
                Squash,
                Sets,
                &[1],
                sets(5, 11, 11, 0, 0),
                "World Squash Rules of Singles Squash 2025, điều 2.2 và 2.3",
            )
        },
        SportSpec {
            timeouts_reset: 1,
            presets: vec![preset(
                "rally21",
                Rules {
                    doubles: true,
                    ..sets(1, 21, 21, 0, 2)
                },
            )],
            ..spec(
                Pickleball,
                Sets,
                &[1],
                Rules {
                    side_out: true,
                    doubles: true,
                    ..sets(3, 11, 11, 0, 2)
                },
                "USA Pickleball Official Rulebook, mục 4 và 12",
            )
        },
        SportSpec {
            presets: vec![
                preset("bo5", tennis(5, Deuce::Advantage)),
                preset(
                    "slam",
                    Rules {
                        final_set: FinalSet::LongTiebreak,
                        ..tennis(5, Deuce::Advantage)
                    },
                ),
                preset(
                    "doubles",
                    Rules {
                        final_set: FinalSet::MatchTiebreak,
                        doubles: true,
                        ..tennis(3, Deuce::Golden)
                    },
                ),
            ],
            ..spec(
                Tennis,
                Scoring::Tennis,
                &[1],
                tennis(3, Deuce::Advantage),
                "ITF Rules of Tennis 2026, luật 5, 6, 7, 14 và phụ lục V",
            )
        },
        SportSpec {
            presets: vec![
                preset(
                    "golden",
                    Rules {
                        doubles: true,
                        ..tennis(3, Deuce::Golden)
                    },
                ),
                preset(
                    "advantage",
                    Rules {
                        doubles: true,
                        ..tennis(3, Deuce::Advantage)
                    },
                ),
            ],
            ..spec(
                Padel,
                Scoring::Tennis,
                &[1],
                Rules {
                    doubles: true,
                    ..tennis(3, Deuce::Star)
                },
                "FIP Rules of Padel 01.01.2026, phần Scoring, lựa chọn 1 đến 3",
            )
        },
        SportSpec {
            presets: vec![preset(
                "legs",
                Rules {
                    best_of: 1,
                    legs: 11,
                    start: 501,
                    double_out: true,
                    ..Rules::NONE
                },
            )],
            ..spec(
                Darts,
                Scoring::Darts,
                &[],
                Rules {
                    best_of: 3,
                    legs: 5,
                    start: 501,
                    double_out: true,
                    ..Rules::NONE
                },
                "WDF Playing and Tournament Rules, điều 2.02, 2.05, 2.09, 3.01",
            )
        },
        SportSpec {
            fouls: Knockdowns,
            presets: vec![preset("olympic", bout(3, 3)), preset("ten", bout(10, 3))],
            ..spec(
                Boxing,
                Rounds,
                &[],
                bout(12, 3),
                "Nevada/ABC Unified Championship Rules, điều 2 và 5",
            )
        },
        SportSpec {
            fouls: Takedowns,
            presets: vec![preset("title", bout(5, 5))],
            ..spec(
                Mma,
                Rounds,
                &[],
                bout(3, 5),
                "ABC Unified Rules of MMA, phần Rounds và Judging",
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_all_28_sports_in_six_groups() {
        assert_eq!(SPORTS.len(), 28);
        let count = |scoring| SPORTS.iter().filter(|s| s.scoring == scoring).count();
        let groups = [
            Scoring::Goals,
            Scoring::Points,
            Scoring::Sets,
            Scoring::Tennis,
            Scoring::Darts,
            Scoring::Rounds,
        ];
        assert_eq!(groups.map(count), [11, 6, 6, 2, 1, 2]);
        for spec in SPORTS.iter() {
            assert_eq!(find(spec.sport), spec, "không môn nào khai hai lần");
            assert!(!spec.source.is_empty());
            // Luật có sẵn phải đi qua được chính bộ lọc của nó.
            assert_eq!(spec.rules.clone().tidy(spec.sport), spec.rules);
            for preset in &spec.presets {
                let rules = preset.rules.clone().tidy(spec.sport);
                assert_eq!(rules, preset.rules, "{:?} {}", spec.sport, preset.id);
            }
        }
    }

    #[test]
    fn odd_rules_are_brought_back_into_range() {
        let wild = Rules {
            best_of: 4,
            target: 0,
            final_target: 500,
            cap: 3,
            win_by: 9,
            periods: 7,
            ..Rules::NONE
        };
        let rules = wild.tidy(Sport::Volleyball);
        assert_eq!((rules.best_of, rules.target, rules.win_by), (5, 1, 2));
        assert_eq!((rules.final_target, rules.cap, rules.periods), (99, 99, 0));
    }
}
