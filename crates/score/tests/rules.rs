//! Ca thử luật của cả 28 môn (FR-60). Điều khoản đối chiếu ghi ngay ở từng ca. Danh sách văn bản
//! nằm ở `SportSpec::source` và mục 15.5 của đặc tả.

use score::{
    ClockOrder, Deuce, FinalSet, Finish, Half, MAX_UNDO, Match, Order, Refused, Rules, SPORTS,
    Side::{self, Away, Home},
    Sport,
};

struct Table {
    game: Match,
    now: i64,
}

fn table(sport: Sport) -> Table {
    Table {
        game: Match::new(sport),
        now: 1_000_000,
    }
}

fn with(sport: Sport, change: impl FnOnce(&mut Rules)) -> Table {
    let mut table = table(sport);
    let mut rules = table.game.rules.clone();
    change(&mut rules);
    table.game.set_rules(rules);
    table
}

fn preset(sport: Sport, id: &str) -> Table {
    let mut table = table(sport);
    let presets = &table.game.spec().presets;
    let rules = presets.iter().find(|p| p.id == id).unwrap().rules.clone();
    table.game.set_rules(rules);
    table
}

impl Table {
    fn does(&mut self, order: Order) -> Result<(), Refused> {
        self.game.apply(order, self.now)
    }

    fn ok(&mut self, order: Order) -> &mut Self {
        if let Err(refused) = self.does(order) {
            panic!("{order:?}: {refused:?} khi {:?}", self.game.game);
        }
        self
    }

    fn add(&mut self, side: Side, value: i16) -> &mut Self {
        self.ok(Order::Add { side, value })
    }

    /// Ghi liên tiếp nhiều điểm.
    fn points(&mut self, side: Side, count: u16) -> &mut Self {
        for _ in 0..count {
            self.add(side, 1);
        }
        self
    }

    /// Hai bên lần lượt ghi tới tỷ số này mà chưa ai thắng.
    fn level(&mut self, each: u16) -> &mut Self {
        while self.score() != [each, each] {
            self.add(Home, 1).add(Away, 1);
        }
        self
    }

    fn next(&mut self) -> &mut Self {
        self.ok(Order::Next)
    }

    fn undo(&mut self) -> &mut Self {
        self.ok(Order::Undo)
    }

    fn score(&self) -> [u16; 2] {
        self.game.game.score
    }

    fn sets(&self) -> [u8; 2] {
        self.game.game.sets
    }

    fn parts(&self) -> Vec<[u16; 2]> {
        self.game.game.parts.iter().map(|p| p.points).collect()
    }

    fn over(&self) -> Option<(Option<Side>, Finish)> {
        self.game.game.over.map(|end| (end.winner, end.by))
    }

    fn serving(&self) -> Option<Side> {
        self.game.game.serving
    }

    /// Thắng trắng một game quần vợt.
    fn love_game(&mut self, side: Side) -> &mut Self {
        self.points(side, 4)
    }

    fn love_games(&mut self, side: Side, count: usize) -> &mut Self {
        for _ in 0..count {
            self.love_game(side);
        }
        self
    }

    fn labels(&self) -> [String; 2] {
        Side::BOTH.map(|side| self.game.point_label(side))
    }

    fn throw(&mut self, side: Side, value: u16) -> &mut Self {
        self.ok(Order::Throw { side, value })
    }
}

fn won(side: Side) -> Option<(Option<Side>, Finish)> {
    Some((Some(side), Finish::Score))
}

// Bàn thắng: +1

/// IFAB luật 7 và 10: hai hiệp 45 phút, hòa thì hiệp phụ 2 × 15 phút đá đủ, rồi luân lưu.
#[test]
fn football_goes_through_extra_time_and_penalties() {
    let mut t = table(Sport::Football);
    assert_eq!(t.game.clock.seconds(t.now), 0);
    t.add(Home, 1).add(Away, 1).next();
    assert_eq!(
        t.game.clock.seconds(t.now),
        45 * 60,
        "hiệp hai nối từ phút 45"
    );
    t.next();
    assert_eq!(
        (t.game.game.period, t.game.clock.seconds(t.now)),
        (3, 90 * 60)
    );
    // Dẫn trước ở hiệp phụ thứ nhất vẫn phải đá hiệp phụ thứ hai.
    t.add(Home, 1).next();
    assert_eq!((t.over(), t.game.clock.seconds(t.now)), (None, 105 * 60));
    t.add(Away, 1);
    let kick = |side| Order::Penalty { side, value: 1 };
    t.ok(kick(Home)).ok(kick(Home)).ok(kick(Away));
    t.ok(Order::Finish {
        winner: None,
        by: Finish::Score,
    });
    assert_eq!(t.over(), Some((Some(Home), Finish::Penalties)));
    assert_eq!(t.parts(), [[1, 1], [0, 0], [1, 0]]);
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 1
        }),
        Err(Refused::Over)
    );
    // Hòa ở vòng bảng thì kết thúc hòa.
    let mut t = table(Sport::Football);
    t.next().ok(Order::Finish {
        winner: None,
        by: Finish::Score,
    });
    assert_eq!(t.over(), Some((None, Finish::Draw)));
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 2
        }),
        Err(Refused::Over)
    );
}

