//! Camera PTZ (F-23): khai báo, chọn camera, và cửa vào cho mọi nguồn điều khiển.
//!
//! Mỗi camera có một tác vụ riêng ([`worker`]), nên camera chậm hay mất mạng không ảnh hưởng tới
//! camera khác. Lệnh qua vMix đi qua `Gate`, lệnh VISCA đi qua `outbound::Exit`.

mod link;
mod setup;
mod track;
mod worker;

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use domain::{CueItem, InputRef, ItemBody};
use outbound::{Exit, Refusal};
use ptz::{Command, Order, PRESETS};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{sleep, timeout},
};
use ts_rs::TS;
use vmix::{Call, CommandClient, Tally};

pub use setup::{
    CameraLight, CameraLink, CameraPreset, PtzCamera, PtzSetup, TrackEdit, TrackLost, TrackOnAir,
    TrackSetup, ViscaWire,
};
pub use track::{TrackProblem, TrackState, TrackView, Vision};

use crate::{
    Connection, ConnectionView, Outcome, Phase, Player, Problem, Source,
    commands::{Report, blocked},
    json_file::JsonFile,
};
use link::{Job, Link};
use track::{Status, Tell, Track};
use worker::{Act, Message, Worker, vmix_call};

/// Nơi đang giữ camera: nguồn, và mã của máy hoặc tay cầm.
pub(crate) type Holder = (Source, String);

/// vMix tạo input ảo xong thì phải đọc lại danh sách mới biết khóa của nó.
const NEW_INPUT: Duration = Duration::from_secs(4);
/// Một lần nhích dài chừng này. Ngắn hơn `LEASE`, nên app có chậm thì lõi vẫn tự dừng camera.
const NUDGE: Duration = Duration::from_millis(250);
/// Kéo thanh tốc độ thì chờ yên rồi mới ghi xuống đĩa.
const SAVE_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CameraState {
    #[default]
    Checking,
    Ready,
    /// Camera không trả lời.
    Silent,
    /// Không nối được, hoặc vMix đang mất kết nối.
    Offline,
    /// Chưa khai báo đủ địa chỉ hoặc input.
    Incomplete,
    /// vMix không còn input của camera này.
    MissingInput,
    /// Địa chỉ không phải địa chỉ IP.
    BadAddress,
    /// Chốt không cho gửi tới thiết bị này.
    Locked,
    Mock,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct PresetView {
    pub number: u8,
    pub name: String,
    /// `false` khi biết chắc chưa lưu. VISCA không cho hỏi, nên luôn là `true`.
    pub saved: bool,
}

/// Những gì mọi màn hình cần để điều khiển một camera. Không có địa chỉ mạng, vì phần này cũng
/// gửi cho máy tính bảng.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CameraView {
    pub id: String,
    pub name: String,
    /// Điều khiển qua vMix.
    pub vmix: bool,
    pub state: CameraState,
    /// Chi tiết kỹ thuật, có thể rỗng.
    pub detail: String,
    pub speed: u8,
    pub moving: bool,
    pub light: CameraLight,
    /// Đèn đang sáng trên camera.
    pub lit: Tally,
    pub presets: Vec<PresetView>,
    pub track: TrackView,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct PtzView {
    pub cameras: Vec<CameraView>,
    /// Camera mà MIDI và joystick đang điều khiển.
    pub active: Option<String>,
}

/// Tay đang giữ gì. Gửi đi gửi lại đều đặn, im lặng quá 400 ms thì camera tự dừng (BR-36).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct PtzMove {
    /// Mã riêng của máy hoặc cửa sổ đang gửi.
    pub holder: String,
    /// Tăng dần theo từng `holder`, để tin tới muộn bị bỏ.
    #[ts(type = "number | null")]
    pub seq: Option<u64>,
    /// −1 đến 1: phải, lên, zoom vào, nét xa là số dương. 0 là không giữ.
    pub pan: f32,
    pub tilt: f32,
    pub zoom: f32,
    pub focus: f32,
}

