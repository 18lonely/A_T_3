//! Phi tiêu, bóng chày và chấm điểm từng hiệp của quyền Anh, MMA.

use crate::{
    Finish, Game, Half, Rules, Side, Sport,
    game::{Count, Part},
    matches::Refused,
};

/// Không có ba mũi nào cộng lại thành các số này.
const IMPOSSIBLE: [u16; 9] = [163, 166, 169, 172, 173, 175, 176, 178, 179];
/// Không kết thúc được bằng ô đôi trong ba mũi, dù nhỏ hơn 170.
const NO_DOUBLE_OUT: [u16; 7] = [159, 162, 163, 165, 166, 168, 169];

fn checks_out(value: u16, double_out: bool) -> bool {
    !double_out || (2..=170).contains(&value) && !NO_DOUBLE_OUT.contains(&value)
}

/// Một lượt ba mũi. Quá điểm thì lượt đó không tính (WDF 2.05).
pub fn throw(game: &mut Game, rules: &Rules, side: Side, value: u16) -> Result<(), Refused> {
    if game.serving != Some(side) {
        return Err(Refused::NotYourTurn);
    }
    if value > 180 || IMPOSSIBLE.contains(&value) {
        return Err(Refused::BadValue);
    }
    let left = game.score[side.index()].checked_sub(value);
    let left = left.filter(|left| match left {
        0 => checks_out(value, rules.double_out),
        1 => !rules.double_out,
        _ => true,
    });
    let Some(left) = left else {
        return bust(game, side);
    };
    game.score[side.index()] = left;
    game.last[side.index()] = Some(value);
    game.serving = Some(side.other());
    if left == 0 {
        game.games[side.index()] += 1;
        if game.games[side.index()] > rules.legs / 2 {
            let part = Part {
                points: game.games.map(u16::from),
                tiebreak: None,
            };
            game.take_set(side, part, rules.best_of);
        } else {
            game.between = true;
        }
    }
    Ok(())
}

pub fn bust(game: &mut Game, side: Side) -> Result<(), Refused> {
    if game.serving != Some(side) {
        return Err(Refused::NotYourTurn);
    }
    game.last[side.index()] = Some(0);
    game.serving = Some(side.other());
    Ok(())
}

pub fn next_leg(game: &mut Game, rules: &Rules) {
    let set_done = game.games.iter().any(|legs| *legs > rules.legs / 2);
    if set_done {
        game.period += 1;
        game.games = [0, 0];
        game.set_first = game.set_first.map(Side::other);
        game.first = game.set_first;
    } else {
        game.first = game.first.map(Side::other);
    }
    game.serving = game.first;
    game.score = [rules.start; 2];
    game.last = [None, None];
    game.between = false;
}

/// Thẻ điểm của hiệp vừa xong, theo cách 10 điểm bắt buộc.
pub fn cards(game: &mut Game, rules: &Rules, points: [u8; 2]) -> Result<(), Refused> {
    let fair = points.iter().all(|p| (6..=10).contains(p)) && points.contains(&10);
    // Người thắng hiệp bị trừ một điểm thì hai bên có thể cùng 9.
    if !fair && points != [9, 9] {
        return Err(Refused::BadValue);
    }
    let points = points.map(u16::from);
    game.parts.push(Part {
        points,
        tiebreak: None,
    });
    game.score = [0, 1].map(|i| game.score[i] + points[i]);
    if game.period >= rules.periods {
        match Side::leader(game.score) {
            Some(winner) => game.end(Some(winner), Finish::Decision),
            None => game.end(None, Finish::Draw),
        }
    } else {
        game.between = true;
    }
    Ok(())
}

/// Chênh lệch đủ để kết thúc sớm: sau inning nào, cách bao nhiêu điểm.
fn run_ahead(sport: Sport) -> &'static [(u8, u16)] {
    match sport {
        // WBSC Softball 1.2.3.
        Sport::Softball => &[(3, 15), (4, 10), (5, 7)],
        // Theo điều lệ World Baseball Classic.
        _ => &[(5, 15), (7, 10)],
    }
}

fn far_ahead(game: &Game, sport: Sport, rules: &Rules) -> bool {
    let [home, away] = game.score;
    let mut limits = run_ahead(sport).iter();
    rules.run_ahead
        && limits.any(|(inning, runs)| game.period >= *inning && home.abs_diff(away) >= *runs)
}

/// Đội nhà vượt lên ở lượt đánh cuối thì trận đấu dừng ngay.
pub fn after_run(game: &mut Game, sport: Sport, rules: &Rules) {
    let ahead = game.score[0] > game.score[1];
    let last = game.period >= rules.periods || far_ahead(game, sport, rules);
    if game.count.half == Half::Bottom && ahead && last {
        close_half(game);
        game.end(Some(Side::Home), Finish::Score);
    }
}

fn close_half(game: &mut Game) {
    let [home, away] = game.this_period();
    match game.count.half {
        Half::Top => game.parts.push(Part {
            points: [0, away],
            tiebreak: None,
        }),
        Half::Bottom => match game.parts.last_mut() {
            Some(part) => part.points = [part.points[0] + home, part.points[1] + away],
            None => game.parts.push(Part {
                points: [home, away],
                tiebreak: None,
            }),
        },
    }
}

/// Đủ ba out, hoặc người dùng bấm đổi lượt.
pub fn next_half(game: &mut Game, sport: Sport, rules: &Rules) {
    close_half(game);
    let leader = Side::leader(game.score);
    let last = game.period >= rules.periods || far_ahead(game, sport, rules);
    let done = match game.count.half {
        // Đội nhà đang dẫn thì không cần đánh lượt cuối.
        Half::Top => leader == Some(Side::Home),
        Half::Bottom => leader.is_some(),
    };
    if last && done {
        game.end(leader, Finish::Score);
        return;
    }
    let half = match game.count.half {
        Half::Top => Half::Bottom,
        Half::Bottom => {
            game.period += 1;
            Half::Top
        }
    };
    game.count = Count {
        half,
        ..Count::default()
    };
}

pub fn out(game: &mut Game, sport: Sport, rules: &Rules) {
    game.count.outs += 1;
    (game.count.balls, game.count.strikes) = (0, 0);
    if game.count.outs >= 3 {
        next_half(game, sport, rules);
    }
}

pub fn strike(game: &mut Game, sport: Sport, rules: &Rules) {
    game.count.strikes += 1;
    if game.count.strikes >= 3 {
        out(game, sport, rules);
    }
}

/// Bốn ball thì người đánh được lên gôn 1, bảng đếm về 0.
pub fn ball(game: &mut Game) {
    game.count.balls += 1;
    if game.count.balls >= 4 {
        (game.count.balls, game.count.strikes) = (0, 0);
    }
}
