// Bản phát hành không mở cửa sổ dòng lệnh.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod companion;
mod console;
mod devices;
mod log;
mod plan;
mod play;
mod score;
mod settings;
mod vision;
mod vmix;
mod web;

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use app_core::{
    Connection, Controls, EditPlan, Gate, LevelReader, Logs, Player, Ptz, Scoreboard, Settings,
    SettingsStore, Snapshots, StayAwake, TallyOut, ThumbReader, ThumbStore, ThumbTiming, Timing,
    Workspace,
};
use tauri::{Emitter, Manager, RunEvent};

/// Chờ trả lời của một lệnh. Quá lâu thì báo "chưa rõ kết quả", show vẫn đi tiếp.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
const AUTOSAVE_EVERY: Duration = Duration::from_secs(60);

/// Các phần của lõi mà máy chủ web dùng chung.
struct Parts<'a> {
    player: &'a Player,
    ptz: &'a Ptz,
    score: &'a Scoreboard,
    edit: &'a EditPlan,
    connection: &'a Connection,
    levels: &'a LevelReader,
    thumbs: &'a Arc<ThumbStore>,
}

struct Core {
    web: web::WebController,
    connection: Connection,
    thumbs: Arc<ThumbStore>,
    thumb_reader: ThumbReader,
    snapshots: Arc<Snapshots>,
    player: Player,
    ptz: Ptz,
    tally: TallyOut,
    controls: Controls,
    score: Scoreboard,
    levels: LevelReader,
    level_feed: Mutex<console::LevelFeed>,
    logs: Logs,
    awake: StayAwake,
    settings: Mutex<SettingsStore>,
    workspace: Mutex<Workspace>,
    /// File xuất gần nhất, để nút "Mở file" chỉ mở được đúng file đó.
    exported: Mutex<Option<PathBuf>>,
}

