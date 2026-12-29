//! Đầu ra tally (F-25, FR-54): theo dõi tally của từng quy tắc và gửi mỗi thay đổi đúng một lần.
//!
//! Mỗi quy tắc có một hàng đợi và một tác vụ gửi riêng, nên đích chậm hay hỏng không chặn quy tắc
//! khác. Mọi gói đi qua `outbound::Exit`.

use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use outbound::{Exit, Fault};
use serde::Serialize;
use tally::{Content, Lit, Packet, Protocol, Rule, RuleProblem, TallySetup};
use tokio::{
    sync::{Notify, oneshot, watch},
    time::{sleep_until, timeout},
};
use ts_rs::TS;
use vmix::Tally;

use crate::{
    Connection, ConnectionView, Outcome, Phase, Problem, cameras::exit, commands::same_input,
    follow::Follow, json_file::JsonFile,
};

/// Chờ một đích nhận gói.
const LIMIT: Duration = Duration::from_secs(2);
/// Chu kỳ nhắc lại (FR-54).
const REPEAT: Duration = Duration::from_secs(2);
/// Sau khi tắt hết đèn để vào Mock Mode, chờ trạng thái mới chừng này.
const QUIET: Duration = Duration::from_secs(1);

/// Tình trạng của một quy tắc, để đánh dấu ngay trên quy tắc đó.
#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export, rename = "TallyRuleState")]
pub struct RuleState {
    pub lit: Tally,
    /// Khai báo còn thiếu gì.
    pub missing: Option<RuleProblem>,
    /// Đích bị khóa, hoặc lần gửi gần nhất không tới nơi.
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TallyView {
    pub setup: TallySetup,
    /// Theo mã quy tắc.
    pub states: BTreeMap<String, RuleState>,
}

struct Job {
    packet: Packet,
    reply: Option<oneshot::Sender<Result<(), Problem>>>,
}

/// Hàng đợi của một quy tắc.
#[derive(Default)]
struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    wake: Notify,
    /// Đang gửi dở một gói.
    busy: std::sync::atomic::AtomicBool,
}

struct Line {
    rule: Rule,
    queue: Arc<Queue>,
    task: tokio::task::JoinHandle<()>,
    follow: Follow,
    /// Trạng thái vừa gửi. `None` là chưa gửi gì.
    last: Option<Lit>,
    /// Lần gửi gần nhất hỏng.
    fault: Option<Problem>,
}

impl Drop for Line {
    fn drop(&mut self) {
        // Gửi nốt những gì đã xếp hàng, ví dụ gói tắt đèn, rồi mới dừng.
        let (queue, task) = (self.queue.clone(), self.task.abort_handle());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = timeout(2 * LIMIT, queue.empty()).await;
                task.abort();
            });
        }
    }
}

struct Inner {
    lines: Mutex<Vec<Line>>,
    on: Mutex<bool>,
    connection: watch::Receiver<Arc<ConnectionView>>,
    exit: Exit,
    file: JsonFile,
    view: watch::Sender<Arc<TallyView>>,
    changed: Notify,
    /// Vừa tắt hết đèn để rời đi, nên đừng bật lại trước lúc này.
    quiet: Mutex<Option<Instant>>,
}

#[derive(Clone)]
pub struct TallyOut(Arc<Inner>);

impl Queue {
    fn push(&self, job: Job) {
        self.jobs.lock().unwrap().push_back(job);
        self.wake.notify_waiters();
        self.wake.notify_one();
    }

    fn idle(&self) -> bool {
        self.jobs.lock().unwrap().is_empty()
            && !self.busy.load(std::sync::atomic::Ordering::Acquire)
    }

