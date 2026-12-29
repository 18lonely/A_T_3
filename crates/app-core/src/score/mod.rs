//! Bảng tỷ số và ticker (F-28, F-29): giữ trạng thái, ghi file, chạy đồng hồ và đẩy vào title vMix.
//!
//! Luật từng môn nằm ở crate `score`. Lệnh từ app, máy tính bảng và HTTP API đều vào đây, dưới
//! cùng một khóa, nên hai máy cùng bấm thì cả hai lần đều được tính.

mod store;
mod titles;
mod values;
mod view;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use domain::{CueItem, InputRef, ItemBody, new_id};
use score::{Match, Order, Refused, Rules, Side, Sport, Ticker, TickerOrder, TickerProblem};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use ts_rs::TS;

pub use titles::{ScoreField, TickerTitle, TitleEdit, TitleTarget};
pub use view::{ScoreView, TickerView, TitlesView};

use crate::{Connection, ConnectionView, Outcome, Player, Problem, Source, commands::Report};
use store::{Saver, load};
use titles::TitleWriter;

const NAME: usize = 40;
const CODE: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Team {
    pub name: String,
    /// Mã viết tắt.
    pub code: String,
    /// `#rrggbb`.
    pub color: String,
    /// Tên file logo trong thư mục của app, là mã băm của nội dung. Không bao giờ là đường dẫn.
    pub logo: Option<String>,
}

impl Default for Team {
    fn default() -> Self {
        Self {
            name: String::new(),
            code: String::new(),
            color: "#2563eb".into(),
            logo: None,
        }
    }
}

/// Bốn kiểu đồ họa (FR-63).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ScoreStyle {
    #[default]
    Bar,
    Broadcast,
    Minimal,
    Table,
}

/// Nội dung `score.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Board {
    pub game: Match,
    pub teams: [Team; 2],
    pub style: ScoreStyle,
    pub titles: Vec<TitleTarget>,
}

impl Default for Board {
    fn default() -> Self {
        let team = |code: &str, color: &str| Team {
            name: export::with("score-team-default", &[("code", code)]),
            code: code.into(),
            color: color.into(),
            logo: None,
        };
        Self {
            game: Match::default(),
            teams: [team("A", "#2563eb"), team("B", "#ea580c")],
            style: ScoreStyle::default(),
            titles: Vec::new(),
        }
    }
}

/// Nội dung `ticker.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct TickerBoard {
    pub ticker: Ticker,
    pub title: Option<TickerTitle>,
}

/// Khai báo trận đấu. Mỗi lần chỉ nêu phần nó đổi, để hai máy cùng sửa không đè lên nhau.
#[derive(Clone, Debug, PartialEq, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ScoreEdit {
    Team {
        side: Side,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        color: Option<String>,
    },
    Sport {
        sport: Sport,
    },
    Rules {
        rules: Rules,
    },
    Style {
        style: ScoreStyle,
    },
    ClearLogo {
        side: Side,
    },
}

#[derive(Default)]
pub(crate) struct Live {
    pub board: Board,
    pub ticker: TickerBoard,
}

pub(crate) struct Inner {
    live: Mutex<Live>,
    player: Player,
    connection: watch::Receiver<Arc<ConnectionView>>,
    folder: Option<PathBuf>,
    saver: Saver,
    score_titles: TitleWriter,
    ticker_titles: TitleWriter,
    changed: watch::Sender<()>,
    ticker_changed: watch::Sender<()>,
    /// Đánh thức tác vụ đồng hồ.
    wake: Notify,
    started: (i64, Instant),
}

#[derive(Clone)]
pub struct Scoreboard(Arc<Inner>);

pub(crate) fn wall_ms() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_millis() as i64)
}

/// Một dòng, bỏ ký tự điều khiển, không quá dài.
fn line(text: &str, most: usize) -> String {
    let clean = text.chars().filter(|c| !c.is_control());
    clean
        .collect::<String>()
        .trim()
        .chars()
        .take(most)
        .collect()
}

fn color(text: &str) -> Option<String> {
    let hex = text.strip_prefix('#')?;
    let fits = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    fits.then(|| format!("#{}", hex.to_ascii_lowercase()))
}

