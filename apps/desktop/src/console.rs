//! Các lệnh về bàn điều khiển: mixer, đầu ra và replay.

use app_core::{
    LevelReader, MixerView, OutputId, OutputSource, Problem, ReplayCommand, Strip, Switch,
};
use tauri::{AppHandle, Emitter, Manager, State, async_runtime::JoinHandle};

use crate::Core;

/// Việc gửi đồng hồ mức cho cửa sổ chính. Chỉ chạy khi có bảng cần tới và cửa sổ đang hiện.
#[derive(Default)]
pub struct LevelFeed {
    wanted: bool,
    hidden: bool,
    task: Option<JoinHandle<()>>,
}

impl LevelFeed {
    fn update(&mut self, app: &AppHandle, reader: &LevelReader) {
        if !self.wanted || self.hidden {
            if let Some(task) = self.task.take() {
                task.abort();
            }
        } else if self.task.is_none() {
            let app = app.clone();
            let mut watch = reader.watch();
            self.task = Some(tauri::async_runtime::spawn(async move {
                while watch.latest.changed().await.is_ok() {
                    let levels = watch.latest.borrow_and_update().clone();
                    let _ = app.emit_to("main", "levels", &*levels);
                }
            }));
        }
    }
}

/// Cửa sổ chính vừa ẩn hoặc hiện.
pub fn main_hidden(app: &AppHandle, hidden: bool) {
    let core = app.state::<Core>();
    let mut feed = core.level_feed.lock().unwrap();
    feed.hidden = hidden;
    feed.update(app, &core.levels);
}

#[tauri::command]
pub fn watch_levels(app: AppHandle, core: State<Core>, on: bool) {
    let mut feed = core.level_feed.lock().unwrap();
    feed.wanted = on;
    feed.update(&app, &core.levels);
}

#[tauri::command]
pub fn mixer(core: State<Core>) -> MixerView {
    core.player.mixer()
}

// Chạy bất đồng bộ, vì mỗi fader cần một tác vụ trong runtime Tokio.
#[tauri::command]
pub async fn set_level(core: State<'_, Core>, strip: Strip, level: u8) -> Result<(), Problem> {
    core.player.set_level(&strip, level)
}

#[tauri::command]
pub async fn set_switch(core: State<'_, Core>, to: Switch, on: bool) -> Result<(), Problem> {
    core.player.set_switch(to, on).await
}

#[tauri::command]
pub async fn replay(core: State<'_, Core>, command: ReplayCommand) -> Result<(), Problem> {
    core.player.replay(command).await
}

#[tauri::command]
pub async fn set_output(
    core: State<'_, Core>,
    output: OutputId,
    source: OutputSource,
) -> Result<(), Problem> {
    core.player.set_output(output, source).await
}

#[tauri::command]
pub async fn set_audible(core: State<'_, Core>, strip: Strip, on: bool) -> Result<(), Problem> {
    core.player.set_audible(&strip, on)
}
