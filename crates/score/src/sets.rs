//! Môn đánh theo set: bóng chuyền, bóng bàn, cầu lông, squash, pickleball.

use crate::{Game, Rules, Side, Sport, game::Part, matches::Refused};

pub fn add(
    game: &mut Game,
    sport: Sport,
    rules: &Rules,
    side: Side,
    by: i16,
) -> Result<(), Refused> {
    let index = side.index();
    match by {
        1 if rules.side_out && game.serving != Some(side) => {
            // Bên đỡ thắng pha bóng thì không có điểm, chỉ làm mất lượt giao.
            side_out(game, rules);
            return Ok(());
        }
        1 => {
            game.score[index] += 1;
            if !rules.side_out {
                game.serving = Some(side);
            }
        }
        -1 => {
            game.score[index] = game.score[index].checked_sub(1).ok_or(Refused::BadValue)?;
        }
        _ => return Err(Refused::BadValue),
    }
    if sport == Sport::TableTennis {
        game.serving = game
            .first
            .map(|first| table_tennis_server(game, rules, first));
    }
    if by > 0 && won(game, rules, side) {
        let part = Part {
            points: game.score,
            tiebreak: None,
        };
        game.take_set(side, part, rules.best_of);
    }
    Ok(())
}

pub fn target(game: &Game, rules: &Rules) -> u16 {
    match game.period >= rules.best_of {
        true => rules.final_target,
        false => rules.target,
    }
}

fn won(game: &Game, rules: &Rules, side: Side) -> bool {
    let own = game.score[side.index()];
    let theirs = game.score[side.other().index()];
    let enough = own >= target(game, rules) && own >= theirs + u16::from(rules.win_by);
    enough || (rules.cap > 0 && own >= rules.cap && own > theirs)
}

fn side_out(game: &mut Game, rules: &Rules) {
    if rules.doubles && game.server_number == 1 {
        game.server_number = 2;
    } else {
        game.serving = game.serving.map(Side::other);
        game.server_number = 1;
    }
}

/// Mỗi bên giao hai quả, từ 10–10 thì mỗi bên một quả.
fn table_tennis_server(game: &Game, rules: &Rules, first: Side) -> Side {
    let [home, away] = game.score;
    let total = home + away;
    let deuce = target(game, rules).saturating_sub(1);
    let turn = match home >= deuce && away >= deuce {
        true => total - deuce,
        false => total / 2,
    };
    if turn.is_multiple_of(2) {
        first
    } else {
        first.other()
    }
}

pub fn next(game: &mut Game, sport: Sport, rules: &Rules) {
    let winner = Side::leader(game.score);
    game.period += 1;
    game.score = [0, 0];
    game.between = false;
    game.first = match sport {
        // Ai thắng game trước thì giao trước.
        Sport::Badminton | Sport::Squash => winner,
        _ => game.first.map(Side::other),
    };
    game.serving = game.first;
    game.server_number = if rules.side_out && rules.doubles {
        2
    } else {
        1
    };
}
