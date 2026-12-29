//! Ảnh nút Stream Deck 144×144 (FR-76). Chữ vẽ bằng Roboto đóng gói sẵn, icon vẽ theo nét của
//! Lucide, nên deck, app và máy tính bảng trông cùng một bộ.

use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Arc, LazyLock, Mutex},
};

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, VariableFont, point};
use image::{ImageFormat, Rgb, RgbImage};
use unicode_normalization::UnicodeNormalization;

pub const SIZE: u32 = 144;
/// Chừa viền, vì mép nút bị khung nhựa che.
const EDGE: f32 = 9.0;
/// Chữ nhỏ hơn mức này thì không đọc được trên nút thật.
const SMALLEST: f32 = 19.0;

/// Ba phần của Roboto, cùng nội dung với bản woff2 dùng cho HTML.
const FONTS: [&[u8]; 3] = [
    include_bytes!("../assets/roboto-latin-wght-normal.ttf"),
    include_bytes!("../assets/roboto-latin-ext-wght-normal.ttf"),
    include_bytes!("../assets/roboto-vietnamese-wght-normal.ttf"),
];

type Family = [FontRef<'static>; 3];

fn family(weight: f32) -> Family {
    FONTS.map(|bytes| {
        let mut font = FontRef::try_from_slice(bytes).expect("font đóng gói sẵn luôn đọc được");
        font.set_variation(b"wght", weight);
        font
    })
}

static BOLD: LazyLock<Family> = LazyLock::new(|| family(700.0));
static MEDIUM: LazyLock<Family> = LazyLock::new(|| family(500.0));

/// Màu nền. Đỏ chỉ cho lên sóng, Chờ GO, ghi và sắp hết giờ. Xanh lá chỉ cho GO sẵn sàng.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    Plain,
    /// Nút chưa dùng được.
    Quiet,
    Live,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    /// Mũi tên quay theo độ, 0 là lên.
    Arrow(u16),
    Back,
    Forward,
    Go,
    Play,
    Pause,
    Stop,
    Home,
    ZoomIn,
    ZoomOut,
    Previous,
    Next,
}

/// Một mặt nút.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face {
    /// Dòng nhỏ ở trên, tối đa một dòng.
    pub caption: String,
    /// Chữ chính, tự xuống dòng và tự chọn cỡ lớn nhất còn vừa.
    pub text: String,
    pub glyph: Option<Glyph>,
    pub tone: Tone,
    /// Vạch màu của cue ở mép trái, `0xRRGGBB`.
    pub stripe: Option<u32>,
}

impl Face {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn caption(self, caption: impl Into<String>) -> Self {
        Self {
            caption: caption.into(),
            ..self
        }
    }

    pub fn glyph(self, glyph: Glyph) -> Self {
        Self {
            glyph: Some(glyph),
            ..self
        }
    }

    pub fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }
}

fn rgb(color: u32) -> [u8; 3] {
    [(color >> 16) as u8, (color >> 8) as u8, color as u8]
}

/// Một ô màu 16×16.
pub fn color_png(color: u32) -> Vec<u8> {
    png(&RgbImage::from_pixel(16, 16, Rgb(rgb(color & 0xff_ffff))))
}

fn png(picture: &RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let written = picture.write_to(&mut out, ImageFormat::Png);
    written.expect("ghi PNG vào bộ nhớ không thể hỏng");
    out.into_inner()
}

/// Vẽ một mặt nút thành PNG. Companion hỏi lại vài lần mỗi giây, nên nhớ các ảnh vừa vẽ.
pub fn draw(face: &Face) -> Arc<[u8]> {
    static CACHE: LazyLock<Mutex<HashMap<Face, Arc<[u8]>>>> = LazyLock::new(Mutex::default);
    if let Some(done) = CACHE.lock().unwrap().get(face) {
        return done.clone();
    }
    let picture: Arc<[u8]> = png(&paint(face)).into();
    let mut cache = CACHE.lock().unwrap();
    if cache.len() >= 128 {
        cache.clear();
    }
    cache.insert(face.clone(), picture.clone());
    picture
}

