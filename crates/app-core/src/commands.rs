//! Mọi thứ gửi ra ngoài đều đi qua đây: lệnh của cue, HTTP Request và yêu cầu chụp ảnh.

use std::{
    net::Ipv4Addr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use domain::{
    Bus, CueItem, FunctionGroup, HttpMethod, InputRef, ItemBody, Sound, VolumeFade, find_function,
};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, mpsc, oneshot, watch},
    time::{Instant, sleep, timeout_at},
};
use ts_rs::TS;
use vmix::{Call, CommandClient, Endpoint, Input, Sent, Tally, VmixState, WebRequest, url_host};

use crate::{ConnectionView, Phase, faders::Faders, journal::Source};

/// Nghỉ giữa bước chọn mục Video List và bước chuyển cảnh (BR-29).
const AFTER_SELECT: Duration = Duration::from_millis(80);
/// Lệnh phải xếp hàng quá lâu vì vMix trả lời chậm thì bỏ, không bắn bù.
const STALE: Duration = Duration::from_secs(3);
/// Âm lượng chưa trả về đúng mức thì gửi lại sau mỗi khoảng này.
const VOLUME_RETRY: Duration = Duration::from_secs(1);
/// Đặt các video về đầu cùng lúc nhiều nhất chừng này lệnh, để không dồn dập vào vMix.
const REWIND_AT_ONCE: usize = 16;
/// Quá giờ này thì thôi không chờ nữa, vì lệnh của cue đầu đang đợi phía sau.
const REWIND_LIMIT: Duration = Duration::from_secs(1);

/// Lệnh có được gửi ra ngoài lúc này hay không.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Sending {
    On,
    #[default]
    Offline,
    /// Mock Mode không gửi gì ra ngoài (BR-25).
    Mock,
    /// vMix đang nối không nằm trong những máy được phép, xem [`allowed`].
    Locked,
}

/// Chốt duy nhất quyết định có được gửi hay không.
#[derive(Clone)]
pub struct Gate(watch::Receiver<Arc<ConnectionView>>);

impl Gate {
    pub fn new(connection: watch::Receiver<Arc<ConnectionView>>) -> Self {
        Self(connection)
    }

    /// Địa chỉ được phép gửi tới, hoặc lý do không được gửi.
    pub fn open(&self) -> Result<Endpoint, Sending> {
        let view = self.0.borrow();
        match view.phase {
            Phase::Mock => Err(Sending::Mock),
            Phase::Idle | Phase::Connecting | Phase::Retrying => Err(Sending::Offline),
            Phase::Connected => {
                if !allowed(&view) {
                    return Err(Sending::Locked);
                }
                Ok(Endpoint {
                    host: view.host.clone(),
                    http_port: view.port,
                    push_port: vmix::PUSH_PORT,
                })
            }
        }
    }

    /// Như [`Self::open`], nhưng chỉ khi vMix chạy trên chính máy này. Dành cho việc dùng chung ổ đĩa
    /// với vMix.
    pub fn open_here(&self) -> Option<Endpoint> {
        self.open().ok().filter(|e| is_this_machine(&e.host))
    }

    /// Đọc trạng thái vMix gần nhất. `None` khi chưa đọc được lần nào.
    pub(crate) fn vmix<T>(&self, read: impl FnOnce(&VmixState) -> T) -> Option<T> {
        self.0.borrow().vmix.as_ref().map(read)
    }

    /// Input này trong vMix lúc này. `None` khi chưa đọc được trạng thái hoặc vMix không có.
    pub fn input(&self, input: &InputRef) -> Option<Input> {
        let view = self.0.borrow();
        let mut inputs = view.vmix.as_ref()?.inputs.iter();
        inputs.find(|i| same_input(i, input)).cloned()
    }

    /// Các video đặt về đầu được (FR-33).
    pub fn clips(&self) -> Vec<InputRef> {
        let view = self.0.borrow();
        let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
        let clips = inputs.filter(|i| i.is_clip()).map(|i| InputRef {
            key: i.key.clone(),
            number: i.number,
            title: i.title.clone(),
            kind: i.kind.clone(),
        });
        clips.collect()
    }

    /// Đã biết danh sách input và chắc chắn không có input này.
    pub fn lacks(&self, input: &InputRef) -> bool {
        // Chỉ mượn một lần. Mượn lồng nhau mà có lần ghi chen giữa thì hai bên khóa nhau mãi.
        let view = self.0.borrow();
        let known = view.vmix.as_ref();
        known.is_some_and(|vmix| !vmix.inputs.iter().any(|i| same_input(i, input)))
    }

