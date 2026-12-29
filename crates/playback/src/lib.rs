//! Quy tắc phát chương trình (BR-10 đến BR-22) và hẹn giờ (F-15).
//!
//! Crate này không tự đọc đồng hồ và không gọi mạng: thời điểm hiện tại luôn được đưa vào,
//! việc cần làm được trả ra. Nhờ vậy show dài vài tiếng kiểm thử xong trong vài mili giây.

mod engine;
mod schedule;

pub use engine::{Effect, Engine, Event, InputLengths, Ms, State, Status, World};
pub use schedule::{Alarm, Fire, Repeat, Schedule};
