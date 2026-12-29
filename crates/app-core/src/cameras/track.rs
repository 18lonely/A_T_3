//! Tự động bám khuôn mặt của một camera (F-24): đọc hình, tìm khuôn mặt, rồi lái camera qua đúng
//! hộp thư mà tay người dùng.
//!
//! Ba phần chạy riêng để không phần nào giữ chân phần khác:
//!
//! * tác vụ đọc hình, luôn đọc và chỉ giữ khung mới nhất;
//! * một luồng riêng cho bộ nhận diện, vì nó ăn CPU và có thể treo;
//! * tác vụ điều khiển, 50 ms một nhịp, không chờ hai phần kia. Phần nào dừng thì khung cuối quá
//!   hạn và camera tự dừng (BR-36).
//!
//! Khung hình chỉ nằm trong RAM: không ghi ra đĩa, không gửi đi đâu. Vị trí khuôn mặt không vào nhật
//! ký.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, Weak},
    thread,
    time::{Duration, Instant},
};

use outbound::{Exit, PictureFault, PictureKind, Refusal, Shape};
use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{MissedTickBehavior, interval, sleep, sleep_until, timeout},
};
use tracking::{
    Air, Detector, FRESH, Face, Frame, HEIGHT, OnAir, Outline, Pace, RATE, Shot, State, Tracker,
    WIDTH, Why, YuNet,
};
use ts_rs::TS;
use vmix::Tally;

use super::{
    Inner,
    setup::{CameraLink, PtzCamera, TrackLost, TrackOnAir, TrackSetup},
};
use crate::{ConnectionView, Phase, commands::same_input};

const TICK: Duration = Duration::from_millis(50);
/// Chờ một ảnh JPEG.
const PICTURE: Duration = Duration::from_millis(1000);
/// Hỏng một lần thì thử lại ngay, hỏng nữa thì thưa ra.
const SOON: Duration = Duration::from_millis(200);
const RETRY: Duration = Duration::from_secs(2);
/// Chừng này mà ffmpeg không đưa ra khung nào thì mở lại.
const STUCK: Duration = Duration::from_secs(8);
/// Khung trong luồng video trễ thêm quá mức này thì bỏ, bỏ liền quá lâu thì mở lại từ hình mới nhất.
const BEHIND: Duration = Duration::from_millis(300);
const TOO_LONG_BEHIND: Duration = Duration::from_secs(2);
/// Hỏi ảnh JPEG mỗi giây chừng này lần. Nhiều hơn số lần tìm khuôn mặt, để biết sớm khi hình đứng.
const HTTP_RATE: u32 = 10;
/// ffmpeg đưa ra chừng này khung mỗi giây.
const VIDEO_RATE: u32 = 25;
/// Coi như khung đã cũ chừng này khi tới app, gồm một phần cố định và vài hình của camera. BR-36 tính từ
/// lúc camera chụp. Đo với ffmpeg 9.1 và nguồn H.264: RTSP tới 116 ms, SRT tới khoảng 170 ms.
const RTSP: Held = Held {
    base: Duration::from_millis(60),
    pictures: 1,
};
const SRT: Held = Held {
    base: Duration::from_millis(100),
    pictures: 2,
};
/// Không biết camera chụp ảnh JPEG lúc nào trong lúc trả lời, nên tính muộn nhất là chừng này sau khi hỏi.
const ASKED: Duration = Duration::from_millis(90);
/// Nhịp hình của camera, đo từ các khung khác nhau. Ngoài khoảng này thì là cảnh tĩnh hoặc khựng.
const STEPS: [Duration; 2] = [Duration::from_millis(40), Duration::from_millis(150)];

#[derive(Clone, Copy)]
struct Held {
    base: Duration,
    pictures: u32,
}

/// Bộ nhận diện chạy một khung lâu hơn mức này thì coi như treo.
const HUNG: Duration = Duration::from_millis(1500);

