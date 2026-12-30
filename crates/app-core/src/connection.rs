use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, mpsc, watch},
    time::{Instant, sleep, sleep_until},
};
use ts_rs::TS;
use vmix::{Endpoint, HttpClient, PushEvent, PushStream, VmixError, VmixErrorCode, VmixState};

use crate::lengths::ItemLengths;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Phase {
    /// Chưa chọn máy vMix nào.
    #[default]
    Idle,
    Connecting,
    Connected,
    /// Lỗi hoặc mất kết nối, đang tự thử lại.
    Retrying,
    /// Soạn ngoại tuyến với trạng thái đã lưu. Không gửi gì ra mạng (BR-25).
    Mock,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MockInfo {
    /// Tên file.
    pub name: String,
    #[ts(type = "number")]
    pub saved_at: u64,
}

/// Một vMix thật mà người dùng cho phép nhận lệnh: đúng địa chỉ, đúng cổng, đúng số phiên bản chính.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RealVmix {
    pub host: String,
    pub port: u16,
    /// Số phiên bản chính, ví dụ 30. Nâng vMix lên bản lớn hơn thì phải cho phép lại.
    pub version: u32,
}

/// Các bản vMix app hỗ trợ (Q7). Bản khác thì vẫn khóa.
const SUPPORTED: [u32; 2] = [29, 30];

/// Vì sao chưa cho phép được một vMix thật.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AllowError {
    /// Đang phát: đồng hồ tập dượt không được bất ngờ biến thành lệnh thật.
    Playing,
    /// vMix đang nối không còn là máy người dùng vừa xem.
    Changed,
    Unsupported,
}

/// Toàn bộ những gì giao diện cần biết về kết nối vMix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionView {
    pub phase: Phase,
    pub host: String,
    pub port: u16,
    /// Có nhận tally tức thời qua TCP hay không.
    pub live_tally: bool,
    pub error: Option<VmixError>,
    /// Lần cuối còn liên lạc được, tính bằng mili giây từ 1970. Chỉ có khi đã mất kết nối.
    #[ts(type = "number | null")]
    pub lost_at: Option<u64>,
    /// Trạng thái đọc được gần nhất. Vẫn giữ khi mất kết nối để người dùng xem lại.
    pub vmix: Option<VmixState>,
    /// Chỉ có ở Mock Mode.
    pub mock: Option<MockInfo>,
    /// Người dùng đã cho phép gửi lệnh tới vMix thật này. Luôn tính lại cùng lúc với trạng thái,
    /// nên đổi máy hay đổi phiên bản là khóa ngay.
    pub allowed: bool,
}

impl ConnectionView {
    /// vMix thật đang nối. `None` khi là vMix giả lập hoặc không đọc được số phiên bản.
    fn real(&self) -> Option<RealVmix> {
        let vmix = self.vmix.as_ref().filter(|vmix| !vmix.simulated)?;
        Some(RealVmix {
            host: self.host.clone(),
            port: self.port,
            version: vmix.version.split('.').next()?.parse().ok()?,
        })
    }

    fn decide(&mut self, allowed: &[RealVmix]) {
        self.allowed = self
            .real()
            .is_some_and(|real| SUPPORTED.contains(&real.version) && allowed.contains(&real));
    }
}

/// Các mốc thời gian, tách ra để kiểm thử chạy nhanh.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Thời gian chờ một trả lời.
    pub timeout: Duration,
    /// Chờ giữa các lần thử lại.
    pub retry: Duration,
    /// Chờ trước lần thử đầu tiên sau khi đang nối thì mất.
    pub first_retry: Duration,
    /// Chu kỳ đọc lại toàn bộ khi có tally đẩy.
    pub refresh: Duration,
    /// Chu kỳ đọc lại khi không có tally đẩy.
    pub refresh_without_push: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5),
            retry: Duration::from_secs(10),
            first_retry: Duration::from_secs(1),
            refresh: Duration::from_secs(5),
            refresh_without_push: Duration::from_secs(1),
        }
    }
}

/// Trạng thái phát vừa đổi: chờ chừng này rồi đọc lại, để vMix kịp cập nhật và để nhiều
/// thay đổi liền nhau chỉ tốn một lần đọc.
const REREAD: Duration = Duration::from_millis(150);
/// Clip đã hết mà vMix chưa sang mục kế thì đọc lại sau chừng này, để không hỏi dồn.
const NEXT_ITEM: Duration = Duration::from_millis(500);

