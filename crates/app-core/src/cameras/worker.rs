//! Tác vụ của một camera. Mỗi vòng so những gì tay đang giữ với những gì camera đang làm, rồi gửi
//! phần khác nhau. Lệnh dừng luôn đi trước, và được gửi lại tới khi camera nhận (BR-36).

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use domain::InputRef;
use ptz::{Command, Lamp, Motion, Order, Speeds};
use tokio::sync::{mpsc, oneshot, watch};
use tracking::HAND_PAUSE;
use vmix::{Call, Tally};

use super::{
    CameraState, Holder, Inner,
    link::{Answer, Failure, Job, Link, until},
    setup::{CameraLight, CameraLink, PtzCamera, ViscaWire},
};
use crate::{ConnectionView, Outcome, Phase, Problem, Source, commands::Report, follow::Follow};

/// Đổi tốc độ dồn dập thì gửi thưa ra. Dừng thì không bao giờ chờ.
const MOVE_EVERY: Duration = Duration::from_millis(50);
/// Lệnh dừng chưa được nhận thì gửi lại sau chừng này, về sau thưa hơn.
const STOP_AGAIN: Duration = Duration::from_millis(100);
const STOP_LATER: Duration = Duration::from_millis(500);
/// Số lần gửi lệnh dừng tới camera chưa từng trả lời lần nào.
const BLIND_STOPS: u32 = 3;
/// VISCA trần không đánh số gói, nên một trả lời có thể là của lệnh khác. Lệnh dừng chỉ coi là tới
/// nơi khi mọi lệnh đã gửi đều có trả lời, hoặc khi đã được nhận chừng này lần.
const SURE_STOPS: u32 = 2;
/// Camera từng trả lời mà nay im: gửi dừng tới khi nhận, nhưng không quá mức này.
const STOP_LIMIT: Duration = Duration::from_secs(60);
/// Hỏi thăm camera khi rảnh, để biết còn kết nối hay không.
const PROBE: Duration = Duration::from_secs(3);
/// Sau khi rời đi thì im chừng này: đủ để app thoát hẳn, hoặc để Mock Mode kịp khóa đường gửi.
const QUIET: Duration = Duration::from_secs(2);
/// Đèn tally qua IP tự tắt sau 15 giây nếu không được nhắc lại.
const LAMP_AGAIN: Duration = Duration::from_secs(5);
/// Bật tắt đèn không tới nơi thì chờ rồi thử lại.
const LAMP_RETRY: Duration = Duration::from_secs(1);
/// Lệnh bấm một lần chờ lệnh dừng tới nơi, nhưng không quá mức này.
const SETTLE: Duration = Duration::from_millis(300);
/// Tự bám nhích camera liên tục. Nghỉ chừng này thì mới coi là xong một lần, để nhật ký không đầy.
const PAUSE: Duration = Duration::from_secs(3);
/// Lệnh bấm một lần phải chờ quá lâu thì bỏ, không chạy bù.
const STALE: Duration = Duration::from_secs(3);

pub(super) enum Message {
    Order(Order<Holder>),
    Stop(Source),
    /// Người dùng vừa bật tự bám: muốn nó chạy ngay, không đợi hết lần nghỉ trước.
    Track,
    /// Nơi này không còn điều khiển nữa, ví dụ cửa sổ vừa mất focus.
    Release(Source),
    Act(Act),
    /// Khai báo vừa đổi mà đường truyền vẫn như cũ.
    Changed(Box<PtzCamera>),
    /// Dừng mọi thứ, tắt đèn, rồi báo lại. `true` là tác vụ kết thúc luôn.
    Leave(bool, oneshot::Sender<()>),
}

pub(super) struct Act {
    /// Tên trong nhật ký, ví dụ `PTZHome`.
    pub function: &'static str,
    pub label: String,
    pub job: Job,
    pub source: Source,
    pub queued: Instant,
    pub reply: oneshot::Sender<Result<(), Problem>>,
}