/// FIFA Futsal luật 7, 12, 13: 2 × 20 phút, lỗi cộng dồn theo hiệp, từ lỗi thứ sáu bị đá phạt.
#[test]
fn futsal_counts_accumulated_fouls_per_half() {
    let mut t = table(Sport::Futsal);
    let foul = Order::Foul {
        side: Away,
        value: 1,
    };
    for _ in 0..4 {
        t.ok(foul);
    }
    assert!(!t.game.in_penalty(Away));
    t.ok(foul);
    assert!(t.game.in_penalty(Away), "đủ 5 lỗi, lỗi thứ sáu là đá phạt");
    t.ok(Order::Timeout {
        side: Home,
        value: 1,
    });
    assert_eq!(
        t.does(Order::Timeout {
            side: Home,
            value: 1
        }),
        Err(Refused::BadValue)
    );
    t.next();
    assert_eq!((t.game.game.fouls, t.game.game.timeouts), ([0, 0], [0, 0]));
    assert_eq!(t.game.clock.seconds(t.now), 20 * 60);
    // Hiệp phụ tính tiếp lỗi của hiệp hai, và không có hội ý.
    t.ok(foul).next();
    assert_eq!(t.game.game.fouls, [0, 1]);
    assert_eq!(
        t.does(Order::Timeout {
            side: Home,
            value: 1
        }),
        Err(Refused::BadValue)
    );
}

/// IHF 2:1, 2:2: 2 × 30 phút, hiệp phụ 2 × 5 phút.
#[test]
fn handball_plays_overtime_in_two_halves() {
    let mut t = table(Sport::Handball);
    t.points(Home, 25).next().points(Away, 25).next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (3, 3600));
    t.add(Home, 1).next();
    assert_eq!((t.over(), t.game.clock.seconds(t.now)), (None, 3900));
    t.next();
    assert_eq!(t.over(), won(Home));
    assert_eq!(t.parts(), [[25, 0], [0, 25], [1, 0], [0, 0]]);
}

/// IIHF: 3 × 20 phút đếm lùi, hiệp phụ ai ghi trước thì thắng.
#[test]
fn ice_hockey_ends_on_the_first_overtime_goal() {
    let mut t = table(Sport::IceHockey);
    t.add(Home, 1).next().next().add(Away, 1).next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (4, 300));
    t.add(Away, 1);
    assert_eq!((t.over(), t.score()), (won(Away), [1, 2]));
    t.undo();
    assert_eq!((t.over(), t.score()), (None, [1, 1]));
}

/// FIH 5.1: bốn hiệp 15 phút, không có hiệp phụ, hòa thì luân lưu.
#[test]
fn field_hockey_has_quarters_and_a_shootout() {
    let mut t = table(Sport::FieldHockey);
    t.next().next().next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (4, 900));
    assert_eq!(t.does(Order::Next), Err(Refused::Tied));
    t.ok(Order::Penalty {
        side: Away,
        value: 1,
    });
    t.ok(Order::Finish {
        winner: None,
        by: Finish::Score,
    });
    assert_eq!(t.over(), Some((Some(Away), Finish::Penalties)));
}

/// IFF 201, 203: 3 × 20 phút, hiệp phụ 10 phút bàn thắng vàng.
#[test]
fn floorball_overtime_is_sudden_victory() {
    let mut t = table(Sport::Floorball);
    t.next().next().next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (4, 600));
    t.add(Home, 1);
    assert_eq!(t.over(), won(Home));
}

/// World Aquatics: bốn hiệp 8 phút, hòa thì ném luân lưu.
#[test]
fn water_polo_has_four_eight_minute_periods() {
    let mut t = table(Sport::WaterPolo);
    assert_eq!(t.game.clock.seconds(t.now), 480);
    t.points(Home, 9)
        .next()
        .next()
        .next()
        .points(Away, 8)
        .next();
    assert_eq!((t.over(), t.score()), (won(Home), [9, 8]));
    let timeouts = Order::Timeout {
        side: Home,
        value: 1,
    };
    let mut t = table(Sport::WaterPolo);
    t.ok(timeouts).next().ok(timeouts).next();
    assert_eq!(
        t.does(timeouts),
        Err(Refused::BadValue),
        "hai lần cho cả trận"
    );
}

/// World Lacrosse 29.1, 31.1: 4 × 15 phút, hiệp phụ 4 phút, bàn đầu tiên thắng.
#[test]
fn lacrosse_overtime_is_four_minutes_of_sudden_victory() {
    let mut t = table(Sport::Lacrosse);
    t.next().next().next().next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (5, 240));
    // Hết hiệp phụ vẫn hòa thì thêm hiệp nữa.
    t.next().add(Away, 1);
    assert_eq!((t.game.game.period, t.over()), (6, won(Away)));
}

fn side_out(t: &mut Table) {
    for _ in 0..3 {
        t.ok(Order::Out);
    }
}

