//! Tóm tắt trạng thái phát cho khay hệ thống và ô trạng thái, khi cửa sổ chính đang đóng (FR-30).

use export::{t, with};
use playback::State;
use serde::Serialize;
use ts_rs::TS;

use crate::{PlaybackView, Player, journal::local_now};

/// Windows cắt dòng gợi ý của khay ở 128 ký tự, nên tên cue dài phải ngắn lại.
const NAME_LIMIT: usize = 48;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct BackgroundView {
    pub playback: PlaybackView,
    /// Cue đang chạy là cue thứ mấy, 0 khi không phát.
    pub position: usize,
    pub total: usize,
    pub cue: String,
}

impl BackgroundView {
    /// Còn việc phải làm: đang phát hoặc đang chờ tới giờ hẹn. Đóng cửa sổ lúc này không được
    /// làm dừng chương trình.
    pub fn busy(&self) -> bool {
        self.playback.state != State::Idle || self.playback.schedule.is_some()
    }

    /// Trạng thái viết ngắn, cũng là tiêu đề của ô trạng thái trên thanh tác vụ.
    pub fn title(&self) -> String {
        t(match self.playback.state {
            State::Running => "background-title-running",
            State::Paused => "background-title-paused",
            State::Holding => "background-title-holding",
            State::Looping => "background-title-looping",
            State::Idle if self.playback.schedule.is_some() => "background-title-waiting",
            State::Idle => "tray-idle",
        })
    }

    /// Các dòng ở khay. Ghi giờ kết thúc thay cho thời gian còn lại, để khỏi phải sửa mỗi giây.
    /// `now` là giây trong ngày.
    fn lines(&self, now: u32) -> Vec<String> {
        let mut lines = vec![self.title()];
        if self.position > 0 {
            let mut name: String = self.cue.chars().take(NAME_LIMIT).collect();
            if name.len() < self.cue.len() {
                name.push('…');
            }
            let (position, total) = (self.position.to_string(), self.total.to_string());
            let args = [("position", &*position), ("total", &total), ("name", &name)];
            lines.push(with("background-cue", &args));
        }
        let until = match (self.playback.state, self.playback.remaining_ms) {
            (State::Running, Some(ms)) => Some(("background-until", (ms + 500) / 1000)),
            (State::Idle, _) => {
                let schedule = self.playback.schedule.as_ref();
                schedule.map(|s| ("background-alarm", s.remaining_ms.div_ceil(1000)))
            }
            _ => None,
        };
        if let Some((id, seconds)) = until {
            let at = now.saturating_add(u32::try_from(seconds).unwrap_or(u32::MAX));
            lines.push(with(id, &[("time", &domain::format_clock(at))]));
        }
        lines
    }

    pub fn text(&self) -> String {
        let (hour, minute, second) = local_now().to_hms();
        let now = u32::from(hour) * 3600 + u32::from(minute) * 60 + u32::from(second);
        self.lines(now).join("\n")
    }
}

impl Player {
    pub fn background(&self) -> BackgroundView {
        let playback = self.view();
        let plan = self.0.live().plan();
        let cues = plan.iter().flat_map(|plan| &plan.cues);
        let current = cues
            .enumerate()
            .find(|(_, cue)| Some(&cue.id) == playback.cue.as_ref());
        BackgroundView {
            position: current.as_ref().map_or(0, |(index, _)| index + 1),
            total: plan.as_ref().map_or(0, |plan| plan.cues.len()),
            cue: current.map(|(_, cue)| cue.name.clone()).unwrap_or_default(),
            playback,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use playback::Repeat;

    use super::*;
    use crate::{ScheduleView, Sending};

    fn view(state: State, cue: &str, remaining_ms: Option<u64>) -> BackgroundView {
        BackgroundView {
            position: usize::from(!cue.is_empty()) * 2,
            total: 10,
            cue: cue.into(),
            playback: PlaybackView {
                state,
                cue: None,
                item: None,
                done: 0,
                commands: 0,
                silent: false,
                remaining_ms,
                repeat: false,
                sending: Sending::On,
                schedule: None,
                alarm_note: None,
                problems: BTreeMap::new(),
                scan: None,
            },
        }
    }

    #[test]
    fn says_what_is_running_and_until_when() {
        let running = view(State::Running, "Phỏng vấn", Some(90_200));
        assert_eq!(
            running.lines(86_300),
            ["Đang phát", "2/10 · Phỏng vấn", "đến 23:59:50"]
        );
        let held = view(State::Holding, &"Ơ".repeat(200), None);
        let lines = held.lines(0);
        assert_eq!((lines.len(), lines[0].as_str()), (2, "CHỜ GO"));
        assert!(lines[1].ends_with('…'));
        assert!(held.text().encode_utf16().count() < 128);

        let mut idle = view(State::Idle, "", None);
        assert!(!idle.busy());
        assert_eq!(idle.lines(0), ["Không phát"]);
        idle.playback.schedule = Some(ScheduleView {
            repeat: Repeat::Once,
            at: 70_200,
            remaining_ms: 1500,
        });
        assert!(idle.busy(), "đóng cửa sổ không được làm mất hẹn giờ");
        assert_eq!(
            idle.lines(70_198),
            ["Đang chờ hẹn giờ", "Phát lúc 19:30:00"]
        );
    }
}