    async fn empty(&self) {
        while !self.idle() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

impl From<Fault> for Problem {
    fn from(fault: Fault) -> Self {
        let (outcome, detail) = match fault {
            Fault::Refused(refusal) => (refusal.into(), String::new()),
            Fault::NotSent(detail) => (Outcome::DeviceOffline, detail),
            Fault::Unknown(detail) => (Outcome::DeviceSilent, detail),
            Fault::Rejected(detail) => (Outcome::DeviceRejected, detail),
        };
        Self { outcome, detail }
    }
}

async fn send(exit: &Exit, rule: &Rule, packet: &Packet) -> Result<(), Fault> {
    match packet {
        Packet::Udp(bytes) => exit.udp(&rule.host, rule.port).await?.send(bytes).await,
        Packet::Tcp(bytes) => {
            let mut stream = exit.tcp(&rule.host, rule.port, LIMIT).await?;
            stream.send(bytes).await?;
            stream.finish().await;
            Ok(())
        }
        Packet::Http { method, url } => exit.http(method, url, "", LIMIT).await,
    }
}

impl TallyOut {
    /// Phải gọi bên trong một runtime Tokio. `folder` là nơi giữ `tally.json`.
    pub fn spawn(connection: &Connection, folder: Option<&Path>) -> Self {
        let (file, setup) = JsonFile::open::<TallySetup>(folder, "tally.json");
        let connection = connection.view();
        let out = Self(Arc::new(Inner {
            lines: Mutex::default(),
            on: Mutex::new(false),
            exit: exit(connection.clone()),
            connection,
            file,
            view: watch::Sender::default(),
            changed: Notify::new(),
            quiet: Mutex::default(),
        }));
        out.0.apply(setup.tidy());
        tokio::spawn(out.0.clone().run());
        out
    }

    pub fn view(&self) -> Arc<TallyView> {
        self.0.view.borrow().clone()
    }

    pub fn changes(&self) -> watch::Receiver<Arc<TallyView>> {
        self.0.view.subscribe()
    }

    pub fn set_setup(&self, setup: TallySetup) {
        let setup = setup.tidy();
        self.0.file.save(&setup);
        self.0.apply(setup);
        self.0.changed.notify_one();
    }

    /// Nút thử: gửi trạng thái sáng hoặc tắt của một quy tắc, dù công tắc chung đang tắt.
    pub async fn test(&self, id: &str, on: bool) -> Result<(), Problem> {
        let (reply, answer) = oneshot::channel();
        {
            let view = self.0.connection.borrow().clone();
            let mut lines = self.0.lines();
            let line = lines.iter_mut().find(|line| line.rule.id == id);
            let line = line.ok_or(Outcome::NoTarget)?;
            if line.rule.problem().is_some() {
                return Err(Outcome::NoTarget.into());
            }
            let lit = if on {
                line.rule.when.sample()
            } else {
                Tally::Off
            };
            // Trạng thái thật có thể khác, nên lần đổi kế tiếp phải gửi.
            line.last = None;
            match line.packet(&view, lit) {
                Some(packet) => line.queue.push(Job {
                    packet,
                    reply: Some(reply),
                }),
                None => return Ok(()),
            }
        }
        answer.await.unwrap_or(Err(Outcome::Late.into()))
    }

    /// Tắt mọi đèn đang sáng, trước khi vào Mock Mode hoặc thoát app.
    pub async fn leave(&self, at_most: Duration) {
        let queues: Vec<_> = {
            let view = self.0.connection.borrow().clone();
            let mut lines = self.0.lines();
            *self.0.quiet.lock().unwrap() = Some(Instant::now() + QUIET);
            let lit = lines
                .iter_mut()
                .filter(|l| l.last.is_some_and(|l| l != Tally::Off));
            lit.for_each(|line| line.turn(&view, Tally::Off));
            lines.iter().map(|line| line.queue.clone()).collect()
        };
        let _ = timeout(at_most, async {
            for queue in queues {
                queue.empty().await;
            }
        })
        .await;
    }
}

impl Line {
    fn packet(&self, view: &ConnectionView, lit: Lit) -> Option<Packet> {
        let input = self.rule.input.as_ref()?;
        let inputs = view.vmix.iter().flat_map(|v| &v.inputs);
        let found = inputs.into_iter().find(|i| same_input(i, input));
        // vMix đang báo số khác lúc khai báo thì dùng số mới (BR-26).
        let (number, title) = found.map_or((input.number, &input.title), |i| (i.number, &i.title));
        let content = Content { number, title, lit };
        self.rule.packet(content).ok().flatten()
    }

    fn turn(&mut self, view: &ConnectionView, lit: Lit) {
        self.last = Some(lit);
        if let Some(packet) = self.packet(view, lit) {
            self.queue.push(Job {
                packet,
                reply: None,
            });
        }
    }
}

impl Inner {
    fn lines(&self) -> MutexGuard<'_, Vec<Line>> {
        self.lines.lock().unwrap()
    }

    /// Đích bị khóa hay không, hỏi trước để nói ngay cả khi chưa có gì để gửi.
    fn refused(&self, rule: &Rule) -> Option<Problem> {
        let checked = match rule.protocol {
            Protocol::Http => {
                let content = Content {
                    number: 1,
                    title: "",
                    lit: Tally::Program,
                };
                match rule.packet(content) {
                    Ok(Some(Packet::Http { url, .. })) => self.exit.check_url(&url),
                    _ => return None,
                }
            }
            _ => self.exit.check(&rule.host, rule.port),
        };
        let outcome = Outcome::from(checked.err()?);
        // Mock Mode là trạng thái chung, không phải lỗi của quy tắc.
        (outcome != Outcome::Mock).then(|| outcome.into())
    }

    fn apply(self: &Arc<Self>, setup: TallySetup) {
        let view = self.connection.borrow().clone();
        let mut lines = self.lines();
        *self.on.lock().unwrap() = setup.on;
        let mut old = std::mem::take(&mut *lines);
        for rule in setup.rules {
            let same = old.iter().position(|line| line.rule == rule);
            let line = match same {
                Some(at) => old.remove(at),
                None => self.open(rule),
            };
            lines.push(line);
        }
        // Quy tắc bị xóa hoặc sửa: tắt đèn ở đích cũ trước, kẻo nó sáng mãi.
        for line in &mut old {
            if line.last.is_some_and(|lit| lit != Tally::Off) {
                line.turn(&view, Tally::Off);
            }
        }
        drop(lines);
        drop(old);
        self.publish();
    }

    fn open(self: &Arc<Self>, rule: Rule) -> Line {
        let queue = Arc::<Queue>::default();
        let task = tokio::spawn(work(
            Arc::downgrade(self),
            self.exit.clone(),
            rule.clone(),
            queue.clone(),
        ));
        Line {
            rule,
            queue,
            task,
            follow: Follow::default(),
            last: None,
            fault: None,
        }
    }

    async fn run(self: Arc<Self>) {
        let mut connection = self.connection.clone();
        let mut repeat_at = Instant::now() + REPEAT;
        loop {
            let again = self.follow(Instant::now() >= repeat_at);
            if Instant::now() >= repeat_at {
                repeat_at = Instant::now() + REPEAT;
            }
            let wake = again.map_or(repeat_at, |at| at.min(repeat_at));
            tokio::select! {
                changed = connection.changed() => if changed.is_err() {
                    return;
                },
                () = self.changed.notified() => {}
                () = sleep_until(wake.into()) => {}
            }
        }
    }

    /// So tally với những gì đã gửi. Trả về lúc phải xem lại.
    fn follow(&self, repeat: bool) -> Option<Instant> {
        let view = self.connection.borrow().clone();
        let on = *self.on.lock().unwrap();
        let mock = view.phase == Phase::Mock;
        let now = Instant::now();
        let mut wake: Option<Instant> = None;
        let mut lines = self.lines();
        if let Some(until) = self.quiet.lock().unwrap().filter(|at| *at > now) {
            return Some(until);
        }
        for line in lines.iter_mut() {
            let (tally, again) = line.follow.read(&view, line.rule.input.as_ref(), now);
            wake = [wake, again].into_iter().flatten().min();
            if mock {
                // Đã tắt đèn trước khi vào, xem `leave`.
                line.last = None;
                continue;
            }
            let active = on && line.rule.enabled && line.rule.problem().is_none();
            if !active {
                if line.last.is_some_and(|lit| lit != Tally::Off) {
                    line.turn(&view, Tally::Off);
                }
                line.last = None;
                continue;
            }
            let lit = line.rule.when.filter(tally);
            // Vừa bật quy tắc mà đang tắt thì không có gì để nói, trừ TSL cần hiện nhãn.
            if line.last.is_none() && lit == Tally::Off && line.rule.protocol != Protocol::Tsl {
                line.last = Some(Tally::Off);
                continue;
            }
            if line.last != Some(lit) {
                line.turn(&view, lit);
            } else if repeat && line.rule.repeat && line.queue.idle() {
                // Đích còn đang bận gói trước thì thôi, nhắc lại chỉ để phòng mất gói.
                line.turn(&view, lit);
            }
        }
        drop(lines);
        self.publish();
        wake
    }

    fn settled(&self, id: &str, result: Result<(), Problem>) {
        let fault = result.err().filter(|p| p.outcome != Outcome::Mock);
        let mut lines = self.lines();
        if let Some(line) = lines.iter_mut().find(|line| line.rule.id == id) {
            line.fault = fault;
        }
        drop(lines);
        self.publish();
    }

    fn publish(&self) {
        let lines = self.lines();
        let next = TallyView {
            setup: TallySetup {
                on: *self.on.lock().unwrap(),
                rules: lines.iter().map(|line| line.rule.clone()).collect(),
            },
            states: lines
                .iter()
                .map(|line| {
                    let missing = line.rule.problem();
                    let refused = missing.is_none().then(|| self.refused(&line.rule));
                    let state = RuleState {
                        lit: line.last.unwrap_or_default(),
                        missing,
                        problem: refused.flatten().or_else(|| line.fault.clone()),
                    };
                    (line.rule.id.clone(), state)
                })
                .collect(),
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

/// Gửi lần lượt các gói của một quy tắc.
async fn work(inner: std::sync::Weak<Inner>, exit: Exit, rule: Rule, queue: Arc<Queue>) {
    use std::sync::atomic::Ordering;
    loop {
        let job = {
            let mut jobs = queue.jobs.lock().unwrap();
            let job = jobs.pop_front();
            // Đặt khi còn giữ khóa, để không ai thấy hàng rỗng trong lúc gói còn chưa đi.
            queue.busy.store(job.is_some(), Ordering::Release);
            job
        };
        let Some(job) = job else {
            queue.wake.notified().await;
            continue;
        };
        let result = send(&exit, &rule, &job.packet).await.map_err(Problem::from);
        if result.is_err() {
            // Đích hỏng thì gửi dồn các trạng thái đã qua chỉ làm đèn nháy sai. Giữ trạng thái cuối.
            let mut jobs = queue.jobs.lock().unwrap();
            let last = jobs.iter().rposition(|job| job.reply.is_none());
            let mut index = 0;
            jobs.retain(|job| {
                let keep = job.reply.is_some() || Some(index) == last;
                index += 1;
                keep
            });
        }
        if let Some(reply) = job.reply {
            let _ = reply.send(result.clone());
        }
        let Some(inner) = inner.upgrade() else { return };
        inner.settled(&rule.id, result);
    }
}