/// Trạng thái của một nhóm trục: pan/tilt, zoom, hoặc focus.
#[derive(Clone, Copy)]
struct Group {
    sent: Sent,
    at: Option<Instant>,
    /// Đang nợ một lệnh dừng.
    owed: Option<Owed>,
    /// Lệnh gần nhất đang chờ trả lời, và nó có phải lệnh dừng hay không.
    flying: Option<(u64, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Sent {
    Still,
    Moving(Command),
    /// Có thể đang chạy, có thể không.
    Unsure,
}

#[derive(Clone, Copy)]
struct Owed {
    since: Instant,
    next: Instant,
    tries: u32,
    /// Số lần có trả lời, nhưng chưa chắc là của chính lệnh dừng này.
    maybe: u32,
}

impl Owed {
    fn new(now: Instant) -> Self {
        Self {
            since: now,
            next: now,
            tries: 0,
            maybe: 0,
        }
    }
}

enum What {
    Move(usize),
    Stop(usize),
    Act(Box<Act>, String),
    Lamp(Lamp),
    Probe,
    /// Bước phụ, kết quả không quan trọng.
    Extra,
}

/// Một lần giữ rồi thả, ghi thành một dòng nhật ký.
struct Stroke {
    source: Source,
    started: Instant,
    first: String,
    last: String,
    outcome: Outcome,
    /// Đứng yên từ lúc nào.
    rest: Option<Instant>,
}

/// Vì sao lúc này không được gửi gì. `None` là được.
pub(super) type Closed = Box<dyn Fn() -> Option<Outcome> + Send + Sync>;

pub(super) struct Worker {
    pub inner: Weak<Inner>,
    pub camera: PtzCamera,
    pub link: Link,
    pub connection: watch::Receiver<Arc<ConnectionView>>,
    pub closed: Closed,
    motion: Motion<Holder>,
    groups: [Group; 3],
    acts: VecDeque<Act>,
    acting: bool,
    waiting: HashMap<u64, What>,
    tag: u64,
    follow: Follow,
    /// Đèn đỏ, đèn xanh đang bật ở camera, và lúc phải nhắc lại.
    lamps: [Option<bool>; 2],
    lamp_at: Option<Instant>,
    lamp_wait: Option<Instant>,
    /// Đang rời đi nên tắt hết đèn.
    dark: bool,
    /// Vừa rời đi: tới lúc này thì không nhận lệnh quay hay lệnh mới nào. App đang thoát mà máy
    /// tính bảng vẫn giữ nút thì camera sẽ quay tiếp, và không còn ai dừng nó.
    quiet: Option<Instant>,
    /// Lần cuối có người điều khiển tay. Tự bám phải nghỉ sau đó (BR-37).
    hand: Option<Instant>,
    /// Tự bám đang bật. Tắt rồi thì lệnh nó gửi trước đó cũng không được chạy nữa.
    tracking: bool,
    stroke: Option<Stroke>,
    probe_at: Instant,
    missed: u32,
    /// Camera này đã từng trả lời.
    talks: bool,
    state: CameraState,
    detail: String,
    leaving: Option<(bool, oneshot::Sender<()>)>,
}

impl Worker {
    pub fn new(
        inner: Weak<Inner>,
        camera: PtzCamera,
        link: Link,
        connection: watch::Receiver<Arc<ConnectionView>>,
        closed: Closed,
    ) -> Self {
        let group = Group {
            sent: Sent::Still,
            at: None,
            owed: None,
            flying: None,
        };
        Self {
            inner,
            camera,
            link,
            connection,
            closed,
            motion: Motion::default(),
            groups: [group; 3],
            acts: VecDeque::new(),
            acting: false,
            waiting: HashMap::new(),
            tag: 0,
            follow: Follow::default(),
            lamps: [None; 2],
            lamp_at: None,
            lamp_wait: None,
            dark: false,
            quiet: None,
            hand: None,
            tracking: false,
            stroke: None,
            probe_at: Instant::now(),
            missed: 0,
            talks: false,
            state: CameraState::Checking,
            detail: String::new(),
            leaving: None,
        }
    }

    pub async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Message>) {
        loop {
            let next = self.step().await;
            if self.leave_if_done() {
                return;
            }
            self.show();
            tokio::select! {
                // Người dùng trước, để lệnh dừng không phải xếp sau các trả lời.
                biased;
                message = inbox.recv() => match message {
                    Some(message) => self.receive(message),
                    // Camera vừa bị xóa mà không kịp báo.
                    None => return,
                },
                answer = self.link.next() => self.answered(answer),
                changed = self.connection.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                () = until(Some(next)) => {}
            }
        }
    }

    fn receive(&mut self, message: Message) {
        let now = Instant::now();
        let quiet = self.quiet.is_some_and(|until| now < until);
        let handled = self.hand.is_some_and(|at| now < at + HAND_PAUSE);
        match message {
            Message::Order(_) if quiet => {}
            Message::Act(act)
                if quiet || act.source == Source::Track && (handled || !self.tracking) =>
            {
                let _ = act.reply.send(Err(Outcome::Late.into()));
            }
            Message::Order(order) if handled && order.auto.is_some() => {}
            Message::Order(order) => {
                if order.auto.is_none() && order.values != [0.0; 4] {
                    self.take_over(now);
                    let source = order.holder.0;
                    self.stroke.get_or_insert_with(|| Stroke::new(source));
                }
                self.dark = false;
                self.motion.apply(&order, now);
            }
            Message::Stop(source) => {
                self.take_over(now);
                self.motion.stop();
                // Người bấm dừng muốn chắc chắn, nên gửi cả khi app nghĩ camera đang đứng yên.
                for group in &mut self.groups {
                    if group.sent == Sent::Still && group.owed.is_none() {
                        group.sent = Sent::Unsure;
                    }
                }
                self.stroke.get_or_insert_with(|| Stroke::new(source));
            }
            Message::Track => (self.hand, self.tracking) = (None, true),
            Message::Release(source) => {
                self.motion.release(|(from, _)| *from == source);
                if source == Source::Track {
                    self.tracking = false;
                    self.drop_own_acts();
                }
            }
            Message::Act(act) => {
                // Tự động lấy nét không đổi hướng camera, nên tự bám vẫn chạy tiếp.
                if act.source != Source::Track && act.function != "PTZFocusAuto" {
                    self.take_over(now);
                }
                self.dark = false;
                self.acts.push_back(act);
            }
            Message::Changed(camera) => self.camera = *camera,
            Message::Leave(forever, done) => {
                self.motion.stop();
                self.dark = true;
                self.quiet = Some(now + QUIET);
                for act in self.acts.drain(..) {
                    let _ = act.reply.send(Err(Outcome::Late.into()));
                }
                self.leaving = Some((forever, done));
            }
        }
    }

    /// Có người điều khiển tay: tự bám buông ra ngay tại đây, không đợi nó tự biết.
    fn take_over(&mut self, now: Instant) {
        self.hand = Some(now);
        self.motion.release(|(from, _)| *from == Source::Track);
        self.drop_own_acts();
        // Nhật ký phải tách phần máy tự quay với phần người quay.
        if self
            .stroke
            .as_ref()
            .is_some_and(|s| s.source == Source::Track)
        {
            self.end_stroke();
        }
    }

    /// Bỏ các lệnh tự bám đã xếp hàng mà chưa gửi, ví dụ tự về Home.
    fn drop_own_acts(&mut self) {
        let (own, others) = std::mem::take(&mut self.acts)
            .into_iter()
            .partition(|act| act.source == Source::Track);
        self.acts = others;
        for act in VecDeque::<Act>::into_iter(own) {
            let _ = act.reply.send(Err(Outcome::Late.into()));
        }
    }

    /// Đã dừng hẳn và tắt đèn thì báo cho người đang chờ.
    fn leave_if_done(&mut self) -> bool {
        let quiet = self.groups.iter().all(|g| g.owed.is_none())
            && self.lamps.iter().all(|lamp| *lamp != Some(true));
        let sending = !self.waiting.values().any(|w| matches!(w, What::Lamp(_)));
        if !(quiet && sending) {
            return false;
        }
        let Some((forever, done)) = self.leaving.take() else {
            return false;
        };
        let _ = done.send(());
        forever
    }

    fn next_tag(&mut self, what: What) -> u64 {
        self.tag += 1;
        self.waiting.insert(self.tag, what);
        self.tag
    }

    /// Gửi mọi thứ cần gửi lúc này. Trả về lúc phải xem lại.
    async fn step(&mut self) -> Instant {
        let now = Instant::now();
        let mut next = now + PROBE;
        let mut wake = |at: Instant| next = next.min(at.max(now));

        if self.motion.expire(now).is_some()
            && let Some(stroke) = &mut self.stroke
        {
            stroke.outcome = Outcome::LetGo;
        }
        if let Some(at) = self.motion.next_expiry() {
            wake(at);
        }
        let closed = match self.camera.incomplete() {
            true => Some(Outcome::NoTarget),
            false => (self.closed)(),
        };
        if let Some(why) = closed {
            // Không được gửi gì, nên cũng không còn nợ lệnh dừng nào.
            self.give_up(why);
            return next;
        }

        let wanted = commands(self.motion.speeds(self.camera.speed));
        for index in 0..3 {
            let command = wanted[index];
            let moving = !command.is_stop();
            let group = &mut self.groups[index];
            if !moving && group.sent != Sent::Still {
                group.sent = Sent::Still;
                // Bấm lại ngay sau khi thả thì chạy ngay, không phải chờ nhịp gửi thưa.
                group.at = None;
                group.owed = Some(Owed::new(now));
            }
            if moving {
                group.owed = None;
            }
            let Some(owed) = &mut group.owed else {
                continue;
            };
            if owed.next > now {
                wake(owed.next);
                continue;
            }
            owed.tries += 1;
            let gap = if owed.tries < 10 {
                STOP_AGAIN
            } else {
                STOP_LATER
            };
            owed.next = now + gap;
            wake(owed.next);
            let tag = self.next_tag(What::Stop(index));
            self.groups[index].flying = Some((tag, true));
            let text = self.link.send(tag, &self.job(command)).await;
            if let Some(stroke) = &mut self.stroke {
                stroke.last = text;
            }
        }
        for index in 0..3 {
            let command = wanted[index];
            let group = self.groups[index];
            if command.is_stop() || group.sent == Sent::Moving(command) {
                continue;
            }
            if let Some(at) = group.at.map(|at| at + MOVE_EVERY)
                && at > now
            {
                wake(at);
                continue;
            }
            // vMix trả lời chậm thì chỉ để một lệnh quay trên đường, và luôn gửi giá trị mới nhất.
            if matches!(self.link, Link::Vmix(_)) && matches!(group.flying, Some((_, false))) {
                continue;
            }
            let starting = matches!(group.sent, Sent::Still);
            if starting && matches!((&self.link, command), (Link::Visca(_), Command::Focus(_))) {
                // Đang tự lấy nét thì camera từ chối lệnh lấy nét tay.
                let tag = self.next_tag(What::Extra);
                let manual = Job::Visca(Command::FocusManual);
                self.link.send(tag, &manual).await;
            }
            let tag = self.next_tag(What::Move(index));
            self.groups[index].flying = Some((tag, false));
            let text = self.link.send(tag, &self.job(command)).await;
            self.groups[index].sent = Sent::Moving(command);
            self.groups[index].at = Some(now);
            let source = self.motion.holder().map_or(Source::App, |(from, _)| *from);
            let stroke = self.stroke.get_or_insert_with(|| Stroke::new(source));
            stroke.rest = None;
            if stroke.first.is_empty() {
                stroke.first = text;
            }
        }
        if let Some(at) = self.finish_stroke() {
            wake(at);
        }

        if let Some(at) = self.light(now).await {
            wake(at);
        }
        while !self.acting
            && let Some(act) = self.acts.pop_front()
        {
            // Lệnh dừng còn phải gửi lại mà tới sau Home thì sẽ chặn Home giữa đường. Đợi nó tới
            // nơi đã. Đợi mãi không được thì Home cũng thay cho lệnh dừng.
            if self.groups.iter().any(|g| g.owed.is_some()) {
                if act.queued.elapsed() < SETTLE {
                    self.acts.push_front(act);
                    wake(now + Duration::from_millis(20));
                    break;
                }
                if matches!(act.function, "PTZHome" | "PTZPreset") {
                    self.groups[0].owed = None;
                }
            }
            if act.queued.elapsed() > STALE {
                let _ = act.reply.send(Err(Outcome::Late.into()));
                continue;
            }
            self.acting = true;
            let job = act.job.clone();
            let tag = self.next_tag(What::Act(Box::new(act), String::new()));
            let text = self.link.send(tag, &job).await;
            if let Some(What::Act(_, sent)) = self.waiting.get_mut(&tag) {
                *sent = text;
            }
        }
        if matches!(self.link, Link::Visca(_)) {
            if self.probe_at <= now && self.waiting.is_empty() && !self.motion.moving() {
                self.probe_at = now + PROBE;
                let tag = self.next_tag(What::Probe);
                self.link.send(tag, &Job::Visca(Command::Version)).await;
            }
            wake(self.probe_at.max(now + Duration::from_millis(100)));
        }
        if self.link.take_reopened() {
            // Kết nối trước đã đứt giữa chừng: chưa chắc camera nhận được lệnh cuối.
            self.lamps = [None; 2];
            for group in &mut self.groups {
                if group.sent != Sent::Still && group.flying.is_none() {
                    group.sent = Sent::Unsure;
                    wake(now);
                }
            }
        }
        next
    }

    fn give_up(&mut self, why: Outcome) {
        for group in &mut self.groups {
            group.owed = None;
            group.sent = Sent::Still;
        }
        self.lamps = [None; 2];
        self.dark = false;
        self.stroke = None;
        self.motion.stop();
        for act in self.acts.drain(..) {
            let _ = act.reply.send(Err(why.into()));
        }
    }

    fn job(&self, command: Command) -> Job {
        match &self.link {
            Link::Visca(_) => Job::Visca(command),
            Link::Vmix(link) => Job::Vmix(vmix_call(command, &link.input)),
        }
    }

    /// Bật tắt đèn tally trên camera cho đúng. Trả về lúc phải nhắc lại.
    async fn light(&mut self, now: Instant) -> Option<Instant> {
        let view = self.connection.borrow().clone();
        let input = self.camera.tally_input.as_ref();
        let (tally, again) = self.follow.read(&view, input, now);
        if matches!(self.link, Link::Vmix(_)) {
            return None;
        }
        let tally = match self.camera.light {
            _ if self.dark => Tally::Off,
            CameraLight::Off => Tally::Off,
            CameraLight::On => Tally::Program,
            CameraLight::Follow => tally,
        };
        if let Some(at) = self.lamp_wait.filter(|at| *at > now) {
            return Some(at);
        }
        self.lamp_wait = None;
        let wanted = [tally == Tally::Program, tally == Tally::Preview];
        let refresh = self.lamp_at.is_some_and(|at| at <= now);
        if refresh {
            self.lamp_at = None;
        }
        for (index, lamp) in [Lamp::Red, Lamp::Green].into_iter().enumerate() {
            let on = wanted[index];
            // Camera không có đèn xanh thì chỉ báo lỗi, nên đừng gửi.
            if lamp == Lamp::Green && !self.camera.green {
                continue;
            }
            let known = self.lamps[index];
            // Chưa từng bật thì không cần tắt.
            let same = known == Some(on) || known.is_none() && !on;
            if same && !(refresh && on) {
                continue;
            }
            self.lamps[index] = Some(on);
            let tag = self.next_tag(What::Lamp(lamp));
            let job = Job::Visca(Command::Tally { lamp, on });
            self.link.send(tag, &job).await;
        }
        if self.lamps.contains(&Some(true)) {
            self.lamp_at.get_or_insert(now + LAMP_AGAIN);
        } else {
            self.lamp_at = None;
        }
        [again, self.lamp_at].into_iter().flatten().min()
    }

    fn answered(&mut self, (tag, result): Answer) {
        let now = Instant::now();
        if self.link.take_heard() {
            self.talks = true;
            self.missed = 0;
            self.state = CameraState::Ready;
            self.detail.clear();
        }
        let Some(what) = self.waiting.remove(&tag) else {
            return;
        };
        if let Err(failure) = &result
            && matches!(self.link, Link::Visca(_))
        {
            self.note(failure);
        }
        for group in &mut self.groups {
            if group.flying.is_some_and(|(flying, _)| flying == tag) {
                group.flying = None;
            }
        }
        let answered = result.is_ok();
        match what {
            What::Stop(index) => self.stopped(index, result, now),
            What::Move(index) => {
                let vmix = matches!(self.link, Link::Vmix(_));
                let group = &mut self.groups[index];
                match (&result, group.sent) {
                    // Lệnh quay về đích sau lệnh dừng: vMix nhận hai lệnh qua hai kết nối, nên có
                    // thể đã làm ngược thứ tự. Dừng thêm lần nữa cho chắc.
                    (_, Sent::Still) if vmix => {
                        group.owed = Some(Owed::new(now));
                    }
                    (Err(Failure::Refused(_)), Sent::Moving(_)) => {
                        if let Some(stroke) = &mut self.stroke {
                            stroke.outcome = Outcome::DeviceRejected;
                        }
                    }
                    (Err(_), Sent::Moving(_)) => group.sent = Sent::Unsure,
                    _ => {}
                }
            }
            What::Act(act, text) => {
                self.acting = false;
                let outcome = match &result {
                    Ok(()) => Outcome::Done,
                    // Có camera không bao giờ trả lời qua UDP trần.
                    Err(Failure::Silent) if self.blind() => Outcome::Done,
                    Err(failure) => failure.outcome(matches!(self.link, Link::Vmix(_))),
                };
                let detail = match result {
                    Err(failure) => failure.detail(),
                    Ok(()) => String::new(),
                };
                let report = Report {
                    outcome,
                    detail: detail.clone(),
                    request: text,
                    took: act.queued.elapsed(),
                };
                self.record(act.source, act.function, act.label, &report);
                let _ = act.reply.send(match outcome {
                    Outcome::Done => Ok(()),
                    outcome => Err(Problem { outcome, detail }),
                });
            }
            What::Lamp(lamp) => {
                // Camera không có đèn thì từ chối, thử lại cũng vậy.
                let lost = matches!(
                    result,
                    Err(Failure::Silent | Failure::NotSent(_) | Failure::Busy)
                );
                if lost && !self.blind() {
                    let lamp = &mut self.lamps[lamp as usize];
                    *lamp = lamp.map(|on| !on);
                    self.lamp_wait = Some(now + LAMP_RETRY);
                }
            }
            What::Probe | What::Extra => {}
        }
        if answered && !self.unanswered() {
            // Không lệnh nào mất, nên các trả lời trước đó đều đúng chỗ.
            for group in &mut self.groups {
                if group.owed.is_some_and(|owed| owed.maybe > 0) {
                    group.owed = None;
                }
            }
        }
        self.finish_stroke();
    }

    fn wire(&self) -> Option<ViscaWire> {
        match self.camera.link {
            CameraLink::Visca { wire, .. } => Some(wire),
            CameraLink::Vmix { .. } => None,
        }
    }

    /// Camera chưa từng trả lời, và đi bằng UDP trần nên có thể sẽ không bao giờ trả lời.
    fn blind(&self) -> bool {
        self.wire() == Some(ViscaWire::Udp) && !self.talks
    }

    /// Còn lệnh đã gửi mà chưa có trả lời. Câu hỏi thăm có kiểu trả lời riêng nên không tính.
    fn unanswered(&self) -> bool {
        self.waiting.values().any(|w| !matches!(w, What::Probe))
    }

    fn stopped(&mut self, index: usize, result: Result<(), Failure>, now: Instant) {
        let talks = self.talks || matches!(self.link, Link::Vmix(_));
        // Sony đánh số từng gói, vMix trả lời trên từng kết nối. Còn lại thì không biết trả lời
        // là của lệnh nào: UDP mất gói, hoặc bộ chuyển đổi sau cổng TCP bỏ bớt lệnh.
        let numbered = matches!(self.wire(), None | Some(ViscaWire::Sony));
        let doubtful = !numbered && self.unanswered();
        let group = &mut self.groups[index];
        let Some(owed) = &mut group.owed else { return };
        let give_up = match &result {
            Ok(()) => {
                owed.maybe += 1;
                if !doubtful || owed.maybe >= SURE_STOPS {
                    group.owed = None;
                }
                return;
            }
            // Gửi lại ngay khi camera rảnh.
            Err(Failure::Busy) => {
                owed.next = now + STOP_AGAIN / 2;
                return;
            }
            // Input đã mất, hoặc camera đang tắt: gửi nữa cũng vậy.
            Err(Failure::Refused(_)) => owed.tries >= BLIND_STOPS,
            Err(Failure::Silent) if !talks => owed.tries >= BLIND_STOPS,
            Err(_) => now >= owed.since + STOP_LIMIT,
        };
        if give_up {
            group.owed = None;
            if let Some(stroke) = &mut self.stroke
                && stroke.outcome == Outcome::Done
                && (talks || !matches!(result, Err(Failure::Silent)))
            {
                stroke.outcome = Outcome::DeviceSilent;
            }
        }
    }

    /// Nhớ vì sao camera chưa dùng được.
    fn note(&mut self, failure: &Failure) {
        match failure {
            Failure::Silent => {
                self.missed += 1;
                // Một gói lạc thì chưa coi là mất.
                if self.missed >= 2 || !self.talks {
                    self.state = CameraState::Silent;
                }
            }
            Failure::NotSent(detail) => {
                self.state = CameraState::Offline;
                self.detail = detail.clone();
                self.probe_at = self.probe_at.min(Instant::now() + PROBE);
            }
            Failure::Busy | Failure::Refused(_) | Failure::Blocked(_) => {}
        }
    }

    /// Đã đứng yên thì ghi một dòng nhật ký. Trả về lúc phải xem lại, nếu còn chờ.
    fn finish_stroke(&mut self) -> Option<Instant> {
        let still = self
            .groups
            .iter()
            .all(|g| g.owed.is_none() && g.sent == Sent::Still);
        if !still {
            return None;
        }
        let now = Instant::now();
        if let Some(stroke) = &mut self.stroke
            && stroke.source == Source::Track
            && self.leaving.is_none()
        {
            let until = *stroke.rest.get_or_insert(now) + PAUSE;
            if now < until {
                return Some(until);
            }
        }
        self.end_stroke();
        None
    }

    fn end_stroke(&mut self) {
        let Some(stroke) = self.stroke.take() else {
            return;
        };
        let steps = [stroke.first, stroke.last];
        let steps: Vec<_> = steps.into_iter().filter(|s| !s.is_empty()).collect();
        let report = Report {
            outcome: stroke.outcome,
            detail: String::new(),
            request: steps.join(" → "),
            took: stroke.started.elapsed(),
        };
        self.record(stroke.source, "PTZMove", String::new(), &report);
    }

    fn record(&self, source: Source, function: &str, label: String, report: &Report) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let name = &self.camera.name;
        let label = match label.is_empty() {
            true => name.clone(),
            false => format!("{name} · {label}"),
        };
        inner.record(source, function, label, report);
    }