/// Kết quả thử một địa chỉ trong Cài đặt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Found {
    pub version: String,
    pub edition: String,
    pub inputs: usize,
    pub simulated: bool,
}

enum Request {
    Connect(Endpoint),
    Disconnect,
    Mock(MockInfo, Box<VmixState>),
    RetryNow,
}

/// Điều khiển tác vụ giữ kết nối. Tác vụ dừng khi giá trị này bị hủy.
pub struct Connection {
    requests: mpsc::UnboundedSender<Request>,
    view: watch::Receiver<Arc<ConnectionView>>,
    publish: Publish,
    reread: Arc<Notify>,
    lengths: Arc<ItemLengths>,
}

impl Connection {
    /// Phải gọi bên trong một runtime Tokio.
    pub fn spawn(timing: Timing) -> Self {
        let (requests, inbox) = mpsc::unbounded_channel();
        let (sender, view) = watch::channel(Arc::default());
        let publish = Publish {
            sender,
            allowed: Arc::default(),
        };
        let reread = Arc::<Notify>::default();
        let lengths = Arc::<ItemLengths>::default();
        let worker = Worker {
            client: HttpClient::new(timing.timeout),
            timing,
            publish: publish.clone(),
            reread: reread.clone(),
            lengths: lengths.clone(),
        };
        tokio::spawn(worker.run(inbox));
        Self {
            requests,
            view,
            publish,
            reread,
            lengths,
        }
    }

    pub(crate) fn lengths(&self) -> Arc<ItemLengths> {
        self.lengths.clone()
    }

    /// Báo để đọc lại vị trí phát sau một lệnh mà vMix không đẩy sự kiện, ví dụ `Restart`.
    /// Khác với `retry_now`, kết nối đang có được giữ nguyên.
    pub(crate) fn reread(&self) -> Arc<Notify> {
        self.reread.clone()
    }

    pub fn view(&self) -> watch::Receiver<Arc<ConnectionView>> {
        self.view.clone()
    }

    /// Nhớ lại các vMix thật đã được cho phép ở lần chạy trước.
    pub fn restore_allowed(&self, machines: Vec<RealVmix>) {
        self.publish.change_allowed(|list| *list = machines);
    }

    /// Cho phép gửi lệnh tới vMix thật đang nối. `vmix` là máy người dùng vừa xem và đồng ý.
    /// Trả về danh sách mới để ghi xuống cài đặt.
    pub fn allow(&self, vmix: RealVmix) -> Result<Vec<RealVmix>, AllowError> {
        if !SUPPORTED.contains(&vmix.version) {
            return Err(AllowError::Unsupported);
        }
        {
            let view = self.view.borrow();
            if view.phase != Phase::Connected || view.real().as_ref() != Some(&vmix) {
                return Err(AllowError::Changed);
            }
        }
        Ok(self.publish.change_allowed(|list| {
            // Mỗi địa chỉ chỉ giữ một phiên bản: hạ cấp hay nâng cấp đều phải hỏi lại.
            list.retain(|old| (&old.host, old.port) != (&vmix.host, vmix.port));
            list.push(vmix);
        }))
    }

    /// Khóa lại vMix đang nối, có hiệu lực ngay với lệnh kế tiếp.
    pub fn lock(&self) -> Vec<RealVmix> {
        let (host, port) = {
            let view = self.view.borrow();
            (view.host.clone(), view.port)
        };
        self.publish
            .change_allowed(|list| list.retain(|old| (&old.host, old.port) != (&host, port)))
    }

    pub fn connect(&self, endpoint: Endpoint) {
        let _ = self.requests.send(Request::Connect(endpoint));
    }

    pub fn disconnect(&self) {
        let _ = self.requests.send(Request::Disconnect);
    }

    /// Ngắt vMix và hiện trạng thái đã lưu. Ra khỏi Mock Mode bằng `connect` hoặc `disconnect`.
    pub fn show_mock(&self, info: MockInfo, state: VmixState) {
        let _ = self
            .requests
            .send(Request::Mock(info, Box::new(state.offline())));
    }

    /// Đọc thử trạng thái ở địa chỉ này, không đổi máy đang nối. `None` khi đang ở Mock Mode,
    /// lúc đó không gửi gì ra mạng (BR-25).
    pub async fn check(&self, endpoint: &Endpoint) -> Result<Option<Found>, VmixError> {
        if self.view.borrow().phase == Phase::Mock {
            return Ok(None);
        }
        let client = HttpClient::new(Timing::default().timeout);
        let state = client.fetch_state(endpoint).await?;
        Ok(Some(Found {
            version: state.version,
            edition: state.edition,
            inputs: state.inputs.len(),
            simulated: state.simulated,
        }))
    }

