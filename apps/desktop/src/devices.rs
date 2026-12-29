//! Các lệnh về thiết bị: camera PTZ, đầu ra tally, MIDI và joystick.

use std::{path::PathBuf, sync::Arc, time::Duration};

use app_core::{
    ACTIONS, ActionSpec, ControlFileError, ControlSetup, ControlView, Problem, PtzCommand, PtzMove,
    PtzSetup, PtzView, Signal, Source, TallySetup, TallyView, VIRTUAL_DEVICE,
};
use plan_store::{FileError, write_atomic};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use crate::Core;

/// Đủ để gói dừng và gói tắt đèn rời máy. Không chờ lâu hơn, vì người dùng đang đợi.
const LEAVE: Duration = Duration::from_millis(500);

/// Chuyển mọi thay đổi của lõi cho giao diện.
pub fn forward<T: Serialize + Send + Sync + 'static>(
    app: &AppHandle,
    name: &'static str,
    mut changes: watch::Receiver<Arc<T>>,
) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            let view = changes.borrow_and_update().clone();
            let _ = app.emit(name, &*view);
            // Gộp các thay đổi dồn dập. Giá trị cuối cùng luôn được gửi.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
}

/// Dừng mọi camera, tắt mọi đèn tally. Gọi trước khi vào Mock Mode và khi thoát app.
pub async fn leave(core: &Core) {
    tokio::join!(core.ptz.leave(LEAVE), core.tally.leave(LEAVE));
}

/// Dừng camera trước khi đổi máy vMix, vì sau đó không còn đường tới máy cũ.
pub async fn halt(core: &Core) {
    core.ptz.halt(LEAVE).await;
}

/// Cửa sổ chính không còn được chọn: không biết chắc tay còn giữ nút hay không, nên dừng (BR-36).
pub fn unfocused(core: &Core) {
    core.ptz.release(Source::App);
    core.controls.blur();
}

// Camera

#[tauri::command]
pub fn ptz(core: State<Core>) -> PtzView {
    PtzView::clone(&core.ptz.view())
}

#[tauri::command]
pub fn ptz_setup(core: State<Core>) -> PtzSetup {
    core.ptz.setup()
}

// Chạy bất đồng bộ, vì mỗi camera cần một tác vụ trong runtime Tokio.
#[tauri::command]
pub async fn set_ptz_setup(core: State<'_, Core>, setup: PtzSetup) -> Result<(), ()> {
    core.ptz.set_setup(setup);
    Ok(())
}

#[tauri::command]
pub fn ptz_hold(core: State<Core>, camera: String, order: PtzMove) -> Result<(), Problem> {
    core.ptz.hold(Some(&camera), Source::App, order)
}

#[tauri::command]
pub async fn ptz_command(
    core: State<'_, Core>,
    camera: String,
    command: PtzCommand,
) -> Result<(), Problem> {
    core.ptz.command(Some(&camera), Source::App, command).await
}

// Đầu ra tally

#[tauri::command]
pub fn tally(core: State<Core>) -> TallyView {
    TallyView::clone(&core.tally.view())
}

#[tauri::command]
pub async fn set_tally(core: State<'_, Core>, setup: TallySetup) -> Result<(), ()> {
    core.tally.set_setup(setup);
    Ok(())
}

#[tauri::command]
pub async fn test_tally(core: State<'_, Core>, id: String, on: bool) -> Result<(), Problem> {
    core.tally.test(&id, on).await
}

// MIDI và joystick

#[tauri::command]
pub fn controls(core: State<Core>) -> ControlView {
    ControlView::clone(&core.controls.view())
}

#[tauri::command]
pub fn actions() -> &'static [ActionSpec] {
    ACTIONS
}

#[tauri::command(async)]
pub fn set_controls(core: State<Core>, setup: ControlSetup) {
    core.controls.set_setup(setup);
}

#[tauri::command]
pub fn learn_control(core: State<Core>, on: bool) {
    core.controls.learn(on);
}

/// Thiết bị ảo trên màn hình (FR-56). Trang chỉ được đóng vai thiết bị ảo, không giả được thiết bị
/// thật.
#[tauri::command]
pub fn virtual_signal(core: State<Core>, mut signal: Signal) {
    signal.from.device.name = VIRTUAL_DEVICE.into();
    core.controls.virtual_signal(signal);
}

#[tauri::command(async)]
pub fn pick_controls(app: AppHandle) -> Option<PathBuf> {
    let dialog = app.dialog().file();
    let dialog = dialog.add_filter("Phép gán (*.json)", &["json"]);
    dialog.blocking_pick_file()?.into_path().ok()
}

#[tauri::command(async)]
pub fn export_controls(core: State<Core>, path: PathBuf) -> Result<(), FileError> {
    Ok(write_atomic(&path, &core.controls.export())?)
}

/// Lỗi khi nhập: không đọc được file, hoặc nội dung không đúng.
#[derive(Serialize)]
#[serde(untagged)]
pub enum ImportError {
    File(FileError),
    Content(ControlFileError),
}

/// Trả về số phép gán đã thêm.
#[tauri::command(async)]
pub fn import_controls(core: State<Core>, path: PathBuf) -> Result<usize, ImportError> {
    let bytes = std::fs::read(path).map_err(|error| ImportError::File(error.into()))?;
    let added = core.controls.import(&bytes);
    added.map_err(ImportError::Content)
}
