//! Kiểu dữ liệu và quy tắc nghiệp vụ của kế hoạch. Không đọc ghi file, không gọi mạng.

mod catalog;
mod console;
mod edit;
mod overlay;
mod plan;
mod time;

pub use catalog::{CATALOG, FunctionGroup, FunctionSpec, ParamKind, find as find_function};
pub use console::{MixerSetup, REPLAY_CAMERAS, ReplaySetup, ReplayTimes, VolumeGroup};
pub use edit::{EditError, PlanEdit};
pub use overlay::{
    CueOverlay, ExtraOverlay, OVERLAY_CHANNELS, OverlayMode, ShowOverlay, ShowOverlays, category_id,
};
pub use plan::{
    AfterCue, Bus, Contact, Cue, CueColor, CueItem, CueTiming, HttpMethod, InputRef, ItemBody,
    LabelledValue, Plan, ShowInfo, Sound, VolumeFade, new_id,
};
pub use time::{format_clock, format_length, parse_clock, parse_length};
