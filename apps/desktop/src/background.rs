//! Chạy tiếp khi cửa sổ chính đóng (FR-30).
//!
//! Đóng cửa sổ lúc đang phát hoặc đang chờ hẹn giờ thì cửa sổ chỉ ẩn đi, engine ở lõi vẫn chạy.
//! Windows 11 thường giấu biểu tượng khay mới vào ngăn tràn, nên chỉ có khay thì người dùng dễ
//! quên app còn chạy. Vì vậy trong lúc cửa sổ chính ẩn luôn có thêm một ô trạng thái nhỏ nằm
//! trên cùng, và nó chỉ mất đi khi cửa sổ chính mở lại.

use std::sync::Mutex;

use app_core::{BackgroundView, State as Playing, Theme};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, Window,
    WindowEvent,
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    window::Color,
};

use crate::{Core, console, devices, plan};

const MAIN: &str = "main";
const MINI: &str = "mini";
const MINI_SIZE: (f64, f64) = (380.0, 92.0);
/// Khoảng cách từ ô trạng thái tới mép màn hình.
const MARGIN: f64 = 16.0;

struct Tray {
    icon: TrayIcon,
    status: MenuItem<tauri::Wry>,
    /// Những gì khay đang hiện, để chỉ gọi Windows khi có thay đổi.
    shown: Mutex<(String, Option<[u8; 3]>)>,
    /// Cửa sổ chính đang ẩn.
    hidden: Mutex<bool>,
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let text = app.state::<Core>().player.background().text();
    let item =
        |id: &str, text: String, enabled| MenuItem::with_id(app, id, text, enabled, None::<&str>);
    let status = item("status", one_line(&text), false)?;
    let menu = Menu::with_items(
        app,
        &[
            &status,
            &PredefinedMenuItem::separator(app)?,
            &item("open", export::t("background-open"), true)?,
            &item("quit", export::t("background-quit"), true)?,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id(MAIN)
        .tooltip(tooltip(&text))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "quit" => request_quit(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    app.manage(Tray {
        icon: builder.build(app)?,
        status,
        shown: Mutex::new((text, None)),
        hidden: Mutex::new(false),
    });
    Ok(())
}

fn tooltip(text: &str) -> String {
    format!("{}\n{text}", export::t("app-name"))
}

fn one_line(text: &str) -> String {
    text.replace('\n', " · ")
}

/// Gọi mỗi khi trạng thái phát đổi.
pub fn update(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let view = app.state::<Core>().player.background();
    if *tray.hidden.lock().unwrap() {
        let _ = app.emit_to(MINI, "background", &view);
        if let Some(mini) = app.get_webview_window(MINI) {
            let _ = mini.set_title(&mini_title(&view));
        }
    }
    let next = (view.text(), badge(view.playback.state));
    let mut shown = tray.shown.lock().unwrap();
    if *shown == next {
        return;
    }
    if shown.1 != next.1
        && let Some(icon) = app.default_window_icon()
    {
        let icon = match next.1 {
            Some(color) => with_badge(icon, color),
            None => icon.clone().to_owned(),
        };
        let _ = tray.icon.set_icon(Some(icon));
    }
    let _ = tray.icon.set_tooltip(Some(tooltip(&next.0)));
    let _ = tray.status.set_text(one_line(&next.0));
    *shown = next;
}

/// Màu chấm trên biểu tượng khay. Đỏ chỉ dành cho lúc chương trình đứng lại chờ GO.
fn badge(state: Playing) -> Option<[u8; 3]> {
    match state {
        Playing::Idle => None,
        Playing::Holding => Some([0xef, 0x44, 0x44]),
        Playing::Paused => Some([0xf5, 0x9e, 0x0b]),
        Playing::Running | Playing::Looping => Some([0x17, 0x18, 0x1b]),
    }
}

/// Vẽ chấm tròn viền trắng ở góc dưới bên phải. Viền phải trắng và dày, vì dấu RecMedia cũng màu đỏ.
fn with_badge(icon: &Image, color: [u8; 3]) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    let radius = width.min(height) as f32 * 0.32;
    let (cx, cy) = (width as f32 - radius, height as f32 - radius);
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index as u32 % width, index as u32 / width);
        let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
        if distance < radius {
            let edge = distance > radius * 0.7;
            let [r, g, b] = if edge { [0xff, 0xff, 0xff] } else { color };
            *pixel = [r, g, b, 255];
        }
    }
    Image::new_owned(rgba, width, height)
}

