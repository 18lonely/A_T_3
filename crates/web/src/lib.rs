//! Web Controller: HTTP API, SSE và trang điều khiển cho máy tính bảng (F-30, F-31).
//!
//! Máy chủ không tự giữ trạng thái nghiệp vụ nào. Mọi lệnh đi qua cùng bộ phát, cùng hàng lệnh
//! và cùng khóa `Gate` với app, chỉ khác tên nguồn trong nhật ký.

mod access;
mod api;
mod deck;
mod events;
mod guard;
mod score;
mod status;
mod surface;
mod view;

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use app_core::{ConnectionView, EditPlan, LevelReader, Player, Ptz, Scoreboard, ThumbStore};
use serde::Serialize;
use tokio::{sync::watch, task::JoinHandle};
use ts_rs::TS;

pub use access::{Access, Denied};
pub use events::{VmixPatch, WebEvent};
pub use status::PlanStatus;
pub use surface::Surface;
pub use view::{WebAddress, WebView, addresses};

pub const DEFAULT_PORT: u16 = 8570;

type Assets = Box<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

/// Những gì máy chủ cần từ app.
pub struct Hub {
    pub player: Player,
    pub ptz: Ptz,
    pub score: Scoreboard,
    pub connection: watch::Receiver<Arc<ConnectionView>>,
    pub levels: LevelReader,
    pub thumbs: Arc<ThumbStore>,
    pub access: Arc<Access>,
    /// Sửa kế hoạch đang mở, để app và lịch sử hoàn tác cùng biết.
    pub edit: EditPlan,
    /// Các file của trang máy tính bảng: nội dung và loại.
    pub assets: Assets,
    pub version: String,
    /// Số máy đang mở trang điều khiển.
    pub devices: watch::Sender<usize>,
}

/// Vì sao không mở được máy chủ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WebError {
    /// Chương trình khác đang dùng cổng này.
    PortBusy,
    /// Windows không cho dùng cổng này.
    PortDenied,
    /// Phải đặt PIN trước.
    NoPin,
    Other,
}

impl From<io::Error> for WebError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::AddrInUse => Self::PortBusy,
            io::ErrorKind::PermissionDenied => Self::PortDenied,
            _ => Self::Other,
        }
    }
}

/// Chỉ nghe trên máy này, trừ khi người dùng tự cho máy khác trong mạng vào.
fn address(lan: bool, port: u16) -> SocketAddr {
    let ip = if lan {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    (ip, port).into()
}

fn bind(lan: bool, port: u16) -> io::Result<TcpListener> {
    // Windows cho mở `0.0.0.0` cả khi chương trình khác đang giữ đúng cổng đó ở `127.0.0.1`,
    // nên phải thử địa chỉ hẹp trước.
    let listener = TcpListener::bind(address(false, port))?;
    if !lan {
        return Ok(listener);
    }
    drop(listener);
    TcpListener::bind(address(true, port))
}

/// Cổng trống gần nhất phía sau `port`, để đề nghị khi cổng đang bận.
pub fn free_port(port: u16) -> Option<u16> {
    let next = (1..=50).filter_map(|n| port.checked_add(n));
    next.into_iter().find(|port| bind(false, *port).is_ok())
}

/// Địa chỉ của máy này trong mạng LAN, để hiện cho người dùng và làm mã QR.
pub fn lan_addresses() -> Vec<Ipv4Addr> {
    let found = if_addrs::get_if_addrs().unwrap_or_default();
    let mut list: Vec<_> = found
        .iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    // Mạng ảo của WSL, Docker thường ở 172.x. Mạng thật hay gặp là 192.168.x và 10.x.
    list.sort_by_key(|ip| (!matches!(ip.octets(), [192, 168, ..] | [10, ..]), *ip));
    list.dedup();
    list
}

/// Mã QR thành một đường vẽ SVG trên lưới `size` × `size`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct QrPicture {
    pub size: usize,
    pub path: String,
}

pub fn qr(text: &str) -> Option<QrPicture> {
    let code = qrcode::QrCode::new(text).ok()?;
    let size = code.width();
    let dark = code.to_colors();
    let mut path = String::new();
    for (index, color) in dark.iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let (x, y) = (index % size, index / size);
            path.push_str(&format!("M{x} {y}h1v1h-1z"));
        }
    }
    Some(QrPicture { size, path })
}

/// Máy chủ đang chạy. Hủy giá trị này là đóng cổng và ngắt mọi máy đang nối.
pub struct WebServer {
    pub address: SocketAddr,
    closed: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl WebServer {
    /// Phải gọi bên trong một runtime Tokio. Không có PIN thì không mở, kể cả chỉ trên máy này.
    pub fn start(hub: Arc<Hub>, lan: bool, port: u16) -> Result<Self, WebError> {
        if !hub.access.has_pin() {
            return Err(WebError::NoPin);
        }
        let listener = bind(lan, port)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let closed = Arc::<AtomicBool>::default();
        let stop = watch::Sender::new(false);
        let server = api::Server {
            hub,
            closed: closed.clone(),
            stop: stop.subscribe(),
        };
        let app = api::router(server).into_make_service_with_connect_info::<SocketAddr>();
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, app).await {
                eprintln!("máy chủ web dừng: {error}");
            }
        });
        Ok(Self {
            address,
            closed,
            stop,
            task,
        })
    }

    /// Đóng và chờ tới khi cổng đã được trả lại, để mở lại ngay được trên cùng cổng.
    pub async fn close(mut self) {
        self.cut();
        let _ = (&mut self.task).await;
    }

    fn cut(&self) {
        // Kết nối đang mở vẫn còn sống sau khi đóng cổng: luồng SSE thì báo dừng, còn yêu cầu
        // tới sau thì bị từ chối.
        self.closed.store(true, Ordering::Release);
        self.stop.send_replace(true);
        self.task.abort();
    }
}

impl Drop for WebServer {
    fn drop(&mut self) {
        self.cut();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_on_this_machine_unless_told_otherwise() {
        assert_eq!(address(false, 8570).to_string(), "127.0.0.1:8570");
        assert_eq!(address(true, 8570).to_string(), "0.0.0.0:8570");
    }

    #[test]
    fn suggests_a_free_port() {
        let taken = bind(false, 0).unwrap();
        let port = taken.local_addr().unwrap().port();
        let busy = WebError::from(bind(false, port).unwrap_err());
        assert_eq!(busy, WebError::PortBusy);
        if let Some(free) = free_port(port) {
            assert!(free > port && bind(false, free).is_ok());
        }
    }

    #[test]
    fn draws_the_address_as_a_qr_code() {
        let qr = qr("http://192.168.100.200:8570/").unwrap();
        assert!((21..=33).contains(&qr.size));
        // Góc trên bên trái luôn là ô định vị màu đen.
        assert!(qr.path.starts_with("M0 0h1v1h-1z"));
    }
}
