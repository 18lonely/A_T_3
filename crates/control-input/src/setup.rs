use std::collections::BTreeSet;

use domain::new_id;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Action, ActionKind, SignalRef};

/// Núm xoay gửi vị trí hay gửi bước. Có ba cách viết bước, tùy hãng.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SignalMode {
    #[default]
    Absolute,
    /// Tới là 1, 2, 3…, lùi là 127, 126, 125…
    Twos,
    /// Tới là 65, 66…, lùi là 63, 62…
    Offset,
    /// Tới là 1, 2…, lùi là 65, 66…
    Sign,
}

impl SignalMode {
    /// Số bước trong một tin, `None` khi núm gửi vị trí.
    pub(crate) fn steps(self, level: f32) -> Option<i32> {
        let raw = (level * 127.0).round() as i32;
        match self {
            Self::Absolute => None,
            Self::Twos if raw >= 64 => Some(raw - 128),
            Self::Twos => Some(raw),
            Self::Offset => Some(raw - 64),
            Self::Sign if raw > 64 => Some(64 - raw),
            Self::Sign => Some(raw % 64),
        }
    }
}

/// Một phép gán: tín hiệu nào làm việc gì.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Assignment {
    #[serde(default)]
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// `None` là chưa học tín hiệu.
    #[serde(default)]
    pub signal: Option<SignalRef>,
    pub action: Action,
    #[serde(default)]
    pub mode: SignalMode,
    /// Độ nhạy, 0,1–5.
    #[serde(default = "one")]
    pub sensitivity: f32,
    /// Đảo chiều.
    #[serde(default)]
    pub invert: bool,
}

fn yes() -> bool {
    true
}
fn one() -> f32 {
    1.0
}

/// Toàn bộ `midi.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct ControlSetup {
    /// Mở các bàn MIDI đang cắm. Mặc định tắt, vì Windows thường chỉ cho một chương trình mở.
    pub midi: bool,
    pub joystick: bool,
    pub assignments: Vec<Assignment>,
}

/// Vì sao không nhập được file phép gán.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ControlFileError {
    /// Không phải file phép gán, hoặc đã hỏng.
    NotAssignments,
    /// Do bản mới hơn xuất ra.
    Newer,
}

/// Dấu nhận ra file do app xuất.
const MARK: &str = "recmedia-assignments";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct File {
    kind: String,
    format: u32,
    assignments: Vec<Assignment>,
}

impl Assignment {
    fn tidy(&mut self) {
        self.sensitivity = match self.sensitivity.is_finite() {
            true => self.sensitivity.clamp(0.1, 5.0),
            false => 1.0,
        };
    }

    fn same_job(&self, other: &Self) -> bool {
        self.signal == other.signal && self.action == other.action && self.invert == other.invert
    }
}

impl ControlSetup {
    pub fn tidy(mut self) -> Self {
        let mut seen = BTreeSet::new();
        for assignment in &mut self.assignments {
            assignment.tidy();
            if assignment.id.is_empty() || !seen.insert(assignment.id.clone()) {
                assignment.id = new_id();
                seen.insert(assignment.id.clone());
            }
        }
        self
    }

