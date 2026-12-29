//! Một camera VISCA. Đọc gói theo bảng lệnh của Sony (E-042-100-13) và PTZOptics (Rev 1.2).

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use stage::Head;

/// Kiểu truyền. Giá trị số là vị trí trong danh sách camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Sony,
    Udp,
    Tcp,
}

impl Wire {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sony => "sony",
            Self::Udp => "udp",
            Self::Tcp => "tcp",
        }
    }
}

/// Đèn tally tự tắt nếu quá lâu không được nhắc (tài liệu Sony, trang 13).
const LAMP: Duration = Duration::from_secs(15);

pub struct Camera {
    pub wire: Wire,
    /// Địa chỉ VISCA. Gói gửi tới địa chỉ khác thì bỏ qua.
    pub address: u8,
    /// Tốc độ có dấu: phải, lên, zoom vào, nét xa là dương.
    pub pan: i8,
    pub tilt: i8,
    pub zoom: i8,
    pub focus: i8,
    pub auto_focus: bool,
    /// Đang ở đâu, chỉ để biết preset nào vừa được gọi.
    pub place: String,
    pub presets: BTreeMap<u8, String>,
    red: Option<Instant>,
    green: Option<Instant>,
    /// Nhận và làm theo, nhưng không trả lời.
    pub mute: bool,
    /// Tắt nguồn: không nhận gì.
    pub off: bool,
    /// Bỏ chừng này gói kế tiếp, như mất gói trên mạng.
    pub lose: u32,
    /// Trả lời "đang bận" cho chừng này lệnh kế tiếp và không làm theo.
    pub busy: u32,
    /// Phần gói rơi ngẫu nhiên ở mỗi chiều, 0 đến 1.
    pub loss: f64,
    /// Số gói đã rơi vì `loss`.
    pub lost: u32,
    seed: u32,
    /// Đầu quay trong trường quay ảo.
    pub head: Head,
    /// Vị trí của từng preset.
    aims: BTreeMap<u8, [f64; 2]>,
    /// Nguồn hình của camera cư xử thế nào.
    pub feed: Feed,
    /// Số hình đã đưa ra.
    pub pictures: u32,
    /// Hình cuối, để đưa lại khi hình đứng.
    pub kept: Vec<u8>,
    last: Option<u32>,
}

/// Cách cư xử của địa chỉ hình.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Feed {
    #[default]
    Live,
    /// Luôn trả về đúng hình cũ.
    Frozen,
    /// Hình đứng, nhưng đi qua bộ nén nên lần nào cũng khác đi một chút.
    Shimmer,
    /// Nhận yêu cầu rồi không bao giờ trả lời.
    Hang,
    Missing,
    /// Đòi đăng nhập kiểu Basic: tên và mật khẩu.
    Login(String, String),
    Garbage,
    Redirect(String),
    /// Chờ chừng này rồi mới trả lời.
    Slow(Duration),
}

impl Camera {
    pub fn new(wire: Wire) -> Self {
        Self {
            wire,
            address: 1,
            pan: 0,
            tilt: 0,
            zoom: 0,
            focus: 0,
            auto_focus: true,
            place: "giữa".into(),
            presets: BTreeMap::new(),
            red: None,
            green: None,
            mute: false,
            off: false,
            lose: 0,
            busy: 0,
            loss: 0.0,
            lost: 0,
            seed: 0x2545_f491,
            head: Head::default(),
            aims: BTreeMap::new(),
            feed: Feed::Live,
            pictures: 0,
            kept: Vec::new(),
            last: None,
        }
    }

    /// Gói này có rơi hay không. Dãy số cố định nên lần chạy nào cũng gần như nhau.
    fn drops(&mut self) -> bool {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let dropped = f64::from(self.seed) / f64::from(u32::MAX) < self.loss;
        self.lost += u32::from(dropped);
        dropped
    }

    pub fn moving(&self) -> bool {
        (self.pan, self.tilt, self.zoom, self.focus) != (0, 0, 0, 0)
    }