/// Bóng chày: 9 inning, đội nhà dẫn thì không đánh lượt cuối, vượt lên ở lượt cuối là xong.
#[test]
fn baseball_innings_walk_offs_and_extra_innings() {
    let mut t = table(Sport::Baseball);
    // Ba strike một out, bốn ball thì bảng đếm về 0.
    for order in [Order::Strike, Order::Ball, Order::Strike, Order::Strike] {
        t.ok(order);
    }
    let count = t.game.game.count;
    assert_eq!((count.outs, count.balls, count.strikes), (1, 0, 0));
    for _ in 0..4 {
        t.ok(Order::Ball);
    }
    assert_eq!((t.game.game.count.balls, t.game.game.count.outs), (0, 1));
    t.ok(Order::Out);
    t.add(Away, 1).ok(Order::Out);
    assert_eq!(
        (t.game.game.count.half, t.game.game.period),
        (Half::Bottom, 1)
    );
    t.add(Home, 1).add(Home, 1);
    side_out(&mut t);
    assert_eq!((t.game.game.count.half, t.game.game.period), (Half::Top, 2));
    assert_eq!(t.parts(), [[2, 1]]);
    // Đội khách không ghi được ở đầu inning 9 thì đội nhà thắng luôn.
    for _ in 0..7 {
        side_out(&mut t);
        side_out(&mut t);
    }
    assert_eq!((t.game.game.period, t.over()), (9, None));
    side_out(&mut t);
    assert_eq!((t.over(), t.score()), (won(Home), [2, 1]));

    // Hòa thì đánh thêm inning. Đội nhà vượt lên ở cuối inning 10 là hết trận ngay.
    let mut t = table(Sport::Baseball);
    for _ in 0..18 {
        side_out(&mut t);
    }
    assert_eq!((t.game.game.period, t.over()), (10, None));
    side_out(&mut t);
    t.add(Home, 1);
    assert_eq!((t.over(), t.parts().len()), (won(Home), 10));
    t.undo();
    assert_eq!((t.over(), t.score(), t.parts().len()), (None, [0, 0], 10));
}

/// WBSC Softball 1.2 và 1.2.3: 7 inning, cách 7 điểm sau 5 inning thì kết thúc sớm.
#[test]
fn softball_has_seven_innings_and_a_run_ahead_rule() {
    let mut t = table(Sport::Softball);
    t.points(Away, 7);
    for _ in 0..9 {
        side_out(&mut t);
    }
    assert_eq!(
        (t.game.game.period, t.over()),
        (5, None),
        "đội nhà còn lượt đánh"
    );
    side_out(&mut t);
    assert_eq!(t.over(), won(Away));

    let mut t = with(Sport::Softball, |rules| rules.run_ahead = false);
    t.points(Away, 7);
    for _ in 0..14 {
        side_out(&mut t);
    }
    assert_eq!((t.game.game.period, t.over()), (7, won(Away)));
}

#[test]
fn esports_ends_when_a_team_has_most_of_the_maps() {
    let mut t = table(Sport::Esports);
    t.add(Home, 1).add(Away, 1);
    assert_eq!(t.over(), None);
    t.add(Away, 1);
    assert_eq!((t.over(), t.score()), (won(Away), [1, 2]));
    let mut t = preset(Sport::Esports, "bo5");
    t.points(Home, 2);
    assert_eq!(t.over(), None);
    t.add(Home, 1);
    assert_eq!(t.over(), won(Home));
}

// Điểm có giá trị cố định

/// FIBA 8, 18.2.5, 41: 4 × 10 phút, hiệp phụ 5 phút, lỗi đếm theo hiệp.
#[test]
fn basketball_values_fouls_timeouts_and_overtime() {
    let mut t = table(Sport::Basketball);
    t.add(Home, 3).add(Home, 2).add(Away, 1);
    assert_eq!(t.score(), [5, 1]);
    for value in [0, 4, -2, 300] {
        assert_eq!(
            t.does(Order::Add { side: Home, value }),
            Err(Refused::BadValue)
        );
    }
    let foul = Order::Foul {
        side: Home,
        value: 1,
    };
    for _ in 0..4 {
        t.ok(foul);
    }
    assert!(t.game.in_penalty(Home) && !t.game.in_penalty(Away));
    let timeout = Order::Timeout {
        side: Home,
        value: 1,
    };
    t.ok(timeout).ok(timeout);
    assert_eq!(t.does(timeout), Err(Refused::BadValue));
    t.next();
    assert_eq!((t.game.game.fouls, t.game.game.timeouts), ([0, 0], [2, 0]));
    t.next();
    // Nửa sau được ba lần.
    t.ok(timeout).ok(timeout).ok(timeout);
    assert_eq!(t.does(timeout), Err(Refused::BadValue));
    t.next().ok(foul).add(Away, 2).add(Away, 2).next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (5, 300));
    assert_eq!(
        t.game.game.fouls,
        [1, 0],
        "hiệp phụ tính tiếp lỗi của hiệp 4"
    );
    t.ok(timeout).add(Away, 3).next();
    assert_eq!((t.over(), t.score()), (won(Away), [5, 8]));
}

/// FIBA 3x3: đạt 21 điểm là thắng, hiệp phụ ai ghi trước 2 điểm thì thắng.
#[test]
fn three_on_three_ends_at_21_or_two_overtime_points() {
    let mut t = table(Sport::Basketball3x3);
    assert_eq!(t.game.clock.seconds(t.now), 600);
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 3
        }),
        Err(Refused::BadValue)
    );
    for _ in 0..10 {
        t.add(Home, 2);
    }
    t.points(Away, 19);
    assert_eq!(t.over(), None);
    t.add(Home, 2);
    assert_eq!((t.over(), t.score()), (won(Home), [22, 19]));

    let mut t = table(Sport::Basketball3x3);
    t.points(Home, 15).points(Away, 15).next().add(Home, 1);
    assert_eq!(t.over(), None);
    t.add(Away, 1).add(Away, 1);
    assert_eq!((t.over(), t.score()), (won(Away), [16, 17]));
}

