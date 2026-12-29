//! Bàn mixer: Master, bus, input và nhóm âm lượng (F-19).

use std::collections::HashMap;

use domain::{InputRef, MixerSetup, VolumeGroup};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    Outcome, Player, Problem,
    commands::same_input,
    faders::{Faders, Target},
    player::Shared,
};

/// Một dải trên mixer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Strip {
    /// `M` là Master.
    Bus {
        bus: char,
    },
    Input {
        key: String,
    },
    /// Nhóm âm lượng trong kế hoạch đang mở.
    Group {
        id: String,
    },
}

/// Phần của mixer do app giữ. Mức và mute nằm trong `VmixState`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct MixerView {
    /// Các dải app đang tắt, theo mã `bus:A` hoặc `input:<khóa>`. Bật lại thì về đúng mức cũ.
    pub off: Vec<String>,
    /// Lần đặt mức gần nhất không tới được vMix.
    pub problem: Option<Problem>,
}

/// Cân bằng giữa các thành viên trong lúc kéo fader của nhóm.
#[derive(Default)]
pub(crate) struct Balance(HashMap<String, Scale>);

struct Scale {
    /// Mức lúc bắt đầu kéo. Luôn tính từ đây, nên kéo xuống 0 rồi lên lại vẫn giữ cân bằng.
    from: Vec<u8>,
    /// Những gì nhóm vừa đặt. Khác đi là có người chỉnh riêng một thành viên.
    set: Vec<u8>,
}

/// Mức mới của từng thành viên khi fader chung ở `level`. Fader chung là mức của thành viên to
/// nhất. Thang fader là lũy thừa bậc bốn của biên độ, nên nhân cùng một tỷ lệ là cộng cùng một
/// số dB, đúng như một fader VCA.
fn scale(from: &[u8], level: u8) -> Vec<u8> {
    match from.iter().copied().max().unwrap_or(0) {
        0 => vec![level; from.len()],
        top => from
            .iter()
            .map(|own| {
                let new = f64::from(*own) * f64::from(level) / f64::from(top);
                new.round().min(100.0) as u8
            })
            .collect(),
    }
}

impl Balance {
    fn levels(&mut self, group: &str, now: Vec<u8>, level: u8) -> Vec<u8> {
        let kept = self.0.get(group).filter(|s| s.set == now);
        let from = kept.map_or(now, |scale| scale.from.clone());
        let set = scale(&from, level);
        let next = Scale {
            from,
            set: set.clone(),
        };
        self.0.insert(group.to_owned(), next);
        set
    }
}

impl Player {
    pub fn mixer(&self) -> MixerView {
        self.0.mixer.borrow().clone()
    }

    pub fn mixer_changes(&self) -> tokio::sync::watch::Receiver<MixerView> {
        self.0.mixer.subscribe()
    }

    /// Kéo fader tới `level` (0–100). Gọi dồn dập bao nhiêu cũng được: mỗi fader gửi nhiều nhất
    /// một lệnh mỗi 80 ms và giá trị cuối luôn được gửi (FR-40).
    pub fn set_level(&self, strip: &Strip, level: u8) -> Result<(), Problem> {
        let level = level.min(100);
        let faders = &self.0.faders;
        let targets = self.0.targets(strip)?;
        if let Strip::Group { id } = strip {
            let now: Vec<_> = targets.iter().map(|t| wanted(faders, t)).collect();
            let all_off = targets.iter().all(|t| faders.remembered(t).is_some());
            let levels = self.0.balance().levels(id, now, level);
            for (target, level) in targets.iter().zip(levels) {
                // Thành viên đang tắt riêng thì vẫn tắt, chỉ mức sẽ trả lại đổi theo nhóm.
                if faders.remembered(target).is_some() && !all_off {
                    faders.remember(target, level);
                } else {
                    faders.set(target, level, 0, self.1);
                }
            }
        } else {
            for target in &targets {
                faders.set(target, level, 0, self.1);
            }
        }
        self.0.show_mixer(None);
        Ok(())
    }

    /// Tăng hoặc giảm từ mức hiện tại, cho núm xoay.
    pub fn step_level(&self, strip: &Strip, by: i32) -> Result<(), Problem> {
        let _turn = self.0.steps.lock().unwrap();
        let level = i32::from(self.level(strip)?) + by;
        self.set_level(strip, level.clamp(0, 100) as u8)
    }

    /// Mức hiện tại của một dải, tính cả lần kéo vừa xong mà vMix chưa kịp báo lại.
    pub fn level(&self, strip: &Strip) -> Result<u8, Problem> {
        let faders = &self.0.faders;
        let targets = self.0.targets(strip)?;
        let levels = targets.iter().filter_map(|t| faders.level(t));
        Ok(levels.max().unwrap_or(0))
    }

