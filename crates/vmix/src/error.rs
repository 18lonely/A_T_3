use serde::Serialize;
use ts_rs::TS;

/// Mã lỗi để giao diện tự chọn câu thông báo tiếng Việt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum VmixErrorCode {
    /// Địa chỉ nhập vào không hợp lệ.
    BadAddress,
    /// Máy không trả lời trong thời gian cho phép.
    Timeout,
    /// Máy có trả lời nhưng không mở được kết nối.
    Unreachable,
    /// Có máy chủ web nhưng không phải vMix.
    NotVmix,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS, thiserror::Error)]
#[error("{code:?}: {detail}")]
#[ts(export)]
pub struct VmixError {
    pub code: VmixErrorCode,
    /// Chi tiết kỹ thuật, chỉ để ghi nhật ký và hiện trong tooltip.
    pub detail: String,
}

impl VmixError {
    pub fn new(code: VmixErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}