/// Lệnh bấm một lần. Tên trùng với `/api/ptz/cmd`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "cmd", content = "value", rename_all = "lowercase")]
#[ts(export)]
pub enum PtzCommand {
    Stop,
    Home,
    FocusAuto,
    /// 1–8.
    Preset(u8),
    /// `create` là đồng ý cho vMix tạo thêm một input ảo.
    Store {
        number: u8,
        create: bool,
    },
    Speed(u8),
    Light(CameraLight),
    /// Cho MIDI và joystick điều khiển camera này.
    Select,
    /// Bật hoặc tắt tự bám khuôn mặt. Không có giá trị là đảo trạng thái.
    Track(Option<bool>),
    TrackEdit(TrackEdit),
}

struct Desk {
    camera: PtzCamera,
    inbox: mpsc::UnboundedSender<Message>,
    state: CameraState,
    detail: String,
    moving: bool,
    lit: Tally,
    /// Đang tự bám. `None` là tắt.
    track: Option<Track>,
}

impl Desk {
    /// Có người điều khiển tay: tự bám phải nghỉ (BR-37).
    fn by_hand(&self, source: Source) {
        if let Some(track) = self.track.as_ref().filter(|_| source != Source::Track) {
            let _ = track.tell.send(Tell::Hand);
        }
    }

    fn turn(&self) -> Option<u64> {
        self.track.as_ref().map(|track| track.turn)
    }

    fn change(&mut self, camera: PtzCamera) {
        let _ = self.inbox.send(Message::Changed(Box::new(camera.clone())));
        if camera.track.picture.is_empty() {
            self.stop_tracking();
        }
        if let Some(track) = &self.track {
            let _ = track.tell.send(Tell::Changed(Box::new(camera.clone())));
        }
        self.camera = camera;
    }

    fn track_view(&self) -> TrackView {
        let setup = &self.camera.track;
        let status = self.track.as_ref().map(|t| t.status).unwrap_or_default();
        TrackView {
            ready: !setup.picture.is_empty(),
            on: self.track.is_some(),
            state: status.state,
            problem: status.problem,
            on_air: setup.on_air,
            lost: setup.lost,
            lost_preset: setup.lost_preset,
            unsure: status.unsure,
        }
    }

    /// Tắt tự bám và buông những gì nó đang giữ.
    fn stop_tracking(&mut self) {
        if self.track.take().is_some() {
            let _ = self.inbox.send(Message::Release(Source::Track));
        }
    }
}

#[derive(Default)]
struct Live {
    desks: Vec<Desk>,
    active: Option<String>,
}

pub(crate) struct Inner {
    live: Mutex<Live>,
    player: Player,
    connection: watch::Receiver<Arc<ConnectionView>>,
    exit: Exit,
    client: CommandClient,
    file: JsonFile,
    /// Số lần đổi tốc độ, để chỉ lần cuối được ghi.
    edits: AtomicU32,
    /// Đánh số từng lần nhích, để mỗi lần bấm là một tay riêng.
    nudges: AtomicU64,
    /// Đánh số từng lần bật tự bám.
    turns: AtomicU64,
    vision: Vision,
    view: watch::Sender<Arc<PtzView>>,
}

#[derive(Clone)]
pub struct Ptz(Arc<Inner>);

impl From<Refusal> for Outcome {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Mock => Self::Mock,
            Refusal::Locked => Self::DeviceLocked,
            Refusal::BadAddress => Self::BadAddress,
        }
    }
}

/// Lối ra mạng cho thiết bị, đóng lại khi đang ở Mock Mode (BR-25).
pub(crate) fn exit(connection: watch::Receiver<Arc<ConnectionView>>) -> Exit {
    Exit::new(move || connection.borrow().phase == Phase::Mock)
}

impl Ptz {
    /// Phải gọi bên trong một runtime Tokio. `folder` là nơi giữ `ptz.json`, `None` là không ghi.
    pub fn spawn(
        player: &Player,
        connection: &Connection,
        folder: Option<&Path>,
        limit: Duration,
    ) -> Self {
        Self::spawn_with(player, connection, folder, limit, Vision::default())
    }

    /// Như [`Ptz::spawn`], kèm bộ nhận diện khuôn mặt và ffmpeg cho tự bám.
    pub fn spawn_with(
        player: &Player,
        connection: &Connection,
        folder: Option<&Path>,
        limit: Duration,
        vision: Vision,
    ) -> Self {
        let (file, setup) = JsonFile::open::<PtzSetup>(folder, "ptz.json");
        let connection = connection.view();
        let ptz = Self(Arc::new(Inner {
            live: Mutex::default(),
            player: player.clone(),
            exit: exit(connection.clone()),
            connection,
            client: CommandClient::new(limit),
            file,
            edits: AtomicU32::new(0),
            nudges: AtomicU64::default(),
            turns: AtomicU64::default(),
            vision,
            view: watch::Sender::default(),
        }));
        let mut live = ptz.0.live();
        for camera in setup.tidy().cameras {
            let desk = ptz.0.open(camera);
            live.desks.push(desk);
        }
        drop(live);
        ptz.0.publish();
        ptz
    }

