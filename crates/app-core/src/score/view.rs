//! Những gì giao diện, máy tính bảng và đồ họa cần để vẽ.

use std::collections::BTreeMap;

use domain::InputRef;
use score::{Fouls, Game, Order, Rules, Scoring, Side, Sport, Ticker, TickerMode};
use serde::Serialize;
use ts_rs::TS;
use vmix::{InputGroup, TitleField};

use super::{
    Board, Live, ScoreStyle, input_ref,
    titles::{TickerTitle, TitleTarget, TitleWriter},
    values,
};
use crate::{ConnectionView, Outcome, Problem};

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TeamView {
    pub name: String,
    pub code: String,
    pub color: String,
    /// Mã của ảnh, đổi khi ảnh đổi. `None` là chưa đặt logo.
    pub logo: Option<String>,
}

/// Số trên đồng hồ lúc gửi. Đang chạy thì nơi nhận tự đếm tiếp.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClockView {
    #[ts(type = "number")]
    pub shown_ms: i64,
    pub running: bool,
    pub down: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScoreView {
    pub sport: Sport,
    pub scoring: Scoring,
    pub rules: Rules,
    /// Các nút cộng điểm.
    pub values: Vec<u8>,
    pub fouls: Fouls,
    pub shootout: bool,
    pub teams: [TeamView; 2],
    pub game: Game,
    /// Điểm như trên bảng: `40`, `AD`, `21`.
    pub points: [String; 2],
    /// Đủ lỗi, đối phương được hưởng phạt.
    pub in_penalty: [bool; 2],
    pub timeouts_allowed: u8,
    /// `None` với môn không dùng đồng hồ.
    pub clock: Option<ClockView>,
    pub style: ScoreStyle,
    /// `Hiệp 2`, `Set 3`.
    pub period: String,
    /// Kết quả, `Hết set`, `Tiebreak`. Rỗng khi đang đấu bình thường.
    pub status: String,
    /// Lệnh sẽ bị hoàn tác ở lần bấm kế.
    pub undo: Option<Order>,
}

pub(super) fn score(board: &Board, now: i64) -> ScoreView {
    let game = &board.game;
    let spec = game.spec();
    ScoreView {
        sport: game.sport,
        scoring: spec.scoring,
        rules: game.rules.clone(),
        values: spec.values.to_vec(),
        fouls: spec.fouls,
        shootout: spec.shootout,
        teams: board.teams.clone().map(|team| TeamView {
            name: team.name,
            code: team.code,
            color: team.color,
            logo: team.logo,
        }),
        points: Side::BOTH.map(|side| game.point_label(side)),
        in_penalty: Side::BOTH.map(|side| game.in_penalty(side)),
        timeouts_allowed: game.timeouts_allowed(game.game.period),
        clock: (game.rules.period_seconds > 0).then(|| ClockView {
            shown_ms: game.clock.read(now),
            running: game.clock.running(),
            down: game.clock.down,
        }),
        style: board.style,
        period: values::period_text(game),
        status: values::status(board),
        undo: game.undoable(),
        game: game.game.clone(),
    }
}

/// Một title trong vMix có thể nhận tỷ số hoặc ticker.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TitleInput {
    pub input: InputRef,
    pub fields: Vec<TitleField>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TitleState {
    pub target: TitleTarget,
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TitlesView {
    pub titles: Vec<TitleState>,
    pub inputs: Vec<TitleInput>,
    /// Vì sao lúc này không gửi được gì.
    pub closed: Option<Outcome>,
}

fn title_inputs(connection: &ConnectionView) -> Vec<TitleInput> {
    let inputs = connection.vmix.iter().flat_map(|v| &v.inputs);
    let titles = inputs.filter(|i| {
        let title = i.group == InputGroup::Graphics && !i.kind.eq_ignore_ascii_case("browser");
        title || !i.fields.is_empty()
    });
    titles
        .map(|i| TitleInput {
            input: input_ref(i),
            fields: i.fields.clone(),
        })
        .collect()
}

pub(super) fn titles(
    titles: Vec<TitleTarget>,
    writer: &TitleWriter,
    connection: &ConnectionView,
) -> TitlesView {
    let problems = writer.problems();
    let titles = titles.into_iter().map(|target| TitleState {
        problem: problem(&problems, target.on, target.input.as_ref()),
        target,
    });
    TitlesView {
        titles: titles.collect(),
        inputs: title_inputs(connection),
        closed: writer.closed(),
    }
}

fn problem(
    problems: &BTreeMap<String, Problem>,
    on: bool,
    input: Option<&InputRef>,
) -> Option<Problem> {
    problems.get(&input.filter(|_| on)?.key).cloned()
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TickerView {
    pub ticker: Ticker,
    /// Dòng tỷ số lúc này, dù có đang chạy ở đầu hay không.
    pub score: String,
    /// Các dòng đang chạy, theo thứ tự.
    pub lines: Vec<String>,
    /// Giờ của app lúc gửi, để mọi nơi lật cùng lúc.
    #[ts(type = "number")]
    pub now: i64,
    pub title: Option<TickerTitle>,
    pub problem: Option<Problem>,
}

pub(super) fn ticker(live: &Live, writer: &TitleWriter, now: i64) -> TickerView {
    let score = values::line(&live.board);
    let title = live.ticker.title.clone();
    TickerView {
        lines: live.ticker.ticker.lines(&score),
        score,
        problem: problem(
            &writer.problems(),
            true,
            title.as_ref().map(|title| &title.input),
        ),
        title,
        ticker: live.ticker.ticker.clone(),
        now,
    }
}

/// Chữ gửi vào title: cả dải khi chạy ngang, một tin khi lật.
pub(super) fn ticker_text(live: &Live, now: i64) -> String {
    let ticker = &live.ticker.ticker;
    let lines = ticker.lines(&values::line(&live.board));
    match ticker.mode {
        TickerMode::Scroll => lines.join("   •   "),
        TickerMode::Flip => {
            let at = ticker.flip_index(lines.len(), now);
            lines.get(at).cloned().unwrap_or_default()
        }
    }
}
