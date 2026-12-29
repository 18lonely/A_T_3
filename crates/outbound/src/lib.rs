//! Chốt duy nhất cho mọi gói tin tới camera VISCA và thiết bị tally.
//!
//! Chỉ các kiểu trong crate này mở được socket, và chúng chỉ sinh ra từ [`Exit`]. Nơi khác không
//! có cách nào gửi mà không qua đây. Chốt được hỏi lại trước **từng** gói, vì app có thể vừa vào
//! Mock Mode.

mod picture;
mod place;
mod video;

pub use picture::{PictureFault, Pictures};
pub use place::PictureKind;
pub use video::{Shape, Still, Video};

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use reqwest::{Method, Url, redirect::Policy};
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpSocket, TcpStream, UdpSocket},
    time::timeout,
};
use ts_rs::TS;

/// Các thiết bị thật được phép nhận gói tin: địa chỉ IP và cổng, ví dụ
/// `("192.168.1.50", 52381)`. Đang để trống nên chỉ gửi được tới chính máy này. Chỉ thêm sau khi
/// người dùng đồng ý đúng thiết bị đó, không đưa ra Cài đặt.
const REAL_DEVICES: &[(&str, u16)] = &[];

/// Vì sao không được gửi tới một đích.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Refusal {
    /// Mock Mode không gửi gì ra ngoài (BR-25).
    Mock,
    /// Đích không nằm trong danh sách được phép.
    Locked,
    /// Đích không phải địa chỉ IP. App không hỏi DNS, vì chính câu hỏi đó cũng là một gói tin
    /// ra mạng, và câu trả lời có thể đổi sau khi đã kiểm.
    BadAddress,
}

/// Vì sao một gói chưa tới nơi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Refused(Refusal),
    /// Chắc chắn chưa gửi được.
    NotSent(String),
    /// Đã gửi nhưng không có trả lời.
    Unknown(String),
    /// Bên kia trả lời là lỗi.
    Rejected(String),
}