    /// Tally tới trễ nhiều nhất chừng này.
    fn tally_lag(&self) -> Duration {
        match self.0.borrow().live_tally {
            true => Duration::from_millis(300),
            false => Duration::from_secs(2),
        }
    }

    pub fn state(&self) -> Sending {
        self.open().err().unwrap_or(Sending::On)
    }
}

/// Theo khóa. Chỉ dùng số khi lệnh không có khóa.
pub fn same_input(input: &Input, wanted: &InputRef) -> bool {
    match wanted.key.as_str() {
        "" => input.number == wanted.number,
        key => input.key == key,
    }
}

/// Được gửi lệnh tới vMix này hay không: vMix giả lập trên chính máy này, hoặc một vMix thật mà
/// người dùng đã cho phép tại app, xem [`crate::Connection::allow`].
fn allowed(view: &ConnectionView) -> bool {
    view.vmix.as_ref().is_some_and(|vmix| match vmix.simulated {
        true => is_this_machine(&view.host),
        false => view.allowed,
    })
}

pub(crate) fn is_this_machine(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host == "[::1]"
        || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Outcome {
    Done,
    /// vMix trả lời là lỗi, ví dụ không có input đó.
    Rejected,
    /// Đã gửi nhưng không có trả lời, nên không biết đã chạy hay chưa (BR-38).
    Unknown,
    /// vMix báo xong mà không bật. vMix mới cài làm vậy khi còn chờ người dùng xác nhận cài đặt ghi hình.
    NotStarted,
    /// Mất kết nối, lệnh chưa tới được máy kia.
    NotSent,
    /// Quá giờ của lệnh nên bỏ, không gửi bù.
    Late,
    /// Đang ở Mock Mode.
    Mock,
    /// vMix đang nối không được phép nhận lệnh.
    Locked,
    /// HTTP Request tới một máy khác, chưa được phép ở giai đoạn này.
    OtherMachine,
    /// Kênh overlay chưa gán input nên không có gì để bật.
    NoInput,
    /// vMix đang nối không có input của lệnh, nên không gửi.
    MissingInput,
    /// Hình đã chuyển nhưng âm lượng chưa về đúng mức. App tự gửi lại.
    Volume,
    /// Hình đã chuyển nhưng tiếng chưa tới đủ các bus đã chọn.
    Bus,
    /// Dải âm lượng đang ở 0 mà không phải do app tắt, nên không biết trả về mức nào.
    NoLevel,
    /// Show trong vMix không có input Replay.
    NoReplay,
    /// Replay nhanh cần đang ghi replay (BR-31).
    NotRecording,
    /// Không có cue đó, hoặc chưa mở kế hoạch.
    NoCue,
    /// Lệnh chỉ dùng được khi đang phát.
    NotPlaying,
    /// Chưa khai báo camera nào, hoặc camera này vừa bị xóa.
    NoCamera,
    /// Camera hoặc quy tắc chưa có địa chỉ, chưa chọn input.
    NoTarget,
    /// Preset này chưa lưu vị trí nào.
    NotSaved,
    /// Lưu preset này sẽ tạo thêm một input ảo trong vMix, phải hỏi trước (UC-14).
    WillCreateInput,
    /// Chưa khai địa chỉ hình của camera nên chưa bám khuôn mặt được.
    NoPicture,
    /// Thiết bị nhận lệnh nhưng không làm.
    DeviceRejected,
    /// Đã gửi mà thiết bị không trả lời.
    DeviceSilent,
    /// Không nối được tới thiết bị.
    DeviceOffline,
    /// Thiết bị nằm ngoài máy này, chưa được phép gửi tới. Xem crate `outbound`.
    DeviceLocked,
    /// Đích phải là địa chỉ IP.
    BadAddress,
    /// Mất nguồn điều khiển khi đang giữ, app đã tự dừng camera (BR-36).
    LetGo,
}

impl Outcome {
    /// Có cần báo trên nút lệnh hay không. Mock và khóa là trạng thái chung, đã báo ở thanh phát.
    pub fn is_problem(self) -> bool {
        !matches!(self, Self::Done | Self::Mock | Self::Locked)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub outcome: Outcome,
    /// Chi tiết kỹ thuật, có thể rỗng.
    pub detail: String,
    /// Những gì đã hoặc sẽ gửi.
    pub request: String,
    pub took: Duration,
}

enum Task {
    Command(Sound),
    /// Đặt các video này về đầu.
    Rewind(Vec<InputRef>),
}

struct Job {
    item: CueItem,
    task: Task,
    source: Source,
    queued: Instant,
    /// Lệnh của cue bị bỏ khi nhảy cue hoặc dừng. `None` là không bị bỏ theo cue.
    epoch: Option<u32>,
    /// Chờ quá lâu thì bỏ.
    expires: bool,
    /// Người đang chờ kết quả.
    reply: Option<oneshot::Sender<Report>>,
}

/// Hàng đợi lệnh. vMix nhận lần lượt đúng thứ tự, còn engine không bao giờ phải chờ mạng.
pub struct Commands {
    jobs: mpsc::UnboundedSender<Job>,
    epoch: Arc<AtomicU32>,
    /// Đầu ra và replay không liên quan tới thứ tự cắt hình, mà có lệnh vMix trả lời chậm,
    /// ví dụ bật phát trực tiếp. Hàng riêng để chúng không giữ chân lệnh của cue.
    pub outputs: Lane,
    pub replay: Lane,
}

/// Hàng lệnh phụ, cũng lần lượt đúng thứ tự.
pub struct Lane(mpsc::UnboundedSender<LaneJob>);

struct LaneJob {
    item: CueItem,
    calls: Vec<Call>,
    source: Source,
    queued: Instant,
    reply: oneshot::Sender<Report>,
}

impl Lane {
    fn spawn(
        sender: Sender,
        report: impl Fn(&CueItem, Source, Report) + Send + Sync + 'static,
    ) -> Self {
        let (jobs, mut inbox) = mpsc::unbounded_channel::<LaneJob>();
        tokio::spawn(async move {
            while let Some(job) = inbox.recv().await {
                let started = Instant::now();
                let result = if job.queued.elapsed() > STALE {
                    late()
                } else {
                    let result = sender.vmix(&job.calls).await;
                    finished(describe_all(&job.calls), result, started)
                };
                let _ = job.reply.send(result.clone());
                report(&job.item, job.source, result);
            }
        });
        Self(jobs)
    }

    /// Gửi các bước cách nhau 80 ms, bước nào lỗi thì dừng ở đó (BR-30). `item` chỉ để ghi
    /// nhật ký. Đã vào hàng ngay khi hàm này trả về.
    pub fn ask(
        &self,
        item: CueItem,
        calls: Vec<Call>,
        source: Source,
    ) -> impl Future<Output = Report> + use<> {
        let (reply, answer) = oneshot::channel();
        let _ = self.0.send(LaneJob {
            item,
            calls,
            source,
            queued: Instant::now(),
            reply,
        });
        async move { answer.await.unwrap_or_else(|_| late()) }
    }
}

impl Commands {
    /// Phải gọi bên trong một runtime Tokio. `report` được gọi một lần cho mỗi lệnh.
    /// `moved` được báo khi vị trí phát của input nào đó có thể vừa đổi.
    pub fn spawn(
        gate: Gate,
        timeout: Duration,
        moved: Arc<Notify>,
        faders: Faders,
        report: impl Fn(&CueItem, Source, Report) + Clone + Send + Sync + 'static,
    ) -> Self {
        let (jobs, mut inbox) = mpsc::unbounded_channel::<Job>();
        let epoch = Arc::<AtomicU32>::default();
        let current = epoch.clone();
        let sender = Sender {
            gate,
            client: CommandClient::new(timeout),
            moved,
            faders,
        };
        let outputs = Lane::spawn(sender.clone(), report.clone());
        let replay = Lane::spawn(sender.clone(), report.clone());
        tokio::spawn(async move {
            let mut memory = Memory::default();
            loop {
                let job = tokio::select! {
                    biased;
                    job = inbox.recv() => job,
                    () = sleep(VOLUME_RETRY), if !memory.owed.is_empty() => {
                        sender.settle_volumes(&mut memory, &report).await;
                        continue;
                    }
                };
                let Some(job) = job else { return };
                if job
                    .epoch
                    .is_some_and(|e| e != current.load(Ordering::Acquire))
                {
                    continue;
                }
                if matches!(job.item.body, ItemBody::LineBreak) {
                    // Không phải lệnh, chỉ để biết mọi thứ xếp trước đã xong.
                    sender.settle_volumes(&mut memory, &report).await;
                    drop(job.reply);
                    continue;
                }
                let report = report.clone();
                let source = job.source;
                let done = move |item: &CueItem, result: Report| {
                    if let Some(reply) = job.reply {
                        let _ = reply.send(result.clone());
                    }
                    report(item, source, result);
                };
                let sound = match job.task {
                    Task::Command(sound) => sound,
                    Task::Rewind(clips) => {
                        done(&job.item, sender.rewind(&clips).await);
                        continue;
                    }
                };
                if job.expires && job.queued.elapsed() > STALE {
                    done(&job.item, late());
                } else if matches!(job.item.body, ItemBody::Http { .. }) {
                    // Thiết bị khác trả lời chậm thì không được giữ chân lệnh vMix.
                    let sender = sender.clone();
                    tokio::spawn(async move {
                        let mut memory = Memory::default();
                        let result = sender.run(&job.item, &sound, source, &mut memory).await;
                        done(&job.item, result);
                    });
                } else {
                    let result = sender.run(&job.item, &sound, source, &mut memory).await;
                    done(&job.item, result);
                }
            }
        });
        Self {
            jobs,
            epoch,
            outputs,
            replay,
        }
    }

    /// Lệnh của cue.
    pub fn push(&self, item: CueItem, sound: Sound) {
        let epoch = Some(self.epoch.load(Ordering::Acquire));
        self.send(item, Task::Command(sound), Source::Show, epoch, true, None);
    }

    /// Đặt video về đầu trước các lệnh của cue. `item` chỉ để ghi nhận kết quả.
    pub fn push_rewind(&self, item: CueItem, clips: Vec<InputRef>) {
        let epoch = Some(self.epoch.load(Ordering::Acquire));
        self.send(item, Task::Rewind(clips), Source::Show, epoch, true, None);
    }

    /// Đưa một kênh overlay về trạng thái cần có. Trễ mấy vẫn phải gửi, vì bỏ lệnh tắt thì
    /// overlay nằm lại trên hình.
    pub fn push_state(&self, item: CueItem, source: Source) {
        let task = Task::Command(Sound::default());
        self.send(item, task, source, None, false, None);
    }

    /// Lệnh bấm tay, xếp chung hàng để đúng thứ tự. Đã vào hàng ngay khi hàm này trả về,
    /// còn kết quả thì chờ ở giá trị trả về.
    pub fn ask(
        &self,
        item: CueItem,
        sound: Sound,
        source: Source,
    ) -> impl Future<Output = Report> + use<> {
        self.answer(item, Task::Command(sound), source)
    }

    pub async fn ask_rewind(&self, item: CueItem, clips: Vec<InputRef>, source: Source) -> Report {
        self.answer(item, Task::Rewind(clips), source).await
    }

    fn answer(
        &self,
        item: CueItem,
        task: Task,
        source: Source,
    ) -> impl Future<Output = Report> + use<> {
        let (reply, answer) = oneshot::channel();
        self.send(item, task, source, None, true, Some(reply));
        async move { answer.await.unwrap_or_else(|_| late()) }
    }

    /// Chờ mọi lệnh đã xếp hàng chạy xong.
    pub async fn finish(&self) {
        let (reply, done) = oneshot::channel();
        let marker = CueItem::new("", ItemBody::LineBreak);
        let nothing = Task::Command(Sound::default());
        self.send(marker, nothing, Source::App, None, false, Some(reply));
        let _ = done.await;
    }

    fn send(
        &self,
        item: CueItem,
        task: Task,
        source: Source,
        epoch: Option<u32>,
        expires: bool,
        reply: Option<oneshot::Sender<Report>>,
    ) {
        let _ = self.jobs.send(Job {
            item,
            task,
            source,
            queued: Instant::now(),
            epoch,
            expires,
            reply,
        });
    }

    /// Bỏ mọi lệnh của cue còn xếp hàng. Lệnh đang gửi dở thì không rút lại được.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn late() -> Report {
    Report {
        outcome: Outcome::Late,
        detail: String::new(),
        request: String::new(),
        took: Duration::ZERO,
    }
}

/// Những gì hàng lệnh nhớ từ lệnh này sang lệnh khác.
#[derive(Default)]
struct Memory {
    /// Input vừa được đưa lên Program, dùng khi tally chưa kịp về.
    /// `None` ở vế đầu: vừa Cut từ Preview, chỉ tally mới biết input nào vừa lên.
    on_air: Option<(Option<InputRef>, Instant)>,
    /// Input đang nằm ở mức 0 vì lệnh trả âm lượng chưa tới nơi.
    owed: Vec<Owed>,
}

struct Owed {
    /// Lệnh đã gây ra, để bỏ dấu lỗi trên nút khi xong.
    item: CueItem,
    source: Source,
    input: InputRef,
    call: Call,
    /// Lệnh đó còn chưa định tuyến được tới các bus này. Trả xong âm lượng thì báo tiếp.
    buses: Option<String>,
    since: Instant,
}

/// Lý do không xong, kèm chi tiết để ghi nhật ký.
#[derive(Debug, PartialEq, Eq)]
struct Fault(Outcome, String);

impl From<Outcome> for Fault {
    fn from(outcome: Outcome) -> Self {
        Self(outcome, String::new())
    }
}

#[derive(Clone)]
struct Sender {
    gate: Gate,
    client: CommandClient,
    moved: Arc<Notify>,
    faders: Faders,
}

impl Sender {
    async fn run(
        &self,
        item: &CueItem,
        sound: &Sound,
        source: Source,
        memory: &mut Memory,
    ) -> Report {
        let started = Instant::now();
        let (request, result) = match &item.body {
            ItemBody::Vmix {
                function,
                input,
                params,
                ..
            } => {
                let calls = calls(function, input.as_ref(), params.iter());
                let on_air = calls.iter().position(|c| takes_the_air(&c.function));
                let result = match (input, on_air) {
                    (Some(input), Some(step)) => {
                        let owner = (item, source);
                        self.take(owner, input, &calls, step, sound, memory).await
                    }
                    _ => {
                        let result = self.vmix(&calls).await;
                        if on_air.is_some() {
                            memory.on_air = Some((None, Instant::now()));
                        }
                        (describe_all(&calls), result)
                    }
                };
                if let Some(input) = input
                    && function.starts_with("SetVolume")
                    && result.1 == Ok(Sent::Done)
                {
                    // Người dùng vừa tự đặt mức khác, đừng ghi đè.
                    memory.owed.retain(|owed| owed.input != *input);
                }
                if moves_playback(function) {
                    self.moved.notify_one();
                }
                result
            }
            ItemBody::Http {
                method,
                url,
                content_type,
                body,
            } => {
                let method = method_name(*method);
                let request = WebRequest {
                    method,
                    url,
                    content_type,
                    body,
                };
                (format!("{method} {url}"), self.web(&request).await)
            }
            ItemBody::Text | ItemBody::LineBreak => (String::new(), Ok(Sent::Done)),
        };
        finished(request, result, started)
    }

    async fn vmix(&self, calls: &[Call]) -> Result<Sent, Fault> {
        for (index, call) in calls.iter().enumerate() {
            if index > 0 {
                sleep(AFTER_SELECT).await;
            }
            match self.call(call).await? {
                Sent::Done => {}
                failed => return Ok(failed),
            }
        }
        Ok(Sent::Done)
    }

    async fn call(&self, call: &Call) -> Result<Sent, Outcome> {
        // Hỏi lại trước từng bước, vì có thể vừa vào Mock Mode.
        let endpoint = self.gate.open().map_err(blocked)?;
        Ok(self.client.call(&endpoint, call).await)
    }

    /// Đặt các video về đầu. Một video lỗi không cản các video khác, và chỉ báo một lần
    /// cho cả loạt.
    async fn rewind(&self, clips: &[InputRef]) -> Report {
        let started = Instant::now();
        let calls = clips
            .iter()
            .map(|c| to_input(Call::new("Restart"), Some(c)));
        let calls: Vec<_> = calls.enumerate().collect();
        let restarts = calls
            .into_iter()
            .map(|(index, call)| async move { (index, self.call(&call).await) });
        let mut restarts = stream::iter(restarts).buffer_unordered(REWIND_AT_ONCE);
        let mut left: Vec<_> = clips.iter().map(|clip| Some(clip.title.as_str())).collect();
        let mut worst = None;
        while let Ok(Some((index, result))) =
            timeout_at(started + REWIND_LIMIT, restarts.next()).await
        {
            let failed = match result {
                Ok(Sent::Done) => {
                    left[index] = None;
                    continue;
                }
                Ok(Sent::Rejected(_)) => Outcome::Rejected,
                Ok(Sent::NotSent(_)) => Outcome::NotSent,
                Ok(Sent::Unknown(_)) => Outcome::Unknown,
                Err(outcome) => outcome,
            };
            worst.get_or_insert(failed);
        }
        self.moved.notify_one();
        let left: Vec<_> = left.into_iter().flatten().collect();
        Report {
            outcome: match left.is_empty() {
                true => Outcome::Done,
                false => worst.unwrap_or(Outcome::Unknown),
            },
            detail: left.join(", "),
            request: format!("Function=Restart × {}", clips.len()),
            took: started.elapsed(),
        }
    }

    /// Gửi tiếng của `input` tới các bus đã chọn (BR-28). Chỉ bật thêm, không gỡ khỏi bus nào,
    /// vì gỡ nhầm là mất tiếng đang phát. Trả về các bus chưa xong.
    async fn route(&self, input: &InputRef, buses: &[Bus], sent: &mut Vec<String>) -> Vec<String> {
        let mut missing = Vec::new();
        let mut buses = buses.iter().map(|bus| format!("{bus:?}"));
        while let Some(bus) = buses.next() {
            let call = to_input(Call::new("AudioBusOn"), Some(input)).with("Value", &bus);
            sent.push(describe(&call));
            match self.call(&call).await {
                Ok(Sent::Done) => {}
                Ok(Sent::Rejected(_)) => missing.push(bus),
                // vMix không trả lời thì đừng thử tiếp, để không giữ chân lệnh kế.
                _ => {
                    missing.push(bus);
                    missing.extend(buses.by_ref());
                }
            }
        }
        missing
    }

    /// Các lệnh âm lượng đi kèm khi đưa `input` lên hình, `None` nếu input không có tiếng.
    fn fade(&self, fade: VolumeFade, input: &InputRef, memory: &Memory) -> Option<Fade> {
        let live = self.gate.input(input)?;
        live.muted?;
        // Người dùng đang kéo fader của input này, hoặc đã tắt nó trong mixer.
        if self.faders.held(&live.key) {
            return None;
        }
        let recent = memory.on_air.as_ref();
        let recent = recent.filter(|(_, at)| at.elapsed() < self.gate.tally_lag());
        let on_air = match recent {
            Some((Some(last), _)) => same_input(&live, last) || !live.overlays.is_empty(),
            // Chưa biết thì coi như đang lên sóng: thà không fade từ 0 còn hơn hụt tiếng.
            Some((None, _)) => true,
            None => live.tally == Tally::Program,
        };
        let level = fade.level.min(100);
        let set = |level: u8| {
            let call = to_input(Call::new("SetVolume"), Some(input));
            call.with("Value", level.to_string())
        };
        let raise = to_input(Call::new("SetVolumeFade"), Some(input));
        Some(Fade {
            quiet: (!on_air).then(|| set(0)),
            raise: match fade.ms {
                0 => set(level),
                ms => raise.with("Value", format!("{level},{ms}")),
            },
            restore: set(level),
            key: live.key,
            ms: fade.ms,
        })
    }

    /// Đưa một input lên hình ở bước `step`, kèm fade âm lượng (BR-27) và định tuyến bus
    /// (BR-28) nếu có. Nâng tiếng trước rồi mới tới bus, để bus lỗi không giữ tiếng ở mức 0.
    async fn take(
        &self,
        (item, source): (&CueItem, Source),
        input: &InputRef,
        calls: &[Call],
        step: usize,
        sound: &Sound,
        memory: &mut Memory,
    ) -> (String, Result<Sent, Fault>) {
        let started = Instant::now();
        let fade = sound.fade.and_then(|f| self.fade(f, input, memory));
        let has_sound = self.gate.input(input).is_some_and(|i| i.muted.is_some());
        let mut sent = Vec::new();
        for (index, call) in calls.iter().enumerate() {
            if index > 0 {
                sleep(AFTER_SELECT).await;
            }
            let fade = fade.as_ref().filter(|_| index == step);
            let mut lowered = false;
            let mut volume_failed = false;
            if let Some(quiet) = fade.and_then(|f| f.quiet.as_ref()) {
                // Bước này lỗi thì vẫn chuyển cảnh, hình quan trọng hơn.
                sent.push(describe(quiet));
                let result = self.call(quiet).await;
                lowered = matches!(result, Ok(Sent::Done | Sent::Unknown(_)));
            }
            sent.push(describe(call));
            let result = self.call(call).await;
            let done = result == Ok(Sent::Done);
            if done && index == step {
                memory.on_air = Some((Some(input.clone()), Instant::now()));
            }
            if let Some(fade) = fade
                && self.faders.touched_since(&fade.key, started)
            {
                // Người dùng vừa tự đặt mức trong lúc chuyển cảnh: mức đó thắng. Lệnh đưa về 0
                // ở trên có thể đã đè lên, nên gửi lại giá trị của họ.
                memory.owed.retain(|owed| owed.input != *input);
                self.faders.assert_again(&fade.key);
            } else if let Some(fade) = fade
                && (done || lowered)
            {
                let back = if done { &fade.raise } else { &fade.restore };
                sent.push(describe(back));
                memory.owed.retain(|owed| owed.input != *input);
                if done {
                    self.faders.fading(&fade.key, fade.ms);
                }
                let settled = self.call(back).await;
                if self.faders.touched_since(&fade.key, started) {
                    self.faders.assert_again(&fade.key);
                } else if lowered && !matches!(settled, Ok(Sent::Done | Sent::Rejected(_))) {
                    memory.owed.push(Owed {
                        item: item.clone(),
                        source,
                        input: input.clone(),
                        call: back.clone(),
                        buses: None,
                        since: started,
                    });
                }
                volume_failed = done && settled != Ok(Sent::Done);
            }
            if !done {
                return (sent.join(" → "), result.map_err(Fault::from));
            }
            if index != step {
                continue;
            }
            let missing = match has_sound {
                true => self.route(input, &sound.buses, &mut sent).await.join(", "),
                false => String::new(),
            };
            let outcome = match (volume_failed, missing.is_empty()) {
                (false, true) => continue,
                (false, false) => Outcome::Bus,
                (true, _) => Outcome::Volume,
            };
            if volume_failed
                && !missing.is_empty()
                && let Some(owed) = memory.owed.iter_mut().find(|owed| owed.input == *input)
            {
                owed.buses = Some(missing.clone());
            }
            return (sent.join(" → "), Err(Fault(outcome, missing)));
        }
        (sent.join(" → "), Ok(Sent::Done))
    }

    /// Gửi lại các lệnh trả âm lượng còn nợ. Đặt mức thì gửi hai lần cũng như một, nên gửi lại
    /// được, khác với lệnh chuyển cảnh (BR-38).
    async fn settle_volumes(
        &self,
        memory: &mut Memory,
        report: &impl Fn(&CueItem, Source, Report),
    ) {
        for owed in std::mem::take(&mut memory.owed) {
            if self.gate.open().is_err() {
                memory.owed.push(owed);
                continue;
            }
            if self.gate.lacks(&owed.input) {
                // Đã nối sang máy vMix khác, hoặc input đã bị xóa.
                continue;
            }
            let started = Instant::now();
            let settled = || match &owed.buses {
                Some(buses) => (Outcome::Bus, buses.clone()),
                None => (Outcome::Done, String::new()),
            };
            // Người dùng đã tự kéo fader từ lúc đó thì hết nợ, không ghi đè lên tay họ.
            let taken = |faders: &Faders| {
                let input = self.gate.input(&owed.input);
                input.filter(|i| faders.touched_since(&i.key, owed.since))
            };
            let (outcome, detail) = if taken(&self.faders).is_some() {
                settled()
            } else {
                let result = self.call(&owed.call).await;
                match (taken(&self.faders), result) {
                    (Some(input), _) => {
                        self.faders.assert_again(&input.key);
                        settled()
                    }
                    (None, Ok(Sent::Done)) => settled(),
                    (None, Ok(Sent::Rejected(detail))) => (Outcome::Rejected, detail),
                    _ => {
                        memory.owed.push(owed);
                        continue;
                    }
                }
            };
            let result = Report {
                outcome,
                detail,
                request: describe(&owed.call),
                took: started.elapsed(),
            };
            report(&owed.item, owed.source, result);
        }
    }

    async fn web(&self, request: &WebRequest<'_>) -> Result<Sent, Fault> {
        self.gate.open().map_err(blocked)?;
        match url_host(request.url) {
            None => Ok(Sent::NotSent(request.url.to_owned())),
            Some(host) if !is_this_machine(&host) => Err(Outcome::OtherMachine.into()),
            Some(_) => Ok(self.client.request(request).await),
        }
    }
}

struct Fade {
    /// Đưa về 0 trước khi chuyển. `None` khi input đã lên sóng, để tiếng không bị hụt.
    quiet: Option<Call>,
    raise: Call,
    /// Chuyển cảnh lỗi thì trả ngay về mức đích.
    restore: Call,
    /// Khóa của input trong vMix.
    key: String,
    ms: u32,
}

fn finished(request: String, result: Result<Sent, Fault>, started: Instant) -> Report {
    let (outcome, detail) = match result {
        Ok(Sent::Done) => (Outcome::Done, String::new()),
        Ok(Sent::Rejected(detail)) => (Outcome::Rejected, detail),
        Ok(Sent::Unknown(detail)) => (Outcome::Unknown, detail),
        Ok(Sent::NotSent(detail)) => (Outcome::NotSent, detail),
        Err(Fault(outcome, detail)) => (outcome, detail),
    };
    Report {
        outcome,
        detail,
        request,
        took: started.elapsed(),
    }
}

/// Lệnh vMix này đưa input lên Program. `SelectIndex` một mình chỉ đổi mục đang chọn.
fn takes_the_air(function: &str) -> bool {
    function != "SelectIndex" && find_function(function).is_some_and(|f| f.puts_on_air())
}

/// Chạy, dừng, tua hoặc đổi mục đang phát.
fn moves_playback(function: &str) -> bool {
    let group = find_function(function).map(|f| f.group);
    matches!(group, Some(FunctionGroup::Playback | FunctionGroup::List))
}

pub(crate) fn blocked(reason: Sending) -> Outcome {
    match reason {
        Sending::Mock => Outcome::Mock,
        Sending::Locked => Outcome::Locked,
        Sending::Offline | Sending::On => Outcome::NotSent,
    }
}

fn method_name(method: HttpMethod) -> &'static str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Patch => "PATCH",
        HttpMethod::Delete => "DELETE",
    }
}