/// Những thứ bám khuôn mặt cần từ bên ngoài.
#[derive(Clone)]
pub struct Vision {
    /// Tạo một bộ nhận diện mới, mỗi camera một bộ.
    pub detector: Arc<dyn Fn() -> Box<dyn Detector> + Send + Sync>,
    /// Đường dẫn đầy đủ tới `ffmpeg.exe`, tìm lại mỗi lần cần để người dùng vừa cài là dùng được.
    pub ffmpeg: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

impl Default for Vision {
    fn default() -> Self {
        Self {
            detector: Arc::new(|| Box::new(YuNet::built_in())),
            ffmpeg: Arc::new(|| None),
        }
    }
}

/// Trạng thái theo sơ đồ ở mục 10.5 của đặc tả.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackState {
    #[default]
    Off,
    Starting,
    Failed,
    Searching,
    Following,
    Lost,
    Returning,
    Hand,
    Still,
}

/// Vì sao chưa bám được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackProblem {
    /// Địa chỉ hình viết sai, hoặc kiểu chưa hỗ trợ.
    BadUrl,
    /// Đích phải là địa chỉ IP.
    BadAddress,
    /// Camera nằm ngoài máy này, chưa được phép nối.
    Locked,
    /// Không nối được tới camera.
    Offline,
    /// Nối được mà không có hình.
    Silent,
    Login,
    /// Camera bảo sang địa chỉ khác, app không đi theo.
    Moved,
    Missing,
    NotPicture,
    NoFfmpeg,
    Stopped,
    /// Hình không đổi.
    Frozen,
    /// Hình tới quá thưa hoặc quá trễ để lái.
    Slow,
    /// Bộ nhận diện treo hoặc hỏng.
    DetectorHung,
}

/// Những gì mọi màn hình cần để hiện và chỉnh tự bám. Không có địa chỉ hình.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackView {
    /// Đã khai địa chỉ hình.
    pub ready: bool,
    pub on: bool,
    pub state: TrackState,
    pub problem: Option<TrackProblem>,
    pub on_air: TrackOnAir,
    pub lost: TrackLost,
    pub lost_preset: u8,
    /// Không biết camera có đang lên sóng hay không, nên coi như đang lên sóng.
    pub unsure: bool,
}

/// Phần của [`TrackView`] do tác vụ này báo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Status {
    pub state: TrackState,
    pub problem: Option<TrackProblem>,
    pub unsure: bool,
}

impl From<State> for TrackState {
    fn from(state: State) -> Self {
        match state {
            State::Off => Self::Off,
            State::Starting => Self::Starting,
            State::Failed => Self::Failed,
            State::Searching => Self::Searching,
            State::Following => Self::Following,
            State::Lost => Self::Lost,
            State::Returning => Self::Returning,
            State::Hand => Self::Hand,
            State::Still => Self::Still,
        }
    }
}

impl From<PictureFault> for TrackProblem {
    fn from(fault: PictureFault) -> Self {
        match fault {
            PictureFault::Refused(Refusal::BadAddress) => Self::BadAddress,
            PictureFault::Refused(_) => Self::Locked,
            PictureFault::BadUrl => Self::BadUrl,
            PictureFault::Offline => Self::Offline,
            PictureFault::Silent => Self::Silent,
            PictureFault::Login => Self::Login,
            PictureFault::Moved => Self::Moved,
            PictureFault::Missing => Self::Missing,
            PictureFault::NotPicture => Self::NotPicture,
            PictureFault::NoFfmpeg => Self::NoFfmpeg,
            PictureFault::Slow => Self::Slow,
            PictureFault::Stopped => Self::Stopped,
        }
    }
}

impl TrackOnAir {
    fn mode(self) -> OnAir {
        match self {
            Self::Gentle => OnAir::Gentle,
            Self::Still => OnAir::Still,
            Self::Normal => OnAir::Normal,
        }
    }
}

