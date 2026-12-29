//! Quần vợt và padel: 15, 30, 40, lợi thế, tiebreak.

use crate::{Deuce, FinalSet, Game, Rules, Side, game::Part, matches::Refused};

/// Điểm để thắng tiebreak đang đánh.
pub fn tiebreak_target(game: &Game, rules: &Rules) -> u16 {
    match (game.period >= rules.best_of, rules.final_set) {
        (true, FinalSet::LongTiebreak | FinalSet::MatchTiebreak) => 10,
        _ => 7,
    }
}

pub fn add(game: &mut Game, rules: &Rules, side: Side, by: i16) -> Result<(), Refused> {
    let index = side.index();
    match by {
        1 => game.score[index] += 1,
        -1 => {
            game.score[index] = game.score[index].checked_sub(1).ok_or(Refused::BadValue)?;
        }
        _ => return Err(Refused::BadValue),
    }
    if game.tiebreak {
        game.serving = game.first.map(|first| tiebreak_server(game.score, first));
    }
    if by > 0 && won(game, rules, side) {
        take_game(game, rules, side);
    }
    Ok(())
}

/// Người giao đầu giao một điểm, sau đó mỗi bên hai điểm.
fn tiebreak_server([home, away]: [u16; 2], first: Side) -> Side {
    match ((home + away).div_ceil(2)).is_multiple_of(2) {
        true => first,
        false => first.other(),
    }
}

fn won(game: &Game, rules: &Rules, side: Side) -> bool {
    let own = game.score[side.index()];
    let theirs = game.score[side.other().index()];
    if game.tiebreak {
        return own >= tiebreak_target(game, rules) && own >= theirs + 2;
    }
    let decided = match rules.deuce {
        Deuce::Advantage => false,
        Deuce::Golden => own >= 4,
        Deuce::Star => own >= 6,
    };
    own > theirs && own >= 4 && (decided || own >= theirs + 2)
}

/// Điểm kế tiếp chắc chắn kết thúc game (golden point, star point).
pub fn deciding(game: &Game, rules: &Rules) -> bool {
    let at = match rules.deuce {
        Deuce::Advantage => return false,
        Deuce::Golden => 3,
        Deuce::Star => 5,
    };
    !game.tiebreak && game.score == [at, at]
}

fn take_game(game: &mut Game, rules: &Rules, side: Side) {
    let points = game.score;
    let was_tiebreak = std::mem::take(&mut game.tiebreak);
    game.score = [0, 0];
    game.games[side.index()] += 1;
    // Tiebreak tính là một game: ai giao đầu tiebreak thì bên kia giao đầu set sau.
    let server = match was_tiebreak {
        true => game.first,
        false => game.serving,
    };
    game.serving = server.map(Side::other);
    let own = game.games[side.index()];
    let theirs = game.games[side.other().index()];
    if was_tiebreak || (own >= rules.games && own >= theirs + 2) {
        let part = Part {
            points: game.games.map(u16::from),
            tiebreak: was_tiebreak.then_some(points),
        };
        game.take_set(side, part, rules.best_of);
        return;
    }
    let last = game.period >= rules.best_of;
    let endless = last && rules.final_set == FinalSet::Advantage;
    if own == rules.games && theirs == rules.games && !endless {
        game.tiebreak = true;
        game.first = game.serving;
    }
}

pub fn next(game: &mut Game, rules: &Rules) {
    game.period += 1;
    game.score = [0, 0];
    game.games = [0, 0];
    game.between = false;
    game.first = game.serving;
    game.tiebreak = game.period >= rules.best_of && rules.final_set == FinalSet::MatchTiebreak;
}

/// Chữ hiện trên bảng cho điểm trong game.
pub fn label(game: &Game, side: Side) -> String {
    let own = game.score[side.index()];
    let theirs = game.score[side.other().index()];
    if game.tiebreak {
        return own.to_string();
    }
    match own {
        0 => "0",
        1 => "15",
        2 => "30",
        _ if own > 3 && own > theirs => "AD",
        _ => "40",
    }
    .into()
}
