//! MIDI và joystick (F-26): nối thiết bị với bộ phát, mixer, đầu ra, replay và camera.
//!
//! Một tác vụ nhận mọi tín hiệu theo đúng thứ tự, đưa qua `control_input::Engine` rồi làm ngay.
//! Lệnh nào phải chờ vMix trả lời thì chờ ở tác vụ khác, để tín hiệu kế không bị chậm.

use std::{
    collections::BTreeMap,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use control_input::{
    Action, ActionGroup, ControlFileError, ControlSetup, Device, DeviceKind, Effect, Engine,
    Reading, Signal, SignalRef, Sources, Value,
};
use domain::{CueItem, InputRef, ItemBody};
use futures_util::poll;
use serde::Serialize;
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
    time::sleep_until,
};
use ts_rs::TS;

use crate::{
    Outcome, PlanCommand, Player, Problem, Ptz, PtzCommand, PtzMove, ReplayCommand, Source, Strip,
    Switch,
    json_file::JsonFile,
    plan_command::{EditPlan, PlanFault},
};

/// Tên của thiết bị ảo trên màn hình (FR-56).
pub const VIRTUAL_DEVICE: &str = "virtual";
/// Cần ảo phải nhắc lại đều như mọi nơi điều khiển khác, nếu không giao diện treo là camera chạy
/// mãi.
const VIRTUAL_LOST: Duration = Duration::from_millis(400);

