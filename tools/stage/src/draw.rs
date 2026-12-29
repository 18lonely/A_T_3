//! Vẽ cảnh: tường có sọc đứng yên theo góc nhìn, và khuôn mặt tô bóng bằng các hình bầu dục.

use std::time::Instant;

use image::{RgbImage, codecs::jpeg::JpegEncoder};

use crate::Person;

struct Head {
    x: f32,
    y: f32,
    /// Nửa chiều cao, điểm ảnh.
    size: f32,
    hidden: bool,
}

pub fn scene(
    people: &[Person],
    at: Instant,
    [pan, tilt]: [f64; 2],
    view: f64,
    width: u32,
    take: u32,
) -> Vec<u8> {
    let height = width * 9 / 16;
    let scale = f64::from(width) / view;
    let heads: Vec<_> = people
        .iter()
        .map(|person| Head {
            x: (f64::from(width) / 2.0 + (person.at(at) - pan) * scale) as f32,
            y: (f64::from(height) / 2.0 - (person.tilt - tilt) * scale) as f32,
            size: (person.size * scale / 2.0) as f32,
            hidden: person.hidden,
        })
        .collect();
    let mut seed = take.wrapping_mul(2_654_435_761) | 1;
    let picture = RgbImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut color = wall(
            pan + (f64::from(fx) - f64::from(width) / 2.0) / scale,
            tilt - (f64::from(fy) - f64::from(height) / 2.0) / scale,
        );
        for head in &heads {
            person(
                &mut color,
                (fx - head.x) / head.size,
                (fy - head.y) / head.size,
                head.hidden,
            );
        }
        // Nhiễu cảm biến.
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed >> 24) as f32 / 255.0 * 8.0 - 4.0;
        image::Rgb(color.map(|c| (c * 255.0 + noise).clamp(0.0, 255.0) as u8))
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&picture)
        .expect("ghi vào bộ nhớ không lỗi");
    out
}

fn wall(pan: f64, tilt: f64) -> [f32; 3] {
    let stripe = if pan.rem_euclid(12.0) < 6.0 {
        0.0
    } else {
        0.05
    };
    let light = (0.34 + tilt * 0.004).clamp(0.2, 0.5) as f32 + stripe;
    [light * 0.75, light * 0.95, light * 1.2]
}

fn blend(color: &mut [f32; 3], over: [f32; 3], part: f32) {
    let part = part.clamp(0.0, 1.0);
    for (under, over) in color.iter_mut().zip(over) {
        *under += (over - *under) * part;
    }
}

/// 1 ở trong hình bầu dục, 0 ở ngoài, mép mềm.
fn oval(x: f32, y: f32, (cx, cy): (f32, f32), (rx, ry): (f32, f32), soft: f32) -> f32 {
    let far = ((x - cx) / rx).hypot((y - cy) / ry);
    ((1.0 - far) / soft + 0.5).clamp(0.0, 1.0)
}

