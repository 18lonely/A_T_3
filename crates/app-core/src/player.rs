use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use domain::{CueItem, ExtraOverlay, InputRef, ItemBody, Plan, Sound, category_id};
use playback::{
    Alarm, Effect, Engine, Event, Fire, InputLengths, Ms, Repeat, Schedule, State, World,
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Notify, watch},
    time::{Instant, sleep_until, timeout},
};
use ts_rs::TS;
use vmix::HttpClient;

use crate::{
    Connection, ConnectionView, Phase,
    commands::{Commands, Gate, Outcome, Report, Sending, late, same_input},
    faders::Faders,
    journal::{Entry, Journal, OnAir, Source, local_now},
    lengths::ItemLengths,
    mixer::{Balance, MixerView},
    outputs::Expected,
    replay::ReplayMemory,
    scan::{Scan, ScanView},
};

/// Chu kỳ xem đồng hồ khi có hẹn giờ.
const ALARM_CHECK: Duration = Duration::from_millis(200);

/// Vì sao chưa phát được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlayError {
    /// Chưa mở kế hoạch hoặc kế hoạch chưa có cue.
    NoCue,
    /// Chưa nối vMix và cũng không ở Mock Mode.
    NotConnected,
}

/// Vì sao hẹn giờ vừa rồi không phát được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AlarmNote {
    /// Tới giờ khi chương trình đang phát.
    AlreadyPlaying,
    /// Máy ngủ hoặc bị treo lúc tới giờ.
    Missed,
    NoCue,
    NotConnected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScheduleView {
    pub repeat: Repeat,
    pub at: u32,
    #[ts(type = "number")]
    pub remaining_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Problem {
    pub outcome: Outcome,
    pub detail: String,
}

/// Lệnh overlay app tự gửi được báo lỗi chung chỗ với lệnh của cue, dưới mã này.
const OVERLAY_ID: &str = "overlay-";

fn overlay_item(channel: u8, input: Option<InputRef>) -> CueItem {
    let action = if input.is_some() { "In" } else { "Out" };
    let function = format!("OverlayInput{channel}{action}");
    CueItem {
        id: format!("{OVERLAY_ID}{channel}"),
        ..CueItem::new("", ItemBody::vmix(function, input))
    }
}

/// Lỗi của lần tự đặt video về đầu nằm dưới mã này.
const REWIND_ID: &str = "rewind";

fn rewind_item(id: &str) -> CueItem {
    CueItem {
        id: id.into(),
        ..CueItem::new("", ItemBody::vmix("Restart", None))
    }
}

/// Toàn bộ những gì giao diện cần để vẽ thanh phát.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaybackView {
    pub state: State,
    /// Mã cue đang chạy.
    pub cue: Option<String>,
    /// Mã lệnh vừa chạy.
    pub item: Option<String>,
    /// Lệnh thứ mấy trên tổng số.
    pub done: usize,
    pub commands: usize,
    /// Cue đang chạy thiếu input nên không gửi lệnh nào (BR-20).
    pub silent: bool,
    /// Thời gian còn lại của cue ở lúc gửi bản này. Giao diện tự đếm tiếp.
    #[ts(type = "number | null")]
    pub remaining_ms: Option<Ms>,
    /// Hết cue cuối thì phát lại từ cue 1.
    pub repeat: bool,
    pub sending: Sending,
    pub schedule: Option<ScheduleView>,
    pub alarm_note: Option<AlarmNote>,
    /// Các lệnh vừa chạy không thành công, theo mã lệnh (BR-22). Overlay app tự bật tắt
    /// có mã `overlay-1` đến `overlay-8`, lần tự đặt video về đầu có mã `rewind`.
    pub problems: BTreeMap<String, Problem>,
    /// Đang quét thời lượng một Video List.
    pub scan: Option<ScanView>,
}

/// Phát chương trình. Chạy hoàn toàn ở lõi: giao diện treo hay tải lại thì show vẫn đi tiếp.
///
/// Mọi nơi điều khiển dùng chung một bộ phát, mỗi nơi giữ một bản có tên nguồn riêng để nhật ký
/// biết ai đã bấm (FR-80), xem [`Player::by`].
#[derive(Clone)]
pub struct Player(pub(crate) Arc<Shared>, pub(crate) Source);