fn to_input(call: Call, input: Option<&InputRef>) -> Call {
    match input {
        // Theo khóa, để vMix đánh số lại vẫn đúng input (BR-26).
        Some(input) if !input.key.is_empty() => call.with("Input", &input.key),
        Some(input) => call.with("Input", input.number.to_string()),
        None => call,
    }
}

/// Đổi một lệnh trong cue thành các lần gọi vMix. Cùng quy tắc với `preview` của giao diện.
fn calls<'a>(
    function: &str,
    input: Option<&InputRef>,
    params: impl Iterator<Item = (&'a String, &'a String)>,
) -> Vec<Call> {
    let to_input = |call| to_input(call, input);
    let mut effect = "";
    let mut call = to_input(Call::new(function));
    for (name, value) in params.filter(|(_, value)| !value.is_empty()) {
        match name.as_str() {
            "Transition" => effect = value,
            _ => call = call.with(name, value),
        }
    }
    match function {
        // Lệnh riêng của app, vMix không có hàm này.
        "SelectVideoList" => vec![to_input(Call::new(if effect.is_empty() {
            "Cut"
        } else {
            effect
        }))],
        "SelectIndex" if !effect.is_empty() => vec![call, to_input(Call::new(effect))],
        _ => vec![call],
    }
}

fn describe_all(calls: &[Call]) -> String {
    calls.iter().map(describe).collect::<Vec<_>>().join(" → ")
}

