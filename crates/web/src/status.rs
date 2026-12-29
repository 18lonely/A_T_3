//! `/api/plan`: trạng thái phát viết gọn cho Companion và các chương trình khác.

use app_core::{Player, State};
use domain::AfterCue;
use serde::Serialize;
use ts_rs::TS;

/// Tên trường theo mục 14.3 của đặc tả. Thời gian tính bằng giây.
#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanStatus {
    pub name: Option<String>,
    pub playing: bool,
    pub paused: bool,
    /// Đang giữ, chờ GO.
    pub holding: bool,
    /// Cue đang chạy sẽ chờ GO khi hết giờ.
    pub wait_armed: bool,
    /// Tính từ 0, `null` khi không phát.
    pub cue_index: Option<usize>,
    /// Số cue như trên màn hình, tính từ 1.
    pub cue_pos: Option<usize>,
    pub cue_id: Option<String>,
    pub cue_name: Option<String>,
    pub cue_duration: Option<u32>,
    pub cue_elapsed: Option<f64>,
    pub cue_remaining: Option<f64>,
    pub next_index: Option<usize>,
    pub next_pos: Option<usize>,
    pub next_name: Option<String>,
    pub plan_duration: u32,
    pub plan_remaining: Option<f64>,
    /// `false` khi phía trước còn cue Chờ, Lặp hoặc không có thời lượng: chỉ biết là ít nhất.
    pub plan_remaining_exact: bool,
    pub cues: Vec<CueStatus>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct CueStatus {
    pub pos: usize,
    pub id: String,
    pub name: String,
    pub duration: u32,
}

impl PlanStatus {
    pub fn read(player: &Player) -> Self {
        let Some(plan) = player.plan() else {
            return Self::default();
        };
        let view = player.view();
        let cues = plan.cues.iter().enumerate().map(|(index, cue)| CueStatus {
            pos: index + 1,
            id: cue.id.clone(),
            name: cue.name.clone(),
            duration: cue.length,
        });
        let mut status = Self {
            name: Some(plan.name.clone()),
            plan_duration: plan.total(),
            plan_remaining_exact: true,
            cues: cues.collect(),
            ..Default::default()
        };
        let Some(id) = &view.cue else { return status };
        let Some(index) = plan.cues.iter().position(|cue| cue.id == *id) else {
            return status;
        };
        let cue = &plan.cues[index];
        // Đang giữ thì cue đã hết giờ. Làm tròn tới phần mười giây cho dễ đọc.
        let left = view.remaining_ms.unwrap_or(0) as f64 / 1000.0;
        let left = (left * 10.0).round() / 10.0;
        let next = plan.cues.get(index + 1).map(|next| (index + 1, next));
        let next = next.or_else(|| view.repeat.then(|| (0, &plan.cues[0])));
        let ahead = &plan.cues[index + 1..];
        let rest: u32 = ahead.iter().map(|cue| cue.length).sum();
        let known = |cue: &domain::Cue| cue.after == AfterCue::Continue && cue.length > 0;
        status.playing = true;
        status.paused = view.state == State::Paused;
        status.holding = matches!(view.state, State::Holding | State::Looping);
        status.wait_armed = cue.after != AfterCue::Continue;
        status.cue_index = Some(index);
        status.cue_pos = Some(index + 1);
        status.cue_id = Some(cue.id.clone());
        status.cue_name = Some(cue.name.clone());
        status.cue_duration = Some(cue.length);
        status.cue_elapsed = Some((f64::from(cue.length) - left).max(0.0));
        status.cue_remaining = Some(left);
        status.next_index = next.map(|(index, _)| index);
        status.next_pos = next.map(|(index, _)| index + 1);
        status.next_name = next.map(|(_, cue)| cue.name.clone());
        status.plan_remaining = Some(left + f64::from(rest));
        status.plan_remaining_exact =
            !view.repeat && cue.after == AfterCue::Continue && ahead.iter().all(|c| known(c));
        status
    }
}