fn paint(face: &Face) -> RgbImage {
    let (back, ink, soft) = match face.tone {
        Tone::Plain => (0x17_1b22, 0xe8_ecf1, 0x9a_a5b4),
        Tone::Quiet => (0x0e_1116, 0x6b_7686, 0x6b_7686),
        Tone::Live => (0xc8_1e1e, 0xff_ffff, 0xff_ffff),
        Tone::Ready => (0x15_803d, 0xff_ffff, 0xff_ffff),
    };
    let mut picture = RgbImage::from_pixel(SIZE, SIZE, Rgb(rgb(back)));
    let full = SIZE as f32;
    let mut left = EDGE;
    if let Some(stripe) = face.stripe {
        for (x, _, pixel) in picture.enumerate_pixels_mut() {
            if x < 8 {
                *pixel = Rgb(rgb(stripe));
            }
        }
        left += 6.0;
    }
    let wide = full - left - EDGE;
    let mut top = EDGE;
    let caption = clean(&face.caption);
    if !caption.is_empty() {
        let size = fit(&MEDIUM, std::slice::from_ref(&caption), wide, 23.0, 15.0);
        let line = shorten(&MEDIUM, &caption, size, wide);
        let x = left + (wide - width(&MEDIUM, &line, size)) / 2.0;
        write(
            &mut picture,
            &MEDIUM,
            &line,
            size,
            x,
            top + size * 0.82,
            soft,
        );
        top += size + 3.0;
    }
    let text = clean(&face.text);
    let mut bottom = full - EDGE;
    if let Some(glyph) = face.glyph {
        let room = bottom - top;
        // Có cả chữ thì icon ở trên, chữ một dòng ở dưới.
        let icon = if text.is_empty() {
            room.min(96.0)
        } else {
            room.min(62.0)
        };
        let at = if text.is_empty() {
            top + (room - icon) / 2.0
        } else {
            top
        };
        stroke(
            &mut picture,
            glyph,
            left + (wide - icon) / 2.0,
            at,
            icon,
            ink,
        );
        top += if text.is_empty() { room } else { icon + 2.0 };
    }
    if text.is_empty() {
        return picture;
    }
    let (size, lines) = arrange(&text, wide, bottom - top);
    let step = size * 1.12;
    let used = step * lines.len() as f32;
    bottom -= (bottom - top - used).max(0.0) / 2.0;
    let first = bottom - used + size * 0.88;
    for (index, line) in lines.iter().enumerate() {
        let x = left + (wide - width(&BOLD, line, size)) / 2.0;
        write(
            &mut picture,
            &BOLD,
            line,
            size,
            x,
            first + step * index as f32,
            ink,
        );
    }
    picture
}

/// Chữ gõ bằng vài bộ gõ là chữ cái kèm dấu rời. Ghép lại thì font mới có đúng một hình cho mỗi chữ.
fn clean(text: &str) -> String {
    let composed: String = text
        .nfc()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<_> = composed.split_whitespace().collect();
    words.join(" ")
}

fn look_up(family: &'static Family, c: char) -> Option<(&'static FontRef<'static>, GlyphId)> {
    let mut found = family.iter().map(|font| (font, font.glyph_id(c)));
    found.find(|(_, glyph)| glyph.0 != 0)
}

/// Chữ không có trong font thì thay bằng dấu chấm giữa, để người đọc biết có gì đó ở đây.
fn glyph_of(family: &'static Family, c: char) -> (&'static FontRef<'static>, GlyphId) {
    look_up(family, c)
        .or_else(|| look_up(family, '·'))
        .unwrap_or((&family[0], GlyphId(0)))
}

/// Cỡ chữ theo điểm ảnh của một em, như CSS.
fn scale(font: &FontRef<'static>, size: f32) -> PxScale {
    let em = font.units_per_em().unwrap_or(2048.0);
    PxScale::from(size * font.height_unscaled() / em)
}