    pub fn view(&self) -> Arc<PtzView> {
        self.0.view.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<Arc<PtzView>> {
        self.0.view.subscribe()
    }

    /// Khai báo đầy đủ, chỉ cho màn hình cài đặt trên máy tính.
    pub fn setup(&self) -> PtzSetup {
        self.0.live().setup()
    }

    /// Thay toàn bộ khai báo. Camera nào đổi đường truyền thì dừng hẳn rồi nối lại từ đầu.
    pub fn set_setup(&self, setup: PtzSetup) {
        let setup = setup.tidy();
        let mut live = self.0.live();
        let mut old = std::mem::take(&mut live.desks);
        for camera in setup.cameras {
            let same = old
                .iter()
                .position(|d| d.camera.id == camera.id && d.camera.link == camera.link);
            live.desks.push(match same.map(|at| old.remove(at)) {
                Some(mut desk) => {
                    desk.change(camera);
                    desk
                }
                None => self.0.open(camera),
            });
        }
        for mut desk in old {
            desk.stop_tracking();
            // Tác vụ cũ tự kết thúc khi camera đã đứng yên. Giữ hộp thư tới lúc đó, không quá lâu.
            tokio::spawn(async move {
                let (done, wait) = oneshot::channel();
                let _ = desk.inbox.send(Message::Leave(true, done));
                let _ = timeout(Duration::from_secs(5), wait).await;
            });
        }
        let setup = live.setup();
        drop(live);
        self.0.file.save(&setup);
        self.0.publish();
    }

    /// Nhận những gì tay đang giữ. `None` là camera đang chọn.
    pub fn hold(
        &self,
        camera: Option<&str>,
        source: Source,
        order: PtzMove,
    ) -> Result<(), Problem> {
        let PtzMove {
            holder,
            seq,
            pan,
            tilt,
            zoom,
            focus,
        } = order;
        let order = Order {
            holder: (source, holder),
            sequence: seq,
            values: [pan, tilt, zoom, focus],
            auto: None,
        };
        let live = self.0.live();
        let desk = live.desk(camera)?;
        if order.values != [0.0; 4]
            && let Some(why) = desk.state.closed()
        {
            return Err(why.into());
        }
        if order.values != [0.0; 4] {
            desk.by_hand(source);
        }
        let _ = desk.inbox.send(Message::Order(order));
        Ok(())
    }

    /// Bật hoặc tắt tự bám khuôn mặt. `None` là đảo, nên hai lần bấm liền nhau luôn trở về như cũ
    /// dù giao diện chưa kịp vẽ lại.
    pub fn track(&self, camera: Option<&str>, on: Option<bool>) -> Result<(), Problem> {
        let mut live = self.0.live();
        let id = live.desk(camera)?.camera.id.clone();
        let desk = live.find(&id).ok_or(Outcome::NoCamera)?;
        let on = on.unwrap_or(desk.track.is_none());
        if !on {
            desk.stop_tracking();
        } else if desk.track.is_none() {
            if let Some(why) = desk.state.closed() {
                return Err(why.into());
            }
            if desk.camera.track.picture.is_empty() {
                return Err(Outcome::NoPicture.into());
            }
            let _ = desk.inbox.send(Message::Track);
            desk.track = Some(Track::start(
                Arc::downgrade(&self.0),
                desk.camera.clone(),
                self.0.exit.clone(),
                self.0.vision.clone(),
                self.0.connection.clone(),
                self.0.turns.fetch_add(1, Ordering::Relaxed),
            ));
        }
        drop(live);
        self.0.publish();
        Ok(())
    }

    /// Tắt tự bám ở mọi camera.
    fn stop_tracking(&self) {
        for desk in &mut self.0.live().desks {
            desk.stop_tracking();
        }
        self.0.publish();
    }

    /// Nhích camera một nấc rồi tự dừng, cho nơi chỉ báo được lúc bấm như Companion. Không ai phải
    /// nhắc lại, và cũng không có cách nào làm camera quay mãi (BR-36).
    pub fn nudge(
        &self,
        camera: Option<&str>,
        source: Source,
        [pan, tilt, zoom, focus]: [f32; 4],
    ) -> Result<(), Problem> {
        let id = self.0.live().desk(camera)?.camera.id.clone();
        // Mỗi lần bấm là một tay mới: bấm lại ngay sau khi Dừng vẫn chạy, và lần thả của lần bấm
        // trước không cắt ngang lần sau.
        let holder = format!("nudge {}", self.0.nudges.fetch_add(1, Ordering::Relaxed));
        let order = PtzMove {
            holder: holder.clone(),
            pan,
            tilt,
            zoom,
            focus,
            ..PtzMove::default()
        };
        self.hold(Some(&id), source, order)?;
        let ptz = self.clone();
        tokio::spawn(async move {
            sleep(NUDGE).await;
            let still = PtzMove {
                holder,
                ..PtzMove::default()
            };
            let _ = ptz.hold(Some(&id), source, still);
        });
        Ok(())
    }

    /// Nguồn này vừa mất: cửa sổ mất focus, tay cầm bị rút.
    pub fn release(&self, source: Source) {
        for desk in &self.0.live().desks {
            let _ = desk.inbox.send(Message::Release(source));
        }
    }

    pub async fn command(
        &self,
        camera: Option<&str>,
        source: Source,
        command: PtzCommand,
    ) -> Result<(), Problem> {
        let (camera, inbox, state) = {
            let live = self.0.live();
            let desk = live.desk(camera)?;
            (desk.camera.clone(), desk.inbox.clone(), desk.state)
        };
        let id = camera.id.clone();
        let simple = |command: Command| match &camera.link {
            CameraLink::Vmix { input } => Job::Vmix(vmix_call(
                command,
                input.as_ref().unwrap_or(&InputRef::default()),
            )),
            CameraLink::Visca { .. } => Job::Visca(command),
        };
        let (function, label, job) = match command {
            PtzCommand::Stop => {
                let _ = inbox.send(Message::Stop(source));
                // Bấm Dừng là muốn camera đứng hẳn, nên tự bám tắt chứ không chỉ nghỉ bốn giây.
                return self.track(Some(&id), Some(false));
            }
            PtzCommand::Track(on) => return self.track(Some(&id), on),
            PtzCommand::TrackEdit(edit) => {
                self.0.edit(&id, |c| c.track.edit(edit));
                self.0.save_later();
                return Ok(());
            }
            PtzCommand::Select => {
                self.0.live().active = Some(id);
                self.0.publish();
                return Ok(());
            }
            PtzCommand::Speed(speed) => {
                self.0.edit(&id, |c| c.speed = speed.clamp(1, 100));
                self.0.save_later();
                return Ok(());
            }
            PtzCommand::Light(light) => {
                self.0.edit(&id, |c| c.light = light);
                self.0.save_later();
                return Ok(());
            }
            PtzCommand::Home => ("PTZHome", String::new(), simple(Command::Home)),
            PtzCommand::FocusAuto => ("PTZFocusAuto", String::new(), simple(Command::FocusAuto)),
            PtzCommand::Preset(number) => {
                let number = slot(number)?;
                let job = match &camera.link {
                    CameraLink::Visca { first_preset, .. } => {
                        Job::Visca(Command::Recall(first_preset + number - 1))
                    }
                    CameraLink::Vmix { .. } => {
                        let input = self.0.virtual_input(&camera, number);
                        let input = input.ok_or(Outcome::NotSaved)?;
                        Job::Vmix(
                            Call::new("PTZMoveToVirtualInputPosition").with("Input", input.key),
                        )
                    }
                };
                ("PTZPreset", preset_label(&camera, number), job)
            }
            PtzCommand::Store { number, create } => {
                let number = slot(number)?;
                let label = preset_label(&camera, number);
                let job = match &camera.link {
                    CameraLink::Visca { first_preset, .. } => {
                        Job::Visca(Command::Store(first_preset + number - 1))
                    }
                    CameraLink::Vmix { input } => match self.0.virtual_input(&camera, number) {
                        Some(input) => {
                            Job::Vmix(Call::new("PTZUpdateVirtualInput").with("Input", input.key))
                        }
                        None if !create => return Err(Outcome::WillCreateInput.into()),
                        None => {
                            let key = input.clone().unwrap_or_default().key;
                            let call = Call::new("PTZCreateVirtualInput").with("Input", key);
                            let store = self.create(&id, number, label, call, source, inbox);
                            return store.await;
                        }
                    },
                };
                ("PTZStore", label, job)
            }
        };
        if let Some(why) = state.closed() {
            return Err(why.into());
        }
        if command != PtzCommand::FocusAuto {
            self.0.live().desk(Some(&id))?.by_hand(source);
        }
        act(&inbox, function, label, job, source).await
    }

    /// Lưu vị trí thành một input ảo mới của vMix, rồi nhớ khóa của input đó cho preset này.
    async fn create(
        &self,
        id: &str,
        number: u8,
        label: String,
        call: Call,
        source: Source,
        inbox: mpsc::UnboundedSender<Message>,
    ) -> Result<(), Problem> {
        let keys = |view: &ConnectionView| -> HashSet<String> {
            let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
            inputs.map(|i| i.key.clone()).collect()
        };
        let mut connection = self.0.connection.clone();
        let before = keys(&connection.borrow());
        act(&inbox, "PTZStore", label, Job::Vmix(call), source).await?;
        // vMix không trả về khóa của input vừa tạo, nên phải tìm input nào mới có.
        self.0.player.0.moved.notify_one();
        let fresh = connection.wait_for(|view| !keys(view).is_subset(&before));
        let found = match timeout(NEW_INPUT, fresh).await {
            Ok(Ok(view)) => view.vmix.as_ref().and_then(|vmix| {
                let mut inputs = vmix.inputs.iter().rev();
                inputs.find(|i| !before.contains(&i.key)).map(|i| InputRef {
                    key: i.key.clone(),
                    number: i.number,
                    title: i.title.clone(),
                    kind: i.kind.clone(),
                })
            }),
            _ => None,
        };
        // Đã tạo mà không tìm thấy thì không tạo lại, kẻo thành hai input (BR-38).
        let input = found.ok_or(Outcome::Unknown)?;
        self.0.edit(id, |camera| {
            camera.set_preset(number, |preset| preset.input = Some(input));
        });
        self.0.save_later();
        Ok(())
    }

    /// Đổi camera đang chọn, quay vòng.
    pub fn step(&self, by: isize) {
        let mut live = self.0.live();
        let count = live.desks.len() as isize;
        if count > 0 {
            let now = live.active_index().unwrap_or(0) as isize;
            let next = (now + by).rem_euclid(count) as usize;
            live.active = Some(live.desks[next].camera.id.clone());
        }
        drop(live);
        self.0.publish();
    }

    pub fn speed(&self, camera: Option<&str>) -> Option<u8> {
        self.0.live().desk(camera).ok().map(|d| d.camera.speed)
    }

    /// Dừng các camera đang chạy, trước khi đổi máy vMix. Đèn giữ nguyên.
    pub async fn halt(&self, at_most: Duration) {
        for desk in self.0.live().desks.iter().filter(|desk| desk.moving) {
            desk.by_hand(Source::App);
            let _ = desk.inbox.send(Message::Stop(Source::App));
        }
        let mut view = self.changes();
        let still = view.wait_for(|view| view.cameras.iter().all(|c| !c.moving));
        let _ = timeout(at_most, still).await;
    }

    /// Dừng mọi camera và tắt mọi đèn, trước khi vào Mock Mode hoặc thoát app.
    pub async fn leave(&self, at_most: Duration) {
        self.stop_tracking();
        let waits: Vec<_> = {
            let live = self.0.live();
            let desks = live.desks.iter();
            desks
                .map(|desk| {
                    let (done, wait) = oneshot::channel();
                    let _ = desk.inbox.send(Message::Leave(false, done));
                    wait
                })
                .collect()
        };
        let _ = timeout(at_most, async {
            for wait in waits {
                let _ = wait.await;
            }
        })
        .await;
    }
}

fn slot(number: u8) -> Result<u8, Problem> {
    match (1..=PRESETS).contains(&number) {
        true => Ok(number),
        false => Err(Outcome::NotSaved.into()),
    }
}

fn preset_label(camera: &PtzCamera, number: u8) -> String {
    let name = camera.preset(number).map(|p| p.name.clone());
    match name.filter(|name| !name.is_empty()) {
        Some(name) => format!("Preset {number} · {name}"),
        None => format!("Preset {number}"),
    }
}

async fn act(
    inbox: &mpsc::UnboundedSender<Message>,
    function: &'static str,
    label: String,
    job: Job,
    source: Source,
) -> Result<(), Problem> {
    let (reply, answer) = oneshot::channel();
    let _ = inbox.send(Message::Act(Act {
        function,
        label,
        job,
        source,
        queued: Instant::now(),
        reply,
    }));
    answer.await.unwrap_or(Err(Outcome::Late.into()))
}

impl CameraState {
    /// Chắc chắn không gửi được, nên nói ngay thay vì để người dùng giữ nút vô ích.
    fn closed(self) -> Option<Outcome> {
        match self {
            Self::Mock => Some(Outcome::Mock),
            Self::Locked => Some(Outcome::DeviceLocked),
            Self::BadAddress => Some(Outcome::BadAddress),
            Self::Incomplete => Some(Outcome::NoTarget),
            Self::MissingInput => Some(Outcome::MissingInput),
            _ => None,
        }
    }
}

impl Live {
    fn setup(&self) -> PtzSetup {
        let cameras = self.desks.iter().map(|d| d.camera.clone());
        PtzSetup {
            cameras: cameras.collect(),
        }
    }

