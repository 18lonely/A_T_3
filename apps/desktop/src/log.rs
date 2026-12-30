//! Các lệnh về nhật ký. Đọc file ngoài luồng giao diện, vì một ngày có thể rất nhiều dòng.

use std::{fs, path::PathBuf};

use app_core::{AirRow, LogPage, TrialError, trial_pack};
use plan_store::{FileError, write_atomic};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::Core;

/// Thư mục nhật ký và các ngày có nhật ký, mới nhất đứng đầu.
#[tauri::command(async)]
pub fn log_days(core: State<Core>) -> (PathBuf, Vec<String>) {
    (core.logs.folder().to_owned(), core.logs.days())
}

/// `after` là `next` của lần đọc trước, để chỉ nhận phần mới.
#[tauri::command(async)]
pub fn log_commands(core: State<Core>, day: String, after: usize) -> Result<LogPage, FileError> {
    Ok(core.logs.commands(&day, after)?)
}

#[tauri::command(async)]
pub fn log_air(core: State<Core>, day: String) -> Result<Vec<AirRow>, FileError> {
    Ok(core.logs.air(&day)?)
}

/// `air` là nhật ký phát, ngược lại là nhật ký lệnh.
#[tauri::command(async)]
pub fn export_log(
    core: State<Core>,
    day: String,
    air: bool,
    path: PathBuf,
) -> Result<(), FileError> {
    let csv = match air {
        true => core.logs.air_csv(&day)?,
        false => core.logs.commands_csv(&day)?,
    };
    write_atomic(&path, &csv)?;
    *core.exported.lock().unwrap() = Some(path);
    Ok(())
}

/// Gói để gửi về sau khi thử với vMix thật. Tên người dùng đặt đã được che.
#[tauri::command]
pub async fn export_trial(
    app: AppHandle,
    core: State<'_, Core>,
    path: PathBuf,
) -> Result<(), TrialError> {
    let version = app.package_info().version.to_string();
    let pack = trial_pack(&core.connection, &core.logs, &version).await?;
    Ok(write_atomic(&path, &pack)?)
}

#[tauri::command(async)]
pub fn open_log_folder(app: AppHandle, core: State<Core>) -> Result<(), String> {
    let folder = core.logs.folder();
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let opened = app
        .opener()
        .open_path(folder.to_string_lossy(), None::<&str>);
    opened.map_err(|error| error.to_string())
}
