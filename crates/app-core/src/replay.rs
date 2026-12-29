//! Replay nhanh (F-21) và bàn replay (F-22).

use std::time::Duration;

use domain::{CueItem, ItemBody, REPLAY_CAMERAS};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep_until};
use ts_rs::TS;
use vmix::{Call, ReplayChannel, ReplayState};

use crate::{
    Outcome, Player, Problem, Source, Switch,
    outputs::silent,
    player::{Shared, finished},
};

const SLOWEST: u8 = 5;
/// vMix báo tốc độ mới về chậm hơn tay bấm, nên trong lúc đó tính tiếp từ số vừa đặt.
const SETTLE: Duration = Duration::from_secs(2);
/// Đang giữ shuttle mà nơi điều khiển im lặng quá mức này thì coi như đã thả, ví dụ máy tính
/// bảng rớt mạng.
const SHUTTLE_LOST: Duration = Duration::from_secs(1);

/// Các lệnh của bàn replay. Tên trùng với `/api/replay/cmd` (mục 14.3 của đặc tả).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "cmd", content = "value", rename_all = "lowercase")]
#[ts(export)]
pub enum ReplayCommand {
    Cha,
    Chb,
    Chab,
    Swap,
    Live,
    Recorded,
    Now,
    /// Góc camera của kênh đang chọn, 1–16.
    Cam(u8),
    /// 5–100%.
    Speed(u8),
    SpeedStep(i8),
    /// Ghi tốc độ hiện tại vào sự kiện đang chọn.
    UpdSpeed,
    /// Tua lùi, tua tới, 1–30 lần.
    Rew(u8),
    Ff(u8),
    /// Nhích chừng này khung hình.
    Jog(i32),
    /// −6 đến 6, 0 là thả tay. Đang giữ thì phải gửi lại đều đặn.
    Shuttle(i8),
    Backward,
    Forward,
    Play,
    Pause,
    PlayPause,
    MarkIn,
    MarkOut,
    MarkCancel,
    /// Đánh dấu chừng này giây gần nhất.
    MarkInOut(u8),
    Prev,
    Next,
    PlaySel,
    PlaySelOut,
    PlayLastOut,
    Stop,
    Rec(bool),
    /// `None` là đổi ngược lại.
    Quad(Option<bool>),
    /// Replay nhanh (BR-30).
    Quick {
        camera: u8,
        seconds: u8,
    },
}

/// Người dùng đang giữ shuttle.
pub(crate) struct Shuttle {
    step: i8,
    /// Tốc độ trước khi chạm vào, trả lại lúc thả.
    speed: u8,
    kept: Instant,
}

#[derive(Default)]
pub(crate) struct ReplayMemory {
    speed: Option<(u8, Instant)>,
    shuttle: Option<Shuttle>,
}

/// Các nấc của shuttle: ba nấc chậm rồi tới tua nhanh.
enum Pace {
    Slow(u8),
    Fast(u8),
}

fn pace(step: i8) -> Pace {
    match step.unsigned_abs() {
        0 | 1 => Pace::Slow(25),
        2 => Pace::Slow(50),
        3 => Pace::Slow(100),
        4 => Pace::Fast(2),
        5 => Pace::Fast(5),
        _ => Pace::Fast(10),
    }
}

fn set_speed(percent: u8) -> Call {
    let value = f64::from(percent) / 100.0;
    Call::new("ReplaySetSpeed").with("Value", value.to_string())
}

fn number(function: &str, value: impl ToString) -> Call {
    Call::new(function).with("Value", value.to_string())
}

fn speed_of(replay: &ReplayState) -> u8 {
    match replay.channel {
        ReplayChannel::B => replay.speed_b,
        ReplayChannel::A | ReplayChannel::Both => replay.speed_a,
    }
}

impl Player {
    pub async fn replay(&self, command: ReplayCommand) -> Result<(), Problem> {
        use ReplayCommand as C;
        let shared = &self.0;
        shared.gate.open().map_err(crate::commands::blocked)?;
        let replay = shared.gate.vmix(|vmix| vmix.replay.clone()).flatten();
        let replay = replay.ok_or(Outcome::NoReplay)?;
        let one = |function: &str| vec![Call::new(function)];
        let calls = match command {
            C::Cha => one("ReplaySelectChannelA"),
            C::Chb => one("ReplaySelectChannelB"),
            C::Chab => one("ReplaySelectChannelAB"),
            C::Swap => one("ReplaySwapChannels"),
            C::Live => one("ReplayLive"),
            C::Recorded => one("ReplayRecorded"),
            C::Now => one("ReplayJumpToNow"),
            C::Cam(camera) => {
                let camera = camera.clamp(1, REPLAY_CAMERAS);
                vec![Call::new(format!("ReplayCamera{camera}"))]
            }
            C::Speed(percent) => vec![set_speed(shared.keep_speed(percent.into()))],
            C::SpeedStep(step) => {
                let now = shared.speed(&replay);
                vec![set_speed(
                    shared.keep_speed(i16::from(now) + i16::from(step)),
                )]
            }
            C::UpdSpeed => one("ReplayUpdateSelectedSpeed"),
            C::Rew(times) => vec![number("ReplayFastBackward", times.clamp(1, 30))],
            C::Ff(times) => vec![number("ReplayFastForward", times.clamp(1, 30))],
            C::Jog(0) => return Ok(()),
            C::Jog(frames) => vec![number("ReplayJumpFrames", frames.clamp(-1000, 1000))],
            C::Shuttle(step) => match shared.shuttle(step.clamp(-6, 6), &replay, self) {
                Some(calls) => calls,
                None => return Ok(()),
            },
            C::Backward => one("ReplayPlayBackward"),
            C::Forward => one("ReplayPlayForward"),
            C::Play => one("ReplayPlay"),
            C::Pause => one("ReplayPause"),
            C::PlayPause => one("ReplayPlayPause"),
            C::MarkIn => one("ReplayMarkIn"),
            C::MarkOut => one("ReplayMarkOut"),
            C::MarkCancel => one("ReplayMarkCancel"),
            C::MarkInOut(seconds) => vec![number("ReplayMarkInOut", seconds.clamp(1, 120))],
            C::Prev => one("ReplaySelectPreviousEvent"),
            C::Next => one("ReplaySelectNextEvent"),
            C::PlaySel => one("ReplayPlaySelectedEvent"),
            C::PlaySelOut => one("ReplayPlaySelectedEventToOutput"),
            C::PlayLastOut => one("ReplayPlayLastEventToOutput"),
            C::Stop => one("ReplayStopEvents"),
            C::Rec(on) => return self.set_switch(Switch::ReplayRecording, on).await,
            C::Quad(None) => one("ReplayToggleQuadMode"),
            C::Quad(Some(true)) => one("ReplayQuadModeOn"),
            C::Quad(Some(false)) => one("ReplayQuadModeOff"),
            C::Quick { camera, seconds } => {
                return self.quick(&replay, camera, seconds).await;
            }
        };
        let item = CueItem::new("", ItemBody::vmix(calls[0].function.clone(), None));
        let sent = shared.commands.replay.ask(silent(item), calls, self.1);
        finished(sent.await)
    }

