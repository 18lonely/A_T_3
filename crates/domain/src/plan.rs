use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::{
    CueOverlay, MixerSetup, ReplaySetup, ShowOverlays,
    catalog::{self, FunctionGroup},
};

/// Mã cố định của cue và lệnh. Thời điểm tạo cộng số đếm, đủ để không trùng giữa các máy.
pub fn new_id() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    format!("{nanos:x}-{:x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Plan {
    pub name: String,
    #[serde(default)]
    pub info: ShowInfo,
    #[serde(default)]
    pub overlays: ShowOverlays,
    /// Nhãn riêng cho danh mục vMix, theo mã như `Red` hay `Custom1`.
    #[serde(default)]
    pub category_labels: BTreeMap<String, String>,
    #[serde(default)]
    pub mixer: MixerSetup,
    #[serde(default)]
    pub replay: ReplaySetup,
    #[serde(default)]
    pub cues: Vec<Arc<Cue>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ShowInfo {
    pub show: String,
    pub production_no: String,
    pub version: String,
    /// `YYYY-MM-DD`, hoặc rỗng.
    pub date: String,
    /// Giờ bắt đầu, tính bằng giây từ 00:00.
    pub start: u32,
    /// Giờ kết thúc dự kiến.
    pub end: Option<u32>,
    /// Tên cột tùy chỉnh, mặc định là tên cue.
    pub name_column: String,
    pub custom_fields: Vec<LabelledValue>,
    pub schedule: Vec<String>,
    pub contacts: Vec<Contact>,
    pub logo_svg: Option<String>,
    /// Kiểu chuyển cảnh khi kéo input vào cue.
    pub drag_effect: String,
    /// Thời lượng tính cho camera và ảnh, vì chúng không có độ dài.
    pub still_seconds: u32,
    pub fade: VolumeFade,
    /// Bus được gửi tiếng của input vừa lên Program (BR-28). Rỗng là không định tuyến.
    pub buses: Vec<Bus>,
    /// Đặt mọi video về đầu trước khi bắt đầu phát (FR-33).
    pub rewind: bool,
    /// Dữ liệu của file cũ mà app chưa dùng tới, giữ nguyên để không mất.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Value>>", optional)]
    pub kept: BTreeMap<String, Value>,
}

/// Nâng tiếng từ từ khi một input lên Program (BR-27).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct VolumeFade {
    pub on: bool,
    pub ms: u32,
    /// Âm lượng của input sau khi lên hình, 0–100.
    pub level: u8,
}

impl Default for VolumeFade {
    fn default() -> Self {
        Self {
            on: false,
            ms: 500,
            level: 100,
        }
    }
}

/// Bus tiếng của vMix. Tên trùng với giá trị gửi cho `AudioBusOn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum Bus {
    /// Master.
    M,
    A,
    B,
    C,
    D,
    E,
    F,
    G,
}

/// Việc về tiếng làm kèm khi một lệnh đưa input lên Program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sound {
    pub fade: Option<VolumeFade>,
    pub buses: Vec<Bus>,
}

