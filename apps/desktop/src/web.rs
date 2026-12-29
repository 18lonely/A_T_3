//! Bật tắt Web Controller (F-30). Máy chủ nằm ở crate `web`, chạy trong tiến trình của app nên
//! đóng cửa sổ chính thì máy tính bảng vẫn điều khiển được show.

use std::{path::Path, sync::Arc};

use app_core::WebSettings;
use tauri::{AppHandle, Emitter, Manager, State};
use web::{Access, DEFAULT_PORT, Hub, WebError, WebServer, WebView, free_port};

use crate::Core;

pub struct WebController {
    hub: Arc<Hub>,
    /// Khóa bất đồng bộ, vì đổi cổng phải chờ máy chủ cũ nhả cổng ra.
    server: tokio::sync::Mutex<Option<WebServer>>,
    error: std::sync::Mutex<Option<WebError>>,
}

pub fn hub(app: &AppHandle, folder: &Path, core: &crate::Parts) -> Arc<Hub> {
    let files = app.clone();
    Arc::new(Hub {
        player: core.player.clone(),
        ptz: core.ptz.clone(),
        score: core.score.clone(),
        connection: core.connection.view(),
        levels: core.levels.clone(),
        thumbs: core.thumbs.clone(),
        access: Arc::new(Access::open(folder)),
        edit: core.edit.clone(),
        assets: Box::new(move |name| {
            let asset = files.asset_resolver().get(name.to_owned())?;
            Some((asset.bytes, asset.mime_type))
        }),
        version: app.package_info().version.to_string(),
        devices: tokio::sync::watch::Sender::new(0),
    })
}

impl WebController {
    pub fn new(hub: Arc<Hub>) -> Self {
        Self {
            hub,
            server: tokio::sync::Mutex::default(),
            error: std::sync::Mutex::default(),
        }
    }
}

impl WebController {
    /// Người đang ngồi ở app gõ đúng PIN hay không. Không tính vào số lần sai của máy tính bảng.
    pub fn is_pin(&self, pin: &str) -> bool {
        self.hub.access.is_pin(pin)
    }
}

fn settings(core: &Core) -> WebSettings {
    core.settings.lock().unwrap().get().web.clone()
}

async fn view(core: &Core) -> WebView {
    let settings = settings(core);
    let running = core.web.server.lock().await.is_some();
    let error = *core.web.error.lock().unwrap();
    WebView {
        has_pin: core.web.hub.access.has_pin(),
        running,
        error,
        suggested_port: match error {
            Some(WebError::PortBusy | WebError::PortDenied) => free_port(settings.port),
            _ => None,
        },
        addresses: match running {
            true => web::addresses(settings.lan, settings.port),
            false => Vec::new(),
        },
        devices: *core.web.hub.devices.borrow(),
        settings,
    }
}

/// Đưa máy chủ về đúng như cài đặt, rồi báo cho giao diện.
pub async fn apply(app: &AppHandle) {
    let core = app.state::<Core>();
    {
        let mut server = core.web.server.lock().await;
        if let Some(old) = server.take() {
            old.close().await;
        }
        let WebSettings { enabled, lan, port } = settings(&core);
        let mut error = None;
        if enabled {
            match WebServer::start(core.web.hub.clone(), lan, port) {
                Ok(new) => *server = Some(new),
                Err(reason) => error = Some(reason),
            }
        }
        *core.web.error.lock().unwrap() = error;
    }
    let _ = app.emit("web", view(&core).await);
}

/// Báo khi có máy vào hoặc ra.
pub async fn follow_devices(app: AppHandle) {
    let mut devices = app.state::<Core>().web.hub.devices.subscribe();
    while devices.changed().await.is_ok() {
        // Máy tính bảng nối lại thì số giảm rồi tăng ngay, đợi một chút cho khỏi nháy.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        devices.mark_unchanged();
        let _ = app.emit("web", view(&app.state::<Core>()).await);
    }
}

#[tauri::command]
pub async fn web(core: State<'_, Core>) -> Result<WebView, ()> {
    Ok(view(&core).await)
}

#[tauri::command]
pub async fn set_web(app: AppHandle, settings: WebSettings) {
    let core = app.state::<Core>();
    let port = if settings.port == 0 {
        DEFAULT_PORT
    } else {
        settings.port
    };
    core.remember(|s| s.web = WebSettings { port, ..settings });
    apply(&app).await;
}

/// Trả `false` nếu PIN không hợp lệ hoặc không ghi được. Mọi máy phải nhập lại PIN mới.
#[tauri::command]
pub async fn set_web_pin(app: AppHandle, pin: String) -> bool {
    let access = app.state::<Core>().web.hub.access.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || access.set_pin(&pin));
    let saved = saved.await.is_ok_and(|saved| saved.is_ok());
    // Mở lại máy chủ để ngắt các máy đang nối bằng phiên cũ.
    apply(&app).await;
    saved
}