impl Scoreboard {
    /// Phải gọi bên trong một runtime Tokio. `folder` giữ `score.json`, `ticker.json` và logo đội,
    /// `None` là không ghi gì.
    pub fn spawn(
        player: &Player,
        connection: &Connection,
        folder: Option<&Path>,
        limit: Duration,
    ) -> Self {
        let (saver, live) = load(folder);
        let connection = connection.view();
        let changed = watch::Sender::default();
        let ticker_changed = watch::Sender::default();
        let inner = Arc::new(Inner {
            live: Mutex::new(live),
            score_titles: TitleWriter::spawn(player, &connection, limit, changed.clone()),
            ticker_titles: TitleWriter::spawn(player, &connection, limit, ticker_changed.clone()),
            player: player.clone(),
            connection,
            folder: folder.map(Path::to_owned),
            saver,
            changed,
            ticker_changed,
            wake: Notify::new(),
            started: (wall_ms(), Instant::now()),
        });
        tokio::spawn(inner.clone().run());
        Self(inner)
    }

    /// Báo khi tỷ số, khai báo hoặc tình trạng gửi title đổi. Đồng hồ chạy thì không báo.
    pub fn changes(&self) -> watch::Receiver<()> {
        self.0.changed.subscribe()
    }

    pub fn ticker_changes(&self) -> watch::Receiver<()> {
        self.0.ticker_changed.subscribe()
    }

    /// Trạng thái lúc này, kể cả đồng hồ đang chạy.
    pub fn view(&self) -> ScoreView {
        view::score(&self.0.live().board, self.0.now())
    }

    pub fn titles(&self) -> TitlesView {
        let titles = self.0.live().board.titles.clone();
        // Lấy ra rồi mới dùng, vì bên trong còn hỏi lại kết nối một lần nữa.
        let connection = self.0.connection.borrow().clone();
        view::titles(titles, &self.0.score_titles, &connection)
    }

    pub fn ticker(&self) -> TickerView {
        let live = self.0.live();
        view::ticker(&live, &self.0.ticker_titles, self.0.now())
    }

    /// Các giá trị dạng chữ, cho nguồn dữ liệu của vMix và chương trình khác.
    pub fn data(&self) -> BTreeMap<ScoreField, String> {
        let live = self.0.live();
        values::all(&live.board, self.0.now(), None)
    }

    pub fn order(&self, source: Source, order: Order) -> Result<(), Refused> {
        let mut live = self.0.live();
        live.board.game.apply(order, self.0.now())?;
        let text = values::describe(order, &live.board);
        self.0.touched(live, Some(source));
        self.0.record(source, text);
        Ok(())
    }

    pub fn edit(&self, source: Source, edit: ScoreEdit) {
        let mut live = self.0.live();
        let board = &mut live.board;
        match edit {
            ScoreEdit::Team {
                side,
                name,
                code,
                color: wanted,
            } => {
                let team = &mut board.teams[side.index()];
                if let Some(name) = name {
                    team.name = line(&name, NAME);
                }
                if let Some(code) = code {
                    team.code = line(&code, CODE);
                }
                if let Some(color) = wanted.as_deref().and_then(color) {
                    team.color = color;
                }
            }
            ScoreEdit::Sport { sport } => board.game.set_sport(sport),
            ScoreEdit::Rules { rules } => board.game.set_rules(rules),
            ScoreEdit::Style { style } => board.style = style,
            ScoreEdit::ClearLogo { side } => board.teams[side.index()].logo = None,
        }
        self.0.touched(live, Some(source));
    }

    /// Đặt logo từ nội dung một file ảnh. Trả `false` nếu không phải ảnh JPEG hay PNG, hoặc không
    /// ghi được.
    pub fn set_logo(&self, side: Side, picture: &[u8]) -> bool {
        let Some(folder) = &self.0.folder else {
            return false;
        };
        let Some(name) = store::keep_logo(folder, picture) else {
            return false;
        };
        let mut live = self.0.live();
        live.board.teams[side.index()].logo = Some(name);
        self.0.touched(live, None);
        true
    }

    /// Logo đang dùng của một đội. Không nhận tên file từ bên ngoài, nên không đọc được file khác.
    pub fn logo(&self, side: Side) -> Option<Vec<u8>> {
        let path = {
            let live = self.0.live();
            values::logo_path(&live.board.teams[side.index()], self.0.folder.as_deref())
        };
        std::fs::read(path?).ok()
    }