/// Camera có đang lên sóng hay không, theo input của nó trong vMix.
fn air(view: &ConnectionView, camera: &PtzCamera) -> Air {
    let input = match &camera.link {
        CameraLink::Vmix { input } => input.as_ref(),
        CameraLink::Visca { .. } => camera.tally_input.as_ref(),
    };
    let vmix = view
        .vmix
        .as_ref()
        .filter(|_| view.phase == Phase::Connected);
    let found = match (input, vmix) {
        (Some(wanted), Some(vmix)) => vmix.inputs.iter().find(|i| same_input(i, wanted)),
        _ => None,
    };
    match found.map(|input| input.tally) {
        None => Air::Unknown,
        Some(Tally::Program) => Air::On,
        Some(_) => Air::Off,
    }
}

pub(super) enum Tell {
    /// Có người vừa điều khiển tay.
    Hand,
    /// Khai báo vừa đổi.
    Changed(Box<PtzCamera>),
}

/// Một lần bật. Hủy giá trị này là tắt.
pub(super) struct Track {
    /// Phân biệt lần bật này với lần trước, để tin muộn của lần trước bị bỏ.
    pub turn: u64,
    pub tell: mpsc::UnboundedSender<Tell>,
    pub status: Status,
}

impl Track {
    pub fn start(
        inner: Weak<Inner>,
        camera: PtzCamera,
        exit: Exit,
        vision: Vision,
        connection: watch::Receiver<Arc<ConnectionView>>,
        turn: u64,
    ) -> Self {
        let (tell, told) = mpsc::unbounded_channel();
        let runner = Runner::new(inner, camera, exit, vision, connection, turn);
        tokio::spawn(runner.run(told));
        Self {
            turn,
            tell,
            status: Status {
                state: TrackState::Starting,
                ..Status::default()
            },
        }
    }
}

enum Body {
    Jpeg(Vec<u8>),
    /// Điểm ảnh thô, chưa trừ thời gian nằm lại dọc đường.
    Raw(Vec<u8>, Held),
}

#[derive(Default)]
struct Waiting {
    /// Chỉ một chỗ: khung mới thay khung cũ chưa kịp xem.
    shot: Option<(Instant, Body)>,
    /// Bộ nhận diện bắt đầu khung đang làm lúc nào.
    busy: Option<Instant>,
    closed: bool,
}

/// Chỗ trao khung hình giữa tác vụ đọc hình và luồng nhận diện.
#[derive(Default)]
struct Slot {
    waiting: Mutex<Waiting>,
    bell: Condvar,
}

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap()
    }

    fn put(&self, at: Instant, body: Body) {
        self.lock().shot = Some((at, body));
        self.bell.notify_one();
    }

    fn take(&self) -> Option<(Instant, Body)> {
        let mut waiting = self.lock();
        waiting.busy = None;
        loop {
            if waiting.closed {
                return None;
            }
            if let Some(shot) = waiting.shot.take() {
                waiting.busy = Some(Instant::now());
                return Some(shot);
            }
            waiting = self.bell.wait(waiting).unwrap();
        }
    }
}

/// Tin từ tác vụ đọc hình và luồng nhận diện.
enum News {
    Faces(Shot, Vec<Face>),
    /// Khung mới, chưa tới lượt tìm khuôn mặt.
    Glance(Shot),
    /// Khung giống hệt khung trước.
    Same,
    NotPicture,
    Crashed,
    Fault(PictureFault),
    /// Ảnh tới nhưng quá trễ.
    Late,
    Retry,
}