pub(crate) struct Shared {
    live: Mutex<Live>,
    connection: watch::Receiver<Arc<ConnectionView>>,
    pub(crate) gate: Gate,
    pub(crate) commands: Commands,
    pub(crate) faders: Faders,
    pub(crate) mixer: watch::Sender<MixerView>,
    balance: Mutex<Balance>,
    /// Giữ trong lúc đọc mức rồi đặt mức mới, để hai nấc xoay tới cùng lúc đều được tính.
    pub(crate) steps: Mutex<()>,
    /// Báo để đọc lại trạng thái vMix sau một lệnh mà vMix không đẩy sự kiện.
    pub(crate) moved: Arc<Notify>,
    pub(crate) lengths: Arc<ItemLengths>,
    pub(crate) reader: HttpClient,
    journal: Journal,
    started: Instant,
    /// Đánh thức tác vụ nền khi giờ giấc vừa đổi.
    wake: Notify,
    pub(crate) changed: watch::Sender<()>,
}

#[derive(Default)]
pub(crate) struct Live {
    pub(crate) engine: Engine,
    plan: Option<Arc<Plan>>,
    alarm: Option<Alarm>,
    alarm_note: Option<AlarmNote>,
    problems: BTreeMap<String, Problem>,
    pub(crate) scan: Option<Scan>,
    pub(crate) expected: Expected,
    pub(crate) replay: ReplayMemory,
    /// Những gì đang lên sóng, để ghi nhật ký phát.
    on_air: OnAir,
    /// App đang thoát, không ghi thêm gì vào nhật ký phát.
    closed: bool,
}

impl Live {
    pub(crate) fn plan(&self) -> Option<Arc<Plan>> {
        self.plan.clone()
    }
}

impl Player {
    /// Phải gọi bên trong một runtime Tokio. `logs` là thư mục nhật ký, `None` là không ghi.
    pub fn spawn(connection: &Connection, timeout: Duration, logs: Option<PathBuf>) -> Self {
        let moved = connection.reread();
        let lengths = connection.lengths();
        let connection = connection.view();
        let gate = Gate::new(connection.clone());
        let shared = Arc::new_cyclic(|weak: &Weak<Shared>| {
            let target = weak.clone();
            let report = move |item: &CueItem, source: Source, report: Report| {
                if let Some(shared) = target.upgrade() {
                    shared.report(item, source, &report);
                }
            };
            let target = weak.clone();
            let settled = move |item: &CueItem, source: Source, report: Report| {
                if let Some(shared) = target.upgrade() {
                    shared.record(item, source, &report);
                    let failed = report.outcome != Outcome::Done;
                    shared.show_mixer(failed.then(|| problem(&report)));
                }
            };
            let faders = Faders::new(gate.clone(), timeout, settled);
            Shared {
                live: Mutex::default(),
                connection,
                commands: Commands::spawn(
                    gate.clone(),
                    timeout,
                    moved.clone(),
                    faders.clone(),
                    report,
                ),
                moved,
                faders,
                mixer: watch::Sender::default(),
                balance: Mutex::default(),
                steps: Mutex::default(),
                gate,
                lengths,
                reader: HttpClient::new(timeout),
                journal: Journal::open(logs),
                started: Instant::now(),
                wake: Notify::new(),
                changed: watch::Sender::default(),
            }
        });
        tokio::spawn(shared.clone().run());
        Self(shared, Source::App)
    }

    /// Cùng bộ phát này, nhưng mọi việc ghi là do `source` ra lệnh.
    pub fn by(&self, source: Source) -> Self {
        Self(self.0.clone(), source)
    }

    /// Kế hoạch đang mở, đúng bản bộ phát đang dùng.
    pub fn plan(&self) -> Option<Arc<Plan>> {
        self.0.live().plan()
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.0.changed.subscribe()
    }

    pub fn view(&self) -> PlaybackView {
        self.0.view()
    }

    pub fn playing(&self) -> bool {
        self.0.live().engine.playing()
    }

    /// Bản kế hoạch mới nhất. Gọi sau mỗi thay đổi, sửa cue phía sau có hiệu lực ngay (BR-07).
    pub fn set_plan(&self, plan: Option<Arc<Plan>>) {
        // Việc đã tới giờ thì làm theo bản cũ, rồi mới tính lại theo bản mới.
        self.act(Event::Tick);
        self.0.live().plan = plan;
        self.act(Event::Replanned);
        // Đóng kế hoạch thì `act` không báo gì.
        self.0.changed.send_replace(());
    }