pub(crate) fn describe(call: &Call) -> String {
    let mut text = format!("Function={}", call.function);
    for (name, value) in &call.params {
        text.push_str(&format!("&{name}={value}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn gate(host: &str, simulated: bool, allowed: bool) -> Gate {
        let view = ConnectionView {
            phase: Phase::Connected,
            host: host.into(),
            port: 8088,
            vmix: Some(VmixState {
                version: "30.0.0.12".into(),
                simulated,
                ..Default::default()
            }),
            allowed,
            ..Default::default()
        };
        Gate::new(watch::channel(Arc::new(view)).1)
    }

    #[test]
    fn a_real_vmix_needs_permission_and_a_fake_one_must_be_here() {
        for host in ["127.0.0.1", "192.168.1.100"] {
            assert_eq!(gate(host, false, false).state(), Sending::Locked, "{host}");
            assert_eq!(gate(host, false, true).state(), Sending::On, "{host}");
        }
        assert_eq!(gate("127.0.0.1", true, false).state(), Sending::On);
        // Tự nhận là giả lập mà ở máy khác thì không tin, kể cả khi có quyền.
        assert_eq!(gate("192.168.1.100", true, true).state(), Sending::Locked);
    }

    #[test]
    fn files_are_shared_only_with_a_vmix_on_this_machine() {
        assert!(gate("127.0.0.1", false, true).open_here().is_some());
        assert!(gate("127.0.0.1", false, false).open_here().is_none());
        assert!(gate("192.168.1.100", false, true).open_here().is_none());
    }

    fn text(function: &str, params: &[(&str, &str)]) -> String {
        let input = InputRef {
            key: "abc".into(),
            number: 4,
            ..Default::default()
        };
        let params: BTreeMap<String, String> = params
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let calls = calls(function, Some(&input), params.iter());
        describe_all(&calls)
    }

    #[test]
    fn turns_items_into_vmix_calls() {
        assert_eq!(
            text("Fade", &[("Duration", "500")]),
            "Function=Fade&Input=abc&Duration=500"
        );
        assert_eq!(
            text("SetText", &[("Value", "")]),
            "Function=SetText&Input=abc"
        );
        assert_eq!(
            text("SelectVideoList", &[("Transition", "Fade")]),
            "Function=Fade&Input=abc"
        );
        assert_eq!(
            text("SelectIndex", &[("Value", "3"), ("Transition", "Cut")]),
            "Function=SelectIndex&Input=abc&Value=3 → Function=Cut&Input=abc"
        );
        assert_eq!(
            text("SelectIndex", &[("Value", "3")]),
            "Function=SelectIndex&Input=abc&Value=3"
        );
    }

    #[test]
    fn only_loopback_counts_as_this_machine() {
        for host in ["127.0.0.1", "127.8.0.1", "LocalHost", "[::1]"] {
            assert!(is_this_machine(host), "{host}");
        }
        for host in ["192.168.1.5", "0.0.0.0", "vmix-pc", "localhost.vn", ""] {
            assert!(!is_this_machine(host), "{host}");
        }
    }
}