fn width(family: &'static Family, text: &str, size: f32) -> f32 {
    let advance = |c| {
        let (font, glyph) = glyph_of(family, c);
        font.as_scaled(scale(font, size)).h_advance(glyph)
    };
    text.chars().map(advance).sum()
}

fn fit(family: &'static Family, lines: &[String], wide: f32, most: f32, least: f32) -> f32 {
    let widest = lines.iter().map(|line| width(family, line, 100.0));
    let widest = widest.fold(1.0, f32::max);
    (wide / widest * 100.0).clamp(least, most)
}

fn shorten(family: &'static Family, text: &str, size: f32, wide: f32) -> String {
    if width(family, text, size) <= wide {
        return text.to_owned();
    }
    let mut kept: Vec<char> = text.chars().collect();
    while !kept.is_empty() {
        kept.pop();
        let line: String = kept.iter().collect::<String>().trim_end().to_owned() + "…";
        if width(family, &line, size) <= wide {
            return line;
        }
    }
    String::new()
}

/// Cỡ chữ lớn nhất còn vừa khung, và cách xuống dòng ở cỡ đó.
fn arrange(text: &str, wide: f32, high: f32) -> (f32, Vec<String>) {
    let mut size = 52.0_f32.min(high / 1.12);
    loop {
        let most = ((high / (size * 1.12)).floor() as usize).max(1);
        let lines = wrap(text, size, wide);
        let fits = lines.iter().all(|line| width(&BOLD, line, size) <= wide);
        if lines.len() <= most && fits {
            return (size, lines);
        }
        if size <= SMALLEST {
            // Vẫn không vừa: giữ các dòng đầu, dòng cuối cắt bằng dấu ba chấm.
            let rest = lines[most.min(lines.len()) - 1..].join(" ");
            let mut kept: Vec<_> = lines.into_iter().take(most - 1).collect();
            kept.push(rest);
            let kept = kept.iter().map(|line| shorten(&BOLD, line, size, wide));
            return (size, kept.collect());
        }
        size = (size - 1.0).max(SMALLEST);
    }
}

fn wrap(text: &str, size: f32, wide: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line) if width(&BOLD, &format!("{line} {word}"), size) <= wide => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

fn blend(picture: &mut RgbImage, x: i32, y: i32, ink: u32, cover: f32) {
    let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
        return;
    };
    if x >= SIZE || y >= SIZE || cover <= 0.0 {
        return;
    }
    let cover = cover.min(1.0);
    let ink = rgb(ink);
    let pixel = picture.get_pixel_mut(x, y);
    for (channel, ink) in pixel.0.iter_mut().zip(ink) {
        let mixed = f32::from(*channel) * (1.0 - cover) + f32::from(ink) * cover;
        *channel = mixed.round() as u8;
    }
}

/// `y` là đường chân chữ.
fn write(
    picture: &mut RgbImage,
    family: &'static Family,
    text: &str,
    size: f32,
    mut x: f32,
    y: f32,
    ink: u32,
) {
    for c in text.chars() {
        let (font, id) = glyph_of(family, c);
        let scaled = scale(font, size);
        let glyph = id.with_scale_and_position(scaled, point(x, y));
        x += font.as_scaled(scaled).h_advance(id);
        if let Some(outline) = font.outline_glyph(glyph) {
            let corner = outline.px_bounds().min;
            outline.draw(|dx, dy, cover| {
                let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
                blend(picture, px, py, ink, cover);
            });
        }
    }
}

type Segment = [f32; 4];