    /// Mở kế hoạch khác thì hẹn giờ và lỗi của kế hoạch cũ không còn ý nghĩa.
    pub fn forget(&self) {
        let mut live = self.0.live();
        live.alarm = None;
        live.alarm_note = None;
        live.problems.clear();
        drop(live);
        self.0.changed.send_replace(());
    }

    /// Phát tiếp nếu đang tạm dừng, nhảy tới `from` nếu đang phát, còn lại thì bắt đầu.
    pub fn play(&self, from: Option<String>) -> Result<(), PlayError> {
        self.0.ready()?;
        self.act(Event::Play { from });
        Ok(())
    }

    /// `held` là cue đang phát mà người bấm nhìn thấy (TC-12).
    pub fn go(&self, held: Option<String>, from: Option<String>) -> Result<(), PlayError> {
        self.0.ready()?;
        self.act(Event::Go { held, from });
        Ok(())
    }

    pub fn pause(&self) {
        self.act(Event::Pause);
    }

    pub fn stop(&self) {
        self.act(Event::Stop);
    }

    pub fn set_repeat(&self, on: bool) {
        self.act(Event::Repeat(on));
    }

    /// Bật tắt một kênh bằng tay theo những gì vMix đang hiện. Không làm đổi việc tự chuyển.
    pub async fn toggle_overlay(&self, channel: u8) -> Result<(), Problem> {
        let on_air = self.0.connection.borrow().vmix.as_ref().is_some_and(|v| {
            let mut inputs = v.inputs.iter();
            inputs.any(|input| input.overlays.contains(&channel))
        });
        let input = match on_air {
            true => None,
            false => {
                let plan = self.0.live().plan.clone();
                let assigned = plan.as_ref().and_then(|p| p.overlays.get(channel));
                Some(assigned.map(|o| o.input.clone()).ok_or(Problem {
                    outcome: Outcome::NoInput,
                    detail: String::new(),
                })?)
            }
        };
        self.ask(overlay_item(channel, input)).await
    }

    /// Một dòng overlay thêm theo mã, và input của nó có đang hiện ở kênh đó hay không.
    pub fn extra_overlay(&self, id: &str) -> Option<(ExtraOverlay, bool)> {
        let plan = self.0.live().plan.clone()?;
        let mut extras = plan.overlays.extras.iter();
        let extra = extras.find(|o| o.id == id && !id.is_empty())?.clone();
        let view = self.0.connection.borrow();
        let on = view.vmix.as_ref().is_some_and(|v| {
            let mut inputs = v.inputs.iter();
            inputs.any(|i| i.overlays.contains(&extra.channel) && same_input(i, &extra.input))
        });
        Some((extra, on))
    }

    /// Bật đúng input này ở một kênh, thay cái đang hiện. `None` là tắt kênh.
    pub async fn show_overlay(&self, channel: u8, input: Option<InputRef>) -> Result<(), Problem> {
        self.ask(overlay_item(channel, input)).await
    }

    /// Chuyển tab danh mục trong vMix (FR-36). vMix không cho đọc lại tab đang mở.
    pub async fn select_category(&self, name: &str) -> Result<(), Problem> {
        let mut body = ItemBody::vmix("SelectCategory", None);
        if let ItemBody::Vmix { params, .. } = &mut body {
            let id = category_id(name).unwrap_or_else(|| "All".into());
            params.insert("Value".into(), id);
        }
        self.ask(CueItem::new("", body)).await
    }

    /// Chạy ngay một lệnh người dùng vừa bấm, không đụng tới cue đang chạy (F-08).
    pub async fn run_command(&self, item: CueItem) -> Result<(), Problem> {
        match &item.body {
            // Không bao giờ chạy (BR-21).
            ItemBody::Text | ItemBody::LineBreak => return Ok(()),
            ItemBody::Vmix { input: Some(i), .. } if self.0.gate.lacks(i) => {
                return Err(Problem {
                    outcome: Outcome::MissingInput,
                    detail: String::new(),
                });
            }
            _ => {}
        }
        let plan = self.0.live().plan.clone();
        let sound = plan.map(|plan| plan.sound_for(&item)).unwrap_or_default();
        if let ItemBody::Vmix { input, .. } = &item.body {
            self.release_list(input.as_ref());
        }
        finished(self.0.commands.ask(item, sound, self.1).await)
    }