    /// Báo trạng thái cho giao diện.
    fn show(&mut self) {
        let view = self.connection.borrow();
        let mut state = self.state;
        if let Link::Vmix(link) = &self.link {
            let vmix = view
                .vmix
                .as_ref()
                .filter(|_| view.phase == Phase::Connected);
            state = match vmix {
                None => CameraState::Offline,
                Some(vmix) if !vmix.inputs.iter().any(|i| i.key == link.input.key) => {
                    CameraState::MissingInput
                }
                Some(_) => CameraState::Ready,
            };
        }
        drop(view);
        match (self.closed)() {
            _ if self.camera.incomplete() => state = CameraState::Incomplete,
            Some(Outcome::Mock) => state = CameraState::Mock,
            Some(Outcome::BadAddress) => state = CameraState::BadAddress,
            Some(_) => state = CameraState::Locked,
            None => {}
        }
        let lit = match self.lamps {
            [Some(true), _] => Tally::Program,
            [_, Some(true)] => Tally::Preview,
            _ => Tally::Off,
        };
        let moving = self.motion.moving() || self.groups.iter().any(|g| g.owed.is_some());
        if let Some(inner) = self.inner.upgrade() {
            inner.show(&self.camera.id, state, &self.detail, moving, lit);
        }
    }
}