    /// Các phép gán đang bật mà trùng tín hiệu (UC-16). Hai nửa của một cần thì không tính.
    pub fn conflicts(&self) -> Vec<String> {
        let half = |a: &Assignment| {
            let axis = matches!(
                a.signal,
                Some(SignalRef {
                    control: crate::Control::Axis { .. },
                    ..
                })
            );
            let kind = a.action.spec().map(|spec| spec.kind);
            let one_side = matches!(kind, Some(ActionKind::Trigger | ActionKind::Hold));
            (axis && one_side).then_some(a.invert)
        };
        let clash = |a: &Assignment, b: &Assignment| {
            let sides = match (half(a), half(b)) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            };
            a.id != b.id && a.enabled && b.enabled && a.signal == b.signal && sides
        };
        let list = self.assignments.iter().filter(|a| a.signal.is_some());
        list.filter(|a| self.assignments.iter().any(|b| clash(a, b)))
            .map(|a| a.id.clone())
            .collect()
    }

    pub fn export(&self) -> Vec<u8> {
        let file = File {
            kind: MARK.into(),
            format: FORMAT,
            assignments: self.assignments.clone(),
        };
        serde_json::to_vec_pretty(&file).unwrap_or_default()
    }

    /// Thêm các phép gán trong file vào danh sách, bỏ qua cái đã có. Trả về số đã thêm.
    pub fn import(&mut self, bytes: &[u8]) -> Result<usize, ControlFileError> {
        #[derive(Deserialize)]
        struct Header {
            kind: String,
            format: u32,
        }
        let bad = |_| ControlFileError::NotAssignments;
        let header: Header = serde_json::from_slice(bytes).map_err(bad)?;
        if header.kind != MARK {
            return Err(ControlFileError::NotAssignments);
        }
        if header.format > FORMAT {
            return Err(ControlFileError::Newer);
        }
        let file: File = serde_json::from_slice(bytes).map_err(bad)?;
        let mut added = 0;
        for mut assignment in file.assignments {
            assignment.tidy();
            if self.assignments.iter().any(|old| old.same_job(&assignment)) {
                continue;
            }
            assignment.id = new_id();
            self.assignments.push(assignment);
            added += 1;
        }
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionGroup, Control, Device, DeviceKind};

    fn on(control: Control, name: &str) -> Assignment {
        Assignment {
            id: name.into(),
            enabled: true,
            signal: Some(SignalRef {
                device: Device {
                    kind: DeviceKind::Joystick,
                    name: "Tay cầm".into(),
                },
                control,
            }),
            action: Action::new(ActionGroup::Ptz, name),
            mode: SignalMode::Absolute,
            sensitivity: 1.0,
            invert: false,
        }
    }

    #[test]
    fn relative_encoders_come_in_three_dialects() {
        let steps = |mode: SignalMode, raw: u8| mode.steps(f32::from(raw) / 127.0);
        use SignalMode::*;
        for (mode, raw, wanted) in [
            (Absolute, 64, None),
            (Twos, 1, Some(1)),
            (Twos, 127, Some(-1)),
            (Twos, 3, Some(3)),
            (Twos, 125, Some(-3)),
            (Offset, 65, Some(1)),
            (Offset, 63, Some(-1)),
            (Sign, 1, Some(1)),
            (Sign, 65, Some(-1)),
            (Sign, 67, Some(-3)),
            (Sign, 0, Some(0)),
        ] {
            assert_eq!(steps(mode, raw), wanted, "{mode:?} {raw}");
        }
    }

    #[test]
    fn warns_about_two_actions_on_one_signal() {
        let left = Control::Axis { code: 1 };
        let right = Control::Axis { code: 2 };
        let mut setup = ControlSetup {
            assignments: vec![on(left, "pan"), on(right, "zoom")],
            ..Default::default()
        };
        assert!(setup.conflicts().is_empty());
        setup.assignments.push(on(left, "tilt"));
        assert_eq!(setup.conflicts(), ["pan", "tilt"]);
        setup.assignments[2].enabled = false;
        assert!(setup.conflicts().is_empty());
        // Đẩy cần lên và kéo cần xuống là hai việc khác nhau.
        let back = Assignment {
            invert: true,
            ..on(left, "camprev")
        };
        setup.assignments = vec![on(left, "camnext"), back];
        assert!(setup.conflicts().is_empty());
    }

    #[test]
    fn exports_and_imports_without_duplicates() {
        let setup = ControlSetup {
            midi: true,
            assignments: vec![on(Control::Button { code: 3 }, "home")],
            ..Default::default()
        };
        let bytes = setup.export();
        let mut other = ControlSetup::default();
        assert_eq!(other.import(&bytes), Ok(1));
        assert_eq!(other.import(&bytes), Ok(0));
        assert!(!other.midi, "nhập phép gán không tự mở thiết bị");
        assert_eq!(other.assignments[0].action.name, "home");
        for bad in [&b"{"[..], b"{\"kind\":\"khac\",\"format\":1}", b""] {
            assert_eq!(other.import(bad), Err(ControlFileError::NotAssignments));
        }
        let newer = br#"{"kind":"recmedia-assignments","format":9,"moi":1}"#;
        assert_eq!(other.import(newer), Err(ControlFileError::Newer));
    }
}
