//! Mô hình YuNet đi kèm app, chạy trên khuôn mặt vẽ của trường quay ảo. Không dùng ảnh người thật.

use stage::{Head, Person};
use tracking::{Detector, Face, Frame, YuNet};

struct Studio {
    net: YuNet,
    head: Head,
    take: u32,
}

impl Studio {
    fn new() -> Self {
        Self {
            net: YuNet::built_in(),
            head: Head::default(),
            take: 0,
        }
    }

    fn faces(&mut self, people: &[Person]) -> Vec<Face> {
        self.take += 1;
        let picture = self.head.picture(people, 640, self.take);
        let mut faces = self.net.detect(&Frame::jpeg(&picture).unwrap());
        faces.sort_by(|a, b| a.x.total_cmp(&b.x));
        faces
    }

    /// Chỗ của người này trong khung.
    fn place(&mut self, person: &Person) -> [f32; 2] {
        let [x, y] = self.head.offset(person);
        [0.5 + x as f32, 0.5 - y as f32]
    }
}

/// Từ cảnh toàn, mặt cao 11 điểm ảnh, tới cận cảnh, mặt gần kín khung.
#[test]
fn finds_a_face_where_it_is_at_every_size() {
    let mut studio = Studio::new();
    for size in [2.0, 3.0, 5.0, 9.0, 14.0, 20.0, 28.0] {
        for (pan, tilt) in [(-18.0, 0.0), (-7.3, 3.0), (0.0, -2.0), (11.0, 1.0)] {
            let mut person = Person::new(pan, tilt);
            person.size = size;
            let faces = studio.faces(&[person]);
            let [x, y] = studio.place(&person);
            assert_eq!(faces.len(), 1, "cỡ {size}°, {pan}°: {faces:?}");
            let face = faces[0];
            // Lệch không quá một phần tám khuôn mặt.
            let high = size as f32 / 33.75;
            assert!(
                (face.x - x).abs() < 0.02_f32.max(high * 0.07),
                "{size}° {face:?}"
            );
            assert!(
                (face.y - y).abs() < 0.02_f32.max(high * 0.125),
                "{size}° {face:?}"
            );
            assert!(
                (0.7..1.3).contains(&(face.height / high)),
                "{size}° {face:?}"
            );
        }
    }
}

#[test]
fn finds_two_people_and_nobody_who_looks_away() {
    let mut studio = Studio::new();
    let (left, mut right) = (Person::new(-12.0, 0.0), Person::new(10.0, 1.0));
    let faces = studio.faces(&[left, right]);
    let [first, second] = [left, right].map(|person| studio.place(&person)[0]);
    assert_eq!(faces.len(), 2);
    assert!((faces[0].x - first).abs() < 0.02 && (faces[1].x - second).abs() < 0.02);
    right.hidden = true;
    for _ in 0..10 {
        assert_eq!(studio.faces(&[left, right]).len(), 1);
        assert_eq!(studio.faces(&[right]), []);
        assert_eq!(studio.faces(&[]), []);
    }
}