/// Luồng nhận diện. Kết thúc khi `slot` đóng.
fn watch_frames(
    slot: &Slot,
    make: &dyn Fn() -> Box<dyn Detector>,
    news: &mpsc::UnboundedSender<News>,
) {
    let mut detector = None;
    let mut last = None;
    let mut moved: Option<(Instant, Outline)> = None;
    // Khung khác trước gần nhất: lúc nhận, và lúc chụp.
    let mut before: Option<(Instant, Instant)> = None;
    let mut step = STEPS[0];
    let mut searched: Option<Instant> = None;
    while let Some((arrived, body)) = slot.take() {
        // Hỏng thì chỉ hỏng luồng này, và khung kế làm lại từ đầu với bộ mới.
        let seen = catch_unwind(AssertUnwindSafe(|| {
            let (frame, held) = match body {
                Body::Jpeg(bytes) => (Frame::jpeg(&bytes), None),
                Body::Raw(pixels, held) => (Frame::raw(pixels), Some(held)),
            };
            let Some(frame) = frame else {
                return News::NotPicture;
            };
            let mark = Some(frame.mark());
            if std::mem::replace(&mut last, mark) == mark {
                return News::Same;
            }
            if let Some((old, _)) = before {
                let gap = arrived.saturating_duration_since(old);
                step = step.mul_f32(0.8) + gap.clamp(STEPS[0], STEPS[1]).mul_f32(0.2);
            }
            let waited = held.map_or(Duration::ZERO, |held| held.base + step * held.pictures);
            let at = arrived - waited;
            let oldest = before.map_or(at, |(_, at)| at).min(at);
            before = Some((arrived, at));
            let outline = frame.outline();
            let still = match &moved {
                Some((since, past)) if !outline.moved(past) => Some(*since),
                _ => {
                    moved = Some((at, outline));
                    None
                }
            };
            let shot = Shot { at, oldest, still };
            // Nhịp nguồn hình hơi xê dịch, nên cho phép sớm một chút.
            let turn = Duration::from_secs(1) / RATE - Duration::from_millis(25);
            if searched.is_some_and(|last| last.elapsed() < turn) {
                return News::Glance(shot);
            }
            searched = Some(Instant::now());
            let faces = detector.get_or_insert_with(make).detect(&frame);
            News::Faces(shot, faces)
        }));
        let _ = news.send(seen.unwrap_or_else(|_| {
            detector = None;
            News::Crashed
        }));
    }
}

/// Đọc hình không ngừng cho tới khi tác vụ này bị hủy.
async fn read_pictures(
    exit: Exit,
    url: String,
    vision: Vision,
    slot: Arc<Slot>,
    news: mpsc::UnboundedSender<News>,
) {
    let mut failures = 0u32;
    loop {
        let fault = match exit.check_picture(&url) {
            Ok(PictureKind::Http) => ask_pictures(&exit, &url, &slot, &news, &mut failures).await,
            Ok(kind) => {
                failures = 9;
                let held = match kind {
                    PictureKind::Srt => SRT,
                    _ => RTSP,
                };
                match (vision.ffmpeg)() {
                    Some(ffmpeg) => run_ffmpeg(&exit, &ffmpeg, &url, held, &slot, &news).await,
                    None => PictureFault::NoFfmpeg,
                }
            }
            Err(fault) => {
                failures = 9;
                fault
            }
        };
        failures += 1;
        // Một ảnh lạc trên đường thì chưa đáng báo.
        let blip = matches!(fault, PictureFault::Offline | PictureFault::Silent) && failures < 2;
        if blip {
            sleep(SOON).await;
            continue;
        }
        let _ = news.send(News::Fault(fault));
        sleep(RETRY).await;
        let _ = news.send(News::Retry);
    }
}

async fn ask_pictures(
    exit: &Exit,
    url: &str,
    slot: &Slot,
    news: &mpsc::UnboundedSender<News>,
    failures: &mut u32,
) -> PictureFault {
    let pictures = match exit.pictures(url, PICTURE) {
        Ok(pictures) => pictures,
        Err(fault) => return fault,
    };
    loop {
        let asked = Instant::now();
        let bytes = match pictures.next().await {
            Ok(bytes) => bytes,
            Err(fault) => return fault,
        };
        *failures = 0;
        let now = Instant::now();
        let taken = now.min(asked + ASKED);
        match now - taken < FRESH {
            true => slot.put(taken, Body::Jpeg(bytes)),
            false => drop(news.send(News::Late)),
        }
        sleep_until((asked + Duration::from_secs(1) / HTTP_RATE).into()).await;
    }
}

