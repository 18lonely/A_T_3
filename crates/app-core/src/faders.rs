//! Gửi mức âm lượng khi người dùng kéo fader hoặc tắt, bật một dải (FR-40, FR-42).
//!
//! Mỗi fader có một luồng gửi riêng, chỉ giữ giá trị mới nhất, nên kéo nhanh mấy cũng không
//! làm chậm lệnh chuyển cảnh. Đặt mức hai lần cũng như một, nên giá trị cuối được gửi lại
//! tới khi tới nơi, khác với lệnh chuyển cảnh (BR-38).
//!
//! Ở đây cũng nhớ ai vừa chạm vào fader nào, để fade tự động của cue (BR-27) không giành với
//! tay người dùng.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use domain::{CueItem, InputRef, ItemBody};
use tokio::time::{Instant, sleep, sleep_until};
use vmix::{Call, CommandClient, Sent, VmixState};

use crate::{
    commands::{Gate, Outcome, Report, blocked, describe},
    journal::Source,
};

/// Một fader gửi nhiều nhất một lệnh trong khoảng này (FR-40).
const EVERY: Duration = Duration::from_millis(80);
/// Trong chừng này sau lần chạm cuối thì coi như tay người dùng còn ở trên fader.
const HELD: Duration = Duration::from_secs(1);
/// vMix im lặng thì thử lại mỗi khoảng này, nhưng không quá `GIVE_UP`: nối lại sau vài phút mà
/// âm lượng tự nhảy thì còn tệ hơn.
const RETRY: Duration = Duration::from_millis(500);
const GIVE_UP: Duration = Duration::from_secs(5);
/// vMix có thể còn đang fade khi giá trị của người dùng tới. Hết fade thì gửi lại cho chắc.
const AFTER_FADE: Duration = Duration::from_millis(60);

/// Thứ có một fader trong vMix.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Target {
    /// `M` là Master.
    Bus(char),
    Input(String),
}

impl Target {
    /// Mã dùng chung với giao diện và danh sách ghim.
    pub fn id(&self) -> String {
        match self {
            Self::Bus(bus) => format!("bus:{bus}"),
            Self::Input(key) => format!("input:{key}"),
        }
    }

    /// Mức vMix đang báo, `None` nếu vMix không có fader này.
    fn level(&self, vmix: &VmixState) -> Option<u8> {
        match self {
            Self::Bus(bus) => vmix.buses.iter().find(|b| b.bus == *bus).map(|b| b.volume),
            Self::Input(key) => vmix.inputs.iter().find(|i| i.key == *key)?.volume,
        }
    }

    fn call(&self, Wanted { level, ms }: Wanted) -> Call {
        let name = match self {
            Self::Bus('M') => "SetMasterVolume".to_owned(),
            Self::Bus(bus) => format!("SetBus{bus}Volume"),
            Self::Input(_) => "SetVolume".to_owned(),
        };
        let (name, value) = match ms {
            0 => (name, level.to_string()),
            ms => (name + "Fade", format!("{level},{ms}")),
        };
        let call = match self {
            Self::Input(key) => Call::new(name).with("Input", key),
            Self::Bus(_) => Call::new(name),
        };
        call.with("Value", value)
    }

