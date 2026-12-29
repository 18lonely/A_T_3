//! Bảng tỷ số và ticker (F-28, F-29). Mọi hàm ở đây là hàm thuần: thời gian luôn do nơi gọi đưa
//! vào, nên thử được cả trận đấu trong vài mili giây.

mod clock;
mod game;
mod matches;
mod rounds;
mod sets;
mod sport;
mod tennis;
mod ticker;

pub use clock::{Clock, ClockOrder};
pub use game::{Count, Ending, Finish, Game, Half, Part, Side};
pub use matches::{MAX_UNDO, Match, Order, Refused};
pub use sport::{
    Deuce, FinalSet, Fouls, Preset, Rules, SPORTS, Scoring, Sport, SportSpec, find as sport_spec,
};
pub use ticker::{Ticker, TickerItem, TickerMode, TickerOrder, TickerProblem};