    fn active_index(&self) -> Option<usize> {
        let chosen = |id: &String| self.desks.iter().position(|d| d.camera.id == *id);
        let first = (!self.desks.is_empty()).then_some(0);
        self.active.as_ref().and_then(chosen).or(first)
    }

    fn find(&mut self, id: &str) -> Option<&mut Desk> {
        self.desks.iter_mut().find(|desk| desk.camera.id == id)
    }

    fn desk(&self, id: Option<&str>) -> Result<&Desk, Problem> {
        let found = match id {
            Some(id) => self.desks.iter().find(|d| d.camera.id == id),
            None => self.active_index().map(|at| &self.desks[at]),
        };
        found.ok_or(Outcome::NoCamera.into())
    }
}

impl Inner {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap()
    }

    fn open(self: &Arc<Self>, camera: PtzCamera) -> Desk {
        let gate = self.player.0.gate.clone();
        let link = Link::new(&camera.link, &self.exit, &gate, &self.client);
        let closed: worker::Closed = match &camera.link {
            CameraLink::Vmix { .. } => Box::new(move || {
                let reason = gate.open().err()?;
                // Mất kết nối thì lệnh dừng vẫn phải chờ để gửi, nên không coi là đóng.
                let shut = matches!(reason, crate::Sending::Mock | crate::Sending::Locked);
                shut.then(|| blocked(reason))
            }),
            CameraLink::Visca { host, port, .. } => {
                let (exit, host, port) = (self.exit.clone(), host.clone(), *port);
                Box::new(move || exit.check(&host, port).err().map(Outcome::from))
            }
        };
        let (inbox, messages) = mpsc::unbounded_channel();
        let connection = self.connection.clone();
        let worker = Worker::new(
            Arc::downgrade(self),
            camera.clone(),
            link,
            connection,
            closed,
        );
        tokio::spawn(worker.run(messages));
        Desk {
            camera,
            inbox,
            state: CameraState::Checking,
            detail: String::new(),
            moving: false,
            lit: Tally::Off,
            track: None,
        }
    }