/// NFL luật 11: touchdown 6, field goal 3, safety 2, điểm thêm 1 hoặc 2.
#[test]
fn american_football_values() {
    let mut t = table(Sport::AmericanFootball);
    t.add(Home, 6).add(Home, 1).add(Away, 3).add(Away, 2);
    assert_eq!(t.score(), [7, 5]);
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 7
        }),
        Err(Refused::BadValue)
    );
    let timeout = Order::Timeout {
        side: Away,
        value: 1,
    };
    t.ok(timeout).ok(timeout).ok(timeout).next();
    assert_eq!(
        t.does(timeout),
        Err(Refused::BadValue),
        "ba lần cho mỗi nửa trận"
    );
    t.next().ok(timeout).next().next();
    assert_eq!(t.over(), won(Home));
}

/// World Rugby 8.1: try 5, conversion 2, penalty và drop goal 3, penalty try 7.
#[test]
fn rugby_union_values() {
    let mut t = table(Sport::RugbyUnion);
    t.add(Home, 5).add(Home, 2).add(Away, 3).add(Away, 7).next();
    assert_eq!((t.score(), t.game.clock.seconds(t.now)), ([7, 10], 2400));
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 4
        }),
        Err(Refused::BadValue)
    );
    t.next();
    assert_eq!(t.over(), won(Away));
}

/// Rugby league: try 4, conversion và penalty 2, drop goal 1. Hiệp phụ điểm vàng.
#[test]
fn rugby_league_values_and_golden_point() {
    let mut t = table(Sport::RugbyLeague);
    t.add(Home, 4)
        .add(Home, 2)
        .add(Away, 4)
        .add(Away, 2)
        .next()
        .next();
    assert_eq!((t.game.game.period, t.over()), (3, None));
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 5
        }),
        Err(Refused::BadValue)
    );
    t.add(Away, 1);
    assert_eq!((t.over(), t.score()), (won(Away), [6, 7]));
}

/// World Rugby, biến thể 7 người: hai hiệp 7 phút, hiệp phụ 5 phút ai ghi trước thì thắng.
#[test]
fn rugby_sevens_has_short_halves_and_sudden_death() {
    let mut t = table(Sport::RugbySevens);
    t.add(Home, 5).next();
    assert_eq!(t.game.clock.seconds(t.now), 420);
    t.add(Away, 5).next();
    assert_eq!((t.game.game.period, t.game.clock.seconds(t.now)), (3, 840));
    t.add(Home, 5);
    assert_eq!((t.over(), t.score()), (won(Home), [10, 5]));
}

// Theo set

/// FIVB luật 6: 25 điểm và hơn 2, set năm 15 điểm, không giới hạn.
#[test]
fn volleyball_needs_two_clear_points_and_a_short_fifth_set() {
    let mut t = table(Sport::Volleyball);
    t.level(24).add(Home, 1);
    assert_eq!(t.sets(), [0, 0], "25–24 chưa thắng");
    t.add(Away, 1).add(Away, 1).add(Away, 1);
    assert_eq!((t.sets(), t.score()), ([0, 1], [25, 27]));
    // Set vừa xong: người thứ hai bấm trùng điểm cuối thì điểm đó không rơi vào set sau.
    assert_eq!(
        t.does(Order::Add {
            side: Away,
            value: 1
        }),
        Err(Refused::Between)
    );
    t.next();
    assert_eq!((t.score(), t.game.game.period), ([0, 0], 2));
    t.points(Home, 25)
        .next()
        .points(Away, 25)
        .next()
        .points(Home, 25)
        .next();
    assert_eq!((t.sets(), t.game.game.period), ([2, 2], 5));
    t.level(14).add(Home, 1);
    assert_eq!(t.over(), None);
    t.add(Home, 1);
    assert_eq!((t.over(), t.sets()), (won(Home), [3, 2]));
    assert_eq!(t.parts().last(), Some(&[16, 14]));
    assert_eq!(t.does(Order::Next), Err(Refused::Over));
}

/// FIVB Beach luật 6: hai set 21 điểm, set ba 15 điểm.
#[test]
fn beach_volleyball_is_best_of_three() {
    let mut t = table(Sport::BeachVolleyball);
    t.points(Home, 21)
        .next()
        .points(Away, 21)
        .next()
        .points(Away, 14);
    assert_eq!(t.over(), None);
    t.add(Away, 1);
    assert_eq!((t.over(), t.sets()), (won(Away), [1, 2]));
}

