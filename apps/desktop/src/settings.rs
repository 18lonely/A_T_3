//! Các lệnh về cài đặt. Mỗi thay đổi có hiệu lực ngay và được ghi xuống `settings.toml`.

use app_core::{Found, PlanDefaults, Settings, Theme, ThumbSettings, VmixError};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::{Core, vmix::endpoint};

#[tauri::command]
pub fn settings(core: State<Core>) -> Settings {
    core.settings.lock().unwrap().get().clone()
}

#[tauri::command]
pub fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Mở tài liệu người dùng nằm cạnh app, bằng trình duyệt mặc định.
#[tauri::command(async)]
pub fn open_manual(app: AppHandle) -> Result<(), String> {
    let folder = app.path().resource_dir().map_err(|e| e.to_string())?;
    let manual = folder.join("Huong-dan-su-dung.html");
    if !manual.is_file() {
        return Err(manual.display().to_string());
    }
    let opened = app
        .opener()
        .open_path(manual.to_string_lossy(), None::<&str>);
    opened.map_err(|error| error.to_string())
}

#[tauri::command]
pub fn set_theme(core: State<Core>, theme: Theme) {
    core.remember(|s| s.theme = theme);
}

#[tauri::command]
pub fn set_vmix_keys(core: State<Core>, on: bool) {
    core.remember(|s| s.vmix_keys = on);
}

/// Đổi cổng máy chủ ảnh hoặc chu kỳ làm mới, rồi tìm lại ảnh ngay.
#[tauri::command]
pub fn set_thumbs(core: State<Core>, thumbs: ThumbSettings) {
    core.thumb_reader.configure(thumbs.port, thumbs.refresh());
    core.remember(|s| s.thumbs = thumbs);
}

#[tauri::command]
pub fn set_plan_defaults(core: State<Core>, defaults: PlanDefaults) {
    core.remember(|s| s.new_plan = defaults);
}

/// Đọc thử một địa chỉ vMix, chưa đổi máy đang nối. `None` khi đang ở Mock Mode.
#[tauri::command]
pub async fn check_vmix(
    core: State<'_, Core>,
    host: String,
    port: u16,
) -> Result<Option<Found>, VmixError> {
    core.connection.check(&endpoint(&host, port)?).await
}

#[tauri::command]
pub fn awake(core: State<Core>) -> bool {
    core.awake.on()
}

/// Trả về trạng thái sau khi đổi, vẫn là `false` nếu Windows từ chối.
#[tauri::command]
pub fn set_awake(core: State<Core>, on: bool) -> bool {
    core.awake.set(on)
}