    /// Tự bám lái camera, theo khung hình nhận lúc `seen`. `false` nếu lần bật này đã bị tắt.
    fn steer(&self, id: &str, turn: u64, [pan, tilt]: [f32; 2], seen: Instant) -> bool {
        let mut live = self.live();
        // Kiểm khi còn giữ khóa, để không lệnh nào đi sau lúc tắt.
        let desk = live.find(id).filter(|desk| desk.turn() == Some(turn));
        let Some(desk) = desk else { return false };
        let _ = desk.inbox.send(Message::Order(Order {
            holder: (Source::Track, String::new()),
            sequence: None,
            values: [pan, tilt, 0.0, 0.0],
            auto: Some(seen),
        }));
        true
    }

    /// Mất khuôn mặt quá lâu: đưa camera về Home, hoặc về preset này.
    fn send_back(self: &Arc<Self>, id: &str, preset: Option<u8>) {
        let (ptz, id) = (Ptz(self.clone()), id.to_owned());
        let command = preset.map_or(PtzCommand::Home, PtzCommand::Preset);
        tokio::spawn(async move {
            // Hỏng thì nhật ký đã ghi, tự bám vẫn tìm tiếp ở chỗ đang đứng.
            let _ = ptz.command(Some(&id), Source::Track, command).await;
        });
    }

