//! Khuôn mặt trong khung hình, và chọn bám theo khuôn mặt nào.

use std::time::Instant;

use crate::Frame;

/// Tâm và cỡ, tính theo phần của khung hình, từ 0 đến 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Bộ nhận diện: tìm mọi khuôn mặt trong một khung. Chạy trên luồng riêng nên được phép chậm.
pub trait Detector: Send {
    fn detect(&mut self, frame: &Frame) -> Vec<Face>;
}

/// Thấy cùng một khuôn mặt chừng này khung liền thì mới bắt đầu bám, để một lần nhận nhầm không làm
/// camera quay.
const CONFIRM: u32 = 2;

struct Seen {
    face: Face,
    at: Instant,
    /// Phần khung hình đi được mỗi giây.
    drift: [f32; 2],
    times: u32,
}

/// Khuôn mặt đang bám. Đã chọn ai thì giữ người đó tới khi [`Target::forget`], dù có người khác to
/// hơn hay ở gần giữa hơn, nên camera không nhảy qua lại giữa hai người.
#[derive(Default)]
pub struct Target(Option<Seen>);

impl Target {
    pub fn forget(&mut self) {
        self.0 = None;
    }

    /// Tìm khuôn mặt đang bám trong khung mới. `None` là không thấy, hoặc chưa chắc.
    pub fn find(&mut self, faces: &[Face], at: Instant) -> Option<Face> {
        let Some(seen) = &self.0 else {
            self.0 = first(faces).map(|face| Seen {
                face,
                at,
                drift: [0.0; 2],
                times: 1,
            });
            return None;
        };
        let passed = at.saturating_duration_since(seen.at).as_secs_f32();
        let near = nearest(seen, faces, passed);
        let Some(face) = near else {
            // Chưa chắc mà đã mất thì chọn lại từ đầu.
            if seen.times < CONFIRM {
                self.0 = None;
                return self.find(faces, at);
            }
            return None;
        };
        let speed = |now: f32, old: f32, was: f32| match passed {
            p if p > 0.01 => 0.5 * was + 0.5 * ((now - old) / p).clamp(-1.0, 1.0),
            _ => was,
        };
        let drift = [
            speed(face.x, seen.face.x, seen.drift[0]),
            speed(face.y, seen.face.y, seen.drift[1]),
        ];
        let times = seen.times.saturating_add(1);
        self.0 = Some(Seen {
            face,
            at,
            drift,
            times,
        });
        (times >= CONFIRM).then_some(face)
    }
}

/// Người đầu tiên: mặt to nhất, hơi ưu tiên ở gần giữa.
fn first(faces: &[Face]) -> Option<Face> {
    let weight = |face: &Face| {
        let off = (face.x - 0.5).hypot(face.y - 0.5);
        face.height * (1.0 - 0.6 * off)
    };
    let mut faces = faces.iter().copied();
    let start = faces.next()?;
    Some(
        faces.fold(start, |best, face| match weight(&face) > weight(&best) {
            true => face,
            false => best,
        }),
    )
}

/// Khuôn mặt gần chỗ người đang bám sẽ tới nhất, nếu đủ gần và cỡ không khác hẳn.
fn nearest(seen: &Seen, faces: &[Face], passed: f32) -> Option<Face> {
    // Đoán xa thì sai nhiều hơn đúng.
    let ahead = passed.min(0.4);
    let x = seen.face.x + seen.drift[0] * ahead;
    let y = seen.face.y + seen.drift[1] * ahead;
    let reach = (seen.face.width * 1.2).max(0.08) + 0.25 * ahead;
    let far = |face: &Face| (face.x - x).hypot(face.y - y);
    let alike = |face: &&Face| {
        let ratio = face.height / seen.face.height.max(0.001);
        (0.5..=2.0).contains(&ratio) && far(face) <= reach
    };
    let near = faces.iter().filter(alike);
    near.min_by(|a, b| far(a).total_cmp(&far(b))).copied()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn face(x: f32, size: f32) -> Face {
        Face {
            x,
            y: 0.5,
            width: size * 0.4,
            height: size,
        }
    }

    #[test]
    fn stays_with_one_person_when_another_is_bigger_or_closer_to_the_middle() {
        let start = Instant::now();
        let at = |frame: u64| start + Duration::from_millis(frame * 200);
        let mut target = Target::default();
        assert_eq!(target.find(&[face(0.3, 0.25)], at(0)), None);
        assert_eq!(target.find(&[face(0.3, 0.25)], at(1)).unwrap().x, 0.3);
        // Người thứ hai to hơn, đứng giữa hơn, và thứ tự trong danh sách đổi liên tục.
        for frame in 2..40 {
            let own = face(0.3 + frame as f32 * 0.002, 0.25);
            let other = face(0.6, 0.35);
            let list = match frame % 2 {
                0 => [own, other],
                _ => [other, own],
            };
            assert_eq!(target.find(&list, at(frame)), Some(own), "khung {frame}");
        }
        // Người đang bám quay mặt đi: không nhảy sang người kia.
        assert_eq!(target.find(&[face(0.6, 0.35)], at(40)), None);
        target.forget();
        assert_eq!(target.find(&[face(0.6, 0.35)], at(41)), None);
        assert!(target.find(&[face(0.6, 0.35)], at(42)).is_some());
    }

    #[test]
    fn two_people_passing_each_other_do_not_swap() {
        let start = Instant::now();
        let mut target = Target::default();
        for frame in 0..30u64 {
            let t = frame as f32 * 0.2;
            let own = face(0.2 + 0.1 * t, 0.3);
            let other = face(0.8 - 0.1 * t, 0.3);
            // Lúc che nhau thì chỉ còn thấy một khuôn mặt.
            // Khung đầu chỉ có một người, để biết chắc đang bám ai.
            let list: Vec<_> = match frame == 0 || (own.x - other.x).abs() < 0.03 {
                true => vec![own],
                false => vec![other, own],
            };
            let found = target.find(&list, start + Duration::from_millis(frame * 200));
            if frame > 0 {
                assert_eq!(found, Some(own), "khung {frame}");
            }
        }
    }

    #[test]
    fn a_single_false_alarm_is_not_followed() {
        let start = Instant::now();
        let mut target = Target::default();
        assert_eq!(target.find(&[face(0.9, 0.2)], start), None);
        let next = start + Duration::from_millis(200);
        assert_eq!(target.find(&[face(0.2, 0.2)], next), None);
        assert_eq!(target.find(&[], next + Duration::from_millis(200)), None);
    }

    #[test]
    fn follows_the_biggest_face_first() {
        let start = Instant::now();
        let mut target = Target::default();
        let list = [face(0.1, 0.2), face(0.4, 0.4), face(0.9, 0.38)];
        target.find(&list, start);
        let found = target.find(&list, start + Duration::from_millis(200));
        assert_eq!(found, Some(list[1]));
    }
}
