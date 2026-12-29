//! Đưa giá trị vào title vMix (FR-62): `SetText`, `SetImage`, `SetColor`.
//!
//! Đặt một trường hai lần cũng như một, nên gửi hỏng thì được gửi lại, luôn với giá trị mới nhất.
//! Khác với lệnh chuyển cảnh, thứ không bao giờ tự gửi lại (BR-38).

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use domain::{CueItem, InputRef, ItemBody};
use serde::{Deserialize, Serialize};
use tally::ascii;
use tokio::{
    sync::{Notify, watch},
    time::{Instant, sleep_until},
};
use ts_rs::TS;
use vmix::{Call, CommandClient, Sent, TitleField, TitleKind};

use super::{TickerBoard, fresh_id, input_ref};
use crate::{
    ConnectionView, Outcome, Phase, Player, Problem, Source,
    commands::{Gate, Report, blocked, describe, same_input},
};

/// Gửi không tới nơi thì chờ chừng này rồi thử lại với giá trị mới nhất.
const RETRY: Duration = Duration::from_secs(1);

/// Mọi giá trị đưa vào title được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ScoreField {
    HomeName,
    AwayName,
    HomeCode,
    AwayCode,
    HomeScore,
    AwayScore,
    HomeSets,
    AwaySets,
    HomeGames,
    AwayGames,
    HomeFouls,
    AwayFouls,
    HomeTimeouts,
    AwayTimeouts,
    HomePenalties,
    AwayPenalties,
    HomeServe,
    AwayServe,
    HomeLogo,
    AwayLogo,
    HomeColor,
    AwayColor,
    Clock,
    Period,
    Parts,
    Status,
    Sport,
}

pub const FIELDS: [ScoreField; 27] = {
    use ScoreField::*;
    [
        HomeName,
        AwayName,
        HomeCode,
        AwayCode,
        HomeScore,
        AwayScore,
        HomeSets,
        AwaySets,
        HomeGames,
        AwayGames,
        HomeFouls,
        AwayFouls,
        HomeTimeouts,
        AwayTimeouts,
        HomePenalties,
        AwayPenalties,
        HomeServe,
        AwayServe,
        HomeLogo,
        AwayLogo,
        HomeColor,
        AwayColor,
        Clock,
        Period,
        Parts,
        Status,
        Sport,
    ]
};

impl ScoreField {
    pub fn kind(self) -> TitleKind {
        match self {
            Self::HomeLogo | Self::AwayLogo => TitleKind::Image,
            Self::HomeColor | Self::AwayColor => TitleKind::Color,
            _ => TitleKind::Text,
        }
    }
}

/// Một title nhận tỷ số.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TitleTarget {
    pub id: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default)]
    pub input: Option<InputRef>,
    /// Giá trị nào vào trường nào của title.
    #[serde(default)]
    pub map: BTreeMap<ScoreField, String>,
}

fn yes() -> bool {
    true
}

/// Trường nhận nội dung ticker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TickerTitle {
    pub input: InputRef,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum TitleEdit {
    /// Thêm một title và tự ánh xạ luôn.
    Add {
        input: InputRef,
    },
    Remove {
        id: String,
    },
    On {
        id: String,
        on: bool,
    },
    /// `name` rỗng là bỏ ánh xạ.
    Map {
        id: String,
        field: ScoreField,
        name: String,
    },
    /// Tự động ánh xạ theo tên trường (UC-19).
    Auto {
        id: String,
    },
}