async fn run_ffmpeg(
    exit: &Exit,
    ffmpeg: &std::path::Path,
    url: &str,
    held: Held,
    slot: &Slot,
    news: &mpsc::UnboundedSender<News>,
) -> PictureFault {
    let shape = Shape {
        width: WIDTH,
        height: HEIGHT,
        rate: VIDEO_RATE,
    };
    let mut video = match exit.video(ffmpeg, url, shape).await {
        Ok(video) => video,
        Err(fault) => return fault,
    };
    let mut pace: Option<Pace> = None;
    let mut behind = None;
    loop {
        let still = match timeout(STUCK, video.next()).await {
            Ok(Ok(still)) => still,
            Ok(Err(fault)) => return fault,
            Err(_) => return PictureFault::Silent,
        };
        let now = Instant::now();
        let late = pace
            .get_or_insert_with(|| Pace::new(now))
            .next(still.stamp, now);
        if late < BEHIND {
            behind = None;
            slot.put(now - late, Body::Raw(still.pixels, held));
            continue;
        }
        let _ = news.send(News::Late);
        if now - *behind.get_or_insert(now) > TOO_LONG_BEHIND {
            return PictureFault::Silent;
        }
    }
}

struct Runner {
    inner: Weak<Inner>,
    camera: PtzCamera,
    exit: Exit,
    vision: Vision,
    connection: watch::Receiver<Arc<ConnectionView>>,
    turn: u64,
    tracker: Tracker,
    slot: Arc<Slot>,
    reader: JoinHandle<()>,
    news: mpsc::UnboundedReceiver<News>,
    /// Lý do nguồn hình hoặc bộ nhận diện tự báo.
    problem: Option<TrackProblem>,
    driving: bool,
}

impl Drop for Runner {
    fn drop(&mut self) {
        // Hủy tác vụ đọc hình thì ffmpeg cũng tắt theo.
        self.reader.abort();
        self.slot.lock().closed = true;
        self.slot.bell.notify_one();
    }
}

impl Runner {
    fn new(
        inner: Weak<Inner>,
        camera: PtzCamera,
        exit: Exit,
        vision: Vision,
        connection: watch::Receiver<Arc<ConnectionView>>,
        turn: u64,
    ) -> Self {
        let TrackSetup {
            on_air,
            lost,
            picture,
            ..
        } = &camera.track;
        let single = matches!(camera.link, CameraLink::Vmix { .. });
        let returns = *lost != TrackLost::Stay;
        let tracker = Tracker::new(on_air.mode(), returns, single, Instant::now());
        let (slot, reader, news) = open(&exit, &vision, picture);
        Self {
            inner,
            exit,
            vision,
            connection,
            turn,
            tracker,
            slot,
            reader,
            news,
            problem: None,
            driving: false,
            camera,
        }
    }

