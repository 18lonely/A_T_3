use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use domain::{Bus, ShowInfo, VolumeFade};
use plan_store::write_atomic;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::RealVmix;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct VmixSettings {
    pub host: String,
    pub port: u16,
    /// Tự nối khi mở app. Bật khi người dùng nối, tắt khi người dùng ngắt.
    pub auto_connect: bool,
}

impl Default for VmixSettings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 8088,
            auto_connect: false,
        }
    }
}

/// Máy chủ ảnh thu nhỏ luôn ở cùng máy với vMix, nên chỉ cần cổng.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ThumbSettings {
    pub port: u16,
    /// Chu kỳ đọc lại hoặc chụp lại toàn bộ ảnh, tính bằng giây.
    pub refresh_seconds: u32,
}

impl Default for ThumbSettings {
    fn default() -> Self {
        Self {
            port: 8098,
            refresh_seconds: 60,
        }
    }
}

impl ThumbSettings {
    /// File cài đặt sửa tay có thể ghi số quá nhỏ, làm vMix phải chụp ảnh liên tục.
    pub fn refresh(&self) -> Duration {
        Duration::from_secs(u64::from(self.refresh_seconds.clamp(15, 3600)))
    }
}

/// Trang điều khiển cho máy tính bảng. PIN nằm riêng ở `web-access.json`, dạng băm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct WebSettings {
    pub enabled: bool,
    /// Cho máy khác trong mạng LAN vào. Tắt thì chỉ mở được trên chính máy này.
    pub lan: bool,
    pub port: u16,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            lan: false,
            port: 8570,
        }
    }
}

/// Cách phát ghi sẵn vào kế hoạch mới. Kế hoạch đang mở giữ giá trị riêng của nó.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct PlanDefaults {
    pub drag_effect: String,
    pub still_seconds: u32,
    pub buses: Vec<Bus>,
    pub rewind: bool,
    pub fade: VolumeFade,
}

impl Default for PlanDefaults {
    fn default() -> Self {
        let info = ShowInfo::default();
        Self {
            drag_effect: info.drag_effect,
            still_seconds: info.still_seconds,
            buses: info.buses,
            rewind: info.rewind,
            fade: info.fade,
        }
    }
}

impl PlanDefaults {
    /// Thông tin ban đầu của kế hoạch mới. `date` dạng `YYYY-MM-DD`.
    pub fn info(self, date: String) -> ShowInfo {
        ShowInfo {
            date,
            drag_effect: self.drag_effect,
            still_seconds: self.still_seconds,
            buses: self.buses,
            rewind: self.rewind,
            fade: self.fade,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    pub version: u32,
    pub theme: Theme,
    /// Phím tắt điều khiển vMix (FR-57). Phím phát và phím tệp luôn hoạt động.
    pub vmix_keys: bool,
    pub vmix: VmixSettings,
    /// Kế hoạch mở gần đây, mới nhất đứng đầu.
    pub recent: Vec<PathBuf>,
    /// File mock đang dùng. Còn giá trị này thì mở app lên vẫn ở Mock Mode, không nối vMix.
    pub mock: Option<PathBuf>,
    // TOML cần các bảng đứng sau giá trị đơn.
    /// Các vMix thật đã được cho phép nhận lệnh. File hỏng thì danh sách trống, tức là khóa hết.
    pub allowed_vmix: Vec<RealVmix>,
    pub thumbs: ThumbSettings,
    pub web: WebSettings,
    pub new_plan: PlanDefaults,
}

const MAX_RECENT: usize = 10;

impl Settings {
    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            theme: Theme::default(),
            vmix_keys: true,
            vmix: VmixSettings::default(),
            recent: Vec::new(),
            mock: None,
            allowed_vmix: Vec::new(),
            thumbs: ThumbSettings::default(),
            web: WebSettings::default(),
            new_plan: PlanDefaults::default(),
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: Settings,
}

impl SettingsStore {
    /// File hỏng được đổi tên thành `settings.toml.bad` để không mất dữ liệu,
    /// rồi app chạy với cài đặt mặc định.
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("settings.toml");
        let current = match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|_| {
                let _ = fs::rename(&path, path.with_extension("toml.bad"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        Self { path, current }
    }

    pub fn get(&self) -> &Settings {
        &self.current
    }

    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut next = self.current.clone();
        change(&mut next);
        if next != self.current {
            write_atomic(
                &self.path,
                toml::to_string(&next).map_err(io::Error::other)?.as_bytes(),
            )?;
            self.current = next;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("chưa có");
        let mut store = SettingsStore::open(&folder);
        assert_eq!(store.get(), &Settings::default());
        store
            .update(|s| {
                s.theme = Theme::Light;
                s.vmix.host = "192.168.1.5".into();
                s.allowed_vmix.push(RealVmix {
                    host: "192.168.1.5".into(),
                    port: 8088,
                    version: 30,
                });
                s.new_plan.buses = vec![Bus::A, Bus::C];
                s.new_plan.fade.on = true;
                for name in ["a", "b", "a"] {
                    s.add_recent(Path::new(name));
                }
            })
            .unwrap();
        assert_eq!(SettingsStore::open(&folder).get(), store.get());
        assert_eq!(store.get().recent, [Path::new("a"), Path::new("b")]);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.toml"), "theme = \"light\"\n").unwrap();
        let store = SettingsStore::open(dir.path());
        assert_eq!(store.get().theme, Theme::Light);
        assert_eq!(store.get().vmix.port, 8088);
        // Cổng ảnh đã đổi từ trước vẫn giữ, trường mới lấy giá trị mặc định.
        fs::write(dir.path().join("settings.toml"), "[thumbs]\nport = 9000\n").unwrap();
        let mut thumbs = SettingsStore::open(dir.path()).get().thumbs.clone();
        assert_eq!((thumbs.port, thumbs.refresh_seconds), (9000, 60));
        thumbs.refresh_seconds = 0;
        assert_eq!(thumbs.refresh(), Duration::from_secs(15));
    }

    #[test]
    fn keeps_a_copy_of_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.toml"), "theme = ???").unwrap();
        assert_eq!(SettingsStore::open(dir.path()).get(), &Settings::default());
        let kept = fs::read_to_string(dir.path().join("settings.toml.bad")).unwrap();
        assert_eq!(kept, "theme = ???");
    }
}