    /// Nguyên văn XML của vMix đang nối. Mock Mode thì không gửi gì ra mạng nên báo lỗi.
    pub(crate) async fn raw_state(&self) -> Result<String, VmixError> {
        let (phase, host, port) = {
            let view = self.view.borrow();
            (view.phase, view.host.clone(), view.port)
        };
        if phase != Phase::Connected {
            return Err(VmixError::new(VmixErrorCode::Unreachable, "chưa nối vMix"));
        }
        let endpoint = Endpoint::parse(&host, port)?;
        HttpClient::new(Timing::default().timeout)
            .fetch(&endpoint)
            .await
    }

    /// Đọc lại toàn bộ trạng thái ngay.
    pub fn retry_now(&self) {
        let _ = self.requests.send(Request::RetryNow);
    }
}

/// Nơi duy nhất đổi trạng thái kết nối. Quyền gửi lệnh được tính lại trong cùng một lần đổi.
#[derive(Clone)]
struct Publish {
    sender: watch::Sender<Arc<ConnectionView>>,
    allowed: Arc<Mutex<Vec<RealVmix>>>,
}

impl Publish {
    fn edit(&self, change: impl FnOnce(&mut ConnectionView)) {
        self.sender.send_if_modified(|current| {
            let mut next = ConnectionView::clone(current);
            change(&mut next);
            next.decide(&self.allowed.lock().unwrap_or_else(PoisonError::into_inner));
            let changed = next != **current;
            if changed {
                *current = Arc::new(next);
            }
            changed
        });
    }

    fn change_allowed(&self, change: impl FnOnce(&mut Vec<RealVmix>)) -> Vec<RealVmix> {
        let list = {
            let mut list = self.allowed.lock().unwrap_or_else(PoisonError::into_inner);
            change(&mut list);
            list.clone()
        };
        self.edit(|_| {});
        list
    }
}

struct Worker {
    client: HttpClient,
    timing: Timing,
    publish: Publish,
    reread: Arc<Notify>,
    lengths: Arc<ItemLengths>,
}

impl Worker {
    async fn run(self, mut inbox: mpsc::UnboundedReceiver<Request>) {
        let mut target: Option<Endpoint> = None;
        loop {
            let request = match &target {
                None => inbox.recv().await,
                // Yêu cầu mới hủy ngay phiên đang chạy, kể cả khi đang chờ mạng.
                Some(endpoint) => tokio::select! {
                    request = inbox.recv() => request,
                    never = self.keep_connected(endpoint) => match never {},
                },
            };
            match request {
                None => return,
                Some(Request::RetryNow) => {}
                Some(Request::Disconnect) => {
                    target = None;
                    self.publish.edit(|view| *view = ConnectionView::default());
                }
                Some(Request::Mock(info, state)) => {
                    target = None;
                    self.publish.edit(|view| {
                        *view = ConnectionView {
                            phase: Phase::Mock,
                            vmix: Some(*state),
                            mock: Some(info),
                            ..Default::default()
                        }
                    });
                }
                Some(Request::Connect(endpoint)) => {
                    self.publish.edit(|view| {
                        *view = ConnectionView {
                            phase: Phase::Connecting,
                            host: endpoint.host.clone(),
                            port: endpoint.http_port,
                            ..Default::default()
                        }
                    });
                    target = Some(endpoint);
                }
            }
        }
    }

    async fn keep_connected(&self, endpoint: &Endpoint) -> std::convert::Infallible {
        loop {
            let error = self.session(endpoint).await;
            let was_connected = self.publish.sender.borrow().phase == Phase::Connected;
            self.edit(|view| {
                view.phase = Phase::Retrying;
                view.live_tally = false;
                view.error = Some(error);
                if was_connected {
                    view.lost_at = Some(now_ms());
                }
            });
            sleep(if was_connected {
                self.timing.first_retry
            } else {
                self.timing.retry
            })
            .await;
        }
    }