impl Core {
    /// Không ghi được cài đặt thì app vẫn chạy tiếp, chỉ không nhớ được lần sau.
    fn remember(&self, change: impl FnOnce(&mut Settings)) {
        if let Err(error) = self.settings.lock().unwrap().update(change) {
            eprintln!("không ghi được cài đặt: {error}");
        }
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let (folder, local) = match test_folder() {
        Some(folder) => (folder.clone(), folder),
        None => (
            app.path().config_dir()?.join("RecMedia Director"),
            app.path().local_data_dir()?.join("RecMedia Director"),
        ),
    };
    let store = SettingsStore::open(&folder);
    let Settings {
        vmix,
        mock,
        thumbs,
        allowed_vmix,
        ..
    } = store.get().clone();
    let thumb_store = Arc::<ThumbStore>::default();
    let logs = Logs::new(local.join("logs"));
    let edit = plan::editor(app.handle());
    let (connection, snapshots, thumb_reader, player, levels, devices) =
        tauri::async_runtime::block_on(async {
            let connection = Connection::spawn(Timing::default());
            connection.restore_allowed(allowed_vmix);
            let timing = ThumbTiming {
                refresh: thumbs.refresh(),
                ..Default::default()
            };
            let gate = Gate::new(connection.view());
            let snapshots = Snapshots::new(gate, local.join("snapshots"), COMMAND_TIMEOUT);
            let snapshots = Arc::new(snapshots);
            let reader = ThumbReader::spawn(
                thumb_store.clone(),
                &connection,
                thumbs.port,
                Some(snapshots.clone()),
                timing,
            );
            let logs = logs.folder().to_owned();
            let player = Player::spawn(&connection, COMMAND_TIMEOUT, Some(logs));
            let levels = LevelReader::spawn(&connection, COMMAND_TIMEOUT);
            let vision = vision::vision(test_folder().as_ref());
            let ptz = Ptz::spawn_with(&player, &connection, Some(&folder), COMMAND_TIMEOUT, vision);
            let tally = TallyOut::spawn(&connection, Some(&folder));
            // Khi kiểm thử thì không bao giờ đụng tới bàn MIDI hay tay cầm của máy.
            let real = test_folder().is_none();
            let controls = Controls::spawn(&player, &ptz, edit.clone(), Some(&folder), real);
            let score = Scoreboard::spawn(&player, &connection, Some(&folder), COMMAND_TIMEOUT);
            let devices = (ptz, tally, controls, score);
            (connection, snapshots, reader, player, levels, devices)
        });
    let (ptz, tally, controls, score) = devices;
    devices::forward(app.handle(), "ptz", ptz.changes());
    devices::forward(app.handle(), "tally", tally.changes());
    devices::forward(app.handle(), "controls", controls.changes());
    if let Some(path) = mock {
        // Không đọc được file thì đứng yên. Tự nối vMix thật lúc này sẽ gây bất ngờ.
        if let Err(error) = vmix::show_mock(&connection, &thumb_store, &path) {
            eprintln!("không mở được mock: {error:?}");
        }
    } else if vmix.auto_connect
        && let Ok(endpoint) = vmix::endpoint(&vmix.host, vmix.port)
    {
        connection.connect(endpoint);
    }

    let mut view = connection.view();
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        while view.changed().await.is_ok() {
            let current = view.borrow_and_update().clone();
            let _ = handle.emit("connection", &*current);
            // Gộp các thay đổi dồn dập. Giá trị cuối cùng luôn được gửi.
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    });
    let mut changes = thumb_store.changes();
    let store_to_show = thumb_store.clone();
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            // Lúc mới nối có cả trăm ảnh tới liền nhau.
            tokio::time::sleep(Duration::from_millis(120)).await;
            changes.mark_unchanged();
            let _ = handle.emit("thumbs", store_to_show.view());
        }
    });
    let mut changes = player.changes();
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            // Một lần bấm GO đổi vài thứ liền nhau, gộp lại thành một lần vẽ.
            tokio::time::sleep(Duration::from_millis(5)).await;
            changes.mark_unchanged();
            // Kết nối có thể xong trước khi `Core` được đăng ký.
            if let Some(core) = handle.try_state::<Core>() {
                let _ = handle.emit("playback", core.player.view());
                background::update(&handle);
            }
        }
    });
    let mut changes = player.mixer_changes();
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            let _ = handle.emit("mixer", &*changes.borrow_and_update());
        }
    });
    let hub = web::hub(
        app.handle(),
        &folder,
        &Parts {
            player: &player,
            ptz: &ptz,
            score: &score,
            edit: &edit,
            connection: &connection,
            levels: &levels,
            thumbs: &thumb_store,
        },
    );
    app.manage(Core {
        web: web::WebController::new(hub),
        player,
        ptz,
        tally,
        controls,
        score,
        levels,
        level_feed: Mutex::default(),
        awake: StayAwake::default(),
        connection,
        settings: Mutex::new(store),
        workspace: Mutex::new(Workspace::new(&folder, thumb_store.clone())),
        exported: Mutex::default(),
        thumbs: thumb_store,
        thumb_reader,
        snapshots,
        logs,
    });
    score::forward(app.handle());
    background::setup(app)?;
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        web::apply(&handle).await;
        web::follow_devices(handle).await;
    });

    let handle = app.handle().clone();
    let every = match std::env::var("RECMEDIA_DIRECTOR_AUTOSAVE_MS") {
        Ok(ms) => Duration::from_millis(ms.parse()?),
        Err(_) => AUTOSAVE_EVERY,
    };
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            let now = now_ms();
            let core = handle.state::<Core>();
            let result = core.workspace.lock().unwrap().autosave(now);
            if let Err(error) = result {
                eprintln!("không ghi được bản sao lưu: {error}");
            }
        }
    });
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Biến môi trường để kiểm thử không đụng tới dữ liệu của người dùng.
fn test_folder() -> Option<PathBuf> {
    std::env::var_os("RECMEDIA_DIRECTOR_CONFIG").map(PathBuf::from)
}