    pub fn edit_titles(&self, source: Source, edit: TitleEdit) -> Result<(), Problem> {
        let mut live = self.0.live();
        let connection = self.0.connection.borrow().clone();
        titles::edit(&mut live.board.titles, edit, &connection)?;
        self.0.touched(live, Some(source));
        Ok(())
    }

    /// Gửi lại mọi giá trị, dù trước đó đã gửi (UC-19).
    pub fn resend(&self) {
        self.0.score_titles.forget();
        self.0.ticker_titles.forget();
    }

    pub fn order_ticker(&self, source: Source, order: TickerOrder) -> Result<(), TickerProblem> {
        let mut live = self.0.live();
        live.ticker.ticker.apply(order)?;
        self.0.touched(live, Some(source));
        Ok(())
    }

    /// Title nhận nội dung ticker. `None` là thôi gửi.
    pub fn set_ticker_title(&self, source: Source, title: Option<TickerTitle>) {
        let mut live = self.0.live();
        live.ticker.title = title.map(|title| TickerTitle {
            name: line(&title.name, 100),
            ..title
        });
        self.0.touched(live, Some(source));
    }

    /// Ghi hết xuống đĩa trước khi thoát.
    pub fn close(&self) {
        let live = self.0.live();
        self.0.saver.save(&live, self.0.now());
        drop(live);
        self.0.saver.flush(Duration::from_secs(2));
    }
}

impl Inner {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap()
    }

    /// Giờ Unix, nhưng không nhảy khi Windows chỉnh giờ hệ thống lúc app đang chạy.
    fn now(&self) -> i64 {
        let (wall, since) = self.started;
        wall + since.elapsed().as_millis() as i64
    }

    /// Vừa đổi: ghi file, tính lại giá trị cho title, báo cho giao diện. Nhận cả khóa, để hai
    /// thay đổi liên tiếp không ghi hay gửi sai thứ tự.
    fn touched(&self, live: MutexGuard<'_, Live>, source: Option<Source>) {
        self.saver.save(&live, self.now());
        self.push(&live, source);
        drop(live);
        self.changed.send_replace(());
        self.ticker_changed.send_replace(());
        self.wake.notify_one();
    }

    fn push(&self, live: &Live, source: Option<Source>) {
        let now = self.now();
        let board = &live.board;
        let values = values::all(board, now, self.folder.as_deref());
        self.score_titles
            .want(titles::cells(&board.titles, &values), source);
        let ticker = view::ticker_text(live, now);
        self.ticker_titles
            .want(titles::ticker_cell(&live.ticker, ticker), source);
    }

    fn record(&self, source: Source, text: String) {
        let item = CueItem::new(text, ItemBody::vmix("Score", None));
        let report = Report {
            outcome: Outcome::Done,
            detail: String::new(),
            request: String::new(),
            took: Duration::ZERO,
        };
        self.player.0.record(&item, source, &report);
    }

    /// Đồng hồ và nhịp lật của ticker. Chỉ thức dậy khi chữ trên bảng sắp đổi.
    async fn run(self: Arc<Self>) {
        loop {
            let wait = {
                let mut live = self.live();
                let now = self.now();
                let settled = live.board.game.clock.settle(now);
                self.push(&live, None);
                let clock = live.board.game.clock.next_change(now);
                let flips = live.ticker.title.is_some()
                    && live.ticker.ticker.mode == score::TickerMode::Flip;
                let flip = flips.then(|| live.ticker.ticker.next_flip(now));
                if settled {
                    self.touched(live, None);
                }
                [clock, flip].into_iter().flatten().min()
            };
            match wait {
                Some(ms) => {
                    // Dậy sớm một chút thì chữ chưa đổi, nên thêm một mili giây.
                    let wait = Duration::from_millis(ms.max(0) as u64 + 1);
                    let _ = timeout(wait, self.wake.notified()).await;
                }
                None => self.wake.notified().await,
            }
            // Bấm dồn dập thì gộp lại, để tác vụ này không chạy liên tục.
            sleep(Duration::from_millis(2)).await;
        }
    }
}

/// Input vMix để gắn vào khai báo.
pub(crate) fn input_ref(input: &vmix::Input) -> InputRef {
    InputRef {
        key: input.key.clone(),
        number: input.number,
        title: input.title.clone(),
        kind: input.kind.clone(),
    }
}

pub(crate) fn fresh_id() -> String {
    new_id()
}