/// Các nét trên khung 24×24, theo hình của Lucide.
fn segments(glyph: Glyph) -> Vec<Segment> {
    let ring = |x: f32, y: f32, r: f32| {
        let at = move |i: i32| {
            let turn = std::f32::consts::TAU * i as f32 / 24.0;
            (x + r * turn.cos(), y + r * turn.sin())
        };
        (0..24).map(move |i| {
            let ((a, b), (c, d)) = (at(i), at(i + 1));
            [a, b, c, d]
        })
    };
    let lens =
        || ring(11.0, 11.0, 8.0).chain([[21.0, 21.0, 16.65, 16.65], [8.0, 11.0, 14.0, 11.0]]);
    match glyph {
        Glyph::Arrow(degrees) => {
            let turn = f32::from(degrees).to_radians();
            let spin = |x: f32, y: f32| {
                let (x, y) = (x - 12.0, y - 12.0);
                (
                    12.0 + x * turn.cos() - y * turn.sin(),
                    12.0 + x * turn.sin() + y * turn.cos(),
                )
            };
            let lines = [
                [12.0, 19.0, 12.0, 5.0],
                [5.0, 12.0, 12.0, 5.0],
                [12.0, 5.0, 19.0, 12.0],
            ];
            let spun = lines.map(|[a, b, c, d]| {
                let ((a, b), (c, d)) = (spin(a, b), spin(c, d));
                [a, b, c, d]
            });
            spun.into()
        }
        Glyph::Back => vec![[15.0, 18.0, 9.0, 12.0], [9.0, 12.0, 15.0, 6.0]],
        Glyph::Forward => vec![[9.0, 18.0, 15.0, 12.0], [15.0, 12.0, 9.0, 6.0]],
        Glyph::Go => vec![
            [6.0, 17.0, 11.0, 12.0],
            [11.0, 12.0, 6.0, 7.0],
            [13.0, 17.0, 18.0, 12.0],
            [18.0, 12.0, 13.0, 7.0],
        ],
        Glyph::Play => vec![
            [6.0, 3.5, 20.0, 12.0],
            [20.0, 12.0, 6.0, 20.5],
            [6.0, 20.5, 6.0, 3.5],
        ],
        Glyph::Pause => [6.0, 14.0]
            .into_iter()
            .flat_map(|x| {
                [
                    [x, 4.0, x + 4.0, 4.0],
                    [x + 4.0, 4.0, x + 4.0, 20.0],
                    [x + 4.0, 20.0, x, 20.0],
                    [x, 20.0, x, 4.0],
                ]
            })
            .collect(),
        Glyph::Stop => vec![
            [4.0, 4.0, 20.0, 4.0],
            [20.0, 4.0, 20.0, 20.0],
            [20.0, 20.0, 4.0, 20.0],
            [4.0, 20.0, 4.0, 4.0],
        ],
        Glyph::Home => vec![
            [3.0, 10.0, 12.0, 3.0],
            [12.0, 3.0, 21.0, 10.0],
            [3.0, 10.0, 3.0, 20.5],
            [3.0, 20.5, 21.0, 20.5],
            [21.0, 20.5, 21.0, 10.0],
            [9.0, 20.5, 9.0, 13.0],
            [9.0, 13.0, 15.0, 13.0],
            [15.0, 13.0, 15.0, 20.5],
        ],
        Glyph::ZoomIn => lens().chain([[11.0, 8.0, 11.0, 14.0]]).collect(),
        Glyph::ZoomOut => lens().collect(),
        Glyph::Previous => vec![
            [19.0, 20.0, 9.0, 12.0],
            [9.0, 12.0, 19.0, 4.0],
            [19.0, 4.0, 19.0, 20.0],
            [5.0, 19.0, 5.0, 5.0],
        ],
        Glyph::Next => vec![
            [5.0, 4.0, 15.0, 12.0],
            [15.0, 12.0, 5.0, 20.0],
            [5.0, 20.0, 5.0, 4.0],
            [19.0, 5.0, 19.0, 19.0],
        ],
    }
}

/// Nét 1,75 đầu tròn trên khung 24, phóng theo cỡ icon.
fn stroke(picture: &mut RgbImage, glyph: Glyph, left: f32, top: f32, size: f32, ink: u32) {
    let zoom = size / 24.0;
    let half = 1.75 * zoom / 2.0;
    let lines: Vec<Segment> = segments(glyph)
        .into_iter()
        .map(|[a, b, c, d]| {
            [
                left + a * zoom,
                top + b * zoom,
                left + c * zoom,
                top + d * zoom,
            ]
        })
        .collect();
    for y in 0..SIZE as i32 {
        for x in 0..SIZE as i32 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let near = lines.iter().map(|line| distance(px, py, line));
            let near = near.fold(f32::MAX, f32::min);
            blend(picture, x, y, ink, half + 0.5 - near);
        }
    }
}

