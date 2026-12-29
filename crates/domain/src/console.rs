//! Cách bày bàn điều khiển, lưu cùng kế hoạch: nhóm âm lượng, fader được ghim và bàn replay.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{InputRef, new_id};

const MAX_NAME: usize = 50;
/// vMix 30 ghi được nhiều nhất chừng này camera replay.
pub const REPLAY_CAMERAS: u8 = 16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct MixerSetup {
    pub groups: Vec<VolumeGroup>,
    /// Các dải luôn nằm đầu bảng, theo mã `bus:A`, `input:<khóa>` hoặc `group:<mã>`.
    pub pins: Vec<String>,
    /// Tắt và bật một dải thì đổi mức trong bao lâu.
    pub fade_ms: u32,
}

impl Default for MixerSetup {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            pins: Vec::new(),
            fade_ms: 300,
        }
    }
}

/// Nhóm âm lượng (FR-41). Thành viên theo khóa GUID, nên đổi thứ tự trong vMix vẫn đúng.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct VolumeGroup {
    pub id: String,
    pub name: String,
    pub members: Vec<InputRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ReplaySetup {
    /// Số camera hiện trên bảng. vMix không cho biết đã gán bao nhiêu camera.
    pub cameras: u8,
    /// Tên riêng của từng camera, theo số từ 1. Khóa là chữ, vì serde không đọc được khóa số
    /// bên trong `PlanEdit`.
    pub names: BTreeMap<String, String>,
    pub times: ReplayTimes,
}

impl Default for ReplaySetup {
    fn default() -> Self {
        Self {
            cameras: 4,
            names: BTreeMap::new(),
            times: ReplayTimes::default(),
        }
    }
}

/// Bộ ba mốc thời gian của replay nhanh (UC-13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReplayTimes {
    /// 5, 10, 20 giây.
    #[default]
    Standard,
    /// 10, 20, 30 giây.
    Long,
    /// 3, 5, 10 giây.
    Quick,
}

fn short(text: &str) -> String {
    text.trim().chars().take(MAX_NAME).collect()
}

impl MixerSetup {
    pub(crate) fn tidy(mut self) -> Self {
        for group in &mut self.groups {
            group.name = short(&group.name);
            if group.id.is_empty() {
                group.id = new_id();
            }
            let mut seen = Vec::new();
            group.members.retain(|member| {
                let new = !seen.iter().any(|other: &InputRef| other.same(member));
                if new {
                    seen.push(member.clone());
                }
                new
            });
        }
        self.groups.retain(|group| !group.name.is_empty());
        let mut seen = std::collections::BTreeSet::new();
        self.pins.retain(|pin| seen.insert(pin.clone()));
        self.fade_ms = self.fade_ms.min(10_000);
        self
    }
}

impl ReplaySetup {
    pub(crate) fn tidy(mut self) -> Self {
        self.cameras = self.cameras.clamp(1, REPLAY_CAMERAS);
        self.names = std::mem::take(&mut self.names)
            .into_iter()
            .filter_map(|(number, name)| {
                let number: u8 = number.trim().parse().ok()?;
                let name = short(&name);
                let valid = (1..=REPLAY_CAMERAS).contains(&number) && !name.is_empty();
                valid.then(|| (number.to_string(), name))
            })
            .collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Plan, PlanEdit};

    fn input(key: &str) -> InputRef {
        InputRef {
            key: key.into(),
            ..Default::default()
        }
    }

    #[test]
    fn tidies_what_the_user_typed() {
        let mixer = MixerSetup {
            groups: vec![
                VolumeGroup {
                    id: String::new(),
                    name: "  Khách mời ".into(),
                    members: vec![input("a"), input("b"), input("a")],
                },
                VolumeGroup::default(),
            ],
            pins: vec!["bus:M".into(), "input:a".into(), "bus:M".into()],
            fade_ms: 99_999,
        };
        let edit = r#"{"type":"setReplay","replay":{"cameras":40,"times":"quick",
            "names":{"1":" Khung thành ","2":" ","17":"x"}}}"#;
        let plan = Plan::new("Thử");
        let plan = plan.apply(PlanEdit::SetMixer { mixer }).unwrap();
        let plan = plan.apply(serde_json::from_str(edit).unwrap()).unwrap();
        let [group] = &plan.mixer.groups[..] else {
            panic!("nhóm không tên phải bị bỏ")
        };
        assert_eq!((group.name.as_str(), group.members.len()), ("Khách mời", 2));
        assert!(!group.id.is_empty());
        assert_eq!(plan.mixer.pins, ["bus:M", "input:a"]);
        assert_eq!(plan.mixer.fade_ms, 10_000);
        assert_eq!(plan.replay.cameras, 16);
        assert_eq!(plan.replay.names["1"], "Khung thành");
        assert_eq!(plan.replay.names.len(), 1);
        // Lưu rồi mở lại vẫn nguyên, và file cũ không có hai phần này vẫn đọc được.
        let text = serde_json::to_string(&plan).unwrap();
        assert_eq!(serde_json::from_str::<Plan>(&text).unwrap(), plan);
        let old: Plan = serde_json::from_str(r#"{"name":"Cũ"}"#).unwrap();
        assert_eq!((old.mixer.fade_ms, old.replay.cameras), (300, 4));
    }
}
