//! Lõi ứng dụng. Giao diện chỉ hiển thị `ConnectionView` và gửi yêu cầu,
//! không tự giữ trạng thái nghiệp vụ.

mod awake;
mod background;
mod cameras;
mod commands;
mod connection;
mod controls;
mod faders;
mod follow;
mod journal;
mod json_file;
mod lengths;
mod levels;
mod mixer;
mod outputs;
mod plan_command;
mod player;
mod replay;
mod scan;
mod score;
mod settings;
mod snapshots;
mod tally_out;
mod thumbs;
mod trial;
mod workspace;

pub use ::score::{
    Order as ScoreOrder, Refused as ScoreRefused, SPORTS, Side as ScoreSide, SportSpec,
    TickerOrder, TickerProblem,
};
pub use ::tally::{Protocol, Rule, RuleProblem, TallySetup, When};
pub use awake::StayAwake;
pub use background::BackgroundView;
pub use cameras::{
    CameraLight, CameraLink, CameraPreset, CameraState, CameraView, PresetView, Ptz, PtzCamera,
    PtzCommand, PtzMove, PtzSetup, PtzView, TrackEdit, TrackLost, TrackOnAir, TrackProblem,
    TrackSetup, TrackState, TrackView, ViscaWire, Vision, camera_inputs,
};
pub use commands::{Gate, Outcome, Sending};
pub use connection::{
    AllowError, Connection, ConnectionView, Found, MockInfo, Phase, RealVmix, Timing,
};
pub use control_input::{
    ACTIONS, Action, ActionGroup, ActionSpec, Assignment, Control, ControlFileError, ControlSetup,
    Device, DeviceKind, Signal, SignalMode, SignalRef, Value,
};
pub use controls::{
    ControlProblem, ControlView, Controls, DeviceState, DeviceView, VIRTUAL_DEVICE,
};
pub use journal::{AirEnd, AirInput, AirRow, Entry, LogPage, LogRow, Logs, Source};
pub use levels::{LevelReader, LevelWatch};
pub use mixer::{MixerView, Strip};
pub use outputs::{OutputId, OutputSource, Switch};
pub use plan_command::{EditPlan, PlanCommand, PlanFault};
pub use playback::{Repeat, Schedule, State};
pub use player::{AlarmNote, PlayError, PlaybackView, Player, Problem, ScheduleView};
pub use replay::ReplayCommand;
pub use scan::{ScanError, ScanResult, ScanView};
pub use score::{
    ScoreEdit, ScoreField, ScoreStyle, ScoreView, Scoreboard, TickerTitle, TickerView, TitleEdit,
    TitleTarget, TitlesView,
};
pub use settings::{
    PlanDefaults, Settings, SettingsStore, Theme, ThumbSettings, VmixSettings, WebSettings,
};
pub use snapshots::Snapshots;
pub use tally_out::{RuleState, TallyOut, TallyView};
pub use thumbs::{ThumbReader, ThumbSource, ThumbStore, ThumbTiming, ThumbsView};
pub use trial::{TrialError, trial_pack};
pub use vmix::{Endpoint, Levels, VmixError, VmixErrorCode};
pub use workspace::{ModuleView, PlanView, Recovery, Workspace};