pub(super) fn edit(
    titles: &mut Vec<TitleTarget>,
    edit: TitleEdit,
    connection: &ConnectionView,
) -> Result<(), Problem> {
    let fields = |input: &InputRef| -> Vec<TitleField> {
        let mut inputs = connection.vmix.iter().flat_map(|v| &v.inputs);
        let found = inputs.find(|i| same_input(i, input));
        found.map(|i| i.fields.clone()).unwrap_or_default()
    };
    if let TitleEdit::Add { input } = edit {
        let mut inputs = connection.vmix.iter().flat_map(|v| &v.inputs);
        let found = inputs.find(|i| same_input(i, &input));
        let input = found.map_or(input, input_ref);
        titles.push(TitleTarget {
            id: fresh_id(),
            on: true,
            map: auto_map(&fields(&input)),
            input: Some(input),
        });
        return Ok(());
    }
    let id = match &edit {
        TitleEdit::Add { .. } => unreachable!("đã xử lý ở trên"),
        TitleEdit::Remove { id }
        | TitleEdit::On { id, .. }
        | TitleEdit::Map { id, .. }
        | TitleEdit::Auto { id } => id.clone(),
    };
    let at = titles.iter().position(|title| title.id == id);
    let at = at.ok_or(Outcome::NoTarget)?;
    match edit {
        TitleEdit::Remove { .. } => drop(titles.remove(at)),
        TitleEdit::On { on, .. } => titles[at].on = on,
        TitleEdit::Map { field, name, .. } => {
            let name: String = name.trim().chars().take(100).collect();
            match name.is_empty() {
                true => titles[at].map.remove(&field),
                false => titles[at].map.insert(field, name),
            };
        }
        TitleEdit::Auto { .. } => {
            let input = titles[at].input.clone().ok_or(Outcome::NoInput)?;
            let found = auto_map(&fields(&input));
            if found.is_empty() {
                return Err(Outcome::NoTarget.into());
            }
            titles[at].map = found;
        }
        TitleEdit::Add { .. } => {}
    }
    Ok(())
}

/// Đoán giá trị cho từng trường theo tên, tiếng Anh hoặc tiếng Việt. Không chắc thì để trống.
fn auto_map(fields: &[TitleField]) -> BTreeMap<ScoreField, String> {
    let mut map = BTreeMap::new();
    for field in fields {
        if let Some(guess) = guess(field) {
            // Trường đứng trước thắng.
            map.entry(guess).or_insert_with(|| field.name.clone());
        }
    }
    map
}

fn guess(field: &TitleField) -> Option<ScoreField> {
    use ScoreField::*;
    use score::Side;
    // `HomeScore.Text` → `homescore`.
    let stem = field.name.split('.').next().unwrap_or_default();
    let name: String = ascii(stem).to_ascii_lowercase();
    let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let ends = |words: &[&str]| words.iter().any(|word| name.ends_with(word));
    // `Score1`, `NameB`: chỉ có số hoặc chữ cuối cho biết đội nào.
    let numbered = has(&["score", "name", "logo", "color", "diem", "ten", "set"]);
    // `teamaway` cũng chứa `teama`, nên hỏi đội khách trước.
    let side = if has(&[
        "away", "guest", "visitor", "doikhach", "teamb", "team2", "right", "doib", "doi2",
    ]) {
        Some(Side::Away)
    } else if has(&["home", "doinha", "teama", "team1", "left", "doia", "doi1"])
        || (numbered && ends(&["1", "a"]))
    {
        Some(Side::Home)
    } else if numbered && ends(&["2", "b"]) {
        Some(Side::Away)
    } else {
        None
    };
    let Some(side) = side else {
        return match field.kind {
            TitleKind::Text if has(&["clock", "time", "dongho", "gio"]) => Some(Clock),
            TitleKind::Text if has(&["period", "half", "quarter", "inning", "round", "hiep"]) => {
                Some(Period)
            }
            TitleKind::Text if has(&["status", "ketqua", "result"]) => Some(Status),
            _ => None,
        };
    };
    let pick = |home, away| match side {
        Side::Home => home,
        Side::Away => away,
    };
    Some(match field.kind {
        TitleKind::Image => pick(HomeLogo, AwayLogo),
        TitleKind::Color => pick(HomeColor, AwayColor),
        TitleKind::Text if has(&["timeout", "hoiy"]) => pick(HomeTimeouts, AwayTimeouts),
        TitleKind::Text if has(&["foul", "loi"]) => pick(HomeFouls, AwayFouls),
        TitleKind::Text if has(&["penalt", "luanluu"]) => pick(HomePenalties, AwayPenalties),
        TitleKind::Text if has(&["game", "leg"]) => pick(HomeGames, AwayGames),
        TitleKind::Text if has(&["sets", "setwon", "setthang"]) => pick(HomeSets, AwaySets),
        TitleKind::Text if has(&["serve", "giao"]) => pick(HomeServe, AwayServe),
        TitleKind::Text if has(&["score", "point", "diem", "tyso", "goal"]) => {
            pick(HomeScore, AwayScore)
        }
        TitleKind::Text if has(&["code", "abbr", "short", "viettat"]) => pick(HomeCode, AwayCode),
        TitleKind::Text if has(&["set"]) => pick(HomeSets, AwaySets),
        // Chỉ có tên đội, không kèm gì khác.
        TitleKind::Text => pick(HomeName, AwayName),
    })
}

