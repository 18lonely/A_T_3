//! Tự động bám khuôn mặt (F-24). Hàm thuần: nhận hình và thời gian từ ngoài, không mở mạng, không
//! ghi đĩa. Chỉ tìm xem có khuôn mặt ở đâu, không nhận dạng là ai.
//!
//! Đọc hình nằm ở crate `outbound`, còn ai được lái và khi nào do `app-core` quyết định.

mod drive;
mod face;
mod frame;
mod pace;
mod tracker;
mod yunet;

pub use drive::{Drive, Limits};
pub use face::{Detector, Face, Target};
pub use frame::{Frame, HEIGHT, Outline, WIDTH};
pub use pace::Pace;
pub use tracker::{Air, HAND_PAUSE, OnAir, Shot, State, Step, Tracker, Why};
pub use yunet::YuNet;

use std::time::Duration;

/// Tìm khuôn mặt mỗi giây chừng này lần (mục 15.6 của đặc tả). Các khung ở giữa chỉ để biết hình còn
/// sống.
pub const RATE: u32 = 5;
/// Khung hình cũ hơn mức này thì không được dùng để lái. Bằng hạn giữ của BR-36.
pub const FRESH: Duration = Duration::from_millis(400);