    /// Đèn đỏ, đèn xanh.
    pub fn lamps(&self, now: Instant) -> (bool, bool) {
        let lit = |at: Option<Instant>| at.is_some_and(|at| now < at + LAMP);
        (lit(self.red), lit(self.green))
    }

    pub fn json(&self, now: Instant) -> Value {
        let (red, green) = self.lamps(now);
        json!({"pan": self.pan, "tilt": self.tilt, "zoom": self.zoom, "focus": self.focus,
               "autoFocus": self.auto_focus, "place": self.place, "presets": self.presets,
               "red": red, "green": green, "moving": self.moving()})
    }

    /// Nhận một gói nguyên vẹn, trả về các gói trả lời.
    pub fn receive(&mut self, packet: &[u8], now: Instant) -> Vec<Vec<u8>> {
        if self.off {
            return Vec::new();
        }
        if self.lose > 0 {
            self.lose -= 1;
            return Vec::new();
        }
        if self.loss > 0.0 && self.drops() {
            return Vec::new();
        }
        let mut replies = match self.wire {
            Wire::Sony => self.framed(packet, now),
            Wire::Udp | Wire::Tcp => self.obey(packet, now),
        };
        if self.mute || self.loss > 0.0 && self.drops() {
            replies.clear();
        }
        replies
    }

    fn framed(&mut self, packet: &[u8], now: Instant) -> Vec<Vec<u8>> {
        let Some((head, payload)) = packet.split_at_checked(8) else {
            return Vec::new();
        };
        let sequence = &head[4..8];
        let answer = |kind: [u8; 2], payload: &[u8]| {
            let mut frame = vec![kind[0], kind[1], 0, payload.len() as u8];
            frame.extend(sequence);
            frame.extend(payload);
            frame
        };
        let number = u32::from_be_bytes(sequence.try_into().unwrap());
        if usize::from(u16::from_be_bytes([head[2], head[3]])) != payload.len() {
            return vec![answer([2, 0], &[0x0f, 0x02])];
        }
        match [head[0], head[1]] {
            [2, 0] if payload == [1] => {
                self.last = Some(0);
                vec![answer([2, 1], &[1])]
            }
            [1, 0] | [1, 0x10] => {
                // Số thứ tự phải tăng dần kể từ lần đặt lại.
                if self.last.is_none_or(|last| number <= last) {
                    return vec![answer([2, 0], &[0x0f, 0x01])];
                }
                self.last = Some(number);
                let replies = self.obey(payload, now).into_iter();
                replies.map(|reply| answer([1, 0x11], &reply)).collect()
            }
            _ => vec![answer([2, 0], &[0x0f, 0x02])],
        }
    }

