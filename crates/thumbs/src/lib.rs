//! Ảnh thu nhỏ của input. vMix không đưa ảnh qua API, nên ảnh đọc từ DP Thumbnail Server
//! chạy trên máy vMix. Crate này chỉ đọc, không yêu cầu máy chủ chụp lại.

use std::{collections::BTreeMap, io::Cursor, sync::Arc, time::Duration};

use image::{ImageFormat, ImageReader, codecs::jpeg::JpegEncoder};
use reqwest::{Response, StatusCode, header};
use serde_json::Value;

/// Ảnh JPEG, không lớn hơn [`WIDTH`]×[`HEIGHT`].
pub type Thumb = Arc<[u8]>;
/// Ảnh theo khóa GUID của input.
pub type Thumbs = BTreeMap<String, Thumb>;

pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 180;
/// Máy chủ không có ffmpeg trả ảnh nguyên cỡ, khoảng nửa MB.
const MAX_BODY: usize = 16 * 1024 * 1024;
/// Ảnh đúng cỡ nhưng nặng hơn mức này thì nén lại, để 200 input chỉ chiếm tối đa vài chục MB.
const MAX_KEPT: usize = 100_000;

/// Khóa được ghép vào địa chỉ và tên file trong gói ZIP, nên chỉ nhận chữ, số và gạch nối.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn decode(bytes: &[u8]) -> Option<(ImageFormat, image::DynamicImage)> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let format = reader.format()?;
    Some((format, reader.decode().ok()?))
}

/// Cạnh dài nhất của logo đội.
const LOGO: u32 = 512;

/// Đọc ảnh JPEG hoặc PNG do người dùng chọn làm logo và ghi lại thành PNG, giữ nền trong. Ghi lại
/// từ các điểm ảnh, nên những gì khác nằm trong file gốc không đi theo. `None` nếu không phải ảnh.
pub fn logo(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = decode(bytes)?.1;
    let small = match picture.width().max(picture.height()) > LOGO {
        true => picture.thumbnail(LOGO, LOGO),
        false => picture,
    };
    let mut out = Cursor::new(Vec::new());
    small
        .into_rgba8()
        .write_to(&mut out, ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

/// Đọc ảnh JPEG hoặc PNG và thu về cỡ thu nhỏ. `None` nếu không phải ảnh.
pub fn shrink(bytes: &[u8]) -> Option<Thumb> {
    let (format, picture) = decode(bytes)?;
    let fits = picture.width() <= WIDTH && picture.height() <= HEIGHT;
    if format == ImageFormat::Jpeg && fits && bytes.len() <= MAX_KEPT {
        return Some(bytes.into());
    }
    let small = if fits {
        picture
    } else {
        picture.thumbnail(WIDTH, HEIGHT)
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&small.into_rgb8())
        .ok()?;
    Some(out.into())
}

pub enum Fetched {
    Image {
        thumb: Thumb,
        /// `Last-Modified` của máy chủ, gửi lại ở lần đọc sau để khỏi tải ảnh không đổi.
        stamp: Option<String>,
    },
    /// Ảnh chưa đổi từ `stamp`.
    Same,
    /// Máy chủ có trả lời nhưng không có ảnh cho input này.
    Missing,
    /// Không có máy chủ ảnh ở địa chỉ này.
    Unreachable,
}

/// Một mục Video List theo máy chủ ảnh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteItem {
    /// Tên file, có thể rỗng.
    pub name: String,
    pub duration_ms: Option<u64>,
}

/// Đọc `items.json`. Cấu trúc thật chưa được đối chiếu với DP Thumbnail Server, nên nhận cả
/// danh sách trần lẫn `{"items": […]}`, và bỏ qua những gì không hiểu.
fn parse_items(body: &[u8]) -> Option<Vec<RemoteItem>> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let items = body.as_array().or_else(|| body.get("items")?.as_array())?;
    let text = |item: &Value, names: &[&str]| {
        let found = names.iter().find_map(|name| item.get(name)?.as_str());
        found.unwrap_or_default().to_owned()
    };
    let items = items.iter().map(|item| {
        let path = text(item, &["name", "title", "path", "file"]);
        let ms = ["durationMs", "duration_ms"];
        let ms = ms.iter().find_map(|name| item.get(name)?.as_f64());
        let seconds = item.get("duration").and_then(Value::as_f64);
        let ms = ms.or(seconds.map(|s| s * 1000.0));
        RemoteItem {
            name: path.rsplit(['\\', '/']).next().unwrap_or_default().into(),
            duration_ms: ms.filter(|ms| *ms >= 1.0).map(|ms| ms.round() as u64),
        }
    });
    Some(items.collect())
}

