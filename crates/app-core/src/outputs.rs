//! Đầu ra của vMix (F-20): ghi, phát trực tiếp, External, MultiCorder, Fullscreen, FTB và nguồn
//! của từng đầu ra.
//!
//! Lệnh luôn nói rõ bật hay tắt, không nói "đổi": hai người cùng bấm bật thì kết quả vẫn là bật.

use std::{collections::HashMap, time::Duration};

use domain::{CueItem, InputRef, ItemBody};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep};
use ts_rs::TS;
use vmix::{Call, VmixState};

use crate::{
    Outcome, Player, Problem,
    player::{finished, input_missing},
};

/// vMix cần một lúc mới báo lại trạng thái mới. Trong lúc đó thì tin lệnh vừa gửi, để lần bấm
/// thứ hai không làm ngược lại, nhất là FTB vì vMix chỉ có lệnh đảo.
const SETTLE: Duration = Duration::from_secs(2);
/// vMix trả lời "completed" ngay cả khi chưa hề ghi, ví dụ lúc nó chỉ mở hộp *Recording Setup*. Quá mức này
/// mà trạng thái vẫn chưa bật thì phải báo, vì tưởng đang ghi mà không ghi là mất chương trình.
/// vMix 30 thật bật ghi trong khoảng 0,2 đến 1,5 giây.
const START_LIMIT: Duration = Duration::from_secs(5);
/// Phát trực tiếp còn phải nối tới máy chủ.
const STREAM_LIMIT: Duration = Duration::from_secs(12);
const LOOK_EVERY: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Switch {
    Recording,
    /// `stream` tính từ 1, `None` là mọi luồng.
    Streaming {
        stream: Option<u8>,
    },
    External,
    MultiCorder,
    Fullscreen,
    FadeToBlack,
    ReplayRecording,
}

impl Switch {
    pub(crate) fn is_on(self, vmix: &VmixState) -> bool {
        match self {
            Self::Recording => vmix.recording,
            Self::Streaming { stream: None } => vmix.streaming,
            Self::Streaming { stream: Some(n) } => {
                let known = vmix.streams.get(usize::from(n).wrapping_sub(1));
                // vMix không cho biết từng luồng thì chỉ còn biết có luồng nào đó đang phát.
                known.copied().unwrap_or(vmix.streaming)
            }
            Self::External => vmix.external,
            Self::MultiCorder => vmix.multi_corder,
            Self::Fullscreen => vmix.fullscreen,
            Self::FadeToBlack => vmix.fade_to_black,
            Self::ReplayRecording => vmix.replay.as_ref().is_some_and(|r| r.recording),
        }
    }

    /// Chờ bao lâu để thấy nó thật sự bật. `None` là không kiểm.
    fn start_limit(self) -> Option<Duration> {
        match self {
            Self::Recording | Self::External | Self::MultiCorder => Some(START_LIMIT),
            Self::Streaming { .. } => Some(STREAM_LIMIT),
            Self::Fullscreen | Self::FadeToBlack | Self::ReplayRecording => None,
        }
    }

