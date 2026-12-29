//! Một khung hình đã thu nhỏ, chỉ nằm trong RAM.

use std::{
    hash::{DefaultHasher, Hasher},
    io::Cursor,
};

use image::{ImageFormat, ImageReader, RgbImage, imageops};

/// Cỡ phân tích (mục 14.4 của đặc tả).
pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 180;

/// Ba byte đỏ, lục, lam mỗi điểm, đúng [`WIDTH`]×[`HEIGHT`]. Hình khác tỷ lệ thì nằm giữa, hai bên
/// để đen, nên tâm khung vẫn là tâm hình của camera.
pub struct Frame(RgbImage);

impl Frame {
    /// Đọc một ảnh JPEG cỡ bất kỳ. `None` nếu không phải ảnh JPEG đọc được.
    pub fn jpeg(bytes: &[u8]) -> Option<Self> {
        let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        let picture = reader.decode().ok()?;
        // Lấy trung bình từng ô, nhanh và không răng cưa.
        let small = picture.thumbnail(WIDTH, HEIGHT).into_rgb8();
        if small.dimensions() == (WIDTH, HEIGHT) {
            return Some(Self(small));
        }
        let mut whole = RgbImage::new(WIDTH, HEIGHT);
        let left = (WIDTH - small.width().min(WIDTH)) / 2;
        let top = (HEIGHT - small.height().min(HEIGHT)) / 2;
        imageops::replace(&mut whole, &small, left.into(), top.into());
        Some(Self(whole))
    }

    /// Điểm ảnh thô, đúng cỡ. `None` nếu thiếu hoặc thừa.
    pub fn raw(pixels: Vec<u8>) -> Option<Self> {
        let whole = pixels.len() == (WIDTH * HEIGHT * 3) as usize;
        whole.then(|| RgbImage::from_raw(WIDTH, HEIGHT, pixels).map(Self))?
    }

    pub fn pixels(&self) -> &[u8] {
        self.0.as_raw()
    }

    /// Để biết hai khung có giống hệt nhau hay không. Camera thật luôn có nhiễu, nên khung giống hệt
    /// nghĩa là hình đang đứng.
    pub fn mark(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        hasher.write(self.pixels());
        hasher.finish()
    }

    pub fn outline(&self) -> Outline {
        let mut cells = vec![[0u32; 3]; COLUMNS * (HEIGHT as usize).div_ceil(CELL)];
        let (pixels, _) = self.pixels().as_chunks::<3>();
        for (at, pixel) in pixels.iter().enumerate() {
            let (x, y) = (at % WIDTH as usize, at / WIDTH as usize);
            let cell = &mut cells[y / CELL * COLUMNS + x / CELL];
            for (sum, value) in cell.iter_mut().zip(pixel) {
                *sum += u32::from(*value);
            }
        }
        Outline(cells)
    }
}

/// Cạnh một ô của [`Outline`], điểm ảnh.
const CELL: usize = 8;
const COLUMNS: usize = WIDTH as usize / CELL;
/// Đo với H.264 từ 150 kbit/s tới 2 Mbit/s: hình đứng thì chưa tới bốn ô đổi quá 3,6 mức trên 255, camera
/// hay người đi thì hàng chục mức.
const SHIFT: u32 = 9 * (CELL * CELL) as u32 / 2;
const SHIFTED: usize = 4;

/// Màu trung bình từng ô của khung hình, để biết hình có nhúc nhích thật hay không. Hình đứng đi qua bộ
/// nén vẫn đổi từng điểm ảnh một chút, nên không so khớp tuyệt đối được.
pub struct Outline(Vec<[u32; 3]>);

impl Outline {
    pub fn moved(&self, past: &Self) -> bool {
        let pairs = self.0.iter().zip(&past.0);
        let far = pairs.filter(|(now, old)| {
            let mut sides = now.iter().zip(*old);
            sides.any(|(now, old)| now.abs_diff(*old) >= SHIFT)
        });
        far.count() >= SHIFTED
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, codecs::jpeg::JpegEncoder};

    use super::*;

    fn jpeg(width: u32, height: u32, shade: u8) -> Vec<u8> {
        let picture = RgbImage::from_pixel(width, height, Rgb([shade; 3]));
        let mut out = Vec::new();
        JpegEncoder::new(&mut out).encode_image(&picture).unwrap();
        out
    }

    #[test]
    fn any_shape_keeps_its_middle_in_the_middle() {
        for (width, height) in [(1920, 1080), (640, 480), (300, 900), (320, 180), (16, 16)] {
            let frame = Frame::jpeg(&jpeg(width, height, 200)).unwrap();
            assert_eq!(frame.pixels().len(), 320 * 180 * 3);
            let at = |x: usize, y: usize| frame.pixels()[(y * 320 + x) * 3];
            assert!(at(160, 90) > 190, "{width}×{height}");
            assert_eq!(at(2, 90), at(317, 90), "{width}×{height}");
            assert_eq!(at(160, 1), at(160, 178), "{width}×{height}");
        }
    }

    #[test]
    fn noise_is_not_movement() {
        let scene = |shift: u32, noise: u8| {
            let picture = RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
                let bright = if (140 + shift..180 + shift).contains(&x) {
                    90
                } else {
                    60
                };
                Rgb([bright + ((x * 7 + y * 13) % 5) as u8 * noise; 3])
            });
            Frame(picture).outline()
        };
        assert!(!scene(0, 2).moved(&scene(0, 0)));
        // Trôi hai điểm ảnh, tương phản thấp.
        assert!(scene(2, 2).moved(&scene(0, 0)));
    }

    #[test]
    fn refuses_what_is_not_a_picture() {
        let good = jpeg(64, 64, 9);
        for bad in [&b""[..], b"<html>401</html>", &good[..good.len() / 8]] {
            assert!(Frame::jpeg(bad).is_none());
        }
        assert!(Frame::raw(vec![0; 10]).is_none());
        assert!(Frame::raw(vec![0; 320 * 180 * 3]).is_some());
    }

    #[test]
    fn only_equal_pictures_share_a_mark() {
        let mark = |shade| Frame::jpeg(&jpeg(320, 180, shade)).unwrap().mark();
        assert_eq!(mark(90), mark(90));
        assert_ne!(mark(90), mark(94));
    }
}
