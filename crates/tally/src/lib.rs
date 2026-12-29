//! Đầu ra tally (F-25): quy tắc, biến và gói tin. Hàm thuần, việc gửi nằm ở `app-core`.

mod osc;
mod rule;
mod tsl;

pub use rule::{Content, Lit, Packet, Protocol, Rule, RuleProblem, TallySetup, When};
pub use tsl::ascii;