    /// Giữ một phiên cho tới khi không đọc được trạng thái nữa.
    async fn session(&self, endpoint: &Endpoint) -> VmixError {
        let mut state = match self.client.fetch_state(endpoint).await {
            Ok(state) => state,
            Err(error) => return error,
        };
        state.stamp(now_ms());
        self.lengths.fill(&mut state, None);
        self.show(&state, false);
        let mut push = None;
        // Cổng đẩy bị chặn thì mỗi lần thử mất vài giây. Thử bên cạnh việc đọc định kỳ,
        // nếu không tally sẽ đứng hình trong lúc chờ.
        let open = || Box::pin(PushStream::open(endpoint, self.timing.timeout));
        let mut opening = Some(open());
        let mut push_retry = Instant::now();
        // Chuỗi tally gần nhất. XML không biết hết các trường hợp lên sóng như vMix,
        // nên sau mỗi lần đọc XML phải áp lại chuỗi này.
        let mut tally = None;
        let mut refresh_at = Instant::now() + self.timing.refresh_without_push;
        loop {
            tokio::select! {
                // Ưu tiên sự kiện đã tới, để trạng thái mới không bị ghi đè bởi cái cũ.
                biased;
                event = next_event(&mut push) => match event {
                    Some(PushEvent::Tally(codes)) => {
                        if !state.apply_tally(&codes) {
                            refresh_at = Instant::now();
                        }
                        tally = Some(codes);
                    }
                    Some(PushEvent::Act { name, input, value }) => {
                        if name == "InputPlaying" {
                            state.advance(now_ms());
                            state.apply_act(&name, input, value);
                            state.stamp(now_ms());
                            // Clip có thể vừa được đặt về đầu, mà sự kiện không nói vị trí.
                            refresh_at = refresh_at.min(Instant::now() + REREAD);
                        } else if state.apply_act(&name, input, value) {
                            refresh_at = refresh_at.min(Instant::now() + REREAD);
                        }
                    }
                    None => {
                        push = None;
                        tally = None;
                        push_retry = Instant::now() + self.timing.retry;
                        refresh_at = Instant::now();
                    }
                },
                opened = finished(&mut opening) => {
                    opening = None;
                    push_retry = Instant::now() + self.timing.retry;
                    if opened.is_none() {
                        continue;
                    }
                    push = opened;
                    // Đọc lại một lần sau khi đăng ký, phòng thay đổi lọt giữa hai bước.
                    refresh_at = Instant::now();
                }
                () = self.reread.notified() => {
                    refresh_at = refresh_at.min(Instant::now() + REREAD);
                    continue;
                }
                () = self.lengths.changed.notified() => {
                    let before = state.clone();
                    self.lengths.fill(&mut state, Some(&before));
                }
                () = sleep_until(refresh_at) => {
                    if push.is_none() && opening.is_none() && Instant::now() >= push_retry {
                        opening = Some(open());
                    }
                    let mut fresh = match self.client.fetch_state(endpoint).await {
                        Ok(state) => state,
                        Err(error) => return error,
                    };
                    fresh.stamp(now_ms());
                    self.lengths.fill(&mut fresh, Some(&state));
                    if let (Some(fresh), Some(old)) = (&mut fresh.replay, &state.replay) {
                        fresh.quad = old.quad;
                    }
                    state = fresh;
                    if let Some(codes) = &tally {
                        state.apply_tally(codes);
                    }
                    let refresh = match push {
                        Some(_) => self.timing.refresh,
                        None => self.timing.refresh_without_push,
                    };
                    let next_item = state.next_item_in().map(|left| left.max(NEXT_ITEM));
                    refresh_at = Instant::now() + next_item.unwrap_or(refresh).min(refresh);
                }
            }
            self.show(&state, push.is_some());
        }
    }

    fn show(&self, state: &VmixState, live_tally: bool) {
        self.edit(|view| {
            view.phase = Phase::Connected;
            view.live_tally = live_tally;
            view.error = None;
            view.lost_at = None;
            if view.vmix.as_ref() != Some(state) {
                view.vmix = Some(state.clone());
            }
        });
    }

    /// Chỉ báo cho giao diện khi có gì đó thật sự khác.
    fn edit(&self, change: impl FnOnce(&mut ConnectionView)) {
        self.publish.edit(change);
    }
}

async fn next_event(push: &mut Option<PushStream>) -> Option<PushEvent> {
    match push {
        Some(stream) => stream.next().await,
        None => std::future::pending().await,
    }
}

async fn finished<F: Future + Unpin>(future: &mut Option<F>) -> F::Output {
    match future {
        Some(future) => future.await,
        None => std::future::pending().await,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}