impl Default for ShowInfo {
    fn default() -> Self {
        Self {
            show: String::new(),
            production_no: String::new(),
            version: String::new(),
            date: String::new(),
            start: 19 * 3600,
            end: None,
            name_column: String::new(),
            custom_fields: Vec::new(),
            schedule: Vec::new(),
            contacts: Vec::new(),
            logo_svg: None,
            drag_effect: "Cut".into(),
            still_seconds: 5,
            fade: VolumeFade::default(),
            buses: Vec::new(),
            rewind: false,
            kept: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LabelledValue {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Contact {
    pub name: String,
    pub fields: Vec<LabelledValue>,
}

/// Việc xảy ra khi cue hết giờ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AfterCue {
    #[default]
    Continue,
    WaitGo,
    LoopUntilGo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CueColor {
    Blue,
    Cyan,
    Turquoise,
    Green,
    Lime,
    Yellow,
    Amber,
    Orange,
    Red,
    Pink,
    Violet,
    Indigo,
    GrayLight,
    Gray,
    GrayDark,
    Contrast,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Cue {
    pub id: String,
    pub name: String,
    /// Thời lượng, tính bằng giây.
    pub length: u32,
    pub color: Option<CueColor>,
    pub segment: String,
    pub location: String,
    /// TV và âm thanh.
    pub media: String,
    /// Ghi hình.
    pub recording: String,
    pub notes: String,
    pub technical_notes: String,
    pub after: AfterCue,
    pub items: Vec<CueItem>,
    pub overlays: Vec<CueOverlay>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Value>>", optional)]
    pub kept: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CueItem {
    pub id: String,
    /// Chữ trên nút. Rỗng thì giao diện tự đặt theo lệnh và input.
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Value>>", optional)]
    pub kept: BTreeMap<String, Value>,
    #[serde(flatten)]
    pub body: ItemBody,
}

impl CueItem {
    pub fn new(label: impl Into<String>, body: ItemBody) -> Self {
        Self {
            id: new_id(),
            label: label.into(),
            kept: BTreeMap::new(),
            body,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ItemBody {
    Vmix {
        /// Tên hàm vMix, xem [`catalog::CATALOG`]. Hàm lạ vẫn được giữ.
        function: String,
        #[serde(default)]
        input: Option<InputRef>,
        /// Tham số đúng như gửi cho vMix: `Duration`, `Value`, `SelectedName`.
        #[serde(default)]
        params: BTreeMap<String, String>,
        /// Giữ trong bao lâu trước khi sang lệnh kế.
        #[serde(default)]
        #[ts(type = "number | null")]
        hold_ms: Option<u64>,
        /// Hiện như một dòng chữ bấm được thay vì nút.
        #[serde(default)]
        as_text: bool,
        /// Không fade âm lượng ở lệnh này, dù kế hoạch có bật.
        #[serde(default)]
        no_fade: bool,
        /// Không định tuyến bus ở lệnh này, dù kế hoạch có chọn bus.
        #[serde(default)]
        no_bus: bool,
    },
    Http {
        method: HttpMethod,
        url: String,
        #[serde(default)]
        content_type: String,
        #[serde(default)]
        body: String,
    },
    /// Ô văn bản, không bao giờ chạy.
    Text,
    /// Dòng ngắt, không bao giờ chạy.
    LineBreak,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "UPPERCASE")]
#[ts(export)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// Tham chiếu tới input theo khóa GUID. Tên và số chỉ để hiện khi chưa nối vMix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct InputRef {
    pub key: String,
    #[serde(default)]
    pub number: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kind: String,
}

/// Giờ của một cue, luôn tính lại từ thứ tự và thời lượng, không lưu vào file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CueTiming {
    /// Giây kể từ 00:00 của ngày phát. Vượt 86400 là sang ngày hôm sau.
    pub start: u32,
    pub end: u32,
    /// Tổng thời lượng các lệnh chuyển cảnh, `None` nếu cue không có lệnh nào như vậy.
    pub commands: Option<u32>,
}

impl Plan {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            info: ShowInfo::default(),
            overlays: ShowOverlays::default(),
            category_labels: BTreeMap::new(),
            mixer: MixerSetup::default(),
            replay: ReplaySetup::default(),
            cues: Vec::new(),
        }
    }

    /// Chèn mọi cue của kế hoạch khác vào vị trí `at` (F-03). Thông tin chương trình của
    /// kế hoạch kia bị bỏ. Mã được cấp mới, nên nối một file nhiều lần vẫn được.
    pub fn with_module(&self, at: usize, module: &Plan) -> Self {
        let mut next = self.clone();
        let at = at.min(next.cues.len());
        let cues = module.cues.iter().map(|cue| {
            let mut cue = cue.with_new_ids();
            // Input gán cho kênh nằm ở kế hoạch kia, nên ghi thẳng vào cue để không đổi hình.
            for overlay in &mut cue.overlays {
                if overlay.input.is_none() {
                    let assigned = module.overlays.get(overlay.channel);
                    overlay.input = assigned.map(|o| o.input.clone());
                }
            }
            Arc::new(cue)
        });
        next.cues.splice(at..at, cues);
        next
    }

    /// Khóa của các input mà kế hoạch dùng tới, có thể lặp.
    pub fn input_keys(&self) -> impl Iterator<Item = &str> {
        let commands = self.cues.iter().flat_map(|cue| &cue.items);
        let commands = commands.filter_map(|item| match &item.body {
            ItemBody::Vmix { input, .. } => input.as_ref(),
            _ => None,
        });
        let borrowed = self.cues.iter().flat_map(|cue| &cue.overlays);
        commands
            .chain(self.overlays.channels.iter().map(|o| &o.input))
            .chain(self.overlays.extras.iter().map(|o| &o.input))
            .chain(borrowed.filter_map(|o| o.input.as_ref()))
            .map(|input| input.key.as_str())
            .filter(|key| !key.is_empty())
    }

    /// Việc về tiếng đi kèm lệnh này. Từng lệnh tắt riêng được cả hai (BR-28).
    pub fn sound_for(&self, item: &CueItem) -> Sound {
        let ItemBody::Vmix {
            no_fade, no_bus, ..
        } = item.body
        else {
            return Sound::default();
        };
        let info = &self.info;
        Sound {
            fade: Some(info.fade).filter(|fade| fade.on && !no_fade),
            buses: if no_bus {
                Vec::new()
            } else {
                info.buses.clone()
            },
        }
    }

    pub fn total(&self) -> u32 {
        self.cues
            .iter()
            .fold(0, |sum, c| sum.saturating_add(c.length))
    }

    pub fn timing(&self) -> Vec<CueTiming> {
        let mut start = self.info.start;
        self.cues
            .iter()
            .map(|cue| {
                let end = start.saturating_add(cue.length);
                let timing = CueTiming {
                    start,
                    end,
                    commands: cue.commands_length(self.info.still_seconds),
                };
                start = end;
                timing
            })
            .collect()
    }
}

impl ItemBody {
    pub fn vmix(function: impl Into<String>, input: Option<InputRef>) -> Self {
        Self::Vmix {
            function: function.into(),
            input,
            params: BTreeMap::new(),
            hold_ms: None,
            as_text: false,
            no_fade: false,
            no_bus: false,
        }
    }
}

impl Cue {
    /// Cộng độ dài các lệnh đưa hình lên sóng (BR-06), làm tròn lên tới giây.
    pub fn commands_length(&self, still_seconds: u32) -> Option<u32> {
        let mut total = None;
        for item in &self.items {
            let ItemBody::Vmix {
                function, hold_ms, ..
            } = &item.body
            else {
                continue;
            };
            if catalog::find(function).is_some_and(|f| f.puts_on_air()) {
                let hold = hold_ms.unwrap_or(u64::from(still_seconds) * 1000);
                *total.get_or_insert(0) += hold;
            }
        }
        total.map(|ms: u64| u32::try_from(ms.div_ceil(1000)).unwrap_or(u32::MAX))
    }

    /// Bản sao với mã mới cho cue và mọi lệnh bên trong.
    pub fn with_new_ids(&self) -> Self {
        let mut copy = self.clone();
        copy.id = new_id();
        for item in &mut copy.items {
            item.id = new_id();
        }
        copy
    }
}

impl catalog::FunctionSpec {
    /// Lệnh đưa một hình lên Program, nên được tính vào thời lượng cue.
    pub fn puts_on_air(&self) -> bool {
        self.group == FunctionGroup::Transition
            || matches!(
                self.name,
                "ActiveInput" | "QuickPlay" | "SelectIndex" | "SelectVideoList"
            )
    }
}
