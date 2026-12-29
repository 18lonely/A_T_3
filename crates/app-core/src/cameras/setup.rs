//! Camera người dùng đã khai báo, lưu trong `ptz.json`.

use domain::{InputRef, new_id};
use ptz::PRESETS;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const MAX_NAME: usize = 50;
const MAX_URL: usize = 500;

/// Kiểu truyền VISCA (FR-50).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ViscaWire {
    /// Có khung và số thứ tự gói, UDP 52381.
    #[default]
    Sony,
    /// Gói trần, UDP 1259.
    Udp,
    /// Gói trần, TCP 5678.
    Tcp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum CameraLink {
    /// vMix điều khiển camera, app chỉ gọi hàm của vMix.
    Vmix { input: Option<InputRef> },
    Visca {
        wire: ViscaWire,
        /// Địa chỉ IP.
        host: String,
        port: u16,
        /// Địa chỉ VISCA 1–7. VISCA over IP của Sony luôn là 1.
        address: u8,
        /// Preset 1 trên bảng là số mấy trong camera: Sony tính từ 0, nhiều hãng khác từ 1.
        first_preset: u8,
    },
}

/// Đèn tally trên camera (FR-53).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CameraLight {
    Off,
    /// Bật tay.
    On,
    /// Theo input vMix.
    #[default]
    Follow,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct CameraPreset {
    /// 1–8.
    pub number: u8,
    pub name: String,
    /// Input ảo giữ vị trí này. Chỉ dùng với camera qua vMix.
    pub input: Option<InputRef>,
}

/// Tự bám làm gì khi camera đang lên sóng (FR-52).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackOnAir {
    /// Quay chậm, đổi tốc độ từ từ, không tự về Home.
    #[default]
    Gentle,
    Still,
    Normal,
}

/// Mất khuôn mặt thì làm gì (FR-52).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackLost {
    #[default]
    Home,
    /// Về preset ở [`TrackSetup::lost_preset`].
    Preset,
    Stay,
}

/// Tự động bám khuôn mặt (F-24). Bật hay tắt không lưu lại: mở app thì luôn tắt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct TrackSetup {
    /// Địa chỉ hình của camera: `http://…` trả về ảnh JPEG, `rtsp://…` hoặc `srt://…`. Có thể chứa
    /// mật khẩu, nên không đưa vào nhật ký hay ra ngoài màn hình khai báo.
    pub picture: String,
    pub on_air: TrackOnAir,
    pub lost: TrackLost,
    /// 1–8.
    pub lost_preset: u8,
}

impl Default for TrackSetup {
    fn default() -> Self {
        Self {
            picture: String::new(),
            on_air: TrackOnAir::default(),
            lost: TrackLost::default(),
            lost_preset: 1,
        }
    }
}

/// Đổi một vài mục, các mục khác giữ nguyên giá trị đang có. Nhờ vậy hai máy cùng chỉnh không trả
/// lại cài đặt của nhau.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct TrackEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_air: Option<TrackOnAir>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost: Option<TrackLost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost_preset: Option<u8>,
}

impl TrackSetup {
    pub(super) fn edit(&mut self, edit: TrackEdit) {
        self.on_air = edit.on_air.unwrap_or(self.on_air);
        self.lost = edit.lost.unwrap_or(self.lost);
        let preset = edit.lost_preset.unwrap_or(self.lost_preset);
        self.lost_preset = preset.clamp(1, PRESETS);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PtzCamera {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub link: CameraLink,
    /// Tốc độ cao nhất khi quay, zoom và lấy nét, 1–100.
    #[serde(default = "half")]
    pub speed: u8,
    #[serde(default)]
    pub presets: Vec<CameraPreset>,
    #[serde(default)]
    pub light: CameraLight,
    /// Input vMix của camera này, để đèn biết lúc nào sáng.
    #[serde(default)]
    pub tally_input: Option<InputRef>,
    /// Camera có đèn xanh lá cho Preview.
    #[serde(default)]
    pub green: bool,
    #[serde(default)]
    pub track: TrackSetup,
}

fn half() -> u8 {
    50
}

impl PtzCamera {
    pub fn preset(&self, number: u8) -> Option<&CameraPreset> {
        self.presets.iter().find(|p| p.number == number)
    }

    pub(super) fn set_preset(&mut self, number: u8, change: impl FnOnce(&mut CameraPreset)) {
        if self.preset(number).is_none() {
            self.presets.push(CameraPreset {
                number,
                ..Default::default()
            });
            self.presets.sort_by_key(|p| p.number);
        }
        if let Some(preset) = self.presets.iter_mut().find(|p| p.number == number) {
            change(preset);
        }
    }

    /// Đường truyền còn thiếu thông tin nên chưa điều khiển được.
    pub(super) fn incomplete(&self) -> bool {
        match &self.link {
            CameraLink::Vmix { input } => input.is_none(),
            CameraLink::Visca { host, port, .. } => host.is_empty() || *port == 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct PtzSetup {
    pub cameras: Vec<PtzCamera>,
}

fn short(text: &str) -> String {
    text.trim().chars().take(MAX_NAME).collect()
}

impl PtzSetup {
    /// Sửa những gì ngoài khoảng, đặt mã cho camera mới.
    pub(super) fn tidy(mut self) -> Self {
        let mut seen: Vec<String> = Vec::new();
        for (index, camera) in self.cameras.iter_mut().enumerate() {
            if camera.id.is_empty() || seen.contains(&camera.id) {
                camera.id = new_id();
            }
            seen.push(camera.id.clone());
            camera.name = short(&camera.name);
            if camera.name.is_empty() {
                camera.name = format!("Camera {}", index + 1);
            }
            camera.speed = camera.speed.clamp(1, 100);
            camera.track.picture = camera.track.picture.trim().chars().take(MAX_URL).collect();
            camera.track.edit(TrackEdit::default());
            let mut numbers = Vec::new();
            camera.presets.retain(|preset| {
                let new =
                    (1..=PRESETS).contains(&preset.number) && !numbers.contains(&preset.number);
                numbers.push(preset.number);
                new
            });
            for preset in &mut camera.presets {
                preset.name = short(&preset.name);
            }
            if let CameraLink::Visca {
                wire,
                host,
                address,
                first_preset,
                ..
            } = &mut camera.link
            {
                *host = host.trim().to_owned();
                *address = match wire {
                    ViscaWire::Sony => 1,
                    _ => (*address).clamp(1, 7),
                };
                *first_preset = (*first_preset).min(1);
            }
        }
        self
    }
}
