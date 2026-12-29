//! Các lệnh về bảng tỷ số và ticker.

use std::path::PathBuf;

use app_core::{
    Problem, SPORTS, ScoreEdit, ScoreOrder, ScoreRefused, ScoreSide, ScoreView, Source, SportSpec,
    TickerOrder, TickerProblem, TickerTitle, TickerView, TitleEdit, TitlesView,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::Core;

/// Chuyển mọi thay đổi cho cửa sổ chính. `titles` còn đổi theo danh sách input của vMix.
pub fn forward(app: &AppHandle) {
    let core = app.state::<Core>();
    let mut score = core.score.changes();
    let mut ticker = core.score.ticker_changes();
    let mut connection = core.connection.view();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        loop {
            tokio::select! {
                changed = score.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let _ = handle.emit("score", handle.state::<Core>().score.view());
                }
                changed = connection.changed() => if changed.is_err() {
                    return;
                },
            }
            let titles = handle.state::<Core>().score.titles();
            if last.as_ref() != Some(&titles) {
                let _ = handle.emit("titles", &titles);
                last = Some(titles);
            }
        }
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        while ticker.changed().await.is_ok() {
            let _ = handle.emit("ticker", handle.state::<Core>().score.ticker());
        }
    });
}

#[tauri::command]
pub fn sports() -> &'static [SportSpec] {
    &SPORTS
}

#[tauri::command]
pub fn score(core: State<Core>) -> ScoreView {
    core.score.view()
}

#[tauri::command]
pub fn score_order(core: State<Core>, order: ScoreOrder) -> Result<(), ScoreRefused> {
    core.score.order(Source::App, order)
}

#[tauri::command]
pub fn score_edit(core: State<Core>, edit: ScoreEdit) {
    core.score.edit(Source::App, edit);
}

#[tauri::command(async)]
pub fn pick_logo(app: AppHandle) -> Option<PathBuf> {
    let dialog = app.dialog().file();
    let dialog = dialog.add_filter("Ảnh (*.png, *.jpg)", &["png", "jpg", "jpeg"]);
    dialog.blocking_pick_file()?.into_path().ok()
}

/// Chép ảnh người dùng vừa chọn vào thư mục của app. Trả `false` nếu không dùng được.
#[tauri::command(async)]
pub fn set_logo(core: State<Core>, side: ScoreSide, path: PathBuf) -> bool {
    std::fs::read(path).is_ok_and(|picture| core.score.set_logo(side, &picture))
}

#[tauri::command]
pub fn titles(core: State<Core>) -> TitlesView {
    core.score.titles()
}

#[tauri::command]
pub fn title_edit(core: State<Core>, edit: TitleEdit) -> Result<(), Problem> {
    core.score.edit_titles(Source::App, edit)
}

#[tauri::command]
pub fn resend_titles(core: State<Core>) {
    core.score.resend();
}

#[tauri::command]
pub fn ticker(core: State<Core>) -> TickerView {
    core.score.ticker()
}

#[tauri::command]
pub fn ticker_order(core: State<Core>, order: TickerOrder) -> Result<(), TickerProblem> {
    core.score.order_ticker(Source::App, order)
}

#[tauri::command]
pub fn set_ticker_title(core: State<Core>, title: Option<TickerTitle>) {
    core.score.set_ticker_title(Source::App, title);
}
