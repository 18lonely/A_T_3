//! Các lệnh về vMix: kết nối, ảnh thu nhỏ và Mock Mode.
//! Gửi lệnh tới vMix nằm trong `app_core::Player`.

use std::{borrow::Cow, path::PathBuf};

use app_core::{
    AllowError, Connection, ConnectionView, Endpoint, MockInfo, RealVmix, ScoreSide, ThumbStore,
    ThumbsView, VmixError,
};
use plan_store::{FileError, MOCK_EXTENSION, Mock};
use tauri::{
    AppHandle, Manager, Runtime, State, UriSchemeContext,
    http::{Request, Response, StatusCode, header},
};
use tauri_plugin_dialog::DialogExt;

use crate::{Core, devices, now_ms};

/// Cổng tally của vMix là cố định. Biến môi trường chỉ để mỗi bài kiểm thử nối đúng
/// vMix giả lập của mình.
pub fn endpoint(host: &str, port: u16) -> Result<Endpoint, VmixError> {
    let mut endpoint = Endpoint::parse(host, port)?;
    let test_port = std::env::var("RECMEDIA_DIRECTOR_PUSH_PORT").ok();
    if let Some(port) = test_port.and_then(|port| port.parse().ok()) {
        endpoint.push_port = port;
    }
    Ok(endpoint)
}

#[tauri::command]
pub fn connection(core: State<Core>) -> ConnectionView {
    ConnectionView::clone(&core.connection.view().borrow())
}

#[tauri::command]
pub async fn connect(core: State<'_, Core>, host: String, port: u16) -> Result<(), VmixError> {
    let endpoint = endpoint(&host, port)?;
    devices::halt(&core).await;
    core.remember(|s| {
        s.vmix.host = endpoint.host.clone();
        s.vmix.port = endpoint.http_port;
        s.vmix.auto_connect = true;
        s.mock = None;
    });
    core.thumbs.set_mock(None);
    core.connection.connect(endpoint);
    Ok(())
}

#[tauri::command]
pub async fn disconnect(core: State<'_, Core>) -> Result<(), ()> {
    devices::halt(&core).await;
    core.remember(|s| {
        s.vmix.auto_connect = false;
        s.mock = None;
    });
    core.thumbs.set_mock(None);
    core.connection.disconnect();
    Ok(())
}

/// Cho phép gửi lệnh tới vMix thật đang nối. Chỉ cửa sổ app gọi được, máy tính bảng và HTTP API thì
/// không. `vmix` là máy người dùng vừa thấy trong hộp thoại.
#[tauri::command]
pub fn allow_vmix(core: State<Core>, vmix: RealVmix) -> Result<(), AllowError> {
    if core.player.playing() {
        return Err(AllowError::Playing);
    }
    let list = core.connection.allow(vmix)?;
    core.remember(|s| s.allowed_vmix = list);
    Ok(())
}

/// Khóa lại vMix đang nối. Camera qua vMix phải dừng trước, vì khóa rồi thì lệnh dừng cũng không đi.
#[tauri::command]
pub async fn lock_vmix(core: State<'_, Core>) -> Result<(), ()> {
    devices::halt(&core).await;
    let list = core.connection.lock();
    core.remember(|s| s.allowed_vmix = list);
    Ok(())
}

#[tauri::command]
pub fn retry(core: State<Core>) {
    core.connection.retry_now();
}

#[tauri::command]
pub fn thumbs(core: State<Core>) -> ThumbsView {
    core.thumbs.view()
}

/// Đọc lại một ảnh, hoặc mọi ảnh nếu không nêu `key`.
#[tauri::command]
pub fn refresh_thumbs(core: State<Core>, key: Option<String>) {
    core.thumb_reader.refresh(key);
}

/// `http://thumb.localhost/<khóa>?<số bản>`. Số bản đổi khi ảnh đổi nên trang giữ được bản cũ.
pub fn serve_thumb<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let key = request.uri().path().trim_start_matches('/');
    let core = context.app_handle().try_state::<Core>();
    let logo = match key {
        "score-logo-home" => Some(ScoreSide::Home),
        "score-logo-away" => Some(ScoreSide::Away),
        _ => None,
    };
    if let (Some(side), Some(core)) = (logo, &core) {
        let picture = core.score.logo(side);
        let found = picture.is_some();
        let response = Response::builder()
            .status(if found {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            })
            .header(header::CONTENT_TYPE, "image/png");
        return response
            .body(picture.unwrap_or_default().into())
            .expect("tiêu đề cố định luôn hợp lệ");
    }
    let thumb = core.and_then(|core| core.thumbs.get(key));
    let response = match &thumb {
        Some(_) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "max-age=86400, immutable"),
        None => Response::builder().status(StatusCode::NOT_FOUND),
    };
    let body = thumb.map(|t| t.to_vec()).unwrap_or_default();
    response
        .body(body.into())
        .expect("tiêu đề cố định luôn hợp lệ")
}

#[tauri::command(async)]
pub fn pick_mock(app: AppHandle) -> Option<PathBuf> {
    app.dialog()
        .file()
        .add_filter("Mock (*.rmmock, *.xml)", &[MOCK_EXTENSION, "xml"])
        .blocking_pick_file()?
        .into_path()
        .ok()
}

/// Lưu trạng thái vMix đang thấy. Trả về số ảnh đi kèm.
#[tauri::command(async)]
pub fn save_mock(core: State<Core>, path: PathBuf) -> Result<usize, FileError> {
    let view = core.connection.view().borrow().clone();
    let Some(state) = view.vmix.clone() else {
        return Ok(0);
    };
    let mock = Mock {
        state: state.offline(),
        saved_at: now_ms(),
        thumbs: core.thumbs.active(),
    };
    plan_store::save_mock(&path, &mock)?;
    Ok(mock.thumbs.len())
}

#[tauri::command]
pub async fn load_mock(core: State<'_, Core>, path: PathBuf) -> Result<(), FileError> {
    let mock = plan_store::load_mock(&path)?;
    // Vào Mock Mode rồi thì không gửi được gì nữa, kể cả lệnh dừng và lệnh tắt đèn (BR-25).
    devices::leave(&core).await;
    open_mock(&core.connection, &core.thumbs, &path, mock);
    core.remember(|s| s.mock = Some(path));
    Ok(())
}

pub fn show_mock(
    connection: &Connection,
    thumbs: &ThumbStore,
    path: &std::path::Path,
) -> Result<(), FileError> {
    open_mock(connection, thumbs, path, plan_store::load_mock(path)?);
    Ok(())
}

fn open_mock(connection: &Connection, thumbs: &ThumbStore, path: &std::path::Path, mock: Mock) {
    let name = path.file_name().unwrap_or_default();
    let info = MockInfo {
        name: name.to_string_lossy().into_owned(),
        saved_at: mock.saved_at,
    };
    connection.show_mock(info, mock.state);
    thumbs.set_mock(Some(mock.thumbs));
}

/// Ra khỏi Mock Mode và nối lại máy vMix dùng lần trước. Chưa từng nối máy nào
/// thì về màn hình kết nối.
#[tauri::command]
pub fn go_live(core: State<Core>) {
    let vmix = core.settings.lock().unwrap().get().vmix.clone();
    let endpoint = endpoint(&vmix.host, vmix.port).ok();
    core.remember(|s| {
        s.mock = None;
        s.vmix.auto_connect = endpoint.is_some();
    });
    core.thumbs.set_mock(None);
    match endpoint {
        Some(endpoint) => core.connection.connect(endpoint),
        None => core.connection.disconnect(),
    }
}