impl From<Refusal> for Fault {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

/// Địa chỉ được phép gửi tới. `real` tách ra để kiểm thử được cả lúc danh sách có máy.
fn allowed(real: &[(&str, u16)], host: &str, port: u16) -> Result<SocketAddr, Refusal> {
    let host = host.trim();
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    // `localhost` luôn là 127.0.0.1, không theo file hosts của Windows.
    let ip = match host.eq_ignore_ascii_case("localhost") {
        true => IpAddr::V4(Ipv4Addr::LOCALHOST),
        false => bare
            .unwrap_or(host)
            .parse()
            .map_err(|_| Refusal::BadAddress)?,
    };
    if port == 0 {
        return Err(Refusal::BadAddress);
    }
    // `::ffff:192.168.1.5` là một địa chỉ IPv4 viết kiểu khác.
    let ip = ip.to_canonical();
    let listed = real
        .iter()
        .any(|(host, p)| *p == port && host.parse() == Ok(ip));
    match ip.is_loopback() || listed {
        true => Ok(SocketAddr::new(ip, port)),
        false => Err(Refusal::Locked),
    }
}

/// Lối ra duy nhất. `mock` cho biết app có đang ở Mock Mode hay không.
#[derive(Clone)]
pub struct Exit {
    mock: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Exit {
    pub fn new(mock: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self {
            mock: Arc::new(mock),
        }
    }

    fn awake(&self) -> Result<(), Refusal> {
        match (self.mock)() {
            true => Err(Refusal::Mock),
            false => Ok(()),
        }
    }

    /// Có được gửi tới đây lúc này hay không, để giao diện nói trước. Không gửi gì.
    pub fn check(&self, host: &str, port: u16) -> Result<SocketAddr, Refusal> {
        let address = allowed(REAL_DEVICES, host, port)?;
        self.awake()?;
        Ok(address)
    }

    /// Như [`Exit::check`], cho một địa chỉ web.
    pub fn check_url(&self, url: &str) -> Result<SocketAddr, Refusal> {
        let (_, address) = parse_url(url)?;
        self.awake()?;
        Ok(address)
    }

    pub async fn udp(&self, host: &str, port: u16) -> Result<Udp, Fault> {
        let address = self.check(host, port)?;
        let open = async {
            let socket = UdpSocket::bind(from(address)).await?;
            socket.connect(address).await?;
            Ok::<_, io::Error>(socket)
        };
        Ok(Udp {
            socket: open.await.map_err(not_sent)?,
            exit: self.clone(),
        })
    }

    pub async fn tcp(&self, host: &str, port: u16, limit: Duration) -> Result<Tcp, Fault> {
        let address = self.check(host, port)?;
        let open = async {
            let socket = match address {
                SocketAddr::V4(_) => TcpSocket::new_v4()?,
                SocketAddr::V6(_) => TcpSocket::new_v6()?,
            };
            let stream = socket.connect(address).await?;
            stream.set_nodelay(true)?;
            Ok::<_, io::Error>(stream)
        };
        let stream = timeout(limit, open).await;
        Ok(Tcp {
            stream: stream
                .map_err(|_| Fault::NotSent("Hết giờ chờ.".into()))?
                .map_err(not_sent)?,
            limit,
            exit: self.clone(),
        })
    }

    /// Gửi một yêu cầu web. Không đi theo chuyển hướng, không qua proxy.
    pub async fn http(
        &self,
        method: &str,
        url: &str,
        body: &str,
        limit: Duration,
    ) -> Result<(), Fault> {
        let (url, address) = parse_url(url)?;
        self.awake()?;
        let method = Method::from_bytes(method.as_bytes())
            .map_err(|_| Fault::NotSent(format!("phương thức {method}")))?;
        let host = url.host_str().unwrap_or_default().to_owned();
        let client = reqwest::Client::builder()
            .timeout(limit)
            .no_proxy()
            .redirect(Policy::none())
            // Nối tới đúng địa chỉ vừa kiểm, không để ai phân giải lại tên.
            .resolve(&host, address)
            .pool_max_idle_per_host(0)
            .build()
            .map_err(|error| Fault::NotSent(cause(&error)))?;
        let mut request = client.request(method, url);
        if !body.is_empty() {
            request = request.body(body.to_owned());
        }
        let answer = match request.send().await {
            Ok(answer) => answer,
            Err(error) if error.is_connect() || error.is_builder() => {
                return Err(Fault::NotSent(cause(&error)));
            }
            Err(error) => return Err(Fault::Unknown(cause(&error))),
        };
        match answer.status().is_success() {
            true => Ok(()),
            false => Err(Fault::Rejected(format!(
                "HTTP {}",
                answer.status().as_u16()
            ))),
        }
    }
}

/// Đích trên máy này thì gửi từ địa chỉ loopback, để Windows không coi app là đang mở cổng.
fn from(to: SocketAddr) -> SocketAddr {
    match to {
        SocketAddr::V4(a) if a.ip().is_loopback() => (Ipv4Addr::LOCALHOST, 0).into(),
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(a) if a.ip().is_loopback() => (std::net::Ipv6Addr::LOCALHOST, 0).into(),
        SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    }
}

fn parse_url(url: &str) -> Result<(Url, SocketAddr), Refusal> {
    // Cùng bộ đọc với nơi gửi, nên cách viết lạ của địa chỉ không lách được.
    let url = Url::parse(url.trim()).map_err(|_| Refusal::BadAddress)?;
    if url.scheme() != "http" {
        return Err(Refusal::BadAddress);
    }
    let host = url.host_str().ok_or(Refusal::BadAddress)?;
    let port = url.port_or_known_default().ok_or(Refusal::BadAddress)?;
    let address = allowed(REAL_DEVICES, host, port)?;
    Ok((url, address))
}

fn not_sent(error: io::Error) -> Fault {
    Fault::NotSent(error.to_string())
}

fn cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

/// Đường UDP tới đúng một đích đã được phép.
pub struct Udp {
    socket: UdpSocket,
    exit: Exit,
}

impl Udp {
    pub async fn send(&self, bytes: &[u8]) -> Result<(), Fault> {
        self.exit.awake()?;
        self.socket.send(bytes).await.map_err(not_sent)?;
        Ok(())
    }

    /// Gói trả lời kế tiếp từ đúng đích đó.
    pub async fn receive(&self) -> io::Result<Vec<u8>> {
        let mut buffer = [0; 1500];
        let length = self.socket.recv(&mut buffer).await?;
        Ok(buffer[..length].to_vec())
    }
}

/// Đường TCP tới đúng một đích đã được phép.
pub struct Tcp {
    stream: TcpStream,
    limit: Duration,
    exit: Exit,
}

impl Tcp {
    pub async fn send(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        self.exit.awake()?;
        match timeout(self.limit, self.stream.write_all(bytes)).await {
            Ok(result) => result.map_err(not_sent),
            Err(_) => Err(Fault::Unknown("Hết giờ chờ.".into())),
        }
    }

    /// Phần dữ liệu kế tiếp. Rỗng là bên kia đã đóng.
    pub async fn receive(&mut self) -> io::Result<Vec<u8>> {
        let mut buffer = [0; 1500];
        let length = self.stream.read(&mut buffer).await?;
        Ok(buffer[..length].to_vec())
    }