async fn read_body(mut response: Response) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len() + chunk.len() > MAX_BODY {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

#[derive(Clone)]
pub struct ThumbClient(reqwest::Client);

impl ThumbClient {
    pub fn new(timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            // Ngắn hơn hẳn thời gian chờ chung, để "không có máy chủ" không bị lẫn với "trả lời chậm".
            .connect_timeout((timeout / 2).min(Duration::from_secs(2)))
            .no_proxy()
            .build()
            .expect("cấu hình HTTP client cố định luôn hợp lệ");
        Self(client)
    }

    /// Danh sách mục của một Video List. `None` khi máy chủ không có hoặc trả lời lạ.
    pub async fn items(&self, host: &str, port: u16, key: &str) -> Option<Vec<RemoteItem>> {
        if !valid_key(key) {
            return None;
        }
        let url = format!("http://{host}:{port}/key/{key}/items.json");
        let response = self.0.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        parse_items(&read_body(response).await?)
    }

    /// Ảnh của input, hoặc của mục thứ `item` (tính từ 1) nếu input là Video List.
    pub async fn fetch(
        &self,
        host: &str,
        port: u16,
        key: &str,
        item: Option<usize>,
        stamp: Option<&str>,
    ) -> Fetched {
        if !valid_key(key) {
            return Fetched::Missing;
        }
        let item = item.map(|n| format!("/item/{n}")).unwrap_or_default();
        let mut request = self
            .0
            .get(format!("http://{host}:{port}/key/{key}{item}.jpg"));
        if let Some(stamp) = stamp {
            request = request.header(header::IF_MODIFIED_SINCE, stamp);
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) if error.is_connect() => return Fetched::Unreachable,
            Err(_) => return Fetched::Missing,
        };
        if response.status() == StatusCode::NOT_MODIFIED {
            return Fetched::Same;
        }
        if !response.status().is_success() {
            return Fetched::Missing;
        }
        let stamp = response
            .headers()
            .get(header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let Some(body) = read_body(response).await else {
            return Fetched::Missing;
        };
        match tokio::task::spawn_blocking(move || shrink(&body)).await {
            Ok(Some(thumb)) => Fetched::Image { thumb, stamp },
            _ => Fetched::Missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage};

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(RgbImage::new(width, height))
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    fn size(thumb: &[u8]) -> (u32, u32) {
        let picture = image::load_from_memory_with_format(thumb, ImageFormat::Jpeg).unwrap();
        (picture.width(), picture.height())
    }

    #[test]
    fn shrinks_large_pictures_and_keeps_small_ones() {
        let big = shrink(&encoded(1920, 1080, ImageFormat::Jpeg)).unwrap();
        assert_eq!(size(&big), (320, 180));
        let tall = shrink(&encoded(600, 1200, ImageFormat::Png)).unwrap();
        assert_eq!(size(&tall), (90, 180), "giữ tỷ lệ");
        let png = shrink(&encoded(32, 18, ImageFormat::Png)).unwrap();
        assert_eq!(size(&png), (32, 18), "ảnh nhỏ không bị phóng to");
        let small = encoded(320, 180, ImageFormat::Jpeg);
        assert_eq!(&shrink(&small).unwrap()[..], small, "không nén lại");
        let heavy = [&small[..], &[0; MAX_KEPT]].concat();
        assert!(shrink(&heavy).unwrap().len() < MAX_KEPT);
    }

    #[test]
    fn reads_item_lists_in_the_shapes_we_expect() {
        let item = |name: &str, duration_ms| RemoteItem {
            name: name.into(),
            duration_ms,
        };
        let bare = r#"[{"name":"a.mp4","duration":12.48},{"path":"D:\\QC\\b.mov"},{"duration":0}]"#;
        assert_eq!(
            parse_items(bare.as_bytes()).unwrap(),
            [
                item("a.mp4", Some(12_480)),
                item("b.mov", None),
                item("", None)
            ]
        );
        let wrapped = r#"{"items":[{"title":"c","durationMs":5000}]}"#;
        assert_eq!(
            parse_items(wrapped.as_bytes()).unwrap(),
            [item("c", Some(5000))]
        );
        for bad in ["", "<html>", "{}", "12"] {
            assert_eq!(parse_items(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        let cut = &encoded(320, 180, ImageFormat::Png)[..40];
        for bytes in [&b""[..], b"<html></html>", b"\0\0\0", cut] {
            assert!(shrink(bytes).is_none());
        }
        assert!(valid_key("5e1f0000-0000-4000-8000-000000000001"));
        for key in ["", "../a", "a/b", "a b", "a?b", "khóa"] {
            assert!(!valid_key(key), "{key}");
        }
    }
}