    /// Đặt mọi video về đầu ngay (FR-33). Trả về số video.
    pub async fn rewind_videos(&self) -> Result<usize, Problem> {
        let clips = self.0.gate.clips();
        let count = clips.len();
        if count > 0 {
            let commands = &self.0.commands;
            let report = commands.ask_rewind(rewind_item(""), clips, self.1).await;
            finished(report)?;
        }
        if self.0.live().problems.remove(REWIND_ID).is_some() {
            self.0.changed.send_replace(());
        }
        Ok(count)
    }

    /// Chờ các lệnh đã xếp hàng gửi xong, để thoát app không làm sót lệnh tắt overlay.
    pub async fn finish(&self, at_most: Duration) {
        let _ = timeout(at_most, self.0.commands.finish()).await;
    }

    /// Gọi ngay trước khi thoát: kết thúc nhật ký phát và ghi hết xuống đĩa.
    pub fn close(&self) {
        let mut live = self.0.live();
        live.closed = true;
        for entry in live.on_air.leave() {
            self.0.journal.write(entry);
        }
        drop(live);
        self.0.journal.flush(Duration::from_secs(1));
    }

    async fn ask(&self, mut item: CueItem) -> Result<(), Problem> {
        if let ItemBody::Vmix { input, .. } = &item.body {
            // Bật một Video List lên overlay thì nó phải ở đúng mục người dùng đã chọn.
            self.release_list(input.as_ref());
        }
        // Kết quả trả về cho người bấm, nên không gắn vào lệnh nào trong kế hoạch.
        item.id.clear();
        finished(self.0.commands.ask(item, Sound::default(), self.1).await)
    }

    /// `None` là hủy hẹn giờ.
    pub fn set_schedule(&self, schedule: Option<Schedule>) {
        let mut live = self.0.live();
        live.alarm = schedule.map(|s| Alarm::new(s, local_ms().div_euclid(1000)));
        live.alarm_note = None;
        drop(live);
        self.0.changed.send_replace(());
        self.0.wake.notify_one();
    }

    fn act(&self, event: Event) {
        self.0.act(event, self.1);
        self.0.wake.notify_one();
    }
}

/// Mili giây theo đồng hồ treo tường, đã cộng múi giờ.
fn local_ms() -> i64 {
    let now = local_now();
    (now.unix_timestamp() + i64::from(now.offset().whole_seconds())) * 1000
        + i64::from(now.millisecond())
}

