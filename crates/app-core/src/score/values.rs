//! Đổi tình trạng trận đấu thành chữ: cho title vMix, đồ họa, ticker và nhật ký.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use export::{t, with};
use score::{Finish, Half, Match, Order, Scoring, Side, Sport};

use super::{
    Board, Team,
    store::logo_file,
    titles::{FIELDS, ScoreField},
};

/// Dấu nối hai điểm số.
const DASH: &str = "–";

pub(super) fn sport_name(sport: Sport) -> String {
    t(&format!("sport-{}", sport_id(sport)))
}

/// Tên của môn trên đường truyền, ví dụ `iceHockey`.
fn sport_id(sport: Sport) -> String {
    let id = serde_json::to_value(sport).ok();
    let id = id.and_then(|id| id.as_str().map(str::to_owned));
    id.unwrap_or_default()
}

/// Gọi là hiệp, set, ván, round hay inning tùy môn (mục 5.3 của đặc tả).
fn period_word(sport: Sport) -> &'static str {
    match sport {
        Sport::Volleyball
        | Sport::BeachVolleyball
        | Sport::Tennis
        | Sport::Padel
        | Sport::Darts => "set",
        Sport::TableTennis | Sport::Badminton | Sport::Squash | Sport::Pickleball => "game",
        Sport::Boxing | Sport::Mma => "round",
        Sport::Baseball | Sport::Softball => "inning",
        _ => "half",
    }
}

/// `Hiệp 2`, `Set 3`, `Hiệp phụ 1`, `Đầu inning 5`. Rỗng với môn không chia hiệp.
pub fn period_text(game: &Match) -> String {
    let now = &game.game;
    let number = |id: &str, n: u8| with(id, &[("number", &n.to_string())]);
    if game.sport == Sport::Esports {
        // Ván đang đánh là ván sau những ván đã có người thắng.
        let played = now.score[0] + now.score[1];
        let last = u16::from(game.rules.best_of);
        return number("score-period-game", (played + 1).min(last) as u8);
    }
    let word = period_word(game.sport);
    if word == "inning" {
        let half = match now.count.half {
            Half::Top => "score-period-inning-top",
            Half::Bottom => "score-period-inning-bottom",
        };
        return number(half, now.period);
    }
    if now.overtime(&game.rules) {
        let extra = now.period - game.rules.periods;
        // Chỉ có một hiệp phụ thì không cần đánh số.
        return match (extra, game.rules.periods == 2) {
            (1, false) => t("score-period-overtime"),
            _ => number("score-period-overtime-number", extra),
        };
    }
    if game.rules.periods == 1 {
        return String::new();
    }
    number(&format!("score-period-{word}"), now.period)
}

/// `Kết thúc`, `Đội A thắng`, `Hết set`, `Star point`. Rỗng khi đang đấu bình thường.
pub(super) fn status(board: &Board) -> String {
    let game = &board.game;
    if let Some(end) = game.game.over {
        let Some(winner) = end.winner else {
            return t("score-status-draw");
        };
        let name = &board.teams[winner.index()].name;
        let id = match end.by {
            Finish::Score | Finish::Draw => "score-status-won",
            Finish::Penalties => "score-status-won-penalties",
            Finish::Decision => "score-status-won-decision",
            Finish::Knockout => "score-status-won-ko",
            Finish::TechnicalKnockout => "score-status-won-tko",
            Finish::Submission => "score-status-won-submission",
            Finish::Disqualified => "score-status-won-dq",
            Finish::Walkover => "score-status-won-walkover",
        };
        return with(id, &[("team", name)]);
    }
    if game.game.between {
        let legs = &game.game.games;
        let leg_only =
            game.sport == Sport::Darts && legs.iter().all(|legs| *legs <= game.rules.legs / 2);
        let word = if leg_only {
            "leg"
        } else {
            period_word(game.sport)
        };
        return t(&format!("score-status-end-{word}"));
    }
    if game.deciding_point() {
        return t(match game.rules.deuce {
            score::Deuce::Star => "score-status-star",
            _ => "score-status-golden",
        });
    }
    if game.game.tiebreak {
        return t("score-status-tiebreak");
    }
    String::new()
}

/// `45:07`, `100:00`.
pub(super) fn clock_text(seconds: u32) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// Các set đã xong, ví dụ `25–20, 3–6 (4)`.
pub(super) fn parts_text(game: &Match) -> String {
    let parts = game.game.parts.iter().map(|part| {
        let [home, away] = part.points;
        match part.tiebreak {
            // Thông lệ quần vợt: chỉ ghi điểm tiebreak của bên thua.
            Some([a, b]) => format!("{home}{DASH}{away} ({})", a.min(b)),
            None => format!("{home}{DASH}{away}"),
        }
    });
    parts.collect::<Vec<_>>().join(", ")
}

/// Tỷ số chính: set với môn đánh set, còn lại là điểm.
pub(super) fn main_score(game: &Match) -> [u16; 2] {
    match game.spec().scoring {
        Scoring::Sets | Scoring::Tennis | Scoring::Darts => game.game.sets.map(u16::from),
        _ => game.game.score,
    }
}