    fn obey(&mut self, packet: &[u8], now: Instant) -> Vec<Vec<u8>> {
        let reply = 0x80 | (self.address + 8) << 4;
        let failed = |code: u8| vec![vec![reply, 0x60, code, 0xff]];
        let [head, body @ .., 0xff] = packet else {
            return failed(0x02);
        };
        if *head != 0x80 | self.address {
            return Vec::new();
        }
        if body == [0x09, 0x00, 0x02] {
            return vec![vec![reply, 0x50, 0, 1, 5, 0x1c, 1, 0, 2, 0xff]];
        }
        if self.busy > 0 {
            self.busy -= 1;
            return failed(0x03);
        }
        let lens = |code: u8| match code {
            0x00 => Some(0),
            0x02 => Some(4),
            0x03 => Some(-4),
            0x20..=0x27 => Some((code & 7) as i8 + 1),
            0x30..=0x37 => Some(-((code & 7) as i8 + 1)),
            _ => None,
        };
        let lamp = |code: u8| (code == 2).then_some(now);
        match *body {
            [
                0x01,
                0x06,
                0x01,
                pan @ 1..=0x18,
                tilt @ 1..=0x17,
                x @ 1..=3,
                y @ 1..=3,
            ] => {
                self.pan = [-(pan as i8), pan as i8, 0][usize::from(x) - 1];
                self.tilt = [tilt as i8, -(tilt as i8), 0][usize::from(y) - 1];
                let part = |speed: i8, top: f64| (f64::from(speed) / top).clamp(-1.0, 1.0);
                self.head.drive(part(self.pan, 24.0), part(self.tilt, 20.0));
            }
            [0x01, 0x04, 0x07, code] if lens(code).is_some() => self.zoom = lens(code).unwrap(),
            [0x01, 0x04, 0x08, code] if lens(code).is_some() => {
                // Đang tự lấy nét thì không chỉnh tay được, đúng ví dụ trong tài liệu.
                if self.auto_focus {
                    return failed(0x41);
                }
                self.focus = lens(code).unwrap();
            }
            [0x01, 0x04, 0x38, mode @ (2 | 3)] => self.auto_focus = mode == 2,
            [0x01, 0x06, 0x04] => {
                self.place = "Home".into();
                self.head.go_home();
            }
            [0x01, 0x04, 0x3f, 0x01, number] => {
                self.presets.insert(number, self.place.clone());
                self.aims.insert(number, self.head.aim());
            }
            [0x01, 0x04, 0x3f, 0x02, number] => {
                self.place = format!("preset {number}");
                if let Some([pan, tilt]) = self.aims.get(&number) {
                    self.head.go(*pan, *tilt);
                }
            }
            [0x01, 0x7e, 0x01, 0x0a, 0x00, on @ (2 | 3)] => self.red = lamp(on),
            [0x01, 0x7e, 0x04, 0x1a, 0x00, on @ (2 | 3)] => self.green = lamp(on),
            _ => return failed(0x02),
        }
        vec![vec![reply, 0x41, 0xff], vec![reply, 0x51, 0xff]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn behaves_like_the_manual_says() {
        let now = Instant::now();
        let mut camera = Camera::new(Wire::Tcp);
        let ok = vec![vec![0x90, 0x41, 0xff], vec![0x90, 0x51, 0xff]];
        let up = [0x81, 1, 6, 1, 1, 0x14, 3, 1, 0xff];
        assert_eq!(camera.receive(&up, now), ok);
        assert_eq!((camera.pan, camera.tilt, camera.moving()), (0, 20, true));
        assert_eq!(
            camera.receive(&[0x81, 1, 4, 8, 2, 0xff], now),
            [[0x90, 0x60, 0x41, 0xff]]
        );
        assert_eq!(
            camera.receive(&[0x81, 1, 4, 0xff], now),
            [[0x90, 0x60, 0x02, 0xff]]
        );
        assert!(camera.receive(&[0x82, 1, 6, 4, 0xff], now).is_empty());
        camera.receive(&[0x81, 1, 0x7e, 1, 0x0a, 0, 2, 0xff], now);
        assert_eq!(camera.lamps(now + Duration::from_secs(14)), (true, false));
        assert_eq!(camera.lamps(now + Duration::from_secs(16)), (false, false));
    }

    #[test]
    fn sony_wants_a_reset_and_rising_numbers() {
        let now = Instant::now();
        let mut camera = Camera::new(Wire::Sony);
        let home = |n: u8| [1, 0, 0, 5, 0, 0, 0, n, 0x81, 1, 6, 4, 0xff];
        let wrong = |n: u8| vec![vec![2, 0, 0, 2, 0, 0, 0, n, 0x0f, 1]];
        assert_eq!(camera.receive(&home(1), now), wrong(1));
        let reset = [2, 0, 0, 1, 0, 0, 0, 0, 1];
        assert_eq!(camera.receive(&reset, now), [[2, 1, 0, 1, 0, 0, 0, 0, 1]]);
        assert_eq!(camera.receive(&home(1), now).len(), 2);
        assert_eq!(camera.place, "Home");
        assert_eq!(camera.receive(&home(1), now), wrong(1));
    }
}