    /// Chọn camera → đánh dấu N giây gần nhất → phát ra đầu ra, mỗi bước cách nhau 80 ms, bước
    /// nào lỗi thì dừng ở đó (BR-30).
    async fn quick(&self, replay: &ReplayState, camera: u8, seconds: u8) -> Result<(), Problem> {
        let recording = self.0.live().expected.get(Switch::ReplayRecording);
        if !recording.unwrap_or(replay.recording) {
            return Err(Outcome::NotRecording.into());
        }
        let camera = camera.clamp(1, REPLAY_CAMERAS);
        let seconds = seconds.clamp(1, 120);
        let calls = vec![
            Call::new(format!("ReplayACamera{camera}")),
            // Bản `Live` tính từ lúc này, dù bàn replay đang xem lại một đoạn cũ.
            number("ReplayMarkInOutLive", seconds),
            Call::new("ReplayPlayLastEventToOutput").with("Channel", "A"),
        ];
        let plan = self.plan();
        let names = plan.as_ref().map(|plan| &plan.replay.names);
        let name = names.and_then(|names| names.get(&camera.to_string()));
        let name = name.cloned().unwrap_or_else(|| camera.to_string());
        let label = format!("{name} · {seconds} s");
        // Tên riêng của app cho cả ba bước, nhật ký ghi đủ từng lệnh ở phần đã gửi.
        let item = CueItem::new(label, ItemBody::vmix("QuickReplay", None));
        let sent = self.0.commands.replay.ask(silent(item), calls, self.1);
        finished(sent.await)
    }
}

impl Player {
    /// Tốc độ replay đang đặt, `None` nếu show không có Replay.
    pub fn replay_speed(&self) -> Option<u8> {
        let replay = self.0.gate.vmix(|vmix| vmix.replay.clone()).flatten()?;
        Some(self.0.speed(&replay))
    }
}

impl Shared {
    fn speed(&self, replay: &ReplayState) -> u8 {
        let kept = self.live().replay.speed;
        let kept = kept.filter(|(_, at)| at.elapsed() < SETTLE);
        kept.map_or_else(|| speed_of(replay), |(speed, _)| speed)
    }

    fn keep_speed(&self, percent: i16) -> u8 {
        let percent = percent.clamp(SLOWEST.into(), 100) as u8;
        self.live().replay.speed = Some((percent, Instant::now()));
        percent
    }

    /// Các lệnh cần gửi khi shuttle ở nấc này, `None` nếu không có gì đổi.
    fn shuttle(&self, step: i8, replay: &ReplayState, player: &Player) -> Option<Vec<Call>> {
        let speed = self.speed(replay);
        let mut live = self.live();
        let held = &mut live.replay.shuttle;
        if step == 0 {
            // Thả tay thì tạm dừng, và trả lại tốc độ của bàn (FR-46).
            let shuttle = held.take()?;
            return Some(vec![Call::new("ReplayPause"), set_speed(shuttle.speed)]);
        }
        match held {
            Some(shuttle) => {
                shuttle.kept = Instant::now();
                if std::mem::replace(&mut shuttle.step, step) == step {
                    return None;
                }
            }
            None => {
                *held = Some(Shuttle {
                    step,
                    speed,
                    kept: Instant::now(),
                });
                // Companion chỉ gửi một lần lúc bấm và một lần lúc thả, nên không canh.
                if !matches!(player.1, Source::Api | Source::Companion) {
                    tokio::spawn(let_go(player.clone()));
                }
            }
        }
        let way = if step > 0 { "Forward" } else { "Backward" };
        Some(match pace(step) {
            Pace::Slow(percent) => vec![set_speed(percent), Call::new(format!("ReplayPlay{way}"))],
            Pace::Fast(times) => vec![number(&format!("ReplayFast{way}"), times)],
        })
    }
}

/// Thả shuttle thay người dùng khi nơi điều khiển im lặng.
async fn let_go(player: Player) {
    loop {
        let kept = {
            let live = player.0.live();
            match &live.replay.shuttle {
                Some(shuttle) => shuttle.kept,
                None => return,
            }
        };
        if kept.elapsed() >= SHUTTLE_LOST {
            let _ = player.replay(ReplayCommand::Shuttle(0)).await;
            return;
        }
        sleep_until(kept + SHUTTLE_LOST).await;
    }
}
