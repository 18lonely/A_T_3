//! Các lệnh về phát chương trình. Giao diện chỉ gửi yêu cầu, engine chạy ở lõi.

use app_core::{BackgroundView, PlayError, PlaybackView, Problem, ScanError, ScanResult, Schedule};
use domain::{CueItem, InputRef};
use tauri::State;

use crate::Core;

#[tauri::command]
pub fn playback(core: State<Core>) -> PlaybackView {
    core.player.view()
}

/// Phát tiếp, nhảy tới cue `from`, hoặc bắt đầu, tùy trạng thái hiện tại.
#[tauri::command]
pub fn play(core: State<Core>, from: Option<String>) -> Result<(), PlayError> {
    core.player.play(from)
}

#[tauri::command]
pub fn pause(core: State<Core>) {
    core.player.pause();
}

#[tauri::command]
pub fn stop(core: State<Core>) {
    core.player.stop();
}

/// `held` là cue đang giữ mà người bấm nhìn thấy, `from` là cue để bắt đầu khi đang nghỉ.
#[tauri::command]
pub fn go(core: State<Core>, held: Option<String>, from: Option<String>) -> Result<(), PlayError> {
    core.player.go(held, from)
}

#[tauri::command]
pub fn set_repeat(core: State<Core>, on: bool) {
    core.player.set_repeat(on);
}

#[tauri::command]
pub fn set_schedule(core: State<Core>, schedule: Option<Schedule>) {
    core.player.set_schedule(schedule);
}

/// Chạy ngay một lệnh: nút trong timeline, chạy thử, phím tắt vMix.
#[tauri::command]
pub async fn run_command(core: State<'_, Core>, item: CueItem) -> Result<(), Problem> {
    core.player.run_command(item).await
}

/// Đặt mọi video trong vMix về đầu. Trả về số video.
#[tauri::command]
pub async fn rewind_videos(core: State<'_, Core>) -> Result<usize, Problem> {
    core.player.rewind_videos().await
}

/// Quét thời lượng các mục `from` đến `to` của một Video List.
#[tauri::command]
pub async fn scan_list(
    core: State<'_, Core>,
    key: String,
    from: u32,
    to: u32,
) -> Result<ScanResult, ScanError> {
    let pictures = Some((&*core.snapshots, &*core.thumbs));
    core.player.scan_list(&key, from..=to, pictures).await
}

#[tauri::command]
pub fn stop_scan(core: State<Core>) {
    core.player.stop_scan();
}

/// Trạng thái cho ô nhỏ hiện khi cửa sổ chính đang đóng.
#[tauri::command]
pub fn background(core: State<Core>) -> BackgroundView {
    core.player.background()
}

/// Bật tắt một kênh overlay bằng tay. Trả về lý do nếu vMix không nhận.
#[tauri::command]
pub async fn toggle_overlay(core: State<'_, Core>, channel: u8) -> Result<(), Problem> {
    core.player.toggle_overlay(channel).await
}

#[tauri::command]
pub async fn show_overlay(
    core: State<'_, Core>,
    channel: u8,
    input: Option<InputRef>,
) -> Result<(), Problem> {
    core.player.show_overlay(channel, input).await
}

#[tauri::command]
pub async fn select_category(core: State<'_, Core>, name: String) -> Result<(), Problem> {
    core.player.select_category(&name).await
}
