//! Xuất cấu hình Companion (F-33): xem trước từng trang và ghi file.

use std::path::PathBuf;

use export::{
    Camera, Deck, DeckContent, DeckOptions, DeckPreview, companion_config, companion_deck,
};
use plan_store::{FileError, write_atomic};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::Core;

fn deck(core: &Core, options: &DeckOptions) -> Option<Deck> {
    let plan = core.workspace.lock().unwrap().plan()?;
    let view = core.ptz.view();
    let mut cameras = view.cameras.iter();
    let active = cameras.find(|c| Some(&c.id) == view.active.as_ref());
    let camera = active.map(|camera| Camera {
        presets: camera
            .presets
            .iter()
            .map(|preset| (preset.number, preset.name.clone()))
            .collect(),
    });
    let content = DeckContent {
        plan: &plan,
        camera,
    };
    Some(companion_deck(&content, options))
}

#[tauri::command(async)]
pub fn companion_preview(
    core: State<Core>,
    options: DeckOptions,
    page: usize,
) -> Option<DeckPreview> {
    Some(deck(&core, &options)?.preview(page))
}

/// Vì sao không xuất được.
#[derive(Serialize)]
#[serde(untagged)]
pub enum CompanionError {
    File(FileError),
    Reason(&'static str),
}

/// `base` là địa chỉ Companion sẽ gọi. `pin` là `None` thì file không có PIN, người dùng tự điền
/// trong Companion. App chỉ giữ PIN dạng băm, nên ở đây chỉ kiểm được là đúng hay sai.
#[tauri::command(async)]
pub fn export_companion(
    app: AppHandle,
    path: PathBuf,
    options: DeckOptions,
    base: String,
    pin: Option<String>,
) -> Result<(), CompanionError> {
    let core = app.state::<Core>();
    if let Some(pin) = &pin
        && !core.web.is_pin(pin)
    {
        return Err(CompanionError::Reason("badPin"));
    }
    let deck = deck(&core, &options).ok_or(CompanionError::Reason("noPlan"))?;
    let version = app.package_info().version.to_string();
    let config = companion_config(&deck, &base, pin.as_deref(), &version).to_string();
    write_atomic(&path, config.as_bytes()).map_err(|error| CompanionError::File(error.into()))?;
    Ok(())
}