    fn call(self, on: bool) -> Call {
        let start = if on { "Start" } else { "Stop" };
        match self {
            Self::Recording => Call::new(format!("{start}Recording")),
            Self::Streaming { stream } => {
                let call = Call::new(format!("{start}Streaming"));
                match stream {
                    None => call,
                    // vMix đánh số luồng từ 0.
                    Some(n) => call.with("Value", n.saturating_sub(1).to_string()),
                }
            }
            Self::External => Call::new(format!("{start}External")),
            Self::MultiCorder => Call::new(format!("{start}MultiCorder")),
            Self::Fullscreen => Call::new(if on { "FullscreenOn" } else { "FullscreenOff" }),
            Self::FadeToBlack => Call::new("FadeToBlack"),
            Self::ReplayRecording => Call::new(format!("Replay{start}Recording")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OutputId {
    Output2,
    Output3,
    Output4,
    External2,
    Fullscreen1,
    Fullscreen2,
}

impl OutputId {
    fn function(self) -> &'static str {
        match self {
            Self::Output2 => "SetOutput2",
            Self::Output3 => "SetOutput3",
            Self::Output4 => "SetOutput4",
            Self::External2 => "SetOutputExternal2",
            Self::Fullscreen1 => "SetOutputFullscreen",
            Self::Fullscreen2 => "SetOutputFullscreen2",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum OutputSource {
    Program,
    Preview,
    MultiView,
    Replay,
    /// Số của Mix, 1–16.
    Mix {
        mix: u8,
    },
    Input {
        key: String,
    },
}

/// Trạng thái app vừa ra lệnh mà vMix chưa kịp báo lại.
#[derive(Default)]
pub(crate) struct Expected(HashMap<Switch, (bool, Instant)>);

impl Expected {
    pub fn get(&self, switch: Switch) -> Option<bool> {
        let (on, at) = self.0.get(&switch)?;
        (at.elapsed() < SETTLE).then_some(*on)
    }
}

impl Player {
    /// Đang bật hay không, tính cả lệnh vừa gửi mà vMix chưa kịp báo lại.
    pub fn is_on(&self, switch: Switch) -> bool {
        let expected = self.0.live().expected.get(switch);
        let read = || self.0.gate.vmix(|vmix| switch.is_on(vmix));
        expected.or_else(read).unwrap_or(false)
    }

    /// Bật hoặc tắt. Đang đúng như ý rồi thì không gửi gì.
    pub async fn set_switch(&self, switch: Switch, on: bool) -> Result<(), Problem> {
        let shared = &self.0;
        shared.gate.open().map_err(crate::commands::blocked)?;
        if switch == Switch::ReplayRecording
            && shared.gate.vmix(|v| v.replay.is_none()).unwrap_or(true)
        {
            return Err(Outcome::NoReplay.into());
        }
        {
            let mut live = shared.live();
            let expected = live.expected.get(switch);
            let now = expected.or_else(|| shared.gate.vmix(|vmix| switch.is_on(vmix)));
            if now == Some(on) {
                return Ok(());
            }
            live.expected.0.insert(switch, (on, Instant::now()));
        }
        let call = switch.call(on);
        let item = CueItem::new("", ItemBody::vmix(call.function.clone(), None));
        let report = shared
            .commands
            .outputs
            .ask(silent(item), vec![call], self.1);
        let report = report.await;
        if matches!(report.outcome, Outcome::Unknown) {
            // Có thể đã chạy. Giữ dự đoán tới khi vMix báo lại, và không bao giờ tự gửi lại.
        } else if report.outcome != Outcome::Done {
            shared.live().expected.0.remove(&switch);
        } else if on && let Some(limit) = switch.start_limit() {
            self.wait_started(switch, limit).await?;
        }
        finished(report)
    }

    /// Lệnh bật đã được nhận. Chờ tới khi vMix báo đang bật thật.
    async fn wait_started(&self, switch: Switch, limit: Duration) -> Result<(), Problem> {
        let started = Instant::now();
        loop {
            // Mất kết nối, hoặc người khác vừa tắt: không còn gì để kết luận.
            let stopped = self.0.live().expected.get(switch) == Some(false);
            if stopped || self.0.gate.open().is_err() {
                return Ok(());
            }
            if self.0.gate.vmix(|vmix| switch.is_on(vmix)) != Some(false) {
                return Ok(());
            }
            if started.elapsed() > limit {
                self.0.live().expected.0.remove(&switch);
                return Err(Outcome::NotStarted.into());
            }
            sleep(LOOK_EVERY).await;
        }
    }

    /// Chọn nguồn cho một đầu ra (FR-43).
    pub async fn set_output(&self, output: OutputId, source: OutputSource) -> Result<(), Problem> {
        let shared = &self.0;
        shared.gate.open().map_err(crate::commands::blocked)?;
        let call = Call::new(output.function());
        let mut input = None;
        let call = match source {
            OutputSource::Program => call.with("Value", "Output"),
            OutputSource::Preview => call.with("Value", "Preview"),
            OutputSource::MultiView => call.with("Value", "MultiView"),
            OutputSource::Replay => call.with("Value", "Replay"),
            OutputSource::Mix { mix } => {
                let mix = mix.clamp(1, 16).to_string();
                call.with("Value", "Mix").with("Mix", mix)
            }
            OutputSource::Input { key } => {
                let wanted = InputRef {
                    key: key.clone(),
                    ..Default::default()
                };
                let found = shared.gate.input(&wanted).filter(|_| !key.is_empty());
                let found = found.ok_or_else(input_missing)?;
                input = Some(InputRef {
                    title: found.title,
                    ..wanted
                });
                call.with("Input", key).with("Value", "Input")
            }
        };
        let item = CueItem::new("", ItemBody::vmix(call.function.clone(), input));
        let sent = shared
            .commands
            .outputs
            .ask(silent(item), vec![call], self.1);
        let report = sent.await;
        // vMix không đẩy sự kiện khi đầu ra đổi nguồn, nên phải đọc lại.
        shared.moved.notify_one();
        finished(report)
    }
}

/// Kết quả trả về cho người bấm, nên không gắn vào lệnh nào trong kế hoạch.
pub(crate) fn silent(mut item: CueItem) -> CueItem {
    item.id.clear();
    item
}