/// Tọa độ tính theo nửa chiều cao khuôn mặt: cằm ở 1, đỉnh trán ở −1.
fn person(color: &mut [f32; 3], x: f32, y: f32, hidden: bool) {
    if x.abs() > 3.2 || !(-1.6..9.0).contains(&y) {
        return;
    }
    let hair = [0.13, 0.10, 0.09];
    // Áo khoác, cổ, tóc.
    let coat = oval(x, y, (0.0, 3.9), (2.3, 2.6), 0.03);
    blend(color, [0.12, 0.14, 0.22], coat);
    if y > 3.9 && x.abs() < 2.3 {
        blend(color, [0.12, 0.14, 0.22], 1.0);
    }
    blend(color, hair, oval(x, y, (0.0, -0.25), (0.92, 1.12), 0.05));
    if hidden {
        // Quay lưng lại: chỉ thấy tóc và gáy.
        blend(color, hair, oval(x, y, (0.0, 0.2), (0.8, 1.0), 0.05));
        return;
    }
    let side = 1.0 - 0.22 * (x * 0.9 + 0.35).max(0.0).powi(2) - 0.08 * y.max(0.0);
    let skin = [0.87 * side, 0.66 * side, 0.54 * side];
    blend(
        color,
        skin.map(|c| c * 0.6),
        oval(x, y, (0.0, 1.05), (0.36, 0.62), 0.12),
    );
    for ear in [-0.75, 0.75] {
        blend(
            color,
            skin.map(|c| c * 0.88),
            oval(x, y, (ear, 0.05), (0.11, 0.24), 0.2),
        );
    }
    // Khuôn mặt: trán rộng, cằm thon.
    let narrow = 0.74 - 0.20 * y.max(0.0).powi(2);
    let face = oval(x, y, (0.0, 0.0), (narrow.max(0.3), 1.0), 0.04);
    blend(color, skin, face);
    let bangs = oval(x, y, (0.1, -1.02), (0.85, 0.42), 0.1);
    blend(color, hair, bangs * face);
    // Hốc mắt, má, dưới mũi, dưới môi.
    let shade = |color: &mut [f32; 3], by: f32| {
        for c in color.iter_mut() {
            *c *= 1.0 - by;
        }
    };
    for eye in [-0.31f32, 0.31] {
        shade(color, 0.22 * oval(x, y, (eye, -0.12), (0.24, 0.17), 0.9));
        let brow = y + 0.33 - 0.10 * (x - eye).abs();
        let brow = oval(x, brow, (eye, 0.0), (0.22, 0.05), 0.5);
        blend(color, [0.20, 0.14, 0.11], 0.9 * brow);
        blend(
            color,
            [0.93, 0.92, 0.90],
            oval(x, y, (eye, -0.10), (0.155, 0.075), 0.25),
        );
        blend(
            color,
            [0.24, 0.14, 0.09],
            oval(x, y, (eye, -0.10), (0.078, 0.078), 0.2),
        );
        blend(
            color,
            [0.02, 0.02, 0.02],
            oval(x, y, (eye, -0.10), (0.036, 0.036), 0.3),
        );
        blend(
            color,
            [1.0, 1.0, 1.0],
            oval(x, y, (eye + 0.02, -0.125), (0.016, 0.016), 0.5),
        );
        // Mí trên.
        blend(
            color,
            [0.18, 0.11, 0.09],
            0.8 * oval(x, y, (eye, -0.175), (0.17, 0.022), 0.6),
        );
        blend(
            color,
            [0.86, 0.50, 0.44],
            0.20 * oval(x, y, (eye * 1.35, 0.25), (0.2, 0.15), 1.0),
        );
    }
    shade(color, 0.16 * oval(x, y, (0.085, 0.08), (0.05, 0.25), 0.9));
    for c in color.iter_mut() {
        *c += 0.07 * oval(x, y, (0.0, 0.08), (0.05, 0.24), 0.9) * face;
    }
    shade(color, 0.28 * oval(x, y, (0.0, 0.33), (0.14, 0.05), 0.8));
    for nostril in [-0.06, 0.06] {
        shade(
            color,
            0.55 * oval(x, y, (nostril, 0.315), (0.030, 0.018), 0.6),
        );
    }
    blend(
        color,
        [0.70, 0.30, 0.29],
        oval(x, y, (0.0, 0.565), (0.25, 0.075), 0.3),
    );
    blend(
        color,
        [0.35, 0.12, 0.12],
        oval(x, y, (0.0, 0.56), (0.23, 0.013), 0.6),
    );
    shade(color, 0.18 * oval(x, y, (0.0, 0.70), (0.16, 0.05), 0.9));
}

#[cfg(test)]
mod tests {
    use crate::{Head, Person};

    #[test]
    fn a_picture_to_look_at() {
        let mut head = Head {
            view: 30.0,
            ..Head::default()
        };
        let people = [Person::new(-4.0, 0.0), Person::new(8.0, 1.0)];
        let picture = head.picture(&people, 640, 1);
        assert!(picture.starts_with(&[0xff, 0xd8]));
        if let Some(folder) = std::env::var_os("SHOTS") {
            std::fs::write(std::path::Path::new(&folder).join("canh-ve.jpg"), picture).unwrap();
        }
    }
}