/// ITTF 2.11, 2.13: 11 điểm hơn 2. Hai quả đổi giao, từ 10–10 mỗi bên một quả.
#[test]
fn table_tennis_service_changes_every_two_then_every_point() {
    let mut t = table(Sport::TableTennis);
    let mut order = vec![t.serving().unwrap()];
    while t.score() != [10, 10] {
        let side = if t.score()[0] <= t.score()[1] {
            Home
        } else {
            Away
        };
        t.add(side, 1);
        order.push(t.serving().unwrap());
    }
    for (index, side) in order.iter().enumerate().take(20) {
        let expected = if index / 2 % 2 == 0 { Home } else { Away };
        assert_eq!(*side, expected, "quả thứ {}", index + 1);
    }
    let after: Vec<_> = [Home, Away, Home]
        .into_iter()
        .map(|side| {
            let now = t.serving().unwrap();
            t.add(side, 1);
            now
        })
        .collect();
    assert_eq!(after, [Home, Away, Home]);
    assert_eq!(t.score(), [12, 11]);
    t.add(Home, 1);
    assert_eq!((t.sets(), t.parts()), ([1, 0], vec![[13, 11]]));
    t.next();
    assert_eq!(t.serving(), Some(Away), "game sau đổi bên giao trước");
    assert_eq!(preset(Sport::TableTennis, "bo7").game.rules.best_of, 7);
}

/// BWF: 21 điểm, hơn 2, chặn ở 30. Thể thức 3×15 từ 04/01/2027 chặn ở 21.
#[test]
fn badminton_caps_in_both_formats() {
    for (mut t, before, cap) in [
        (table(Sport::Badminton), 20, 30),
        (preset(Sport::Badminton, "bwf15"), 14, 21),
    ] {
        t.level(before).add(Home, 1);
        assert_eq!(t.sets(), [0, 0]);
        t.add(Away, 1).level(cap - 1).add(Away, 1);
        assert_eq!((t.sets(), t.score()), ([0, 1], [cap - 1, cap]));
        t.next();
        assert_eq!(
            t.serving(),
            Some(Away),
            "ai thắng game trước thì giao trước"
        );
        t.points(Away, before + 1);
        assert_eq!(t.over(), won(Away));
    }
}

/// World Squash 2.2, 2.3: 11 điểm, từ 10 đều phải hơn 2, thắng 3 trong 5.
#[test]
fn squash_needs_two_clear_points_from_ten_all() {
    let mut t = table(Sport::Squash);
    t.level(10).add(Home, 1).add(Away, 1).points(Away, 2);
    assert_eq!((t.sets(), t.score()), ([0, 1], [11, 13]));
    t.next().points(Away, 11).next().points(Away, 11);
    assert_eq!(t.over(), won(Away));
}

/// USA Pickleball mục 4: chỉ bên giao ghi điểm, đôi có hai người giao, bắt đầu ở 0–0–2.
#[test]
fn pickleball_scores_only_on_serve() {
    let mut t = table(Sport::Pickleball);
    let state = |t: &Table| (t.score(), t.serving().unwrap(), t.game.game.server_number);
    assert_eq!(state(&t), ([0, 0], Home, 2));
    t.add(Away, 1);
    assert_eq!(
        state(&t),
        ([0, 0], Away, 1),
        "lượt đầu chỉ có một người giao"
    );
    t.add(Away, 1);
    assert_eq!(state(&t), ([0, 1], Away, 1));
    t.add(Home, 1);
    assert_eq!(state(&t), ([0, 1], Away, 2));
    t.add(Home, 1);
    assert_eq!(state(&t), ([0, 1], Home, 1));
    t.undo().undo();
    assert_eq!(state(&t), ([0, 1], Away, 1), "hoàn tác cả lượt giao");
    t.points(Away, 9);
    for _ in 0..2 {
        t.add(Home, 1);
    }
    t.points(Home, 10);
    assert_eq!(t.score(), [10, 10]);
    t.add(Home, 1);
    assert_eq!(t.sets(), [0, 0]);
    t.add(Home, 1);
    assert_eq!((t.sets(), t.score()), ([1, 0], [12, 10]));
    t.next();
    assert_eq!(state(&t), ([0, 0], Away, 2));

    // Đánh đơn: mất giao là đổi bên ngay.
    let mut t = with(Sport::Pickleball, |rules| rules.doubles = false);
    t.add(Away, 1);
    assert_eq!(state(&t), ([0, 0], Away, 1));
    // Tính điểm mọi pha bóng.
    let mut t = preset(Sport::Pickleball, "rally21");
    t.points(Away, 21);
    assert_eq!(t.over(), won(Away));
}

// Quần vợt

/// ITF 5a, 5b, 6b, 14: lợi thế, tiebreak ở 6–6, thứ tự giao trong tiebreak.
#[test]
fn tennis_games_sets_and_the_tiebreak() {
    let mut t = table(Sport::Tennis);
    let mut shown = Vec::new();
    for side in [Home, Away, Home, Away, Home, Away, Home, Away, Away] {
        t.add(side, 1);
        shown.push(t.labels().join("-"));
    }
    let wanted = [
        "15-0", "15-15", "30-15", "30-30", "40-30", "40-40", "AD-40", "40-40", "40-AD",
    ];
    assert_eq!(shown, wanted);
    t.add(Away, 1);
    assert_eq!((t.game.game.games, t.serving()), ([0, 1], Some(Away)));
    // 5–5, 6–5, 6–6 rồi mới tiebreak.
    t.love_game(Home);
    for _ in 0..4 {
        t.love_game(Home).love_game(Away);
    }
    t.love_game(Home);
    assert_eq!((t.game.game.games, t.sets()), ([6, 5], [0, 0]));
    assert!(!t.game.game.tiebreak);
    t.love_game(Away);
    assert!(t.game.game.tiebreak);
    let first = t.serving().unwrap();
    let mut servers = vec![first];
    for side in [Home, Away, Home, Away, Home, Away] {
        t.add(side, 1);
        servers.push(t.serving().unwrap());
    }
    let other = first.other();
    assert_eq!(servers, [first, other, other, first, first, other, other]);
    t.level(6).add(Home, 1);
    assert_eq!(t.sets(), [0, 0], "7–6 trong tiebreak chưa thắng");
    t.add(Home, 1);
    assert_eq!((t.sets(), t.parts()), ([1, 0], vec![[7, 6]]));
    assert_eq!(t.game.game.parts[0].tiebreak, Some([8, 6]));
    t.next();
    assert_eq!(
        t.serving(),
        Some(other),
        "bên đỡ đầu tiebreak giao đầu set sau"
    );
    t.love_games(Home, 6);
    assert_eq!(t.over(), won(Home));
}

