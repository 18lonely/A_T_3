use std::{collections::BTreeMap, time::Duration};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Tín hiệu báo nguồn đang lên sóng (Program) hay chuẩn bị lên (Preview).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Tally {
    #[default]
    Off,
    Program,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayState {
    Running,
    Paused,
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InputGroup {
    Camera,
    Video,
    Slides,
    Graphics,
    Audio,
    Other,
}

impl InputGroup {
    /// Phân nhóm theo thuộc tính `type` của vMix. Loại chưa biết vào nhóm Khác.
    pub fn from_kind(kind: &str) -> Self {
        match kind.to_ascii_lowercase().as_str() {
            "capture" | "ndi" | "omt" | "srt" | "stream" | "videocall" | "desktopcapture" => {
                Self::Camera
            }
            "video" | "videolist" | "vlc" | "replay" => Self::Video,
            "image" | "photos" | "powerpoint" => Self::Slides,
            "gt" | "xaml" | "title" | "browser" | "flash" => Self::Graphics,
            "audio" | "audiofile" => Self::Audio,
            _ => Self::Other,
        }
    }
}

/// Một mục trong Video List.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListItem {
    /// Khóa của ảnh và thời lượng. Tính từ đường dẫn file, nên đổi thứ tự trong vMix
    /// không làm ảnh nhảy sang mục khác.
    pub key: String,
    /// Tên file, không kèm thư mục.
    pub name: String,
    /// Bỏ chọn trong vMix thì Video List bỏ qua mục này khi chạy.
    pub enabled: bool,
    /// `None` là chưa quét. vMix chỉ cho biết thời lượng của mục đang chọn.
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
}

impl ListItem {
    pub fn new(input: &str, path: &str, enabled: bool) -> Self {
        // FNV-1a: khóa phải giống nhau giữa các lần mở app, vì nó nằm trong file mock.
        let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        Self {
            key: format!("{input}-{hash:016x}"),
            name: name.to_owned(),
            enabled,
            duration_ms: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TitleKind {
    Text,
    Image,
    Color,
}

/// Một trường của title. Giá trị không nằm ở đây, vì đồng hồ tỷ số đổi mỗi giây.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TitleField {
    /// Đúng như vMix ghi, ví dụ `Headline.Text`. Dùng làm `SelectedName`.
    pub name: String,
    pub kind: TitleKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Input {
    /// GUID cố định. Mọi tham chiếu tới input dùng khóa này (BR-26).
    pub key: String,
    /// Số thứ tự hiện tại trong vMix, đổi khi sắp xếp lại.
    pub number: u32,
    /// Tên loại nguyên gốc của vMix, ví dụ `Capture`, `VideoList`.
    pub kind: String,
    pub group: InputGroup,
    pub title: String,
    pub state: PlayState,
    /// 0 khi nguồn không có độ dài, như camera hay ảnh.
    #[ts(type = "number")]
    pub duration_ms: u64,
    /// Vị trí phát lúc `VmixState::read_at`. Đang chạy thì phải cộng thêm thời gian từ lúc đó.
    #[serde(default)]
    #[ts(type = "number")]
    pub position_ms: u64,
    /// Hết clip thì phát lại từ đầu.
    #[serde(default)]
    pub looping: bool,
    /// `None` khi input không có tiếng.
    pub muted: Option<bool>,
    /// Vị trí fader 0–100, cùng thang với `SetVolume`. `None` khi input không có tiếng.
    #[serde(default)]
    pub volume: Option<u8>,
    pub tally: Tally,
    /// Các kênh overlay 1–8 đang dùng input này.
    pub overlays: Vec<u8>,
    /// Các mục của Video List. Rỗng với loại khác.
    #[serde(default)]
    pub items: Vec<ListItem>,
    /// Mục đang chọn của Video List, tính từ 1.
    #[serde(default)]
    pub selected: Option<u32>,
    /// Các trường của title. Rỗng với loại khác.
    #[serde(default)]
    pub fields: Vec<TitleField>,
}

/// Một bus tiếng. `bus` là `M` cho Master, hoặc `A` đến `G`, đúng như giá trị gửi cho vMix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BusState {
    pub bus: char,
    /// Vị trí fader 0–100, cùng thang với `SetBusAVolume`.
    pub volume: u8,
    pub muted: bool,
}

/// Một đầu ra của vMix và nguồn đang gửi tới đó.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OutputState {
    /// `output`, `fullscreen` hoặc `external`.
    pub kind: String,
    pub number: u8,
    /// Đúng như vMix ghi: `Output`, `Preview`, `MultiView`, `Replay`, `Mix`, `Input`.
    pub source: String,
    /// Số của Mix, tính từ 1.
    pub mix: Option<u8>,
    /// Số input khi nguồn là một input.
    pub input: Option<u32>,
    pub ndi: bool,
    pub omt: bool,
    pub srt: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum ReplayChannel {
    #[default]
    A,
    B,
    #[serde(rename = "AB")]
    Both,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReplayState {
    pub recording: bool,
    /// Đang xem hình trực tiếp, không phải đoạn đã ghi.
    pub live: bool,
    pub channel: ReplayChannel,
    /// Danh sách sự kiện đang mở ở từng kênh, tính từ 1.
    pub events_a: u8,
    pub events_b: u8,
    pub camera_a: u8,
    pub camera_b: u8,
    /// Tốc độ phát chậm, 0–100%.
    pub speed_a: u8,
    pub speed_b: u8,
    /// Quad View. vMix chỉ báo qua cổng 8099, nên có thể chưa biết.
    pub quad: Option<bool>,
}

/// Những gì đổi liên tục nên không nằm trong [`VmixState`]: đồng hồ mức và mã giờ của Replay.
/// Mức là hai kênh trái, phải, 0–1000, cùng thang với vị trí fader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Levels {
    #[ts(type = "Record<string, [number, number]>")]
    pub buses: BTreeMap<char, [u16; 2]>,
    /// Theo khóa input. Input đang im thì không có mặt.
    #[ts(type = "Record<string, [number, number]>")]
    pub inputs: BTreeMap<String, [u16; 2]>,
    pub time_a: String,
    pub time_b: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VmixState {
    pub version: String,
    pub edition: String,
    /// Đây là vMix giả lập của dự án (`tools/vmix-sim`), không phải vMix thật.
    #[serde(default)]
    pub simulated: bool,
    pub preview: Option<u32>,
    pub program: Option<u32>,
    pub recording: bool,
    pub streaming: bool,
    pub fade_to_black: bool,
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub multi_corder: bool,
    #[serde(default)]
    pub fullscreen: bool,
    /// Từng luồng đang phát trực tiếp hay không. Rỗng khi vMix không cho biết từng luồng.
    #[serde(default)]
    pub streams: Vec<bool>,
    /// Master và các bus vMix đang dùng. Bus chưa gán thiết bị thì vMix không liệt kê.
    #[serde(default)]
    pub buses: Vec<BusState>,
    #[serde(default)]
    pub outputs: Vec<OutputState>,
    /// `None` khi show không có input Replay.
    #[serde(default)]
    pub replay: Option<ReplayState>,
    /// Lúc đọc các vị trí phát, mili giây Unix. 0 khi không có clip nào đang chạy.
    #[serde(default)]
    #[ts(type = "number")]
    pub read_at: u64,
    pub inputs: Vec<Input>,
}

impl Input {
    /// Có độ dài và đang chạy, nên vị trí phát đổi theo thời gian.
    fn rolling(&self) -> bool {
        self.state == PlayState::Running && self.duration_ms > 0
    }

    /// Video đặt về đầu được (FR-33). Camera, âm thanh và Replay không có điểm đầu.
    pub fn is_clip(&self) -> bool {
        self.group == InputGroup::Video && self.duration_ms > 0
    }

    /// Đang có trên hình, ở Program hoặc ở một kênh overlay.
    pub fn on_air(&self) -> bool {
        self.tally == Tally::Program || !self.overlays.is_empty()
    }

    /// Mục thứ `number` của Video List, tính từ 1.
    pub fn item(&self, number: u32) -> Option<&ListItem> {
        self.items
            .get(usize::try_from(number).ok()?.checked_sub(1)?)
    }
}

impl VmixState {
    /// Ghi lúc vừa đọc xong. Không có clip nào chạy thì để 0, để trạng thái đứng yên
    /// không bị coi là có thay đổi.
    pub fn stamp(&mut self, now: u64) {
        let rolling = self.inputs.iter().any(Input::rolling);
        self.read_at = if rolling { now } else { 0 };
    }

    /// Bao lâu nữa thì một Video List đang chạy hết mục hiện tại, tính từ lúc đọc. vMix không
    /// báo khi danh sách tự sang mục kế, nên phải đọc lại đúng lúc đó.
    pub fn next_item_in(&self) -> Option<Duration> {
        let lists = self.inputs.iter().filter(|i| i.items.len() > 1);
        let left = lists
            .filter(|i| i.rolling())
            .map(|i| i.duration_ms.saturating_sub(i.position_ms));
        left.min().map(Duration::from_millis)
    }

    /// Đưa vị trí của các clip đang chạy tới `now`, để đổi trạng thái chạy hay dừng
    /// không làm sai thời gian còn lại.
    pub fn advance(&mut self, now: u64) {
        let passed = match self.read_at {
            0 => 0,
            read_at => now.saturating_sub(read_at),
        };
        for input in self.inputs.iter_mut().filter(|i| i.rolling()) {
            let at = input.position_ms + passed;
            input.position_ms = match input.looping {
                true => at % input.duration_ms,
                false => at.min(input.duration_ms),
            };
        }
    }

    /// Suy ra tally từ Program, Preview và overlay. Dùng khi chưa có tally đẩy qua TCP.
    pub(crate) fn derive_tally(&mut self) {
        for input in &mut self.inputs {
            let number = Some(input.number);
            input.tally = if self.program == number || !input.overlays.is_empty() {
                Tally::Program
            } else if self.preview == number {
                Tally::Preview
            } else {
                Tally::Off
            };
        }
    }

    /// Bỏ những gì chỉ đúng lúc đang nối: tally, overlay, ghi hình. Dùng khi soạn ngoại tuyến,
    /// để màn hình không báo nhầm là có hình đang lên sóng.
    pub fn offline(mut self) -> Self {
        self.simulated = false;
        self.preview = None;
        self.program = None;
        self.recording = false;
        self.streaming = false;
        self.fade_to_black = false;
        self.external = false;
        self.multi_corder = false;
        self.fullscreen = false;
        self.streams.clear();
        self.outputs.clear();
        if let Some(replay) = &mut self.replay {
            *replay = ReplayState::default();
        }
        self.read_at = 0;
        for input in &mut self.inputs {
            input.state = PlayState::Paused;
            input.position_ms = 0;
            input.tally = Tally::Off;
            input.overlays.clear();
        }
        self
    }

    /// Áp chuỗi `0121…` của vMix. Trả `false` nếu số input không khớp,
    /// tức là vMix vừa thêm hoặc bớt input và cần đọc lại trạng thái.
    pub fn apply_tally(&mut self, tally: &str) -> bool {
        if tally.len() != self.inputs.len() {
            return false;
        }
        for (input, code) in self.inputs.iter_mut().zip(tally.bytes()) {
            input.tally = match code {
                b'1' => Tally::Program,
                b'2' => Tally::Preview,
                _ => Tally::Off,
            };
        }
        true
    }

    /// Áp một thay đổi `ACTS`. Tên chưa dùng tới thì bỏ qua,
    /// lần đọc XML định kỳ sẽ bù phần còn lại.
    ///
    /// Trả `true` khi sự kiện cho biết có gì đó đổi mà không nói đủ: mức âm lượng (tài liệu
    /// không nêu thang của số trong `ACTS`), luồng nào vừa phát, và mọi thứ của Replay.
    /// Khi đó phải đọc lại XML.
    pub fn apply_act(&mut self, name: &str, input: Option<u32>, value: f32) -> bool {
        let on = value > 0.5;
        if name.ends_with("Volume") || name == "Streaming" || name.starts_with("Replay") {
            match name {
                "Streaming" => self.streaming = on,
                "ReplayQuadMode" => {
                    if let Some(replay) = &mut self.replay {
                        replay.quad = Some(on);
                    }
                    return false;
                }
                _ => {}
            }
            return true;
        }
        match (name, input) {
            ("External", _) => self.external = on,
            ("MultiCorder", _) => self.multi_corder = on,
            ("Fullscreen", _) => self.fullscreen = on,
            ("MasterAudio", _) => self.set_bus_muted('M', !on),
            ("Recording", _) => self.recording = on,
            ("FadeToBlack", _) => self.fade_to_black = on,
            ("Input", Some(n)) if on => self.program = Some(n),
            ("InputPreview", Some(n)) if on => self.preview = Some(n),
            ("InputPlaying", Some(n)) => {
                if let Some(input) = self.input_mut(n) {
                    input.state = if on {
                        PlayState::Running
                    } else {
                        PlayState::Paused
                    };
                }
            }
            ("InputAudio", Some(n)) => {
                if let Some(input) = self.input_mut(n) {
                    input.muted = Some(!on);
                }
            }
            (name, Some(n)) => {
                let channel = name.strip_prefix("Overlay").and_then(|c| c.parse().ok());
                if let Some(channel @ 1..=8) = channel {
                    self.set_overlay(channel, n, on);
                }
            }
            (name, None) => {
                let bus = name
                    .strip_prefix("Bus")
                    .and_then(|n| n.strip_suffix("Audio"));
                if let Some(bus) = bus.and_then(|b| b.parse().ok()) {
                    self.set_bus_muted(bus, !on);
                }
            }
        }
        false
    }

    fn set_bus_muted(&mut self, bus: char, muted: bool) {
        if let Some(state) = self.buses.iter_mut().find(|b| b.bus == bus) {
            state.muted = muted;
        }
    }

    fn set_overlay(&mut self, channel: u8, number: u32, on: bool) {
        for input in &mut self.inputs {
            if on || input.number == number {
                input.overlays.retain(|c| *c != channel);
            }
            if on && input.number == number {
                input.overlays.push(channel);
                input.overlays.sort_unstable();
            }
        }
    }

    fn input_mut(&mut self, number: u32) -> Option<&mut Input> {
        self.inputs.iter_mut().find(|i| i.number == number)
    }
}