    /// Báo đã gửi xong và chờ dữ liệu rời máy.
    pub async fn finish(mut self) {
        let _ = timeout(self.limit, self.stream.shutdown()).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn only_this_machine_until_a_device_is_agreed() {
        for host in ["127.0.0.1", "127.9.0.1", "LocalHost", "::1", "[::1]"] {
            assert!(allowed(REAL_DEVICES, host, 52381).is_ok(), "{host}");
        }
        let mapped = allowed(REAL_DEVICES, "::ffff:127.0.0.1", 1).unwrap();
        assert_eq!(mapped.to_string(), "127.0.0.1:1");
        for host in [
            "192.168.1.50",
            "0.0.0.0",
            "255.255.255.255",
            "239.0.0.1",
            "10.0.0.1",
            "::ffff:192.168.1.50",
            "fe80::1",
            "::",
        ] {
            assert_eq!(
                allowed(REAL_DEVICES, host, 52381),
                Err(Refusal::Locked),
                "{host}"
            );
        }
        // Tên máy thì không hỏi DNS, kể cả tên có thể trỏ về chính máy này.
        for host in ["camera-1", "localhost.vn", "127.0.0.1.nip.io", "", "127.1"] {
            assert_eq!(
                allowed(REAL_DEVICES, host, 52381),
                Err(Refusal::BadAddress),
                "{host}"
            );
        }
        assert_eq!(allowed(&[], "127.0.0.1", 0), Err(Refusal::BadAddress));
        // Khi cho phép một thiết bị thì chỉ đúng địa chỉ và đúng cổng đó.
        let real = [("192.168.1.50", 52381)];
        assert!(allowed(&real, "192.168.1.50", 52381).is_ok());
        for (host, port) in [("192.168.1.50", 1259), ("192.168.1.5", 52381)] {
            assert_eq!(allowed(&real, host, port), Err(Refusal::Locked));
        }
    }

    #[test]
    fn web_addresses_are_read_the_way_they_are_sent() {
        let exit = Exit::new(|| false);
        for url in [
            "http://127.0.0.1:9000/a",
            "http://localhost/x",
            "http://2130706433/",
        ] {
            assert!(exit.check_url(url).is_ok(), "{url}");
        }
        for (url, why) in [
            ("http://127.0.0.1@192.168.1.9/", Refusal::Locked),
            ("http://3232235786/", Refusal::Locked),
            ("http://may-khac/", Refusal::BadAddress),
            ("https://127.0.0.1/", Refusal::BadAddress),
            ("file:///c:/x", Refusal::BadAddress),
            ("không phải", Refusal::BadAddress),
        ] {
            assert_eq!(exit.check_url(url), Err(why), "{url}");
        }
    }

    #[tokio::test]
    async fn mock_mode_closes_links_that_are_already_open() {
        let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        other
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let port = other.local_addr().unwrap().port();
        let mock = Arc::<AtomicBool>::default();
        let flag = mock.clone();
        let exit = Exit::new(move || flag.load(Ordering::Relaxed));
        let link = exit.udp("localhost", port).await.unwrap();
        link.send(b"a").await.unwrap();
        mock.store(true, Ordering::Relaxed);
        assert_eq!(link.send(b"b").await, Err(Fault::Refused(Refusal::Mock)));
        assert!(matches!(
            exit.udp("127.0.0.1", port).await,
            Err(Fault::Refused(Refusal::Mock))
        ));
        let mut buffer = [0; 8];
        assert_eq!(other.recv(&mut buffer).unwrap(), 1);
        assert!(other.recv(&mut buffer).is_err(), "Mock Mode vẫn gửi");
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let hits = Arc::<AtomicUsize>::default();
        let count = hits.clone();
        let target = axum::Router::new().fallback(move || {
            count.fetch_add(1, Ordering::Relaxed);
            async { "" }
        });
        let second = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let place = format!("http://{}/", second.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(second, target).await });
        let first = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/den", first.local_addr().unwrap());
        let moved = axum::Router::new().fallback(move || {
            let place = place.clone();
            async move { axum::response::Redirect::temporary(&place) }
        });
        tokio::spawn(async move { axum::serve(first, moved).await });
        let exit = Exit::new(|| false);
        let sent = exit.http("GET", &url, "", Duration::from_secs(2)).await;
        assert_eq!(sent, Err(Fault::Rejected("HTTP 307".into())));
        assert_eq!(hits.load(Ordering::Relaxed), 0);
    }
}