fn mini_title(view: &BackgroundView) -> String {
    format!("{} · {}", view.title(), export::t("app-name"))
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let (WindowEvent::Focused(false), MAIN) = (event, window.label())
        && let Some(core) = window.try_state::<Core>()
    {
        devices::unfocused(&core);
    }
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    if window.label() == MINI {
        // Ô trạng thái không được đóng riêng, nếu không chương trình chạy mà không ai thấy.
        api.prevent_close();
        show_main(app);
        return;
    }
    let core = window.state::<Core>();
    if core.player.background().busy() {
        api.prevent_close();
        hide_main(app);
    } else if !plan::close_quietly(&core) {
        api.prevent_close();
        let _ = window.emit("close-requested", ());
    }
}

fn hide_main(app: &AppHandle) {
    let (Some(main), Some(tray)) = (app.get_webview_window(MAIN), app.try_state::<Tray>()) else {
        return;
    };
    if std::mem::replace(&mut *tray.hidden.lock().unwrap(), true) {
        return;
    }
    let corner = main.current_monitor().ok().flatten().map(|monitor| {
        let (area, scale) = (monitor.work_area(), monitor.scale_factor());
        let from = |start: i32, length: u32, own: f64| {
            start + length as i32 - ((own + MARGIN) * scale).round() as i32
        };
        PhysicalPosition::new(
            from(area.position.x, area.size.width, MINI_SIZE.0),
            from(area.position.y, area.size.height, MINI_SIZE.1),
        )
    });
    devices::unfocused(&app.state::<Core>());
    let _ = main.hide();
    console::main_hidden(app, true);
    let app = app.clone();
    // Tạo cửa sổ ngay trong lúc xử lý sự kiện cửa sổ sẽ treo WebView2.
    tauri::async_runtime::spawn(async move {
        if let Err(error) = open_mini(&app, corner) {
            eprintln!("không mở được ô trạng thái: {error}");
            show_main(&app);
        } else if !*app.state::<Tray>().hidden.lock().unwrap() {
            // Cửa sổ chính đã mở lại trong lúc đang tạo.
            close_mini(&app);
        }
    });
}

fn open_mini(app: &AppHandle, corner: Option<PhysicalPosition<i32>>) -> tauri::Result<()> {
    let core = app.state::<Core>();
    let theme = core.settings.lock().unwrap().get().theme;
    let background = match theme {
        Theme::Dark => Color(0x17, 0x18, 0x1b, 255),
        Theme::Light => Color(0xf7, 0xf7, 0xf8, 255),
    };
    let title = mini_title(&core.player.background());
    let mini = WebviewWindowBuilder::new(app, MINI, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(MINI_SIZE.0, MINI_SIZE.1)
        .background_color(background)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .build()?;
    if let Some(corner) = corner {
        mini.set_position(corner)?;
    }
    mini.show()
}

fn close_mini(app: &AppHandle) {
    if let Some(mini) = app.get_webview_window(MINI) {
        let _ = mini.destroy();
    }
}

/// Mở lại cửa sổ chính và đưa lên trên cùng.
pub fn show_main(app: &AppHandle) {
    if let Some(tray) = app.try_state::<Tray>() {
        *tray.hidden.lock().unwrap() = false;
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
    console::main_hidden(app, false);
    close_mini(app);
}

#[tauri::command]
pub fn open_main(app: AppHandle) {
    show_main(&app);
}

/// Thoát hẳn. Còn việc dở thì mở cửa sổ chính lên để hỏi (BR-34, BR-35).
#[tauri::command]
pub fn request_quit(app: AppHandle) {
    if plan::close_quietly(&app.state::<Core>()) {
        app.exit(0);
        return;
    }
    show_main(&app);
    let _ = app.emit_to(MAIN, "close-requested", ());
}