    fn show_track(&self, id: &str, turn: u64, status: Status) -> bool {
        let mut live = self.live();
        let desk = live.find(id).filter(|desk| desk.turn() == Some(turn));
        let Some(track) = desk.and_then(|desk| desk.track.as_mut()) else {
            return false;
        };
        if std::mem::replace(&mut track.status, status) != status {
            drop(live);
            self.publish();
        }
        true
    }

    /// Tự bám tự tắt, vì app vừa vào Mock Mode.
    fn track_ended(&self, id: &str, turn: u64) {
        let mut live = self.live();
        if let Some(desk) = live.find(id).filter(|desk| desk.turn() == Some(turn)) {
            desk.stop_tracking();
        }
        drop(live);
        self.publish();
    }

    fn edit(&self, id: &str, change: impl FnOnce(&mut PtzCamera)) {
        let mut live = self.live();
        if let Some(desk) = live.find(id) {
            let mut camera = desk.camera.clone();
            change(&mut camera);
            desk.change(camera);
        }
        drop(live);
        self.publish();
    }

    fn save_later(self: &Arc<Self>) {
        let mine = self.edits.fetch_add(1, Ordering::AcqRel) + 1;
        let inner = self.clone();
        tokio::spawn(async move {
            sleep(SAVE_AFTER).await;
            if inner.edits.load(Ordering::Acquire) == mine {
                let setup = inner.live().setup();
                inner.file.save(&setup);
            }
        });
    }

