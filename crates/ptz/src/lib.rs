//! Camera PTZ: gói VISCA và luật giữ/thả (BR-36). Hàm thuần, không mở mạng và không đọc đồng hồ.
//! Đường truyền nằm ở crate `outbound`, còn ai được gửi và khi nào do `app-core` quyết định.

mod motion;
mod visca;

pub use motion::{AXES, Axis, LEASE, Motion, Order, Speeds};
pub use visca::{
    Command, FrameKind, Lamp, Reply, Splitter, ViscaError, read_sony, reset, wrap_sony,
};

/// Số preset trên bảng điều khiển (FR-51).
pub const PRESETS: u8 = 8;
