//! Camera VISCA giả lập đủ ba kiểu truyền, và máy nhận tally qua UDP, TCP, HTTP.
//!
//! Cố ý không dùng crate `ptz` hay `tally`: bộ giả lập đọc gói theo tài liệu bằng mã riêng, để lỗi
//! ở bên gửi không bị che bởi cùng lỗi đó ở bên nhận. Mọi gói nhận được đều ghi lại kèm thời điểm.

mod camera;
mod stream;

use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    runtime::Runtime,
    time::sleep,
};

pub use camera::{Camera, Feed, Wire};
pub use stage::{Head, Jerk, Person, Walk, jerk};

/// Một gói đã nhận.
#[derive(Clone, Debug)]
pub struct Seen {
    pub at: Duration,
    pub device: &'static str,
    pub bytes: Vec<u8>,
}

impl Seen {
    pub fn hex(&self) -> String {
        let bytes: Vec<_> = self.bytes.iter().map(|b| format!("{b:02X}")).collect();
        bytes.join(" ")
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Seen>>>);

struct Shared {
    log: Log,
    started: Instant,
    cameras: Vec<Mutex<Camera>>,
    /// Những người trong trường quay ảo, mọi camera cùng nhìn thấy.
    people: Mutex<Vec<Person>>,
    /// Máy nhận tally qua HTTP chờ chừng này rồi mới trả lời.
    slow: Mutex<Duration>,
}

impl Shared {
    fn note(&self, device: &'static str, bytes: &[u8]) {
        self.log.0.lock().unwrap().push(Seen {
            at: self.started.elapsed(),
            device,
            bytes: bytes.to_vec(),
        });
    }
}

/// Cổng của từng thiết bị. 0 để hệ điều hành tự chọn cổng trống.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ports {
    /// VISCA over IP có khung và số thứ tự.
    pub sony: u16,
    /// VISCA trần qua UDP.
    pub udp: u16,
    /// VISCA trần qua TCP.
    pub tcp: u16,
    pub tally_udp: u16,
    pub tally_tcp: u16,
    /// Trang điều khiển bộ giả lập, và là máy nhận tally qua HTTP ở mọi đường dẫn khác.
    pub web: u16,
    /// Hình của camera qua RTSP.
    pub rtsp: u16,
    /// Hình của camera qua UDP, đóng vai SRT.
    pub srt: u16,
}

pub struct DeviceSim {
    pub ports: Ports,
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
}

fn at(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

fn udp(port: &mut u16) -> io::Result<UdpSocket> {
    let socket = std::net::UdpSocket::bind(at(*port))?;
    socket.set_nonblocking(true)?;
    *port = socket.local_addr()?.port();
    UdpSocket::from_std(socket)
}

fn tcp(port: &mut u16) -> io::Result<TcpListener> {
    let listener = std::net::TcpListener::bind(at(*port))?;
    listener.set_nonblocking(true)?;
    *port = listener.local_addr()?.port();
    TcpListener::from_std(listener)
}

impl DeviceSim {
    pub fn start(ports: Ports) -> io::Result<Self> {
        let runtime = Runtime::new()?;
        let wires = [Wire::Sony, Wire::Udp, Wire::Tcp];
        let shared = Arc::new(Shared {
            log: Log::default(),
            started: Instant::now(),
            cameras: wires.map(|wire| Mutex::new(Camera::new(wire))).into(),
            people: Mutex::new(vec![Person::new(0.0, 0.0)]),
            slow: Mutex::default(),
        });
        // Mở cổng bằng thư viện chuẩn, để hàm này gọi được cả bên trong một runtime khác.
        let mut opened = ports;
        {
            let _guard = runtime.enter();
            for (index, port) in [(0, &mut opened.sony), (1, &mut opened.udp)] {
                let socket = udp(port)?;
                tokio::spawn(serve_udp(socket, shared.clone(), index));
            }
            let listener = tcp(&mut opened.tcp)?;
            let own = shared.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(serve_tcp(stream, own.clone()));
                }
            });

            let socket = udp(&mut opened.tally_udp)?;
            let own = shared.clone();
            tokio::spawn(async move {
                let mut buffer = [0; 1500];
                loop {
                    if let Ok(length) = socket.recv(&mut buffer).await {
                        own.note("tally-udp", &buffer[..length]);
                    }
                }
            });
            let listener = tcp(&mut opened.tally_tcp)?;
            let own = shared.clone();
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let own = own.clone();
                    tokio::spawn(async move {
                        let mut bytes = Vec::new();
                        let _ = stream.read_to_end(&mut bytes).await;
                        own.note("tally-tcp", &bytes);
                    });
                }
            });

            let listener = tcp(&mut opened.web)?;
            let app = Router::new().fallback(web).with_state(shared.clone());
            tokio::spawn(async move { axum::serve(listener, app).await });

            let listener = tcp(&mut opened.rtsp)?;
            let own = shared.clone();
            tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    tokio::spawn(stream::serve_rtsp(socket, own.clone()));
                }
            });
            let socket = udp(&mut opened.srt)?;
            tokio::spawn(stream::serve_udp_video(socket, shared.clone()));
        }
        Ok(Self {
            ports: opened,
            shared,
            runtime: Some(runtime),
        })
    }

    /// Mọi gói đã nhận theo thứ tự.
    pub fn seen(&self) -> Vec<Seen> {
        self.shared.log.0.lock().unwrap().clone()
    }

    /// Các gói một thiết bị đã nhận, viết dạng hex.
    pub fn hex(&self, device: &str) -> Vec<String> {
        let seen = self.seen().into_iter();
        seen.filter(|s| s.device == device)
            .map(|s| s.hex())
            .collect()
    }

    /// Xem hoặc sửa trạng thái một camera.
    pub fn camera<T>(&self, wire: Wire, look: impl FnOnce(&mut Camera) -> T) -> T {
        look(&mut self.shared.cameras[wire as usize].lock().unwrap())
    }

    /// Thay những người trong trường quay ảo.
    pub fn people(&self, people: &[Person]) {
        *self.shared.people.lock().unwrap() = people.to_vec();
    }

    /// Địa chỉ hình của một camera.
    pub fn picture_url(&self, wire: Wire) -> String {
        format!(
            "http://127.0.0.1:{}/_picture/{}.jpg",
            self.ports.web,
            wire.name()
        )
    }

    /// Người thứ `who` lệch khỏi tâm khung của camera này bao nhiêu, theo phần của khung.
    pub fn offset(&self, wire: Wire, who: usize) -> [f64; 2] {
        let person = self.shared.people.lock().unwrap()[who];
        self.camera(wire, |camera| camera.head.offset(&person))
    }

    /// Thời gian từ lúc mở, cùng đồng hồ với [`Seen::at`].
    pub fn elapsed(&self) -> Duration {
        self.shared.started.elapsed()
    }

    /// Máy nhận tally qua HTTP trả lời chậm chừng này.
    pub fn slow_web(&self, delay: Duration) {
        *self.shared.slow.lock().unwrap() = delay;
    }
}