    /// Input ảo của preset này, nếu vMix vẫn còn.
    fn virtual_input(&self, camera: &PtzCamera, number: u8) -> Option<InputRef> {
        let input = camera.preset(number)?.input.clone()?;
        (!self.player.0.gate.lacks(&input)).then_some(input)
    }

    /// Tác vụ của camera báo trạng thái mới.
    fn show(&self, id: &str, state: CameraState, detail: &str, moving: bool, lit: Tally) {
        let mut live = self.live();
        if let Some(desk) = live.desks.iter_mut().find(|d| d.camera.id == id) {
            desk.state = state;
            desk.detail = detail.to_owned();
            (desk.moving, desk.lit) = (moving, lit);
        }
        drop(live);
        self.publish();
    }

    fn publish(&self) {
        let live = self.live();
        let cameras = live.desks.iter().map(|desk| {
            let camera = &desk.camera;
            let vmix = matches!(camera.link, CameraLink::Vmix { .. });
            let presets = (1..=PRESETS).map(|number| PresetView {
                number,
                name: camera
                    .preset(number)
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                saved: !vmix || self.virtual_input(camera, number).is_some(),
            });
            CameraView {
                id: camera.id.clone(),
                name: camera.name.clone(),
                vmix,
                state: desk.state,
                detail: desk.detail.clone(),
                speed: camera.speed,
                moving: desk.moving,
                light: camera.light,
                lit: desk.lit,
                presets: presets.collect(),
                track: desk.track_view(),
            }
        });
        let next = PtzView {
            cameras: cameras.collect(),
            active: live
                .active_index()
                .map(|at| live.desks[at].camera.id.clone()),
        };
        // Gửi khi còn giữ khóa, để hai thay đổi liên tiếp không tới sai thứ tự.
        self.view.send_if_modified(|current| {
            let changed = **current != next;
            if changed {
                *current = Arc::new(next);
            }
            changed
        });
    }

    fn record(&self, source: Source, function: &str, label: String, report: &Report) {
        let item = CueItem::new(label, ItemBody::vmix(function, None));
        self.player.0.record(&item, source, report);
    }
}

/// Các vMix input có thể khai báo thành camera.
pub fn camera_inputs(view: &ConnectionView) -> BTreeMap<String, String> {
    let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
    let cameras = inputs.filter(|i| i.group == vmix::InputGroup::Camera);
    cameras.map(|i| (i.key.clone(), i.title.clone())).collect()
}
