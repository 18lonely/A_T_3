//! MIDI và joystick (F-26). Ba phần tách rời:
//!
//! * [`sources`]: đọc thiết bị thật, chỉ đổi thành [`Signal`].
//! * [`Engine`]: hàm thuần, đổi tín hiệu thành [`Effect`]. Thử được bằng tín hiệu giả lập.
//! * `app-core`: thực hiện các việc đó.

mod action;
mod engine;
mod setup;
mod signal;
mod sources;

pub use action::{ACTIONS, Action, ActionGroup, ActionKind, ActionParam, ActionSpec, find_action};
pub use engine::{Effect, Engine, KEEP, Learned};
pub use setup::{Assignment, ControlFileError, ControlSetup, SignalMode};
pub use signal::{Control, Device, DeviceKind, Signal, SignalRef, Value, read_midi};
pub use sources::{Reading, Sources};
