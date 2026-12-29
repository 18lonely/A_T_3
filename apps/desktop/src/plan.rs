//! Các lệnh về kế hoạch. Lệnh có đọc ghi đĩa hoặc mở hộp thoại chạy ngoài luồng giao diện.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use app_core::{EditPlan, ModuleView, PlanView, Recovery, Workspace};
use domain::{CATALOG, EditError, FunctionSpec, PlanEdit};
use export::CsvOptions;
use plan_store::{EXTENSION, FileError, ImportReport, write_atomic};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::Core;

/// Đổi kế hoạch rồi báo cho giao diện, kể cả khi thao tác thất bại giữa chừng.
pub fn change<T>(app: &AppHandle, action: impl FnOnce(&mut Workspace) -> T) -> T {
    let core = app.state::<Core>();
    let mut workspace = core.workspace.lock().unwrap();
    workspace.set_playing(core.player.playing());
    let result = action(&mut workspace);
    // Sửa cue phía sau có hiệu lực ngay khi đang phát.
    core.player.set_plan(workspace.plan());
    // Gửi khi còn giữ khóa, để hai thay đổi liên tiếp không tới sai thứ tự.
    let _ = app.emit("plan", workspace.view());
    result
}

/// Cửa sửa kế hoạch cho máy tính bảng, HTTP API, MIDI và joystick.
pub fn editor(app: &AppHandle) -> EditPlan {
    let app = app.clone();
    Arc::new(move |edit| {
        // Thiết bị có thể gửi tín hiệu trước khi app mở xong.
        if app.try_state::<Core>().is_none() {
            return Err(EditError::CueNotFound);
        }
        change(&app, |w| w.edit(edit)).map(|_| ())
    })
}

/// Như [`change`], cho thao tác thay cả kế hoạch.
fn replace<T>(app: &AppHandle, action: impl FnOnce(&mut Workspace) -> T) -> T {
    let player = &app.state::<Core>().player;
    if !player.playing() {
        player.forget();
    }
    change(app, action)
}

#[tauri::command]
pub fn plan(core: State<Core>) -> PlanView {
    core.workspace.lock().unwrap().view()
}

#[tauri::command]
pub fn catalog() -> &'static [FunctionSpec] {
    CATALOG
}

#[tauri::command]
pub fn create_plan(app: AppHandle, name: String, date: String) -> Result<(), EditError> {
    let settings = &app.state::<Core>().settings;
    let defaults = settings.lock().unwrap().get().new_plan.clone();
    let info = defaults.info(date);
    replace(&app, |w| w.create(&name, info))
}

#[tauri::command(async)]
pub fn open_plan(app: AppHandle, path: PathBuf) -> Result<Option<ImportReport>, FileError> {
    let report = replace(&app, |w| w.open(&path))?;
    if report.is_none() {
        app.state::<Core>().remember(|s| s.add_recent(&path));
    }
    Ok(report)
}

#[tauri::command(async)]
pub fn save_plan(app: AppHandle, path: Option<PathBuf>) -> Result<(), FileError> {
    let saved = change(&app, |w| w.save(path))?;
    app.state::<Core>().remember(|s| s.add_recent(&saved));
    Ok(())
}

/// Đọc kế hoạch con để người dùng chọn chỗ nối. Kế hoạch đang mở chưa đổi.
#[tauri::command(async)]
pub fn read_module(core: State<Core>, path: PathBuf) -> Result<ModuleView, FileError> {
    core.workspace.lock().unwrap().read_module(&path)
}

/// Trả về mã cue đầu tiên của phần vừa nối.
#[tauri::command]
pub fn insert_module(app: AppHandle, at: usize) -> Option<String> {
    change(&app, |w| w.insert_module(at))
}

#[tauri::command]
pub fn close_plan(app: AppHandle) {
    replace(&app, Workspace::close);
}

#[tauri::command]
pub fn edit_plan(app: AppHandle, edit: PlanEdit) -> Result<Option<String>, EditError> {
    change(&app, |w| w.edit(edit))
}

