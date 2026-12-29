//! Danh sách hành động gán được (mục 14.5 của đặc tả).

use domain::InputRef;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ActionGroup {
    Plan,
    Audio,
    Vmix,
    Replay,
    Ptz,
}

/// Hành động cần loại tín hiệu nào.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ActionKind {
    /// Chạy một lần mỗi lần bấm.
    Trigger,
    /// Chạy khi còn giữ.
    Hold,
    /// Đặt một mức 0–100.
    Level,
    /// Cần có điểm giữa: hai phía ngược nhau, thả ra là dừng.
    Axis,
    /// Mỗi nấc xoay là một bước.
    Steps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ActionParam {
    Number {
        min: u32,
        max: u32,
        usual: u32,
    },
    Input,
    Bus,
    /// Kiểu chuyển cảnh.
    Effect,
    /// Camera nào. Để trống là camera đang chọn.
    Camera,
}

#[derive(Clone, Copy, Debug, Serialize, TS)]
#[ts(export)]
pub struct ActionSpec {
    pub group: ActionGroup,
    #[ts(type = "string")]
    pub name: &'static str,
    pub kind: ActionKind,
    #[ts(as = "Vec<ActionParam>")]
    pub params: &'static [ActionParam],
}

/// Hành động người dùng đã chọn, kèm tham số.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Action {
    pub group: ActionGroup,
    pub name: String,
    #[serde(default)]
    pub number: Option<u32>,
    #[serde(default)]
    pub input: Option<InputRef>,
    #[serde(default)]
    pub bus: Option<char>,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub camera: Option<String>,
}

impl Action {
    pub fn new(group: ActionGroup, name: &str) -> Self {
        Self {
            group,
            name: name.into(),
            number: None,
            input: None,
            bus: None,
            effect: None,
            camera: None,
        }
    }

    pub fn spec(&self) -> Option<&'static ActionSpec> {
        find_action(self.group, &self.name)
    }

    /// Số đã chọn, luôn nằm trong khoảng cho phép.
    pub fn number(&self) -> u32 {
        let params = self.spec().map_or(&[][..], |spec| spec.params);
        let range = params.iter().find_map(|param| match param {
            ActionParam::Number { min, max, usual } => Some((*min, *max, *usual)),
            _ => None,
        });
        let (min, max, usual) = range.unwrap_or((0, u32::MAX, 0));
        self.number.unwrap_or(usual).clamp(min, max)
    }

    /// Còn thiếu tham số bắt buộc.
    pub fn incomplete(&self) -> bool {
        let Some(spec) = self.spec() else { return true };
        spec.params.iter().any(|param| match param {
            ActionParam::Input => self.input.is_none(),
            ActionParam::Bus => self.bus.is_none(),
            _ => false,
        })
    }
}

pub fn find_action(group: ActionGroup, name: &str) -> Option<&'static ActionSpec> {
    ACTIONS.iter().find(|a| a.group == group && a.name == name)
}

macro_rules! actions {
    ($($group:ident { $($kind:ident { $($name:literal [$($param:tt)*])* })* })*) => {
        pub const ACTIONS: &[ActionSpec] = &[$($($(ActionSpec {
            group: ActionGroup::$group,
            name: $name,
            kind: ActionKind::$kind,
            params: actions!(@ $($param)*),
        }),*),*),*];
    };
    (@) => { &[] };
    (@ input) => { &[ActionParam::Input] };
    (@ input effect) => { &[ActionParam::Input, ActionParam::Effect] };
    (@ bus) => { &[ActionParam::Bus] };
    (@ camera) => { &[ActionParam::Camera] };
    (@ $min:literal to $max:literal usual $usual:literal) => {
        &[ActionParam::Number { min: $min, max: $max, usual: $usual }]
    };
    (@ $min:literal to $max:literal usual $usual:literal camera) => {
        &[ActionParam::Number { min: $min, max: $max, usual: $usual }, ActionParam::Camera]
    };
}