#[test]
fn tennis_final_set_variants_and_no_ad() {
    let to_last_set = |t: &mut Table| {
        t.love_games(Home, 6).next().love_games(Away, 6).next();
    };
    let level_games = |t: &mut Table| {
        for _ in 0..6 {
            t.love_game(Home).love_game(Away);
        }
    };
    // Tiebreak 10 điểm ở 6–6 của set cuối.
    let mut t = with(Sport::Tennis, |r| r.final_set = FinalSet::LongTiebreak);
    to_last_set(&mut t);
    level_games(&mut t);
    t.points(Home, 9);
    assert_eq!(t.over(), None);
    t.add(Home, 1);
    assert_eq!(t.over(), won(Home));
    // Không có tiebreak ở set cuối.
    let mut t = with(Sport::Tennis, |r| r.final_set = FinalSet::Advantage);
    to_last_set(&mut t);
    level_games(&mut t);
    assert!(!t.game.game.tiebreak);
    t.love_game(Home);
    assert_eq!(t.over(), None);
    t.love_game(Home);
    assert_eq!((t.over(), t.parts()[2]), (won(Home), [8, 6]));
    // Đôi: No-Ad, thay set ba bằng tiebreak 10 điểm.
    let mut t = preset(Sport::Tennis, "doubles");
    t.level(3);
    assert!(t.game.deciding_point());
    t.add(Away, 1);
    assert_eq!(t.game.game.games, [0, 1]);
    t.love_games(Away, 5).next().love_games(Home, 6).next();
    assert!(t.game.game.tiebreak);
    t.level(9).add(Away, 1);
    assert_eq!(t.over(), None);
    t.add(Away, 1);
    assert_eq!(
        (t.over(), t.game.game.parts[2].tiebreak),
        (won(Away), Some([9, 11]))
    );
}

/// FIP 2026: star point sau hai lần lợi thế không thành. Golden point và lợi thế là lựa chọn khác.
#[test]
fn padel_star_point_comes_after_two_lost_advantages() {
    let mut t = table(Sport::Padel);
    assert_eq!(t.game.rules.deuce, Deuce::Star);
    t.level(3).add(Home, 1);
    assert_eq!(t.labels(), ["AD", "40"]);
    t.add(Away, 1).add(Away, 1);
    assert_eq!(
        (t.labels(), t.game.deciding_point()),
        (["40".into(), "AD".into()], false)
    );
    t.add(Home, 1);
    assert!(t.game.deciding_point());
    t.add(Home, 1);
    assert_eq!(t.game.game.games, [1, 0]);
    // Thắng ngay ở lợi thế đầu tiên thì không cần tới star point.
    t.level(3).points(Away, 2);
    assert_eq!(t.game.game.games, [1, 1]);
    let mut t = preset(Sport::Padel, "golden");
    t.level(3).add(Away, 1);
    assert_eq!(t.game.game.games, [0, 1]);
    let mut t = preset(Sport::Padel, "advantage");
    t.level(6);
    assert!(!t.game.deciding_point());
    t.add(Away, 1);
    assert_eq!(t.game.game.games, [0, 0]);
}

// Phi tiêu