impl Shared {
    pub(crate) fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap()
    }

    pub(crate) fn balance(&self) -> MutexGuard<'_, Balance> {
        self.balance.lock().unwrap()
    }

    fn now(&self) -> Ms {
        self.started.elapsed().as_millis() as Ms
    }

    fn ready(&self) -> Result<(), PlayError> {
        if self.live().plan.as_ref().is_none_or(|p| p.cues.is_empty()) {
            return Err(PlayError::NoCue);
        }
        // Mất kết nối giữa chừng vẫn phát tiếp được, đồng hồ không phụ thuộc vMix.
        match self.connection.borrow().phase {
            Phase::Idle | Phase::Connecting => Err(PlayError::NotConnected),
            Phase::Connected | Phase::Retrying | Phase::Mock => Ok(()),
        }
    }

    fn inputs(&self) -> Option<InputLengths> {
        let view = self.connection.borrow();
        let mut lengths = InputLengths::default();
        for input in &view.vmix.as_ref()?.inputs {
            lengths.add(&input.key, input.number, input.duration_ms);
            for (index, item) in input.items.iter().enumerate() {
                if let Some(ms) = item.duration_ms {
                    lengths.add_item(&input.key, input.number, index + 1, ms);
                }
            }
        }
        Some(lengths)
    }

    fn act(&self, event: Event, source: Source) {
        let source = Some(source);
        let inputs = self.inputs();
        let mut guard = self.live();
        let live = &mut *guard;
        let Some(plan) = live.plan.clone() else {
            return;
        };
        let world = World {
            plan: &plan,
            inputs: inputs.as_ref(),
        };
        let was_playing = live.engine.playing();
        // Dùng một mốc giờ cho cả lần này, để thời gian còn lại chỉ khác khi có việc xảy ra.
        let now = self.now();
        let before = live.engine.status(now, &world);
        let was = before.state;
        let entry = match event {
            Event::Play { .. } if was == State::Paused => Some(Entry::Resume { source }),
            Event::Pause if matches!(was, State::Running | State::Looping) => {
                Some(Entry::Pause { source })
            }
            Event::Go { .. } => Some(Entry::Go { source }),
            Event::Stop if was_playing => Some(Entry::Stop { source }),
            _ => None,
        };
        let effects = live.engine.step(event, now, &world);
        // GO bấm đúp hoặc GO tới muộn không đổi gì thì không ghi.
        if let Some(entry) = entry
            && live.engine.status(now, &world) != before
        {
            self.journal.write(entry);
        }
        let mut starting = !was_playing;
        for effect in effects {
            match effect {
                Effect::Entered(cue) => {
                    if std::mem::take(&mut starting) {
                        // Đang quét dở: trả Video List về mục cũ trước lệnh đầu tiên của cue.
                        if let Some(scan) = live.scan.take() {
                            scan.restore(&self.commands);
                        }
                        // Lượt phát mới, lỗi của lượt trước đã cũ.
                        live.problems.clear();
                        let clips = match plan.info.rewind {
                            true => self.gate.clips(),
                            false => Vec::new(),
                        };
                        if !clips.is_empty() {
                            self.commands.push_rewind(rewind_item(REWIND_ID), clips);
                        }
                    }
                    let number = plan.cues.iter().position(|c| c.id == cue.id);
                    self.journal.write(Entry::Cue {
                        number: number.map_or(0, |i| i + 1),
                        name: cue.name.clone(),
                    });
                }
                Effect::Run(item) => {
                    let sound = plan.sound_for(&item);
                    self.commands.push(item, sound);
                }
                Effect::Overlay { channel, input } => {
                    let item = overlay_item(channel, input);
                    self.commands.push_state(item, Source::Show);
                }
                Effect::Skipped(item) => {
                    let report = late();
                    self.record(&item, Source::Show, &report);
                    live.problems.insert(item.id, problem(&report));
                }
                Effect::CancelPending => self.commands.cancel(),
                Effect::Ended => self.journal.write(Entry::End),
            }
        }
        drop(guard);
        self.changed.send_replace(());
    }

    fn report(&self, item: &CueItem, source: Source, report: &Report) {
        self.record(item, source, report);
        if item.id.is_empty() {
            return;
        }
        let mut live = self.live();
        let changed = if report.outcome.is_problem() {
            let channel = item.id.strip_prefix(OVERLAY_ID);
            if let Some(channel) = channel.and_then(|c| c.parse().ok()) {
                live.engine.overlay_unsure(channel);
            }
            let problem = problem(report);
            live.problems.insert(item.id.clone(), problem.clone()) != Some(problem)
        } else {
            live.problems.remove(&item.id).is_some()
        };
        drop(live);
        if changed {
            self.changed.send_replace(());
        }
    }

    pub(crate) fn record(&self, item: &CueItem, source: Source, report: &Report) {
        let title = match &item.body {
            ItemBody::Vmix {
                input: Some(input), ..
            } if item.label.is_empty() => &input.title,
            _ => &item.label,
        };
        let function = match &item.body {
            // Lăn jog là hàng chục lệnh mỗi giây mà không đổi gì ngoài chỗ đang xem.
            ItemBody::Vmix { function, .. } if function == "ReplayJumpFrames" => return,
            ItemBody::Vmix { function, .. } => function,
            _ => "http",
        };
        self.journal.write(Entry::Command {
            source: Some(source),
            function: function.to_owned(),
            item: title.clone(),
            request: report.request.clone(),
            outcome: report.outcome,
            detail: report.detail.clone(),
            took_ms: report.took.as_millis() as u64,
        });
    }

    /// Ghi lại input nào vừa lên hoặc vừa rời sóng (FR-81).
    fn follow_air(&self) {
        let view = self.connection.borrow().clone();
        let mut live = self.live();
        if live.closed {
            return;
        }
        for entry in live.on_air.follow(&view) {
            self.journal.write(entry);
        }
    }

    fn view(&self) -> PlaybackView {
        let inputs = self.inputs();
        let live = self.live();
        let empty = Plan::new("");
        let world = World {
            plan: live.plan.as_deref().unwrap_or(&empty),
            inputs: inputs.as_ref(),
        };
        let status = live.engine.status(self.now(), &world);
        PlaybackView {
            state: status.state,
            cue: status.cue,
            item: status.item,
            done: status.done,
            commands: status.commands,
            silent: status.silent,
            remaining_ms: status.remaining,
            repeat: status.repeat,
            sending: self.gate.state(),
            schedule: live.alarm.map(|alarm| ScheduleView {
                repeat: alarm.schedule.repeat,
                at: alarm.schedule.at,
                remaining_ms: (alarm.next * 1000 - local_ms()).max(0).unsigned_abs(),
            }),
            alarm_note: live.alarm_note,
            problems: live.problems.clone(),
            scan: live.scan.as_ref().map(Scan::view),
        }
    }

    async fn run(self: Arc<Self>) {
        let mut connection = self.connection.clone();
        let mut sending = self.gate.state();
        let mut machine = None;
        // Tác vụ kết nối có dừng thì đồng hồ của show vẫn phải chạy tiếp.
        let mut watching = true;
        self.follow_air();
        loop {
            let (wake, check) = {
                let live = self.live();
                let wake = live.plan.as_ref().and_then(|plan| {
                    let world = World { plan, inputs: None };
                    let at = live.engine.next_wake(&world)?;
                    Some(self.started + Duration::from_millis(at))
                });
                let check = live.alarm.map(|_| Instant::now() + ALARM_CHECK);
                (wake, check)
            };
            let next = [wake, check].into_iter().flatten().min();
            tokio::select! {
                () = self.wake.notified() => {}
                () = until(next) => {
                    self.check_alarm();
                    if wake.is_some_and(|at| at <= Instant::now()) {
                        self.act(Event::Tick, Source::Show);
                    }
                }
                changed = connection.changed(), if watching => {
                    watching = changed.is_ok();
                    self.follow_air();
                    self.follow_mixer(&mut machine);
                    let now = self.gate.state();
                    if std::mem::replace(&mut sending, now) != now {
                        if now == Sending::On {
                            self.check_overlays();
                        }
                        self.changed.send_replace(());
                    }
                }
            }
        }
    }

    /// Dải nào vừa được bật lại ở nơi khác thì app thôi coi là tắt. `machine` là vMix của lần
    /// trước.
    fn follow_mixer(&self, machine: &mut Option<(String, u16)>) {
        let view = self.connection.borrow().clone();
        let Some(vmix) = view
            .vmix
            .as_ref()
            .filter(|_| view.phase == Phase::Connected)
        else {
            return;
        };
        let now = Some((view.host.clone(), view.port));
        let moved = std::mem::replace(machine, now.clone()) != now;
        if moved {
            self.faders.forget();
        }
        if self.faders.follow(vmix) || moved {
            self.show_mixer(None);
        }
    }

    /// Vừa nối lại: overlay nào vMix không còn hiện thì cue kế sẽ bật lại.
    fn check_overlays(&self) {
        let vmix = self.connection.borrow().vmix.clone();
        let Some(vmix) = vmix else { return };
        self.live().engine.check_overlays(|channel, input| {
            let mut inputs = vmix.inputs.iter();
            inputs.any(|i| same_input(i, input) && i.overlays.contains(&channel))
        });
    }

    fn check_alarm(&self) {
        let mut live = self.live();
        let Some(alarm) = live.alarm else { return };
        let (fire, next) = alarm.tick(local_ms().div_euclid(1000));
        live.alarm = next;
        let playing = live.engine.playing();
        drop(live);
        let Some(fire) = fire else { return };
        let note = match (fire, self.ready()) {
            (Fire::Missed, _) => Some(AlarmNote::Missed),
            _ if playing => Some(AlarmNote::AlreadyPlaying),
            (_, Err(PlayError::NoCue)) => Some(AlarmNote::NoCue),
            (_, Err(PlayError::NotConnected)) => Some(AlarmNote::NotConnected),
            (Fire::Start, Ok(())) => None,
        };
        self.live().alarm_note = note;
        self.journal.write(Entry::Alarm { note });
        match note {
            None => self.act(Event::Play { from: None }, Source::Show),
            Some(_) => {
                self.changed.send_replace(());
            }
        }
    }
}

pub(crate) fn input_missing() -> Problem {
    Outcome::MissingInput.into()
}

pub(crate) fn finished(report: Report) -> Result<(), Problem> {
    match report.outcome {
        Outcome::Done => Ok(()),
        _ => Err(problem(&report)),
    }
}

pub(crate) fn problem(report: &Report) -> Problem {
    Problem {
        outcome: report.outcome,
        detail: report.detail.clone(),
    }
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}