actions! {
    Plan {
        Trigger {
            "toggle" [] "play" [] "pause" [] "stop" [] "next" [] "prev" []
            "cue" [1 to 999 usual 1] "go" [] "waittoggle" [] "restartinputs" []
        }
    }
    Audio {
        Level { "master" [] "bus" [bus] "input" [input] }
        Trigger { "mastermute" [] "busmute" [bus] "inputmute" [input] }
    }
    Vmix {
        Trigger {
            "totrans" [input effect] "preview" [input] "cut" [] "cutdirect" [input] "fade" []
            "transition" [1 to 4 usual 1] "stinger" [1 to 8 usual 1] "ftb" [] "quickplay" [input]
            "overlay" [1 to 8 usual 1] "overlayoff" [1 to 8 usual 1] "overlayalloff" []
            "rec" [] "stream" [] "external" [] "multicorder" []
        }
    }
    Replay {
        Trigger {
            "camera" [1 to 16 usual 1] "speedset" [5 to 100 usual 50] "speedup" [] "speeddown" []
            "markin" [] "markout" [] "markinout" [1 to 120 usual 10] "markcancel" []
            "chana" [] "chanb" [] "chanab" [] "swap" [] "golive" [] "now" []
            "play" [] "pause" [] "forward" [] "backward" []
            "ff" [1 to 30 usual 5] "rew" [1 to 30 usual 5] "framefwd" [] "frameback" []
            "next" [] "prev" [] "playsel" [] "playselout" [] "playlastout" []
            "updspeed" [] "quad" [] "rec" [] "stop" []
        }
        Level { "speed" [] }
        Axis { "shuttle" [] }
        Steps { "jog" [] }
    }
    Ptz {
        Axis { "pan" [camera] "tilt" [camera] "zoom" [camera] }
        Hold {
            "left" [camera] "right" [camera] "up" [camera] "down" [camera]
            "zoomin" [camera] "zoomout" [camera]
        }
        Level { "speed" [camera] }
        Trigger {
            "home" [camera] "preset" [1 to 8 usual 1 camera] "store" [1 to 8 usual 1 camera]
            "camprev" [] "camnext" [] "track" [camera]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Đủ danh sách ở mục 14.5.
    #[test]
    fn the_catalog_covers_the_specification() {
        let spec = [
            (
                ActionGroup::Plan,
                "toggle play pause stop next prev cue go waittoggle restartinputs",
            ),
            (
                ActionGroup::Audio,
                "master bus input mastermute busmute inputmute",
            ),
            (
                ActionGroup::Vmix,
                "totrans preview cut cutdirect fade transition stinger ftb quickplay overlay \
                 overlayoff overlayalloff rec stream external multicorder",
            ),
            (
                ActionGroup::Replay,
                "camera speed speedset speedup speeddown shuttle jog markin markout markinout \
                 markcancel chana chanb chanab swap golive now play pause forward backward ff rew \
                 framefwd frameback next prev playsel playselout playlastout updspeed quad rec stop",
            ),
            (
                ActionGroup::Ptz,
                "pan tilt zoom speed left right up down zoomin zoomout home preset store camprev \
                 camnext track",
            ),
        ];
        let mut count = 0;
        for (group, names) in spec {
            for name in names.split_whitespace() {
                assert!(find_action(group, name).is_some(), "{group:?} {name}");
                count += 1;
            }
        }
        assert_eq!(ACTIONS.len(), count);
    }

    #[test]
    fn numbers_stay_in_range() {
        let mut preset = Action::new(ActionGroup::Ptz, "preset");
        assert_eq!(preset.number(), 1);
        preset.number = Some(99);
        assert_eq!(preset.number(), 8);
        assert!(Action::new(ActionGroup::Audio, "bus").incomplete());
        assert!(Action::new(ActionGroup::Ptz, "khong-co").incomplete());
        assert!(!Action::new(ActionGroup::Ptz, "track").incomplete());
        assert!(!preset.incomplete());
    }
}