/// WDF 2.02, 2.05, 2.09: phải kết thúc bằng ô đôi, quá điểm thì lượt đó không tính.
#[test]
fn darts_busts_checkouts_legs_and_sets() {
    let mut t = table(Sport::Darts);
    assert_eq!(
        t.does(Order::Throw {
            side: Away,
            value: 60
        }),
        Err(Refused::NotYourTurn)
    );
    for value in [181, 179, 178, 176, 175, 173, 172, 169, 166, 163] {
        assert_eq!(
            t.does(Order::Throw { side: Home, value }),
            Err(Refused::BadValue)
        );
    }
    t.throw(Home, 180)
        .throw(Away, 0)
        .throw(Home, 180)
        .throw(Away, 0);
    assert_eq!(t.score(), [141, 501]);
    // Quá điểm, còn đúng 1, hoặc về 0 bằng số không thể kết thúc: giữ nguyên số cũ, mất lượt.
    t.throw(Home, 142)
        .throw(Away, 0)
        .throw(Home, 140)
        .throw(Away, 0);
    assert_eq!(
        (t.score(), t.game.game.last),
        ([141, 501], [Some(0), Some(0)])
    );
    t.ok(Order::Bust { side: Home })
        .throw(Away, 100)
        .throw(Home, 141);
    assert_eq!((t.score(), t.game.game.games), ([0, 401], [1, 0]));
    assert_eq!(
        t.does(Order::Throw {
            side: Away,
            value: 1
        }),
        Err(Refused::Between)
    );
    // Leg sau đổi người ném trước.
    t.next();
    assert_eq!((t.score(), t.serving()), ([501, 501], Some(Away)));

    let mut t = table(Sport::Darts);
    t.ok(Order::Set {
        side: Home,
        value: 159,
    })
    .throw(Home, 159);
    assert_eq!(t.score(), [159, 501], "159 không kết thúc bằng ô đôi được");
    let leg = |t: &mut Table, side: Side| {
        if t.serving() != Some(side) {
            t.throw(side.other(), 0);
        }
        t.ok(Order::Set { side, value: 40 }).throw(side, 40);
    };
    for _ in 0..3 {
        leg(&mut t, Away);
        if t.sets() == [0, 0] {
            t.next();
        }
    }
    assert_eq!((t.sets(), t.parts()), ([0, 1], vec![[0, 3]]));
    t.next();
    assert_eq!((t.game.game.games, t.serving()), ([0, 0], Some(Away)));
    // Hoàn tác về lại leg cuối của set trước.
    t.undo().undo();
    assert_eq!(
        (t.sets(), t.game.game.games, t.score()[1]),
        ([0, 0], [0, 2], 40)
    );
    t.throw(Away, 40).next();
    for _ in 0..3 {
        leg(&mut t, Away);
        if t.over().is_none() {
            t.next();
        }
    }
    assert_eq!((t.over(), t.sets()), (won(Away), [0, 2]));
    // Kết thúc thẳng thì không cần ô đôi.
    let mut t = with(Sport::Darts, |rules| rules.double_out = false);
    t.ok(Order::Set {
        side: Home,
        value: 180,
    })
    .throw(Home, 180);
    assert_eq!(t.game.game.games, [1, 0]);
}

// Theo hiệp đấu

/// Nevada/ABC điều 2 và 5: 12 hiệp 3 phút, 10 điểm bắt buộc.
#[test]
fn boxing_uses_the_ten_point_must_system() {
    let mut t = table(Sport::Boxing);
    assert_eq!(t.game.clock.seconds(t.now), 180);
    assert_eq!(
        t.does(Order::Add {
            side: Home,
            value: 1
        }),
        Err(Refused::NotThisSport)
    );
    for (home, away) in [(8, 8), (11, 10), (10, 5)] {
        assert_eq!(t.does(Order::Cards { home, away }), Err(Refused::BadValue));
    }
    assert_eq!(t.does(Order::Next), Err(Refused::NotFinished));
    t.ok(Order::Foul {
        side: Away,
        value: 1,
    });
    t.ok(Order::Cards { home: 10, away: 8 });
    assert_eq!(
        t.does(Order::Cards { home: 10, away: 9 }),
        Err(Refused::Between)
    );
    for _ in 0..11 {
        t.next().ok(Order::Cards { home: 9, away: 10 });
    }
    assert_eq!(t.score(), [109, 118]);
    assert_eq!(t.over(), Some((Some(Away), Finish::Decision)));
    let mut t = preset(Sport::Boxing, "olympic");
    for round in 0..3 {
        if round > 0 {
            t.next();
        }
        t.ok(Order::Cards { home: 10, away: 10 });
    }
    assert_eq!(t.over(), Some((None, Finish::Draw)));
}

/// ABC MMA: 3 hiệp 5 phút, trận tranh đai 5 hiệp, có thể kết thúc sớm.
#[test]
fn mma_can_end_early() {
    let mut t = table(Sport::Mma);
    assert_eq!(
        (t.game.rules.periods, t.game.clock.seconds(t.now)),
        (3, 300)
    );
    t.ok(Order::Clock {
        order: ClockOrder::Start,
    });
    t.now += 130_000;
    let early = Order::Finish {
        winner: None,
        by: Finish::Submission,
    };
    assert_eq!(t.does(early), Err(Refused::BadValue), "phải nói ai thắng");
    t.ok(Order::Finish {
        winner: Some(Away),
        by: Finish::Submission,
    });
    assert_eq!(t.over(), Some((Some(Away), Finish::Submission)));
    t.now += 60_000;
    assert_eq!(
        t.game.clock.seconds(t.now),
        170,
        "đồng hồ dừng lúc kết thúc"
    );
    assert_eq!(preset(Sport::Mma, "title").game.rules.periods, 5);
}

// Hoàn tác

#[test]
fn undo_crosses_set_boundaries_exactly() {
    let mut t = table(Sport::Volleyball);
    t.points(Home, 25);
    let ended = t.game.game.clone();
    t.next().add(Away, 1).undo().undo();
    assert_eq!(t.game.game, ended);
    t.undo();
    assert_eq!((t.score(), t.sets(), t.parts().len()), ([24, 0], [0, 0], 0));

    // Quần vợt: về lại 40–0 của game cuối set.
    let mut t = table(Sport::Tennis);
    t.love_games(Home, 6).next().undo().undo();
    assert_eq!(
        (t.game.game.games, t.labels()),
        ([5, 0], ["40".into(), "0".into()])
    );
}