/// Mã nhận diện bản đang chạy. Hai bản cùng ghi một thư mục cấu hình sẽ đè lên nhau, nên mỗi
/// thư mục chỉ một bản. Người dùng luôn dùng một thư mục, còn mỗi bài thử có thư mục riêng.
fn instance_id(identifier: &str, folder: &std::path::Path) -> String {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    let mut hasher = DefaultHasher::new();
    folder.to_string_lossy().to_lowercase().hash(&mut hasher);
    format!("{identifier}.{:016x}", hasher.finish())
}

fn main() {
    let mut context = tauri::generate_context!();
    if let Some(folder) = test_folder() {
        let config = context.config_mut();
        config.identifier = instance_id(&config.identifier, &folder);
    }
    tauri::Builder::default()
        // Phải đứng đầu: mở app lần thứ hai thì thoát trước khi kịp làm gì.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            background::show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol("thumb", vmix::serve_thumb)
        .setup(setup)
        .on_window_event(background::on_window_event)
        .invoke_handler(tauri::generate_handler![
            settings::settings,
            settings::version,
            settings::open_manual,
            settings::set_theme,
            settings::set_vmix_keys,
            settings::set_thumbs,
            settings::set_plan_defaults,
            settings::check_vmix,
            settings::awake,
            settings::set_awake,
            web::web,
            web::set_web,
            web::set_web_pin,
            background::open_main,
            background::request_quit,
            log::log_days,
            log::log_commands,
            log::log_air,
            log::export_log,
            log::export_trial,
            log::open_log_folder,
            vmix::connection,
            vmix::connect,
            vmix::allow_vmix,
            vmix::lock_vmix,
            vmix::disconnect,
            vmix::retry,
            vmix::thumbs,
            vmix::refresh_thumbs,
            vmix::pick_mock,
            vmix::save_mock,
            vmix::load_mock,
            vmix::go_live,
            play::playback,
            play::play,
            play::pause,
            play::stop,
            play::go,
            play::set_repeat,
            play::set_schedule,
            play::run_command,
            play::rewind_videos,
            play::scan_list,
            play::stop_scan,
            play::background,
            console::mixer,
            console::set_level,
            console::set_audible,
            console::set_switch,
            console::set_output,
            console::replay,
            console::watch_levels,
            devices::ptz,
            devices::ptz_setup,
            devices::set_ptz_setup,
            devices::ptz_hold,
            devices::ptz_command,
            devices::tally,
            devices::set_tally,
            devices::test_tally,
            devices::controls,
            devices::actions,
            devices::set_controls,
            devices::learn_control,
            devices::virtual_signal,
            devices::pick_controls,
            devices::export_controls,
            devices::import_controls,
            score::sports,
            score::score,
            score::score_order,
            score::score_edit,
            score::pick_logo,
            score::set_logo,
            score::titles,
            score::title_edit,
            score::resend_titles,
            score::ticker,
            score::ticker_order,
            score::set_ticker_title,
            companion::companion_preview,
            companion::export_companion,
            play::toggle_overlay,
            play::show_overlay,
            play::select_category,
            plan::plan,
            plan::catalog,
            plan::create_plan,
            plan::open_plan,
            plan::save_plan,
            plan::read_module,
            plan::insert_module,
            plan::close_plan,
            plan::edit_plan,
            plan::undo,
            plan::redo,
            plan::recovery,
            plan::restore_recovery,
            plan::discard_recovery,
            plan::forget_recent,
            plan::pick_open,
            plan::pick_save,
            plan::export_html,
            plan::export_csv,
            plan::open_exported,
            plan::quit,
        ])
        .build(context)
        .expect("không khởi động được giao diện")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(core) = app.try_state::<Core>()
            {
                tauri::async_runtime::block_on(devices::leave(&core));
                core.score.close();
                core.player.close();
            }
        });
}