    async fn run(mut self, mut told: mpsc::UnboundedReceiver<Tell>) {
        let mut beat = interval(TICK);
        beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                tell = told.recv() => match tell {
                    Some(Tell::Hand) => self.tracker.hand(Instant::now()),
                    Some(Tell::Changed(camera)) => self.change(*camera),
                    None => return,
                },
                Some(news) = self.news.recv() => self.hear(news),
                _ = beat.tick() => {
                    if !self.beat() {
                        return;
                    }
                }
            }
        }
    }

    fn change(&mut self, camera: PtzCamera) {
        if camera.track.picture != self.camera.track.picture {
            self.reader.abort();
            self.slot.lock().closed = true;
            self.slot.bell.notify_one();
            (self.slot, self.reader, self.news) =
                open(&self.exit, &self.vision, &camera.track.picture);
            self.problem = None;
            let now = Instant::now();
            self.tracker.fail(now);
            self.tracker.retry(now);
        }
        self.camera = camera;
        let setup = &self.camera.track;
        let returns = setup.lost != TrackLost::Stay;
        self.tracker.set(setup.on_air.mode(), returns);
    }

    fn hear(&mut self, news: News) {
        let now = Instant::now();
        match news {
            News::Faces(shot, faces) => {
                self.problem = None;
                self.tracker.look(&faces, shot, now);
            }
            // Bộ nhận diện hỏng thì khung chưa xem mặt không làm nó hết hỏng.
            News::Glance(_) if self.problem == Some(TrackProblem::DetectorHung) => {}
            News::Glance(shot) => {
                self.tracker.glance(shot, now);
            }
            News::Same => self.tracker.same(now),
            News::NotPicture => self.fail(TrackProblem::NotPicture),
            News::Crashed => self.fail(TrackProblem::DetectorHung),
            News::Late => self.problem = Some(TrackProblem::Slow),
            News::Fault(PictureFault::Refused(Refusal::Mock)) => {
                if let Some(inner) = self.inner.upgrade() {
                    inner.track_ended(&self.camera.id, self.turn);
                }
            }
            News::Fault(fault) => self.fail(fault.into()),
            News::Retry => self.tracker.retry(now),
        }
    }

    fn fail(&mut self, problem: TrackProblem) {
        self.problem = Some(problem);
        self.tracker.fail(Instant::now());
    }

    /// Một nhịp. `false` khi camera hoặc lần bật này không còn nữa.
    fn beat(&mut self) -> bool {
        let Some(inner) = self.inner.upgrade() else {
            return false;
        };
        let now = Instant::now();
        let hung = self.slot.lock().busy.is_some_and(|at| now >= at + HUNG);
        if hung && self.problem != Some(TrackProblem::DetectorHung) {
            self.fail(TrackProblem::DetectorHung);
        }
        let air = air(&self.connection.borrow(), &self.camera);
        let step = self.tracker.tick(air, now);
        let [pan, tilt] = step.speed;
        let moving = step.speed != [0.0; 2];
        let mut here = true;
        if moving || self.driving {
            here = inner.steer(
                &self.camera.id,
                self.turn,
                [pan, tilt],
                step.seen.unwrap_or(now),
            );
        }
        self.driving = moving;
        if step.go {
            let preset = match self.camera.track.lost {
                TrackLost::Preset => Some(self.camera.track.lost_preset),
                _ => None,
            };
            inner.send_back(&self.camera.id, preset);
        }
        let state = TrackState::from(self.tracker.state());
        let why = self.tracker.why().map(|why| match why {
            Why::Frozen => TrackProblem::Frozen,
            Why::Sparse => TrackProblem::Slow,
            Why::NoPicture => TrackProblem::Silent,
        });
        let status = Status {
            state,
            // Đang mở lại thì vẫn nói lần trước hỏng vì sao.
            problem: match state {
                TrackState::Failed => match why {
                    Some(TrackProblem::Silent) | None => self.problem.or(why),
                    why => why,
                },
                TrackState::Starting => self.problem,
                _ => None,
            },
            unsure: air == Air::Unknown,
        };
        here && inner.show_track(&self.camera.id, self.turn, status)
    }
}

/// Mở nguồn hình và một luồng nhận diện mới.
fn open(
    exit: &Exit,
    vision: &Vision,
    url: &str,
) -> (Arc<Slot>, JoinHandle<()>, mpsc::UnboundedReceiver<News>) {
    let slot = Arc::<Slot>::default();
    let (news, heard) = mpsc::unbounded_channel();
    let (own, make, tell) = (slot.clone(), vision.detector.clone(), news.clone());
    let started = thread::Builder::new()
        .name("bám khuôn mặt".into())
        .spawn(move || watch_frames(&own, &*make, &tell));
    if started.is_err() {
        let _ = news.send(News::Crashed);
    }
    let reader = read_pictures(
        exit.clone(),
        url.to_owned(),
        vision.clone(),
        slot.clone(),
        news,
    );
    (slot, tokio::spawn(reader), heard)
}
