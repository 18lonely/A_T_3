//! Ảnh giả cho máy chủ ảnh thu nhỏ: mỗi input một tông màu, để nhìn là biết ảnh có đúng chỗ không.

use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

/// `take` là số lần chụp. Mỗi lần chụp dịch hình tròn sang phải một chút.
/// `item` là mục của Video List, tính từ 0, mỗi mục một tông màu.
pub fn draw(number: usize, item: usize, take: u32) -> Vec<u8> {
    let base = hue(number as f32 * 47.0 + item as f32 * 71.0);
    let center = (90 + (take % 5) * 35) as f32;
    let picture = RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let light = 0.35 + 0.5 * (1.0 - fy / HEIGHT as f32);
        let head = (fx - center).hypot(fy - 78.0) < 30.0;
        let body = ((fx - center) / 56.0).hypot((fy - 180.0) / 62.0) < 1.0;
        let shade = if head || body { 0.18 } else { light };
        // Vạch dưới cùng dài theo số input.
        if y >= HEIGHT - 10 && x < (number as u32 * 12) % WIDTH {
            return Rgb([240, 240, 240]);
        }
        Rgb(base.map(|c| (c * shade * 255.0) as u8))
    });
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&picture)
        .expect("ghi vào bộ nhớ không lỗi");
    out
}

fn hue(degrees: f32) -> [f32; 3] {
    [0.0, 120.0, 240.0].map(|shift| {
        let distance = ((degrees + shift) % 360.0 - 180.0).abs() / 60.0;
        (distance - 1.0).clamp(0.0, 1.0) * 0.7 + 0.3
    })
}