#[test]
fn undo_leaves_a_running_clock_alone_but_restores_a_period_change() {
    let mut t = table(Sport::Basketball);
    t.ok(Order::Clock {
        order: ClockOrder::Start,
    })
    .add(Home, 2);
    t.now += 90_000;
    t.undo();
    assert_eq!((t.score(), t.game.clock.seconds(t.now)), ([0, 0], 510));
    assert!(t.game.clock.running());
    // Lỡ bấm sang hiệp: lấy lại đúng đồng hồ đang chạy.
    t.next();
    assert_eq!(
        (t.game.clock.seconds(t.now), t.game.clock.running()),
        (600, false)
    );
    t.now += 10_000;
    t.undo();
    assert_eq!(
        (t.game.clock.seconds(t.now), t.game.clock.running()),
        (500, true)
    );
}

#[test]
fn keeps_one_hundred_steps_and_forgets_refused_orders() {
    let mut t = table(Sport::Handball);
    for _ in 0..MAX_UNDO + 5 {
        t.add(Home, 1);
    }
    assert_eq!(
        t.does(Order::Add {
            side: Away,
            value: -1
        }),
        Err(Refused::BadValue)
    );
    for _ in 0..MAX_UNDO {
        t.undo();
    }
    assert_eq!(t.score(), [5, 0]);
    assert_eq!(t.does(Order::Undo), Err(Refused::NothingToUndo));
    // Đổi môn nhầm cũng lấy lại được.
    t.game.set_sport(Sport::Darts);
    assert_eq!(t.score(), [501, 501]);
    t.undo();
    assert_eq!((t.game.sport, t.score()), (Sport::Handball, [5, 0]));
}

#[test]
fn correcting_a_goal_keeps_the_period_totals_true() {
    let mut t = table(Sport::Handball);
    t.points(Home, 2).next().add(Home, -1);
    assert_eq!((t.score(), t.parts()), ([1, 0], vec![[1, 0]]));
    t.ok(Order::Set {
        side: Home,
        value: 4,
    });
    assert_eq!(t.game.game.this_period(), [3, 0]);
}

/// Lệnh ngẫu nhiên trên cả 28 môn: không bao giờ hỏng, và hoàn tác luôn về đúng chỗ cũ.
#[test]
fn random_orders_never_break_any_sport() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    for spec in SPORTS.iter() {
        let mut game = Match::new(spec.sport);
        let mut now = 0;
        for _ in 0..3000 {
            now += random(5000) as i64;
            let side = if random(2) == 0 { Home } else { Away };
            let order = match random(18) {
                0..=6 => Order::Add {
                    side,
                    value: spec.values.first().map_or(1, |_| random(9) as i16 - 1),
                },
                7 => Order::Throw {
                    side,
                    value: random(200) as u16,
                },
                8 => Order::Bust { side },
                9 => Order::Cards {
                    home: 6 + random(6) as u8,
                    away: 10,
                },
                10 => Order::Next,
                11 => Order::Out,
                12 => Order::Foul {
                    side,
                    value: random(3) as i8 - 1,
                },
                13 => Order::Set {
                    side,
                    value: random(200) as u16,
                },
                14 => Order::Clock {
                    order: ClockOrder::Toggle,
                },
                15 => Order::Serve { side },
                16 => Order::Strike,
                _ => Order::Timeout { side, value: 1 },
            };
            let before = game.game.clone();
            if game.apply(order, now).is_ok() && !matches!(order, Order::Clock { .. }) {
                let after = game.game.clone();
                game.apply(Order::Undo, now).unwrap();
                assert_eq!(game.game, before, "{:?} {order:?}", spec.sport);
                game.apply(order, now).unwrap();
                assert_eq!(game.game, after);
            }
            let goals = spec.values.len() > 1;
            if goals {
                let parts: u16 = game.game.parts.iter().map(|p| p.points[0]).sum();
                assert!(parts <= game.game.score[0], "{:?}", spec.sport);
            }
            if game.game.over.is_some() {
                game.apply(Order::New, now).unwrap();
            }
        }
        // Ghi xuống file rồi đọc lại phải giống hệt.
        let text = serde_json::to_string(&game).unwrap();
        assert_eq!(serde_json::from_str::<Match>(&text).unwrap(), game);
    }
}

/// Sửa luật giữa trận không phải một bước hoàn tác, nên hoàn tác điểm số không được lặng lẽ trả lại
/// luật cũ.
#[test]
fn undoing_a_point_keeps_rules_changed_after_it() {
    let mut game = Match::new(Sport::Volleyball);
    let add = Order::Add {
        side: Side::Home,
        value: 1,
    };
    game.apply(add, 0).unwrap();
    let short = Rules {
        best_of: 3,
        ..game.rules.clone()
    };
    game.set_rules(short.clone());
    game.apply(add, 0).unwrap();
    game.apply(Order::Undo, 0).unwrap();
    game.apply(Order::Undo, 0).unwrap();
    assert_eq!(game.game.score, [0, 0]);
    assert_eq!(game.rules, short);
    // Đổi môn là một bước: hoàn tác thì về đúng môn và luật trước đó.
    game.set_sport(Sport::Tennis);
    game.apply(Order::Undo, 0).unwrap();
    assert_eq!((game.sport, &game.rules), (Sport::Volleyball, &short));
}
