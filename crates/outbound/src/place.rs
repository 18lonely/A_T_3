//! Địa chỉ hình của camera do người dùng nhập, đã tách từng phần và kiểm từng phần.
//!
//! Không có `Debug` hay `Display`: địa chỉ có thể chứa mật khẩu, nên không được lọt vào nhật ký hay
//! thông báo lỗi.

use reqwest::Url;

use crate::PictureFault;

const LONGEST: usize = 500;
/// Tham số SRT được giữ lại. Những tham số khác có thể đổi hẳn cách nối, ví dụ mở cổng chờ người lạ
/// nối vào. Độ trễ do app đặt, vì hình trễ thì không lái an toàn được.
const SRT: [&str; 3] = ["streamid", "passphrase", "pbkeylen"];
/// Chờ gói gửi lại chừng này, micro giây. Đủ cho mạng trong trường quay.
const SRT_OPEN: &str = "?mode=caller&latency=40000";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    /// Mỗi lần hỏi được một ảnh JPEG.
    Http,
    Rtsp,
    Srt,
}

#[derive(Clone)]
pub(crate) struct Place {
    pub kind: PictureKind,
    pub host: String,
    pub port: u16,
    /// Còn ở dạng mã hóa phần trăm.
    pub user: String,
    pub password: String,
    /// Đường dẫn và phần sau dấu hỏi, bắt đầu bằng `/` hoặc rỗng.
    pub path: String,
}

impl Place {
    pub fn read(text: &str) -> Result<Self, PictureFault> {
        let text = text.trim();
        if text.len() > LONGEST || text.contains(|c: char| c.is_control() || c.is_whitespace()) {
            return Err(PictureFault::BadUrl);
        }
        let url = Url::parse(text).map_err(|_| PictureFault::BadUrl)?;
        let (kind, usual) = match url.scheme() {
            "http" => (PictureKind::Http, Some(80)),
            "rtsp" => (PictureKind::Rtsp, Some(554)),
            "srt" => (PictureKind::Srt, None),
            _ => return Err(PictureFault::BadUrl),
        };
        let host = url.host_str().filter(|host| !host.is_empty());
        let port = url.port().or(usual);
        let (Some(host), Some(port)) = (host, port) else {
            return Err(PictureFault::BadUrl);
        };
        let path = match (kind, url.query()) {
            (PictureKind::Srt, query) => {
                let pairs = query.unwrap_or_default().split('&');
                let kept = pairs.filter(|pair| {
                    let name = pair.split_once('=').map_or("", |(name, _)| name);
                    SRT.contains(&name)
                });
                kept.fold(SRT_OPEN.to_owned(), |all, pair| all + "&" + pair)
            }
            (_, Some(query)) => format!("{}?{query}", url.path()),
            (_, None) => url.path().to_owned(),
        };
        Ok(Self {
            kind,
            host: host.to_owned(),
            port,
            user: url.username().to_owned(),
            password: url.password().unwrap_or_default().to_owned(),
            path,
        })
    }

    /// Địa chỉ đưa cho ffmpeg: cùng nội dung, nhưng trỏ vào cổng trung gian trên máy này.
    pub fn through(&self, port: u16) -> String {
        let scheme = match self.kind {
            PictureKind::Http => "http",
            PictureKind::Rtsp => "rtsp",
            PictureKind::Srt => "srt",
        };
        let login = match (self.kind, self.user.as_str(), self.password.as_str()) {
            (PictureKind::Srt, ..) | (_, "", "") => String::new(),
            (_, user, "") => format!("{user}@"),
            (_, user, password) => format!("{user}:{password}@"),
        };
        format!("{scheme}://{login}127.0.0.1:{port}{}", self.path)
    }
}

/// Đổi `%2F` về `/`. Chỗ viết sai thì giữ nguyên.
pub(crate) fn plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<Place> {
        Place::read(text).ok()
    }

    #[test]
    fn takes_an_address_apart() {
        let place = read(" rtsp://may%20quay:bi%3Amat@192.168.1.9/luong/1?kenh=2 ").unwrap();
        assert_eq!((place.host.as_str(), place.port), ("192.168.1.9", 554));
        assert_eq!(plain(&place.password), "bi:mat");
        assert_eq!(
            place.through(9000),
            "rtsp://may%20quay:bi%3Amat@127.0.0.1:9000/luong/1?kenh=2"
        );
        assert_eq!(read("http://127.0.0.1/anh.jpg").unwrap().port, 80);
        assert_eq!(read("http://[::1]:81/a").unwrap().host, "[::1]");
        assert_eq!(plain("100%"), "100%");
        assert_eq!(plain("%zz%41"), "%zzA");
    }

    #[test]
    fn hostile_addresses_do_not_become_something_else() {
        for bad in [
            "",
            "-i",
            "-f lavfi -i testsrc",
            "file:///c:/windows/win.ini",
            "concat:rtsp://127.0.0.1/a|file:c:/x",
            "https://127.0.0.1/a.jpg",
            "rtsps://127.0.0.1/a",
            "udp://127.0.0.1:5000",
            "pipe:0",
            "\\\\may-khac\\chung\\a.jpg",
            "srt://127.0.0.1",
            "rtsp:///a",
            "rtsp://127.0.0.1/a -y c:\\x.txt",
            "rtsp://127.0.0.1/a\n-y",
            "rtsp://127.0.0.1/a\0b",
        ] {
            assert!(read(bad).is_none(), "{bad:?}");
        }
        // Đích luôn là cổng trung gian, dù người dùng viết thế nào.
        for text in [
            "rtsp://127.0.0.1@192.168.1.9:8554/a",
            "rtsp://a:b@c@192.168.1.9:8554/a",
            "rtsp://192.168.1.9:8554/a?x=rtsp://10.0.0.1/",
        ] {
            let place = read(text).unwrap();
            assert_eq!((place.host.as_str(), place.port), ("192.168.1.9", 8554));
            let through = Url::parse(&place.through(9000)).unwrap();
            assert_eq!(through.host_str(), Some("127.0.0.1"), "{text}");
            assert_eq!(through.port(), Some(9000));
        }
        // SRT không được mở cổng chờ, và chỉ giữ tham số đã biết.
        let text =
            "srt://127.0.0.1:9000?mode=listener&passphrase=a%26b&adapter=0.0.0.0&latency=120";
        assert_eq!(
            read(text).unwrap().through(7),
            "srt://127.0.0.1:7?mode=caller&latency=40000&passphrase=a%26b"
        );
    }
}