/// Cùng một lỗi khi đang giữ cần thì chỉ báo lại sau khi đã yên chừng này.
const QUIET: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DeviceState {
    Ready,
    /// Chương trình khác đang dùng thiết bị này.
    Busy,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct DeviceView {
    pub device: Device,
    pub state: DeviceState,
}

/// Hành động vừa rồi không chạy được. `count` tăng mỗi lần, để giao diện biết là lỗi mới.
#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ControlProblem {
    pub action: Action,
    pub problem: Problem,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct ControlView {
    pub setup: ControlSetup,
    pub devices: Vec<DeviceView>,
    /// Đang chờ người dùng chạm vào thiết bị.
    pub learning: bool,
    /// Tín hiệu vừa học được.
    pub learned: Option<SignalRef>,
    /// Tín hiệu gần nhất, để thấy thiết bị có chạy hay không.
    pub last: Option<Signal>,
    /// Mã các phép gán đang trùng tín hiệu.
    pub conflicts: Vec<String>,
    pub problem: Option<ControlProblem>,
}

enum Message {
    Reading(Reading),
    /// Tín hiệu từ thiết bị ảo.
    Virtual(Signal),
    /// Cửa sổ mất focus: Windows thôi đưa tín hiệu joystick cho app.
    Blur,
    Setup(ControlSetup),
    Learn(bool),
}

#[derive(Default)]
struct Live {
    engine: Engine,
    devices: BTreeMap<(bool, String), DeviceState>,
    learned: Option<SignalRef>,
    last: Option<Signal>,
    problem: Option<ControlProblem>,
    failed: Option<Instant>,
}

/// Kết quả tới sau của một hành động.
type Later = Pin<Box<dyn Future<Output = Result<(), Problem>> + Send>>;

struct Inner {
    live: Mutex<Live>,
    player: Player,
    ptz: Ptz,
    edit: EditPlan,
    file: JsonFile,
    inbox: mpsc::UnboundedSender<Message>,
    sources: Mutex<Sources>,
    /// Số thứ tự tin gửi cho camera.
    sequence: AtomicU64,
    problems: AtomicU32,
    view: watch::Sender<Arc<ControlView>>,
}

#[derive(Clone)]
pub struct Controls(Arc<Inner>);

impl Controls {
    /// Phải gọi bên trong một runtime Tokio. `folder` là nơi giữ `midi.json`. `real` là `false`
    /// thì không bao giờ mở thiết bị thật.
    pub fn spawn(
        player: &Player,
        ptz: &Ptz,
        edit: EditPlan,
        folder: Option<&Path>,
        real: bool,
    ) -> Self {
        let (file, setup) = JsonFile::open::<ControlSetup>(folder, "midi.json");
        let setup = setup.tidy();
        let (inbox, messages) = mpsc::unbounded_channel();
        let tell = inbox.clone();
        let mut sources = Sources::new(real, move |reading| {
            let _ = tell.send(Message::Reading(reading));
        });
        sources.set(setup.midi, setup.joystick);
        let mut live = Live::default();
        live.engine.set_setup(setup);
        let controls = Self(Arc::new(Inner {
            live: Mutex::new(live),
            player: player.clone(),
            ptz: ptz.clone(),
            edit,
            file,
            inbox,
            sources: Mutex::new(sources),
            sequence: AtomicU64::new(1),
            problems: AtomicU32::new(0),
            view: watch::Sender::default(),
        }));
        controls.0.publish();
        tokio::spawn(controls.0.clone().run(messages));
        controls
    }

    pub fn view(&self) -> Arc<ControlView> {
        self.0.view.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<Arc<ControlView>> {
        self.0.view.subscribe()
    }

    /// Có thể chờ vài trăm mili giây khi tắt một loại thiết bị.
    pub fn set_setup(&self, setup: ControlSetup) {
        let setup = setup.tidy();
        self.0.file.save(&setup);
        let (midi, joystick) = (setup.midi, setup.joystick);
        let _ = self.0.inbox.send(Message::Setup(setup));
        self.0.sources.lock().unwrap().set(midi, joystick);
    }

    pub fn learn(&self, on: bool) {
        let _ = self.0.inbox.send(Message::Learn(on));
    }

    pub fn virtual_signal(&self, signal: Signal) {
        let _ = self.0.inbox.send(Message::Virtual(signal));
    }

    pub fn blur(&self) {
        let _ = self.0.inbox.send(Message::Blur);
    }

    pub fn export(&self) -> Vec<u8> {
        self.0.live().engine.setup().export()
    }

    /// Thêm phép gán từ file. Trả về số đã thêm.
    pub fn import(&self, bytes: &[u8]) -> Result<usize, ControlFileError> {
        let mut setup = self.0.live().engine.setup().clone();
        let added = setup.import(bytes)?;
        self.set_setup(setup);
        Ok(added)
    }
}

fn source(device: &Device) -> Source {
    match device.kind {
        DeviceKind::Midi => Source::Midi,
        DeviceKind::Joystick => Source::Joystick,
    }
}

impl Inner {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap()
    }

    async fn run(self: Arc<Self>, mut messages: mpsc::UnboundedReceiver<Message>) {
        // Lần cuối nghe thấy thiết bị ảo.
        let mut touched = Instant::now();
        let unreal = |device: &Device| device.name == VIRTUAL_DEVICE;
        loop {
            let (next, virtual_held) = {
                let live = self.live();
                let kinds = [DeviceKind::Midi, DeviceKind::Joystick];
                let held = kinds.into_iter().any(|kind| {
                    live.engine.holds(&Device {
                        kind,
                        name: VIRTUAL_DEVICE.into(),
                    })
                });
                (live.engine.next_tick(), held)
            };
            let silent = virtual_held.then_some(touched + VIRTUAL_LOST);
            let wake = [next, silent].into_iter().flatten().min();
            let message = tokio::select! {
                biased;
                message = messages.recv() => match message {
                    Some(message) => Some(message),
                    None => return,
                },
                () = until(wake) => None,
            };
            let now = Instant::now();
            let effects = {
                let mut live = self.live();
                match message {
                    None if silent.is_some_and(|at| at <= now) => live.engine.lost(unreal),
                    None => live.engine.tick(now),
                    Some(Message::Virtual(signal)) => {
                        touched = now;
                        live.hear(signal, now)
                    }
                    Some(Message::Reading(reading)) => live.read(reading, now),
                    Some(Message::Blur) => {
                        let stick = |d: &Device| d.kind == DeviceKind::Joystick && !unreal(d);
                        live.engine.lost(stick)
                    }
                    Some(Message::Setup(setup)) => live.engine.set_setup(setup),
                    Some(Message::Learn(on)) => {
                        live.learned = None;
                        live.engine.learn(on, now)
                    }
                }
            };
            for (device, effect) in effects {
                self.perform(&device, effect).await;
            }
            self.publish();
        }
    }

    /// Làm ngay. Lệnh cần chờ trả lời thì đã vào hàng khi hàm này xong, còn chờ ở tác vụ khác.
    async fn perform(self: &Arc<Self>, device: &Device, effect: Effect) {
        let player = self.player.by(source(device));
        match effect {
            Effect::Hold { camera, values } => {
                let [pan, tilt, zoom, focus] = values;
                let order = PtzMove {
                    holder: device.name.clone(),
                    seq: Some(self.sequence.fetch_add(1, Ordering::AcqRel)),
                    pan,
                    tilt,
                    zoom,
                    focus,
                };
                let sent = self.ptz.hold(camera.as_deref(), source(device), order);
                if let Err(problem) = sent {
                    let action = Action {
                        camera,
                        ..Action::new(ActionGroup::Ptz, "pan")
                    };
                    self.fail(action, problem);
                }
            }
            Effect::Level(action, level) => {
                let done = self.level(&player, &action, move |_| level, source(device));
                self.watch(action, done).await;
            }
            Effect::Nudge(action, steps) => {
                let add = move |now: u8| (i32::from(now) + steps).clamp(0, 100) as u8;
                let done = self.level(&player, &action, add, source(device));
                self.watch(action, done).await;
            }
            Effect::Shuttle(step) => {
                let action = Action::new(ActionGroup::Replay, "shuttle");
                let done = async move { player.replay(ReplayCommand::Shuttle(step)).await };
                self.watch(action, done).await;
            }
            Effect::Jog(frames) => {
                let action = Action::new(ActionGroup::Replay, "jog");
                let done = async move { player.replay(ReplayCommand::Jog(frames)).await };
                self.watch(action, done).await;
            }
            Effect::Trigger(action) => {
                let done = self.trigger(player, action.clone(), source(device));
                self.watch(action, done).await;
            }
        }
    }

    /// Chạy tới chỗ phải chờ đầu tiên ngay tại đây, để các lệnh vào hàng đúng thứ tự bấm.
    async fn watch(
        self: &Arc<Self>,
        action: Action,
        done: impl Future<Output = Result<(), Problem>> + Send + 'static,
    ) {
        let mut done = Box::pin(done);
        if let std::task::Poll::Ready(result) = poll!(&mut done) {
            if let Err(problem) = result {
                self.fail(action, problem);
            }
            return;
        }
        let inner = self.clone();
        Handle::current().spawn(async move {
            if let Err(problem) = done.await {
                inner.fail(action, problem);
                inner.publish();
            }
        });
    }

    fn fail(&self, action: Action, problem: Problem) {
        let mut live = self.live();
        // Cần đang giữ thì nhắc lại nhiều lần mỗi giây, đừng báo cùng một lỗi nhiều lần.
        let same = live
            .problem
            .as_ref()
            .is_some_and(|old| old.action == action && old.problem == problem);
        let repeating = action.spec().is_some_and(|spec| {
            use control_input::ActionKind::{Axis, Level, Steps};
            matches!(spec.kind, Axis | Level | Steps)
        });
        let recent = live.failed.replace(Instant::now());
        if same && repeating && recent.is_some_and(|at| at.elapsed() < QUIET) {
            return;
        }
        live.problem = Some(ControlProblem {
            action,
            problem,
            count: self.problems.fetch_add(1, Ordering::AcqRel) + 1,
        });
    }

    /// Đặt một mức. `change` nhận mức hiện tại.
    fn level(
        self: &Arc<Self>,
        player: &Player,
        action: &Action,
        change: impl Fn(u8) -> u8,
        source: Source,
    ) -> Later {
        let refuse = |problem: Problem| -> Later { Box::pin(async move { Err(problem) }) };
        let set = |result: Result<(), Problem>| -> Later { Box::pin(async move { result }) };
        match (action.group, strip(action)) {
            (ActionGroup::Audio, Some(strip)) => match player.level(&strip) {
                Ok(level) => set(player.set_level(&strip, change(level))),
                Err(problem) => refuse(problem),
            },
            (ActionGroup::Replay, _) => {
                let speed = player.replay_speed().unwrap_or(100);
                let command = ReplayCommand::Speed(change(speed).max(5));
                let player = player.clone();
                Box::pin(async move { player.replay(command).await })
            }
            (ActionGroup::Ptz, _) => {
                let Some(speed) = self.ptz.speed(action.camera.as_deref()) else {
                    return refuse(Outcome::NoCamera.into());
                };
                let command = PtzCommand::Speed(change(speed).max(1));
                let (ptz, camera) = (self.ptz.clone(), action.camera.clone());
                Box::pin(async move { ptz.command(camera.as_deref(), source, command).await })
            }
            _ => refuse(Outcome::NoTarget.into()),
        }
    }

    fn trigger(
        self: &Arc<Self>,
        player: Player,
        action: Action,
        source: Source,
    ) -> impl Future<Output = Result<(), Problem>> + Send + use<> {
        let inner = self.clone();
        async move {
            match action.group {
                ActionGroup::Plan => inner.plan(&player, &action).await,
                ActionGroup::Audio => {
                    let strip = strip(&action).ok_or(Outcome::NoTarget)?;
                    let off = player.is_off(&strip);
                    player.set_audible(&strip, off)
                }
                ActionGroup::Vmix => vmix_action(&player, &action).await,
                ActionGroup::Replay => {
                    let recording = player.is_on(Switch::ReplayRecording);
                    player.replay(replay(&action, recording)?).await
                }
                ActionGroup::Ptz => {
                    let number = action.number() as u8;
                    let command = match action.name.as_str() {
                        "home" => PtzCommand::Home,
                        "preset" => PtzCommand::Preset(number),
                        // Tạo input mới trong vMix thì phải hỏi, mà thiết bị thì không hỏi được.
                        "store" => PtzCommand::Store {
                            number,
                            create: false,
                        },
                        // Đảo ở lõi, nên bấm hai lần liền là trở về như cũ.
                        "track" => PtzCommand::Track(None),
                        step => {
                            inner.ptz.step(if step == "camnext" { 1 } else { -1 });
                            return Ok(());
                        }
                    };
                    let camera = action.camera.as_deref();
                    inner.ptz.command(camera, source, command).await
                }
            }
        }
    }

    async fn plan(&self, player: &Player, action: &Action) -> Result<(), Problem> {
        let from = None;
        let command = match action.name.as_str() {
            "toggle" => PlanCommand::Toggle { from },
            "play" => PlanCommand::Play { from },
            "pause" => PlanCommand::Pause,
            "stop" => PlanCommand::Stop,
            "next" => PlanCommand::Next,
            "prev" => PlanCommand::Prev,
            "cue" => PlanCommand::Cue(action.number() as usize),
            "go" => PlanCommand::Go { held: None, from },
            "waittoggle" => PlanCommand::WaitToggle,
            _ => return player.rewind_videos().await.map(|_| ()),
        };
        let done = player.plan_command(command, &self.edit);
        done.map_err(|fault| {
            let outcome = match fault {
                PlanFault::Play(crate::PlayError::NotConnected) => Outcome::NotSent,
                PlanFault::Play(crate::PlayError::NoCue) | PlanFault::NoCue => Outcome::NoCue,
                PlanFault::NotPlaying => Outcome::NotPlaying,
            };
            outcome.into()
        })
    }

    fn publish(&self) {
        let live = self.live();
        let setup = live.engine.setup().clone();
        let next = ControlView {
            devices: live
                .devices
                .iter()
                .map(|((joystick, name), state)| DeviceView {
                    device: Device {
                        kind: match joystick {
                            true => DeviceKind::Joystick,
                            false => DeviceKind::Midi,
                        },
                        name: name.clone(),
                    },
                    state: *state,
                })
                .collect(),
            learning: live.engine.learning(),
            learned: live.learned.clone(),
            last: live.last.clone(),
            conflicts: setup.conflicts(),
            problem: live.problem.clone(),
            setup,
        };
        self.view.send_if_modified(|current| {
            let changed = **current != next;
            if changed {
                *current = Arc::new(next);
            }
            changed
        });
    }
}

impl Live {
    fn hear(&mut self, signal: Signal, now: Instant) -> Vec<(Device, Effect)> {
        let (learned, effects) = self.engine.feed(&signal, now);
        if let Some(learned) = learned {
            self.learned = Some(learned.signal);
        }
        // Cần rung nhẹ quanh giữa thì không có gì để xem.
        let noise = matches!(signal.value, Value::Axis(v) if v.abs() < 0.05);
        if !noise || self.last.as_ref().is_some_and(|l| l.from == signal.from) {
            self.last = Some(signal);
        }
        effects
    }

    fn read(&mut self, reading: Reading, now: Instant) -> Vec<(Device, Effect)> {
        let key = |device: &Device| {
            let joystick = device.kind == DeviceKind::Joystick;
            (joystick, device.name.clone())
        };
        match reading {
            Reading::Signal(signal) => self.hear(signal, now),
            Reading::Found(device) => {
                self.devices.insert(key(&device), DeviceState::Ready);
                Vec::new()
            }
            Reading::Busy(device) => {
                self.devices.insert(key(&device), DeviceState::Busy);
                Vec::new()
            }
            Reading::Lost(device) => {
                self.devices.remove(&key(&device));
                self.engine.lost(|other| *other == device)
            }
        }
    }
}

fn strip(action: &Action) -> Option<Strip> {
    match action.name.as_str() {
        "master" | "mastermute" => Some(Strip::Bus { bus: 'M' }),
        "bus" | "busmute" => action.bus.map(|bus| Strip::Bus { bus }),
        "input" | "inputmute" => {
            let key = action.input.as_ref()?.key.clone();
            Some(Strip::Input { key })
        }
        _ => None,
    }
}

/// Lệnh vMix thuần như phím tắt, không kèm fade và bus của kế hoạch.
fn plain(function: impl Into<String>, input: Option<InputRef>) -> CueItem {
    let mut item = CueItem::new("", ItemBody::vmix(function, input));
    item.id.clear();
    if let ItemBody::Vmix {
        no_fade, no_bus, ..
    } = &mut item.body
    {
        (*no_fade, *no_bus) = (true, true);
    }
    item
}

async fn vmix_action(player: &Player, action: &Action) -> Result<(), Problem> {
    let input = action.input.clone();
    let number = action.number();
    let toggle = |switch: Switch| (switch, !player.is_on(switch));
    let (switch, on) = match action.name.as_str() {
        "ftb" => toggle(Switch::FadeToBlack),
        "rec" => toggle(Switch::Recording),
        "stream" => toggle(Switch::Streaming { stream: None }),
        "external" => toggle(Switch::External),
        "multicorder" => toggle(Switch::MultiCorder),
        "overlay" => return player.toggle_overlay(number as u8).await,
        name => {
            let item = match name {
                // Đưa thẳng một input lên hình bằng kiểu chuyển cảnh đã chọn.
                "totrans" => plain(action.effect.as_deref().unwrap_or("Cut"), input),
                "preview" => plain("PreviewInput", input),
                "cut" => plain("Cut", None),
                "cutdirect" => plain("CutDirect", input),
                "fade" => plain("Fade", None),
                "transition" => plain(format!("Transition{number}"), None),
                "stinger" => plain(format!("Stinger{number}"), None),
                "quickplay" => plain("QuickPlay", input),
                "overlayoff" => plain(format!("OverlayInput{number}Out"), None),
                _ => plain("OverlayInputAllOff", None),
            };
            return player.run_command(item).await;
        }
    };
    player.set_switch(switch, on).await
}

fn replay(action: &Action, recording: bool) -> Result<ReplayCommand, Problem> {
    use ReplayCommand as C;
    let number = action.number() as u8;
    Ok(match action.name.as_str() {
        "camera" => C::Cam(number),
        "speedset" => C::Speed(number),
        "speedup" => C::SpeedStep(5),
        "speeddown" => C::SpeedStep(-5),
        "markin" => C::MarkIn,
        "markout" => C::MarkOut,
        "markinout" => C::MarkInOut(number),
        "markcancel" => C::MarkCancel,
        "chana" => C::Cha,
        "chanb" => C::Chb,
        "chanab" => C::Chab,
        "swap" => C::Swap,
        "golive" => C::Live,
        "now" => C::Now,
        "play" => C::Play,
        "pause" => C::Pause,
        "forward" => C::Forward,
        "backward" => C::Backward,
        "ff" => C::Ff(number),
        "rew" => C::Rew(number),
        "framefwd" => C::Jog(1),
        "frameback" => C::Jog(-1),
        "next" => C::Next,
        "prev" => C::Prev,
        "playsel" => C::PlaySel,
        "playselout" => C::PlaySelOut,
        "playlastout" => C::PlayLastOut,
        "updspeed" => C::UpdSpeed,
        "quad" => C::Quad(None),
        "rec" => C::Rec(!recording),
        "stop" => C::Stop,
        _ => return Err(Outcome::NoTarget.into()),
    })
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}