impl Stroke {
    fn new(source: Source) -> Self {
        Self {
            source,
            started: Instant::now(),
            first: String::new(),
            last: String::new(),
            outcome: Outcome::Done,
            rest: None,
        }
    }
}

impl Failure {
    fn outcome(&self, vmix: bool) -> Outcome {
        match (self, vmix) {
            (Self::Busy, _) => Outcome::DeviceRejected,
            (Self::Refused(_), true) => Outcome::Rejected,
            (Self::Refused(_), false) => Outcome::DeviceRejected,
            (Self::Silent, true) => Outcome::Unknown,
            (Self::Silent, false) => Outcome::DeviceSilent,
            (Self::NotSent(_), true) => Outcome::NotSent,
            (Self::NotSent(_), false) => Outcome::DeviceOffline,
            (Self::Blocked(outcome), _) => *outcome,
        }
    }

    fn detail(self) -> String {
        match self {
            Self::Refused(detail) | Self::NotSent(detail) => detail,
            Self::Busy => "BufferFull".into(),
            Self::Silent | Self::Blocked(_) => String::new(),
        }
    }
}

fn commands(speeds: Speeds) -> [Command; 3] {
    [
        Command::PanTilt {
            pan: speeds.pan,
            tilt: speeds.tilt,
        },
        Command::Zoom(speeds.zoom),
        Command::Focus(speeds.focus),
    ]
}

