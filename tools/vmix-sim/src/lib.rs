//! vMix giả lập: HTTP `/api/`, TCP `TALLY`/`ACTS`/`XML`/`FUNCTION` và máy chủ ảnh thu nhỏ.
//!
//! Mọi yêu cầu nhận được đều được đếm, xem ở [`Sim::requests`] hoặc `/_requests`,
//! để kiểm thử khẳng định được app đã gửi gì và không gửi gì.

mod console;
mod picture;
mod show;

use std::{
    collections::{BTreeMap, HashMap},
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use tokio::{net::TcpStream, runtime::Runtime, sync::broadcast, time::sleep};
use tokio_util::codec::{Framed, LinesCodec};

pub use console::Ptz;
pub use show::{Extra, Show};

pub struct SimOptions {
    /// 0 để hệ điều hành tự chọn cổng trống.
    pub http_port: u16,
    /// `None` để giả lập trường hợp cổng 8099 bị chặn.
    pub push_port: Option<u16>,
    /// Cổng máy chủ ảnh thu nhỏ. `None` là không cài.
    pub thumb_port: Option<u16>,
    /// Thời gian chờ trước mỗi trả lời HTTP.
    pub delay: Duration,
    pub inputs: usize,
    /// Bỏ dấu nhận diện giả lập, để thử xem app có khóa lệnh với vMix thật không.
    pub pose_as_real: bool,
    pub version: String,
}

impl Default for SimOptions {
    fn default() -> Self {
        Self {
            http_port: 0,
            push_port: Some(0),
            thumb_port: None,
            delay: Duration::ZERO,
            inputs: 0,
            pose_as_real: false,
            version: "29.0.0.48".into(),
        }
    }
}

struct Shared {
    show: Mutex<Show>,
    events: broadcast::Sender<String>,
    delay: Duration,
    /// Tăng một mỗi lần ảnh được chụp lại.
    take: AtomicU32,
    requests: Mutex<BTreeMap<String, u32>>,
    /// Các lệnh đã nhận theo thứ tự, kèm thời điểm tính từ lúc mở.
    commands: Mutex<Vec<(Duration, String)>>,
    /// Hàm nhận xong thì không trả lời nữa.
    stalled: Mutex<Option<String>>,
    started: Instant,
}

impl Shared {
    fn record(&self, request: impl Into<String>) {
        *self
            .requests
            .lock()
            .unwrap()
            .entry(request.into())
            .or_default() += 1;
    }

    /// Đổi show rồi đẩy đúng những gì vừa khác đi, như vMix thật.
    fn change<T>(&self, change: impl FnOnce(&mut Show) -> T) -> T {
        let mut show = self.show.lock().unwrap();
        let (tally, acts, marks) = (show.tally(), show.acts(), show.replay.marks());
        let result = change(&mut show);
        if show.tally() != tally {
            let _ = self.events.send(format!("TALLY OK {}", show.tally()));
        }
        for (name, value) in show.acts() {
            if acts.get(&name).is_some_and(|old| *old != value) {
                let _ = self.events.send(format!("ACTS OK {name} {value}"));
            }
        }
        if show.replay.marks() != marks {
            let _ = self.events.send("ACTS OK ReplayACamera1 1".into());
        }
        for line in show.moved() {
            let _ = self.events.send(line);
        }
        result
    }
}

/// Máy vMix giả đang chạy. Hủy giá trị này là tắt máy: mọi kết nối bị ngắt ngay.
pub struct Sim {
    pub http_port: u16,
    pub push_port: Option<u16>,
    pub thumb_port: Option<u16>,
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
}

impl Sim {
    pub fn start(options: SimOptions) -> io::Result<Self> {
        let bind = |port| -> io::Result<TcpListener> {
            let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
            listener.set_nonblocking(true)?;
            Ok(listener)
        };
        let http = bind(options.http_port)?;
        let push = options.push_port.map(bind).transpose()?;
        let thumb = options.thumb_port.map(bind).transpose()?;
        let port = |listener: &Option<TcpListener>| -> io::Result<Option<u16>> {
            let address = listener.as_ref().map(|l| l.local_addr()).transpose()?;
            Ok(address.map(|a| a.port()))
        };
        let mut show = Show::demo(options.inputs);
        show.marked = !options.pose_as_real;
        show.version = options.version;
        let shared = Arc::new(Shared {
            show: Mutex::new(show),
            events: broadcast::channel(4096).0,
            delay: options.delay,
            take: AtomicU32::new(0),
            requests: Mutex::default(),
            commands: Mutex::default(),
            stalled: Mutex::default(),
            started: Instant::now(),
        });
        let sim = Self {
            http_port: http.local_addr()?.port(),
            push_port: port(&push)?,
            thumb_port: port(&thumb)?,
            shared: shared.clone(),
            runtime: Some(Runtime::new()?),
        };
        let runtime = sim.runtime.as_ref().unwrap();
        let _guard = runtime.enter();

        let watched = shared.clone();
        runtime.spawn(async move {
            loop {
                sleep(Duration::from_millis(100)).await;
                let ended = {
                    let mut show = watched.show.lock().unwrap();
                    for line in show.moved() {
                        let _ = watched.events.send(line);
                    }
                    show.any_ended()
                };
                if ended {
                    watched.change(Show::stop_ended);
                }
            }
        });
        let app = Router::new().fallback(api).with_state(shared.clone());
        let http = tokio::net::TcpListener::from_std(http)?;
        runtime.spawn(async move { axum::serve(http, app).await });
        if let Some(thumb) = thumb {
            let app = Router::new().fallback(thumbnail).with_state(shared.clone());
            let thumb = tokio::net::TcpListener::from_std(thumb)?;
            runtime.spawn(async move { axum::serve(thumb, app).await });
        }
        if let Some(push) = push {
            let push = tokio::net::TcpListener::from_std(push)?;
            runtime.spawn(async move {
                while let Ok((socket, _)) = push.accept().await {
                    tokio::spawn(serve_push(socket, shared.clone()));
                }
            });
        }
        Ok(sim)
    }

    pub fn call(&self, function: &str, input: Option<&str>) -> Result<(), String> {
        let extra = Extra::default();
        self.shared
            .change(|show| show.call(function, input, None, extra))
    }

    /// Từ giờ hàm này nhận lệnh rồi im lặng, không làm gì. `None` là trở lại bình thường.
    pub fn stall(&self, function: Option<&str>) {
        *self.shared.stalled.lock().unwrap() = function.map(str::to_owned);
    }

    pub fn change(&self, change: impl FnOnce(&mut Show)) {
        self.shared.change(change);
    }

    /// Chụp lại mọi ảnh thu nhỏ.
    pub fn retake(&self) {
        self.shared.take.fetch_add(1, Ordering::Relaxed);
    }

    /// Thời gian từ lúc mở, cùng đồng hồ với [`Sim::commands`].
    pub fn elapsed(&self) -> Duration {
        self.shared.started.elapsed()
    }

    /// Các lệnh đã nhận theo thứ tự, dạng chuỗi truy vấn, kèm thời điểm tính từ lúc mở.
    pub fn commands(&self) -> Vec<(Duration, String)> {
        self.shared.commands.lock().unwrap().clone()
    }

    /// Các yêu cầu đã nhận và số lần, ví dụ `GET /key/….jpg` hoặc `TCP SUBSCRIBE TALLY`.
    pub fn requests(&self) -> BTreeMap<String, u32> {
        self.shared.requests.lock().unwrap().clone()
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

async fn api(
    State(shared): State<Arc<Shared>>,
    uri: Uri,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if uri.path() == "/_commands" {
        let commands = shared.commands.lock().unwrap();
        let lines = commands
            .iter()
            .map(|(at, line)| format!("{} {line}\n", at.as_millis()));
        return lines.collect::<String>().into_response();
    }
    if uri.path() == "/_fields" {
        let show = shared.show.lock().unwrap();
        let number = query.get("Input").and_then(|n| n.parse::<usize>().ok());
        let input = number.and_then(|n| show.inputs.get(n.checked_sub(1)?));
        let fields = input.into_iter().flat_map(|i| &i.fields);
        let lines = fields.map(|(_, name, value)| format!("{name}={value}\n"));
        return lines.collect::<String>().into_response();
    }
    // Hình của camera ở input này, trong trường quay ảo. Camera thật tự đưa hình, không qua vMix.
    if let Some(name) = uri.path().strip_prefix("/_picture/") {
        let take = shared.take.fetch_add(1, Ordering::Relaxed);
        let mut show = shared.show.lock().unwrap();
        let Ok(number) = show.resolve(name.trim_end_matches(".jpg")) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let (key, people) = (show.inputs[number - 1].key.clone(), show.people.clone());
        let head = &mut show.ptz.entry(key).or_default().head;
        let bytes = head.picture(&people, 640, take);
        return ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response();
    }
    if uri.path() == "/_requests" {
        let requests = shared.requests.lock().unwrap();
        let lines = requests
            .iter()
            .map(|(line, count)| format!("{count} {line}\n"));
        return lines.collect::<String>().into_response();
    }
    shared.record(format!("GET {uri}"));
    if !uri
        .path()
        .trim_end_matches('/')
        .eq_ignore_ascii_case("/api")
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Windows làm tròn cả `sleep(0)` lên một nhịp 15 ms, làm sai số đo độ trễ của app.
    if !shared.delay.is_zero() {
        sleep(shared.delay).await;
    }
    let Some(function) = query.get("Function") else {
        let xml = shared.show.lock().unwrap().xml();
        return ([("content-type", "text/xml; charset=utf-8")], xml).into_response();
    };
    let at = shared.started.elapsed();
    let line = uri.query().unwrap_or_default().to_owned();
    shared.commands.lock().unwrap().push((at, line));
    if shared.stalled.lock().unwrap().as_ref() == Some(function) {
        std::future::pending::<()>().await;
    }
    let input = query.get("Input").map(String::as_str);
    let value = query.get("Value").map(String::as_str);
    if function == "SnapshotInput" {
        return match snapshot(&shared, input, value.unwrap_or_default()) {
            Ok(()) => "Function completed successfully.".into_response(),
            Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
        };
    }
    let extra = Extra {
        mix: query.get("Mix").map(String::as_str),
        channel: query.get("Channel").map(String::as_str),
        name: query.get("SelectedName").map(String::as_str),
    };
    match shared.change(|show| show.call(function, input, value, extra)) {
        Ok(()) => "Function completed successfully.".into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

/// Như vMix: trả lời ngay, còn file ảnh thì ghi sau đó một chút.
fn snapshot(shared: &Arc<Shared>, input: Option<&str>, path: &str) -> Result<(), String> {
    let path = PathBuf::from(path);
    let picture = path.extension().is_some_and(|e| e == "jpg");
    if !path.is_absolute() || !picture {
        return Err("Value phải là đường dẫn đầy đủ tới file .jpg".into());
    }
    let (number, item) = {
        let show = shared.show.lock().unwrap();
        let number = show.resolve(input.unwrap_or("0"))?;
        (number, show.inputs[number - 1].selected)
    };
    let take = shared.take.load(Ordering::Relaxed);
    tokio::spawn(async move {
        sleep(Duration::from_millis(60)).await;
        let bytes = picture::draw(number, item, take);
        // Ghi làm hai lần, để app phải chịu được file chưa ghi xong.
        let half = bytes.len() / 2;
        let _ = std::fs::write(&path, &bytes[..half]);
        sleep(Duration::from_millis(40)).await;
        let _ = std::fs::write(&path, &bytes);
    });
    Ok(())
}

/// Như DP Thumbnail Server: `/key/{khóa}.jpg`, `/key/{khóa}/items.json`,
/// `/key/{khóa}/item/{n}.jpg` và `/regen`. Đặc tả không nêu cấu trúc của `items.json` và cách
/// đánh số mục. Ở đây số mục tính từ 1 như `SelectIndex`, thời lượng tính bằng giây.
async fn thumbnail(State(shared): State<Arc<Shared>>, uri: Uri, headers: HeaderMap) -> Response {
    // Dành cho kiểm thử, nên không tính là yêu cầu của app.
    let by_test = uri.path() == "/_retake";
    if !by_test {
        shared.record(format!("GET {uri}"));
    }
    if by_test || uri.path().starts_with("/regen") {
        shared.take.fetch_add(1, Ordering::Relaxed);
        return "OK".into_response();
    }
    let wanted = uri.path().strip_prefix("/key/").unwrap_or_default();
    let found = {
        let show = shared.show.lock().unwrap();
        let input = |key: &str| {
            // Input chỉ có tiếng thì không có ảnh.
            let mut inputs = show.inputs.iter();
            inputs.position(|i| i.key == key && !i.kind.starts_with("Audio"))
        };
        if let Some(key) = wanted.strip_suffix("/items.json") {
            let items = input(key).map(|index| list_json(&show.inputs[index].items));
            return match items {
                Some(json) => ([(header::CONTENT_TYPE, "application/json")], json).into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            };
        }
        let name = wanted.strip_suffix(".jpg").unwrap_or_default();
        match name.split_once("/item/") {
            None => input(name).map(|index| (index, show.inputs[index].selected)),
            Some((key, item)) => input(key).and_then(|index| {
                let item = item.parse::<usize>().ok()?.checked_sub(1)?;
                show.inputs[index].items.get(item).map(|_| (index, item))
            }),
        }
    };
    let Some((number, item)) = found else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let take = shared.take.load(Ordering::Relaxed);
    let stamp = format!("Mon, 28 Dec 2026 10:{:02}:00 GMT", take % 60);
    if headers
        .get(header::IF_MODIFIED_SINCE)
        .is_some_and(|v| *v == *stamp)
    {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let headers = [
        (header::CONTENT_TYPE, "image/jpeg".to_owned()),
        (header::LAST_MODIFIED, stamp),
    ];
    (headers, picture::draw(number + 1, item, take)).into_response()
}

fn list_json(items: &[(String, u64)]) -> String {
    let lines: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, (path, ms))| {
            let name = path.rsplit('\\').next().unwrap_or(path);
            let seconds = *ms as f64 / 1000.0;
            let index = index + 1;
            format!(r#"{{"index":{index},"name":"{name}","duration":{seconds}}}"#)
        })
        .collect();
    format!("[{}]", lines.join(","))
}

async fn serve_push(socket: TcpStream, shared: Arc<Shared>) {
    let mut lines = Framed::new(socket, LinesCodec::new_with_max_length(16 * 1024));
    let mut events = shared.events.subscribe();
    let mut subscribed: Vec<String> = Vec::new();
    let mut reply = format!("VERSION OK {}", shared.show.lock().unwrap().version);
    loop {
        if !reply.is_empty() && lines.send(format!("{reply}\r")).await.is_err() {
            return;
        }
        reply = tokio::select! {
            event = events.recv() => match event {
                Ok(line) if subscribed.iter().any(|s| line.starts_with(s.as_str())) => line,
                Err(broadcast::error::RecvError::Closed) => return,
                _ => String::new(),
            },
            line = lines.next() => {
                let Some(Ok(line)) = line else { return };
                shared.record(format!("TCP {line}"));
                let (command, rest) = line.split_once(' ').unwrap_or((&line, ""));
                match command {
                    "QUIT" => return,
                    "SUBSCRIBE" if matches!(rest, "TALLY" | "ACTS") => {
                        subscribed.push(rest.to_owned());
                        format!("SUBSCRIBE OK {rest}")
                    }
                    "UNSUBSCRIBE" => {
                        subscribed.retain(|s| s != rest);
                        format!("UNSUBSCRIBE OK {rest}")
                    }
                    "TALLY" => format!("TALLY OK {}", shared.show.lock().unwrap().tally()),
                    "ACTS" => match shared.show.lock().unwrap().acts().get(rest) {
                        Some(value) => format!("ACTS OK {rest} {value}"),
                        None => "ACTS ER No Input".to_owned(),
                    },
                    "XML" => {
                        let xml = shared.show.lock().unwrap().xml();
                        // Độ dài tính cả "\r\n" ở cuối dữ liệu.
                        format!("XML {}\r\n{xml}", xml.len() + 2)
                    }
                    "FUNCTION" => {
                        let (function, query) = rest.split_once(' ').unwrap_or((rest, ""));
                        let param = |name| query.split('&').find_map(|p| p.strip_prefix(name));
                        let (input, value) = (param("Input="), param("Value="));
                        let extra = Extra::default();
                        match shared.change(|show| show.call(function, input, value, extra)) {
                            Ok(()) => "FUNCTION OK Completed".to_owned(),
                            Err(error) => format!("FUNCTION ER {error}"),
                        }
                    }
                    _ => format!("{command} ER Unknown command"),
                }
            }
        };
    }
}