#[tauri::command]
pub fn undo(app: AppHandle) -> Result<(), EditError> {
    change(&app, Workspace::undo)
}

#[tauri::command]
pub fn redo(app: AppHandle) -> Result<(), EditError> {
    change(&app, Workspace::redo)
}

#[tauri::command]
pub fn recovery(core: State<Core>) -> Option<Recovery> {
    core.workspace.lock().unwrap().recovery()
}

#[tauri::command]
pub fn restore_recovery(app: AppHandle) {
    replace(&app, Workspace::restore);
}

#[tauri::command]
pub fn discard_recovery(core: State<Core>) {
    core.workspace.lock().unwrap().discard_recovery();
}

#[tauri::command]
pub fn forget_recent(core: State<Core>, path: PathBuf) {
    core.remember(|s| s.recent.retain(|p| *p != path));
}

#[tauri::command(async)]
pub fn pick_open(app: AppHandle) -> Option<PathBuf> {
    app.dialog()
        .file()
        .add_filter("Kế hoạch (*.rmplan, *.dplan)", &[EXTENSION, "dplan"])
        .blocking_pick_file()?
        .into_path()
        .ok()
}

#[tauri::command(async)]
pub fn pick_save(app: AppHandle, name: String, extension: String) -> Option<PathBuf> {
    app.dialog()
        .file()
        .add_filter(format!("*.{extension}"), &[&extension])
        .set_file_name(format!("{}.{extension}", file_name(&name)))
        .blocking_save_file()?
        .into_path()
        .ok()
}

/// Bỏ các ký tự Windows không cho đặt trong tên file.
fn file_name(name: &str) -> String {
    let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
    name.trim_end_matches(['.', ' ']).to_owned()
}

#[tauri::command(async)]
pub fn export_html(core: State<Core>, path: PathBuf, pictures: bool) -> Result<(), FileError> {
    write_export(&core, &path, |plan| {
        let keys = plan.input_keys().filter(|_| pictures);
        export::html(plan, &core.thumbs.collect(keys)).into_bytes()
    })
}

#[tauri::command(async)]
pub fn export_csv(core: State<Core>, path: PathBuf, options: CsvOptions) -> Result<(), FileError> {
    write_export(&core, &path, |plan| export::csv(plan, &options))
}

fn write_export(
    core: &Core,
    path: &Path,
    render: impl FnOnce(&domain::Plan) -> Vec<u8>,
) -> Result<(), FileError> {
    let plan = core.workspace.lock().unwrap().plan();
    if let Some(plan) = plan {
        write_atomic(path, &render(&plan))?;
        *core.exported.lock().unwrap() = Some(path.to_owned());
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_exported(app: AppHandle, core: State<Core>) {
    let path = core.exported.lock().unwrap().clone();
    if let Some(path) = path
        && let Err(error) = app.opener().open_path(path.to_string_lossy(), None::<&str>)
    {
        eprintln!("không mở được file: {error}");
    }
}

/// Đóng cửa sổ chính lúc không còn việc gì đang chạy. Trả về `false` nếu còn phải hỏi.
pub fn close_quietly(core: &Core) -> bool {
    let mut workspace = core.workspace.lock().unwrap();
    if workspace.dirty() || core.player.playing() || core.awake.on() {
        return false;
    }
    // Xóa luôn bản sao lưu cũ, để lần sau không hỏi khôi phục nhầm.
    workspace.set_playing(false);
    workspace.close();
    true
}

/// Người dùng đã chọn thoát, có thể đã bỏ phần chưa lưu.
#[tauri::command]
pub async fn quit(app: AppHandle) {
    let core = app.state::<Core>();
    core.player.stop();
    core.player.finish(Duration::from_secs(2)).await;
    {
        let mut workspace = core.workspace.lock().unwrap();
        workspace.set_playing(false);
        workspace.close();
    }
    app.exit(0);
}