/// Hàm vMix tương ứng (vMix 29, *Shortcut Function Reference*, nhóm PTZ). Tốc độ là 0–1.
pub(super) fn vmix_call(command: Command, input: &InputRef) -> Call {
    let part = |value: i8, top: i8| f32::from(value.unsigned_abs()) / f32::from(top);
    let (name, speed) = match command {
        Command::PanTilt { pan: 0, tilt: 0 } => ("PTZMoveStop".to_owned(), None),
        Command::PanTilt { pan, tilt } => {
            // Một hàm chỉ có một tốc độ. Lệch hẳn về một trục thì coi như đi thẳng.
            let (x, y) = (part(pan, Command::PAN_TOP), part(tilt, Command::TILT_TOP));
            let far = x.max(y);
            let way = |on: bool, less: bool, names: [&'static str; 2]| match (on, less) {
                (false, _) => "",
                (true, true) => names[0],
                (true, false) => names[1],
            };
            let up = way(y > far * 0.4, tilt < 0, ["Down", "Up"]);
            let side = way(x > far * 0.4, pan < 0, ["Left", "Right"]);
            (format!("PTZMove{up}{side}"), Some(far))
        }
        Command::Zoom(0) => ("PTZZoomStop".into(), None),
        Command::Zoom(v) if v > 0 => ("PTZZoomIn".into(), Some(part(v, Command::LENS_TOP))),
        Command::Zoom(v) => ("PTZZoomOut".into(), Some(part(v, Command::LENS_TOP))),
        Command::Focus(0) => ("PTZFocusStop".into(), None),
        Command::Focus(v) if v > 0 => ("PTZFocusFar".into(), Some(part(v, Command::LENS_TOP))),
        Command::Focus(v) => ("PTZFocusNear".into(), Some(part(v, Command::LENS_TOP))),
        Command::FocusAuto => ("PTZFocusAuto".into(), None),
        Command::FocusManual => ("PTZFocusManual".into(), None),
        _ => ("PTZHome".into(), None),
    };
    let call = Call::new(name).with("Input", &input.key);
    match speed {
        Some(speed) => call.with("Value", format!("{speed:.2}")),
        None => call,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::describe;

    #[test]
    fn vmix_functions_match_the_reference() {
        let input = InputRef {
            key: "k".into(),
            ..Default::default()
        };
        let text = |command| describe(&vmix_call(command, &input)).replace("&Input=k", "");
        let drive = |pan, tilt| text(Command::PanTilt { pan, tilt });
        assert_eq!(drive(24, 0), "Function=PTZMoveRight&Value=1.00");
        assert_eq!(drive(-12, 0), "Function=PTZMoveLeft&Value=0.50");
        assert_eq!(drive(0, 20), "Function=PTZMoveUp&Value=1.00");
        assert_eq!(drive(0, -10), "Function=PTZMoveDown&Value=0.50");
        assert_eq!(drive(12, 10), "Function=PTZMoveUpRight&Value=0.50");
        assert_eq!(drive(-24, -20), "Function=PTZMoveDownLeft&Value=1.00");
        // Gần như đi thẳng thì đi thẳng.
        assert_eq!(drive(24, 3), "Function=PTZMoveRight&Value=1.00");
        assert_eq!(drive(0, 0), "Function=PTZMoveStop");
        assert_eq!(text(Command::Zoom(8)), "Function=PTZZoomIn&Value=1.00");
        assert_eq!(text(Command::Zoom(-4)), "Function=PTZZoomOut&Value=0.50");
        assert_eq!(text(Command::Zoom(0)), "Function=PTZZoomStop");
        assert_eq!(text(Command::Focus(2)), "Function=PTZFocusFar&Value=0.25");
        assert_eq!(text(Command::Focus(-2)), "Function=PTZFocusNear&Value=0.25");
        assert_eq!(text(Command::Focus(0)), "Function=PTZFocusStop");
        assert_eq!(text(Command::FocusAuto), "Function=PTZFocusAuto");
        assert_eq!(text(Command::Home), "Function=PTZHome");
    }
}