    /// Dải này đang bị app tắt.
    pub fn is_off(&self, strip: &Strip) -> bool {
        let faders = &self.0.faders;
        let targets = self.0.targets(strip).unwrap_or_default();
        !targets.is_empty() && targets.iter().all(|t| faders.remembered(t).is_some())
    }

    /// Tắt là đưa mức về 0, bật là trả lại mức đã nhớ. Khác với mute của vMix (FR-42).
    pub fn set_audible(&self, strip: &Strip, on: bool) -> Result<(), Problem> {
        let faders = &self.0.faders;
        let targets = self.0.targets(strip)?;
        let setup = self.0.live().plan().map(|plan| plan.mixer.clone());
        let ms = setup.unwrap_or_default().fade_ms;
        let mut any = false;
        for target in &targets {
            any |= match on {
                true => faders.turn_on(target, ms, self.1),
                false => faders.turn_off(target, ms, self.1),
            };
        }
        self.0.show_mixer(None);
        // Tắt một dải đang ở 0 sẵn thì không cần làm gì. Bật mà không có mức để trả thì phải
        // nói, vì tự chọn một mức có thể làm loa hú.
        let silent = || targets.iter().all(|t| faders.level(t) == Some(0));
        if on && !any && silent() {
            return Err(Outcome::NoLevel.into());
        }
        Ok(())
    }
}

/// Mức của một thành viên, tính cả khi nó đang tắt.
fn wanted(faders: &Faders, target: &Target) -> u8 {
    let remembered = faders.remembered(target);
    remembered.or_else(|| faders.level(target)).unwrap_or(0)
}

impl From<Outcome> for Problem {
    fn from(outcome: Outcome) -> Self {
        Self {
            outcome,
            detail: String::new(),
        }
    }
}

impl Shared {
    /// Các fader trong vMix ứng với một dải. Lỗi nếu vMix không có fader nào như vậy, hoặc lúc
    /// này không gửi được lệnh.
    fn targets(&self, strip: &Strip) -> Result<Vec<Target>, Problem> {
        self.gate.open().map_err(crate::commands::blocked)?;
        let group: Option<VolumeGroup> = match strip {
            Strip::Group { id } => {
                let plan = self.live().plan();
                let setup: MixerSetup = plan.map(|p| p.mixer.clone()).unwrap_or_default();
                setup.groups.into_iter().find(|g| g.id == *id)
            }
            _ => None,
        };
        let found = self.gate.vmix(|vmix| {
            let input = |wanted: &InputRef| {
                let mut inputs = vmix.inputs.iter();
                let input = inputs.find(|i| same_input(i, wanted) && i.volume.is_some());
                input.map(|i| Target::Input(i.key.clone()))
            };
            match strip {
                Strip::Bus { bus } => {
                    let known = vmix.buses.iter().any(|b| b.bus == *bus);
                    known.then_some(Target::Bus(*bus)).into_iter().collect()
                }
                Strip::Input { key } => {
                    let wanted = InputRef {
                        key: key.clone(),
                        ..Default::default()
                    };
                    let known = !key.is_empty();
                    known
                        .then(|| input(&wanted))
                        .flatten()
                        .into_iter()
                        .collect()
                }
                Strip::Group { .. } => {
                    let members = group.iter().flat_map(|g| &g.members);
                    members.filter_map(input).collect::<Vec<_>>()
                }
            }
        });
        match found {
            Some(targets) if !targets.is_empty() => Ok(targets),
            _ => Err(Outcome::MissingInput.into()),
        }
    }

    /// Báo cho giao diện các dải đang tắt và lỗi gần nhất.
    pub(crate) fn show_mixer(&self, problem: Option<Problem>) {
        let next = MixerView {
            off: self.faders.off(),
            problem,
        };
        self.mixer.send_if_modified(|current| {
            let changed = *current != next;
            if changed {
                *current = next;
            }
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_keeps_its_balance() {
        let mut balance = Balance::default();
        assert_eq!(balance.levels("n", vec![80, 40, 0], 40), [40, 20, 0]);
        // Xuống 0 rồi lên lại vẫn đúng tỷ lệ ban đầu.
        assert_eq!(balance.levels("n", vec![40, 20, 0], 0), [0, 0, 0]);
        assert_eq!(balance.levels("n", vec![0, 0, 0], 100), [100, 50, 0]);
        // Có người chỉnh riêng một thành viên thì lấy cân bằng mới.
        assert_eq!(balance.levels("n", vec![100, 100, 0], 50), [50, 50, 0]);
        // Cả nhóm im thì mọi thành viên cùng lên.
        assert_eq!(balance.levels("khác", vec![0, 0], 30), [30, 30]);
    }
}
