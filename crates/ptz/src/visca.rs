//! Gói VISCA. Byte lấy từ tài liệu công khai:
//!
//! * Sony, *VISCA Command List*, BRC-X400/SRG-X400, mã E-042-100-13, bản 2.10: khung 8 byte của
//!   VISCA over IP (trang 9–13), lệnh pan/tilt, zoom, focus, preset, đèn tally đỏ.
//! * Sony, *ILME-FR7 VISCA Command List*: đèn tally xanh lá.
//! * PTZOptics, *VISCA over IP*, bản 1.2 tháng 7/2019: cùng bộ lệnh, gửi trần không có khung.

/// Tốc độ pan cao nhất theo cả hai tài liệu.
const PAN_TOP: i8 = 0x18;
/// Sony nhận tới 0x17, PTZOptics và Avonic chỉ tới 0x14. Dùng mức mọi camera đều nhận.
const TILT_TOP: i8 = 0x14;
/// Zoom và focus có tám nấc, viết là 0–7.
const LENS_TOP: i8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lamp {
    /// Program.
    Red,
    /// Preview. Chỉ một số camera có đèn này.
    Green,
}

/// Một lệnh. Số dương là sang phải, lên trên, zoom vào, lấy nét xa. 0 là dừng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    PanTilt {
        pan: i8,
        tilt: i8,
    },
    Zoom(i8),
    Focus(i8),
    FocusAuto,
    FocusManual,
    Home,
    /// Số của preset trong bộ nhớ camera, tính từ 0.
    Recall(u8),
    Store(u8),
    Tally {
        lamp: Lamp,
        on: bool,
    },
    /// Hỏi phiên bản, chỉ để biết camera còn trả lời.
    Version,
}

impl Command {
    pub const PAN_TOP: i8 = PAN_TOP;
    pub const TILT_TOP: i8 = TILT_TOP;
    pub const LENS_TOP: i8 = LENS_TOP;

    /// Gói VISCA gửi tới camera số `address`, 1–7.
    pub fn packet(self, address: u8) -> Vec<u8> {
        let head = 0x80 | address.clamp(1, 7);
        let on = |on: bool| if on { 0x02 } else { 0x03 };
        let mut packet = vec![head];
        packet.extend_from_slice(&match self {
            Self::PanTilt { pan, tilt } => {
                let way = |value: i8, less: u8, more: u8| match value {
                    0 => 0x03,
                    v if v < 0 => less,
                    _ => more,
                };
                // Dừng thì tốc độ không có nghĩa, nhưng 0 là ngoài khoảng cho phép.
                let speed = |value: i8, top: i8| match value.unsigned_abs() {
                    0 => 1,
                    v => v.min(top.unsigned_abs()),
                };
                vec![
                    0x01,
                    0x06,
                    0x01,
                    speed(pan, PAN_TOP),
                    speed(tilt, TILT_TOP),
                    way(pan, 0x01, 0x02),
                    way(tilt, 0x02, 0x01),
                ]
            }
            Self::Zoom(speed) => vec![0x01, 0x04, 0x07, lens(speed)],
            Self::Focus(speed) => vec![0x01, 0x04, 0x08, lens(speed)],
            Self::FocusAuto => vec![0x01, 0x04, 0x38, 0x02],
            Self::FocusManual => vec![0x01, 0x04, 0x38, 0x03],
            Self::Home => vec![0x01, 0x06, 0x04],
            Self::Store(number) => vec![0x01, 0x04, 0x3f, 0x01, number & 0x7f],
            Self::Recall(number) => vec![0x01, 0x04, 0x3f, 0x02, number & 0x7f],
            Self::Tally {
                lamp: Lamp::Red,
                on: lit,
            } => vec![0x01, 0x7e, 0x01, 0x0a, 0x00, on(lit)],
            Self::Tally {
                lamp: Lamp::Green,
                on: lit,
            } => vec![0x01, 0x7e, 0x04, 0x1a, 0x00, on(lit)],
            Self::Version => vec![0x09, 0x00, 0x02],
        });
        packet.push(0xff);
        packet
    }

    /// Lệnh dừng một chuyển động. Gửi bao nhiêu lần cũng như một.
    pub fn is_stop(self) -> bool {
        matches!(
            self,
            Self::PanTilt { pan: 0, tilt: 0 } | Self::Zoom(0) | Self::Focus(0)
        )
    }

    pub fn is_inquiry(self) -> bool {
        self == Self::Version
    }
}

/// `2p` là zoom vào hoặc nét xa, `3p` là ngược lại, `00` là dừng.
fn lens(speed: i8) -> u8 {
    let step = speed.unsigned_abs().min(LENS_TOP.unsigned_abs());
    match speed {
        0 => 0x00,
        v if v > 0 => 0x20 | (step - 1),
        _ => 0x30 | (step - 1),
    }
}

/// Loại nội dung trong khung của Sony.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameKind {
    Command,
    Inquiry,
    Reply,
    Control,
    ControlReply,
}

