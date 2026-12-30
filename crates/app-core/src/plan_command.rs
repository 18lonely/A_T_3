//! Các lệnh phát dùng chung cho HTTP API, MIDI và joystick (mục 14.3 và 14.5 của đặc tả).

use std::sync::Arc;

use domain::{AfterCue, EditError, PlanEdit};
use playback::State;

use crate::{PlayError, Player};

/// Sửa kế hoạch đang mở, để app và lịch sử hoàn tác cùng biết.
pub type EditPlan = Arc<dyn Fn(PlanEdit) -> Result<(), EditError> + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum PlanCommand {
    /// `held` là cue đang phát mà người bấm nhìn thấy (TC-12), `from` là nơi bắt đầu khi nghỉ.
    Go {
        held: Option<String>,
        from: Option<String>,
    },
    Stop,
    Play {
        from: Option<String>,
    },
    Pause,
    Resume,
    Toggle {
        from: Option<String>,
    },
    Next,
    Prev,
    /// Số cue như trên màn hình, tính từ 1.
    Cue(usize),
    WaitToggle,
    WaitOn,
    WaitOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanFault {
    Play(PlayError),
    /// Không có cue đó.
    NoCue,
    /// Lệnh này chỉ có nghĩa khi đang phát.
    NotPlaying,
}

impl From<PlayError> for PlanFault {
    fn from(error: PlayError) -> Self {
        Self::Play(error)
    }
}

impl Player {
    pub fn plan_command(&self, command: PlanCommand, edit: &EditPlan) -> Result<(), PlanFault> {
        let view = self.view();
        let playing = view.state != State::Idle;
        let plan = self.plan();
        let cues = plan.as_ref().map_or(&[][..], |plan| &plan.cues);
        let mut ids = cues.iter().map(|cue| &cue.id);
        let at = ids.position(|id| Some(id) == view.cue.as_ref());
        let jump = |index: Option<usize>| {
            let cue = index.and_then(|index| cues.get(index));
            let cue = cue.ok_or(PlanFault::NoCue)?;
            Ok::<_, PlanFault>(self.play(Some(cue.id.clone()))?)
        };
        let wait = |after: fn(AfterCue) -> AfterCue| {
            let cue = &cues[at.ok_or(PlanFault::NotPlaying)?];
            let change = PlanEdit::SetAfter {
                id: cue.id.clone(),
                after: after(cue.after),
            };
            edit(change).map_err(|_| PlanFault::NoCue)
        };
        match command {
            PlanCommand::Go { held, from } => self.go(held, from)?,
            PlanCommand::Stop => self.stop(),
            // Đang phát thì không nhảy về đầu, chỉ phát tiếp nếu đang tạm dừng.
            PlanCommand::Play { from } => self.play(if playing { None } else { from })?,
            PlanCommand::Pause => self.pause(),
            PlanCommand::Resume if playing => self.play(None)?,
            PlanCommand::Resume => {}
            PlanCommand::Toggle { from } => match view.state {
                State::Running | State::Looping => self.pause(),
                State::Holding => {}
                State::Paused | State::Idle => self.play(if playing { None } else { from })?,
            },
            PlanCommand::Next => jump(at.map(|at| at + 1))?,
            PlanCommand::Prev => jump(at.and_then(|at| at.checked_sub(1)))?,
            PlanCommand::Cue(number) => jump(number.checked_sub(1))?,
            PlanCommand::WaitToggle => wait(|after| match after {
                AfterCue::Continue => AfterCue::WaitGo,
                AfterCue::WaitGo | AfterCue::LoopUntilGo => AfterCue::Continue,
            })?,
            PlanCommand::WaitOn => wait(|_| AfterCue::WaitGo)?,
            PlanCommand::WaitOff => wait(|_| AfterCue::Continue)?,
        }
        Ok(())
    }
}