/// Một ô trong một title: khóa input, loại, tên trường.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Cell {
    input: InputRef,
    kind: TitleKind,
    name: String,
    /// Đồng hồ đổi mỗi giây, không ghi nhật ký.
    quiet: bool,
}

type Wanted = Vec<(Cell, String)>;

pub(super) fn cells(titles: &[TitleTarget], values: &BTreeMap<ScoreField, String>) -> Wanted {
    let mut seen = HashSet::new();
    let mut wanted = Vec::new();
    for title in titles.iter().filter(|title| title.on) {
        let Some(input) = &title.input else { continue };
        for (field, name) in &title.map {
            let cell = Cell {
                input: input.clone(),
                kind: field.kind(),
                name: name.clone(),
                quiet: *field == ScoreField::Clock,
            };
            let value = values.get(field).cloned().unwrap_or_default();
            // Hai giá trị vào cùng một ô thì ô sẽ nhấp nháy, nên chỉ nhận giá trị đầu.
            if seen.insert((input.key.clone(), input.number, cell.kind, name.clone())) {
                wanted.push((cell, value));
            }
        }
    }
    wanted
}

pub(super) fn ticker_cell(ticker: &TickerBoard, text: String) -> Wanted {
    let cell = ticker.title.as_ref().filter(|title| !title.name.is_empty());
    let cell = cell.map(|title| Cell {
        input: title.input.clone(),
        kind: TitleKind::Text,
        name: title.name.clone(),
        quiet: true,
    });
    cell.map(|cell| (cell, text)).into_iter().collect()
}

/// Những gì đã biết về một ô trong vMix.
struct Known {
    /// Giá trị vMix đã nhận, hoặc đã từ chối.
    value: String,
    rejected: bool,
}

#[derive(Default)]
struct State {
    wanted: Wanted,
    source: Source,
    known: HashMap<Cell, Known>,
    /// Lần gửi gần nhất của từng ô, để ô đồng hồ không chiếm chỗ các ô khác.
    sent_at: HashMap<Cell, u64>,
    turn: u64,
    /// Tăng mỗi khi những gì đã biết không còn đúng. Lệnh đang bay lúc đó thì không tính.
    epoch: u64,
    /// Theo khóa input.
    problems: BTreeMap<String, Problem>,
}

struct Shared {
    state: Mutex<State>,
    wake: Notify,
    changed: watch::Sender<()>,
    gate: Gate,
    client: CommandClient,
    player: Player,
}

pub(super) struct TitleWriter(Arc<Shared>);

impl TitleWriter {
    pub fn spawn(
        player: &Player,
        connection: &watch::Receiver<Arc<ConnectionView>>,
        limit: Duration,
        changed: watch::Sender<()>,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            wake: Notify::new(),
            changed,
            gate: Gate::new(connection.clone()),
            client: CommandClient::new(limit),
            player: player.clone(),
        });
        tokio::spawn(shared.clone().follow(connection.clone()));
        tokio::spawn(shared.clone().run());
        Self(shared)
    }

    /// Những gì title phải hiện từ giờ. Gọi mấy lần cũng được, chỉ phần khác mới được gửi.
    pub fn want(&self, wanted: Wanted, source: Option<Source>) {
        let mut state = self.0.state();
        if let Some(source) = source {
            state.source = source;
        }
        if state.wanted == wanted {
            return;
        }
        let keys: HashSet<_> = wanted
            .iter()
            .map(|(cell, _)| cell.input.key.clone())
            .collect();
        state.problems.retain(|key, _| keys.contains(key));
        // Ô thôi dùng thì quên luôn: lần sau dùng lại, người khác có thể đã sửa nó.
        let cells: HashSet<_> = wanted.iter().map(|(cell, _)| cell).collect();
        let State { known, sent_at, .. } = &mut *state;
        known.retain(|cell, _| cells.contains(cell));
        sent_at.retain(|cell, _| cells.contains(cell));
        state.wanted = wanted;
        drop(state);
        self.0.wake.notify_one();
    }

    /// Coi như vMix chưa có gì, gửi lại đủ mọi trường.
    pub fn forget(&self) {
        self.0.state().forget();
        self.0.wake.notify_one();
        self.0.changed.send_replace(());
    }

    pub fn problems(&self) -> BTreeMap<String, Problem> {
        self.0.state().problems.clone()
    }

    /// Vì sao lúc này không gửi được gì, `None` là đang gửi được.
    pub fn closed(&self) -> Option<Outcome> {
        self.0.gate.open().err().map(blocked)
    }
}