    /// Bản ghi cho nhật ký.
    fn item(&self, call: &Call, vmix: Option<&VmixState>) -> CueItem {
        let (input, label) = match self {
            Self::Bus('M') => (None, "Master".to_owned()),
            Self::Bus(bus) => (None, format!("Bus {bus}")),
            Self::Input(key) => {
                let found = vmix.and_then(|v| v.inputs.iter().find(|i| i.key == *key));
                let title = found.map(|i| i.title.clone()).unwrap_or_default();
                let input = InputRef {
                    key: key.clone(),
                    title,
                    ..Default::default()
                };
                (Some(input), String::new())
            }
        };
        // Nhật ký ghi tên chung cho dễ đọc, tên hàm thật nằm trong phần đã gửi.
        let fades = call.function.ends_with("Fade");
        let function = if fades { "SetVolumeFade" } else { "SetVolume" };
        CueItem {
            id: String::new(),
            ..CueItem::new(label, ItemBody::vmix(function, input))
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wanted {
    level: u8,
    ms: u32,
}

#[derive(Default)]
struct Slot {
    wanted: Option<Wanted>,
    /// Đang có luồng gửi cho fader này.
    running: bool,
    /// Mức người dùng muốn, và lúc họ chạm lần cuối.
    level: u8,
    touched: Option<Instant>,
    source: Source,
    /// vMix còn đang fade tới lúc này.
    fading: Option<Instant>,
}

#[derive(Default)]
struct State {
    slots: HashMap<Target, Slot>,
    /// Các dải đang tắt và mức sẽ trả lại.
    off: BTreeMap<Target, u8>,
}

type ReportTo = Box<dyn Fn(&CueItem, Source, Report) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Faders(Arc<Inner>);

struct Inner {
    gate: Gate,
    client: CommandClient,
    state: Mutex<State>,
    /// Gọi một lần khi fader đứng yên, với kết quả của giá trị cuối.
    report: ReportTo,
}

impl Faders {
    pub fn new(
        gate: Gate,
        timeout: Duration,
        report: impl Fn(&CueItem, Source, Report) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            gate,
            client: CommandClient::new(timeout),
            state: Mutex::default(),
            report: Box::new(report),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap()
    }

    /// Mức hiện tại. Trong lúc kéo thì là mức vừa đặt, vì vMix báo về chậm hơn tay.
    pub fn level(&self, target: &Target) -> Option<u8> {
        if let Some(slot) = self.state().slots.get(target)
            && (slot.running || slot.touched.is_some_and(|at| at.elapsed() < HELD))
        {
            return Some(slot.level);
        }
        self.0.gate.vmix(|vmix| target.level(vmix)).flatten()
    }

    /// Phải gọi bên trong một runtime Tokio.
    pub fn set(&self, target: &Target, level: u8, ms: u32, source: Source) {
        let mut state = self.state();
        if level > 0 {
            state.off.remove(target);
        }
        self.send(&mut state, target, level.min(100), ms, source);
    }

    fn send(&self, state: &mut State, target: &Target, level: u8, ms: u32, source: Source) {
        let slot = state.slots.entry(target.clone()).or_default();
        slot.wanted = Some(Wanted { level, ms });
        slot.level = level;
        slot.touched = Some(Instant::now());
        slot.source = source;
        if !std::mem::replace(&mut slot.running, true) {
            tokio::spawn(self.clone().run(target.clone()));
        }
    }

    /// Đưa mức về 0 và nhớ mức cũ. Trả `false` nếu đang ở 0 sẵn, không có gì để nhớ.
    pub fn turn_off(&self, target: &Target, ms: u32, source: Source) -> bool {
        let level = self.level(target).unwrap_or(0);
        if level == 0 {
            return false;
        }
        let mut state = self.state();
        state.off.insert(target.clone(), level);
        self.send(&mut state, target, 0, ms, source);
        true
    }

    /// Trả lại mức đã nhớ. Trả `false` nếu dải này không phải do app tắt.
    pub fn turn_on(&self, target: &Target, ms: u32, source: Source) -> bool {
        let mut state = self.state();
        let Some(level) = state.off.remove(target) else {
            return false;
        };
        self.send(&mut state, target, level, ms, source);
        true
    }

    /// Mức sẽ trả lại khi bật, `None` nếu dải không tắt.
    pub fn remembered(&self, target: &Target) -> Option<u8> {
        self.state().off.get(target).copied()
    }

    /// Đổi mức sẽ trả lại mà không bật dải lên.
    pub fn remember(&self, target: &Target, level: u8) {
        if let Some(old) = self.state().off.get_mut(target) {
            *old = level.max(1);
        }
    }

    pub fn off(&self) -> Vec<String> {
        self.state().off.keys().map(Target::id).collect()
    }

    /// Cue không được tự đổi mức của input này: người dùng đang kéo, hoặc đã tắt nó.
    pub fn held(&self, key: &str) -> bool {
        let state = self.state();
        let target = Target::Input(key.to_owned());
        state.off.contains_key(&target) || touched(&state, &target, Instant::now() - HELD)
    }

    /// Người dùng đã chạm vào fader này từ lúc `since`.
    pub fn touched_since(&self, key: &str, since: Instant) -> bool {
        touched(&self.state(), &Target::Input(key.to_owned()), since)
    }

    /// Một lệnh tự động có thể vừa đè lên giá trị của người dùng: gửi lại giá trị đó.
    pub fn assert_again(&self, key: &str) {
        let target = Target::Input(key.to_owned());
        let mut state = self.state();
        if let Some(slot) = state.slots.get(&target) {
            let (level, source) = (slot.level, slot.source);
            self.send(&mut state, &target, level, 0, source);
        }
    }

    /// vMix sắp fade input này trong `ms`.
    pub fn fading(&self, key: &str, ms: u32) {
        let mut state = self.state();
        let slot = state.slots.entry(Target::Input(key.to_owned()));
        slot.or_default().fading = Some(Instant::now() + Duration::from_millis(ms.into()));
    }

    /// vMix vừa báo trạng thái mới. Dải đang tắt mà có mức trở lại thì là người khác đã bật,
    /// app thôi coi là tắt. Trả `true` nếu danh sách dải tắt vừa đổi.
    pub fn follow(&self, vmix: &VmixState) -> bool {
        let mut state = self.state();
        let State { slots, off } = &mut *state;
        let before = off.len();
        off.retain(|target, _| {
            let settling = slots.get(target).is_some_and(|slot| {
                let fading = slot.fading.is_some_and(|at| Instant::now() < at + HELD);
                slot.running || fading || slot.touched.is_some_and(|at| at.elapsed() < 2 * HELD)
            });
            settling || target.level(vmix) == Some(0)
        });
        off.len() != before
    }

    /// Đã nối sang máy vMix khác, những gì nhớ về máy cũ không còn đúng.
    pub fn forget(&self) {
        let mut state = self.state();
        state.off.clear();
        state.slots.retain(|_, slot| slot.running);
    }

    async fn run(self, target: Target) {
        let mut last = None;
        // Lúc gửi giá trị cuối, `None` nếu giá trị đó là một lần fade: hết fade là đúng mức.
        let mut set_at: Option<Instant> = None;
        let mut failing: Option<Instant> = None;
        loop {
            let step = {
                let mut state = self.state();
                let slot = state.slots.get_mut(&target).expect("chỉ `run` này xóa");
                match (slot.wanted.take(), slot.fading) {
                    (Some(wanted), _) => {
                        let ends = Instant::now() + Duration::from_millis(wanted.ms.into());
                        if wanted.ms > 0 {
                            slot.fading = Some(ends);
                        }
                        Ok(wanted)
                    }
                    (None, Some(ends)) if set_at.is_some_and(|at| at < ends) => {
                        Err(ends + AFTER_FADE)
                    }
                    (None, _) => {
                        slot.running = false;
                        break;
                    }
                }
            };
            let wanted = match step {
                Ok(wanted) => wanted,
                Err(ends) => {
                    sleep_until(ends).await;
                    let mut state = self.state();
                    let slot = state.slots.get_mut(&target).expect("chỉ `run` này xóa");
                    slot.fading = None;
                    let level = slot.level;
                    slot.wanted.get_or_insert(Wanted { level, ms: 0 });
                    continue;
                }
            };
            let started = Instant::now();
            set_at = (wanted.ms == 0).then_some(started);
            let call = target.call(wanted);
            let report = self.0.once(&call).await;
            let lost = matches!(report.outcome, Outcome::NotSent | Outcome::Unknown);
            last = Some((call, report));
            if lost && failing.get_or_insert(started).elapsed() < GIVE_UP {
                sleep(RETRY).await;
                let mut state = self.state();
                let slot = state.slots.get_mut(&target).expect("chỉ `run` này xóa");
                slot.wanted.get_or_insert(wanted);
                continue;
            }
            if !lost {
                failing = None;
            }
            sleep_until(started + EVERY).await;
        }
        if let Some((call, report)) = last {
            let source = self.state().slots.get(&target).map(|s| s.source);
            let item = self.0.gate.vmix(|vmix| target.item(&call, Some(vmix)));
            let item = item.unwrap_or_else(|| target.item(&call, None));
            (self.0.report)(&item, source.unwrap_or_default(), report);
        }
    }
}

fn touched(state: &State, target: &Target, since: Instant) -> bool {
    let slot = state.slots.get(target);
    slot.is_some_and(|slot| slot.touched.is_some_and(|at| at >= since))
}

impl Inner {
    async fn once(&self, call: &Call) -> Report {
        let started = Instant::now();
        let (outcome, detail) = match self.gate.open() {
            Err(reason) => (blocked(reason), String::new()),
            Ok(endpoint) => match self.client.call(&endpoint, call).await {
                Sent::Done => (Outcome::Done, String::new()),
                Sent::Rejected(detail) => (Outcome::Rejected, detail),
                Sent::Unknown(detail) => (Outcome::Unknown, detail),
                Sent::NotSent(detail) => (Outcome::NotSent, detail),
            },
        };
        Report {
            outcome,
            detail,
            request: describe(call),
            took: started.elapsed(),
        }
    }
}