impl Drop for DeviceSim {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

async fn serve_udp(socket: UdpSocket, shared: Arc<Shared>, index: usize) {
    let mut buffer = [0; 1500];
    loop {
        // Windows báo lỗi ở đây khi nơi nhận trả lời đã đóng cổng.
        let Ok((length, from)) = socket.recv_from(&mut buffer).await else {
            continue;
        };
        let packet = &buffer[..length];
        let replies = {
            let mut camera = shared.cameras[index].lock().unwrap();
            shared.note(camera.wire.name(), packet);
            camera.receive(packet, Instant::now())
        };
        for reply in replies {
            let _ = socket.send_to(&reply, from).await;
        }
    }
}

async fn serve_tcp(mut stream: TcpStream, shared: Arc<Shared>) {
    let mut waiting = Vec::new();
    let mut buffer = [0; 1500];
    loop {
        // Camera bị tắt nguồn thì kết nối đang có cũng chết.
        let off = || shared.cameras[Wire::Tcp as usize].lock().unwrap().off;
        let length = tokio::select! {
            read = stream.read(&mut buffer) => match read {
                Ok(length) if length > 0 => length,
                _ => return,
            },
            () = async { while !off() { sleep(Duration::from_millis(20)).await } } => return,
        };
        for byte in &buffer[..length] {
            waiting.push(*byte);
            if *byte != 0xff {
                continue;
            }
            let packet = std::mem::take(&mut waiting);
            let replies = {
                let mut camera = shared.cameras[Wire::Tcp as usize].lock().unwrap();
                shared.note(camera.wire.name(), &packet);
                camera.receive(&packet, Instant::now())
            };
            for reply in replies {
                if stream.write_all(&reply).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Hình của một camera trong trường quay ảo.
async fn picture(shared: &Shared, index: usize, headers: &HeaderMap) -> Response {
    let feed = shared.cameras[index].lock().unwrap().feed.clone();
    let jpeg = |bytes: Vec<u8>| ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response();
    match feed {
        Feed::Hang => return std::future::pending().await,
        Feed::Missing => return StatusCode::NOT_FOUND.into_response(),
        Feed::Garbage => return "<html>không phải ảnh</html>".into_response(),
        Feed::Redirect(place) => {
            return (StatusCode::FOUND, [(header::LOCATION, place)]).into_response();
        }
        Feed::Login(name, password) => {
            let wanted = format!("Basic {}", base64(format!("{name}:{password}").as_bytes()));
            let given = headers.get(header::AUTHORIZATION);
            if given.is_none_or(|given| given.as_bytes() != wanted.as_bytes()) {
                let ask = [(header::WWW_AUTHENTICATE, "Basic realm=\"camera\"")];
                return (StatusCode::UNAUTHORIZED, ask).into_response();
            }
        }
        Feed::Slow(wait) => sleep(wait).await,
        Feed::Live | Feed::Frozen | Feed::Shimmer => {}
    }
    jpeg(shared.shoot(index))
}

impl Shared {
    fn shoot(&self, index: usize) -> Vec<u8> {
        let people = self.people.lock().unwrap().clone();
        let mut camera = self.cameras[index].lock().unwrap();
        camera.pictures += 1;
        let still = matches!(camera.feed, Feed::Frozen | Feed::Shimmer);
        if !still || camera.kept.is_empty() {
            let take = camera.pictures;
            camera.kept = camera.head.picture(&people, 640, take);
        }
        match camera.feed {
            Feed::Shimmer => again(&camera.kept, 60 + (camera.pictures % 4) as u8 * 8),
            _ => camera.kept.clone(),
        }
    }
}

/// Nén lại một ảnh JPEG.
fn again(jpeg: &[u8], quality: u8) -> Vec<u8> {
    let picture = image::load_from_memory(jpeg).expect("ảnh do bộ giả lập vẽ");
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    picture
        .write_with_encoder(encoder)
        .expect("ghi vào bộ nhớ không lỗi");
    out
}

pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let whole = chunk.iter().fold(0u32, |sum, b| sum << 8 | u32::from(*b));
        let whole = whole << (8 * (3 - chunk.len()));
        for place in 0..4 {
            out.push(match place <= chunk.len() {
                true => LETTERS[(whole >> (18 - 6 * place)) as usize & 63].into(),
                false => '=',
            });
        }
    }
    out
}

/// `/_seen`: mọi gói, `/_cameras`: trạng thái camera, `/_set?camera=tcp&mute=1`: đổi cách cư xử.
/// Đường dẫn khác là một lần tally qua HTTP.
async fn web(
    State(shared): State<Arc<Shared>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let now = Instant::now();
    match uri.path() {
        path if path.starts_with("/_picture/") => {
            let name = path["/_picture/".len()..].trim_end_matches(".jpg");
            let mut cameras = shared.cameras.iter();
            match cameras.position(|camera| camera.lock().unwrap().wire.name() == name) {
                Some(index) => picture(&shared, index, &headers).await,
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        "/_seen" => {
            let seen = shared.log.0.lock().unwrap();
            let rows = seen.iter().map(|s| {
                json!({"at": s.at.as_millis() as u64, "device": s.device, "hex": s.hex(),
                       "text": String::from_utf8_lossy(&s.bytes)})
            });
            axum::Json(rows.collect::<Vec<_>>()).into_response()
        }
        "/_cameras" => {
            let first = shared.people.lock().unwrap().first().copied();
            let cameras = shared.cameras.iter().map(|camera| {
                let mut camera = camera.lock().unwrap();
                let mut json = camera.json(now);
                json["aim"] = json!(camera.head.aim());
                json["offset"] = json!(first.map(|person| camera.head.offset(&person)));
                json["pictures"] = json!(camera.pictures);
                (camera.wire.name().to_owned(), json)
            });
            let all: serde_json::Map<_, _> = cameras.collect();
            axum::Json(all).into_response()
        }
        "/_set" => {
            let query = uri.query().unwrap_or_default();
            let value = |name: &str| {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                pairs.find(|(key, _)| *key == name).map(|(_, value)| value)
            };
            for camera in &shared.cameras {
                let mut camera = camera.lock().unwrap();
                if value("camera").is_none_or(|name| name == camera.wire.name()) {
                    camera.mute = value("mute").map_or(camera.mute, |v| v == "1");
                    camera.off = value("off").map_or(camera.off, |v| v == "1");
                    let number = |name| value(name).and_then(|v| v.parse::<f64>().ok());
                    camera.loss = number("loss").unwrap_or(camera.loss);
                    camera.head.view = number("view").unwrap_or(camera.head.view);
                    if let (Some(pan), Some(tilt)) = (number("pan"), number("tilt")) {
                        camera.head.place(pan, tilt);
                    }
                    if let Some(feed) = value("feed") {
                        camera.feed = match feed {
                            "frozen" => Feed::Frozen,
                            "hang" => Feed::Hang,
                            "missing" => Feed::Missing,
                            "login" => Feed::Login("may quay".into(), "bi:mat/7".into()),
                            _ => Feed::Live,
                        };
                    }
                }
            }
            // `people=-10,20` là hai người đứng ở hai góc đó, `people=` là không có ai.
            // `walk=12:10` cho người đầu tiên đi qua lại 12 độ mỗi bên, một vòng 10 giây.
            if let Some(list) = value("people") {
                let angles = list.split(',').filter_map(|v| v.parse().ok());
                let mut people: Vec<_> = angles.map(|pan| Person::new(pan, 0.0)).collect();
                let walk = value("walk").and_then(|walk| {
                    let (reach, seconds) = walk.split_once(':')?;
                    Some(Walk::Pace {
                        reach: reach.parse().ok()?,
                        seconds: seconds.parse().ok()?,
                    })
                });
                if let (Some(first), Some(walk)) = (people.first_mut(), walk) {
                    *first = first.walking(walk);
                }
                *shared.people.lock().unwrap() = people;
            }
            "OK".into_response()
        }
        _ => {
            let line = format!("{method} {uri}{}", String::from_utf8_lossy(&body));
            shared.note("tally-http", line.as_bytes());
            let slow = *shared.slow.lock().unwrap();
            if !slow.is_zero() {
                sleep(slow).await;
            }
            "OK".into_response()
        }
    }
}