impl State {
    fn forget(&mut self) {
        self.epoch += 1;
        self.known.clear();
        self.problems.clear();
    }

    /// Ô kế tiếp phải gửi: khác với vMix, và lâu chưa được gửi nhất.
    fn next(&self, there: impl Fn(&InputRef) -> bool) -> Option<(Cell, String)> {
        let dirty = self.wanted.iter().filter(|(cell, value)| {
            self.known
                .get(cell)
                .is_none_or(|known| known.value != *value)
                && there(&cell.input)
        });
        let next = dirty.min_by_key(|(cell, _)| self.sent_at.get(cell).copied().unwrap_or(0));
        next.cloned()
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// vMix khởi động lại, đổi máy, hay title bị xóa rồi thêm lại thì các trường về mặc định. Phải
    /// quên những gì đã gửi. Chạy riêng, để không lỡ mất lúc title biến mất trong khi đang gửi.
    async fn follow(self: Arc<Self>, mut connection: watch::Receiver<Arc<ConnectionView>>) {
        let mut live = connection.borrow_and_update().live_tally;
        while connection.changed().await.is_ok() {
            let view = connection.borrow_and_update().clone();
            // vMix mở lại nhanh thì HTTP chưa kịp báo mất, chỉ thấy cổng tally đứt rồi nối lại.
            let reopened = std::mem::replace(&mut live, view.live_tally) != view.live_tally;
            let connected = view.phase == Phase::Connected && view.vmix.is_some();
            let mut state = self.state();
            let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
            let inputs: Vec<_> = inputs.collect();
            let missing: Vec<_> = state
                .wanted
                .iter()
                .map(|(cell, _)| &cell.input)
                .filter(|wanted| !inputs.iter().any(|i| same_input(i, wanted)))
                .cloned()
                .collect();
            let before = state.problems.clone();
            if !connected || reopened {
                // Kể cả khi chưa biết gì: lệnh đang bay lúc này cũng không còn tính.
                state.forget();
            }
            if connected {
                if !missing.is_empty() {
                    state.epoch += 1;
                    state.known.retain(|cell, _| !missing.contains(&cell.input));
                }
                let State { problems, .. } = &mut *state;
                // Title có mặt trở lại thì hết báo thiếu.
                problems.retain(|key, problem| {
                    problem.outcome != Outcome::MissingInput
                        || missing.iter().any(|input| input.key == *key)
                });
                for input in missing {
                    problems.insert(input.key, Outcome::MissingInput.into());
                }
            }
            let changed = state.problems != before;
            drop(state);
            if changed {
                self.changed.send_replace(());
            }
            self.wake.notify_one();
        }
    }

    async fn run(self: Arc<Self>) {
        let mut retry: Option<Instant> = None;
        loop {
            if let Some(at) = retry.take() {
                sleep_until(at).await;
            }
            let job = {
                let state = self.state();
                // Hỏi chốt trước từng lệnh, vì có thể vừa vào Mock Mode.
                let endpoint = self.gate.open();
                let next = state.next(|input| !self.gate.lacks(input));
                endpoint
                    .ok()
                    .zip(next)
                    .map(|job| (job, state.epoch, state.source))
            };
            let Some(((endpoint, (cell, value)), epoch, source)) = job else {
                self.wake.notified().await;
                continue;
            };
            let call = call(&cell, &value);
            let started = Instant::now();
            let sent = self.client.call(&endpoint, &call).await;
            let took = started.elapsed();
            if self.settle(&cell, value, epoch, source, &call, sent, took) {
                retry = Some(Instant::now() + RETRY);
            }
        }
    }

    /// Ghi nhận kết quả. Trả `true` nếu phải thử lại sau một lúc.
    #[allow(clippy::too_many_arguments)]
    fn settle(
        &self,
        cell: &Cell,
        value: String,
        epoch: u64,
        source: Source,
        call: &Call,
        sent: Sent,
        took: Duration,
    ) -> bool {
        let (outcome, detail) = match sent {
            Sent::Done => (Outcome::Done, String::new()),
            Sent::Rejected(detail) => (Outcome::Rejected, format!("{} {detail}", cell.name)),
            Sent::Unknown(detail) => (Outcome::Unknown, detail),
            Sent::NotSent(detail) => (Outcome::NotSent, detail),
        };
        let lost = matches!(outcome, Outcome::Unknown | Outcome::NotSent);
        let mut state = self.state();
        state.turn += 1;
        let turn = state.turn;
        state.sent_at.insert(cell.clone(), turn);
        let current = state.epoch == epoch;
        if lost {
            // Không biết vMix đang hiện gì, nên lần sau phải gửi.
            state.known.remove(cell);
        } else if current {
            let rejected = outcome == Outcome::Rejected;
            state.known.insert(cell.clone(), Known { value, rejected });
        }
        let before = state.problems.get(&cell.input.key).cloned();
        let problem = Problem {
            outcome,
            detail: detail.clone(),
        };
        if outcome == Outcome::Done {
            // Trường khác của title này còn hỏng thì chưa được xóa lỗi.
            let State {
                known, problems, ..
            } = &mut *state;
            let failing = known
                .iter()
                .any(|(c, k)| k.rejected && c.input == cell.input);
            if !failing {
                problems.remove(&cell.input.key);
            }
        } else if current {
            state
                .problems
                .insert(cell.input.key.clone(), problem.clone());
        }
        let after = state.problems.get(&cell.input.key).cloned();
        drop(state);
        // Lỗi lặp lại mỗi giây thì chỉ ghi lần đầu.
        let repeated = outcome != Outcome::Done && before.as_ref() == Some(&problem);
        if !repeated && !(cell.quiet && outcome == Outcome::Done) {
            let item = CueItem::new("", ItemBody::vmix(&call.function, Some(cell.input.clone())));
            let report = Report {
                outcome,
                detail,
                request: describe(call),
                took,
            };
            self.player.0.record(&item, source, &report);
        }
        if before != after {
            self.changed.send_replace(());
        }
        lost
    }
}

fn call(cell: &Cell, value: &str) -> Call {
    let function = match cell.kind {
        TitleKind::Text => "SetText",
        TitleKind::Image => "SetImage",
        TitleKind::Color => "SetColor",
    };
    let input = match cell.input.key.is_empty() {
        true => cell.input.number.to_string(),
        false => cell.input.key.clone(),
    };
    // Giá trị rỗng cũng phải gửi, để xóa chữ cũ.
    Call::new(function)
        .with("Input", input)
        .with("SelectedName", &cell.name)
        .with("Value", value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_common_field_names() {
        let field = |name: &str| {
            let kind = match name.rsplit('.').next() {
                Some("Source") => TitleKind::Image,
                Some("Color") => TitleKind::Color,
                _ => TitleKind::Text,
            };
            guess(&TitleField {
                name: name.into(),
                kind,
            })
        };
        use ScoreField::*;
        for (name, wanted) in [
            ("HomeName.Text", Some(HomeName)),
            ("TeamAway.Text", Some(AwayName)),
            ("Team A Score.Text", Some(HomeScore)),
            ("Score2.Text", Some(AwayScore)),
            ("Đội khách.Text", Some(AwayName)),
            ("Tên đội 1.Text", Some(HomeName)),
            ("Điểm đội B.Text", Some(AwayScore)),
            ("AwayLogo.Source", Some(AwayLogo)),
            ("HomeColor.Fill.Color", Some(HomeColor)),
            ("GuestSets.Text", Some(AwaySets)),
            ("Đồng hồ.Text", Some(Clock)),
            ("GameTime.Text", Some(Clock)),
            ("Hiệp.Text", Some(Period)),
            ("Headline.Text", None),
            ("Data.Text", None),
            ("Background.Source", None),
        ] {
            assert_eq!(field(name), wanted, "{name}");
        }
    }
}
