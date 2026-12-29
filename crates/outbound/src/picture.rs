//! Hỏi camera từng ảnh JPEG qua HTTP.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url, header, redirect::Policy};

use crate::{
    Exit, Refusal,
    place::{PictureKind, Place, plain},
};

/// Ảnh 4K chất lượng cao khoảng 5 MB.
const LARGEST: usize = 8 * 1024 * 1024;

/// Vì sao chưa có hình. Không kèm chữ nào của địa chỉ, vì địa chỉ có thể chứa mật khẩu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureFault {
    Refused(Refusal),
    /// Không phải `http://`, `rtsp://` hay `srt://`, hoặc viết sai.
    BadUrl,
    /// Không nối được tới camera.
    Offline,
    /// Nối được mà không có trả lời.
    Silent,
    /// Camera đòi đăng nhập, hoặc sai tên và mật khẩu.
    Login,
    /// Camera bảo sang địa chỉ khác. App không đi theo.
    Moved,
    /// Camera trả lời là không có.
    Missing,
    /// Thứ nhận được không phải ảnh JPEG hay video đọc được.
    NotPicture,
    /// Chưa có ffmpeg trên máy này.
    NoFfmpeg,
    /// Camera đòi giữ hình lại quá lâu trước khi đưa ra.
    Slow,
    /// ffmpeg dừng giữa chừng.
    Stopped,
}

impl From<Refusal> for PictureFault {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Đường lấy ảnh từ đúng một camera đã được phép.
pub struct Pictures {
    exit: Exit,
    client: Client,
    url: Url,
    host: String,
    port: u16,
    login: Option<(String, String)>,
}

impl Exit {
    /// Loại địa chỉ hình, sau khi kiểm xem có được phép nối hay không. Không gửi gì.
    pub fn check_picture(&self, url: &str) -> Result<PictureKind, PictureFault> {
        let place = Place::read(url)?;
        self.check(&place.host, place.port)?;
        Ok(place.kind)
    }

    /// Địa chỉ `http://` trả về mỗi lần một ảnh JPEG.
    pub fn pictures(&self, url: &str, limit: Duration) -> Result<Pictures, PictureFault> {
        let place = Place::read(url)?;
        if place.kind != PictureKind::Http {
            return Err(PictureFault::BadUrl);
        }
        let address = self.check(&place.host, place.port)?;
        let url = format!("http://{}:{}{}", place.host, place.port, place.path);
        let url = Url::parse(&url).map_err(|_| PictureFault::BadUrl)?;
        let client = Client::builder()
            .timeout(limit)
            // Windows thử cổng đóng tới hai giây. Tách riêng để biết là không nối được, chứ không
            // phải camera nối được mà im.
            .connect_timeout(limit * 7 / 10)
            .no_proxy()
            .redirect(Policy::none())
            .resolve(&place.host, address)
            .pool_max_idle_per_host(1)
            .build()
            .map_err(|_| PictureFault::Offline)?;
        let login = !(place.user.is_empty() && place.password.is_empty());
        Ok(Pictures {
            exit: self.clone(),
            client,
            url,
            host: place.host,
            port: place.port,
            login: login.then(|| (plain(&place.user), plain(&place.password))),
        })
    }
}

impl Pictures {
    /// Ảnh lúc này của camera.
    pub async fn next(&self) -> Result<Vec<u8>, PictureFault> {
        self.exit.check(&self.host, self.port)?;
        let mut request = self.client.get(self.url.clone());
        if let Some((user, password)) = &self.login {
            request = request.basic_auth(user, Some(password));
        }
        let lost = |error: reqwest::Error| match error.is_connect() {
            true => PictureFault::Offline,
            false => PictureFault::Silent,
        };
        let mut answer = request.send().await.map_err(lost)?;
        match answer.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(PictureFault::Login),
            status if status.is_redirection() => return Err(PictureFault::Moved),
            _ => return Err(PictureFault::Missing),
        }
        // Luồng MJPEG không bao giờ kết thúc, nên đừng chờ hết.
        let kind = answer.headers().get(header::CONTENT_TYPE);
        let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        if kind.starts_with("multipart/") || kind.starts_with("text/") {
            return Err(PictureFault::NotPicture);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(lost)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > LARGEST {
                return Err(PictureFault::NotPicture);
            }
        }
        match bytes.starts_with(&[0xff, 0xd8]) {
            true => Ok(bytes),
            false => Err(PictureFault::NotPicture),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// Cổng không có ai nghe phải được nói là không nối được, để người dùng đi kiểm tra đúng chỗ.
    #[tokio::test]
    async fn a_closed_port_is_offline_not_silent() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        let url = format!("http://a:b@127.0.0.1:{port}/a.jpg");
        let pictures = Exit::new(|| false)
            .pictures(&url, Duration::from_secs(1))
            .unwrap();
        // Có người nghe nhưng không bao giờ trả lời.
        assert_eq!(pictures.next().await, Err(PictureFault::Silent));
        drop(closed);
        let begun = Instant::now();
        println!(
            "{:?}",
            pictures.client.get(pictures.url.clone()).send().await
        );
        assert_eq!(pictures.next().await, Err(PictureFault::Offline));
        assert!(begun.elapsed() < Duration::from_secs(3));
    }
}
