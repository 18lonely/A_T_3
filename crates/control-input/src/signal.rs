use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceKind {
    Midi,
    Joystick,
}

/// Một thiết bị, nhận theo tên vì Windows đánh số lại mỗi lần cắm.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Device {
    pub kind: DeviceKind,
    pub name: String,
}

/// Nút, phím, cần hay núm nào trên thiết bị.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum Control {
    /// Kênh MIDI 1–16.
    Note {
        channel: u8,
        number: u8,
    },
    Cc {
        channel: u8,
        number: u8,
    },
    Pitch {
        channel: u8,
    },
    Program {
        channel: u8,
        number: u8,
    },
    /// Mã do Windows đặt, cố định với từng loại tay cầm.
    Button {
        code: u32,
    },
    Axis {
        code: u32,
    },
}

/// Địa chỉ đầy đủ của một tín hiệu.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SignalRef {
    pub device: Device,
    pub control: Control,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
#[ts(export, rename = "SignalValue")]
pub enum Value {
    Press,
    Release,
    /// Núm, fader hoặc pitch bend: 0–1.
    Level(f32),
    /// Cần: −1 đến 1, đứng yên là 0.
    Axis(f32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Signal {
    #[serde(flatten)]
    pub from: SignalRef,
    pub value: Value,
}

/// Đọc một bản tin MIDI 1.0. `None` với những gì app không dùng, ví dụ đồng hồ và SysEx.
pub fn read_midi(message: &[u8]) -> Option<(Control, Value)> {
    let (status, data) = message.split_first()?;
    let channel = (status & 0x0f) + 1;
    let seven = |index: usize| data.get(index).copied().filter(|byte| *byte < 0x80);
    let number = seven(0)?;
    Some(match status & 0xf0 {
        0x80 => {
            seven(1)?;
            (Control::Note { channel, number }, Value::Release)
        }
        // Note On với lực 0 là nhấc phím.
        0x90 => {
            let value = match seven(1)? {
                0 => Value::Release,
                _ => Value::Press,
            };
            (Control::Note { channel, number }, value)
        }
        0xb0 => {
            let level = f32::from(seven(1)?) / 127.0;
            (Control::Cc { channel, number }, Value::Level(level))
        }
        0xc0 => (Control::Program { channel, number }, Value::Press),
        0xe0 => {
            // Bảy bit thấp đi trước.
            let bend = u16::from(number) | u16::from(seven(1)?) << 7;
            let level = f32::from(bend) / 16383.0;
            (Control::Pitch { channel }, Value::Level(level))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_midi_messages() {
        let note = Control::Note {
            channel: 1,
            number: 60,
        };
        assert_eq!(read_midi(&[0x90, 60, 100]), Some((note, Value::Press)));
        assert_eq!(read_midi(&[0x90, 60, 0]), Some((note, Value::Release)));
        assert_eq!(read_midi(&[0x80, 60, 64]), Some((note, Value::Release)));
        let knob = Control::Cc {
            channel: 16,
            number: 7,
        };
        assert_eq!(read_midi(&[0xbf, 7, 127]), Some((knob, Value::Level(1.0))));
        let pitch = Control::Pitch { channel: 2 };
        let bend = |bytes: &[u8]| match read_midi(bytes) {
            Some((control, Value::Level(level))) if control == pitch => level,
            other => panic!("{other:?}"),
        };
        assert_eq!(bend(&[0xe1, 0, 0]), 0.0);
        assert_eq!(bend(&[0xe1, 0x7f, 0x7f]), 1.0);
        assert!((bend(&[0xe1, 0, 0x40]) - 0.5).abs() < 0.001);
        for other in [
            &[][..],
            &[0xf8],
            &[0xf0, 1, 2],
            &[0x90, 60],
            &[0x90, 200, 1],
        ] {
            assert_eq!(read_midi(other), None, "{other:?}");
        }
    }
}