impl FrameKind {
    fn bytes(self) -> [u8; 2] {
        match self {
            Self::Command => [0x01, 0x00],
            Self::Inquiry => [0x01, 0x10],
            Self::Reply => [0x01, 0x11],
            Self::Control => [0x02, 0x00],
            Self::ControlReply => [0x02, 0x01],
        }
    }
}

/// Đặt gói vào khung VISCA over IP: loại, độ dài, số thứ tự, đều theo thứ tự byte lớn trước.
pub fn wrap_sony(kind: FrameKind, sequence: u32, payload: &[u8]) -> Vec<u8> {
    let mut frame = kind.bytes().to_vec();
    frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    frame.extend_from_slice(&sequence.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// Lệnh đặt lại số thứ tự về 0, gửi khi vừa nối.
pub fn reset() -> Vec<u8> {
    wrap_sony(FrameKind::Control, 0, &[0x01])
}

/// Mở khung. `None` nếu không phải khung hợp lệ.
pub fn read_sony(frame: &[u8]) -> Option<(FrameKind, u32, &[u8])> {
    let (head, payload) = frame.split_at_checked(8)?;
    let kinds = [
        FrameKind::Command,
        FrameKind::Inquiry,
        FrameKind::Reply,
        FrameKind::Control,
        FrameKind::ControlReply,
    ];
    let kind = kinds.into_iter().find(|k| k.bytes() == head[..2])?;
    let length = u16::from_be_bytes([head[2], head[3]]);
    let sequence = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
    (payload.len() == usize::from(length)).then_some((kind, sequence, payload))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViscaError {
    /// Camera không hiểu lệnh.
    Syntax,
    /// Camera đang bận hai lệnh, lệnh này bị bỏ.
    BufferFull,
    Canceled,
    NoSocket,
    /// Hiểu nhưng lúc này không làm được.
    NotExecutable,
    Other(u8),
}

/// Trả lời của camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Đã nhận lệnh.
    Ack,
    /// Đã làm xong lệnh.
    Done,
    /// Trả lời một câu hỏi.
    Answer,
    Failed(ViscaError),
}

impl Reply {
    /// Đọc một gói trả lời, kết thúc bằng `FF`.
    pub fn read(packet: &[u8]) -> Option<Self> {
        let [head, kind, rest @ ..] = packet else {
            return None;
        };
        if head & 0x8f != 0x80 || head & 0x70 == 0 && *head != 0x80 || packet.last() != Some(&0xff)
        {
            return None;
        }
        match (kind & 0xf0, rest) {
            (0x40, [0xff]) => Some(Self::Ack),
            (0x50, [0xff]) => Some(Self::Done),
            (0x50, _) => Some(Self::Answer),
            (0x60, [code, 0xff]) => Some(Self::Failed(match code {
                0x02 => ViscaError::Syntax,
                0x03 => ViscaError::BufferFull,
                0x04 => ViscaError::Canceled,
                0x05 => ViscaError::NoSocket,
                0x41 => ViscaError::NotExecutable,
                other => ViscaError::Other(*other),
            })),
            _ => None,
        }
    }
}

/// TCP không giữ ranh giới gói, nên phải tự cắt ở mỗi `FF`.
#[derive(Default)]
pub struct Splitter(Vec<u8>);

impl Splitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        for byte in bytes {
            self.0.push(*byte);
            if *byte == 0xff {
                packets.push(std::mem::take(&mut self.0));
            } else if self.0.len() > 64 {
                // Gói VISCA dài nhất 16 byte. Dài hơn là dữ liệu lạ.
                self.0.clear();
            }
        }
        packets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        let bytes: Vec<_> = bytes.iter().map(|b| format!("{b:02X}")).collect();
        bytes.join(" ")
    }

    /// Từng byte theo bảng lệnh trong hai tài liệu ở đầu file.
    #[test]
    fn packets_match_the_published_tables() {
        use Command as C;
        let drive = |pan, tilt| C::PanTilt { pan, tilt };
        let table = [
            // Pan-tilt Drive: Up, Down, Left, Right, UpLeft, UpRight, DownLeft, DownRight, Stop.
            (drive(0, 20), "81 01 06 01 01 14 03 01 FF"),
            (drive(0, -5), "81 01 06 01 01 05 03 02 FF"),
            (drive(-24, 0), "81 01 06 01 18 01 01 03 FF"),
            (drive(1, 0), "81 01 06 01 01 01 02 03 FF"),
            (drive(-12, 10), "81 01 06 01 0C 0A 01 01 FF"),
            (drive(12, 10), "81 01 06 01 0C 0A 02 01 FF"),
            (drive(-12, -10), "81 01 06 01 0C 0A 01 02 FF"),
            (drive(12, -10), "81 01 06 01 0C 0A 02 02 FF"),
            (drive(0, 0), "81 01 06 01 01 01 03 03 FF"),
            // Ngoài khoảng thì về mức cao nhất, không tràn sang nghĩa khác.
            (drive(127, -128), "81 01 06 01 18 14 02 02 FF"),
            (C::Home, "81 01 06 04 FF"),
            // Zoom: Stop, Tele 2p, Wide 3p, p từ 0 tới 7.
            (C::Zoom(0), "81 01 04 07 00 FF"),
            (C::Zoom(1), "81 01 04 07 20 FF"),
            (C::Zoom(8), "81 01 04 07 27 FF"),
            (C::Zoom(-8), "81 01 04 07 37 FF"),
            (C::Zoom(100), "81 01 04 07 27 FF"),
            // Focus: Stop, Far 2p, Near 3p, Auto, Manual.
            (C::Focus(0), "81 01 04 08 00 FF"),
            (C::Focus(4), "81 01 04 08 23 FF"),
            (C::Focus(-1), "81 01 04 08 30 FF"),
            (C::FocusAuto, "81 01 04 38 02 FF"),
            (C::FocusManual, "81 01 04 38 03 FF"),
            // Preset: Set, Recall.
            (C::Store(7), "81 01 04 3F 01 07 FF"),
            (C::Recall(0), "81 01 04 3F 02 00 FF"),
            (
                C::Tally {
                    lamp: Lamp::Red,
                    on: true,
                },
                "81 01 7E 01 0A 00 02 FF",
            ),
            (
                C::Tally {
                    lamp: Lamp::Red,
                    on: false,
                },
                "81 01 7E 01 0A 00 03 FF",
            ),
            (
                C::Tally {
                    lamp: Lamp::Green,
                    on: true,
                },
                "81 01 7E 04 1A 00 02 FF",
            ),
            (C::Version, "81 09 00 02 FF"),
        ];
        for (command, wanted) in table {
            assert_eq!(hex(&command.packet(1)), wanted, "{command:?}");
        }
        assert_eq!(hex(&C::Home.packet(7)), "87 01 06 04 FF");
        assert_eq!(hex(&C::Home.packet(0)), "81 01 06 04 FF");
        assert_eq!(hex(&C::Home.packet(9)), "87 01 06 04 FF");
    }

    #[test]
    fn sony_frames_carry_kind_length_and_sequence() {
        let home = Command::Home.packet(1);
        let frame = wrap_sony(FrameKind::Command, 0x0102_0304, &home);
        assert_eq!(hex(&frame), "01 00 00 05 01 02 03 04 81 01 06 04 FF");
        assert_eq!(hex(&reset()), "02 00 00 01 00 00 00 00 01");
        let inquiry = wrap_sony(FrameKind::Inquiry, 1, &Command::Version.packet(1));
        assert_eq!(hex(&inquiry), "01 10 00 05 00 00 00 01 81 09 00 02 FF");
        assert_eq!(
            read_sony(&frame),
            Some((FrameKind::Command, 0x0102_0304, &home[..]))
        );
        // Khung cụt, sai độ dài hoặc loại lạ thì bỏ.
        for bad in [&frame[..7], &frame[..12], &[9; 9][..], &[][..]] {
            assert_eq!(read_sony(bad), None);
        }
    }

    #[test]
    fn reads_every_reply_in_the_manual() {
        let read = |bytes: &[u8]| Reply::read(bytes);
        assert_eq!(read(&[0x90, 0x41, 0xff]), Some(Reply::Ack));
        assert_eq!(read(&[0x90, 0x52, 0xff]), Some(Reply::Done));
        assert_eq!(read(&[0x90, 0x50, 0x02, 0xff]), Some(Reply::Answer));
        // Camera địa chỉ 3 trả lời từ `B0`.
        assert_eq!(read(&[0xb0, 0x41, 0xff]), Some(Reply::Ack));
        for (code, error) in [
            (0x02, ViscaError::Syntax),
            (0x03, ViscaError::BufferFull),
            (0x04, ViscaError::Canceled),
            (0x05, ViscaError::NoSocket),
            (0x41, ViscaError::NotExecutable),
            (0x77, ViscaError::Other(0x77)),
        ] {
            assert_eq!(read(&[0x90, 0x60, code, 0xff]), Some(Reply::Failed(error)));
        }
        for bad in [
            &[][..],
            &[0x90],
            &[0x90, 0x41],
            &[0x81, 0x41, 0xff],
            &[0x90, 0x10, 0xff],
        ] {
            assert_eq!(read(bad), None, "{bad:02X?}");
        }
    }

    #[test]
    fn splits_a_stream_at_every_end_byte() {
        let mut splitter = Splitter::default();
        assert!(splitter.push(&[0x90, 0x41]).is_empty());
        let packets = splitter.push(&[0xff, 0x90, 0x51, 0xff, 0x90]);
        assert_eq!(packets, [vec![0x90, 0x41, 0xff], vec![0x90, 0x51, 0xff]]);
        // Dữ liệu lạ dài vô hạn không làm đầy bộ nhớ.
        assert!(splitter.push(&[0; 5000]).is_empty());
        assert!(splitter.0.len() <= 64);
    }
}