/// Dòng tỷ số của ticker (FR-64). Không có đồng hồ, để dòng này chỉ đổi khi tỷ số đổi.
pub(super) fn line(board: &Board) -> String {
    let game = &board.game;
    let [home, away] = main_score(game);
    let [a, b] = [0, 1].map(|i| {
        let team = &board.teams[i];
        if team.name.is_empty() {
            &team.code
        } else {
            &team.name
        }
    });
    let mut text = format!("{a} {home}{DASH}{away} {b}");
    let parts = match game.spec().scoring {
        Scoring::Sets | Scoring::Tennis => parts_text(game),
        _ => String::new(),
    };
    if !parts.is_empty() {
        text.push_str(&format!(" ({parts})"));
    }
    let tail = match status(board) {
        status if game.game.over.is_some() => status,
        _ => period_text(game),
    };
    if !tail.is_empty() {
        text.push_str(" · ");
        text.push_str(&tail);
    }
    text
}

pub(super) fn logo_path(team: &Team, folder: Option<&Path>) -> Option<PathBuf> {
    Some(logo_file(folder?, team.logo.as_ref()?))
}

/// Mọi giá trị cho title. `folder` có thì logo là đường dẫn file, vì `SetImage` nhận đường dẫn.
/// Không có thì là địa chỉ web trên máy này, cho nguồn dữ liệu.
pub(super) fn all(board: &Board, now: i64, folder: Option<&Path>) -> BTreeMap<ScoreField, String> {
    let game = &board.game;
    let state = &game.game;
    let value = |field: ScoreField| {
        use ScoreField::*;
        let team = |side: Side| &board.teams[side.index()];
        let (home, away) = (Side::Home, Side::Away);
        let small = |pair: [u8; 2], side: Side| pair[side.index()].to_string();
        let serve = |side| match state.serving == Some(side) {
            true => "●".to_owned(),
            false => String::new(),
        };
        let logo = |side: Side| match folder {
            Some(_) => logo_path(team(side), folder)
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => match (&team(side).logo, side) {
                (None, _) => String::new(),
                (Some(_), Side::Home) => "/score/logo/home.png".into(),
                (Some(_), Side::Away) => "/score/logo/away.png".into(),
            },
        };
        match field {
            HomeName => team(home).name.clone(),
            AwayName => team(away).name.clone(),
            HomeCode => team(home).code.clone(),
            AwayCode => team(away).code.clone(),
            HomeScore => game.point_label(home),
            AwayScore => game.point_label(away),
            HomeSets => small(state.sets, home),
            AwaySets => small(state.sets, away),
            HomeGames => small(state.games, home),
            AwayGames => small(state.games, away),
            HomeFouls => small(state.fouls, home),
            AwayFouls => small(state.fouls, away),
            HomeTimeouts => small(state.timeouts, home),
            AwayTimeouts => small(state.timeouts, away),
            HomePenalties => small(state.penalties, home),
            AwayPenalties => small(state.penalties, away),
            HomeServe => serve(home),
            AwayServe => serve(away),
            HomeLogo => logo(home),
            AwayLogo => logo(away),
            HomeColor => team(home).color.clone(),
            AwayColor => team(away).color.clone(),
            Clock if game.rules.period_seconds == 0 => String::new(),
            Clock => clock_text(game.clock.seconds(now)),
            Period => period_text(game),
            Parts => parts_text(game),
            Status => status(board),
            Sport => sport_name(game.sport),
        }
    };
    FIELDS
        .into_iter()
        .map(|field| (field, value(field)))
        .collect()
}

/// Dòng nhật ký cho một lệnh vừa làm: ai bấm gì và tỷ số sau đó (FR-80).
pub(super) fn describe(order: Order, board: &Board) -> String {
    let name = |side: Side| {
        let team = &board.teams[side.index()];
        if team.code.is_empty() {
            team.name.clone()
        } else {
            team.code.clone()
        }
    };
    let what = match order {
        Order::Add { side, value } => format!("{} {value:+}", name(side)),
        Order::Set { side, value } => format!("{} = {value}", name(side)),
        Order::Foul { side, value } => format!("{} {} {value:+}", t("score-log-foul"), name(side)),
        Order::Timeout { side, value } => {
            format!("{} {} {value:+}", t("score-timeouts"), name(side))
        }
        Order::Penalty { side, value } => {
            format!("{} {} {value:+}", t("score-penalties"), name(side))
        }
        Order::Serve { side } => format!("{} {}", t("score-serving"), name(side)),
        Order::Throw { side, value } => format!("{} {value}", name(side)),
        Order::Bust { side } => format!("{} {}", t("score-bust"), name(side)),
        Order::Cards { home, away } => format!("{home}{DASH}{away}"),
        Order::Ball => "Ball".into(),
        Order::Strike => "Strike".into(),
        Order::Out => "Out".into(),
        Order::Next => period_text(&board.game),
        Order::Finish { .. } => status(board),
        Order::New => t("score-new"),
        Order::Undo => t("score-undo"),
        Order::Clock { order } => {
            let id = serde_json::to_value(order).ok();
            let id = id.as_ref().and_then(|id| id.as_str()).unwrap_or_default();
            t(&format!("score-clock-{id}"))
        }
        Order::ClockAdjust { ms } => format!("{} {:+}s", t("score-clock"), ms / 1000),
        Order::ClockSet { ms } => {
            let seconds = u32::try_from(ms / 1000).unwrap_or(0);
            format!("{} = {}", t("score-clock"), clock_text(seconds))
        }
    };
    let [a, b] = Side::BOTH.map(|side| board.game.point_label(side));
    format!("{what} · {a}{DASH}{b}")
}