fn distance(x: f32, y: f32, [a, b, c, d]: &Segment) -> f32 {
    let (dx, dy) = (c - a, d - b);
    let long = (dx * dx + dy * dy).max(f32::EPSILON);
    let along = (((x - a) * dx + (y - b) * dy) / long).clamp(0.0, 1.0);
    (x - a - along * dx).hypot(y - b - along * dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(face: &Face) -> RgbImage {
        let bytes = draw(face);
        let picture = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert_eq!(picture.dimensions(), (SIZE, SIZE));
        picture
    }

    #[test]
    fn every_vietnamese_letter_has_its_own_shape() {
        let letters = "aàáảãạăằắẳẵặâầấẩẫậđeèéẻẽẹêềếểễệiìíỉĩịoòóỏõọôồốổỗộơờớởỡợuùúủũụưừứửữựyỳýỷỹỵ";
        for c in letters.chars().chain(letters.to_uppercase().chars()) {
            assert!(
                look_up(&BOLD, c).is_some() && look_up(&MEDIUM, c).is_some(),
                "{c}"
            );
        }
        for c in "–•…·●“”₫✓".chars().filter(|c| *c != '●' && *c != '✓') {
            assert!(look_up(&BOLD, c).is_some(), "{c}");
        }
        // Chữ gõ kiểu dấu rời phải ra đúng ảnh như chữ dựng sẵn.
        let split: String = "Phỏng vấn".nfd().collect();
        assert_ne!(split, "Phỏng vấn");
        assert_eq!(draw(&Face::text(split)), draw(&Face::text("Phỏng vấn")));
        // Ký tự không có trong font thì vẫn vẽ được gì đó.
        assert_ne!(draw(&Face::text("漢")), draw(&Face::text("")));
    }

    #[test]
    fn text_stays_inside_the_button_at_a_readable_size() {
        let long = "Phóng sự dài về đường bay đêm nối Đà Nẵng với những hòn đảo xa bờ nhất";
        for text in [
            "GO",
            "02:18",
            "Phỏng vấn khách mời",
            long,
            "Nghiêngnghiêngnghiêngnghiêng",
        ] {
            let (size, lines) = arrange(text, SIZE as f32 - 2.0 * EDGE, 100.0);
            assert!(size >= SMALLEST, "{text}: {size}");
            for line in &lines {
                assert!(
                    width(&BOLD, line, size) <= SIZE as f32 - 2.0 * EDGE + 0.5,
                    "{line}"
                );
            }
            let picture = open(&Face::text(text).caption("HIỆN TẠI"));
            let back = *picture.get_pixel(0, 0);
            for i in 0..SIZE {
                for (x, y) in [(i, 2), (i, SIZE - 3), (2, i), (SIZE - 3, i)] {
                    assert_eq!(*picture.get_pixel(x, y), back, "{text} chạm mép ở {x},{y}");
                }
            }
        }
        assert!(arrange(long, 126.0, 100.0).1.last().unwrap().ends_with('…'));
        assert!(arrange("02:18", 126.0, 100.0).0 > 44.0, "đồng hồ phải to");
    }

    #[test]
    fn tones_and_stripes_show() {
        let live = open(&Face::text("00:07").tone(Tone::Live));
        assert_eq!(live.get_pixel(0, 0).0, [200, 30, 30]);
        let striped = Face {
            stripe: Some(0x3b82f6),
            ..Face::text("Cam 1")
        };
        assert_eq!(open(&striped).get_pixel(3, 70).0, [59, 130, 246]);
        let png = image::load_from_memory(&color_png(0xff_2563eb))
            .unwrap()
            .into_rgb8();
        assert_eq!(png.get_pixel(5, 5).0, [37, 99, 235]);
    }
}
